// What the war pages say around a season's end (docs/FACTIONS.md, "Seasons"). Renders the real components in jsdom:
// no browser, no server, and a fixed time zone.
process.env.TZ = "America/New_York";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { createRequire } = require("node:module");
process.chdir(path.join(__dirname, ".."));
const webRequire = createRequire(path.resolve("apps/web/package.json"));
const { JSDOM } = webRequire("jsdom");
const dom = new JSDOM('<div id="root"></div>', { url: "http://localhost/war-map", pretendToBeVisual: true });
global.window = dom.window;
global.document = dom.window.document;
global.IS_REACT_ACT_ENVIRONMENT = true;
const React = webRequire("react");
const { act, createElement: h } = React;
const { createRoot } = webRequire("react-dom/client");
const { renderToString } = webRequire("react-dom/server");
const ts = webRequire("typescript");
function compile(file, dependencies = {}) {
  const code = ts.transpileModule(fs.readFileSync(file, "utf8"), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true } }).outputText;
  const compiled = { exports: {} };
  vm.runInThisContext(`(function(require,module,exports){${code}\n})`, { filename: file })(name => dependencies[name] || webRequire(name), compiled, compiled.exports);
  return compiled.exports;
}
const link = { __esModule: true, default: ({ href, children }) => h("a", { href }, children) };
const factions = compile("apps/web/lib/factions.ts");
const war = compile("apps/web/lib/war.ts");
const text = compile("apps/web/components/Text.tsx");
const standings = compile("apps/web/components/WarStanding.tsx", { "next/link": link, "./FactionIdentity": { Crest: () => null }, "../lib/factions": factions, "../lib/war": war, "./Text": text });
const { WarStanding, RecoveryNote } = standings;
const { default: WarMap, GenreBoard } = compile("apps/web/components/WarMap.tsx", { "next/link": link, "../lib/client-api": {}, "../lib/factions": factions, "../lib/war": war, "./FactionIdentity": { Crest: () => null }, "./TerritoryMap": { TerritoryMap: () => null }, "./Text": text, "./WarStanding": { ...standings, RivalryNote: () => null } });

const END = "2027-01-05T03:13:57Z", NEXT = "2027-01-12T03:13:57Z";
const genres = [{ id: "art", name: "Art" }];
const answers = { board: { items: [], next_cursor: null, can_post: true, slow_seconds: 30 }, council: { my_vote: null, target: "art", votes: [], closes_at: END }, election: { candidate: false, my_vote: null, candidates: [], closes_at: END } };
const { FactionCommunity, FactionObjective } = compile("apps/web/components/FactionCommunity.tsx", {
  "next/navigation": { useRouter: () => ({ refresh() {} }) }, "../lib/war": war, "./Text": text, "./UserChip": { UserChip: () => null }, "./Report": { ReportButton: () => null },
  "../lib/client-api": { send: async (_, url) => ({ ok: true, data: answers[url.split("/").pop()] }), useLoad: load => React.useEffect(() => { void load(); }, [load]) },
});
const crest = { Crest: () => null };
const { TerritoryGrid } = compile("apps/web/components/Territories.tsx", { "next/link": link, "./Crest": crest, "../lib/factions": factions, "../lib/war": war, "./WarStanding": standings });
const { TerritoryMap } = compile("apps/web/components/TerritoryMap.tsx", { "../lib/factions": factions, "../lib/lore": compile("apps/web/lib/lore.ts", { "./factions": factions }), "../lib/war": war, "../lib/warmap": compile("apps/web/lib/warmap.ts"), "./WarStanding": standings });
const { TurfStrip } = compile("apps/web/components/TurfStrip.tsx", { "next/link": link, "./Crest": crest, "../lib/factions": factions });
let standing;
const { Onboarding } = compile("apps/web/app/welcome/Onboarding.tsx", {
  "next/link": link, "next/image": { __esModule: true, default: () => null }, "../screens": { SignupSteps: () => null }, "../../components/Avatar": {}, "../../components/Crest": {}, "../../components/LogoStyle": {}, "../../lib/choreography": {},
  "../../lib/client-api": { send: async () => ({ ok: true, data: standing }) }, "../../lib/factions": factions, "../../lib/war": war,
});

const season = { number: 1, starts_at: "2026-10-05T03:13:57Z", ends_at: END, next_starts_at: NEXT, finished: false, winners: [] };
const base = { as_of: "2027-01-03T12:00:00Z", season, week: { id: 1, ends_at: "2027-01-04T00:00:00Z", completed: false }, genres, scoreboard: [], previous_winners: [], history: [],
  skirmish: { multiplier: 2, active: null, next: null, spotlight: { genre: "art", name: "Art" }, hill: { genre: "art", name: "Art", holder: "glint", bonus: 2 } } };
const last = { ...base, as_of: "2027-01-05T01:00:00Z", week: { id: 2, ends_at: END, completed: false } };
const over = winners => ({ ...last, season: { ...season, finished: true, winners }, week: { id: 2, ends_at: END, completed: true } });
const root = createRoot(document.getElementById("root"));
const show = async node => {
  await act(async () => root.render(node));
  return document.getElementById("root").textContent.replace(/\s+/g, " ");
};
const page = w => show(h("div", null, h(WarStanding, { war: w }), h(RecoveryNote, { war: w })));

(async () => {
  let t = await page(base);
  assert.match(t, /Ends Jan 4, 2027, 10:13 PM/, "the season's end shows in the reader's own time");
  assert.match(t, /members choose a new target/);
  assert.match(t, /until midnight UTC/);
  assert.match(renderToString(h(WarStanding, { war: base })).replace(/<!-- -->/g, ""), /Jan 5, 2027, 3:13 AM UTC/, "before scripts run it is marked UTC");

  t = await page(last);
  assert.match(t, /season's last battle/);
  assert.doesNotMatch(t, /new target|midnight UTC/);
  assert.match(t, /until the season ends/, "the Spotlight can't outlast the season");

  t = await page(over(["myria"]));
  assert.match(t, /next season Jan 11, 2027, 10:13 PM/);
  assert.match(t, /Myria holds the light\./);
  assert.match(t, /Glint held it when the season ended/, "the Hill's final holder stays");
  assert.match(await page(over(["myria", "glint"])), /Myria and Glint share the light\./);
  assert.match(await page({ ...base, season: { ...season, number: 2 }, previous_winners: ["myria", "glint"] }), /Season 1 was won by Myria and Glint\./);

  // Home features the last season's winners all through the next one, never before there are any or in the break.
  const home = w => show(h(standings.FrontLine, { war: w, faction: "myria", signedIn: true }));
  const next = winners => ({ ...base, genres: [], season: { ...season, number: 2 }, previous_winners: winners });
  assert.match(await home(next(["glint"])), /Season 1 championGlint/);
  assert.equal(document.querySelector(".front-line-champions a").getAttribute("href"), "/factions/glint");
  assert.match(await home(next(["myria", "glint"])), /Season 1 championsMyriaGlint/);
  assert.doesNotMatch(await home({ ...base, genres: [] }), /champion/);
  assert.doesNotMatch(await home({ ...over(["myria"]), genres: [], previous_winners: ["glint"] }), /champion/);

  // A member's hub left open across the season's end: nothing to vote for in the last battle, nor in the break.
  const hub = (votingOpen, lastBattle) => show(h(FactionCommunity, { faction: "myria", genres, votingOpen, lastBattle }));
  assert.match(await hub(true, false), /Vote for next week’s target\. Voting closes Jan 4, 2027, 10:13 PM.*Closes Jan 4, 2027, 10:13 PM.*Stand for election/);
  t = await hub(true, true);
  assert.match(t, /Current target: Art.*Voting opens again next season.*Elections open again next season/);
  assert.doesNotMatch(t, /Vote for|Stand for election/);
  t = await hub(false, false);
  assert.match(t, /Voting opens with the next season.*Elections open with the next season/);
  assert.doesNotMatch(t, /Vote for|Stand for election/, "the old forms don't come back in the break");

  assert.match(await show(h(WarMap, { initial: { ...base, genres: [], history: [{ ends_at: END, genres: [] }] } })), /Checkpoint historyJan 4, 2027, 10:13 PM/);
  // The rules say what support does (docs/FACTIONS.md "Influence"); payments do count, by supporter, never by amount.
  t = await show(h(WarMap, { initial: { ...base, genres: [], history: [] } }));
  assert.match(t, /Supporting a creator while you watch them live counts for their faction once a day per creator, whatever the amount\./);
  assert.doesNotMatch(t, /Payments do not/);

  // The switching page says when switching closes before the member chooses, not only once they are locked out.
  const welcome = (key, now) => { standing = { faction: "myria", can_choose: false, free_switch_until: null, between_seasons: false, switch_closes_at: null, next_switch_at: null, ...now }; return show(h(Onboarding, { key, username: "Mira", current: "myria", pick: null })); };
  t = await welcome("open", { can_choose: true, between_seasons: true, switch_closes_at: NEXT });
  assert.match(t, /You're in Myria\. Switching is open until January 11 at 10:13 PM/);
  assert.match(await welcome("free", { can_choose: true, free_switch_until: END }), /One free switch until January 4 at 10:13 PM/);
  assert.match(await welcome("locked", { next_switch_at: END }), /has been used or has ended\. You can switch again from January 4 at 10:13 PM/);

  // Nothing counts in the break: no turf to defend, no bonus for watching on enemy turf.
  const tile = (w, holder) => show(h(TerritoryGrid, { genres: [{ id: "art", name: "Art", home: null, live: 0, categories: [{ id: "ink", name: "Ink", live: 0 }] }], war: { ...w, genres: [{ id: "art", name: "Art", holder, scores: [] }] }, viewerFaction: "myria", href: () => "/browse" }));
  assert.match(await tile(base, "myria"), /Your turf · defend it/);
  assert.match(await tile(last, "myria"), /Your turf · defend it/, "the last battle still counts");
  t = await tile(over(["glint"]), "myria");
  assert.match(t, /Your turf/);
  assert.doesNotMatch(t, /defend/);
  assert.match(await tile(over(["glint"]), "glint"), /Enemy turf · held by Glint/);
  const strip = onBreak => show(h(TurfStrip, { genre: genres[0], holder: "glint", viewer: "myria", onBreak }));
  assert.match(await strip(false), /Held by Glint · enemy turf: your watching here counts 1\.5× for Myria/);
  assert.match(await strip(true), /Held by Glint · enemy turf$/);

  // Nor is anything contested in the break, on the tiles, the map or the genre board, even where the holder was outscored.
  const fought = [{ id: "art", name: "Art", home: "myria", holder: "glint", neighbors: [], position: 0, map: { q: 0, r: 0 }, scores: [{ faction: "myria", influence: 9, score: 100 }, { faction: "glint", influence: 9, score: 97 }, { faction: "aetheron", influence: 0, score: 0 }] }];
  const map = (genres, onBreak) => show(h(TerritoryMap, { genres, onBreak, selected: "art", onSelect() {}, season: 1 }));
  const everywhere = async (w, fight = fought) => {
    const g = { ...w, genres: fight, history: [] };
    return [await show(h(TerritoryGrid, { genres: [{ id: "art", name: "Art", home: null, live: 0, categories: [{ id: "ink", name: "Ink", live: 0 }] }], war: g, viewerFaction: "myria", href: () => "/browse" })), await show(h(WarMap, { key: fight[0].pending ?? "none", initial: g })), await map(fight, w.season.finished)];
  };
  for (const text of await everywhere(last)) assert.match(text, /Contested/, "the last battle is still fought over");
  for (const text of await everywhere(over(["glint"]))) assert.doesNotMatch(text, /Contested/i);
  assert.equal(document.querySelectorAll(".hatch, .hatched, .contested").length, 0, "no hatching or map key either");
  // Set to flip: the tiles, board and map name the taker while the holder still holds it, and never in the break.
  const flipping = [{ ...fought[0], pending: "myria" }];
  const [tiles, ...detail] = await everywhere(last, flipping);
  assert.match(document.querySelector("svg .territory").getAttribute("aria-label"), /held by Glint, flipping to Myria/);
  assert.match(tiles, /Enemy turf · held by Glint.*Flipping to Myria/);
  for (const text of detail) { assert.match(text, /Held by GlintFlipping to Myria/); assert.match(text, /If the week ended now, Myria would take this from Glint\./); assert.doesNotMatch(text, /GlintContested/); }
  assert.match(await map([{ ...flipping[0], holder: null }], false), /If the week ended now, Myria would claim this\./);
  for (const text of await everywhere(over(["glint"]), flipping)) assert.doesNotMatch(text, /Flipping|If the week ended/i);
  assert.doesNotMatch(await map(fought, true), /3% lead/, "Myria's lead isn't printed on ground Glint holds");
  assert.match(await map([{ ...fought[0], holder: "myria" }], true), /3% lead/);
  // How the last battle ended is told in the past, on the map's panel and the genre board.
  const [, board, plate] = await everywhere(over(["glint"]));
  for (const text of [board, plate]) { assert.match(text, /Held by Glint.*Myria led the last battle by 3\.0%\./); assert.doesNotMatch(text, /leads|this week/i); }
  const hint = onBreak => show(h(TerritoryMap, { genres: fought, onBreak, selected: null, onSelect() {}, season: 1 }));
  assert.match(await hint(true), /Hover a territory to see how the last battle ended\./);
  assert.match(await hint(false), /Hover a territory for this week’s standings\./);
  for (const text of (await everywhere(last)).slice(1)) assert.match(text, /Myria leads/);
  const quiet = (a, b) => [{ ...fought[0], scores: fought[0].scores.map((s, n) => ({ ...s, score: [a, b, 0][n] })) }];
  assert.match(await map(quiet(0, 0), true), /No influence in the last battle\./);
  assert.match(await map(quiet(5, 5), true), /The last battle was a tie\./);

  // The faction page itself: in the break nothing on it is about "this week".
  let hubData;
  const none = () => null;
  const { default: FactionPage } = compile("apps/web/app/factions/[faction]/page.tsx", {
    "next/link": link, "../../../lib/seo": {}, "../../../lib/server-api": { apiGet: async url => ({ data: url.includes("clips") ? { clips: [] } : hubData }) }, "../../../lib/factions": factions, "../../../lib/war": war,
    "../../../components/FactionIdentity": crest, "../../../components/WarStanding": { ...standings, RivalryNote: none }, "../../../components/WarMap": { GenreBoard }, "../../../components/StreamShelf": {}, "../../../components/VideoGrid": {}, "../../../styles/home.css": {},
    "../../../components/UserChip": { UserChip: ({ user }) => user.username }, "../../../components/FactionCommunity": { FactionCommunity: none, FactionObjective, MemberDirectory: none, RefreshFaction: none },
  });
  const factionPage = async (w, is_member) => {
    hubData = { ...w, genres: fought, is_member, live: [], weekly_leaders: [{ user: { username: "Mira" }, influence: 10 }], season_leaders: [] };
    const node = await FactionPage({ params: Promise.resolve({ faction: "myria" }) });
    return show(h("div", { key: `${w.season.finished}${is_member}` }, node));
  };
  for (const member of [true, false]) {
    t = await factionPage(last, member);
    assert.match(t, /This weekLive.*This week's objective.*ContributionsThis weekMira10 influenceThis seasonNo contributions yet\./);
    t = await factionPage(over(["glint"]), member);
    assert.match(t, /ObjectiveLive.*Faction objective.*ContributionsLast battleMira10 influenceThis seasonNo contributions\./);
    assert.doesNotMatch(t, /this week/i);
  }
  await act(async () => root.unmount());
  console.log("Season checks passed: own-time dates, last battle, winners, the Hill, the next season, a hub left open, the switching page, turf, contested ground and pending flips, and the faction page.");
  process.exit(0);
})().catch(error => { console.error(error); process.exit(1); });
