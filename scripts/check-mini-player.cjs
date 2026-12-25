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

let observed, options, watching = 0;
global.IntersectionObserver = class { constructor(fn, o) { observed = fn; options = o; } observe() { watching++; } disconnect() { watching--; } };
const handlers = {};
global.getComputedStyle = window.getComputedStyle.bind(window);
const topbar = document.body.appendChild(document.createElement("header"));
topbar.className = "topbar";
topbar.style.position = "sticky";
Object.defineProperty(global, "navigator", { configurable: true, value: { mediaSession: { setActionHandler: (name, handler) => { handlers[name] = handler; } } } });
let poll;
const polls = [];
const every = global.setInterval;
global.setInterval = (fn, ms) => { if (ms === 15000) { poll = fn; polls.push(fn); } return every(() => {}, 1e6); };
window.HTMLMediaElement.prototype.load = window.HTMLMediaElement.prototype.pause = () => {};
global.localStorage = dom.window.localStorage;
global.sessionStorage = dom.window.sessionStorage;

// What the API answers for each channel; the real LivePlayer runs on it, its panels stubbed.
const streams = {};
const live = (id, extra = {}) => ({ live: true, broadcast_id: id, state: "LIVE", title: id, category: null, started_at: "2026-12-01T00:00:00Z", viewers: 1, is_owner: false, playback: { webrtc: "/whep", hls: null, preferred: "webrtc" }, ad_break: null, ...extra });
const nothing = () => null;
const deps = {
  "next/link": ({ children, ...props }) => React.createElement("a", props, children),
  "next/navigation": { useRouter: () => ({}) },
  "../lib/client-api": { send: async (_method, url) => ({ ok: true, data: streams[url.split("/")[3]] }), useLoad: load => React.useEffect(() => { void load(); }, [load]) },
  "../lib/playback-start": { startPlaying: () => new Promise(() => {}) },
  "../lib/view-source": { takeSource: () => ({ source: "direct" }) },
  "../lib/tags": { tagHref: tag => tag },
  "./WatchLayout": { PlayerView: nothing, WatchViewContext: React.createContext(null) },
  "./Ads": { AdBreak: () => React.createElement("aside", { className: "ad" }) },
};
function compile(name, file = `components/${name}.tsx`) {
  const mod = { exports: {} };
  const source = ts.transpileModule(fs.readFileSync(`apps/web/${file}`, "utf8"), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true } }).outputText;
  vm.runInThisContext(`(function(require,module,exports){${source}\n})`)(from => {
    if (deps[from]) return deps[from];
    if (from === "./MiniPlayer") return compile("MiniPlayer");
    if (from.startsWith(".")) return new Proxy({}, { get: () => nothing });
    return webRequire(from);
  }, mod, mod.exports);
  return mod.exports;
}
// The real rules for a dropped stream; only the start of playback is stubbed.
deps["../lib/playback-start"] = { ...compile("", "lib/playback-start.ts"), ...deps["../lib/playback-start"] };
const { LivePlayer } = compile("LivePlayer");

(async () => {
  const root = createRoot(document.getElementById("root"));
  const show = (username, muted) => act(async () => root.render(React.createElement(LivePlayer, { username, muted })));
  streams.first = live("b1", { war: { code: "between", title: "The season is on break", detail: "", counts: false, rules: [], checkpoint_at: null, faction: "myria" } });
  await show("first");
  assert.equal(document.querySelector('.war-activity a[href="/factions/myria#objective"]').textContent, "Your faction's objective", "true in the break too, when there is no \"this week\"");
  const slot = document.querySelector(".live-slot"), video = document.querySelector("video");
  Object.defineProperty(slot, "offsetHeight", { value: 419 });
  slot.getBoundingClientRect = () => ({ height: 418.5 });
  slot.scrollIntoView = () => {};
  let paused = false, floated = 0;
  Object.defineProperty(video, "paused", { get: () => paused });
  video.requestPictureInPicture = async () => { floated++; };
  const docked = () => !!document.querySelector(".mini");
  const at = (intersectionRatio, top) => act(async () => observed([{ intersectionRatio, boundingClientRect: { top } }]));
  const press = label => act(async () => [...document.querySelectorAll(".mini-bar button")].find(b => (b.getAttribute("aria-label") ?? b.textContent) === label).click());

  assert.deepEqual(options.threshold, [0.25, 0.3], "told both where it leaves and where it comes back");
  assert.match(options.rootMargin, /^-88px 0px \d{4,}px 0px$/, "the top bar hides the player; below the screen it counts as in view, so a jump past it is seen");
  await at(0, 900);
  assert(!docked(), "a player still below the screen doesn't dock");
  await at(0.5, -200);
  assert(!docked(), "half in view, it stays");
  await at(0.24, 26);
  assert(docked(), "a small co-stream tile docks while its top is still under the top bar");
  await at(0.27, 20);
  assert(docked(), "a hair more in view doesn't bring it back, so rounding can't make it flicker");
  await at(0.3, 10);
  assert(!docked(), "a little more does");
  await at(0.27, 20);
  assert(!docked(), "and it doesn't leave again until less than a quarter shows");
  await at(1, 100);
  await at(0, -700);
  assert(docked(), "scrolled past, a playing stream docks");
  assert.equal(slot.style.minHeight, "418.5px", "its slot keeps its exact height, so the page doesn't jump and the player doesn't flicker");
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

  // Floating over other windows, the page is hidden: it keeps checking the stream, but holds an ad break.
  let hidden = true, floating = null;
  Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
  Object.defineProperty(document, "pictureInPictureElement", { configurable: true, get: () => floating });
  streams.first = live("b1", { title: "renamed", ad_break: { id: "ad1", ends_at: "2099-01-01T00:00:00Z" } });
  await act(async () => poll());
  assert.doesNotMatch(document.body.textContent, /renamed/, "a hidden tab that isn't floating doesn't check");
  floating = video;
  await act(async () => poll());
  assert.match(document.body.textContent, /renamed/, "a floating stream is still checked");
  assert(!document.querySelector(".ad"), "an ad break waits while the tab is hidden");
  hidden = false; floating = null;
  await act(async () => poll());
  assert(document.querySelector(".ad"), "and starts once it's back");

  await show("first", true);
  assert(!docked(), "a co-stream tile that isn't being heard never follows");
  assert.equal(handlers.enterpictureinpicture, null, "nor floats");
  topbar.style.position = "static";
  await show("first", false);
  assert.match(options.rootMargin, /^-?0px 0px \d{4,}px 0px$/, "where the top bar scrolls away it covers nothing, so a tile at the top of the screen is in view");
  await at(0.2, -80);
  assert(docked(), "and docks once it has really gone");
  await at(1, 100);
  await show("first", false);
  await at(1, 100);
  await act(async () => video.dispatchEvent(new window.Event("playing")));
  assert(!docked(), "muting and unmuting leaves nothing behind that docks a player in view");

  Object.defineProperty(document, "fullscreenElement", { configurable: true, value: slot });
  await at(0, -700);
  assert(!docked(), "nothing docks in full screen");
  Object.defineProperty(document, "fullscreenElement", { configurable: true, value: null });
  await at(1, 100);

  // The streamer drops while the player is in the corner: it stays there, says so, and keeps asking.
  await at(0, -700);
  streams.first = live("b1", { state: "RECONNECTING" });
  await act(async () => poll());
  assert(docked(), "a dropped stream stays in the corner");
  assert.match(document.querySelector(".mini").textContent, /Reconnecting/);
  assert.equal(document.querySelector("video"), video, "in the same video element");
  hidden = true;
  streams.first = live("b1", { state: "RECONNECTING", title: "still trying" });
  await act(async () => poll());
  assert.match(document.body.textContent, /still trying/, "a hidden tab that is trying again still checks");
  hidden = false;
  await at(1, 100);

  // A channel hosting someone goes live itself: its own player replaces the hosted one.
  streams.first = { live: false, hosting: { username: "guest", display_name: "Guest" } };
  streams.guest = live("b2");
  await act(async () => poll());
  assert.match(document.body.textContent, /Hosting Guest/);
  hidden = false;
  streams.first = live("b3");
  await act(async () => polls[0]());
  assert.doesNotMatch(document.body.textContent, /Hosting Guest/);
  assert(handlers.enterpictureinpicture, "the player that took over still floats");
  assert.equal(watching, 1, "and the old one let go");
  await act(async () => root.unmount());
  assert.equal(watching, 0);
  assert.equal(handlers.enterpictureinpicture, null);
  console.log("Mini player checks passed: the war note's objective link, docks when scrolled past, keeps its place, closes, returns, floats when the tab is left, holds ad breaks while hidden, waits out a dropped stream, and hands over between players.");
  process.exit(0);
})().catch(error => { console.error(error); process.exit(1); });
