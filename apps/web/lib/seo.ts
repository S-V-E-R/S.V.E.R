import type { Metadata } from "next";

export const ORIGIN = "https://sver.tv";
export const SITE_NAME = "S.V.E.R";
/** Names people type for S.V.E.R. Google reads these beside the name (docs/COPY.md "Search"). The domain goes last, in lowercase. */
export const OTHER_NAMES = ["SVER", "sver.tv"];
/** S.V.E.R's own accounts elsewhere (Joe, December 29, 2026). */
export const OFFICIAL_PROFILES = [
  { name: "X", url: "https://x.com/WeAreSver" },
  { name: "TikTok", url: "https://www.tiktok.com/@sverofficial" },
  { name: "Bluesky", url: "https://bsky.app/profile/svertv.bsky.social" },
];
export const HOME_TITLE = "S.V.E.R (SVER) Live Streaming — Find Your People. Forge Your Legacy.";
export const SITE_DESCRIPTION = "A live streaming platform built on community. Choose your faction, grow with your people, and get discovered: every live stream gets a fair turn.";
// 1200x630, rendered once from the no-channel branch of app/[username]/opengraph-image/route.tsx.
export const DEFAULT_IMAGE = `${ORIGIN}/icons/og-default.png`;

/** Paths crawlers should not index. A trailing slash is a prefix. A trailing $ is exact. */
export const ROBOTS_DISALLOW = [
  "/api/",
  "/login",
  "/signup",
  "/oauth-signup",
  "/oauth/",
  "/forgot",
  "/reset",
  "/verify",
  "/mfa",
  "/account",
  "/settings",
  "/studio",
  "/admin",
  "/following",
  "/notifications",
  "/messages",
  "/wallet",
  "/welcome",
  "/overlay/",
  "/embed/",
  "/unsubscribe",
  "/advertise",
  "/choose-faction",
  "/choose-side",
  "/squads/",
  "/go$",
];

/** Stills and share videos of public streams, clips and Beacons. A video result needs both, and the longer rule beats "/api/". */
export const ROBOTS_ALLOW = ["/", "/api/discovery/thumbnails/", "/api/videos/*/thumbnail", "/api/videos/*/file", "/api/beacons/*/thumbnail", "/api/beacons/*/file"];

/** Google-style prefix match, with $ for an exact path. */
export function blockedByRobots(path: string): boolean {
  return ROBOTS_DISALLOW.some(rule => {
    if (rule.endsWith("$")) return path === rule.slice(0, -1) || path.startsWith(`${rule.slice(0, -1)}?`);
    return path === rule || path.startsWith(rule);
  });
}

export const PRIVATE: Metadata = { robots: { index: false, follow: false } };

export function publicMeta(title: string, description: string, path: string, image?: string): Metadata {
  const url = path === "/" ? ORIGIN : `${ORIGIN}${path}`;
  const picture = image ?? DEFAULT_IMAGE;
  const ogImage = image ? { url: image, alt: title } : { url: DEFAULT_IMAGE, width: 1200, height: 630, alt: "S.V.E.R: Find your people. Forge your legacy." };
  return {
    title,
    description,
    alternates: { canonical: url },
    openGraph: { title, description, url, siteName: SITE_NAME, type: "website", images: [ogImage] },
    twitter: { card: "summary_large_image", title, description, images: [picture] },
  };
}

type Ld = Record<string, unknown>;

export function websiteJsonLd(): Ld {
  return {
    "@context": "https://schema.org",
    "@type": "WebSite",
    name: SITE_NAME,
    alternateName: OTHER_NAMES,
    url: ORIGIN,
    description: SITE_DESCRIPTION,
    publisher: { "@type": "Organization", name: SITE_NAME, alternateName: OTHER_NAMES, legalName: "SVER LLC", url: ORIGIN, logo: `${ORIGIN}/icons/icon-512.png`, sameAs: OFFICIAL_PROFILES.map(p => p.url) },
    potentialAction: {
      "@type": "SearchAction",
      target: { "@type": "EntryPoint", urlTemplate: `${ORIGIN}/search?q={search_term_string}` },
      "query-input": "required name=search_term_string",
    },
  };
}

export function profileJsonLd(input: { username: string; name: string; description: string; image?: string; followers: number }): Ld {
  const url = `${ORIGIN}/${input.username}`;
  return {
    "@context": "https://schema.org",
    "@type": "ProfilePage",
    url,
    mainEntity: {
      "@type": "Person",
      name: input.name,
      alternateName: `@${input.username}`,
      description: input.description,
      url,
      image: input.image,
      interactionStatistic: {
        "@type": "InteractionCounter",
        interactionType: "https://schema.org/FollowAction",
        userInteractionCount: input.followers,
      },
    },
  };
}

/** A live stream as Google's LIVE badge reads it: a video whose publication is the broadcast. */
export function broadcastJsonLd(input: { username: string; name: string; description: string; image?: string; started?: string }): Ld {
  return {
    "@context": "https://schema.org",
    "@type": "VideoObject",
    name: `${input.name} is live`,
    description: input.description,
    thumbnailUrl: input.image,
    uploadDate: input.started,
    url: `${ORIGIN}/${input.username}/live`,
    publication: { "@type": "BroadcastEvent", isLiveBroadcast: true, startDate: input.started },
  };
}

/** `uploaded` and a thumbnail are what Google requires before it lists a video. */
export function videoJsonLd(input: { title: string; description: string; url: string; uploaded?: string | null; expires?: string | null; seconds?: number; thumbnail?: string | null; file?: string | null; embed?: string; authorName: string; authorUrl: string }): Ld {
  return {
    "@context": "https://schema.org",
    "@type": "VideoObject",
    name: input.title,
    description: input.description,
    thumbnailUrl: input.thumbnail ?? undefined,
    uploadDate: input.uploaded ?? undefined,
    expires: input.expires ?? undefined,
    duration: input.seconds ? `PT${Math.round(input.seconds)}S` : undefined,
    url: input.url,
    contentUrl: input.file ?? undefined,
    embedUrl: input.embed,
    author: { "@type": "Person", name: input.authorName, url: input.authorUrl },
  };
}

/** Streaming guides under /help, each its own page so a search can land on it (docs/COPY.md "Search"). */
export const GUIDES = [
  { path: "/help/obs-setup", title: "How to set up OBS to stream", description: "Set up OBS Studio step by step: server and stream key, encoder, bitrate, keyframe interval, B-frames, audio and a test before you go live." },
  { path: "/help/obs-failed-to-connect", title: "OBS says “Failed to connect to server”", description: "Why OBS says “Failed to connect to server” and what to check, in order: server and stream key, VPN, firewall, network settings, and what S.V.E.R needs first." },
  { path: "/help/obs-lag", title: "OBS stream lagging or dropping frames", description: "Find out whether your network, your encoder or your graphics card is the problem, using OBS's own Stats window, then fix the right one." },
  { path: "/help/multistream", title: "How to stream to several sites at once", description: "Two ways to multistream from OBS, how much upload speed each needs, and how to send one stream to S.V.E.R and up to three other platforms." },
] as const;

export type SitemapLists = { channels?: string[]; videos?: { id: string; kind: string }[]; guilds?: string[]; beacons?: string[]; categories?: { id: string; genre: string }[] };

/** Static public pages plus whatever the API listed. Caps live on the API. */
export function sitemapEntries(lists: SitemapLists): { url: string; changeFrequency: "daily" | "weekly" | "monthly"; priority: number }[] {
  const pages: [string, "daily" | "weekly" | "monthly", number][] = [
    ["/", "daily", 1],
    ["/browse", "daily", 0.8],
    ["/magnet", "daily", 0.8],
    ["/beacons", "daily", 0.7],
    ["/factions", "weekly", 0.6],
    ["/factions/myria", "weekly", 0.5],
    ["/factions/aetheron", "weekly", 0.5],
    ["/factions/glint", "weekly", 0.5],
    ["/guilds", "daily", 0.5],
    ["/war-map", "daily", 0.5],
    ["/wall", "weekly", 0.4],
    ["/about", "monthly", 0.4],
    ["/help", "monthly", 0.3],
    ["/help/safety", "monthly", 0.3],
    ["/help/creator-tiers", "monthly", 0.3],
    ...GUIDES.map(g => [g.path, "monthly", 0.5] as [string, "monthly", number]),
    ["/crowdsync", "weekly", 0.4],
    ["/developers", "monthly", 0.3],
    ["/roadmap", "weekly", 0.3],
    ["/supporters", "monthly", 0.3],
    ["/credits", "monthly", 0.2],
    ["/open-data", "weekly", 0.4],
    ["/terms", "monthly", 0.2],
    ["/privacy", "monthly", 0.2],
    ["/guidelines", "monthly", 0.2],
    ["/dmca", "monthly", 0.2],
    ["/contact", "monthly", 0.2],
    ["/take-it-down", "monthly", 0.2],
  ];
  const out = pages.map(([path, changeFrequency, priority]) => ({ url: `${ORIGIN}${path === "/" ? "" : path}`, changeFrequency, priority }));
  for (const name of lists.channels ?? []) {
    if (USERNAME_OK.test(name)) out.push({ url: `${ORIGIN}/${name}`, changeFrequency: "daily", priority: 0.6 });
  }
  for (const video of lists.videos ?? []) {
    if (!/^[0-9a-f-]{36}$/i.test(video.id)) continue;
    const path = video.kind === "CLIP" ? "clips" : "videos";
    out.push({ url: `${ORIGIN}/${path}/${video.id}`, changeFrequency: "weekly", priority: 0.5 });
  }
  for (const id of lists.beacons ?? []) {
    if (/^[0-9a-f-]{36}$/i.test(id)) out.push({ url: `${ORIGIN}/beacons/${id}`, changeFrequency: "weekly", priority: 0.5 });
  }
  // The same address as the category page's canonical (app/browse/page.tsx). Next writes sitemap
  // addresses unescaped, and one bare "&" makes the whole file invalid XML.
  for (const { id, genre } of lists.categories ?? []) {
    out.push({ url: `${ORIGIN}/browse?${new URLSearchParams({ genre, category: id })}`.replaceAll("&", "&amp;"), changeFrequency: "daily", priority: 0.6 });
  }
  for (const slug of lists.guilds ?? []) {
    if (USERNAME_OK.test(slug)) out.push({ url: `${ORIGIN}/g/${slug}`, changeFrequency: "weekly", priority: 0.4 });
  }
  return out;
}

const USERNAME_OK = /^[A-Za-z0-9_]{1,40}$/;
