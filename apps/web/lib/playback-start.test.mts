import assert from "node:assert/strict";
import test from "node:test";
import { startPlaying } from "./playback-start.ts";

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
