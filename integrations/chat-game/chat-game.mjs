#!/usr/bin/env node
// A small game S.V.E.R chat plays (docs/DEVELOPER_PLATFORM.md §2, "Chat games"): viewers type !play
// to join, the streamer types !start, and the game posts the winner in chat. It is the example for
// "Chat games" on sver.tv/developers. No dependencies: Node 22 or newer.
//
//   node chat-game.mjs YOUR_CLIENT_ID
//
// The streamer signs in once with a code at sver.tv/go. The sign-in is kept in chat-game.tokens.json.
import { randomInt, randomUUID } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { Sver, ORIGIN } from "../streamdeck/tv.sver.streamdeck.sdPlugin/bin/sver.mjs";

export const SCOPES = "user:read chat:write";
const log = (...parts) => console.log(new Date().toISOString(), ...parts);

const PLATFORMS = { twitch: "Twitch", youtube: "YouTube", kick: "Kick" };
/** Who typed a message: a permanent ID to keep and a name to show, or null for the channel's bot. */
export function player({ author, outside }) {
  if (!outside) return author?.id ? { id: author.id, name: author.display_name ?? author.username } : null;
  // From the streamer's linked Twitch, YouTube or Kick chat: no S.V.E.R account, but that platform's
  // permanent ID. If your game already reads that platform's chat itself, return null here, or its
  // players join twice.
  const platform = PLATFORMS[outside.platform];
  if (!platform || !outside.sender_id) return null;
  // S.V.E.R doesn't filter these names, and the game posts them as the streamer: no links or mentions.
  const name = (outside.name ?? "").replace(/[@.:/]+/g, " ").trim() || "Someone";
  return { id: `${outside.platform}:${outside.sender_id}`, name: `${name} (${platform})` };
}

/** One round at a time. `chat(message)` returns what to say in chat, or null. */
export class Race {
  /** `streamer` is the streamer's permanent ID; `pick(n)` returns 0 to n-1. */
  constructor(streamer, pick = randomInt) {
    Object.assign(this, { streamer, pick });
    this.players = new Map(); // permanent ID -> name to show
    this.wins = new Map(); // permanent ID -> wins; a real game would save these
  }
  chat(message) {
    const who = player(message);
    if (!who) return null;
    const command = message.body.trim().split(/\s+/)[0].toLowerCase();
    if (command === "!play") {
      // Keyed by ID, never by name: names can change, and an old one can go to someone else.
      this.players.set(who.id, who.name);
      return null;
    }
    if (command !== "!start" || who.id !== this.streamer) return null;
    if (this.players.size === 0) return "Nobody has joined yet. Type !play to join.";
    const [id, name] = [...this.players][this.pick(this.players.size)];
    const raced = this.players.size;
    this.players.clear();
    this.wins.set(id, (this.wins.get(id) ?? 0) + 1);
    // Never start a line with a player's name: it is posted as the streamer, and a player named
    // "!giveaway end" would run that command.
    return `Winner: ${name}, against ${raced - 1} other${raced === 2 ? "" : "s"}! Wins so far: ${this.wins.get(id)}.`;
  }
}

/** Signs in if needed, follows the streamer's chat and plays until `stop()`. Reconnects with backoff. */
export async function run(clientId, { tokensPath, origin = ORIGIN, pick, fetch = globalThis.fetch } = {}) {
  const tokens = tokensPath && existsSync(tokensPath) ? JSON.parse(readFileSync(tokensPath, "utf8")) : null;
  const sver = new Sver({ tokens, fetch, origin, clientId, scopes: SCOPES, save: t => tokensPath && writeFileSync(tokensPath, JSON.stringify(t), { mode: 0o600 }) });
  if (!sver.tokens) {
    const { code, url, done } = await sver.signIn();
    log(`Sign in: open ${url} and approve code ${code}.`);
    await done;
  }
  const me = await sver.call("GET", "/api/v1/me");
  const race = new Race(me.id, pick);
  const topic = `chat:${me.username.toLowerCase()}`;
  let stopped = false, ws = null, wait = 1000, retry;
  const connect = async () => {
    let access;
    try {
      access = await sver.access();
    } catch (error) {
      log(error.message);
      if (sver.tokens) again(); // A network error; without tokens the sign-in ended.
      return;
    }
    if (stopped) return;
    ws = new WebSocket(`${origin.replace(/^http/, "ws")}/api/events?client_id=${encodeURIComponent(clientId)}&access_token=${encodeURIComponent(access)}`);
    const call = (id, method, params) => ws.send(JSON.stringify({ type: "method", id, method, params }));
    ws.onopen = () => {
      wait = 1000;
      call("subscribe", "subscribe", { topics: [topic] });
    };
    ws.onmessage = ({ data }) => {
      const message = JSON.parse(data);
      if (message.type === "reply" && message.error) log(message.error);
      if (message.type === "reply" && message.result?.subscribed?.includes(topic)) log(`Playing in @${me.username}'s chat. Viewers type !play; you type !start.`);
      if (message.type !== "event" || message.data.type !== "message") return;
      const say = race.chat(message.data.message);
      if (say) call("say", "send", { channel: me.username, id: randomUUID(), body: say });
    };
    ws.onclose = again;
  };
  const again = () => {
    if (stopped) return;
    retry = setTimeout(() => void connect(), wait);
    wait = Math.min(wait * 2, 30_000);
  };
  await connect();
  return { race, stop() { stopped = true; clearTimeout(retry); ws?.close(); } };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  if (!process.argv[2]) {
    console.error("Usage: node chat-game.mjs YOUR_CLIENT_ID");
    process.exit(1);
  }
  await run(process.argv[2], { tokensPath: "chat-game.tokens.json" });
}
