import assert from "node:assert/strict";
import test from "node:test";
import { linkProblem } from "./beacon-link.ts";

const refused = (status: number, error: string) => ({ ok: false as const, status, error });

test("a linked Beacon plays when the server returns that Beacon, 18+ or not", () => {
  for (const mature of [false, true]) {
    const data = { beacon: { id: "b1", mature } };
    assert.equal(linkProblem("b1", { ok: true, data }), null);
  }
});

test("a guest is offered Log in for an 18+ Beacon, never a confirmation the app lacks", () => {
  const guest = linkProblem("b1", refused(403, "Confirm that you are 18 or older to watch."));
  assert.equal(guest?.title, "This Beacon is 18+");
  assert.equal(guest?.login, true);
  assert.doesNotMatch(guest?.body ?? "", /confirm/i);
});

test("a signed-in viewer who is refused sees the server's reason", () => {
  for (const reason of ["This Beacon is unavailable.", "This Beacon is for viewers aged 18 and over."]) {
    assert.deepEqual(linkProblem("b1", refused(403, reason)), { title: "You can't watch this Beacon", body: reason, retry: false });
  }
});

test("a missing Beacon, or an answer that isn't a Beacon, is not available", () => {
  assert.equal(linkProblem("gone", refused(404, "Not found."))?.title, "This Beacon isn't available");
  assert.equal(linkProblem("feed", { ok: true, data: {} })?.title, "This Beacon isn't available");
});

test("only a failed request offers another try", () => {
  assert.equal(linkProblem("b1", refused(0, "The service could not be reached. Please try again."))?.retry, true);
  assert.equal(linkProblem("b1", refused(503, "Busy."))?.retry, true);
  assert.equal(linkProblem("b1", refused(404, "Not found."))?.retry, false);
});
