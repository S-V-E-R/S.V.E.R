import type { Guild } from "./guilds";
import type { Chip } from "./types";

export type Stage = "TABLE" | "UPPER" | "LOWER" | "THIRD" | "FINAL" | "RESET";
export type Score = [number, number];
/** One match. `state` "void" is a match nobody needs to play, such as a reset the first final settled. */
export type Match = {
  n: number; stage: Stage; round: number; slot: number; a: string | null; b: string | null; a_set: boolean; b_set: boolean; a_score: number | null; b_score: number | null;
  winner: string | null; forfeit: boolean; settled: boolean; state: "waiting" | "ready" | "reported" | "disputed" | "done" | "void";
  win_to: number | null; win_b: boolean; lose_to: number | null; lose_b: boolean; starts_at: string | null; reports: { a: Score | null; b: Score | null } | null;
};
export type Player = { user: Chip; captain: boolean; handle: string | null; record: Score | null };
export type Entry = { id: string; name: string; seed: number | null; checked_in: boolean; out: boolean; place: number | null; players: Player[] };
export type Standing = { entry: string; wins: number; losses: number; buchholz: number; sonneborn: number; games: number; state: "playing" | "through" | "out" | "withdrew" };
export type Caster = { user: Chip; role: Role; matches: number[]; accepted: boolean };
export type Format = "SINGLE" | "DOUBLE" | "SWISS" | "ROUND_ROBIN";
export type Role = "play_by_play" | "analyst" | "host";
export type Tournament = {
  id: string; title: string; rules: string; prize: string; category: { id: string; name: string }; format: Format; swiss_rounds: number | null; swiss_wins: number | null;
  playoff: "SINGLE" | "DOUBLE" | null; advance: number | null; third_place: boolean; final_reset: boolean; team_size: number; substitutes: number; capacity: number; best_of: number; final_best_of: number;
  adults_only: boolean; starts_at: string; checkin_at: string; status: "OPEN" | "LIVE" | "COMPLETED" | "CANCELLED"; started_at: string | null; ended_at: string | null; featured: number | null; revision: number;
};
/** GET /api/tournaments/{id}. */
export type TournamentPage = {
  tournament: Tournament; guild: Guild; entries: Entry[]; matches: Match[]; standings: Standing[]; casters: Caster[];
  /** Managers only; empty for everyone else. */
  log: { id: number; action: "started" | "removed" | "result"; n: number | null; detail: string; actor: string | null; created_at: string }[];
  viewer: { signed_in: boolean; can_manage: boolean; entry: string | null; captain: boolean; join_code: string | null; casting: boolean | null };
};
/** GET /api/tournaments and /api/guilds/{slug}/tournaments. */
export type TournamentCard = { id: string; title: string; category: string; format: Format; team_size: number; capacity: number; starts_at: string; status: Tournament["status"]; entries: number; champion: string | null; guild: { slug: string; name: string; tag: string; verified: boolean } };
/** GET /api/channels/{username}/tournaments. */
export type TournamentRecord = {
  wins: number; losses: number;
  played: { id: string; title: string; guild: string; category: string; team: string; place: number | null; entries: number; ended_at: string; wins: number; losses: number }[];
  cast: { id: string; title: string; guild: string; category: string; role: Role; ended_at: string }[];
};

export const formats: Record<Format, string> = { SINGLE: "Single elimination", DOUBLE: "Double elimination", SWISS: "Swiss", ROUND_ROBIN: "Round robin" };
export const roles: Record<Role, string> = { play_by_play: "Play-by-play", analyst: "Analyst", host: "Host" };
export const statuses: Record<Tournament["status"], string> = { OPEN: "Signups open", LIVE: "Under way", COMPLETED: "Finished", CANCELLED: "Cancelled" };
export const teams = (size: number) => size === 1 ? "Solo" : `${size}v${size}`;

/** The whole format in words: "Swiss, first to 3 wins, then a single elimination playoff". */
export function formatText(t: Pick<Tournament, "format" | "swiss_rounds" | "swiss_wins" | "playoff" | "advance">) {
  const swiss = t.swiss_wins ? `, ${t.swiss_wins} wins to go through, ${t.swiss_wins} losses and you're out` : t.swiss_rounds ? `, ${t.swiss_rounds} rounds` : "";
  return `${formats[t.format]}${swiss}${t.playoff ? `, then a ${formats[t.playoff].toLowerCase()} playoff${t.advance ? ` for the top ${t.advance}` : ""}` : ""}`;
}
export function ordinal(n: number) {
  const suffix = n % 100 > 10 && n % 100 < 14 ? "th" : ["th", "st", "nd", "rd"][n % 10] ?? "th";
  return `${n}${suffix}`;
}
export const entryName = (e: Entry | undefined) => !e ? "" : e.name || e.players[0]?.user.display_name || "Deleted user";

/** Double elimination, or a playoff that is: it has a lower bracket or a final fed by two brackets. */
const isDouble = (matches: Match[]) => matches.some(m => m.stage === "LOWER" || m.stage === "RESET") || matches.filter(m => m.stage === "FINAL").some(f => matches.filter(m => m.lose_to === f.n).length > 0);
/** "Quarterfinals", "Lower round 2", "Grand final": the round a match belongs to. */
export function roundName(m: Pick<Match, "stage" | "round">, matches: Match[]) {
  const last = (stage: Stage) => Math.max(0, ...matches.filter(x => x.stage === stage).map(x => x.round));
  if (m.stage === "TABLE") return `Round ${m.round}`;
  if (m.stage === "THIRD") return "Third place";
  if (m.stage === "RESET") return "Grand final reset";
  const double = isDouble(matches);
  if (m.stage === "FINAL") return double ? "Grand final" : "Final";
  if (m.stage === "LOWER") return m.round === last("LOWER") ? "Lower final" : `Lower round ${m.round}`;
  if (double) return m.round === last("UPPER") ? "Upper final" : `Upper round ${m.round}`;
  const left = last("FINAL") - m.round;
  return left === 1 ? "Semifinals" : left === 2 ? "Quarterfinals" : `Round of ${2 ** (left + 1)}`;
}
/** Short match names, as brackets print them: W1 and L1 in the upper and lower brackets, M1 elsewhere. */
export function matchLabels(matches: Match[]) {
  const double = isDouble(matches), count: Record<string, number> = {}, labels = new Map<number, string>();
  for (const m of matches) {
    if (!played(m)) continue;
    const letter = double && m.stage === "UPPER" ? "W" : m.stage === "LOWER" ? "L" : "M";
    count[letter] = (count[letter] ?? 0) + 1;
    labels.set(m.n, m.stage === "FINAL" && double ? "GF" : m.stage === "RESET" ? "GF2" : `${letter}${count[letter]}`);
  }
  return labels;
}
/** What an empty side is waiting for: "Winner of W1". */
export function awaiting(m: Match, b: boolean, matches: Match[], labels: Map<number, string>) {
  const won = matches.find(x => x.win_to === m.n && x.win_b === b), lost = matches.find(x => x.lose_to === m.n && x.lose_b === b);
  const from = won ?? lost;
  // Through a bye: whoever that match is itself waiting for.
  if (won && !played(won) && won.state === "waiting") return awaiting(won, won.a_set, matches, labels);
  return from && labels.has(from.n) ? `${won ? "Winner" : "Loser"} of ${labels.get(from.n)}` : m.stage === "RESET" ? "If needed" : "To be decided";
}
/** Matches somebody plays: not byes (a side already settled as nobody), and not ones that turned out not to be needed. */
export const played = (m: Match) => m.state !== "void" && !(m.a_set && !m.a) && !(m.b_set && !m.b);
/** A datetime-local value in the viewer's own zone. */
export function localInput(iso: string) {
  const d = new Date(iso);
  return new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
}
