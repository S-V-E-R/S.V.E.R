import type { Faction } from "./factions";
export type Genre = { id: string; name: string; home: Faction | null; holder: Faction | null; neighbors: string[]; position: number; map?: { q: number; r: number } | null; capital?: boolean; scores: { faction: Faction; influence: number; score: number }[];
  /** Who takes it if the week ends on these scores. The API decides, by the checkpoint's own rule. */
  pending?: Faction | null };
type Window = { starts_at: string; ends_at: string };
export type War = {
  as_of?: string;
  season: { number: number; starts_at: string; ends_at: string; next_starts_at: string; finished: boolean; winners: Faction[] } | null;
  week: { id: number; ends_at: string; completed: boolean } | null;
  /** Skirmish Hour (docs/FACTIONS.md): influence counts double, under the usual caps. */
  skirmish?: { multiplier: number; active: Window | null; next: Window | null; raid_night?: { active: Window | null; next: Window | null }; spotlight?: { genre: string; name: string | null } | null; hill?: { genre: string; name: string; holder: Faction | null; bonus: number } | null };
  genres: Genre[];
  scoreboard: { faction: Faction; territories: number; genre_weeks: number }[];
  previous_winners: Faction[];
  history: { ends_at: string; genres: Genre[] }[];
};
export const utcDate = (iso: string) => new Date(iso).toLocaleString("en-US", { dateStyle: "medium", timeStyle: "short", timeZone: "UTC" }) + " UTC";
/** Territories the scoreboard can add up to: every genre, plus the King of the Hill bonus once someone holds it (the API counts it as territories). */
export const inPlay = (war: War) => war.genres.length + (war.skirmish?.hill?.holder ? war.skirmish.hill.bonus : 0);
/** The season's last battle: no week follows it, so there is no target or moderator to vote for. */
export const lastBattle = (war: War) => !!war.season && !!war.week && !war.week.completed && war.week.ends_at === war.season.ends_at;
/** GET /api/me/faction. `free_switch_until` is set only while the free switch can be used, `switch_closes_at` only between seasons. */
export type Switching = { free_switch_until: string | null; between_seasons: boolean; switch_closes_at: string | null; next_switch_at: string | null };
/** When this member can change sides; `when` writes a date in their own time. */
export function switchLine(s: Switching, when: (iso: string) => string) {
  if (s.switch_closes_at) {
    // Switching in the break never uses up the free switch, so a new member may still have it after.
    const after = s.free_switch_until && Date.parse(s.free_switch_until) > Date.parse(s.switch_closes_at) ? ` After that, you have one free switch until ${when(s.free_switch_until)}.` : "";
    return `Switching is open until ${when(s.switch_closes_at)}, when the next season starts.${after}`;
  }
  if (s.free_switch_until) return `One free switch until ${when(s.free_switch_until)}, then only between seasons.`;
  return s.next_switch_at ? `You can switch again from ${when(s.next_switch_at)}, when the season ends.` : "Switching opens between seasons.";
}
/** Who leads a genre. Nothing can change hands in the break between seasons, so nothing is contested then. */
export function contest(genre: Genre, onBreak: boolean) {
  const scores = [...genre.scores].sort((a, b) => b.score - a.score);
  const top = scores[0];
  const second = scores[1];
  const lead = top && second && top.score > 0 ? (top.score - second.score) / top.score * 100 : 0;
  return { top, lead, pending: onBreak ? null : genre.pending ?? null, contested: !onBreak && !!top?.score && (top.faction !== genre.holder || (second.score > 0 && lead < 10)) };
}
