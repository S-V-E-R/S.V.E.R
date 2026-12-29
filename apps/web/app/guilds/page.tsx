import Link from "next/link";
import { apiGet } from "../../lib/server-api";
import type { Guild } from "../../lib/guilds";
import { GuildCard } from "../../components/Guilds";
import { TournamentCards } from "../../components/Tournaments";
import type { TournamentCard } from "../../lib/tournaments";
import "../../styles/profiles.css";
import "../../styles/teams.css";
import { publicMeta } from "../../lib/seo";
export const metadata = publicMeta("Guilds: find a stream team | S.V.E.R", "Find a stream team across all three factions.", "/guilds");
export default async function Guilds({ searchParams }: { searchParams: Promise<{ q?: string; offset?: string }> }) {
  const q = await searchParams;
  const query = new URLSearchParams({ q: q.q ?? "", offset: q.offset ?? "0" });
  const [{ data }, cups] = await Promise.all([apiGet<{ items: Guild[]; next_offset: number | null }>(`/api/guilds?${query}`), apiGet<{ items: TournamentCard[] }>("/api/tournaments")]);
  return <div className="teams-page"><header><span className="eyebrow">Play. Build. Make. Together.</span><h1>Guilds</h1><p>Find a stream team across all three factions. Guilds with someone live come first.</p><Link className="button quiet" href="/studio/guilds">My guilds &amp; applications</Link></header>
    <form className="row guild-search" action="/guilds"><label className="field">Find a guild<input type="search" name="q" defaultValue={q.q} maxLength={100} /></label><button>Search</button></form>
    {!data ? <p role="alert">Guilds could not be loaded. Please try again.</p> : <><div className="guild-grid">{data.items.map(g => <GuildCard key={g.id} guild={g} />)}</div>{data.items.length === 0 && <div className="empty-state"><p><strong>{q.q ? `No guilds match “${q.q}”.` : "No guilds yet."}</strong></p><p>{q.q && <><Link href="/guilds">See every guild</Link> · </>}<Link href="/studio/guilds">Start a team in Creator Studio</Link></p></div>}{data.next_offset !== null && <Link className="button quiet" href={`/guilds?${new URLSearchParams({ q: q.q ?? "", offset: String(data.next_offset) })}`}>More guilds</Link>}</>}
    {!q.q && !q.offset && !!cups.data?.items.length && <section className="section"><h2>Tournaments</h2><TournamentCards items={cups.data.items} /></section>}
  </div>;
}
