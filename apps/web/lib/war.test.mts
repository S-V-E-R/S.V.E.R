import assert from "node:assert/strict";
import test from "node:test";
import { inPlay, type War } from "./war.ts";

const war = (holder: "myria" | null) => ({ genres: Array.from({ length: 16 }), skirmish: { hill: { genre: "g", name: "G", holder, bonus: 2 } } }) as unknown as War;

test("the Hill bonus counts once it is held, matching the scoreboard", () => {
  assert.equal(inPlay(war("myria")), 18);
  assert.equal(inPlay(war(null)), 16);
  assert.equal(inPlay({ genres: [] } as unknown as War), 0);
});
