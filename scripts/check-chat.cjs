// Chat component acceptance with synthetic HTTP/socket events; no provider or account traffic.
// node scripts/check-chat.cjs <path-to-jsdom>
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { createRequire } = require("node:module");
process.chdir(path.join(__dirname, "..")); // Paths below are from the repo root, wherever this is run from.
const webRequire = createRequire(path.resolve("apps/web/package.json"));
const { JSDOM } = process.argv[2] ? require(process.argv[2]) : webRequire("jsdom");
const dom = new JSDOM('<div id="root"></div>', { url: "http://localhost/Streamer/live" });
for (const name of ["window", "document", "HTMLElement", "Event", "location"]) global[name] = dom.window[name];
HTMLElement.prototype.scrollIntoView = function () {};
global.IS_REACT_ACT_ENVIRONMENT = true;
const React = webRequire("react");
const { act } = React;
const { createRoot } = webRequire("react-dom/client");
const ts = webRequire("typescript");
function compile(file, deps = {}) {
  const source = ts.transpileModule(fs.readFileSync(file, "utf8"), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true } }).outputText;
  const module = { exports: {} };
  // Stubs first; any other relative import loads the real module (so new child components don't break this).
  vm.runInThisContext(`(function(require,module,exports){${source}\n})`, { filename: file })(name => {
    if (deps[name]) return deps[name];
    if (name.endsWith(".css")) return {};
    if (!name.startsWith(".")) return webRequire(name);
    const base = path.resolve(path.dirname(file), name);
    return compile([".tsx", ".ts"].map(ext => base + ext).find(fs.existsSync), deps);
  }, module, module.exports);
  return module.exports;
}
const sockets = [], calls = [];
class Socket {
  static OPEN = 1;
  readyState = 1;
  sent = [];
  constructor() { sockets.push(this); }
  send(text) { this.sent.push(JSON.parse(text)); }
  close() {}
  emit(value) { this.onmessage({ data: JSON.stringify(value) }); }
}
global.WebSocket = Socket;
global.CustomEvent = window.CustomEvent;
// jsdom lays nothing out: the test says when the list's height changed.
let resized;
global.ResizeObserver = class { constructor(fn) { resized = fn; } observe() {} disconnect() {} };
window.prompt = () => "Synthetic reason";
const message = (id, body, extra = {}) => ({ id, seq: Number(id), author: { username: "Writer", display_name: "Writer" }, body, created_at: "2026-10-04T12:00:00Z", role: null, mentions: [], reply: null, ...extra });
const first = message("1", "<img src=x onerror=alert(1)> @Viewer @Unknown hi@Viewer @@Viewer", { role: "owner", mentions: ["Viewer"] });
const second = message("2", "reply", { role: "moderator", reply: { id: "1", username: "Writer", body: first.body } });
const third = message("3", "staff", { role: "staff" });
let snapshot = { messages: [first, second, third], pinned: second };
global.fetch = async (url, options = {}) => {
  const body = options.body ? JSON.parse(options.body) : null;
  calls.push({ url, method: options.method, body });
  let data;
  if (url.endsWith("/moderation")) data = { role: "owner" };
  else if (url.endsWith("/outside-emotes") || url.startsWith("/api/emotes/signatures")) data = { emotes: [] };
  else if (url === "/api/me/linked-chat/status") data = { accounts: [] };
  else if (url.endsWith("/commands")) data = { commands: [], bot: "" };
  else if (url.endsWith("/pin")) data = { pinned: body.message_id ? message(body.message_id, "new pin") : null };
  else if (options.method === "POST") data = { message: message(body.id, body.body) };
  else data = snapshot;
  return { ok: true, status: 200, json: async () => structuredClone(data) };
};
const client = compile("apps/web/lib/client-api.ts");
const { Chat } = compile("apps/web/components/Chat.tsx", {
  "../lib/client-api": client,
  "next/link": ({ children, ...props }) => React.createElement("a", props, children),
  "./Report": { ReportButton: () => null, TakeDownLink: () => null },
  "./Emote": compile("apps/web/components/Emote.tsx"),
  "./GifPicker": compile("apps/web/components/GifPicker.tsx"),
  "./FactionIdentity": { Crest: () => null },
  "./Guilds": { GuildChatBadge: () => null },
  // The dock (emote picker, rewards) has its own page check; this keeps its insert hook.
  "./ChatDock": { ChatDock: ({ emotes, onEmote }) => emotes.map(e => React.createElement("button", { key: e.id, type: "button", "aria-label": `Insert ${e.code}`, onClick: () => onEmote(e.code) })) },
  "./Rewards": { Rewards: () => null },
  "../styles/teams.css": {},
  "../lib/types": { subBadge: months => `${months} months` },
});
const root = createRoot(document.getElementById("root"));
const click = async node => { assert.ok(node); await act(async () => node.click()); };
const button = text => [...document.querySelectorAll("button")].find(b => b.textContent === text);
async function draft(value) {
  await act(async () => {
    const node = document.querySelector("textarea");
    Object.getOwnPropertyDescriptor(dom.window.HTMLTextAreaElement.prototype, "value").set.call(node, value);
    node.dispatchEvent(new Event("input", { bubbles: true }));
  });
}
(async () => {
  try {
    await act(async () => root.render(React.createElement(Chat, { username: "Streamer", account: "Viewer" })));
    const list = document.querySelector(".chat-messages");
    Object.defineProperties(list, { scrollHeight: { value: 900 }, clientHeight: { value: 200 } });
    list.scrollTop = 0; resized();
    assert.equal(list.scrollTop, 900, "A list that changes height stays at the newest message");
    list.scrollTop = 100;
    await act(async () => list.dispatchEvent(new window.Event("scroll", { bubbles: true })));
    resized();
    assert.equal(list.scrollTop, 100, "unless the reader scrolled up");
    list.scrollTop = 900;
    await act(async () => list.dispatchEvent(new window.Event("scroll", { bubbles: true })));
    const socket = sockets.at(-1);
    await act(async () => { socket.onopen(); socket.emit({ type: "snapshot", ...snapshot }); });
    assert.equal(document.querySelector("img"), null, "Message and quote markup stays text");
    assert.equal(document.querySelectorAll("mark").length, 1, "Only the real mention highlights; emails and unknown accounts do not");
    assert.equal(document.querySelector("mark").textContent, "@Viewer");
    assert.deepEqual([...document.querySelectorAll(".badge")].map(n => n.textContent), ["Broadcaster", "Moderator", "Staff"]);
    assert.match(document.querySelector('[aria-label="Pinned message"]').textContent, /reply/);
    // One role a line, the Founder number inside the supporter badge, and a loyalty rank from Regular up.
    await act(async () => socket.emit({ type: "snapshot", messages: [
      message("1", "all", { role: "moderator", editor: true, vip: true, loyalty: 3, creator_tier: 2, sub: { tier: 1, months: 6 }, supporter: { tier: "greycloak", months: 2, founder: 12 } }),
      message("2", "new", { editor: true, vip: true, loyalty: 0 }),
      message("3", "own", { role: "owner", loyalty: 4 }),
    ], pinned: null }));
    const shownBadges = [...document.querySelectorAll(".chat-messages > li")].map(li => [...li.querySelectorAll(".badge")].map(n => n.title || n.textContent));
    assert.deepEqual(shownBadges, [
      ["Moderator", "Tier 1 subscriber", "Greycloak supporter, 2 months, Founder #012", "Veteran: loyalty rank in this channel"],
      ["Can change this stream's title and category"],
      ["Broadcaster"],
    ]);
    await act(async () => socket.emit({ type: "snapshot", ...snapshot }));
    await click(button("Reply"));
    assert.equal(document.activeElement, document.querySelector("textarea"), "Reply focuses the labelled input");
    await draft("answer");
    await act(async () => document.querySelector("form").dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })));
    assert.equal(socket.sent.at(-1).reply_to, "1");
    assert.equal(socket.sent.at(-1).body, "answer");
    // The draft and reply clear only once the server acks the send.
    const sent = socket.sent.at(-1);
    await act(async () => socket.emit({ type: "ack", id: sent.id, message: message(sent.id, sent.body, { seq: 4 }) }));
    assert.ok(!document.querySelector(".chat-reply-draft"), "reply draft clears on ack");
    await act(async () => socket.emit({ type: "delete", id: "1" }));
    assert.equal(document.querySelectorAll(".chat-quote").length, 2);
    for (const quote of document.querySelectorAll(".chat-quote")) assert.equal(quote.textContent, "Message deleted");
    assert.ok(!document.body.textContent.includes("onerror"), "Deletion redacts the pinned quote too");
    await act(async () => socket.emit({ type: "delete", id: "2" }));
    assert.equal(document.querySelector('[aria-label="Pinned message"]'), null);
    await click(button("Pin"));
    assert.equal(calls.at(-1).body.message_id, "3");
    assert.equal(calls.at(-1).body.reason, "", "pins need no reason");
    await click(button("Unpin"));
    assert.equal(calls.at(-1).body.message_id, null);
    await draft("New pinned text");
    await click(button("Send and pin"));
    assert.equal(calls.at(-2).method, "POST");
    assert.equal(calls.at(-2).body.body, "New pinned text");
    assert.equal(calls.at(-1).body.message_id, calls.at(-2).body.id);

    // A reconnect snapshot includes a pin outside the 100-message history; HTTP fallback does too.
    snapshot = { messages: [], pinned: first };
    await act(async () => socket.emit({ type: "snapshot", ...snapshot }));
    assert.match(document.querySelector('[aria-label="Pinned message"]').textContent, /@Viewer/);
    await act(async () => root.render(React.createElement(Chat, { key: "guest", username: "Streamer", account: null })));
    await act(async () => sockets.at(-1).onclose({ code: 1006 }));
    assert.ok(document.querySelector('[aria-label="Pinned message"]'));
    assert.equal(button("Unpin"), undefined);
    assert.equal(document.querySelector("textarea"), null);
    const emote = { id: "emote-1", code: "Wave", image: { "28": "/28.webp", "56": "/56.webp", "112": "/112.webp" } };
    snapshot = { messages: [message("4", "Wave wave Wave! :Wave: XWave @Wave\nWave\tWave <img src=x> @Viewer", { mentions: ["Viewer"] })], pinned: null, emotes: [emote] };
    await act(async () => root.render(React.createElement(Chat, { key: "emotes", username: "Streamer", account: "Viewer" })));
    const live = sockets.at(-1);
    await act(async () => { live.onopen(); live.emit({ type: "snapshot", ...snapshot }); });
    assert.equal(document.querySelectorAll(".chat-body img").length, 3, "Exact case-sensitive whitespace tokens only");
    assert.equal(document.querySelector(".chat-body img").alt, "Wave");
    assert.equal(document.querySelector("mark").textContent, "@Viewer", "Mention matching is preserved");
    assert.match(document.querySelector(".chat-body").textContent, /wave Wave! :Wave: XWave @Wave/);
    await click(document.querySelector('[aria-label="Insert Wave"]'));
    assert.equal(document.querySelector("textarea").value, "Wave ");
    assert.equal(document.activeElement, document.querySelector("textarea"));
    // Board events, game control among them, go on to the board.
    const boards = [];
    window.addEventListener("sver:board", e => boards.push(e.detail));
    await act(async () => live.emit({ type: "game_control", on: true }));
    assert.deepEqual(boards, [{ channel: "streamer", event: { type: "game_control", on: true } }]);
    await act(async () => live.emit({ type: "emotes", emotes: [] }));
    assert.equal(document.querySelectorAll("img").length, 0, "Removal drops the catalog and renders original codes as text");
    assert.match(document.querySelector(".chat-body").textContent, /^Wave wave/);
    await act(async () => live.emit({ type: "snapshot", messages: snapshot.messages, pinned: null, emotes: [] }));
    assert.equal(document.querySelectorAll("img").length, 0, "A different channel catalog cannot reuse old emotes");
    // GIFs: a still frame until tapped (never autoplay), the GIF button only when the snapshot allows it.
    assert.equal(button("GIF"), undefined, "No GIF button without access");
    const gif = { slug: "s", still: "https://static.klipy.com/still.jpg", play: "https://static.klipy.com/play.webp", width: 220, height: 124 };
    window.matchMedia = () => ({ matches: true });
    await act(async () => live.emit({ type: "snapshot", messages: [message("5", "GIF: Victory", { gif })], pinned: null, emotes: [], gifs: { key: "k", who: "everyone" } }));
    const still = document.querySelector(".chat-gif img");
    assert.equal(still.getAttribute("src"), gif.still);
    await act(async () => document.querySelector(".chat-gif").dispatchEvent(new window.MouseEvent("mouseover", { bubbles: true })));
    assert.equal(still.getAttribute("src"), gif.still, "Reduced motion: hovering doesn't play");
    await click(document.querySelector(".chat-gif"));
    assert.equal(document.querySelector(".chat-gif img").getAttribute("src"), gif.play, "A tap plays it");
    assert.equal(document.querySelector(".chat-gif").getAttribute("aria-label"), "Victory, playing");
    assert.ok([...document.querySelectorAll("button")].some(b => b.textContent === "GIF"), "GIF button with access");
    // A new stream clears the chat, even for a reader who had scrolled up; an ordinary reload keeps their lines.
    const old = [message("11", "old one"), message("12", "old two")];
    const lines = () => [...document.querySelectorAll(".chat-body")].map(n => n.textContent);
    for (const [how, clear] of [
      ["as it starts", async ws => ws.emit({ type: "snapshot", starts_after: 20, messages: [], pinned: null })],
      ["after a dropped connection", async ws => {
        // Run the page's delayed reconnect now; the new socket opens with the server's snapshot.
        const wait = global.setTimeout;
        let reconnect;
        global.setTimeout = fn => { reconnect = fn; };
        try { ws.onclose({ code: 1006 }); } finally { global.setTimeout = wait; }
        reconnect();
        assert.notEqual(sockets.at(-1), ws);
        sockets.at(-1).onopen();
        sockets.at(-1).emit({ type: "snapshot", ...snapshot });
      }],
    ]) {
      snapshot = { starts_after: 10, messages: old, pinned: null };
      await act(async () => root.render(React.createElement(Chat, { key: how, username: "Streamer", account: null })));
      const ws = sockets.at(-1);
      await act(async () => { ws.onopen(); ws.emit({ type: "snapshot", ...snapshot }); });
      const box = document.querySelector(".chat-messages");
      Object.defineProperties(box, { scrollHeight: { value: 900 }, clientHeight: { value: 200 } });
      box.scrollTop = 100;
      await act(async () => box.dispatchEvent(new window.Event("scroll", { bubbles: true })));
      await act(async () => ws.emit({ type: "message", message: message("13", "newest") }));
      assert.ok(button("New messages below"), "Scrolled up, a button says there are newer messages");
      await act(async () => ws.emit({ type: "snapshot", starts_after: 10, messages: [message("13", "newest")], pinned: null }));
      assert.deepEqual(lines(), ["old one", "old two", "newest"], "The same stream reloaded keeps a scrolled-up reader's lines");
      snapshot = { starts_after: 20, messages: [], pinned: null };
      await act(async () => clear(ws));
      assert.deepEqual(lines(), [], `A new stream clears the chat ${how}`);
      assert.equal(button("New messages below"), undefined);
    }
    console.log("Chat UI passed: mentions/replies/pins/badges, emote exact tokens/case/escaping, insertion, catalog removal, reconnect, HTTP fallback, GIF stills and a fresh chat each stream.");
  } finally {
    await act(async () => root.unmount());
    dom.window.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
