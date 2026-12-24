// The watch page's board panel (docs/CROWDSYNC.md "Viewer panel") and its Play / Board / Chat switch.
// node scripts/check-board.cjs <path-to-jsdom>
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { createRequire } = require("node:module");
process.chdir(path.join(__dirname, ".."));
const webRequire = createRequire(path.resolve("apps/web/package.json"));
const { JSDOM } = process.argv[2] ? require(process.argv[2]) : webRequire("jsdom");
const dom = new JSDOM('<div id="root"></div>', { url: "http://localhost/", pretendToBeVisual: true });
global.window = dom.window;
global.document = dom.window.document;
global.localStorage = dom.window.localStorage;
global.sessionStorage = dom.window.sessionStorage;
global.IS_REACT_ACT_ENVIRONMENT = true;
let isWide = true;
window.matchMedia = () => ({ get matches() { return isWide; }, addEventListener() {}, removeEventListener() {} });
const React = webRequire("react"), { act } = React;
const { createRoot } = webRequire("react-dom/client");
const ts = webRequire("typescript");

// Timers run only when the test says, and time stands still between.
const timers = new Map();
let nextTimer = 1, clock = Date.parse("2026-12-24T12:00:00Z");
global.Date = class extends Date { constructor(...at) { super(...(at.length ? at : [clock])); } static now() { return clock; } };
global.setInterval = (fn, ms) => { timers.set(nextTimer, { fn, ms }); return nextTimer++; };
global.clearInterval = id => { timers.delete(id); };
const fire = ms => act(async () => { for (const t of [...timers.values()]) if (t.ms === ms) t.fn(); });

const control = (id, over = {}) => ({ id, kind: "button", label: id, cost: 0, cooldown_seconds: 0, per_stream_limit: null, audience: "everyone", effect: "none", target: null, width: 1, ...over });
const board = { screens: [{ name: "Board", controls: [control("Hearts", { cooldown_seconds: 30 }), control("Boom", { cost: 50 })] }] };
let view, loads = 0, offline = false;
const fresh = () => ({ board, version: 1, disabled: false, live: true, overlay: false, goals: {}, used: {}, last_press: {}, balance: 20, signed_in: true, can_run: false, blocks: null });
const presses = [];
const send = async (method, url, body) => {
  if (method === "GET" && offline) return { ok: false, status: 0, error: "The service could not be reached. Please try again." };
  if (method === "GET") { loads++; return { ok: true, status: 200, data: structuredClone(view) }; }
  presses.push(body);
  return { ok: true, status: 200, data: { balance: view.balance } };
};
const cache = {};
function compile(file) {
  if (cache[file]) return cache[file].exports;
  const mod = cache[file] = { exports: {} };
  const source = ts.transpileModule(fs.readFileSync(`apps/web/${file}`, "utf8"), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true } }).outputText;
  vm.runInThisContext(`(function(require,module,exports){${source}\n})`)(from => {
    if (from.endsWith(".css")) return {};
    if (from === "next/link") return ({ children, ...props }) => React.createElement("a", props, children);
    if (from === "../lib/client-api") return { send, useLoad: load => React.useEffect(() => { void load(); }, [load]) };
    if (from === "../lib/stored") return compile("lib/stored.ts");
    if (from === "./WatchLayout") return compile("components/WatchLayout.tsx");
    if (from === "./BoardEffects") return { REDUCE_KEY: "sver:reduce-effects" };
    if (from.startsWith(".")) return new Proxy({}, { get: () => () => null });
    return webRequire(from);
  }, mod, mod.exports);
  return mod.exports;
}
const { Board } = compile("components/Board.tsx");
const { WatchLayout } = compile("components/WatchLayout.tsx");
const h = React.createElement;

let root;
async function watch({ published = true, plays = false } = {}) {
  if (root) await act(async () => root.unmount());
  root = createRoot(document.getElementById("root"));
  await draw({ published, plays });
}
/** Draws the page, or draws it again with new server data (as following the channel does). */
async function draw({ published = true, plays = false } = {}) {
  await act(async () => root.render(h(WatchLayout, { plays, board: published }, h(Board, { username: "Streamer", published }))));
}
const button = text => [...document.querySelectorAll("button")].find(b => b.textContent.startsWith(text));
const click = text => act(async () => button(text).click());
const panel = () => document.querySelector(".board-panel");
const frame = () => document.querySelector(".watch").dataset;
const event = detail => act(async () => { window.dispatchEvent(new window.CustomEvent("sver:board", { detail: { channel: "streamer", event: detail } })); });

(async () => {
  // Open from the start, over chat, with the balance and what can't be pressed yet.
  view = fresh();
  await watch();
  assert.ok(button("Hearts") && !button("Hearts").disabled, "the board is open with no click");
  assert.ok(button("Boom").disabled, "20 Engagement Valor doesn't cover 50");
  assert.match(button("Boom").textContent, /Not enough/);
  assert.equal(frame().board, "side");
  assert.equal(frame().pane, "board", "phones open on the board");

  // A long watch earns Engagement Valor, which no event announces.
  view.balance = 60;
  await fire(60000);
  assert.ok(!button("Boom").disabled, "the balance refreshes while the panel is open");
  assert.match(panel().textContent, /60 Engagement Valor/);

  // A refresh that fails says nothing over a working board, and the next one carries on.
  offline = true;
  await fire(60000);
  assert.ok(!/could not be reached/.test(panel().textContent));
  assert.ok(button("Hearts"));
  offline = false;

  // A press ripples, and a cooldown shows as a ring that empties.
  assert.equal(document.querySelector(".board-ring"), null);
  await click("Hearts");
  assert.equal(presses.at(-1).control, "Hearts");
  assert.ok(button("Hearts").querySelector(".board-ripple"));
  assert.ok(!button("Boom").querySelector(".board-ripple"));
  const spent = () => Number(document.querySelector(".board-ring circle").getAttribute("stroke-dashoffset"));
  clock += 6000;
  await fire(1000);
  assert.ok(Math.abs(spent() - 0.2) < 0.01, `6 of 30 seconds have passed: ${spent()}`);
  assert.match(button("Hearts").textContent, /24s/);
  clock += 24000;
  await fire(1000);
  assert.equal(document.querySelector(".board-ring"), null, "ready again");
  assert.ok(!button("Hearts").disabled);

  // Where it sits and whether it shows are remembered; hidden, it asks the server for nothing.
  await click("Move under the player");
  assert.equal(frame().board, "under");
  await click("Hide");
  assert.equal(button("Hearts"), undefined);
  await watch();
  assert.equal(frame().board, "under");
  assert.ok(button("Show") && !button("Hearts"), "still hidden on the next stream");
  assert.equal(frame().pane, "chat", "phones don't open on a hidden board");
  const before = loads;
  await fire(60000);
  assert.equal(loads, before);
  await click("Show");
  assert.ok(button("Hearts"));
  await click("Move above chat");
  assert.equal(frame().board, "side");

  // The first load failing says so, and the next try draws the board.
  offline = true;
  await watch();
  assert.match(panel().textContent, /could not be reached/);
  offline = false;
  await fire(60000);
  assert.ok(button("Hearts") && !/could not be reached/.test(panel().textContent));

  // Signed out: the prices, nothing to press, and the way in.
  view = { ...fresh(), signed_in: false, balance: null };
  await watch();
  assert.match(button("Boom").textContent, /50 Engagement Valor/);
  assert.ok(button("Boom").disabled && button("Hearts").disabled);
  assert.equal(panel().querySelector("a").getAttribute("href"), "/login");
  view = fresh();

  // Published mid-stream: the board and its phone tab appear, and nobody is moved out of chat.
  sessionStorage.clear();
  await watch({ published: false });
  assert.equal(panel(), null);
  assert.ok(!button("Board"));
  assert.equal(frame().pane, "chat");
  await event({ type: "board" });
  assert.ok(button("Hearts"), "it appears without a reload");
  assert.ok(button("Board"), "with its tab");
  assert.equal(frame().pane, "chat");
  await draw({ published: true });
  assert.equal(frame().pane, "chat", "nor when the page's data catches up");
  // Taken down: panel and tab go, and someone on that tab gets chat.
  await click("Board");
  assert.equal(frame().pane, "board");
  view.board = null;
  await event({ type: "board" });
  assert.equal(panel(), null);
  assert.ok(!button("Board"));
  assert.equal(frame().pane, "chat");

  // It comes back: the tab returns, and they stay in chat until they tap it.
  view = fresh();
  await event({ type: "board" });
  assert.ok(button("Board"));
  assert.equal(frame().pane, "chat");
  await click("Board");
  assert.equal(frame().pane, "board");

  // Plays opens first; a phone has nowhere to move the board.
  view = fresh();
  isWide = false;
  sessionStorage.clear();
  await act(async () => root.unmount());
  root = null;
  for (const key of Object.keys(cache)) delete cache[key];
  const again = { Board: compile("components/Board.tsx").Board, WatchLayout: compile("components/WatchLayout.tsx").WatchLayout };
  root = createRoot(document.getElementById("root"));
  await act(async () => root.render(h(again.WatchLayout, { plays: true, board: true }, h(again.Board, { username: "Streamer", published: true }))));
  assert.equal(frame().pane, "play");
  assert.ok(!button("Move"));
  await act(async () => root.unmount());
  console.log("PASS board panel: open by default, refresh, ripple and cooldown ring, failed loads, remembered place and hiding, boards that come and go, phone tabs");
})().catch(error => { console.error(error); process.exit(1); });
