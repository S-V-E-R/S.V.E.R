import assert from "node:assert/strict";
import test from "node:test";
import { obsAuth, peaks, Voice, type Reaction } from "./obs-mic.ts";

/** Feeds levels every 50 ms for `seconds`; the reactions seen. `talk` gives the voice's peak at a time. */
function feed(voice: Voice, clock: { t: number }, talk: number | ((t: number) => number), game: number, seconds: number) {
  const seen: Reaction[] = [];
  for (let i = 0; i < seconds * 20; i++) {
    clock.t += 0.05;
    const reaction = voice.level(typeof talk === "number" ? talk : talk(clock.t), game, clock.t);
    if (reaction) seen.push(reaction);
  }
  return seen;
}
/** Speech: words and pauses, some sentences louder than others (about 3 dB either way). */
const speech = (t: number) => t % 1.5 > 1.1 ? 0.01 : 0.3 * 10 ** (3 * Math.sin(t / 7) / 20);

test("a shout over the usual voice is one reaction; ordinary talk, a knock or silence is none", () => {
  const voice = new Voice(), clock = { t: 0 };
  assert.equal(feed(voice, clock, 0, 0.1, 60).length, 0);
  assert.equal(voice.hearing(clock.t), false, "a silent mic is not listened to");
  assert.equal(feed(voice, clock, speech, 0.1, 300).length, 0, "talking");
  assert.equal(voice.hearing(clock.t), true);
  assert.equal(feed(voice, clock, 1, 0.1, 0.1).length, 0, "a knock");
  assert.equal(feed(voice, clock, speech, 0.1, 20).length, 0);
  const [shout, ...more] = feed(voice, clock, 0.95, 0.1, 4).concat(feed(voice, clock, speech, 0.1, 10));
  assert.equal(more.length, 0);
  assert.ok(shout.voice >= 3 && shout.game < 2, JSON.stringify(shout));
  feed(voice, clock, 0, 0.1, 601);
  assert.equal(voice.hearing(clock.t), false, "quiet for 10 minutes");
});

test("the game getting loud just before is part of the reaction, and none by itself", () => {
  const voice = new Voice(), clock = { t: 0 };
  feed(voice, clock, speech, 0.1, 120);
  assert.equal(feed(voice, clock, speech, 0.6, 3).length, 0, "the streamer isn't bothered");
  const [shout] = feed(voice, clock, 0.95, 0.1, 4).concat(feed(voice, clock, speech, 0.1, 5));
  assert.ok(shout.game >= 2, JSON.stringify(shout));
});

test("a yell seconds after a raised voice still counts, and nothing does in the first 30 seconds", () => {
  const voice = new Voice(), clock = { t: 0 };
  feed(voice, clock, speech, 0.1, 20);
  assert.equal(feed(voice, clock, 0.95, 0.1, 4).length, 0, "still learning");
  feed(voice, clock, speech, 0.1, 300);
  const raised = feed(voice, clock, 0.6, 0.1, 3).concat(feed(voice, clock, speech, 0.1, 5));
  const yell = feed(voice, clock, 1, 0.1, 3).concat(feed(voice, clock, speech, 0.1, 5));
  assert.deepEqual([raised.length, yell.length], [1, 1]);
  assert.ok(yell[0].voice > raised[0].voice);
});

test("a muted source is not a quiet one", () => {
  const levels = peaks([{ inputName: "Mic", inputLevelsMul: [[0, 0, 0.4], [0, 0, 0.3]] }, { inputName: "Gated", inputLevelsMul: [[0, 0, 0]] }, { inputName: "Game", inputLevelsMul: [[0.1, 0.2, 0.4], [0.1, 0.3, 0.4]] }]);
  assert.deepEqual([...levels], [["Mic", null], ["Gated", 0], ["Game", 0.3]]);
});

test("OBS's password check", async () => {
  // The example in obs-websocket's protocol description.
  assert.equal(await obsAuth("supersecretpassword", "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=", "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY="), "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
});
