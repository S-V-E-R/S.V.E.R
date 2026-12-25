import assert from "node:assert/strict";
import test from "node:test";
import { linkProblem } from "./beacon-link.ts";

const refused = (status: number, error: string) => ({ ok: false as const, status, error });

test("a linked Beacon plays when the server returns that Beacon", () => {
  assert.equal(linkProblem("b1", { ok: true, data: { beacon: { id: "b1", mature: false } } }, false), null);
  assert.equal(linkProblem("b1", { ok: true, data: { beacon: { id: "b1", mature: false } } }, true), null);
});

test("an 18+ Beacon gets a message, signed in or out, and never asks for a confirmation the app lacks", () => {
  const signedIn = linkProblem("b1", { ok: true, data: { beacon: { id: "b1", mature: true } } }, true);
  const guest = linkProblem("b1", refused(403, "Confirm that you are 18 or older to watch."), false);
  assert.equal(signedIn?.title, "This Beacon is 18+");
  assert.deepEqual(guest, signedIn);
});

test("a signed-in viewer who is refused sees the server's reason", () => {
  assert.equal(linkProblem("b1", refused(403, "This Beacon is unavailable."), true)?.body, "This Beacon is unavailable.");
});

test("a missing Beacon, or an answer that isn't a Beacon, is not available", () => {
  assert.equal(linkProblem("gone", refused(404, "Not found."), false)?.title, "This Beacon isn't available");
  assert.equal(linkProblem("feed", { ok: true, data: {} }, false)?.title, "This Beacon isn't available");
});

test("only a failed request offers another try", () => {
  assert.equal(linkProblem("b1", refused(0, "The service could not be reached. Please try again."), false)?.retry, true);
  assert.equal(linkProblem("b1", refused(503, "Busy."), true)?.retry, true);
  assert.equal(linkProblem("b1", refused(404, "Not found."), true)?.retry, false);
});
