import Link from "next/link";
import { cache } from "react";
import { SeenCards } from "../../components/SeenCards";
import { RecentChannels, SectionHead, StreamGrid } from "../../components/home/Shelves";
import type { LiveCard, Recent } from "../../components/home/types";
import { apiGet, viewerLanguages } from "../../lib/server-api";
import { FACTIONS, factionOf, isFaction } from "../../lib/factions";
import { LANGUAGES, languageName } from "../../lib/languages";
import { normalizeTag } from "../../lib/tags";
import { Crest } from "../../components/Crest";
import { holders, TerritoryGrid, type BrowseGenre } from "../../components/Territories";
import type { War } from "../../lib/war";
import { currentAccount } from "../session";
import { AdSlot } from "../../components/Ads";
import "../../styles/home.css";


import { publicMeta } from "../../lib/seo";
/** One genre list per request, shared by metadata and the page. */
const loadBrowse = cache(() => apiGet<{ genres: BrowseGenre[]; live: number }>("/api/discovery/browse"));

export async function generateMetadata({ searchParams }: { searchParams: Promise<{ genre?: string; category?: string }> }) {
  const params = await searchParams;
  const genres = (await loadBrowse()).data?.genres ?? [];
  const category = genres.flatMap(g => g.categories).find(c => c.id === params.category);
  // Canonical keeps only genre and category; a category's canonical genre is the one that owns it.
  const genre = category ? genres.find(g => g.categories.includes(category)) : genres.find(g => g.id === params.genre);
  const name = category?.name ?? genre?.name;
  if (!genre || !name) return publicMeta("Browse live streams | S.V.E.R", "Live streams by category. Every channel gets a turn. Nothing here is ordered by viewer count.", "/browse");
  const canonical = new URLSearchParams({ genre: genre.id });
  if (category) canonical.set("category", category.id);
  return publicMeta(`${name} live streams | S.V.E.R`, `Live ${name} streams on S.V.E.R. Every channel gets a turn. Nothing here is ordered by viewer count.`, `/browse?${canonical}`);
}

/**
 * Browse (docs/DESIGN.md "Browse"; docs/MAGNET.md "Browse"): genre tabs grouped by holding faction,
 * each with its crest, then 3:4 category tiles with the holder's crest and live count. A category
 * lists its live streams in fair rotation, with a faction filter.
 */
export default async function Browse({ searchParams }: { searchParams: Promise<{ genre?: string; category?: string; faction?: string; language?: string; tag?: string }> }) {
  const params = await searchParams;
  const faction = isFaction(params.faction) ? params.faction : null;
  const filter = new URLSearchParams();
  if (params.genre) filter.set("genre", params.genre);
  if (params.category) filter.set("category", params.category);
  if (faction) filter.set("faction", faction);
  // Tag: one stream tag (docs/CHANNEL_ADDITIONS.md "Stream tags"), folded as the API stores it.
  const tag = params.tag ? normalizeTag(params.tag) : null;
  if (tag) filter.set("tag", tag);
  // Language: one code, or "mine" (chosen languages, else the browser's). Filters never reorder.
  const language = params.language === "mine" || LANGUAGES.some(([code]) => code === params.language) ? params.language! : null;
  const languages = await viewerLanguages();
  if (language) filter.set("language", language);
  const query = new URLSearchParams(filter);
  if (language === "mine") query.set("fallback", languages.join(","));
  const [account, browse, list, warRes] = await Promise.all([
    currentAccount(),
    loadBrowse(),
    apiGet<{ items: LiveCard[]; recent: Recent[] }>(`/api/discovery/live?${query}`),
    apiGet<War>("/api/factions/war"),
  ]);
  const war = warRes.data ?? null;
  const held = holders(war);
  const order = (f: string | null | undefined) => { const i = FACTIONS.findIndex(x => x.slug === f); return i < 0 ? FACTIONS.length : i; };
  const genres = [...(browse.data?.genres ?? [])].sort((a, b) => order(held.get(a.id)) - order(held.get(b.id)));
  const category = genres.flatMap(g => g.categories).find(c => c.id === params.category);
  // Search links to a category without its genre; the breadcrumb still needs it.
  const genre = genres.find(g => g.id === params.genre) ?? (category ? genres.find(g => g.categories.includes(category)) : undefined);
  const link = (change: Record<string, string | null>) => {
    const next = new URLSearchParams(filter);
    for (const [key, value] of Object.entries(change)) { if (value) next.set(key, value); else next.delete(key); }
    const query = next.toString();
    return query ? `/browse?${query}` : "/browse";
  };
  const title = category?.name ?? genre?.name ?? (tag ? `Tagged “${tag}”` : "Browse");
  // The tags on what's listed, most used first, so a category page can be narrowed by them.
  const counts = new Map<string, number>();
  for (const s of list.data?.items ?? []) for (const t of s.tags ?? []) counts.set(t, (counts.get(t) ?? 0) + 1);
  const shownTags = [...counts].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).slice(0, 12).map(([t]) => t);
  const viewerFaction = account?.faction ?? null;
  return <div className="home browse"><SeenCards surface="browse" />
    {/* Deep pages show the way back: Browse, then the genre above a category. */}
    {genre && <nav className="eyebrow crumbs" aria-label="Breadcrumb"><Link href="/browse">Browse</Link>{category && <> › <Link href={link({ genre: genre.id, category: null })}>{genre.name}</Link></>}</nav>}
    <SectionHead id="browse-h" title={title} note={`${browse.data?.live ?? 0} live now · fair rotation, never by viewer count`} level={1} />
    {/* Genres grouped by who holds them this week, so Browse reads as the war map's ground. */}
    <nav className="genre-groups" aria-label="Genres">
      <div className="genre-group"><span className="eyebrow">All ground</span><div className="genre-tabs"><Link href={link({ genre: null, category: null })} aria-current={!genre && !category ? "page" : undefined}>Everything</Link></div></div>
      {[...FACTIONS.map(f => f.slug as string), null].map(holder => {
        const group = genres.filter(g => (held.get(g.id) ?? null) === holder);
        if (!group.length) return null;
        const f = factionOf(holder);
        return <div key={holder ?? "unclaimed"} className="genre-group" data-theme={f?.slug}>
          <span className="eyebrow">{f ? <><Crest faction={f.slug} initial="" size={18} />{f.name} holds</> : "Unclaimed"}</span>
          <div className="genre-tabs">{group.map(g => <Link key={g.id} href={link({ genre: g.id, category: null })} aria-current={genre?.id === g.id && !category ? "page" : undefined}>{g.name}{g.live > 0 && <> <span className="muted">{g.live}</span></>}</Link>)}</div>
        </div>;
      })}
    </nav>
    {!category && <TerritoryGrid genres={genre ? [genre] : genres} war={war} viewerFaction={viewerFaction} href={(g, c) => link({ genre: g.id, category: c.id })} />}
    <SectionHead id="browse-live-h" title={category ? "Live now" : genre ? `Live in ${genre.name}` : "Live now"} note="Ordered by MAGNet, not by viewer count" />
    <nav className="browse-filters" aria-label="Faction filter">
      <Link href={link({ faction: null })} aria-current={!faction ? "page" : undefined} className="chip">All factions</Link>
      {FACTIONS.map(f => <Link key={f.slug} href={link({ faction: f.slug })} aria-current={faction === f.slug ? "page" : undefined} className="chip">{f.name}</Link>)}
    </nav>
    <nav className="browse-filters" aria-label="Language filter">
      <Link href={link({ language: null })} aria-current={!language ? "page" : undefined} className="chip">All languages</Link>
      <Link href={link({ language: "mine" })} aria-current={language === "mine" ? "page" : undefined} className="chip">My languages</Link>
      {language && language !== "mine" && <span className="chip" aria-current="page">{languageName(language)}</span>}
    </nav>
    {(tag || shownTags.length > 0) && <nav className="browse-filters" aria-label="Tag filter">
      <Link href={link({ tag: null })} aria-current={!tag ? "page" : undefined} className="chip">All tags</Link>
      {tag && !shownTags.includes(tag) && <span className="chip" aria-current="page">{tag}</span>}
      {shownTags.map(t => <Link key={t} href={link({ tag: t })} aria-current={tag === t ? "page" : undefined} className="chip">{t}</Link>)}
    </nav>}
    {!list.data ? <p className="notice" role="alert">Live channels couldn&apos;t be loaded. Please refresh.</p>
      : list.data.items.length ? <StreamGrid streams={list.data.items} viewerFaction={viewerFaction} languages={languages} />
        : <div className="empty-live panel"><p><strong>Nothing live here right now.</strong> These channels were live recently.</p><RecentChannels recent={list.data.recent} /><p><Link href="/war-map" className="button quiet">See the war map</Link></p></div>}
    <AdSlot signedIn={!!account} />
  </div>;
}
