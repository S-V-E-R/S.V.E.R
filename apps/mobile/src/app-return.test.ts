import assert from "node:assert/strict";
import test from "node:test";
import { base64Url, readAppReturn } from "./app-return.ts";

test("the app return carries a code or a form-encoded reason", () => {
  assert.deepEqual(readAppReturn("sver://auth?code=abc-DEF_123"), { code: "abc-DEF_123" });
  assert.deepEqual(readAppReturn("sver://auth?error=No+S.V.E.R+account+uses+that+login+yet.+Sign+up+on+sver.tv%2C+or+log+in"), {
    error: "No S.V.E.R account uses that login yet. Sign up on sver.tv, or log in",
  });
  assert.deepEqual(readAppReturn("sver://auth/?code=x"), { code: "x" });
  assert.deepEqual(readAppReturn("https://sver.tv/auth?code=x"), {});
});

test("base64url drops padding and swaps the URL-unsafe characters", () => {
  assert.equal(base64Url("ab+/cd=="), "ab-_cd");
  assert.equal(base64Url(Buffer.from("app-verifier", "utf8").toString("base64")), Buffer.from("app-verifier", "utf8").toString("base64url"));
});
