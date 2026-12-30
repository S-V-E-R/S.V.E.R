import assert from "node:assert/strict";
import test from "node:test";
import { contest, inPlay, lastBattle, switchLine, type Genre, type Switching, type War } from "./war.ts";

const war = (holder: "myria" | null) => ({ genres: Array.from({ length: 16 }), skirmish: { hill: { genre: "g", name: "G", holder, bonus: 2 } } }) as unknown as War;

test("the Hill bonus counts once it is held, matching the scoreboard", () => {
  assert.equal(inPlay(war("myria")), 18);
  assert.equal(inPlay(war(null)), 16);
  assert.equal(inPlay({ genres: [] } as unknown as War), 0);
});

const season = (week: string | null, completed = false) => ({
  season: { ends_at: "2027-01-05T03:13:57Z" }, week: week && { ends_at: week, completed },
}) as unknown as War;

test("the last battle is the open week that ends with the season", () => {
  assert.equal(lastBattle(season("2027-01-05T03:13:57Z")), true);
  assert.equal(lastBattle(season("2027-01-04T00:00:00Z")), false);
  assert.equal(lastBattle(season("2027-01-05T03:13:57Z", true)), false);
  assert.equal(lastBattle(season(null)), false);
});

test("the switching line never offers a used free switch or a past date", () => {
  const none = { free_switch_until: null, between_seasons: false, switch_closes_at: null, next_switch_at: null };
  const line = (s: Partial<Switching>) => switchLine({ ...none, ...s }, iso => iso.slice(0, 10));
  assert.equal(line({ free_switch_until: "2026-12-30T00:00:00Z", next_switch_at: "2027-01-05T03:13:57Z" }), "One free switch until 2026-12-30, then only between seasons.");
  assert.equal(line({ next_switch_at: "2027-01-05T03:13:57Z" }), "You can switch again from 2027-01-05, when the season ends.");
  assert.equal(line({ between_seasons: true, switch_closes_at: "2027-01-12T03:13:57Z" }), "Switching is open until 2027-01-12, when the next season starts.");
  // A free switch that ends before the break does adds nothing; one that outlasts it is still there after.
  assert.equal(line({ between_seasons: true, switch_closes_at: "2027-01-12T03:13:57Z", free_switch_until: "2027-01-10T00:00:00Z" }), "Switching is open until 2027-01-12, when the next season starts.");
  assert.equal(line({ between_seasons: true, switch_closes_at: "2027-01-12T03:13:57Z", free_switch_until: "2027-01-14T00:00:00Z" }), "Switching is open until 2027-01-12, when the next season starts. After that, you have one free switch until 2027-01-14.");
  assert.equal(line({}), "Switching opens between seasons.");
});

test("a pending flip comes from the API, and never shows in the break", () => {
  const genre = (pending?: "glint" | null) => ({ holder: "myria", pending, scores: [{ faction: "myria", score: 100 }, { faction: "glint", score: 104 }, { faction: "aetheron", score: 0 }] }) as unknown as Genre;
  assert.equal(contest(genre("glint"), false).pending, "glint");
  assert.equal(contest(genre("glint"), true).pending, null);
  // Ahead, but not by enough to take it: contested, with no flip promised.
  assert.equal(contest(genre(null), false).pending, null);
  assert.equal(contest(genre(null), false).contested, true);
  assert.equal(contest(genre(), false).pending, null);
});
