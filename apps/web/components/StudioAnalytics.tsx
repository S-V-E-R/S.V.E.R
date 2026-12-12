"use client";
import Link from "next/link";
import { useEffect, useState } from "react";
import { Section } from "./Form";
import { Heatmap, ShareBars, Timeline, Trend, percent, type TimelineMinute, type TrendPoint } from "./Charts";
import type { Report } from "./ViewerAnalytics";
import { send } from "../lib/client-api";
import { videoPath } from "../lib/videos";
import { RANGES, SOURCES, clock, markerText, momentText, rangeName, summary, type Bucket, type DayRow, type Kpis, type Marker, type Moment } from "../lib/analytics";

// Creator Studio → Analytics (docs/ANALYTICS.md): Overview, Content, Audience and one stream's timeline. Reach is
// ViewerAnalytics. Totals only; a streamer never sees who watched.

type Mine = Report & {
  range: { days: number; from: string; raw_from: string }; series: DayRow[]; kpis: { current: Kpis; previous: Kpis | null };
  devices: Bucket[] | null; countries: Bucket[] | null; ages: { buckets: Bucket[]; signed_in_share: number } | null;
  loyalty: { new: number | null; casual: number; regular: number }; when: { tz: string; cells: { dow: number; hour: number; viewers: number }[] } | null;
  categories: { category: string; live_hours: number; avg_viewers: number | null; arrivals_per_hour: number | null; follows: number; avg_minutes: number | null }[];
  previous_sources: { source: string; watch_hours: number }[] | null; lost_follows: number;
};
type Stream = { id: string; started_at: string; category: string | null; watch_hours: number; viewers: number; peak_viewers: number };
type ContentReport = {
  range: { days: number; from: string };
  kinds: { live: { watch_hours: number; visits: number }; vod: { views: number }; highlight: { views: number }; clip: { views: number };
    beacon: { views: number; watch_hours: number; completions: number; likes: number; follows: number; live_joins: number } };
  videos: { id: string; title: string; kind: "VOD" | "HIGHLIGHT" | "CLIP"; status: string; views: number; lifetime_views: number; avg_watch_minutes: number | null; duration_ms: number | null; created_at: string }[];
  beacons: { id: string; title: string | null; views: number; completions: number; likes: number; follows: number; live_joins: number; completion_rate: number | null }[];
  broadcasts: Stream[];
  brought_live: { source: "beacon" | "clip" | "video"; visits: number; viewers: number; watch_hours: number }[];
};
type StreamReport = {
  broadcast: { id: string; started_at: string; ended_at: string | null; title: string | null; live: boolean };
  summary: { minutes: number; peak_viewers: number; avg_viewers: number | null; viewers: number; watch_hours: number; avg_minutes: number | null;
    new_follows: number; lost_follows: number; chat_messages: number | null; chatters: number | null; raid_arrivals: number };
  sources: { source: string; visits: number; watch_hours: number }[];
  minutes: (TimelineMinute & { follows: number; unfollows: number })[];
  markers: Marker[]; moments: Moment[];
};

const num = (n: number | null | undefined) => n == null ? "—" : n.toLocaleString();
const WITHHELD = "Shown once 10 or more viewers watched in this range.";
const zone = () => Intl.DateTimeFormat().resolvedOptions().timeZone;

/** Loads one report (`fallback` when `path` fails); a new path (range change) loads again, showing
 *  Loading rather than the old range's figures, and a reply for an earlier path is dropped. */
function useReport<T>(path: string, fallback?: string) {
  const [state, setState] = useState<{ path?: string; data?: T; error?: string }>({});
  useEffect(() => {
    let current = true;
    void send<T>("GET", path).then(r => r.ok || !fallback ? r : send<T>("GET", fallback)).then(result => {
      if (current) setState(result.ok ? { path, data: result.data } : { path, error: result.error });
    });
    return () => { current = false; };
  }, [path, fallback]);
  return state.path === path ? state : {};
}
const Waiting = ({ error }: { error?: string }) => error ? <p role="alert" className="form-message error">{error}</p> : <p className="loading">Loading…</p>;

const TABS = [["", "Overview"], ["/content", "Content"], ["/audience", "Audience"], ["/reach", "Reach"]];
/** The page head, the tabs and the range links; each keeps `?days=`. */
export function AnalyticsHead({ tab, days }: { tab: string; days: number }) {
  return <>
    <header className="page-head"><span className="eyebrow">Creator Studio</span><h1>Analytics</h1><p className="lead">How your channel is doing. Only real viewers count, as totals: you never see who watched.</p></header>
    <nav className="channel-tabs" aria-label="Analytics">{TABS.map(([path, name]) => <Link key={path} href={`/studio/analytics${path}?days=${days}`} aria-current={tab === path ? "page" : undefined}>{name}</Link>)}</nav>
    <nav className="row analytics-range" aria-label="Time range">{RANGES.map(d => <Link key={d} href={`/studio/analytics${tab}?days=${d}`} className={d === days ? "button small" : "button small quiet"} aria-current={d === days ? "true" : undefined}>Last {rangeName(d)}</Link>)}</nav>
    {days > 90 && <p className="muted small-text">Daily totals cover the whole range; viewers, sources, audience and streams cover the last 90 days.</p>}
  </>;
}

/** The growth page's up/down mark against the range before. */
function Delta({ now, before }: { now: number | null; before: number | null | undefined }) {
  if (now == null || before == null) return null;
  const d = Math.round((now - before) * 10) / 10;
  if (d === 0) return <span className="muted small-text">no change</span>;
  return <span className={`small-text ${d > 0 ? "growth-up" : "growth-down"}`}>{d > 0 ? "▲" : "▼"} {Math.abs(d).toLocaleString()}</span>;
}

/** "Dec 11, 6:49 AM"; the year only when it isn't this one (the 12-month view spans two). */
const streamDate = (iso: string) => { const d = new Date(iso); return d.toLocaleString(undefined, { year: d.getFullYear() === new Date().getFullYear() ? undefined : "numeric", month: "short", day: "numeric", hour: "numeric", minute: "2-digit" }); };
function Streams({ rows }: { rows: Stream[] }) {
  if (!rows.length) return <p className="muted">No streams in this range.</p>;
  return <div className="table-scroll"><table className="table"><thead><tr><th scope="col">Stream</th><th scope="col">Category</th><th scope="col">Watch hours</th><th scope="col">Viewers</th><th scope="col">Peak</th></tr></thead>
    <tbody>{rows.map(b => <tr key={b.id}><th scope="row"><Link href={`/studio/analytics/streams/${b.id}`}>{streamDate(b.started_at)}</Link></th><td>{b.category ?? "—"}</td><td>{b.watch_hours}</td><td>{num(b.viewers)}</td><td>{num(b.peak_viewers)}</td></tr>)}</tbody></table></div>;
}

function Loyalty({ loyalty: l }: { loyalty: Mine["loyalty"] }) {
  const total = (l.new ?? 0) + l.casual + l.regular;
  if (!total) return <p className="muted">No viewers in this range yet.</p>;
  return <>
    <ShareBars label="New, casual and regular viewers" rows={[
      ...l.new === null ? [] : [{ key: "new", label: `New · ${num(l.new)}`, share: l.new / total, title: "First visit to your channel in this range" }],
      { key: "casual", label: `Casual · ${num(l.casual)}`, share: l.casual / total },
      { key: "regular", label: `Regular · ${num(l.regular)}`, share: l.regular / total, title: "Watched you on 5 or more days in the last 90" },
    ]} />
    {l.new === null && <p className="muted small-text">New viewers show on the 7- and 30-day views: visits are kept 90 days, so there is nothing earlier to compare with.</p>}
  </>;
}

const TRENDS: { name: string; part?: string; down?: string; note?: string; point: (d: DayRow) => Omit<TrendPoint, "day"> }[] = [
  { name: "Watch hours", part: "From discovery", point: d => ({ value: d.watch_hours, part: d.discovery_hours }) },
  { name: "Viewers", note: "Different viewers each day; the same person on two days counts on both.", point: d => ({ value: d.viewers }) },
  { name: "Follows gained", down: "Follows lost", point: d => ({ value: d.new_follows, down: d.lost_follows }) },
  { name: "Chat messages", note: "Chat is kept 7 days, so days before daily totals began show 0.", point: d => ({ value: d.chat_messages }) },
  { name: "Content views", note: "Past broadcasts, Highlights, clips and Beacons.", point: d => ({ value: d.vod_views + d.highlight_views + d.clip_views + d.beacon_views }) },
];
function DayTrend({ series }: { series: DayRow[] }) {
  const [pick, setPick] = useState(0);
  const t = TRENDS[pick];
  return <>
    <div className="row" role="group" aria-label="Chart">{TRENDS.map((m, i) => <button key={m.name} type="button" className={i === pick ? "small" : "small quiet"} aria-pressed={i === pick} onClick={() => setPick(i)}>{m.name}</button>)}</div>
    <Trend points={series.map(d => ({ day: d.day, ...t.point(d) }))} label={t.name} partLabel={t.part} downLabel={t.down} />
    {t.note && <p className="muted small-text">{t.note}</p>}
  </>;
}

const TILES: [keyof Kpis, string][] = [["watch_hours", "Watch hours"], ["viewers", "Unique viewers"], ["avg_viewers", "Average viewers"], ["peak_viewers", "Peak viewers"], ["net_follows", "Net follows"], ["live_hours", "Hours live"], ["content_views", "Content views"]];
const mineQuery = (days: number, tz = "UTC") => `/api/me/analytics?days=${days}&tz=${encodeURIComponent(tz)}`;

export function Overview({ days }: { days: number }) {
  // No time zone: only the Audience heatmap uses it.
  const { data, error } = useReport<Mine>(mineQuery(days));
  if (!data) return <Waiting error={error} />;
  const { current, previous } = data.kpis;
  const text = summary(days, current, previous, data.sources, data.previous_sources);
  const top = [...data.broadcasts].sort((a, b) => b.watch_hours - a.watch_hours).slice(0, 5);
  return <>
    <Section title="At a glance" intro={previous ? `Changes are against the ${rangeName(days)} before.` : undefined}>
      {text && <p>{text}</p>}
      <div className="stat-grid stat-grid-tight">{TILES.map(([key, label]) => <div key={key} className="stat-tile">
        <span className="muted small-text">{label}</span>
        <strong>{key === "net_follows" && current.net_follows > 0 ? "+" : ""}{num(current[key])}</strong>
        {key === "net_follows" && <span className="muted small-text">{num(current.new_follows)} gained, {num(current.lost_follows)} lost</span>}
        <Delta now={current[key]} before={previous?.[key]} />
      </div>)}</div>
    </Section>
    <Section title="By day"><DayTrend series={data.series} /></Section>
    <Section title="Top streams" intro="Your 30 latest streams in this range, by watch hours. Open one for its minute-by-minute timeline."><Streams rows={top} /></Section>
    {data.categories.length > 0 && <Section title="By category" intro="Every stretch you spent in each category.">
      <div className="table-scroll"><table className="table"><thead><tr><th scope="col">Category</th><th scope="col">Hours live</th><th scope="col">Average viewers</th><th scope="col">New arrivals an hour</th><th scope="col">Follows</th><th scope="col">Average visit</th></tr></thead>
        <tbody>{data.categories.map(c => <tr key={c.category}><th scope="row">{c.category}</th><td>{c.live_hours}</td><td>{num(c.avg_viewers)}</td><td>{num(c.arrivals_per_hour)}</td><td>{num(c.follows)}</td><td>{c.avg_minutes == null ? "—" : `${c.avg_minutes} min`}</td></tr>)}</tbody></table></div>
    </Section>}
    <Section title="New and returning viewers"><Loyalty loyalty={data.loyalty} /></Section>
  </>;
}

const STATUS: Record<string, string> = { READY: "Ready", EXPIRED: "Expired", PROCESSING: "Processing", FAILED: "Failed" };
const KIND: Record<string, string> = { VOD: "Past broadcast", HIGHLIGHT: "Highlight", CLIP: "Clip" };

export function Content({ days }: { days: number }) {
  const { data, error } = useReport<ContentReport>(`/api/me/analytics/content?days=${days}`);
  if (!data) return <Waiting error={error} />;
  const k = data.kinds;
  return <>
    <Section title="By kind">
      <div className="stat-grid stat-grid-tight">
        <div className="stat-tile"><span className="muted small-text">Live watch hours</span><strong>{num(k.live.watch_hours)}</strong><span className="muted small-text">{num(k.live.visits)} visits</span></div>
        <div className="stat-tile"><span className="muted small-text">Past broadcast views</span><strong>{num(k.vod.views)}</strong></div>
        <div className="stat-tile"><span className="muted small-text">Highlight views</span><strong>{num(k.highlight.views)}</strong></div>
        <div className="stat-tile"><span className="muted small-text">Clip views</span><strong>{num(k.clip.views)}</strong></div>
        <div className="stat-tile"><span className="muted small-text">Beacon views</span><strong>{num(k.beacon.views)}</strong><span className="muted small-text">{num(k.beacon.watch_hours)} h watched, {num(k.beacon.completions)} watched to the end, {num(k.beacon.likes)} likes, {num(k.beacon.follows)} follows, {num(k.beacon.live_joins)} joined you live</span></div>
      </div>
    </Section>
    <Section title="Top videos" intro="Past broadcasts, Highlights and clips by views in this range.">
      {!data.videos.length ? <p className="muted">No video views in this range.</p> : <div className="table-scroll"><table className="table"><thead><tr><th scope="col">Title</th><th scope="col">Kind</th><th scope="col">Views</th><th scope="col">All time</th><th scope="col">Average watch</th><th scope="col">Status</th></tr></thead>
        <tbody>{data.videos.map(v => <tr key={v.id}><th scope="row">{v.status === "READY" ? <Link href={videoPath(v)}>{v.title}</Link> : v.title}</th><td>{KIND[v.kind]}</td><td>{num(v.views)}</td><td>{num(v.lifetime_views)}</td><td>{v.avg_watch_minutes == null ? "—" : `${v.avg_watch_minutes} min`}</td><td>{STATUS[v.status] ?? v.status.toLowerCase()}</td></tr>)}</tbody></table></div>}
    </Section>
    <Section title="Top Beacons" intro="By views in this range.">
      {!data.beacons.length ? <p className="muted">No Beacon views in this range.</p> : <div className="table-scroll"><table className="table"><thead><tr><th scope="col">Beacon</th><th scope="col">Views</th><th scope="col">Watched to the end</th><th scope="col">Likes</th><th scope="col">Follows</th><th scope="col">Joined you live</th></tr></thead>
        <tbody>{data.beacons.map(b => <tr key={b.id}><th scope="row"><Link href={`/beacons/${b.id}`}>{b.title || "Untitled Beacon"}</Link></th><td>{num(b.views)}</td><td>{percent(b.completion_rate)}</td><td>{num(b.likes)}</td><td>{num(b.follows)}</td><td>{num(b.live_joins)}</td></tr>)}</tbody></table></div>}
    </Section>
    <Section title="Brought you live viewers" intro="Visits to your live stream that started from your Beacons, clips or past broadcasts.">
      {!data.brought_live.length ? <p className="muted">None in this range yet.</p> : <div className="table-scroll"><table className="table"><thead><tr><th scope="col">From</th><th scope="col">Visits</th><th scope="col">Viewers</th><th scope="col">Watch hours</th></tr></thead>
        <tbody>{data.brought_live.map(b => <tr key={b.source}><th scope="row">{SOURCES[b.source]}</th><td>{num(b.visits)}</td><td>{num(b.viewers)}</td><td>{b.watch_hours}</td></tr>)}</tbody></table></div>}
    </Section>
    <Section title="Top streams" intro="By watch hours."><Streams rows={data.broadcasts} /></Section>
  </>;
}

const DEVICES: Record<string, string> = { computer: "Computer (browser)", phone: "Phone (browser)", tablet: "Tablet (browser)", ios_app: "iPhone and iPad app", android_app: "Android app", desktop_app: "Desktop app", unknown: "Not recorded", other: "Other (small groups)" };
const OTHER = "Other (small groups)";
function region(code: string) {
  if (code === "unknown") return "Not known";
  if (code === "other") return "Other countries";
  try { return new Intl.DisplayNames(undefined, { type: "region" }).of(code) ?? code; } catch { return code; }
}
function Buckets({ rows, label, name }: { rows: Bucket[] | null; label: string; name: (key: string) => string }) {
  if (!rows) return <p className="muted">{WITHHELD}</p>;
  return <ShareBars label={label} rows={rows.map(b => ({ key: b.key, label: name(b.key), share: b.share, title: `${num(b.viewers)} viewers, ${b.watch_hours} watch hours` }))} />;
}

export function Audience({ days }: { days: number }) {
  // A zone the server doesn't know (a very new one, or "Etc/Unknown") fails: then UTC.
  const { data, error } = useReport<Mine>(mineQuery(days, zone()), mineQuery(days));
  if (!data) return <Waiting error={error} />;
  const t = data.totals;
  return <>
    <Section title="New, casual and regular" intro="New: first visit in this range. Regular: watched on 5 or more days in the last 90."><Loyalty loyalty={data.loyalty} /></Section>
    <Section title="Devices" intro="Share of watch hours."><Buckets rows={data.devices} label="Watch hours by device" name={k => DEVICES[k] ?? k} /></Section>
    <Section title="Countries" intro="Share of watch hours. Groups under 10 viewers are combined."><Buckets rows={data.countries} label="Watch hours by country" name={region} /></Section>
    <Section title="Ages" intro="Share of watch hours by age.">
      <Buckets rows={data.ages?.buckets ?? null} label="Watch hours by age" name={k => k === "other" ? OTHER : k} />
      {data.ages && <p className="muted small-text">{percent(data.ages.signed_in_share)} of viewers were signed in; ages cover them only.</p>}
    </Section>
    <Section title="When your viewers are on S.V.E.R" intro={`When the people who watched you watch anything here${data.when ? `, by hour in ${data.when.tz}` : ""}.`}>
      {data.when ? <Heatmap cells={data.when.cells} label="Viewers by day and hour" /> : <p className="muted">{WITHHELD}</p>}
    </Section>
    <Section title="Followers and signed-in viewers">
      <div className="stat-grid stat-grid-tight">
        <div className="stat-tile"><span className="muted small-text">Watch time from followers</span><strong>{percent(t.follower_watch_share)}</strong></div>
        <div className="stat-tile"><span className="muted small-text">Visits signed in</span><strong>{percent(t.signed_in_share)}</strong></div>
      </div>
    </Section>
  </>;
}

const longTime = (iso: string) => new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

/** /studio/analytics/streams/[id]: one stream minute by minute. */
export function StreamAnalytics({ id }: { id: string }) {
  const { data, error } = useReport<StreamReport>(`/api/me/analytics/broadcasts/${encodeURIComponent(id)}`);
  const b = data?.broadcast, s = data?.summary;
  return <>
    <header className="page-head"><span className="eyebrow"><Link href="/studio/analytics">Analytics</Link></span><h1>{b ? b.title || `Stream on ${new Date(b.started_at).toLocaleDateString()}` : "Stream"}</h1>
      {b && s && <p className="lead">{longTime(b.started_at)} · {b.live ? "Live now" : `${num(s.minutes)} minutes`}</p>}</header>
    {!data || !s ? <Waiting error={error} /> : <>
      <Section title="Summary">
        <div className="stat-grid stat-grid-tight">{([
          ["Peak viewers", num(s.peak_viewers)], ["Average viewers", num(s.avg_viewers)], ["Unique viewers", num(s.viewers)], ["Watch hours", num(s.watch_hours)],
          ["Average visit", s.avg_minutes == null ? "—" : `${s.avg_minutes} min`], ["Follows gained", num(s.new_follows)], ["Follows lost", num(s.lost_follows)],
          ["Chat messages", s.chat_messages == null ? "Expired" : num(s.chat_messages)], ["Chatters", s.chatters == null ? "Expired" : num(s.chatters)], ["Raid arrivals", num(s.raid_arrivals)],
        ] as const).map(([label, value]) => <div key={label} className="stat-tile"><span className="muted small-text">{label}</span><strong>{value}</strong></div>)}</div>
        {s.chat_messages == null && <p className="muted small-text">Chat is kept 7 days, so its counts are gone for older streams.</p>}
      </Section>
      <Section title="Minute by minute" intro="Viewers each minute, with what happened on your stream."><Timeline minutes={data.minutes} markers={data.markers} moments={data.moments} /></Section>
      <Section title="What changed" intro="The biggest swings in viewers over 5 minutes.">
        {!data.moments.length ? <p className="muted">No big swings in viewers.</p> : <ul className="list">{data.moments.map(m => <li key={m.at}>{momentText(m, data.markers, clock)}</li>)}</ul>}
      </Section>
      <Section title="Where viewers came from">
        {!data.sources.length ? <p className="muted">No visits.</p> : <div className="table-scroll"><table className="table"><thead><tr><th scope="col">Source</th><th scope="col">Visits</th><th scope="col">Watch hours</th></tr></thead>
          <tbody>{data.sources.map(r => <tr key={r.source}><th scope="row">{SOURCES[r.source] ?? r.source}</th><td>{num(r.visits)}</td><td>{r.watch_hours}</td></tr>)}</tbody></table></div>}
      </Section>
      {data.markers.length > 0 && <Section title="What happened">
        <div className="table-scroll"><table className="table"><thead><tr><th scope="col">From</th><th scope="col">Until</th><th scope="col">Event</th></tr></thead>
          <tbody>{data.markers.map((m, i) => <tr key={i}><th scope="row">{clock(m.at)}</th><td>{m.until ? clock(m.until) : "—"}</td><td>{markerText(m)}</td></tr>)}</tbody></table></div>
      </Section>}
    </>}
  </>;
}
