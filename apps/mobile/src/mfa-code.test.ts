import assert from "node:assert/strict";
import test from "node:test";
import { codeField } from "./mfa-code.ts";

test("the authenticator field is a six-digit number pad", () => {
  const field = codeField(false);
  assert.equal(field.label, "Authenticator code");
  assert.equal(field.keyboardType, "number-pad");
  assert.equal(field.maxLength, 6);
  assert.equal(field.autoComplete, "one-time-code");
});

test("the recovery field takes letters and dashes as they are typed", () => {
  const field = codeField(true);
  assert.equal(field.label, "Recovery code");
  assert.equal(field.keyboardType, "default");
  assert.equal(field.maxLength, 64);
  assert.equal(field.autoCapitalize, "none");
  assert.equal(field.autoCorrect, false);
});
