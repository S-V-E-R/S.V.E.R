import type { Metadata } from "next";
import Link from "next/link";
import { Avatar } from "../../components/Avatar";
import { BoardPreview, type BoardDef } from "../../components/Board";
import { apiGet } from "../../lib/server-api";
import type { Sizes } from "../../lib/types";
import "../../styles/profiles.css";
import "../../styles/teams.css";

export const metadata: Metadata = {
  title: "CrowdSync: play along with live streams | S.V.E.R",
  description: "Press a button beside the stream and it happens on the stream, for everyone watching. How boards work, for viewers, streamers and game makers.",
  alternates: { canonical: "https://sver.tv/crowdsync" },
};

type Item = { slug: string; name: string; summary: string; icon: Sizes; sets_own_board: boolean; developer: { username: string; display_name: string } | null; installs: number };

// What CrowdSync is, then its catalog once something is listed (docs/CROWDSYNC.md "Catalog"). No mockup: built from docs/DESIGN.md on the Guilds directory's layout.
export default async function Catalog({ searchParams }: { searchParams: Promise<{ q?: string; cursor?: string }> }) {
  const q = await searchParams;
  const { data } = await apiGet<{ items: Item[]; next_cursor: string | null; starter: BoardDef }>(`/api/crowdsync?${new URLSearchParams({ q: q.q ?? "", cursor: q.cursor ?? "" })}`);
  return <div className="teams-page"><header><span className="eyebrow">CrowdSync</span><h1>Play along with the stream</h1>
    <p>A streamer&apos;s board is a set of buttons beside the stream. Press one and it happens on the stream, for everyone watching.</p></header>
    <div className="guild-grid crowdsync-ways">
      <section className="panel"><h2>Watching</h2><p>Look for the Board by the chat. Some buttons are free. The rest cost Engagement Valor, which you earn on each channel by watching, chatting and following.</p><Link className="button quiet" href="/browse">Find a live stream</Link></section>
      <section className="panel"><h2>Streaming</h2><p>Switch on the starter board in one click, or build your own with effects, messages, shared goals and OBS scene changes. You set the costs and can pause it any time.</p><Link className="button quiet" href="/studio/board">Set up your board</Link></section>
      <section className="panel"><h2>Making a game</h2><p>Let viewers press buttons inside your game, with kits for JavaScript, Unity and Unreal, and list it here for streamers to find.</p><Link className="button quiet" href="/developers#crowdsync-games">Connect your game</Link></section>
    </div>
    {data && !q.q && !q.cursor && <section aria-labelledby="starter"><h2 id="starter">The starter board</h2><p className="muted">A picture of what viewers see. Nothing here can be pressed.</p><div className="panel board-panel"><BoardPreview board={data.starter} /></div></section>}
    {!data ? <p role="alert">The catalog could not be loaded. Please try again.</p> : (data.items.length > 0 || q.q || q.cursor) && <section aria-labelledby="catalog"><h2 id="catalog">Games and boards</h2>
    <p>Games your viewers can play along with, and boards you can add to your own channel. Staff review every listing. They&apos;re shown newest first: nothing here is ranked or paid for.</p>
    <form className="row guild-search" action="/crowdsync"><label className="field">Find by name<input type="search" name="q" defaultValue={q.q} maxLength={40} /></label><button>Search</button></form>
      <div className="guild-grid">{data.items.map(item => <article key={item.slug} className="panel guild-card"><Avatar sizes={item.icon} name={item.name} size={64} /><div>
        <h2><Link href={`/crowdsync/${item.slug}`}>{item.name}</Link></h2>
        <p>{item.summary}</p>
        <span className="muted">{item.sets_own_board ? "Game with its own board" : "Board"}{item.developer && ` · by ${item.developer.display_name}`} · {item.installs.toLocaleString("en-US")} {item.installs === 1 ? "channel" : "channels"}</span>
      </div></article>)}</div>
      {data.items.length === 0 && <div className="empty-state"><p><strong>{q.q ? `Nothing matches “${q.q}”.` : "Nothing more is listed."}</strong></p><p><Link href="/crowdsync">Back to CrowdSync</Link></p></div>}
      {data.next_cursor && <Link className="button quiet" href={`/crowdsync?${new URLSearchParams({ q: q.q ?? "", cursor: data.next_cursor })}`}>More</Link>}
    </section>}
  </div>;
}
