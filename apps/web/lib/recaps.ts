import type { Chip } from "./types";

// Monthly and yearly recaps (docs/RECAPS.md): the shapes GET /api/me/recaps answers with, and their words.
type Category = { name: string; hours: number };
type ViewerTotals = { hours: number; streams: number; days: number; longest_run: number; categories: Category[]; xp: number; chat_days: number; follows: number; clips: number; achievements: number; influence: number };
export type CreatorTotals = {
  live_hours: number; watch_hours: number; streams: number; days: number; longest_run: number; visits: number; messages: number; gained: number; lost: number; net_follows: number;
  peak: number; avg_viewers: number | null; viewers: number | null; categories: Category[];
  best: { started_at: string; category: string | null; watch_hours: number; viewers: number; peak: number } | null;
};
type Rhythm = { month: string; hours: Record<string, number> }[];
export type Recap = {
  period: string;
  viewer: ViewerTotals & { channels: number; top: { channel: Chip; hours: number; streams: number; following_since: string | null }[]; rhythm: Rhythm };
  creator: CreatorTotals | null;
  previous: { viewer: ViewerTotals; creator: CreatorTotals | null } | null;
  months: { month: string; viewer: ViewerTotals; creator: CreatorTotals | null }[];
};
export type RecapList = { on: boolean; years: string[]; months: string[]; fresh: string | null };

export const isYear = (period: string) => period.length === 4;
const utc = (month: string, options: Intl.DateTimeFormatOptions) => new Date(`${month.slice(0, 7)}-01T00:00:00Z`).toLocaleDateString("en-US", { ...options, timeZone: "UTC" });
/** "2026" or "December 2026". */
export const periodName = (period: string) => isYear(period) ? period : utc(period, { month: "long", year: "numeric" });
export const monthName = (month: string, style: "long" | "short" = "long") => utc(month, { month: style });
/** The period before: "2025", or "November". */
export const beforeName = (period: string) => {
  if (isYear(period)) return String(Number(period) - 1);
  const [year, month] = period.split("-").map(Number);
  return new Date(Date.UTC(year, month - 2, 1)).toLocaleDateString("en-US", { month: "long", timeZone: "UTC" });
};
export const count = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;
/** Hours as a figure and its unit: minutes under an hour, so a short watch never reads "0 hours". */
export function lasted(hours: number): [number, "hour" | "minute"] {
  const minutes = Math.max(1, Math.round(hours * 60));
  return minutes < 60 ? [minutes, "minute"] : [Math.round(hours * 10) / 10, "hour"];
}
/** "2.5 hours", or "4 minutes". */
export const duration = (hours: number) => count(...lasted(hours));
/** "2.5 hours more than November", or nothing when it's the same or there's nothing to compare with. */
export function against(now: number, before: number | null | undefined, period: string) {
  if (before == null || before === 0) return null;
  const change = now - before;
  return Math.abs(change) * 60 < 0.5 ? `Same as ${beforeName(period)}` : `${duration(Math.abs(change))} ${change > 0 ? "more" : "less"} than ${beforeName(period)}`;
}

export const DAY_PARTS = [["Morning", "5 AM to noon"], ["Afternoon", "Noon to 5 PM"], ["Evening", "5 PM to 10 PM"], ["Night", "10 PM to 5 AM"]] as const;
const part = (hour: number) => hour >= 5 && hour < 12 ? 0 : hour >= 12 && hour < 17 ? 1 : hour >= 17 && hour < 22 ? 2 : 3;
/** The share of watch time in each part of the day, in the reader's own time. `localHour` turns a UTC hour in a month
 *  into theirs: each month is moved on its own, so a clock change in between doesn't blur the year. */
export function dayParts(rhythm: Rhythm, localHour = (month: string, hour: number) => new Date(`${month.slice(0, 7)}-15T${String(hour).padStart(2, "0")}:00:00Z`).getHours()) {
  const seconds = [0, 0, 0, 0];
  for (const { month, hours } of rhythm) for (const [hour, s] of Object.entries(hours)) seconds[part(localHour(month, Number(hour)))] += s;
  const total = seconds.reduce((a, b) => a + b, 0);
  return total ? seconds.map(s => s / total) : null;
}

/** Whether watch time was recorded in this month at all (it began November 3, 2026). */
export const watchRecorded = (month: string) => month.slice(0, 7) >= "2026-11";
/** What the records can't cover: visits began November 3, 2026, and chat totals on December 11 (docs/ANALYTICS.md). */
export function gaps(recap: Recap) {
  const covers = (month: string) => isYear(recap.period) ? recap.period === month.slice(0, 4) : recap.period <= month;
  const notes = ["Months follow UTC."];
  if (covers("2026-11")) notes.push("Watch time was first recorded on November 3, 2026.");
  if (recap.creator && covers("2026-12")) notes.push("Chat messages were first counted on December 11, 2026.");
  return notes.join(" ");
}
