// Browser push checks with a mocked browser subscription and API; no push service traffic.
// node scripts/check-push.cjs <path-to-jsdom>
const assert = require("node:assert/strict");
const { createHash } = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { createRequire } = require("node:module");
process.chdir(path.join(__dirname, "..")); // Paths below are from the repo root, wherever this is run from.
const webRequire = createRequire(path.resolve("apps/web/package.json"));
const { JSDOM } = process.argv[2] ? require(process.argv[2]) : webRequire("jsdom");
const dom = new JSDOM('<div id="root"></div>', { url: "http://localhost/settings/notifications" });
global.window = dom.window;
global.document = dom.window.document;
global.IS_REACT_ACT_ENVIRONMENT = true;
const React = webRequire("react");
const { act } = React;
const { createRoot } = webRequire("react-dom/client");
const ts = webRequire("typescript");
function compile(file) {
  const source = ts.transpileModule(fs.readFileSync(file, "utf8"), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true } }).outputText;
  const compiled = { exports: {} };
  vm.runInThisContext(`(function(require,module,exports){${source}\n})`, { filename: file })(name => {
    if (name === "next/link") return ({ href, children, ...props }) => React.createElement("a", { href, ...props }, children);
    if (!name.startsWith(".")) return webRequire(name);
    const base = path.resolve(path.dirname(file), name);
    return compile([".tsx", ".ts"].map(ext => base + ext).find(fs.existsSync));
  }, compiled, compiled.exports);
  return compiled.exports;
}

// One browser has one subscription; the API keeps separate viewer and staff rows for it.
const endpoint = "https://fcm.googleapis.com/synthetic-check-push";
const digest = createHash("sha256").update(endpoint).digest("hex");
let subscribed, viewer, staff, staffError;
const subscription = { endpoint, toJSON: () => ({ endpoint }), unsubscribe: async () => { subscribed = false; return true; } };
const registration = { pushManager: { getSubscription: async () => subscribed ? subscription : null, subscribe: async () => { subscribed = true; return subscription; } } };
Object.defineProperty(global, "navigator", { configurable: true, value: { serviceWorker: { ready: Promise.resolve(registration), register: async () => registration, getRegistration: async () => registration } } });
dom.window.PushManager = function PushManager() {};
global.Notification = { requestPermission: async () => "granted" };
global.fetch = async (url, { method }) => {
  const respond = (data, status = 200) => ({ ok: status === 200, status, headers: new Headers(), json: async () => data });
  if (url === "/api/me/push") { viewer = method === "POST"; return respond(method === "POST" ? { saved: true } : { saved: false, staff_push: staff > 0 }); }
  if (url === "/api/me/notifications/settings") return respond({ site: true, push: true, email: false, push_devices: viewer ? 1 : 0, push_ids: viewer ? [digest] : [], push_key: "AAAA", community: [] });
  assert.equal(url, "/api/admin/push");
  if (staffError) return respond({ error: "Synthetic failure" }, 503);
  if (method === "POST") { staff += 1; return respond({ saved: true }); }
  return respond({ public_key: "AAAA", push_devices: staff });
};
const { NotificationSettings } = compile("apps/web/components/Notifications.tsx");
const { EnableStaffPush } = compile("apps/web/components/StaffRemovalAlerts.tsx");
const button = text => [...document.querySelectorAll("button")].find(node => node.textContent === text);
const page = () => document.body.textContent;
async function show(component, state) {
  ({ subscribed, viewer, staff, staffError } = { subscribed: false, viewer: false, staff: 0, staffError: false, ...state });
  const root = createRoot(document.getElementById("root"));
  await act(async () => root.render(React.createElement(component)));
  await settle();
  return () => act(async () => root.unmount());
}
// crypto.subtle answers off the microtask queue, so give it real time inside act.
const settle = () => act(async () => { await new Promise(resolve => setTimeout(resolve, 20)); });
async function click(text) { assert.ok(button(text), `Missing button: ${text}`); await act(async () => button(text).click()); await settle(); }

(async () => {
  let done = await show(NotificationSettings, { subscribed: true, viewer: true, staff: 1 });
  await click("Turn off push on this browser");
  assert.equal(viewer, false);
  assert.equal(subscribed, true, "Turning off viewer push keeps the subscription staff push uses");
  assert.ok(button("Turn on push on this browser"), "The button follows the viewer row, not the browser subscription");
  await click("Turn on push on this browser");
  assert.equal(viewer, true);
  assert.ok(button("Turn off push on this browser"));
  await done();

  done = await show(NotificationSettings, { subscribed: true, staff: 1 });
  assert.ok(button("Turn on push on this browser"), "Staff push alone doesn't read as viewer push");
  await done();

  done = await show(NotificationSettings, { subscribed: true, viewer: true });
  await click("Turn off push on this browser");
  assert.equal(subscribed, false, "Without staff push the browser forgets the subscription");
  await done();

  done = await show(EnableStaffPush, {});
  assert.match(document.querySelector('[role="alert"]').textContent, /Staff push is off/);
  await click("Enable staff push alerts");
  assert.match(page(), /Staff push is on for 1 browser on your account/);
  assert.equal(document.querySelector('[role="alert"]'), null);
  await done();

  done = await show(EnableStaffPush, { staff: 2 });
  assert.match(page(), /Staff push is on for 2 browsers on your account/);
  await done();

  done = await show(EnableStaffPush, { staffError: true });
  assert.match(page(), /Synthetic failure/);
  assert.doesNotMatch(page(), /Staff push is o(n|ff)/, "An unknown state is never shown as on or off");
  await done();
  console.log("Push checks passed: viewer push off keeps staff push, the button follows the viewer row, and staff push shows on or off.");
})().catch(error => { console.error(error); process.exitCode = 1; }).finally(() => dom.window.close());
