// Pictures of the public pages a web change touches, at 1440 px and 390 px, in one HTML file with
// each page's mockup beside it (docs/design/README.md, rule 7). Signed out, so nothing private shows.
// node scripts/screenshots.mjs <base commit> <output.html> [site address]
// PLAYWRIGHT points at a playwright-core install; without it, the one Node finds is used.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const web = path.join(root, "apps/web");
const [base, output, site = "http://127.0.0.1:3000"] = process.argv.slice(2);

// page file under app/ → address, and its mockup when docs/design/README.md lists one.
const PAGES = [
  ["page.tsx", "/", "main-signed-out"],
  ["browse/page.tsx", "/browse"],
  ["magnet/page.tsx", "/magnet"],
  ["war-map/page.tsx", "/war-map"],
  ["factions/page.tsx", "/factions", "factions"],
  ["factions/[faction]/page.tsx", "/factions/myria"],
  ["guilds/page.tsx", "/guilds"],
  ["beacons/page.tsx", "/beacons"],
  ["[username]/page.tsx", "/sverplays"],
  ["[username]/live/page.tsx", "/sverplays/live", "plays"],
  ["login/page.tsx", "/login", "login"],
  ["signup/page.tsx", "/signup", "signup"],
  ["about/page.tsx", "/about", "about"],
  ["roadmap/page.tsx", "/roadmap", "roadmap"],
  ["supporters/page.tsx", "/supporters", "supporters"],
  ["advertise/page.tsx", "/advertise"],
  ["developers/page.tsx", "/developers"],
  ["crowdsync/page.tsx", "/crowdsync"],
  ["help/page.tsx", "/help"],
  ["help/obs-setup/page.tsx", "/help/obs-setup"],
  ["contact/page.tsx", "/contact"],
  ["credits/page.tsx", "/credits"],
  ["terms/page.tsx", "/terms", "legal"],
  ["privacy/page.tsx", "/privacy", "legal"],
  ["guidelines/page.tsx", "/guidelines", "legal"],
  ["take-it-down/page.tsx", "/take-it-down", "legal"],
];

const changed = new Set(execFileSync("git", ["diff", "--name-only", `${base}...HEAD`], { cwd: root, encoding: "utf8" })
  .split("\n").filter(Boolean).map(file => path.join(root, file)));

/** The web file an import names, or null for a package. */
function resolve(from, name) {
  if (!name.startsWith(".")) return null;
  const file = path.resolve(path.dirname(from), name);
  return [file, `${file}.tsx`, `${file}.ts`, `${file}/index.tsx`, `${file}/index.ts`].find(f => fs.existsSync(f) && fs.statSync(f).isFile()) ?? null;
}
/** Everything a page is built from: its own file, the layouts above it and all they import. */
function sources(page) {
  const queue = [page];
  for (let dir = path.dirname(page); dir.startsWith(path.join(web, "app")); dir = path.dirname(dir)) queue.push(path.join(dir, "layout.tsx"));
  const seen = new Set();
  while (queue.length) {
    const file = queue.pop();
    if (seen.has(file) || !fs.existsSync(file)) continue;
    seen.add(file);
    if (!/\.tsx?$/.test(file)) continue;
    for (const [, name] of fs.readFileSync(file, "utf8").matchAll(/(?:from|import)\s*\(?\s*["']([^"']+)["']/g)) {
      const next = resolve(file, name);
      if (next) queue.push(next);
    }
  }
  return seen;
}

// Styles, pictures, packages and site config aren't imported page by page, so they count for every page. So does this file, to try itself.
const everywhere = changed.has(fileURLToPath(import.meta.url)) || [...changed].some(file => file.startsWith(web) && (/\.css$/.test(file) || file.startsWith(path.join(web, "public")) || /^(next\.config\.ts|proxy\.ts|package\.json|pnpm-lock\.yaml)$/.test(path.relative(web, file))));
const pages = PAGES.filter(([file]) => everywhere || [...sources(path.join(web, "app", file))].some(source => changed.has(source)));
if (!pages.length) {
  console.log("No public page in the list changed.");
  process.exit(0);
}

const { chromium } = createRequire(process.env.PLAYWRIGHT ? path.join(process.env.PLAYWRIGHT, "x.js") : import.meta.url)("playwright-core");
const browser = await chromium.launch({ channel: process.env.PLAYWRIGHT ? "chrome" : undefined });
const shots = new Map();
const failed = [];
async function shoot([, address], width) {
  const page = await browser.newPage({ viewport: { width, height: width === 390 ? 844 : 900 }, reducedMotion: "reduce" });
  try {
    const response = await page.goto(site + address, { waitUntil: "load", timeout: 45_000 });
    if (!response?.ok()) throw new Error(`answered ${response?.status()}`);
    await page.waitForTimeout(2000);
    // ponytail: pages over 6000 px tall (Terms, Credits) are cut there, to keep the file small.
    const height = Math.min(await page.evaluate(() => document.documentElement.scrollHeight), 6000);
    const wide = await page.evaluate(() => document.documentElement.scrollWidth > innerWidth);
    const image = await page.screenshot({ type: "jpeg", quality: 75, fullPage: true, clip: { x: 0, y: 0, width, height } });
    shots.set(`${address} ${width}`, { image, wide });
  } catch (error) {
    failed.push(`${address} at ${width} px: ${error.message.split("\n")[0]}`);
  } finally {
    await page.close();
  }
}
const work = pages.flatMap(page => [[page, 1440], [page, 390]]);
await Promise.all([1, 2, 3, 4].map(async () => { while (work.length) await shoot(...work.shift()); }));
await browser.close();

const picture = (type, bytes, width) => `<img style="width:${width}px" src="data:image/${type};base64,${bytes.toString("base64")}">`;
const figure = (label, body) => `<figure><figcaption>${label}</figcaption>${body}</figure>`;
const sections = pages.map(([, address, mockup]) => {
  const figures = [1440, 390].filter(width => shots.has(`${address} ${width}`)).map(width => {
    const { image, wide } = shots.get(`${address} ${width}`);
    return figure(`${width} px${wide ? " (scrolls sideways)" : ""}`, picture("jpeg", image, width === 390 ? 260 : 720));
  });
  if (mockup) figures.push(figure("Mockup", picture("webp", fs.readFileSync(path.join(root, `docs/design/mockups/${mockup}.webp`)), 720)));
  return `<h2>${address}</h2><div>${figures.join("")}</div>`;
});
const commit = execFileSync("git", ["rev-parse", "--short", "HEAD"], { cwd: root, encoding: "utf8" }).trim();
fs.writeFileSync(output, `<!doctype html><meta charset="utf-8"><title>S.V.E.R pages at ${commit}</title>
<style>body{font:16px system-ui;margin:24px;background:#16181d;color:#eee}div{display:flex;gap:16px;align-items:start;overflow-x:auto}figure{margin:0}figcaption{margin:0 0 6px}</style>
<h1>S.V.E.R pages at ${commit}</h1>${failed.map(line => `<p>Not captured: ${line}</p>`).join("")}${sections.join("\n")}`);
console.log(`${shots.size} pictures of ${pages.length} pages.${failed.map(line => `\nNot captured: ${line}`).join("")}`);
if (!shots.size) process.exit(1);
