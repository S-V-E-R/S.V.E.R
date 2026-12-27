"use client";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from "react";
import { send } from "../lib/client-api";
import { awaiting, entryName, formatText, formats, localInput, matchLabels, ordinal, played, roles, roundName, statuses, teams, type Entry, type Format, type Match, type Tournament, type TournamentCard, type TournamentPage, type TournamentRecord } from "../lib/tournaments";
import type { Chip } from "../lib/types";
import { Avatar } from "./Avatar";
import { Bracket, MatchTile, Standings } from "./Bracket";
import { CopyButton } from "./CopyButton";
import { Crest } from "./FactionIdentity";
import { GamePicker } from "./GamePicker";
import { ReportButton, TakeDownLink } from "./Report";
import { LocalTime, useBrowser } from "./Text";
import { UsernameInput } from "./UsernameInput";
import "../styles/tournaments.css";

export function TournamentCards({ items, guild = true }: { items: TournamentCard[]; guild?: boolean }) {
  return <ul className="cup-cards">{items.map(t => <li key={t.id} className="panel">
    <p className="eyebrow">{t.category} · {teams(t.team_size)}</p>
    <h3><Link href={`/g/${t.guild.slug}/tournaments/${t.id}`}>{t.title}</Link></h3>
    <p className="muted">{t.status === "COMPLETED" ? t.champion ? `Won by ${t.champion}` : "Finished" : <>{t.status === "LIVE" ? "Under way" : <LocalTime iso={t.starts_at} />} · {formats[t.format]}</>}{t.entries > 0 && ` · ${t.entries} ${t.status === "OPEN" ? `of ${t.capacity} signed up` : t.team_size > 1 ? "teams" : "players"}`}</p>
    {guild && <p><Link href={`/g/${t.guild.slug}`}>{t.guild.name}</Link>{t.guild.verified && <span className="muted"> · Verified organization</span>}</p>}
  </li>)}</ul>;
}
/** A guild's tournaments on its own page. Members of the public see it once there is one. */
export function GuildTournaments({ items, slug, host }: { items: TournamentCard[]; slug: string; host: boolean }) {
  if (!items.length && !host) return null;
  return <section className="section"><h2>Tournaments</h2>
    {items.length > 0 ? <TournamentCards items={items} guild={false} /> : <p className="muted">Host one with signups, check-in, a bracket and casters.</p>}
    {host && <Link className="button small" href={`/g/${slug}/tournaments/new`}>Host a tournament</Link>}
  </section>;
}
/** A channel's About tab: tournaments they finished, with their record, and ones they cast. */
export function TournamentHistory({ record }: { record: TournamentRecord | null }) {
  if (!record || !record.played.length && !record.cast.length) return null;
  return <section className="panel section"><h2>Tournaments</h2>
    {record.played.length > 0 && <><p>{record.wins} won, {record.losses} lost</p><ul className="list">{record.played.map(t => <li key={t.id}><Link href={`/g/${t.guild}/tournaments/${t.id}`}>{t.title}</Link><p className="muted">{t.place && `${ordinal(t.place)} of ${t.entries} · `}{t.wins}–{t.losses} · {t.category}{t.team && ` · ${t.team}`} · <LocalTime iso={t.ended_at} options={{ dateStyle: "medium" }} /></p></li>)}</ul></>}
    {record.cast.length > 0 && <><h3>Casting</h3><ul className="list">{record.cast.map(t => <li key={t.id}><Link href={`/g/${t.guild}/tournaments/${t.id}`}>{t.title}</Link><p className="muted">{roles[t.role]} · {t.category} · <LocalTime iso={t.ended_at} options={{ dateStyle: "medium" }} /></p></li>)}</ul></>}
  </section>;
}

const options = (values: number[], label: (n: number) => string) => values.map(n => <option key={n} value={n}>{label(n)}</option>);
/** Hosts a tournament, or edits one that hasn't started. */
export function TournamentForm({ slug, initial }: { slug: string; initial?: Tournament }) {
  const router = useRouter();
  const browser = useBrowser();
  const [format, setFormat] = useState<Format>(initial?.format ?? "SINGLE");
  const [swiss, setSwiss] = useState(initial?.swiss_rounds ? `r${initial.swiss_rounds}` : `w${initial?.swiss_wins ?? 3}`);
  const [playoff, setPlayoff] = useState(initial?.playoff ?? "");
  const [size, setSize] = useState(initial?.team_size ?? 1);
  const [category, setCategory] = useState(initial?.category.id ?? "");
  const [adults, setAdults] = useState(initial?.adults_only ?? false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const table = format === "SWISS" || format === "ROUND_ROBIN";
  const ends = table ? playoff : format;
  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault(); setBusy(true); setError("");
    const data = new FormData(event.currentTarget), number = (name: string) => Number(data.get(name)) || 0;
    const swissNumber = format === "SWISS" ? Number(swiss.slice(1)) : null;
    const result = await send<{ id: string }>(initial ? "PATCH" : "POST", initial ? `/api/tournaments/${initial.id}` : `/api/guilds/${slug}/tournaments`, {
      title: data.get("title"), category, rules: data.get("rules"), prize: data.get("prize"), format, playoff: table && playoff || null,
      swiss_rounds: swiss[0] === "r" ? swissNumber : null, swiss_wins: swiss[0] === "w" ? swissNumber : null, advance: number("advance") || null,
      third_place: data.has("third_place"), final_reset: data.has("final_reset"), team_size: size, substitutes: number("substitutes"), capacity: number("capacity"),
      best_of: number("best_of"), final_best_of: number("final_best_of"), adults_only: adults, starts_at: new Date(String(data.get("starts_at"))).toISOString(), revision: initial?.revision,
    });
    if (result.ok) { router.push(`/g/${slug}/tournaments/${initial?.id ?? result.data.id}`); router.refresh(); } else { setError(result.error); setBusy(false); }
  }
  return <form className="cup-form" onSubmit={save}>
    <section className="panel section"><h2>The basics</h2>
      <label className="field"><span>Name</span><input name="title" required maxLength={80} defaultValue={initial?.title} /></label>
      <GamePicker value={category} disabled={busy} onChange={(id, mature) => { setCategory(id); if (mature) setAdults(true); }} />
      <label className="field"><span>Starts (your local time)</span><input key={String(browser)} name="starts_at" type="datetime-local" required defaultValue={browser && initial ? localInput(initial.starts_at) : ""} /><small>Check-in opens an hour before.</small></label>
      <label className="checkbox"><input type="checkbox" checked={adults} onChange={e => setAdults(e.target.checked)} /> Players must be 18 or older</label>
    </section>
    <section className="panel section"><h2>Format</h2>
      <label className="field"><span>Format</span><select value={format} onChange={e => setFormat(e.target.value as Format)}>{Object.entries(formats).map(([v, l]) => <option key={v} value={v}>{l}</option>)}</select>
        <small>{{ SINGLE: "Lose once and you're out.", DOUBLE: "The first loss drops you to the lower bracket. The second puts you out.", SWISS: "Everyone keeps playing opponents with the same record, never the same one twice while there's another choice.", ROUND_ROBIN: "Everyone plays everyone once. Up to 16 entries." }[format]}</small></label>
      {format === "SWISS" && <label className="field"><span>Length</span><select value={swiss} onChange={e => setSwiss(e.target.value)}>{options([2, 3, 4], n => `${n} wins go through, ${n} losses are out`).map(o => <option key={`w${o.key}`} value={`w${o.key}`}>{o.props.children}</option>)}{options([3, 4, 5, 6, 7, 8, 9], n => `${n} rounds`).map(o => <option key={`r${o.key}`} value={`r${o.key}`}>{o.props.children}</option>)}</select></label>}
      {table && <label className="field"><span>Playoff</span><select value={playoff} onChange={e => setPlayoff(e.target.value as typeof playoff)}><option value="">None: the table decides</option><option value="SINGLE">Single elimination</option><option value="DOUBLE">Double elimination</option></select></label>}
      {table && playoff && !(format === "SWISS" && swiss[0] === "w") && <label className="field"><span>Reach the playoff</span><select name="advance" defaultValue={initial?.advance ?? 4}>{options([2, 4, 8, 16], n => `Top ${n}`)}</select></label>}
      {ends === "SINGLE" && <label className="checkbox"><input type="checkbox" name="third_place" defaultChecked={initial?.third_place} /> Play a match for third place</label>}
      {ends === "DOUBLE" && <label className="checkbox"><input type="checkbox" name="final_reset" defaultChecked={initial?.final_reset ?? true} /> Bracket reset: whoever comes from the lower bracket has to win the grand final twice</label>}
      <div className="cup-fields">
        <label className="field"><span>Team size</span><select value={size} onChange={e => setSize(Number(e.target.value))}>{options([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], n => n === 1 ? "Solo" : `${n} players`)}</select></label>
        {size > 1 && <label className="field"><span>Substitutes</span><select name="substitutes" defaultValue={initial?.substitutes ?? 0}>{options([0, 1, 2, 3, 4, 5], n => n ? `Up to ${n}` : "None")}</select></label>}
        <label className="field"><span>Most {size > 1 ? "teams" : "players"}</span><select key={String(format === "ROUND_ROBIN")} name="capacity" defaultValue={initial && (format !== "ROUND_ROBIN" || initial.capacity <= 16) ? initial.capacity : 16}>{options([4, 8, 16, 32, 64].filter(n => format !== "ROUND_ROBIN" || n <= 16), String)}</select></label>
        <label className="field"><span>Matches</span><select name="best_of" defaultValue={initial?.best_of ?? 1}>{options([1, 3, 5, 7], n => `Best of ${n}`)}</select></label>
        <label className="field"><span>Final</span><select name="final_best_of" defaultValue={initial?.final_best_of ?? 3}>{options([1, 3, 5, 7], n => `Best of ${n}`)}</select></label>
      </div>
    </section>
    <section className="panel section"><h2>Rules and prizes</h2>
      <label className="field"><span>Rules</span><textarea name="rules" rows={8} maxLength={5000} defaultValue={initial?.rules} placeholder="Map, settings, how to join the lobby, how long to wait for a no-show" /></label>
      <label className="field"><span>Prizes (optional)</span><input name="prize" maxLength={200} defaultValue={initial?.prize} /><small>Your guild provides any prizes. S.V.E.R doesn&apos;t collect entry fees or hold prize money.</small></label>
      <p className="small-print">Check the game publisher&apos;s tournament rules first. Some games, Call of Duty among them, need a license.</p>
    </section>
    {error && <p role="alert" className="form-message error">{error}</p>}
    <div className="row"><button disabled={busy || !category}>{initial ? "Save changes" : "Open signups"}</button><Link className="button quiet" href={initial ? `/g/${slug}/tournaments/${initial.id}` : `/g/${slug}`}>Cancel</Link></div>
  </form>;
}

function Person({ user, children }: { user: Chip; children?: ReactNode }) {
  return <span className="cup-person"><Avatar sizes={user.avatar} name={user.display_name} size={32} />{user.faction && <Crest faction={user.faction} size={18} />}<span>{user.linked && user.username ? <Link href={`/${user.username}`}>{user.display_name}</Link> : user.display_name}{children}</span></span>;
}
const Watch = ({ user }: { user: Chip }) => user.live && user.username ? <Link className="button small quiet" href={`/${user.username}/live`}><span className="badge live">LIVE</span> {user.display_name}</Link> : null;
type Act = (body: Record<string, unknown>, done?: string) => Promise<boolean>;

/** The team link's code. It's in the fragment, which browsers never send, so it stays out of server
 *  logs; this tab remembers it through signing in. */
function useJoinCode(id: string) {
  const browser = useBrowser(), key = `join-${id}`;
  let saved = "";
  try { if (browser) saved = sessionStorage.getItem(key) ?? ""; } catch { /* storage is off: the link still works while signed in */ }
  const code = browser && new URLSearchParams(location.hash.slice(1)).get("join") || saved;
  useEffect(() => { try { if (code) sessionStorage.setItem(key, code); } catch { /* as above */ } }, [key, code]);
  return code;
}
export function TournamentHub({ initial }: { initial: TournamentPage }) {
  const joinCode = useJoinCode(initial.tournament.id);
  const [page, setPage] = useState(initial);
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  const { tournament: t, guild: g, entries, matches, viewer: v } = page;
  const path = `/api/tournaments/${t.id}`;
  const reload = useCallback(async () => { const r = await send<TournamentPage>("GET", path); if (r.ok) setPage(r.data); setNow(Date.now()); }, [path]);
  const running = t.status === "OPEN" || t.status === "LIVE";
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(() => { if (!document.hidden) void reload(); }, 20000);
    return () => clearInterval(timer);
  }, [running, reload]);
  const act: Act = async (body, done = "Saved.") => {
    setBusy(true); const r = await send("POST", `${path}/actions`, body); setNotice(r.ok ? done : r.error); await reload(); setBusy(false); return r.ok;
  };
  const mine = entries.find(e => e.id === v.entry);
  const labels = matchLabels(matches), shown = matches.filter(m => played(m) && (m.a || m.b || m.starts_at || v.can_manage || v.casting));
  const featured = matches.find(m => m.n === t.featured);
  const podium = entries.filter(e => e.place && e.place <= 3).sort((a, b) => a.place! - b.place!);
  const casters = page.casters.filter(c => c.accepted);
  const name = (id: string | null) => entryName(entries.find(e => e.id === id));
  const has = { bracket: matches.some(m => m.stage === "FINAL"), table: page.standings.length > 0 };
  const team = t.team_size > 1;
  return <div className="guild-page cup-page">
    <nav className="row guild-nav" aria-label="Tournament"><Link href={`/g/${g.slug}`}>{g.name}</Link>{shown.length > 0 && <a href="#matches">Matches</a>}{entries.length > 0 && <a href="#players">{team ? "Teams" : "Players"}</a>}{casters.length > 0 && <a href="#casters">Casters</a>}<a href="#rules">Rules</a>{v.can_manage && <a href="#manage">Manage</a>}</nav>
    <header className="panel cup-header">
      <p className="eyebrow">{t.category.name} · {teams(t.team_size)}{t.substitutes > 0 && ` with up to ${t.substitutes} ${t.substitutes === 1 ? "substitute" : "substitutes"}`}</p>
      <h1>{t.title}</h1>
      <p><span className="badge">{statuses[t.status]}</span>{t.adults_only && <> <span className="badge">18+</span></>}</p>
      <dl className="cup-facts">
        <div><dt>{t.status === "OPEN" ? "Starts" : "Started"}</dt><dd><LocalTime iso={t.started_at ?? t.starts_at} /></dd></div>
        <div><dt>Format</dt><dd>{formatText(t)}</dd></div>
        <div><dt>Matches</dt><dd>Best of {t.best_of}{t.final_best_of !== t.best_of && `, final best of ${t.final_best_of}`}</dd></div>
        {entries.length > 0 && <div><dt>{team ? "Teams" : "Players"}</dt><dd>{entries.length}{t.status === "OPEN" && ` of ${t.capacity}`}</dd></div>}
        {t.prize && <div><dt>Prizes</dt><dd>{t.prize}</dd></div>}
      </dl>
    </header>
    {notice && <p role="status" className="form-message">{notice}</p>}
    {t.status === "COMPLETED" && podium.length > 0 && <section className="panel section cup-podium" aria-label="Result">{podium.map(e => <div key={e.id} data-place={e.place}><p className="eyebrow">{e.place === 1 ? "Champion" : ordinal(e.place!)}</p><p className="cup-winner">{entryName(e)}</p>{e.name && <p className="muted">{e.players.map(p => p.user.display_name).join(", ")}</p>}</div>)}</section>}
    <Yours page={page} mine={mine} joinCode={joinCode} now={now} busy={busy} act={act} labels={labels} />
    {featured && played(featured) && t.status === "LIVE" && <section className="panel section"><h2>On the cast</h2><div className="cup-now"><MatchTile match={featured} matches={matches} entries={entries} labels={labels} /><div className="row">{casters.filter(c => c.user.live && (!c.matches.length || c.matches.includes(featured.n))).map(c => <Watch key={c.user.username} user={c.user} />)}</div></div></section>}
    {has.bracket && <section className="section"><h2>{has.table ? "Playoff" : "Bracket"}</h2><Bracket matches={matches} entries={entries} featured={t.status === "LIVE" ? t.featured : null} /></section>}
    {has.table && <section className="section"><h2>Standings</h2><Standings standings={page.standings} entries={entries} /><p className="small-print">Ties are split by Buchholz (BH, wins of everyone they played), then Sonneborn-Berger (SB, wins of everyone they beat), then game difference.</p></section>}
    {shown.length > 0 && <section className="section" id="matches"><h2>Matches</h2>{[...new Set(shown.map(m => roundName(m, matches)))].map(round => {
      const games = shown.filter(m => roundName(m, matches) === round);
      return <details key={round} className="panel cup-round" open={games.some(m => m.state !== "done")}><summary>{round}</summary><ul className="list">{games.map(m => {
        const on = casters.filter(c => c.matches.includes(m.n)), sides = [m.a, m.b].map((id, b) => id ? name(id) : awaiting(m, !!b, matches, labels));
        const live = entries.filter(e => e.id === m.a || e.id === m.b).flatMap(e => e.players).filter(p => p.user.live);
        return <li key={m.n} className="cup-match"><div className="cup-match-line"><span className="match-label">{labels.get(m.n)}</span><strong>{sides[0] === sides[1] ? sides[0] : <>{sides[0]}{m.a_score !== null ? ` ${m.a_score} – ${m.b_score} ` : " v "}{sides[1]}</>}</strong>
          <span className="muted">{m.state === "done" ? `${name(m.winner)} won${m.forfeit ? " by forfeit" : ""}` : m.state === "disputed" ? "Scores differ: the guild decides" : m.starts_at ? <LocalTime iso={m.starts_at} /> : m.state === "ready" ? "Ready to play" : m.state === "reported" ? "Waiting for the other score" : ""}{on.length > 0 && ` · Cast by ${on.map(c => c.user.display_name).join(", ")}`}</span></div>
          {m.state !== "done" && live.length > 0 && <div className="row">{live.map(p => <Watch key={p.user.username} user={p.user} />)}</div>}
          {(v.can_manage || v.casting) && t.status !== "CANCELLED" && <ManageMatch match={m} page={page} busy={busy} act={act} sides={sides} />}</li>;
      })}</ul></details>;
    })}</section>}
    {entries.length > 0 && <section className="section" id="players"><h2>{team ? "Teams" : "Players"}</h2><ul className="cup-roster">{entries.map(e => { const about = [e.seed && `Seed ${e.seed}`, e.place && ordinal(e.place), e.out && "Withdrew", t.status === "OPEN" && e.checked_in && "Checked in"]; return <li key={e.id} className="panel">
      {team && <p className="row between"><strong>{e.name}</strong><span className="muted">{about.filter(Boolean).join(" · ")}</span></p>}
      <ul>{e.players.map((p, i) => <li key={p.user.username ?? i}><Person user={p.user}><small className="muted">{[...team ? [p.captain && "Captain"] : about, p.handle, p.record && `${p.record[0]}–${p.record[1]} on S.V.E.R`].filter(Boolean).join(" · ")}</small></Person></li>)}</ul>
      {v.can_manage && running && !e.out && <div className="row">{t.status === "OPEN" && <><form className="row tight" onSubmit={ev => { ev.preventDefault(); void act({ action: "seed", entry: e.id, seed: Number(new FormData(ev.currentTarget).get("seed")) || null }, "Seed saved."); }}><input name="seed" type="number" min={1} max={64} defaultValue={e.seed ?? ""} aria-label={`Seed for ${entryName(e)}`} placeholder="Seed" /><button className="small quiet" disabled={busy}>Save seed</button></form>{!e.checked_in && <button className="small quiet" disabled={busy} onClick={() => act({ action: "check_in", entry: e.id }, "Checked in.")}>Check in</button>}</>}<button className="small quiet" disabled={busy} onClick={() => { if (window.confirm(t.status === "OPEN" ? `Remove ${entryName(e)}?` : `Remove ${entryName(e)}? Their open match goes to the opponent.`)) void act({ action: "remove_entry", entry: e.id }, "Removed."); }}>Remove</button></div>}
    </li>; })}</ul></section>}
    {casters.length > 0 && <section className="section" id="casters"><h2>Casters</h2><ul className="cup-talent">{casters.map((c, i) => <li key={c.user.username ?? i} className="panel"><Avatar sizes={c.user.avatar} name={c.user.display_name} size={72} /><div><p className="eyebrow">{roles[c.role]}</p><h3>{c.user.linked && c.user.username ? <Link href={`/${c.user.username}`}>{c.user.display_name}</Link> : c.user.display_name}</h3>{c.matches.length > 0 && <p className="muted">Casting {c.matches.map(n => labels.get(n)).filter(Boolean).join(", ")}</p>}<Watch user={c.user} /></div></li>)}</ul></section>}
    <section className="panel section" id="rules"><h2>Rules</h2><p className="guild-copy">{t.rules || "The host hasn't added rules. Ask the guild if something is unclear."}</p>
      <p>Both captains report the score after a match. When the two scores agree, the result stands. When they differ, the guild decides.</p>
      <p className="small-print">{g.name} runs this tournament and provides any prizes.</p></section>
    {v.can_manage && <Manage page={page} now={now} busy={busy} act={act} />}
    <div className="row">{v.signed_in && <ReportButton target={{ target_type: "tournament", target_id: t.id }} label="Report tournament" />}<TakeDownLink target={{ target_type: "tournament", target_id: t.id }} /></div>
  </div>;
}

/** What the viewer can do next: sign up, join a team, check in, report a score, or answer an invitation to cast. */
function Yours({ page, mine, joinCode, now, busy, act, labels }: { page: TournamentPage; mine: Entry | undefined; joinCode: string; now: number; busy: boolean; act: Act; labels: Map<number, string> }) {
  const { tournament: t, guild: g, entries, matches, viewer: v } = page;
  const browser = useBrowser();
  const team = t.team_size > 1, here = `/g/${g.slug}/tournaments/${t.id}`;
  const open = t.status === "OPEN", full = entries.length >= t.capacity;
  const submit = (event: FormEvent<HTMLFormElement>, action: string, done: string, more = {}) => { event.preventDefault(); void act({ ...Object.fromEntries(new FormData(event.currentTarget)), action, ...more }, done); };
  const handle = <label className="field"><span>Your in-game name</span><input name="handle" required maxLength={40} /><small>Shown to the players and the guild&apos;s team, not the public.</small></label>;
  // In a round robin every match is open at once; elsewhere there is one, or one still waiting for an opponent.
  const unplayed = matches.filter(m => mine && m.state !== "done" && played(m) && (m.a === mine.id || m.b === mine.id));
  const ready = unplayed.filter(m => m.a && m.b), games = ready.length ? ready : unplayed.slice(0, 1);
  return <>
    {v.casting === false && (open || t.status === "LIVE") && <section className="panel section"><h2>You&apos;re invited to cast</h2><p>Accept to be listed as a caster and choose which match is on the cast.</p><div className="row"><button disabled={busy} onClick={() => act({ action: "accept_cast" }, "You're casting this tournament.")}>Accept</button><button className="quiet" disabled={busy} onClick={() => act({ action: "decline_cast" }, "Invitation declined.")}>Decline</button></div></section>}
    {v.casting && (open || t.status === "LIVE") && <section className="panel section"><h2>You&apos;re casting</h2><p>Take matches and set the one on the cast under Matches. To show the players&apos; streams beside yours, <Link href="/studio/guilds#co-streams">start a co-stream</Link>.</p><OverlayLinks t={t} /><button className="small quiet" disabled={busy} onClick={() => { if (window.confirm("Stop casting this tournament?")) void act({ action: "decline_cast" }, "You're no longer casting."); }}>Stop casting</button></section>}
    {open && !v.signed_in && <p><Link className="button" href={`/login?next=${encodeURIComponent(here)}`}>{joinCode ? "Sign in to join the team" : "Sign in to sign up"}</Link></p>}
    {open && v.signed_in && !mine && (team && joinCode ? <section className="panel section"><h2>Join your team</h2><form onSubmit={e => submit(e, "join", "You're on the team.", { code: joinCode })}>{handle}<button disabled={busy}>Join team</button></form></section>
      : full ? <p className="muted">This tournament is full.</p>
      : <section className="panel section"><h2>{team ? "Sign up a team" : "Sign up"}</h2>{team && <p>You&apos;ll be the captain. After this you get a link to send your teammates. Joining someone else&apos;s team? Ask their captain for the link.</p>}<form onSubmit={e => submit(e, "enter", "You're signed up. Check in during the hour before the start.")}>{team && <label className="field"><span>Team name</span><input name="name" required minLength={2} maxLength={30} /></label>}{handle}<button disabled={busy}>Sign up</button></form></section>)}
    {open && mine && <section className="panel section"><h2>{team ? mine.name : "You're signed up"}</h2>
      {team && <p>{mine.players.length} of {t.team_size} players{t.substitutes > 0 && `, plus up to ${t.substitutes} ${t.substitutes === 1 ? "substitute" : "substitutes"}`}.</p>}
      {v.join_code && mine.players.length < t.team_size + t.substitutes && browser && <p>Send this link to your teammates: <code className="cup-link">{`${location.origin}${here}#join=${v.join_code}`}</code> <CopyButton value={`${location.origin}${here}#join=${v.join_code}`} label="team link" /></p>}
      {mine.checked_in ? <p>Checked in. The guild starts the tournament at <LocalTime iso={t.starts_at} />.</p>
        : now < new Date(t.checkin_at).getTime() ? <p>Check-in opens <LocalTime iso={t.checkin_at} />. {team ? "Teams" : "Players"} that don&apos;t check in lose their place.</p>
        : !v.captain ? <p>Your captain needs to check the team in.</p>
        : mine.players.length < t.team_size ? <p>Your team needs {t.team_size} players to check in.</p>
        : <button disabled={busy} onClick={() => act({ action: "check_in" }, "You're checked in.")}>Check in</button>}
      <div className="row">{v.captain && mine.players.filter(p => !p.captain && p.user.username).map(p => <button key={p.user.username} className="small quiet" disabled={busy} onClick={() => { if (window.confirm(`Remove ${p.user.display_name} from the team?`)) void act({ action: "remove_player", username: p.user.username }, "Removed. Your team link has changed."); }}>Remove {p.user.display_name}</button>)}<button className="small quiet" disabled={busy} onClick={() => { if (window.confirm(team && v.captain ? "Withdraw the whole team?" : "Leave this tournament?")) void act({ action: "leave" }, "You've left the tournament."); }}>{team && v.captain ? "Withdraw team" : "Leave"}</button></div></section>}
    {t.status === "LIVE" && mine && <section className="panel section"><h2>{games.length > 1 ? "Your matches" : "Your match"}</h2>{!games.length ? <p>{mine.out ? "You withdrew from this tournament." : "Nothing to play right now. You'll get a notification when your next match is ready."}</p> : games.map(m => <div key={m.n} className="cup-mine"><YourMatch match={m} page={page} mine={mine} busy={busy} act={act} labels={labels} /></div>)}
      {v.captain && !mine.out && <button className="small quiet" disabled={busy} onClick={() => { if (window.confirm("Withdraw? Your opponent wins your open match, and you can't come back in.")) void act({ action: "leave" }, "You've withdrawn."); }}>Withdraw</button>}</section>}
  </>;
}
function YourMatch({ match: m, page, mine, busy, act, labels }: { match: Match; page: TournamentPage; mine: Entry; busy: boolean; act: Act; labels: Map<number, string> }) {
  const { tournament: t, matches, entries, viewer: v } = page;
  const b = m.b === mine.id, them = entries.find(e => e.id === (b ? m.a : m.b));
  const best = m.stage === "FINAL" || m.stage === "RESET" ? t.final_best_of : t.best_of;
  const said = m.reports?.[b ? "b" : "a"], theirs = m.reports?.[b ? "a" : "b"];
  const [mineSaid, theySaid] = [said, theirs].map(s => s && (b ? [s[1], s[0]] : s));
  if (!them) return <p>{roundName(m, matches)}: waiting for {awaiting(m, !b, matches, labels).replace(/^./, c => c.toLowerCase())}.</p>;
  return <><p><strong>{labels.get(m.n)}, {roundName(m, matches)}</strong> against <strong>{entryName(them)}</strong>, best of {best}.{m.starts_at && <> It&apos;s set for <LocalTime iso={m.starts_at} />.</>}</p>
    <ul>{them.players.map((p, i) => <li key={p.user.username ?? i}><Person user={p.user}><small className="muted">{p.handle}</small></Person></li>)}</ul>
    {v.captain && <>{mineSaid && <p>You reported {mineSaid[0]}–{mineSaid[1]}.{m.state === "disputed" && theySaid ? ` They reported ${theySaid[1]}–${theySaid[0]} their way. Correct yours if it's wrong; otherwise the guild decides.` : " Waiting for the other captain."}</p>}{!mineSaid && theySaid && <p>They say it ended {theySaid[0]}–{theySaid[1]} from your side. Report the same score to confirm it.</p>}
      <form onSubmit={e => { e.preventDefault(); const f = new FormData(e.currentTarget); void act({ action: "report", n: m.n, mine: Number(f.get("mine")), theirs: Number(f.get("theirs")) }, "Score reported."); }}><div className="cup-fields"><label className="field"><span>Your wins</span><input name="mine" type="number" min={0} max={(best + 1) / 2} required defaultValue={mineSaid?.[0]} /></label><label className="field"><span>Their wins</span><input name="theirs" type="number" min={0} max={(best + 1) / 2} required defaultValue={mineSaid?.[1]} /></label></div><button disabled={busy}>{mineSaid ? "Correct my report" : "Report score"}</button></form></>}
  </>;
}

/** A match's controls: result and time for the guild; the cast for the guild and its casters. */
function ManageMatch({ match: m, page, busy, act, sides }: { match: Match; page: TournamentPage; busy: boolean; act: Act; sides: string[] }) {
  const { tournament: t, viewer: v } = page;
  const [open, setOpen] = useState(false);
  const casters = page.casters.filter(c => c.accepted && c.user.username);
  if (!open) return <button className="small quiet" onClick={() => setOpen(true)}>Manage<span className="sr-only"> {sides.join(" v ")}</span></button>;
  return <div className="cup-manage">
    {m.state === "disputed" && m.reports?.a && m.reports.b && <p>{sides[0]} reported {m.reports.a[0]}–{m.reports.a[1]}. {sides[1]} reported {m.reports.b[0]}–{m.reports.b[1]}.</p>}
    {v.can_manage && m.a && m.b && <form className="row" onSubmit={e => { e.preventDefault(); const f = new FormData(e.currentTarget); void act({ action: "result", n: m.n, a: Number(f.get("a")), b: Number(f.get("b")) }, "Result set."); }}>
      <label className="field"><span>{sides[0]}</span><input name="a" type="number" min={0} max={4} required defaultValue={m.a_score ?? undefined} /></label><label className="field"><span>{sides[1]}</span><input name="b" type="number" min={0} max={4} required defaultValue={m.b_score ?? undefined} /></label><button className="small" disabled={busy}>{m.state === "done" ? "Correct result" : "Set result"}</button></form>}
    {v.can_manage && m.a && m.b && <div className="row">{[m.a, m.b].map((id, i) => <button key={id} className="small quiet" disabled={busy} onClick={() => { if (window.confirm(`${sides[i]} wins by forfeit?`)) void act({ action: "result", n: m.n, winner: id }, "Result set."); }}>{sides[i]} wins by forfeit</button>)}</div>}
    {v.can_manage && m.state !== "done" && <form className="row" onSubmit={e => { e.preventDefault(); const at = String(new FormData(e.currentTarget).get("at")); void act({ action: "schedule", n: m.n, starts_at: at ? new Date(at).toISOString() : null }, at ? "Match time saved." : "Match time cleared."); }}><label className="field"><span>Match time (your local time)</span><input name="at" type="datetime-local" defaultValue={m.starts_at ? localInput(m.starts_at) : ""} /></label><button className="small quiet" disabled={busy}>Save time</button></form>}
    <div className="row">{t.status === "LIVE" && <button className="small quiet" disabled={busy} aria-pressed={t.featured === m.n} onClick={() => act({ action: "feature", n: t.featured === m.n ? null : m.n }, t.featured === m.n ? "Nothing is on the cast." : "This match is on the cast.")}>On the cast</button>}
      {(v.can_manage ? casters : []).map(c => { const on = c.matches.includes(m.n); return <button key={c.user.username} className="small quiet" disabled={busy} aria-pressed={on} onClick={() => act({ action: "cast", n: m.n, username: c.user.username, on: !on })}>{c.user.display_name} casts this</button>; })}
      <button className="small quiet" onClick={() => setOpen(false)}>Close</button></div>
  </div>;
}

function OverlayLinks({ t }: { t: Tournament }) {
  const browser = useBrowser();
  const table = t.format === "SWISS" || t.format === "ROUND_ROBIN";
  if (!browser) return null;
  const links = [["Match on the cast", ""], ...(!table || t.playoff ? [["Bracket", "?view=bracket"]] : []), ...(table ? [["Standings", "?view=standings"]] : [])];
  return <><h3>OBS overlays</h3><p>Add these as browser sources, 1920 by 1080. They update on their own.</p><ul className="list">{links.map(([label, query]) => { const url = `${location.origin}/overlay/tournament/${t.id}${query}`; return <li key={label}>{label}: <code className="cup-link">{url}</code> <CopyButton value={url} label={`${label} overlay link`} /></li>; })}</ul></>;
}
function Manage({ page, now, busy, act }: { page: TournamentPage; now: number; busy: boolean; act: Act }) {
  const { tournament: t, guild: g, entries } = page;
  const labels = matchLabels(page.matches);
  const running = t.status === "OPEN" || t.status === "LIVE", ready = entries.filter(e => e.checked_in).length;
  return <section className="panel section" id="manage"><h2>Manage</h2>
    {t.status === "OPEN" && <><p>{now < new Date(t.starts_at).getTime() ? <>You can start it from <LocalTime iso={t.starts_at} />. To begin sooner, change the time.</> : "It's time to start."} Only {t.team_size > 1 ? "full teams" : "players"} that checked in play. Seeds you set come first; everyone else is drawn at random.</p>
      <div className="row"><button disabled={busy || now < new Date(t.starts_at).getTime()} onClick={() => { if (window.confirm(`Start with ${ready} checked in? Signups close and the matches are drawn.`)) void act({ action: "start" }, "The tournament has started."); }}>Start tournament</button><Link className="button quiet" href={`/g/${g.slug}/tournaments/${t.id}/edit`}>Edit</Link></div></>}
    {t.status === "LIVE" && <p>Set results, times and casters under Matches. A result can be corrected until a match that depends on it is played.</p>}
    {running && <><h3>Casters</h3><ul className="list">{page.casters.map((c, i) => <li key={c.user.username ?? i} className="row between"><Person user={c.user}><small className="muted">{roles[c.role]}{!c.accepted && " · Invited"}</small></Person><button className="small quiet" disabled={busy} onClick={() => act({ action: "remove_caster", username: c.user.username }, "Caster removed.")}>Remove</button></li>)}</ul>
      <form onSubmit={async e => { e.preventDefault(); const form = e.currentTarget; if (await act({ ...Object.fromEntries(new FormData(form)), action: "invite_caster" }, "Invitation sent.")) form.reset(); }}><UsernameInput label="Invite a caster" required /><label className="field"><span>Role</span><select name="role">{Object.entries(roles).map(([value, label]) => <option key={value} value={value}>{label}</option>)}</select></label><button className="small" disabled={busy}>Invite</button></form></>}
    <OverlayLinks t={t} />
    {page.log.length > 0 && <details><summary>Log</summary><ul className="list">{page.log.map(e => <li key={e.id}><LocalTime iso={e.created_at} /> · {e.actor ?? "Deleted user"} {e.action === "started" ? "started the tournament" : e.action === "removed" ? `removed ${e.detail}` : `set ${labels.get(e.n!) ?? "a match"} to ${e.detail}`}</li>)}</ul></details>}
    {running && <button className="small danger" disabled={busy} onClick={() => { if (window.confirm("Cancel this tournament? Everyone who signed up is told. This can't be undone.")) void act({ action: "cancel" }, "Tournament cancelled."); }}>Cancel tournament</button>}
  </section>;
}
