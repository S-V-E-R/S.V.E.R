import assert from "node:assert/strict";
import test from "node:test";
const { against, beforeName, dayParts, duration, gaps, periodName, watchRecorded } = await import("./recaps.ts");

test("periods are named in words", () => {
  assert.equal(periodName("2026"), "2026");
  assert.equal(periodName("2026-12"), "December 2026");
  assert.equal(beforeName("2027-01"), "December");
  assert.equal(beforeName("2027"), "2026");
});
test("changes say which way they went, and nothing without a figure to compare with", () => {
  assert.equal(against(4, 1.5, "2026-12"), "2.5 hours more than November");
  assert.equal(against(1, 2, "2026-12"), "1 hour less than November");
  assert.equal(against(2, 2, "2026-12"), "Same as November");
  assert.equal(against(2, 0, "2026-12"), null);
  assert.equal(against(2, undefined, "2026-12"), null);
});
test("a short watch is said in minutes, never as zero hours", () => {
  assert.equal(duration(0.001), "1 minute");
  assert.equal(duration(0.047), "3 minutes");
  assert.equal(duration(0.999), "1 hour");
  assert.equal(duration(2.449), "2.4 hours");
  assert.equal(against(1.05, 1, "2026-12"), "3 minutes more than November");
  assert.equal(watchRecorded("2026-10-01"), false);
  assert.equal(watchRecorded("2026-11-01"), true);
});
test("watch time is split by the reader's own time of day", () => {
  const eastern = (_: string, hour: number) => (hour + 19) % 24;
  assert.deepEqual(dayParts([{ month: "2026-12-01", hours: { "0": 300, "14": 100 } }], eastern), [0.25, 0, 0.75, 0]);
  assert.equal(dayParts([{ month: "2026-12-01", hours: {} }], eastern), null);
});
test("a recap says what the records don't cover", () => {
  const recap = (period: string, creator: unknown) => gaps({ period, creator } as never);
  assert.match(recap("2026", {}), /November 3.*December 11/);
  assert.doesNotMatch(recap("2026-12", null), /November|December 11/);
  assert.match(recap("2026-12", {}), /December 11/);
  assert.equal(recap("2027-01", {}), "Months follow UTC.");
  assert.equal(recap("2027", {}), "Months follow UTC.");
});
