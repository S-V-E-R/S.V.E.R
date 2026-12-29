// Pure component checks: no browser or server traffic.
// node scripts/check-shell.cjs C:/streaming/SVER/node_modules/jsdom
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { createRequire } = require("node:module");
process.chdir(path.join(__dirname, "..")); // Paths below are from the repo root, wherever this is run from.
const webRequire = createRequire(path.resolve("apps/web/package.json"));
const { JSDOM } = process.argv[2] ? require(process.argv[2]) : webRequire("jsdom");
const dom = new JSDOM('<div id="root"></div>', { url: "http://localhost/" });
global.window = dom.window;
global.document = dom.window.document;
global.IS_REACT_ACT_ENVIRONMENT = true;
const React = webRequire("react");
const { act } = React;
const { createRoot } = webRequire("react-dom/client");
const ts = webRequire("typescript");
let pathname = "/";
function compile(file, dependencies = {}) {
  const source = ts.transpileModule(fs.readFileSync(file, "utf8"), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true } }).outputText;
  const compiled = { exports: {} };
  vm.runInThisContext(`(function(require,module,exports){${source}\n})`, { filename: file })(name => {
    if (name === "next/link") return ({ href, children, prefetch, ...props }) => React.createElement("a", { href, ...props }, children);
    if (name === "next/navigation") return { usePathname: () => pathname, useSearchParams: () => new URLSearchParams(), useRouter: () => ({ push() {}, replace() {}, refresh() {} }) };
    if (name === "next/image") return ({ unoptimized, ...props }) => React.createElement("img", props);
    if (dependencies[name]) return dependencies[name];
    if (name.startsWith(".")) { const resolved=path.resolve(path.dirname(file),name); return compile(fs.existsSync(resolved+".tsx") ? resolved+".tsx" : resolved+".ts"); }
    return webRequire(name);
  }, compiled, compiled.exports);
  return compiled.exports;
}
// The script policy (docs/ADMIN.md): a fresh nonce per request, enforced on staff pages, reported elsewhere.
async function checkScriptPolicy() {
  const { NextRequest } = webRequire("next/server");
  const { proxy } = compile("apps/web/proxy.ts");
  const headers = async route => (await proxy(new NextRequest(`http://localhost${route}`))).headers;
  const [admin, again, about, embed] = await Promise.all(["/admin", "/admin/money", "/about", "/embed/x"].map(headers));
  const nonce = policy => policy.match(/script-src 'nonce-([\w-]{36})' 'strict-dynamic'/)[1];
  assert.notEqual(nonce(admin.get("content-security-policy")), nonce(again.get("content-security-policy")));
  assert.match(admin.get("content-security-policy"), /^object-src 'none'; base-uri 'self'; frame-ancestors 'none'; /, "it replaces the site policy, so it repeats it");
  for (const page of [about, embed]) {
    assert.ok(nonce(page.get("content-security-policy-report-only")));
    assert.equal(page.get("content-security-policy"), null);
  }
}
// Typing in the top-bar search lists channels by the start of their name, narrowing with each letter.
async function checkSearch() {
  const all = ["Raven", "RedFox", "Redwood"].map(username => ({ username, display_name: username, avatar: null, live: username === "Redwood" }));
  const asked = [];
  global.fetch = async url => {
    const q = new URL(url, "http://localhost").searchParams.get("q");
    asked.push(q);
    return new Response(JSON.stringify({ query: q, channels: all.filter(c => c.username.toLowerCase().startsWith(q)) }));
  };
  dom.window.Element.prototype.scrollIntoView = () => {};
  await render("/browse");
  const input = () => document.getElementById("site-search");
  const listed = () => [...document.querySelectorAll("#site-search-list [role=option]")].map(a => a.getAttribute("href"));
  const type = text => act(async () => {
    input().focus();
    Object.getOwnPropertyDescriptor(dom.window.HTMLInputElement.prototype, "value").set.call(input(), text);
    input().dispatchEvent(new dom.window.Event("input", { bubbles: true }));
    await new Promise(done => setTimeout(done, 200));
  });
  const press = key => act(async () => input().dispatchEvent(new dom.window.KeyboardEvent("keydown", { key, bubbles: true, cancelable: true })));
  await type("R");
  assert.deepEqual(listed(), ["/Raven", "/RedFox", "/Redwood/live"], "one letter is enough; a live channel opens its stream");
  await type("Re");
  assert.deepEqual(listed(), ["/RedFox", "/Redwood/live"]);
  await press("Escape");
  assert.deepEqual(listed(), []);
  assert.equal(input().value, "Re", "Escape closes the list and keeps the text");
  await type("Rex");
  assert.match(document.querySelector(".search-none").textContent, /No channel names start with “rex”/);
  await type("Red");
  await press("ArrowDown");
  assert.equal(input().getAttribute("aria-activedescendant"), "site-search-0");
  let opened;
  document.addEventListener("click", event => { event.preventDefault(); opened = event.target.closest("a").getAttribute("href"); }, { once: true });
  await press("Enter");
  assert.equal(opened, "/RedFox");
  assert.equal(input().value, "", "choosing a channel clears the field");
  assert.deepEqual(asked, ["r", "re", "rex", "red"]);
}
const icons = compile("apps/web/components/shell/Icons.tsx");
const chrome = compile("apps/web/components/shell/Chrome.tsx", { "./Icons": icons });
const { SideNav } = compile("apps/web/components/shell/SideNav.tsx", { "./Icons": icons });
const { PlayerMenu } = compile("apps/web/components/shell/PlayerMenu.tsx", { "./Icons": icons });
const { default: SiteShell } = compile("apps/web/components/SiteShell.tsx", { "./shell/Chrome": chrome });
const root = createRoot(document.getElementById("root"));
const pages = ["/about", "/factions", "/roadmap", "/help", "/terms", "/privacy", "/guidelines", "/dmca", "/contact", "/take-it-down"];
async function render(route, signedIn = false) {
  pathname = route;
  await act(async () => root.render(React.createElement(SiteShell, {
    account: signedIn ? { username: "ExampleUser" } : null, alerts: false,
    actions: signedIn ? React.createElement(PlayerMenu, { username: "ExampleUser", chip: "ExampleUser" }) : React.createElement("a", { href: "/login" }, "Log in"),
    sidebar: React.createElement(SideNav, { faction: null }),
    children: React.createElement("h1", null, "Page content")
  })));
  assert.equal(document.querySelectorAll("main#main").length, 1);
  assert.equal(document.querySelectorAll("footer").length, 1);
  for (const href of pages) assert.ok(document.querySelector(`footer a[href="${href}"]`), `Footer keeps ${href}`);
}
(async () => {
  try {
    for (const signedIn of [false, true]) for (const route of pages) {
      await render(route, signedIn);
      assert.equal(document.querySelector("aside"), null);
      assert.equal(document.querySelector('form[role="search"]'), null);
      assert.ok(document.querySelector(`nav a[href="${route}"][aria-current="page"]`));
    }
    for (const route of ["/login", "/welcome", "/choose-side", "/choose-faction", "/signup", "/oauth-signup", "/forgot", "/reset", "/verify", "/mfa"]) {
      await render(route);
      assert.ok(document.querySelector("header.minimal"));
      assert.equal(document.querySelector("aside"), null);
      // Choosing a side happens signed in, so those screens offer no Log in / Enlist link.
      if (route === "/welcome" || route.startsWith("/choose-")) assert.equal(document.querySelector("header .topbar-note"), null);
      else assert.ok(document.querySelector(`header a[href="${route === "/login" ? "/signup" : "/login"}"]`));
    }
    // The sidebar is Home, Browse, MAGNet, War map and the faction hub; account tools are in the
    // top-bar player menu (docs/DESIGN.md "Layout"). Only destinations that exist are listed.
    await render("/settings/profile", true);
    const navLabels = [...document.querySelectorAll('aside .nav-item')].map(item => item.querySelector(':scope > span:last-child')?.textContent);
    assert.deepEqual(navLabels, ['Home', 'Browse', 'MAGNet', 'Beacons', 'War map', 'Factions']);
    assert.equal(document.querySelectorAll('aside [aria-disabled="true"]').length, 0);
    const menuLinks = [...document.querySelectorAll('details.player-menu nav a')].map(a => a.textContent);
    assert.deepEqual(menuLinks, ['My channel', 'Following', 'Creator Studio', 'Recaps', 'Valor', 'Settings', 'Account security']);
    assert.ok(document.querySelector('details.player-menu a[href="/settings/profile"][aria-current="page"]'));
    await render('/studio/channel', true);
    assert.ok(document.querySelector('details.player-menu a[href="/studio/channel"][aria-current="page"]'));
    assert.equal(document.querySelectorAll('aside a[href="/browse"]').length, 1, "Browse is in the sidebar");
    const toggle = () => document.querySelector("button.menu-toggle");
    await act(async () => toggle().click());
    assert.equal(toggle().getAttribute("aria-expanded"), "true");
    assert.ok(document.querySelector("aside.open").contains(document.activeElement));
    await act(async () => document.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
    assert.equal(toggle().getAttribute("aria-expanded"), "false");
    assert.equal(document.activeElement, toggle());
    // Creator Studio's Chat page keeps the site around it (/{name}/chat is the bare pop-out), and a
    // drawer link closes the drawer even when only its query differs from this page.
    await render("/studio/chat", true);
    await act(async () => toggle().click());
    assert.ok(document.querySelector("aside.open"));
    document.addEventListener("click", event => event.preventDefault(), { once: true });
    await act(async () => document.querySelector("aside.open .nav-item").click());
    assert.equal(document.querySelector("aside.open"), null);
    await act(async () => toggle().click());
    await render("/following", true);
    assert.equal(toggle().getAttribute("aria-expanded"), "false");
    await checkSearch();
    await checkScriptPolicy();
    console.log("Shell checks passed: script policy, public/auth/application layouts, shared footer, active links, drawer focus/Escape and navigation closure, channel suggestions in the search box.");
  } finally {
    await act(async () => root.unmount());
    dom.window.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
