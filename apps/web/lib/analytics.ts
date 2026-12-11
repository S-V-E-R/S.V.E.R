// Creator analytics (docs/ANALYTICS.md): response shapes and the plain-words helpers the Studio pages share.

export type DayRow = { day: string; watch_hours: number; discovery_hours: number; visits: number; viewers: number; live_hours: number;
  peak_viewers: number; avg_viewers: number | null; new_follows: number; lost_follows: number; chat_messages: number; chatters: number;
  vod_views: number; highlight_views: number; clip_views: number; beacon_views: number; beacon_watch_hours: number; beacon_completions: number };
export type Kpis = { watch_hours: number; live_hours: number; avg_viewers: number | null; peak_viewers: number; new_follows: number; lost_follows: number;
  net_follows: number; visits: number; chat_messages: number; content_views: number; viewers: number | null };
export type Bucket = { key: string; viewers: number; watch_hours: number; share: number };
export type Marker = { kind: "category" | "raid_in" | "raid_out" | "ad" | "live_now" | "magnet" | "surge" | "poll" | "prediction" | "reconnect" | "squad";
  at: string; until: string | null; label: string; value: number | null };
export type Moment = { at: string; minutes: number; before: number; after: number; marker: number | null };

export const RANGES = [7, 30, 90, 365];
/** `?days=` from the URL, falling back to 30. */
export const rangeDays = (value?: string) => RANGES.includes(Number(value)) ? Number(value) : 30;
export const rangeName = (days: number) => days === 365 ? "12 months" : `${days} days`;

export const SOURCES: Record<string, string> = {
  home: "Home page", magnet_channel: "Watched inside MAGNet", magnet: "MAGNet → your channel", search: "Search", browse: "Browse",
  following: "Following list", alert: "Go-live alerts", suggestion: "Suggested (Up next, stream end)", raid: "Raids", host: "Hosts",
  beacon: "Beacons", clip: "Clips", video: "Past broadcasts", faction: "Faction pages", channel: "Your channel page",
  external: "Other websites", direct: "Direct or typed link", other: "Other",
};

export const KINDS: Record<Marker["kind"], string> = {
  category: "Category", raid_in: "Raid from", raid_out: "Raided", ad: "Ad break", live_now: "Top of Live Now", magnet: "Featured on MAGNet",
  surge: "Surge", poll: "Poll", prediction: "Prediction", reconnect: "Reconnected", squad: "Squad",
};
/** "8:42 PM" in the viewer's own time. */
export const clock = (iso: string) => new Date(iso).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });

/** "Category: Elden Ring", or just the label when it already names the kind ("Surge level 3"); a raid in says how many arrived. */
export function markerText(m: Marker) {
  const kind = KINDS[m.kind] ?? m.kind;
  const text = !m.label ? kind : m.label.toLowerCase().startsWith(kind.toLowerCase()) ? m.label : `${kind}${m.kind.startsWith("raid") ? "" : ":"} ${m.label}`;
  return m.kind === "raid_in" && m.value ? `${text} (${m.value.toLocaleString()} arrived)` : text;
}

/** "8:42 PM: viewers fell from 120 to 70 in 5 minutes, right after Category: Elden Ring." */
export function momentText(m: Moment, markers: Marker[], time: (iso: string) => string) {
  const marker = m.marker === null ? undefined : markers[m.marker];
  const when = marker ? `, ${Date.parse(marker.at) <= Date.parse(m.at) ? "right after" : "just before"} ${markerText(marker)}` : "";
  return `${time(m.at)}: viewers ${m.after < m.before ? "fell" : "rose"} from ${m.before.toLocaleString()} to ${m.after.toLocaleString()} in ${m.minutes} minutes${when}.`;
}

const percent = (now: number, before: number) => Math.round((now - before) / before * 100);
/** One to three plain sentences from the range's figures. Each is left out when its data is missing; nothing is guessed. */
export function summary(days: number, current: Kpis, previous: Kpis | null, sources: { source: string; watch_hours: number }[], previousSources: { source: string; watch_hours: number }[] | null) {
  const out: string[] = [];
  const range = rangeName(days);
  if (previous && previous.watch_hours > 0) {
    const p = percent(current.watch_hours, previous.watch_hours);
    let led = "";
    if (previousSources && p !== 0) {
      // The source whose watch hours moved most in the same direction as the total.
      const before = new Map(previousSources.map(s => [s.source, s.watch_hours]));
      const keys = new Set([...sources.map(s => s.source), ...before.keys()]);
      const now = new Map(sources.map(s => [s.source, s.watch_hours]));
      const moves = [...keys].map(k => [k, (now.get(k) ?? 0) - (before.get(k) ?? 0)] as const).filter(([, d]) => p > 0 ? d > 0 : d < 0).sort((a, b) => Math.abs(b[1]) - Math.abs(a[1]));
      if (moves.length) led = `, ${p > 0 ? "led by" : "mostly from"} ${SOURCES[moves[0][0]] ?? moves[0][0]}`;
    }
    out.push(p === 0 ? `Watch hours held level with the ${range} before.` : `Watch hours ${p > 0 ? "up" : "down"} ${Math.abs(p)}% on the ${range} before${led}.`);
  } else if (current.watch_hours > 0) out.push(`${current.watch_hours.toLocaleString()} watch hours in the last ${range}.`);
  if (current.new_follows || current.lost_follows) out.push(`You gained ${current.new_follows.toLocaleString()} ${current.new_follows === 1 ? "follower" : "followers"} and lost ${current.lost_follows.toLocaleString()}.`);
  if (current.avg_viewers !== null && previous?.avg_viewers != null && current.avg_viewers !== previous.avg_viewers)
    out.push(`Average viewers ${current.avg_viewers > previous.avg_viewers ? "rose" : "fell"} from ${previous.avg_viewers} to ${current.avg_viewers}.`);
  return out.join(" ");
}
