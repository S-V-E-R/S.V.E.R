import assert from "node:assert/strict";
import test from "node:test";
import { appLinkPath } from "./app-links.ts";

test("sver.tv channel and Beacon links open their screens, other pages open Home", () => {
  assert.equal(appLinkPath("https://sver.tv/LinkOwner/live"), "/watch/LinkOwner");
  assert.equal(appLinkPath("https://sver.tv/LinkOwner"), "/watch/LinkOwner");
  assert.equal(appLinkPath("https://sver.tv/LinkOwner/live?ref=discord#chat"), "/watch/LinkOwner");
  assert.equal(appLinkPath("https://sver.tv/beacons"), "/beacons");
  assert.equal(appLinkPath("https://sver.tv/beacons/0001"), "/beacons");
  assert.equal(appLinkPath("https://sver.tv/"), "/");
  assert.equal(appLinkPath("https://sver.tv"), "/");
  assert.equal(appLinkPath("https://sver.tv/LinkOwner/videos"), "/");
  assert.equal(appLinkPath("https://sver.tv/a/b/live"), "/");
  assert.equal(appLinkPath("https://sver.tv/take-it-down"), "/");
});

test("links that are not sver.tv pass through", () => {
  assert.equal(appLinkPath("sver://watch/LinkOwner"), "sver://watch/LinkOwner");
  assert.equal(appLinkPath("https://sver.tv.evil.example/LinkOwner"), "https://sver.tv.evil.example/LinkOwner");
  assert.equal(appLinkPath("https://www.sver.tv/LinkOwner"), "https://www.sver.tv/LinkOwner");
  assert.equal(appLinkPath("/watch/LinkOwner"), "/watch/LinkOwner");
});
