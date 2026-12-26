import assert from "node:assert/strict";
import test from "node:test";
import { obsAuth, peaks, Voice } from "./obs-mic.ts";

/** Feeds one level every 50 ms for `seconds`; how many reactions it saw. */
function feed(voice: Voice, clock: { t: number }, peak: number, seconds: number) {
  let seen = 0;
  for (let i = 0; i < seconds * 20; i++) if (voice.level(peak, clock.t += 0.05)) seen++;
  return seen;
}

test("a shout over the usual voice is one reaction; a knock or talking after silence is none", () => {
  const voice = new Voice(), clock = { t: 0 };
  assert.equal(feed(voice, clock, 0, 60), 0);
  assert.equal(voice.hearing(clock.t), false, "a silent mic is not listened to");
  assert.equal(feed(voice, clock, 0.4, 60), 0, "talking for the first time");
  assert.equal(voice.hearing(clock.t), true);
  assert.equal(feed(voice, clock, 1, 0.1), 0, "a knock");
  assert.equal(feed(voice, clock, 0.4, 10), 0);
  assert.equal(feed(voice, clock, 0.95, 4), 1);
  feed(voice, clock, 0, 601);
  assert.equal(voice.hearing(clock.t), false, "muted for 10 minutes");
});

test("a muted source is not a quiet one", () => {
  const levels = peaks([{ inputName: "Mic", inputLevelsMul: [[0, 0, 0.4], [0, 0, 0.3]] }, { inputName: "Gated", inputLevelsMul: [[0, 0, 0]] }, { inputName: "Game", inputLevelsMul: [[0.1, 0.2, 0.4], [0.1, 0.3, 0.4]] }]);
  assert.deepEqual([...levels], [["Mic", null], ["Gated", 0], ["Game", 0.3]]);
});

test("OBS's password check", async () => {
  // The example in obs-websocket's protocol description.
  assert.equal(await obsAuth("supersecretpassword", "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=", "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY="), "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
});
