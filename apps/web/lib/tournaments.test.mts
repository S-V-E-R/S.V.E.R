import assert from "node:assert/strict";
import test from "node:test";
import { awaiting, formatText, matchLabels, ordinal, roundName, type Match, type Stage } from "./tournaments.ts";

const match = (n: number, stage: Stage, round: number, more: Partial<Match> = {}): Match => ({ n, stage, round, slot: 0, a: null, b: null, a_set: false, b_set: false, a_score: null, b_score: null, winner: null, forfeit: false, settled: false, state: "waiting", win_to: null, win_b: false, lose_to: null, lose_b: false, starts_at: null, reports: null, ...more });

test("single elimination rounds are named from the final back", () => {
  const all = [match(1, "UPPER", 1), match(2, "UPPER", 2), match(3, "UPPER", 3), match(4, "FINAL", 4), match(5, "THIRD", 4)];
  assert.deepEqual(all.map(m => roundName(m, all)), ["Round of 16", "Quarterfinals", "Semifinals", "Final", "Third place"]);
});
test("double elimination names both brackets, and an empty side says where its player comes from", () => {
  const all = [
    match(1, "UPPER", 1, { win_to: 3, lose_to: 4 }), match(2, "UPPER", 1, { a: "x", a_set: true, b_set: true, winner: "x", state: "done", win_to: 3, win_b: true, lose_to: 4, lose_b: true }),
    match(3, "UPPER", 2, { win_to: 6, lose_to: 5, lose_b: true }), match(4, "LOWER", 1, { win_to: 5 }), match(5, "LOWER", 2, { win_to: 6, win_b: true }), match(6, "FINAL", 3), match(7, "RESET", 4),
  ];
  assert.deepEqual(all.map(m => roundName(m, all)), ["Upper round 1", "Upper round 1", "Upper final", "Lower round 1", "Lower final", "Grand final", "Grand final reset"]);
  const labels = matchLabels(all);
  assert.deepEqual([...labels.values()], ["W1", "W2", "L1", "L2", "GF", "GF2"], "a bye has no number");
  assert.equal(awaiting(all[3], false, all, labels), "Loser of W1");
  assert.equal(awaiting(all[5], true, all, labels), "Winner of L2");
  assert.equal(awaiting(all[6], true, all, labels), "If needed");
});
test("a coming bye is never numbered, and the next match looks past it", () => {
  const all = [
    match(1, "UPPER", 1, { state: "done", a: "x", winner: "x", a_set: true, b_set: true, win_to: 5, lose_to: 3 }), match(2, "UPPER", 1, { a: "y", b: "z", a_set: true, b_set: true, state: "ready", win_to: 5, win_b: true, lose_to: 3, lose_b: true }),
    match(3, "LOWER", 1, { a_set: true, win_to: 4 }), match(4, "LOWER", 2, { win_to: 6, win_b: true }), match(5, "UPPER", 2, { win_to: 6, lose_to: 4, lose_b: true }), match(6, "FINAL", 3),
  ];
  const labels = matchLabels(all);
  assert.equal(labels.has(3), false);
  assert.equal(labels.get(4), "L1");
  assert.equal(awaiting(all[3], false, all, labels), "Loser of W1");
});
test("a two-entry double final is still a grand final", () => {
  const all = [match(1, "UPPER", 1, { win_to: 2, lose_to: 2, lose_b: true }), match(2, "FINAL", 2)];
  assert.equal(roundName(all[1], all), "Grand final");
});
test("formats and places in words", () => {
  assert.equal(formatText({ format: "SWISS", swiss_rounds: 5, swiss_wins: null, playoff: "SINGLE", advance: 8 }), "Swiss, 5 rounds, then a single elimination playoff for the top 8");
  assert.deepEqual([1, 2, 3, 4, 11, 12, 13, 21].map(ordinal), ["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st"]);
});
