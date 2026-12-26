// jsdom component checks of the auth screens (apps/web/app/screens.tsx); no browser/provider traffic.
// Runs in `pnpm test` (apps/web); jsdom, react and typescript come from apps/web/node_modules.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { createRequire } = require("node:module");
const web = path.join(__dirname, "../apps/web");
const webRequire = createRequire(path.join(web, "package.json"));
const { JSDOM } = webRequire("jsdom");
const dom = new JSDOM('<div id="root"></div>', { url: "http://localhost/signup" });
for (const name of ["window", "document", "history", "FormData", "HTMLElement", "HTMLInputElement", "Event", "MouseEvent"]) global[name] = dom.window[name];
Object.defineProperty(global, "navigator", { value: dom.window.navigator, configurable: true });
global.IS_REACT_ACT_ENVIRONMENT = true;
const React = webRequire("react");
const { act } = React;
const { createRoot } = webRequire("react-dom/client");
const ts = webRequire("typescript");
let bot;
window.turnstile = { render: (_, options) => { bot = options.callback; return "test-widget"; }, remove: () => {} };
const requests = [];
let slowReply;
const reply = result => ({ ok: true, json: async () => result });
global.fetch = async (url, options = {}) => {
  if (url === "/api/auth/config") return reply({ providers: ["google", "twitch", "discord"], turnstile_site_key: "test", development: true });
  if (url === "/api/auth/oauth/signup") return reply({ provider: "google", username: "Suggested_User" });
  if (url.startsWith("/api/auth/username-availability?")) {
    const name = new URL(url, "http://localhost").searchParams.get("username");
    if (name === "Slow_Taken") return new Promise(resolve => { slowReply = () => resolve(reply({ available: false, message: "That username is already taken." })); });
    return reply({ available: name !== "Taken_User", message: name === "Taken_User" ? "That username is already taken." : "Username is available." });
  }
  // Email signup and resend succeed. They stay out of `requests`, which counts provider starts only.
  if (url === "/api/auth/signup" && options.method === "POST") return reply({ signed_in: true, verification_queued: true });
  if (url === "/api/auth/email/resend" && options.method === "POST") return reply({ verification_queued: true });
  assert.match(url, /^\/api\/auth\/oauth\/(google|twitch|discord)\/start$/);
  requests.push({ url, body: JSON.parse(options.body) });
  return reply({}); // Do not navigate away in this component check.
};
const compile = file => ts.transpileModule(fs.readFileSync(file, "utf8"), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true } }).outputText;
// Next.js pieces and images are stubbed; every other relative import loads the real repo module.
const stubs = {
  "next/link": ({ href, children, ...props }) => React.createElement("a", { href, ...props }, children),
  "next/script": function Script({ onReady }) { React.useEffect(onReady, []); return null; },
  "../components/Avatar": { Avatar: () => null },
  "../components/Crest": { Crest: () => null },
};
function load(file) {
  const module = { exports: {} };
  vm.runInThisContext(`(function(require, module, exports) {${compile(file)}\n})`, { filename: file })(name => {
    if (name in stubs) return stubs[name];
    if (!name.startsWith(".")) return webRequire(name);
    const base = path.join(path.dirname(file), name);
    return load([".ts", ".tsx"].map(ext => base + ext).find(fs.existsSync));
  }, module, module.exports);
  return module.exports;
}
const compiled = { exports: load(path.join(web, "app/screens.tsx")) };
const root = createRoot(document.getElementById("root"));
const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
const button = text => [...document.querySelectorAll("button")].find(item => item.textContent.trim() === text || item.querySelector("span:last-child")?.textContent === text);
async function click(text) { await act(async () => { const item = button(text); assert.ok(item && !item.disabled, `${text} must be selectable`); item.click(); }); }
async function type(name, value) {
  await act(async () => {
    const input = document.querySelector(`[name="${name}"]`);
    assert.ok(input, `Missing ${name}`);
    Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value").set.call(input, value);
    input.dispatchEvent(new window.Event("input", { bubbles: true }));
  });
}
async function settle() { await act(async () => { await pause(400); }); }
(async () => {
  try {
    await act(async () => { root.render(React.createElement(compiled.exports.default, { screen: "signup" })); });
    assert.ok(document.querySelector('[name="email"]') && document.querySelector('[name="password"]'));
    await type("email", "invalid-email");
    await type("password", "short");
    for (const provider of ["Google", "Twitch", "Discord"]) {
      await click(`Continue with ${provider}`);
      const sent = requests.at(-1);
      assert.equal(sent.url, `/api/auth/oauth/${provider.toLowerCase()}/start`);
      assert.deepEqual(sent.body, { intent: "signup", code: "" }, "Provider signup starts with no form details or bot token");
    }
    // Email signup: the check-your-email step replaces the form, shows the normalized address and can resend.
    await type("email", "  New.Player@Example.invalid ");
    await type("username", "New_Player");
    await type("password", "correct-horse-battery");
    await type("date_of_birth", "2000-01-01");
    await settle();
    await act(async () => { bot("token"); });
    assert.ok(document.querySelector("form").checkValidity(), "The filled signup form must be valid");
    await click("Continue");
    await settle();
    assert.equal(document.querySelector('[role="alert"]')?.textContent, undefined, "Email signup must not show an error");
    assert.equal(document.querySelector("#auth-title").textContent, "Check your email");
    assert.equal(document.activeElement, document.querySelector("#auth-title"), "Focus moves to the new step's heading");
    assert.match(document.querySelector(".intro").textContent, /We sent a link to new\.player@example\.invalid\./);
    assert.equal(document.querySelector('[name="email"]'), null);
    await click("Resend email");
    await settle();
    assert.equal(document.querySelector(".notice.success").textContent, "Sent again. Use the link in the newest email; earlier links stop working.");
    assert.ok(button("Continue to your side"), "The step must offer the way on to /welcome");
    // A failed provider sign-in shows a known sentence, never text from the address.
    for (const [value, shown] of [["account_exists", /^You already have a S\.V\.E\.R account/], ["Your account is locked. Send us your code.", /^That sign-in didn't finish\. Please try again\.$/], ["constructor", /^That sign-in didn't finish\./]]) {
      window.history.replaceState(null, "", `/login?${new URLSearchParams({ error: value })}`);
      await act(async () => { root.render(React.createElement(compiled.exports.default, { screen: "login", key: value })); });
      assert.match(document.querySelector('[role="alert"]').textContent, shown);
      assert.equal(window.location.search, "");
    }
    await act(async () => { root.render(React.createElement(compiled.exports.default, { screen: "oauth-signup", key: "completion" })); });
    assert.equal(document.querySelector('[name="email"]'), null);
    assert.equal(document.querySelector('[name="password"]'), null);
    assert.equal(document.querySelector('[name="username"]').value, "Suggested_User");
    assert.ok(document.querySelector('[name="date_of_birth"]'));
    await settle();
    assert.equal(document.querySelector("#username-status").textContent, "Available. Your channel: sver.tv/Suggested_User");
    await type("username", "Taken_User");
    await settle();
    assert.equal(document.querySelector('[name="username"]').checkValidity(), false);
    assert.equal(document.querySelector("#username-status").textContent, "That username is already taken.");
    await type("username", "Slow_Taken");
    await settle();
    assert.ok(slowReply);
    await type("username", "Free_User");
    await settle();
    await act(async () => { slowReply(); });
    assert.equal(document.querySelector("#username-status").textContent, "Available. Your channel: sver.tv/Free_User", "Stale response must not replace current feedback");
    assert.equal(document.querySelector('[name="username"]').checkValidity(), true);
    await type("username", "ab");
    assert.match(document.querySelector("#username-status").textContent, /3–25/);
    await type("username", "");
    assert.equal(document.querySelector("#username-status").textContent, "");
    assert.equal(requests.length, 3);
    process.stdout.write("Signup component checks passed: direct provider starts with blank/invalid forms, the check-your-email step and resend after email signup, suggested username after OAuth, no email/password at completion, availability and stale responses.\n");
  } finally {
    await act(async () => { root.unmount(); });
    dom.window.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
