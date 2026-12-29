import assert from "node:assert/strict";
import test from "node:test";
import { blockedByRobots, broadcastJsonLd, OTHER_NAMES, profileJsonLd, sitemapEntries, videoJsonLd, websiteJsonLd } from "./seo.ts";

test("robots keeps private routes out and leaves public ones in", () => {
  for (const path of ["/api/auth/me", "/login", "/settings/profile", "/studio/stream", "/admin/users", "/messages", "/wallet", "/overlay/abc", "/embed/abc", "/go", "/squads/abc"]) {
    assert.equal(blockedByRobots(path), true, path);
  }
  for (const path of ["/", "/browse", "/magnet", "/Ada", "/Ada/live", "/clips/abc", "/videos/abc", "/g/wolves", "/gold", "/beacons"]) {
    assert.equal(blockedByRobots(path), false, path);
  }
});

test("sitemap lists public pages, channels, clips and recordings", () => {
  const urls = sitemapEntries({
    channels: ["Ada", "bad name"],
    videos: [{ id: "11111111-1111-1111-1111-111111111111", kind: "CLIP" }, { id: "22222222-2222-2222-2222-222222222222", kind: "VOD" }, { id: "nope", kind: "CLIP" }],
    guilds: ["wolves"],
    beacons: ["33333333-3333-3333-3333-333333333333", "nope"],
    categories: [{ id: "fortnite", genre: "fps_battle_royale" }],
  }).map(entry => entry.url);
  assert.ok(urls.includes("https://sver.tv"));
  assert.ok(urls.includes("https://sver.tv/magnet"));
  for (const path of ["/crowdsync", "/developers", "/help/safety", "/help/creator-tiers", "/help/obs-setup", "/help/multistream"]) assert.ok(urls.includes(`https://sver.tv${path}`), path);
  assert.ok(urls.includes("https://sver.tv/Ada"));
  assert.ok(!urls.includes("https://sver.tv/bad name"));
  assert.ok(urls.includes("https://sver.tv/clips/11111111-1111-1111-1111-111111111111"));
  assert.ok(urls.includes("https://sver.tv/videos/22222222-2222-2222-2222-222222222222"));
  assert.ok(urls.includes("https://sver.tv/g/wolves"));
  assert.deepEqual(urls.filter(url => url.includes("/beacons/")), ["https://sver.tv/beacons/33333333-3333-3333-3333-333333333333"]);
  assert.ok(urls.includes("https://sver.tv/browse?genre=fps_battle_royale&amp;category=fortnite"), "a category's canonical address, escaped for XML");
  assert.equal(urls.some(url => url.includes("/login") || url.includes("/api/")), false);
});

test("structured data names a person, a live broadcast and a video", () => {
  const person = profileJsonLd({ username: "Ada", name: "Ada", description: "Builds things.", image: "https://media.example/a.webp", followers: 3 });
  assert.equal(person["@type"], "ProfilePage");
  assert.equal((person.mainEntity as { name: string }).name, "Ada");
  const live = broadcastJsonLd({ username: "Ada", name: "Ada", description: "Live now", started: "2026-10-22T00:00:00Z" });
  assert.equal(live["@type"], "VideoObject");
  assert.equal(live.uploadDate, "2026-10-22T00:00:00Z");
  assert.equal((live.publication as { isLiveBroadcast: boolean }).isLiveBroadcast, true);
  const video = videoJsonLd({ title: "Boss fight", description: "A clip from Ada", url: "https://sver.tv/clips/1", uploaded: "2026-10-22T00:00:00Z", seconds: 31.6, file: "https://sver.tv/c.mp4", thumbnail: "https://sver.tv/t.webp", authorName: "Ada", authorUrl: "https://sver.tv/Ada" });
  assert.equal(video["@type"], "VideoObject");
  assert.deepEqual([video.uploadDate, video.duration, video.contentUrl], ["2026-10-22T00:00:00Z", "PT32S", "https://sver.tv/c.mp4"]);
  const site = websiteJsonLd();
  assert.deepEqual(site.alternateName, OTHER_NAMES);
  assert.ok((site.publisher as { sameAs: string[] }).sameAs.includes("https://x.com/WeAreSver"));
  assert.equal(site["@type"], "WebSite");
  assert.match(JSON.stringify(site), /search\?q=/);
});
