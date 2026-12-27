import type { Sizes } from "../../lib/types";

export type LiveCard = {
  username: string; display_name: string; avatar: Sizes; faction: string | null;
  title: string; category: string | null; genre: string | null; started_at: string; viewers: number;
  broadcast_id?: string; category_id?: string | null; thumbnail?: string | null;
  /** Discovery label: "New creator" or "Returning creator". */
  label?: string | null; fresh?: boolean;
  /** Labeled mature (docs/CHANNEL_ADDITIONS.md). */
  mature?: boolean;
  /** Labeled paid promotion at any point in this broadcast (docs/CHANNEL_ADDITIONS.md). */
  paid_promotion?: boolean;
  /** ISO 639-1 code or "other" (docs/CHANNEL_ADDITIONS.md "Stream language"). */
  language?: string | null;
  /** The streamer's tags (docs/CHANNEL_ADDITIONS.md "Stream tags"), lowercase. */
  tags?: string[];
  /** Who they are co-streaming with (docs/SUPPORT.md "Co-streams"), host first. */
  costream?: string[];
};
export type Recent = { user: { username: string | null; display_name: string; avatar: Sizes }; ended_at: string };

/** "Co-stream with Oak, Nova and Flint". */
export const costreamLine = (names: string[]) => `Co-stream with ${names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names.at(-1)}` : names[0]}`;

/** Uptime like "1h 05m", or "12 min" under an hour. */
export function uptime(startedAt: string, now = Date.now()): string {
  const minutes = Math.max(0, Math.floor((now - new Date(startedAt).getTime()) / 60000));
  if (minutes < 60) return `${minutes} min`;
  // Multi-day streams read as days and hours ("9d 13h"), not hundreds of hours.
  if (minutes >= 1440) return `${Math.floor(minutes / 1440)}d ${Math.floor(minutes / 60) % 24}h`;
  return `${Math.floor(minutes / 60)}h ${String(minutes % 60).padStart(2, "0")}m`;
}
