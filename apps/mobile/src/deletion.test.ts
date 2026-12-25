import assert from "node:assert/strict";
import test from "node:test";
import type { Result } from "./api.ts";
import { deletionWarnings, erasureNote, loadAffected, scheduleDeletion, type Affected } from "./deletion.ts";

type Call = [method: string, path: string, body: unknown];

const refused = (status: number, error: string): Result<never> => ({ ok: false, status, error });

/** A `send` that records each call and answers from the queue, in order. */
function fake(replies: Result<unknown>[]) {
  const calls: Call[] = [];
  const send = async <T>(method: string, path: string, body?: unknown): Promise<Result<T>> => {
    calls.push([method, path, body]);
    return replies.shift() as Result<T>;
  };
  return { calls, send };
}

// Dates are shown in the local zone. Midday UTC is the same calendar day from UTC-11 to UTC+11.
const due = "2027-01-15T12:00:00Z";
const stops = "stops renewing. You can't use it while deletion is pending, and it ends when the account is erased.";
const usernameLine = "Your username stays reserved for 30 days after the account is erased, then anyone can take it.";

const full: Affected = {
  subs: [
    { username: "alertowner", display_name: "Alert Owner", paid_through: "2027-02-03T12:00:00Z" },
    { username: "plainname", display_name: "", paid_through: "2027-03-01T12:00:00Z" },
  ],
  plan: { tier: "wolfsworn", paid_through: "2027-02-20T12:00:00Z" },
  founder: 7,
  earningsCents: 1234,
  valor: 250,
  adTenths: 1234,
  discord: true,
  partial: false,
};

const empty: Affected = { subs: [], plan: null, founder: null, earningsCents: 0, valor: 0, adTenths: 0, discord: false, partial: false };

test("scheduling confirms the password, then asks for deletion", async () => {
  const { calls, send } = fake([
    { ok: true, data: { confirmed: true } },
    { ok: true, data: { deletion_requested: true, deletion_due: due } },
  ]);
  const result = await scheduleDeletion(send, "correct horse", " 123456 ");
  assert.deepEqual(calls, [
    ["POST", "/api/auth/reauth", { password: "correct horse" }],
    ["POST", "/api/auth/account/delete", { code: "123456" }],
  ]);
  assert.equal(result.ok && result.data.deletion_due, due);
});

test("a refused password stops before the delete call", async () => {
  const wrong = refused(400, "Password is incorrect.");
  const { calls, send } = fake([wrong]);
  assert.deepEqual(await scheduleDeletion(send, "nope", ""), wrong);
  assert.deepEqual(calls, [["POST", "/api/auth/reauth", { password: "nope" }]]);
});

test("a refused delete comes back as it is", async () => {
  const invalid = refused(400, "Invalid or already used authenticator/recovery code.");
  const { calls, send } = fake([{ ok: true, data: { confirmed: true } }, invalid]);
  assert.deepEqual(await scheduleDeletion(send, "correct horse", "000000"), invalid);
  assert.equal(calls.length, 2);
});

test("the warnings read as they do on the website", () => {
  assert.deepEqual(deletionWarnings(full), [
    `Your Alert Owner subscription (paid through February 3, 2027) ${stops}`,
    `Your plainname subscription (paid through March 1, 2027) ${stops}`,
    `Your Wolfsworn membership (paid through February 20, 2027) ${stops}`,
    "Founder number #007 will be released.",
    "$12.34 in earnings will be paid to your bank before the account is erased. Erasure waits until it's paid.",
    "Your 250 Valor will be lost. Valor can't be refunded or moved.",
    "Your $1.234 in Ad Valor will be lost. It can't be cashed out yet.",
    "What our Discord bot keeps about you, such as XP, rank, birthday and tickets, will be deleted. Moderation records and the private staff log stay.",
    usernameLine,
  ]);
});

test("an account with nothing attached is told about its username only", () => {
  assert.deepEqual(deletionWarnings(empty), [usernameLine]);
  assert.deepEqual(deletionWarnings({ ...empty, partial: true }), [
    usernameLine,
    "We couldn't check everything tied to your account. You can still continue.",
  ]);
});

test("the erasure note names the date, or says less when there is none", () => {
  assert.equal(erasureNote(due), "Your account will be erased on or after January 15, 2027. To keep it, log in before then and choose Keep my account.");
  assert.equal(erasureNote("soon"), "Your account is scheduled for deletion.");
});

test("one failed check is recorded and the rest are kept", async () => {
  const { calls, send } = fake([
    { ok: true, data: { subscriptions: full.subs } },
    { ok: true, data: { mine: { plan: full.plan, founder: { number: 7, hidden: false } } } },
    refused(503, "The wallet is unavailable."),
    { ok: true, data: { available_cents: 1000, pending_cents: 234 } },
    { ok: true, data: { balance_tenths: 1234 } },
    { ok: true, data: { providers: ["discord"] } },
  ]);
  assert.deepEqual(await loadAffected(send), { ...full, valor: 0, partial: true });
  assert.deepEqual(calls.map(call => call[1]), [
    "/api/me/subscriptions",
    "/api/supporters",
    "/api/me/wallet",
    "/api/me/payouts/summary",
    "/api/me/ad-valor",
    "/api/auth/me",
  ]);
});
