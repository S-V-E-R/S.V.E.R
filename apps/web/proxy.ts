import { NextResponse, type NextRequest } from "next/server";

// Channel routing (docs/PROFILES.md, "URLs and routing"): legacy aliases, ?tab= mapping,
// canonical casing (308) and rename-hold redirects (302, no-store). Static routes are excluded
// by the matcher; reserved names guarantee no user shadows them.
// Every top-level route in app/, so static pages never spend a resolve call on the API.
const STATIC = new Set(["api", "_next", "login", "signup", "oauth-signup", "oauth", "forgot", "reset", "verify", "mfa", "welcome", "choose-side", "choose-faction", "account", "settings", "studio", "admin", "following", "messages", "notifications", "wallet", "recap", "browse", "search", "magnet", "war-map", "factions", "guilds", "g", "squads", "wall", "supporters", "advertise", "go", "dock", "unsubscribe", "about", "roadmap", "help", "terms", "privacy", "guidelines", "dmca", "contact", "take-it-down", "open-data", "credits", "developers", "crowdsync", "store", "favicon.ico", "apple-icon.png", "robots.txt", "manifest.webmanifest"]);
const TABS: Record<string, string> = { wall: "/wall", schedule: "/schedule", about: "/about", videos: "/videos" };
const NAME = /^[A-Za-z0-9_]{1,40}$/;
const CARD = "opengraph-image";
const noCard = () => new NextResponse(null, { status: 404 });
const api = () => process.env.API_INTERNAL_ORIGIN || "http://127.0.0.1:8080";

function to(request: NextRequest, path: string, status: 302 | 308, query = request.nextUrl.search) {
  const url = request.nextUrl.clone();
  url.pathname = path;
  url.search = query;
  const response = NextResponse.redirect(url, status);
  if (status === 302) response.headers.set("Cache-Control", "no-store");
  return response;
}

/**
 * Renders the page with a script policy: only scripts carrying this request's nonce run, and what those
 * load. Next puts the nonce on its own scripts. Staff pages enforce it; the rest only report it until
 * docs/ADMIN.md ("Script policy") says otherwise. The rest of the site's policy is in next.config.ts.
 */
function page(request: NextRequest) {
  const { pathname, search } = request.nextUrl;
  const nonce = crypto.randomUUID();
  const development = process.env.NODE_ENV === "development" ? " 'unsafe-eval'" : "";
  // 'self' and the Turnstile host are for browsers that don't know 'strict-dynamic'; hls.js runs a blob worker.
  const scripts = `script-src 'nonce-${nonce}' 'strict-dynamic' 'self' https://challenges.cloudflare.com${development}; worker-src 'self' blob:`;
  const enforced = /^\/admin(\/|$)/.test(pathname);
  // This header replaces the one from next.config.ts, so an enforced policy repeats it whole.
  const policy = enforced ? `object-src 'none'; base-uri 'self'; frame-ancestors 'none'; ${scripts}` : scripts;
  const name = enforced ? "Content-Security-Policy" : "Content-Security-Policy-Report-Only";
  const headers = new Headers(request.headers);
  headers.set(name, policy);
  // Signed-in pages read this to bring a signed-out visitor back here after login (loginPath in app/session.ts).
  // Always set here, so a value sent by the client never reaches a page.
  headers.set("x-sver-path", pathname + search);
  const response = NextResponse.next({ request: { headers } });
  response.headers.set(name, policy);
  return response;
}

export async function proxy(request: NextRequest) {
  const segments = request.nextUrl.pathname.split("/").filter(Boolean);
  if (["videos", "clips", "embed", "beacons"].includes(segments[0])) return page(request);
  // Booths follow their owner's renames like channels do: /store/{name}[/{slug}].
  if (segments[0] === "store" && segments.length > 1 && NAME.test(segments[1])) {
    const moved = await rehome(request, "/store", segments[1], segments.slice(2));
    if (moved) return moved;
  }
  // Share cards are cached per address, a 404 included, so an address that can't have one stops here.
  if (segments[0] === "wall" && segments.length > 2) {
    const live = await liveTile(segments[1]);
    if (live === null) return new NextResponse(null, { status: 503, headers: { "Cache-Control": "no-store", "Retry-After": "60" } });
    if (!live) return noCard();
  }
  if (segments.length === 0 || STATIC.has(segments[0])) return page(request);
  const [first, ...rest] = segments;
  // Aliases: /s/{name}, /u/{name} and /@{name} are permanent; /watch/{name} goes to the live view.
  if ((first === "s" || first === "u") && rest.length > 0) return to(request, `/${rest.join("/")}`, 308);
  if (first.startsWith("@") && first.length > 1) return to(request, `/${[first.slice(1), ...rest].join("/")}`, 308);
  if (first === "watch" && rest.length > 0) return to(request, `/${rest[0]}/live`, 302);
  if (!NAME.test(first)) return rest[0] === CARD ? noCard() : page(request);
  const tab = request.nextUrl.searchParams.get("tab");
  if (tab !== null && rest.length === 0) {
    const query = new URLSearchParams(request.nextUrl.searchParams);
    query.delete("tab");
    const search = query.size ? `?${query}` : "";
    return to(request, `/${first}${TABS[tab] ?? ""}`, 308, search);
  }
  return (await rehome(request, "", first, rest)) ?? page(request);
}

/** Whether this is the plain number of a tile on the Wall now, or null when the API can't say. */
async function liveTile(n: string) {
  if (!/^[1-9]\d{0,8}$/.test(n)) return false;
  try {
    const response = await fetch(`${api()}/api/wall`, { cache: "no-store", signal: AbortSignal.timeout(3000) });
    if (!response.ok) return null;
    const wall: { tiles: { n: number; state: string }[] } = await response.json();
    return wall.tiles.some(t => t.n === Number(n) && t.state === "live");
  } catch {
    return null;
  }
}

/** Sends {prefix}/{name}/{rest} to the channel's current name: 302 during a rename hold, 308 to its casing. */
async function rehome(request: NextRequest, prefix: string, name: string, rest: string[]) {
  let resolved: { username?: string; redirect_to?: string } | null = null;
  try {
    const response = await fetch(`${api()}/api/channels/${encodeURIComponent(name)}/resolve`, { cache: "no-store" });
    if (response.ok) resolved = await response.json();
    else if (response.status === 404 && rest[0] === CARD) return noCard();
  } catch {
    resolved = null;
  }
  const sub = rest.length ? `/${rest.join("/")}` : "";
  if (resolved?.redirect_to) return to(request, `${prefix}/${resolved.redirect_to}${sub}`, 302);
  if (resolved?.username && resolved.username !== name) return to(request, `${prefix}/${resolved.username}${sub}`, 308);
  return null;
}

export const config = { matcher: ["/((?!api/|_next/|favicon\\.ico).*)"] };
