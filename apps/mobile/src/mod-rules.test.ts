import assert from "node:assert/strict";
import test from "node:test";
import { canDelete, canSanction, canVip, chatRules, lostRole, modRole, restriction, slowLabel, slowModeBody } from "./mod-rules.ts";
import type { ChatMessage } from "./types";

const line = (author: string, over: Partial<ChatMessage> = {}): ChatMessage => ({ id: "m1", seq: 1, body: "hi", created_at: "2026-12-12T12:00:00Z", author: { username: author, display_name: author }, ...over });

test("only the roles the moderation view answers with count", () => {
  assert.equal(modRole("owner"), "owner");
  assert.equal(modRole("moderator"), "moderator");
  assert.equal(modRole("staff"), "staff");
  assert.equal(modRole("viewer"), null);
  assert.equal(modRole(undefined), null);
});

test("viewers get no tools", () => {
  assert.equal(canDelete(null, "me", line("someone")), false);
  assert.equal(canSanction(null, "me", line("someone")), false);
  assert.equal(canVip(null, "me", line("someone")), false);
});

test("moderators act on ordinary viewers but not on protected people", () => {
  const viewer = line("viewer", { protected: false });
  const owner = line("owner", { role: "owner", protected: true });
  assert.equal(canDelete("moderator", "mod", viewer), true);
  assert.equal(canSanction("moderator", "mod", viewer), true);
  assert.equal(canVip("moderator", "mod", viewer), true);
  assert.equal(canDelete("moderator", "mod", owner), false);
  assert.equal(canSanction("moderator", "mod", owner), false);
});

test("without the live field, the stored role protects the line", () => {
  assert.equal(canSanction("owner", "owner", line("mod2", { role: "moderator" })), false);
  assert.equal(canDelete("moderator", "mod", line("mod2", { role: "moderator" })), false);
});

test("the owner deletes anything in their chat but never sanctions themselves", () => {
  const mine = line("Owner", { role: "owner", protected: true });
  assert.equal(canDelete("owner", "owner", mine), true);
  assert.equal(canSanction("owner", "owner", mine), false);
  assert.equal(canDelete("owner", "owner", line("mod2", { role: "moderator", protected: true })), true);
});

test("staff delete anything but can't hand out VIP", () => {
  assert.equal(canDelete("staff", "staffer", line("owner", { role: "owner", protected: true })), true);
  assert.equal(canVip("staff", "staffer", line("viewer")), false);
});

test("lines from other platforms aren't moderated here", () => {
  const outside = line("x", { outside: { platform: "twitch", name: "x" } });
  assert.equal(canDelete("owner", "owner", outside), false);
  assert.equal(canSanction("owner", "owner", outside), false);
});

test("restriction bodies match the website's", () => {
  assert.deepEqual(restriction("timeout", "pat", 60), { username: "pat", kind: "timeout", seconds: 3600 });
  assert.deepEqual(restriction("ban", "pat"), { username: "pat", kind: "ban" });
});

test("a slow mode change sends the link block and banned words back unchanged", () => {
  const rules = chatRules({ slow_mode_seconds: 0, block_links: true, banned_words: ["a", 2, "b"], gifs: "everyone" });
  assert.deepEqual(rules, { slow_mode_seconds: 0, block_links: true, banned_words: ["a", "b"] });
  const body = slowModeBody(rules!, 30);
  assert.equal(body.slow_mode_seconds, 30);
  assert.equal(body.block_links, true);
  assert.deepEqual(body.banned_words, ["a", "b"]);
  assert.equal(chatRules({ slow_mode_seconds: 3 }), null);
});

test("slow mode labels read plainly", () => {
  assert.deepEqual([0, 5, 60, 120].map(slowLabel), ["Off", "5 seconds", "1 minute", "2 minutes"]);
});

test("only a refusal takes the moderation tools away", () => {
  assert.equal(lostRole(403), true);
  assert.equal(lostRole(401), true);
  assert.equal(lostRole(404), true);
  assert.equal(lostRole(0), false, "unreachable");
  assert.equal(lostRole(500), false);
  assert.equal(lostRole(429), false);
});
