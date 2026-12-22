import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";

// Next's own build resolves this name; plain Node needs the file.
registerHooks({ resolve: (name, context, next) => next(name === "next/server" ? "next/server.js" : name, context) });
const { NextRequest } = await import("next/server.js");
const { proxy } = await import("../proxy.ts");

test("an address with no share card never reaches the card's cache", async t => {
  t.mock.method(globalThis, "fetch", async (url: string) =>
    url.endsWith("/api/wall") ? Response.json({ tiles: [{ n: 7, state: "live" }, { n: 8, state: "held" }, { n: 12345, state: "live" }] })
      : url.endsWith("/api/channels/Ada/resolve") ? Response.json({ username: "Ada" }) : new Response(null, { status: 404 }));
  const status = async (path: string) => (await proxy(new NextRequest(`https://sver.test${path}`))).status;
  for (const path of ["/wall/7", "/wall/7/opengraph-image", "/wall/12345/opengraph-image", "/Ada/opengraph-image", "/nobody", "/not-a-name"]) {
    assert.equal(await status(path), 200, path);
  }
  for (const path of ["/wall/0/opengraph-image", "/wall/07/opengraph-image", "/wall/%37/opengraph-image", "/wall/8/opengraph-image", "/wall/9/opengraph-image", "/wall/x/opengraph-image", "/nobody/opengraph-image", "/not-a-name/opengraph-image"]) {
    assert.equal(await status(path), 404, path);
  }
  t.mock.method(globalThis, "fetch", async () => new Response(null, { status: 502 }));
  assert.equal(await status("/wall/7/opengraph-image"), 503, "an API outage isn't a missing tile");
});
