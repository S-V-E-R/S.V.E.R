import { awaiting, entryName, matchLabels, played, roundName, type Entry, type Match, type Standing } from "../lib/tournaments";
import { LocalTime } from "./Text";
import "../styles/tournaments.css";

type Props = { matches: Match[]; entries: Entry[]; featured?: number | null };
const states: Partial<Record<Match["state"], string>> = { ready: "Ready", reported: "One score in", disputed: "Scores differ" };

/** One match: its number, then a line per side with seed, name and score. */
export function MatchTile({ match: m, matches, entries, labels, featured }: Props & { match: Match; labels: Map<number, string> }) {
  const side = (b: boolean) => {
    const entry = entries.find(e => e.id === (b ? m.b : m.a)), score = b ? m.b_score : m.a_score, won = !!entry && m.winner === entry.id;
    return <p className="match-side" data-won={won || undefined} data-lost={!!m.winner && !!entry && !won || undefined}>
      <span className="match-seed">{entry?.seed}</span>
      <span className="match-name">{entry ? entryName(entry) : awaiting(m, b, matches, labels)}</span>
      {won && <span className="sr-only">won</span>}
      <span className="match-score">{score ?? (m.forfeit && m.winner ? won ? "W" : "FF" : "")}</span>
    </p>;
  };
  return <article className="match-tile" data-featured={featured === m.n || undefined} aria-label={`${labels.get(m.n)}, ${roundName(m, matches)}`}>
    <p className="match-head"><span>{labels.get(m.n)}</span><span>{featured === m.n ? "On the cast" : m.state === "waiting" || m.state === "ready" ? m.starts_at ? <LocalTime iso={m.starts_at} options={{ weekday: "short", hour: "numeric", minute: "2-digit" }} /> : states[m.state] : states[m.state]}</span></p>
    {side(false)}{side(true)}
  </article>;
}

/** Rounds side by side, joined by lines. Byes keep their place, unseen, so the lines still meet. */
function Rounds({ title, rounds, ...rest }: Props & { title: string; rounds: Match[][] }) {
  const labels = matchLabels(rest.matches);
  // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- focus lets the keyboard scroll it
  return <div className="bracket-scroll" tabIndex={0} role="region" aria-label={title}><div className="bracket">
    {rounds.map((round, i) => round.some(played) && <section className="bracket-round" key={i} data-next={!rounds[i + 1]?.some(played) ? undefined : rounds[i + 1].length === round.length ? "same" : "half"}>
      <h4>{roundName(round[0], rest.matches)}</h4>
      <ol>{round.map(m => <li key={m.n} data-skipped={!played(m) || undefined}>{played(m) && <MatchTile match={m} labels={labels} {...rest} />}</li>)}</ol>
    </section>)}
  </div></div>;
}
/** `late` leaves out the wide early rounds, which would shrink an overlay past reading. */
export function Bracket({ late, ...props }: Props & { late?: boolean }) {
  const rounds = (...stages: Match["stage"][]) => {
    const by = new Map<number, Match[]>();
    for (const m of props.matches) if (stages.includes(m.stage)) by.set(m.round, [...by.get(m.round) ?? [], m]);
    return [...by.values()];
  };
  const last = rounds("FINAL", "RESET"), third = rounds("THIRD");
  const double = !!last.length && roundName(last[0][0], props.matches) === "Grand final";
  const fits = (round: Match[]) => !late || round.length <= (double ? 4 : 8);
  const upper = rounds("UPPER").filter(fits), lower = rounds("LOWER").filter(fits);
  if (!last.length) return null;
  if (!double) return <><Rounds title="Bracket" rounds={[...upper, ...last]} {...props} />{third.length > 0 && <Rounds title="Third place" rounds={third} {...props} />}</>;
  return <>
    <h3 className="bracket-title">Upper bracket</h3><Rounds title="Upper bracket" rounds={upper} {...props} />
    {lower.length > 0 && <><h3 className="bracket-title">Lower bracket</h3><Rounds title="Lower bracket" rounds={lower} {...props} /></>}
    <h3 className="bracket-title">Grand final</h3><Rounds title="Grand final" rounds={last} {...props} />
  </>;
}

const marks: Record<Standing["state"], string> = { playing: "", through: "Through", out: "Out", withdrew: "Withdrew" };
/** The Swiss or round robin table, best first. */
export function Standings({ standings, entries, limit }: { standings: Standing[]; entries: Entry[]; limit?: number }) {
  // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- focus lets the keyboard scroll it
  return <div className="table-scroll" tabIndex={0} role="region" aria-label="Standings"><table className="standings">
    <thead><tr><th scope="col">#</th><th scope="col">{entries[0]?.name ? "Team" : "Player"}</th><th scope="col">Record</th><th scope="col">Games</th><th scope="col"><abbr title="Buchholz: wins of everyone they played">BH</abbr></th><th scope="col"><abbr title="Sonneborn-Berger: wins of everyone they beat">SB</abbr></th><th scope="col">Status</th></tr></thead>
    <tbody>{standings.slice(0, limit).map((s, i) => <tr key={s.entry} data-state={s.state}><td>{i + 1}</td><th scope="row">{entryName(entries.find(e => e.id === s.entry))}</th><td>{s.wins}–{s.losses}</td><td>{s.games > 0 && "+"}{s.games}</td><td>{s.buchholz}</td><td>{s.sonneborn}</td><td>{marks[s.state]}</td></tr>)}</tbody>
  </table></div>;
}
