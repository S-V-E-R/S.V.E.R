"use client";
import { ArrowIcon } from "../shell/Icons";
import { useCallback, useEffect, useState } from "react";
import { Avatar } from "../Avatar";
import { Section, Status, type SaveState } from "../Form";
import { send, useLoad } from "../../lib/client-api";
import { GuildEmblem } from "../Guilds";
import type { Chip, GuildSeat } from "../../lib/types";

/** A seat holds a channel or a guild (an org); guilds are saved as `g/{slug}`. */
type Member = { position: number; user: Chip | null; guild: GuildSeat | null; available: boolean };
const key = (m: Pick<Member, "user" | "guild">) => m.guild ? `g/${m.guild.slug}` : m.user?.username ?? "";
const Seat = ({ m }: { m: Pick<Member, "user" | "guild"> }) => m.guild
  ? <span className="row"><GuildEmblem guild={{ name: m.guild.name, tag: m.guild.tag, avatar: m.guild.image }} size={32} /> {m.guild.name} <span className="handle">{m.guild.verified ? "Verified org" : "Guild"}</span></span>
  : <span className="row"><Avatar sizes={m.user?.avatar ?? null} name={m.user?.display_name ?? ""} size={32} /> {m.user?.display_name} {m.user?.username && <span className="handle">@{m.user.username}</span>}</span>;
/** `suggestFollows` (first-time setup) offers the people you follow before you type (docs/PROFILES.md "First-time setup"). */
export function WarCouncilEditor({ embedded = false, suggestFollows = false, onSaved }: { embedded?: boolean; suggestFollows?: boolean; onSaved?: () => void }) {
  const [members, setMembers] = useState<Member[] | null>(null);
  const [revision, setRevision] = useState<number>();
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<Chip[]>([]);
  const [guilds, setGuilds] = useState<GuildSeat[]>([]);
  const [state, setState] = useState<SaveState>({});
  const [follows, setFollows] = useState<Chip[]>([]);
  // Short queries show the people you follow (setup only); stale results stay hidden until the next search lands.
  const browsing = query.trim().length < 2;
  const shown = browsing ? follows : results;
  const load = useCallback(async () => { const r = await send<{ members: Member[]; revision: number }>("GET", "/api/me/war-council"); if (r.ok) { setMembers(r.data.members); setRevision(r.data.revision); } else setState(r); }, []);
  useLoad(load);
  const loadFollows = useCallback(async () => { if (!suggestFollows) return; const r = await send<{ items: { user: Chip }[] }>("GET", "/api/me/following"); if (r.ok) setFollows(r.data.items.map(i => i.user)); }, [suggestFollows]);
  useLoad(loadFollows);
  useEffect(() => {
    if (query.trim().length < 2) return;
    const timer = setTimeout(async () => { const r = await send<{ results: Chip[]; guilds?: GuildSeat[] }>("GET", `/api/me/war-council/search?q=${encodeURIComponent(query.trim())}`); if (r.ok) { setResults(r.data.results); setGuilds(r.data.guilds ?? []); } }, 300);
    return () => clearTimeout(timer);
  }, [query]);
  if (!members) return state.error ? <Status state={state} /> : <p className="loading">Loading…</p>;
  const taken = new Set(members.map(key));
  const options: Pick<Member, "user" | "guild">[] = members.length < 8
    ? [...shown.map(user => ({ user, guild: null })), ...(browsing ? [] : guilds.map(guild => ({ user: null, guild })))].filter(o => !taken.has(key(o)))
    : [];
  const move = (i: number, d: number) => { const next = [...members]; [next[i], next[i + d]] = [next[i + d], next[i]]; setMembers(next); };
  async function save() {
    const result = await send<{ revision: number }>("PUT", "/api/me/war-council", { members: members!.map(key).filter(Boolean), revision });
    setState(result.ok ? { saved: "War Council saved." } : result);
    if (result.ok) { load(); onSaved?.(); }
  }
  return <>{!embedded && <h1>War Council</h1>}
    <Section title="Your Top 8" intro="Pick up to 8 channels and guilds you collaborate with or stand behind, and put them in order. The first seat wears the crown. Seats that become unavailable are hidden from visitors.">
      <ol className="list">{members.map((m, i) => <li key={key(m) || i} className="row between">
        <span className="row"><Seat m={m} />{!m.available && <span className="badge">Unavailable</span>}</span>
        <span className="row"><button type="button" className="small quiet" disabled={i === 0} onClick={() => move(i, -1)} aria-label="Move up"><ArrowIcon dir="up" /></button><button type="button" className="small quiet" disabled={i === members.length - 1} onClick={() => move(i, 1)} aria-label="Move down"><ArrowIcon dir="down" /></button><button type="button" className="small quiet" onClick={() => setMembers(members.filter((_, j) => j !== i))}>Remove</button></span>
      </li>)}</ol>
      {members.length < 8 ? <label className="field"><span>Add a channel or guild</span><input value={query} onChange={e => setQuery(e.target.value)} placeholder="Search by username or guild name" /></label> : <p className="muted">Your War Council is full.</p>}
      {options.length > 0 && browsing && <p className="muted">People you follow</p>}
      {options.length > 0 && <ul className="list">{options.map(o => <li key={key(o)}><button type="button" className="link-button" onClick={() => { setMembers([...members, { position: members.length + 1, ...o, available: true }]); setQuery(""); }}><Seat m={o} /></button></li>)}</ul>}
      <button type="button" className="small" onClick={save}>Save War Council</button>
      <Status state={state} />
    </Section></>;
}
