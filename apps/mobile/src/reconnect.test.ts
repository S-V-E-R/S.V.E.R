import assert from "node:assert/strict";
import test from "node:test";
import { DROP_WINDOW, dropSince } from "./reconnect.ts";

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
