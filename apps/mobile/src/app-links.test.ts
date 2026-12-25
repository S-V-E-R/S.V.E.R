import assert from "node:assert/strict";
import test from "node:test";
import { appLinkPath } from "./app-links.ts";

test("sver.tv channel and Beacon links open their screens, other pages open Home", () => {
  assert.equal(appLinkPath("https://sver.tv/LinkOwner/live"), "/watch/LinkOwner");
  assert.equal(appLinkPath("https://sver.tv/LinkOwner"), "/watch/LinkOwner");
  assert.equal(appLinkPath("https://sver.tv/LinkOwner/live?ref=discord#chat"), "/watch/LinkOwner");
  assert.equal(appLinkPath("https://sver.tv/beacons"), "/beacons");
  assert.equal(appLinkPath("https://sver.tv/"), "/");
  assert.equal(appLinkPath("https://sver.tv"), "/");
  assert.equal(appLinkPath("https://sver.tv/LinkOwner/videos"), "/");
  assert.equal(appLinkPath("https://sver.tv/a/b/live"), "/");
  assert.equal(appLinkPath("https://sver.tv/take-it-down"), "/");
});

test("a link to one Beacon carries its id to the Beacons tab", () => {
  assert.equal(appLinkPath("https://sver.tv/beacons/0001"), "/beacons?id=0001");
  assert.equal(appLinkPath("https://sver.tv/beacons/Ab_c-9/?ref=joe#x"), "/beacons?id=Ab_c-9");
  assert.equal(appLinkPath("https://sver.tv/beacons/"), "/beacons");
  assert.equal(appLinkPath("https://sver.tv/beacons?id=0001"), "/beacons");
  assert.equal(appLinkPath("https://sver.tv/beacons/0001/live"), "/beacons");
  // Nothing in the link can add a second parameter.
  assert.equal(appLinkPath("https://sver.tv/beacons/a&id=b"), "/beacons?id=a%26id%3Db");
});

test("links that are not sver.tv pass through", () => {
  assert.equal(appLinkPath("sver://watch/LinkOwner"), "sver://watch/LinkOwner");
  assert.equal(appLinkPath("https://sver.tv.evil.example/LinkOwner"), "https://sver.tv.evil.example/LinkOwner");
  assert.equal(appLinkPath("https://www.sver.tv/LinkOwner"), "https://www.sver.tv/LinkOwner");
  assert.equal(appLinkPath("/watch/LinkOwner"), "/watch/LinkOwner");
});
