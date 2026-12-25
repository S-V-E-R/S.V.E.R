import assert from "node:assert/strict";
import test from "node:test";
import { cents, fileSize, liveFile, price, type StudioFile } from "./store.ts";

test("prices drop zero cents and mark pay what you want as a minimum", () => {
  assert.equal(price(500), "$5");
  assert.equal(price(499), "$4.99");
  assert.equal(price(250050), "$2,500.50");
  assert.equal(price(300, true), "$3+");
});

test("typed prices become cents, and anything else is refused", () => {
  assert.equal(cents("5"), 500);
  assert.equal(cents("$4.99"), 499);
  assert.equal(cents(" 12.5 "), 1250);
  assert.equal(cents("1,000"), 100000);
  assert.equal(cents("$1,000.00"), 100000);
  for (const bad of ["", "abc", "4.999", "-3", "1e3", "3,00", "1,00", "10,0000"]) assert.equal(cents(bad), null, bad);
});

test("file sizes read in KB and MB", () => {
  assert.equal(fileSize(null), "");
  assert.equal(fileSize(900), "900 B");
  assert.equal(fileSize(48 * 1024), "48 KB");
  assert.equal(fileSize(3.24 * 1024 * 1024), "3.2 MB");
  assert.equal(fileSize(100 * 1024 * 1024), "100 MB");
});

test("buyers get the newest file that passed its checks", () => {
  const file = (version: number, status: StudioFile["status"]): StudioFile => ({ id: `f${version}`, version, filename: "pack.zip", bytes: 1, status, note: null, created_at: "" });
  assert.equal(liveFile([file(3, "REJECTED"), file(2, "CLEAN"), file(1, "CLEAN")])?.version, 2);
  assert.equal(liveFile([file(1, "SCANNING")]), null);
});
