// The mini player (docs/DESIGN.md "Mini player"): when it docks, stays, closes and floats.
// node scripts/check-mini-player.cjs <path-to-jsdom>
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { createRequire } = require("node:module");
process.chdir(path.join(__dirname, ".."));
const webRequire = createRequire(path.resolve("apps/web/package.json"));
const { JSDOM } = process.argv[2] ? require(process.argv[2]) : webRequire("jsdom");
const dom = new JSDOM('<div id="root"></div>', { url: "http://localhost/" });
global.window = dom.window;
global.document = dom.window.document;
global.IS_REACT_ACT_ENVIRONMENT = true;
const React = webRequire("react"), { act } = React;
const { createRoot } = webRequire("react-dom/client");
const ts = webRequire("typescript");

let observed;
global.IntersectionObserver = class { constructor(fn) { observed = fn; } observe() {} disconnect() {} };
const handlers = {};
Object.defineProperty(global, "navigator", { configurable: true, value: { mediaSession: { setActionHandler: (name, handler) => { handlers[name] = handler; } } } });

const mod = { exports: {} };
const source = ts.transpileModule(fs.readFileSync("apps/web/components/MiniPlayer.tsx", "utf8"), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true } }).outputText;
vm.runInThisContext(`(function(require,module,exports){${source}\n})`)(webRequire, mod, mod.exports);
const { useMiniPlayer, MiniBar } = mod.exports;
function Player({ heard }) {
  const { ref, mini, height, back, close } = useMiniPlayer(heard);
  return React.createElement("div", { ref, className: "live-slot", style: { minHeight: height } },
    React.createElement("div", { className: mini ? "mini" : "" }, React.createElement("video"), mini && React.createElement(MiniBar, { back, close })));
}

(async () => {
  const root = createRoot(document.getElementById("root"));
  const show = heard => act(async () => root.render(React.createElement(Player, { heard })));
  await show(true);
  const slot = document.querySelector(".live-slot"), video = document.querySelector("video");
  Object.defineProperty(slot, "offsetHeight", { value: 419 });
  slot.scrollIntoView = () => {};
  let paused = false, floated = 0;
  Object.defineProperty(video, "paused", { get: () => paused });
  video.requestPictureInPicture = async () => { floated++; };
  const docked = () => !!document.querySelector(".mini");
  const at = (intersectionRatio, top) => act(async () => observed([{ intersectionRatio, boundingClientRect: { top } }]));
  const press = label => act(async () => [...document.querySelectorAll(".mini-bar button")].find(b => (b.getAttribute("aria-label") ?? b.textContent) === label).click());

  await at(0, 900);
  assert(!docked(), "a player still below the screen doesn't dock");
  await at(0, -700);
  assert(docked(), "scrolled past, a playing stream docks");
  assert.equal(slot.style.minHeight, "419px", "its slot keeps its height, so the page doesn't jump");
  assert.equal(document.querySelector("video"), video, "the same video element keeps playing");
  paused = true;
  await at(0.1, -300);
  assert(docked(), "pausing in the corner keeps it there");
  await at(1, 100);
  assert(!docked(), "back in view, it returns to its place");
  assert.equal(slot.style.minHeight, "");
  await at(0, -700);
  assert(!docked(), "a paused stream doesn't follow");
  paused = false;
  await act(async () => video.dispatchEvent(new window.Event("playing")));
  assert(docked(), "playing again while scrolled past docks it");

  await press("Close mini player");
  assert(!docked());
  await at(0, -900);
  await act(async () => video.dispatchEvent(new window.Event("playing")));
  assert(!docked(), "closed, it stays closed");
  await at(1, 100);
  await at(0, -700);
  assert(docked(), "after a visit to the player it follows again");

  await act(async () => handlers.enterpictureinpicture());
  assert.equal(floated, 1, "leaving the tab floats the stream");
  await show(false);
  assert(!docked(), "a co-stream tile that isn't being heard never follows");
  assert.equal(handlers.enterpictureinpicture, null, "nor floats");
  await act(async () => root.unmount());
  console.log("Mini player checks passed: docks when scrolled past, keeps its place, closes, returns, and floats when the tab is left.");
})().catch(error => { console.error(error); process.exit(1); });
