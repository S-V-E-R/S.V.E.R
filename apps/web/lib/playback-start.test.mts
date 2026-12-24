import assert from "node:assert/strict";
import test from "node:test";
import { DROP_WINDOW, arriving, dropSince, held, startPlaying, stuck, transports } from "./playback-start.ts";

type Play = () => Promise<void>;
/** A video element whose play() calls answer in turn: "ok", "refused" or "pending" (never settles). */
function media(...answers: ("ok" | "refused" | "pending")[]) {
  const element = { muted: false, plays: 0, play: (() => {
    const answer = answers[element.plays++] ?? "pending";
    if (answer === "ok") return Promise.resolve();
    if (answer === "refused") return Promise.reject(new Error("NotAllowedError"));
    return new Promise<void>(() => {});
  }) as Play };
  return element;
}
function deferred<T>() {
  let resolve!: (value: T) => void, reject!: (error: Error) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  promise.catch(() => {});
  return { promise, resolve, reject };
}
const never = new Promise<never>(() => {});

test("plays when play() and the playing event both arrive", async () => {
  const started = deferred<void>();
  const result = startPlaying(media("ok"), started.promise, never, () => assert.fail("not muted"));
  started.resolve();
  assert.equal(await result, true);
});

test("the startup timeout applies while play() waits for a first frame that never comes", async () => {
  const started = deferred<void>();
  const element = media("pending");
  const result = startPlaying(element, started.promise, never, () => {});
  started.reject(new Error("timeout"));
  await assert.rejects(result, /timeout/);
});

test("a dropped transport also ends a start that is still waiting", async () => {
  const dropped = deferred<never>();
  const result = startPlaying(media("pending"), deferred<void>().promise, dropped.promise, () => {});
  dropped.reject(new Error("transport"));
  await assert.rejects(result, /transport/);
});

test("autoplay with sound refused: starts muted and says so", async () => {
  const started = deferred<void>();
  const element = media("refused", "ok");
  let autoMuted = false;
  const result = startPlaying(element, started.promise, never, () => { autoMuted = true; });
  started.resolve();
  assert.equal(await result, true);
  assert.equal(element.muted, true);
  assert.equal(autoMuted, true);
});

test("muted autoplay refused too: stays loaded behind Play, no timeout", async () => {
  const started = deferred<void>();
  const result = startPlaying(media("refused", "refused"), started.promise, never, () => {});
  assert.equal(await result, false);
  started.reject(new Error("timeout"));
});

test("a refusal after the start was given up leaves the element alone", async () => {
  const started = deferred<void>();
  const first = deferred<void>();
  const element = { muted: false, plays: 0, play() { this.plays++; return first.promise; } };
  const result = startPlaying(element, started.promise, never, () => assert.fail("not muted"));
  started.reject(new Error("timeout"));
  await assert.rejects(result, /timeout/);
  // The next transport's load aborts the pending play().
  first.reject(new Error("AbortError"));
  await new Promise(resolve => setTimeout(resolve, 0));
  assert.equal(element.muted, false);
  assert.equal(element.plays, 1);
});

test("a viewer who had paused stays paused: loaded, never played for them", async () => {
  const started = deferred<void>();
  const element = media("ok");
  const result = startPlaying(element, started.promise, never, () => assert.fail("not muted"), () => true);
  started.resolve();
  assert.equal(await result, true);
  assert.equal(element.plays, 0);
});

test("pausing before the first picture isn't a refused autoplay: not played again, muted", async () => {
  let paused = false;
  const pending = deferred<void>();
  const element = { muted: false, plays: 0, play() { this.plays++; return pending.promise; } };
  const result = startPlaying(element, deferred<void>().promise, never, () => assert.fail("not muted"), () => paused);
  paused = true;
  pending.reject(new Error("AbortError"));
  assert.equal(await result, false);
  assert.equal(element.plays, 1);
  assert.equal(element.muted, false);
});

test("a pause holds through every restart of that broadcast in that player", () => {
  const video = {};
  assert.equal(held({ media: video, broadcast: "a" }, video, "a"), true, "no drop needed");
  assert.equal(held({ media: video, broadcast: "a" }, video, "b"), false, "a new broadcast plays");
  assert.equal(held({ media: video, broadcast: "a" }, {}, "a"), false, "a new player plays");
  assert.equal(held(null, null, "a"), false, "never paused");
});

test("while the streamer is away only one transport is tried", () => {
  assert.deepEqual(transports("webrtc", false, "hls"), ["webrtc", "hls"]);
  assert.deepEqual(transports("hls", false, null), ["hls", "webrtc"]);
  assert.deepEqual(transports("webrtc", true, "webrtc"), ["webrtc"]);
  assert.deepEqual(transports("webrtc", true, "hls"), ["hls"], "this network blocks WebRTC");
  assert.deepEqual(transports("webrtc", true, null), ["webrtc"]);
  assert.deepEqual(transports("hls", true, "webrtc"), ["hls"], "captions turned on meanwhile");
});

test("over WebRTC the clock running on isn't media arriving", () => {
  const rtc = (time: number, frames: number, bytes: number) => ({ time, rtc: { frames, bytes } });
  assert.equal(arriving(rtc(10, 300, 5000), rtc(13, 390, 9000), true), true, "healthy");
  assert.equal(arriving(rtc(10, 300, 5000), rtc(13, 300, 5000), true), false, "frozen");
  assert.equal(arriving(rtc(10, 300, 5000), rtc(13, 300, 9000), true), false, "picture frozen, sound still coming");
  assert.equal(arriving(rtc(10, 300, 5000), rtc(13, 300, 9000), false), true, "nobody looking: pictures may stop");
  assert.equal(arriving(rtc(10, 300, 5000), rtc(13, 300, 5000), false), false, "nobody looking, nothing arriving");
  assert.equal(arriving(rtc(10, 0, 5000), rtc(13, 0, 9000), true), true, "sound only");
});

test("over HLS the clock only moves while media plays", () => {
  assert.equal(arriving({ time: 10 }, { time: 13 }, true), true);
  assert.equal(arriving({ time: 10 }, { time: 10 }, true), false);
});

test("a still picture asks the server first, waits while the streamer is away, then restarts", () => {
  const rtc = { time: 13, rtc: { frames: 300, bytes: 5000 } };
  assert.equal(stuck(3000, rtc, false, false, false), "wait");
  // A drop no poll saw.
  assert.equal(stuck(6000, rtc, false, false, false), "ask");
  assert.equal(stuck(9000, rtc, false, false, true), "restart");
  assert.equal(stuck(9000, rtc, true, true, true), "ask", "still away");
});

test("a slow HLS connection is left alone; one still stuck after a drop restarts", () => {
  assert.equal(stuck(30000, { time: 10 }, false, false, true), "wait");
  assert.equal(stuck(9000, { time: 10 }, true, true, false), "wait", "still away: the regular poll is enough");
  assert.equal(stuck(9000, { time: 10 }, true, false, false), "ask");
  assert.equal(stuck(9000, { time: 10 }, true, false, true), "restart");
});

test("a drop is retried for the whole reconnect window, then offers Retry", () => {
  let since = dropSince(null, true, 0);
  // Refused or missing playlists all through the drop.
  for (let now = 3_000; now < DROP_WINDOW; now += 3_000) {
    since = dropSince(since, false, now);
    assert.equal(since, 0, `still trying after ${now} ms`);
  }
  assert.equal(dropSince(since, false, DROP_WINDOW), null);
});

test("each word from the server that the streamer is reconnecting starts the window again", () => {
  const since = dropSince(0, true, 80_000);
  assert.equal(dropSince(since, false, 120_000), 80_000);
});

test("a stream that never played isn't a drop", () => {
  assert.equal(dropSince(null, false, 1_000), null);
});
