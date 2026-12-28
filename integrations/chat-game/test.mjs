// Tests the chat game against a fake S.V.E.R: node chat-game/test.mjs
import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Race, run } from "./chat-game.mjs";
import { serve } from "../test/ws-server.mjs";

const line = (id, name, body) => ({ author: { id, username: name, display_name: name }, body });
const race = new Race("host", () => 0);
assert.equal(race.chat(line("host", "Streamer", "!start")), "Nobody has joined yet. Type !play to join.");
race.chat(line("a", "Ann", "!play"));
race.chat(line("a", "AnnRenamed", " !PLAY 7"));
race.chat(line("b", "Bo", "!play"));
race.chat({ ...line("c", "Cy", "!play"), outside: { platform: "twitch" } });
race.chat({ author: { username: null }, body: "!play" });
race.chat(line("d", "Di", "!playing"));
assert.deepEqual([...race.players], [["a", "AnnRenamed"], ["b", "Bo"]], "one entry a person, S.V.E.R accounts only");
assert.equal(race.chat(line("b", "Bo", "!start")), null, "only the streamer starts");
assert.equal(race.chat(line("host", "Streamer", "!start")), "Winner: AnnRenamed, against 1 other! Wins so far: 1.");
assert.equal(race.players.size, 0);
race.chat(line("a", "Ann3", "!play"));
assert.equal(race.chat(line("host", "Streamer", "!start")), "Winner: Ann3, against 0 others! Wins so far: 2.", "wins follow a rename");
race.chat(line("e", "!giveaway end", "!play"));
assert.ok(!race.chat(line("host", "Streamer", "!start")).startsWith("!"), "a name can't run a command as the streamer");

// End to end: subscribes, takes joins, posts the winner, and subscribes again after a drop.
const calls = [];
let socket;
const server = await serve((s, request) => {
  socket = s;
  assert.equal(request.url, "/api/events?client_id=client&access_token=access-1");
  s.on("message", text => calls.push(JSON.parse(text)));
}, (request, response) => {
  assert.equal(request.url, "/api/v1/me");
  response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify({ id: "host", username: "Streamer" }));
});
const tokensPath = join(mkdtempSync(join(tmpdir(), "sver-chat-game-")), "tokens.json");
writeFileSync(tokensPath, JSON.stringify({ access: "access-1", refresh: "refresh-1", expires: Date.now() + 3_600_000 }));
const until = async test => { for (let i = 0; i < 100 && !test(); i++) await new Promise(r => setTimeout(r, 50)); assert.ok(test()); };
const game = await run("client", { tokensPath, origin: `http://127.0.0.1:${server.port}`, pick: () => 0 });
try {
  await until(() => calls.length === 1);
  assert.deepEqual(calls[0].params, { topics: ["chat:streamer"] });
  const say = message => socket.send(JSON.stringify({ type: "event", topic: "chat:streamer", data: { type: "message", message } }));
  socket.send(JSON.stringify({ type: "event", topic: "chat:streamer", data: { type: "delete", id: "x" } }));
  say(line("a", "Ann", "!play"));
  say(line("host", "Streamer", "!start"));
  await until(() => calls.length === 2);
  assert.equal(calls[1].method, "send");
  assert.equal(calls[1].params.channel, "Streamer");
  assert.equal(calls[1].params.body, "Winner: Ann, against 0 others! Wins so far: 1.");
  socket.close();
  await until(() => calls.length === 3);
  assert.equal(calls[2].method, "subscribe");
} finally {
  game.stop();
  server.close();
}
console.log("chat-game: ok");
