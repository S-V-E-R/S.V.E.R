"use client";
import { useParams, useSearchParams } from "next/navigation";
import { useEffect, useRef, useState } from "react";
import { Bracket, Standings } from "../../../../components/Bracket";
import { send } from "../../../../lib/client-api";
import { awaiting, entryName, matchLabels, played, roundName, type TournamentPage } from "../../../../lib/tournaments";

/** A caster's OBS browser source (docs/TOURNAMENTS.md "Overlays"): the match on the cast, or `?view=`
 *  bracket or standings. Public, like the tournament page; a failed refresh keeps the last picture. */
export default function TournamentOverlay() {
  const { id } = useParams<{ id: string }>();
  const view = useSearchParams().get("view");
  const [page, setPage] = useState<TournamentPage | null>(null);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>, stopped = false;
    const load = async () => {
      const result = await send<TournamentPage>("GET", `/api/tournaments/${encodeURIComponent(id)}`);
      if (stopped) return;
      if (result.ok) setPage(result.data);
      else if (result.status === 404) setPage(null);
      timer = setTimeout(load, 5000);
    };
    void load();
    return () => { stopped = true; clearTimeout(timer); };
  }, [id]);
  // The whole bracket or table, as large as fits the source.
  const full = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const fit = () => {
      const box = full.current;
      if (box) box.style.transform = `scale(${Math.min(2, (innerWidth - 96) / box.offsetWidth, (innerHeight - 96) / box.offsetHeight)})`;
    };
    fit();
    window.addEventListener("resize", fit);
    return () => window.removeEventListener("resize", fit);
  }, [page, view]);
  const m = page?.matches.find(x => x.n === page.tournament.featured);
  const labels = matchLabels(page?.matches ?? []);
  const side = (b: boolean) => m && page ? entryName(page.entries.find(e => e.id === (b ? m.b : m.a))) || awaiting(m, b, page.matches, labels) : "";
  const casters = page?.casters.filter(c => c.accepted && (!page.casters.some(x => x.matches.includes(m?.n ?? 0)) || c.matches.includes(m?.n ?? 0))) ?? [];
  return <main className="cup-overlay">
    <style>{"html,body{background:transparent!important}"}</style>
    {page && (view === "bracket" ? page.matches.some(x => x.stage === "FINAL") && <div className="cup-full" ref={full}><h1>{page.tournament.title}</h1><Bracket matches={page.matches} entries={page.entries} featured={page.tournament.featured} /></div>
      : view === "standings" ? page.standings.length > 0 && <div className="cup-full" ref={full}><h1>{page.tournament.title}</h1><Standings standings={page.standings} entries={page.entries} limit={16} /></div>
      : m && played(m) && <section className="cup-board"><p className="cup-board-top"><span>{page.tournament.title}</span><span>{roundName(m, page.matches)}</span></p><div className="cup-board-sides"><span>{side(false)}</span><span className="cup-board-score">{m.a_score !== null ? `${m.a_score} – ${m.b_score}` : "v"}</span><span>{side(true)}</span></div>{casters.length > 0 && <p className="cup-board-casters">Cast by {casters.map(c => c.user.display_name).join(" and ")}</p>}</section>)}
  </main>;
}
