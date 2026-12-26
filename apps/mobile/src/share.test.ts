import assert from "node:assert/strict";
import { test } from "node:test";
import { smsUrl } from "./urls.ts";

test("a text message link carries the whole message, in each phone's own form", () => {
  const text = "Ada & Co (@Ada) on S.V.E.R https://sver.tv/Ada";
  const body = "Ada%20%26%20Co%20(%40Ada)%20on%20S.V.E.R%20https%3A%2F%2Fsver.tv%2FAda";
  assert.equal(smsUrl(text, false), `sms:?body=${body}`);
  assert.equal(smsUrl(text, true), `sms:&body=${body}`);
});
