import assert from "node:assert/strict";
import test from "node:test";
import { momentText, rangeDays, summary, type Kpis, type Marker } from "./analytics.ts";

const kpis = (k: Partial<Kpis>): Kpis => ({ watch_hours: 0, live_hours: 0, avg_viewers: null, peak_viewers: 0, new_follows: 0, lost_follows: 0, net_follows: 0, visits: 0, chat_messages: 0, content_views: 0, viewers: null, ...k });

test("the summary names the source that grew most and skips what it can't say", () => {
  const text = summary(30, kpis({ watch_hours: 142 }), kpis({ watch_hours: 100 }), [{ source: "search", watch_hours: 60 }, { source: "home", watch_hours: 82 }], [{ source: "search", watch_hours: 20 }, { source: "home", watch_hours: 80 }]);
  assert.equal(text, "Watch hours up 42% on the 30 days before, led by Search.");
  assert.equal(summary(365, kpis({ watch_hours: 5, new_follows: 1, lost_follows: 2 }), null, [], null), "5 watch hours in the last 12 months. You gained 1 follower and lost 2.");
  assert.equal(summary(7, kpis({}), null, [], null), "");
});

test("a moment says what happened next to it", () => {
  const markers: Marker[] = [{ kind: "category", at: "2026-12-01T20:40:00Z", until: null, label: "Elden Ring", value: null }];
  const text = momentText({ at: "2026-12-01T20:42:00Z", minutes: 5, before: 120, after: 70, marker: 0 }, markers, () => "8:42 PM");
  assert.equal(text, "8:42 PM: viewers fell from 120 to 70 in 5 minutes, right after Category: Elden Ring.");
  const raid: Marker[] = [{ kind: "raid_in", at: "2026-12-01T20:45:30Z", until: null, label: "RavenCrest", value: 31 }];
  assert.equal(momentText({ at: "2026-12-01T20:42:00Z", minutes: 5, before: 40, after: 75, marker: 0 }, raid, () => "8:42 PM"),
    "8:42 PM: viewers rose from 40 to 75 in 5 minutes, around Raid from RavenCrest (31 arrived).");
});

test("an unknown range falls back to 30 days", () => {
  assert.equal(rangeDays("365"), 365);
  assert.equal(rangeDays("14"), 30);
  assert.equal(rangeDays(undefined), 30);
});
