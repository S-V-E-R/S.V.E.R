import { Fragment, type CSSProperties } from "react";
import { KINDS, clock, markerText, momentText, type Marker, type Moment } from "../lib/analytics";

// Small inline-SVG and CSS charts in the theme's colors (docs/DESIGN.md "Charts"). Each states its numbers in
// an aria-label and, where there are many, offers them as a table too.

/** A small trend line; the label states the values in words for screen readers. */
export function Spark({ values, label }: { values: number[]; label: string }) {
  const max = Math.max(1, ...values);
  const step = values.length > 1 ? 100 / (values.length - 1) : 100;
  const points = values.map((v, i) => `${(i * step).toFixed(1)},${(28 - 26 * v / max).toFixed(1)}`).join(" ");
  return <svg className="spark" viewBox="0 0 100 30" preserveAspectRatio="none" role="img" aria-label={`${label}: from ${values[0] ?? 0} to ${values.at(-1) ?? 0}, highest ${max}`}>
    <polyline points={points} fill="none" stroke="currentColor" strokeWidth="1.5" vectorEffect="non-scaling-stroke" />
  </svg>;
}

/** One bar of `Bars`: a null `value` is withheld (a flat stub); `under` is a second figure drawn beneath it, hatched. */
export type Bar = { key: string; value: number | null; under?: number; partial?: boolean; tick: string; title: string };
/** One figure over time: a bar per period, a flat stub where it's withheld, a faded bar for the period still in progress. */
export function Bars({ bars, id, format }: { bars: Bar[]; id: string; format: (n: number) => string }) {
  const unders = bars.map(b => b.under ?? 0);
  const max = Math.max(1, ...bars.map((b, i) => (b.value ?? 0) + unders[i]));
  // At least 12 slots wide, so a chart with few bars keeps the same scale as the rest.
  const width = Math.max(bars.length, 12) * 28, every = Math.ceil(bars.length / 4);
  return <svg className="open-chart" viewBox={`0 0 ${width} 132`} role="img" aria-label={bars.map(b => b.title).join("; ")}>
    <text x={2} y={9} className="open-tick">{format(max)}</text>
    <line x1={0} x2={width} y1={12} y2={12} className="open-gridline" />
    {bars.some(b => b.under !== undefined) && <defs><pattern id={`open-under-${id}`} width={4} height={4} patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width={4} height={4} className="open-bar-under" /><rect width={1.5} height={4} className="open-bar-under-stripe" /></pattern></defs>}
    {bars.map((b, i) => {
      const v = b.value;
      const u = unders[i] > 0 ? Math.max(2, (unders[i] / max) * 100) : 0;
      const h = v === null ? 0 : Math.max(2, (v / max) * 100);
      const partial = b.partial ? " open-bar-partial" : "";
      return <g key={b.key}>
        <title>{b.title}</title>
        {u > 0 && <rect x={i * 28 + 4} y={112 - u} width={20} height={u} fill={`url(#open-under-${id})`} className={partial} />}
        {v === null ? <rect x={i * 28 + 4} y={108 - u} width={20} height={4} className="open-bar-withheld" /> : <rect x={i * 28 + 4} y={112 - u - h} width={20} height={h} className={`open-bar${partial}`} />}
        {(bars.length - 1 - i) % every === 0 && <text x={i * 28 + 14} y={126} textAnchor="middle" className="open-tick">{b.tick}</text>}
      </g>;
    })}
  </svg>;
}

const W = 600;
/** Keeps an x-axis label inside the chart at either end. */
const anchor = (x: number) => x < 30 ? "start" : x > W - 30 ? "end" : "middle";
const dayName = (day: string) => new Date(`${day}T00:00:00Z`).toLocaleDateString(undefined, { month: "short", day: "numeric", timeZone: "UTC" });

export type TrendPoint = { day: string; value: number; part?: number; down?: number };
/** A day series: a bar a day, an optional hatched `part` inside each bar (discovery within watch hours) and an optional
 *  `down` figure below the line (follows lost), with a table fallback. */
export function Trend({ points, label, unit = "", partLabel, downLabel }: { points: TrendPoint[]; label: string; unit?: string; partLabel?: string; downLabel?: string }) {
  if (!points.length) return <p className="muted">Nothing in this range yet.</p>;
  const n = (v: number) => `${v.toLocaleString()}${unit}`;
  const upMax = Math.max(0, ...points.map(p => p.value)), downMax = Math.max(0, ...points.map(p => p.down ?? 0));
  const max = Math.max(1, upMax, downMax);
  const top = 14, H = 100, base = top + H, below = downLabel ? Math.ceil(H * downMax / max) + 2 : 0, height = base + below + 18;
  const bw = W / points.length, gap = bw > 4 ? 1 : 0, every = Math.ceil(points.length / 6);
  const id = `trend-${label.replace(/\W/g, "")}`;
  const best = points.reduce((a, p) => p.value > a.value ? p : a);
  const describe = (p: TrendPoint) => `${dayName(p.day)}: ${label} ${n(p.value)}${partLabel ? `, ${partLabel.toLowerCase()} ${n(p.part ?? 0)}` : ""}${downLabel ? `, ${downLabel.toLowerCase()} ${n(p.down ?? 0)}` : ""}`;
  return <figure className="trend">
    <svg className="trend-chart" viewBox={`0 0 ${W} ${height}`} role="img" aria-label={`${label} by day, ${dayName(points[0].day)} to ${dayName(points.at(-1)!.day)}: highest ${n(best.value)} on ${dayName(best.day)}, ${n(points.at(-1)!.value)} on the last day.`}>
      <text x={2} y={9} className="open-tick">{n(max)}</text>
      <line x1={0} x2={W} y1={12} y2={12} className="open-gridline" />
      {partLabel && <defs><pattern id={id} width={4} height={4} patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width={4} height={4} className="open-bar-under" /><rect width={1.5} height={4} className="open-bar-under-stripe" /></pattern></defs>}
      {points.map((p, i) => {
        const x = i * bw + gap / 2, w = Math.max(bw - gap, 0.5);
        const h = p.value > 0 ? Math.max(1, p.value / max * H) : 0, part = p.part ? Math.max(1, p.part / max * H) : 0, down = p.down ? Math.max(1, p.down / max * H) : 0;
        const tx = x + w / 2;
        return <g key={p.day}>
          <title>{describe(p)}</title>
          <rect x={x} y={top} width={w} height={H + below} fill="transparent" />
          {h > 0 && <rect x={x} y={base - h} width={w} height={h} className="open-bar" />}
          {part > 0 && <rect x={x} y={base - part} width={w} height={part} fill={`url(#${id})`} />}
          {down > 0 && <rect x={x} y={base + 1} width={w} height={down} className="trend-down" />}
          {(points.length - 1 - i) % every === 0 && <text x={tx} y={height - 4} textAnchor={anchor(tx)} className="open-tick">{dayName(p.day)}</text>}
        </g>;
      })}
      {downLabel && <line x1={0} x2={W} y1={base + 0.5} y2={base + 0.5} className="open-gridline" />}
    </svg>
    {(partLabel || downLabel) && <figcaption className="open-legend small-text"><span className="open-swatch" /> {label}{partLabel && <> <span className="open-swatch open-swatch-under" /> {partLabel}</>}{downLabel && <> <span className="open-swatch trend-swatch-down" /> {downLabel} (below the line)</>}</figcaption>}
    <details className="open-table"><summary>Show as a table</summary>
      <div className="table-scroll"><table>
        <thead><tr><th scope="col">Day</th><th scope="col">{label}</th>{partLabel && <th scope="col">{partLabel}</th>}{downLabel && <th scope="col">{downLabel}</th>}</tr></thead>
        <tbody>{[...points].reverse().map(p => <tr key={p.day}><th scope="row">{dayName(p.day)}</th><td>{n(p.value)}</td>{partLabel && <td>{n(p.part ?? 0)}</td>}{downLabel && <td>{n(p.down ?? 0)}</td>}</tr>)}</tbody>
      </table></div>
    </details>
  </figure>;
}

export const percent = (share: number | null | undefined) => share == null ? "—" : `${(share * 100).toFixed(share > 0 && share < 0.1 ? 1 : 0)}%`;
/** Horizontal share rows: label, bar, percentage. */
export function ShareBars({ rows, label }: { rows: { key: string; label: string; share: number; title?: string }[]; label: string }) {
  return <ul className="share-bars" aria-label={label}>{rows.map(r => <li key={r.key} title={r.title}>
    <span>{r.label}</span>
    <span className="share-track" aria-hidden="true"><span style={{ width: `${Math.min(1, r.share) * 100}%` }} /></span>
    <span>{percent(r.share)}</span>
  </li>)}</ul>;
}

const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const hourName = (h: number) => new Date(Date.UTC(2026, 0, 1, h)).toLocaleTimeString(undefined, { hour: "numeric", timeZone: "UTC" });
/** A week of hours (day 0 = Sunday): darker cells had more viewers. */
export function Heatmap({ cells, label }: { cells: { dow: number; hour: number; viewers: number }[]; label: string }) {
  const at = new Map(cells.map(c => [c.dow * 24 + c.hour, c.viewers]));
  const max = Math.max(1, ...cells.map(c => c.viewers));
  const best = cells.reduce<(typeof cells)[number] | null>((a, c) => !a || c.viewers > a.viewers ? c : a, null);
  const busiest = best ? `Busiest: ${DAYS[best.dow]} ${hourName(best.hour)}` : "No viewers in this range yet";
  const hours = Array.from({ length: 24 }, (_, h) => h);
  return <figure className="heatmap-figure">
    <div className="heatmap" role="img" aria-label={`${label}. ${busiest}.`}>
      <span />{hours.map(h => <span key={h} className="heatmap-hour">{h % 3 === 0 ? hourName(h) : ""}</span>)}
      {DAYS.map((d, dow) => <Fragment key={d}><span className="heatmap-day">{d}</span>{hours.map(h => {
        const v = at.get(dow * 24 + h) ?? 0;
        return <span key={h} className="heatmap-cell" title={`${d} ${hourName(h)}: ${v.toLocaleString()} ${v === 1 ? "viewer" : "viewers"}`} style={{ "--level": v ? Math.ceil(v / max * 4) / 4 : 0 } as CSSProperties} />;
      })}</Fragment>)}
    </div>
    <figcaption>{busiest}.</figcaption>
    <details className="open-table"><summary>Show as a table</summary>
      <div className="table-scroll"><table>
        <thead><tr><th scope="col">Day</th>{hours.map(h => <th key={h} scope="col">{hourName(h)}</th>)}</tr></thead>
        <tbody>{DAYS.map((d, dow) => <tr key={d}><th scope="row">{d}</th>{hours.map(h => <td key={h}>{at.get(dow * 24 + h) ?? 0}</td>)}</tr>)}</tbody>
      </table></div>
    </details>
  </figure>;
}

export type TimelineMinute = { t: string; viewers: number | null; arrivals: number; participants: number };
/** One stream minute by minute: viewers, people taking part (dimmer), arrivals as small bars, what happened (shaded spans
 *  and lines) and the biggest changes as numbered dots. The list under it says the same in words. */
export function Timeline({ minutes, markers, moments }: { minutes: TimelineMinute[]; markers: Marker[]; moments: Moment[] }) {
  if (!minutes.length) return <p className="muted">No minute-by-minute figures for this stream.</p>;
  const start = Date.parse(minutes[0].t), span = Math.max(60_000, Date.parse(minutes.at(-1)!.t) - start);
  const x = (iso: string) => Math.min(W, Math.max(0, (Date.parse(iso) - start) / span * W));
  const max = Math.max(1, ...minutes.map(m => Math.max(m.viewers ?? 0, m.participants)));
  const arrivalsMax = Math.max(1, ...minutes.map(m => m.arrivals));
  const top = 14, H = 110, base = top + H, height = base + 22 + 18;
  const y = (v: number) => base - v / max * H;
  // A minute without a snapshot breaks the viewers line rather than dropping it to zero.
  const lines: string[] = [];
  let line: string[] = [];
  for (const m of minutes) {
    if (m.viewers === null) { if (line.length) lines.push(line.join(" ")); line = []; } else line.push(`${x(m.t).toFixed(1)},${y(m.viewers).toFixed(1)}`);
  }
  if (line.length) lines.push(line.join(" "));
  const bw = Math.max(W / minutes.length - 0.5, 0.5);
  const peak = minutes.reduce((a, m) => (m.viewers ?? -1) > (a.viewers ?? -1) ? m : a);
  const viewersAt = (iso: string) => minutes[Math.round((Date.parse(iso) - start) / 60_000)]?.viewers ?? null;
  const bands = [...new Set(markers.filter(m => m.until).map(m => KINDS[m.kind]))], ticks = [...new Set(markers.filter(m => !m.until).map(m => KINDS[m.kind]))];
  const said = (m: Marker) => `${clock(m.at)}${m.until ? `–${clock(m.until)}` : ""}: ${markerText(m)}`;
  const events = [
    ...markers.map(m => ({ at: m.at, key: `m${m.at}${m.kind}${m.label}`, text: said(m) })),
    ...moments.map((m, i) => ({ at: m.at, key: `d${m.at}`, text: `${i + 1}. ${momentText(m, markers, clock)}` })),
  ].sort((a, b) => Date.parse(a.at) - Date.parse(b.at));
  return <figure className="timeline">
    <svg className="timeline-chart" viewBox={`0 0 ${W} ${height}`} role="img" aria-label={`Viewers from ${clock(minutes[0].t)} to ${clock(minutes.at(-1)!.t)}, peak ${(peak.viewers ?? 0).toLocaleString()} at ${clock(peak.t)}. ${markers.length} ${markers.length === 1 ? "event" : "events"} and ${moments.length} ${moments.length === 1 ? "big change" : "big changes"} are listed below.`}>
      {markers.map((m, i) => <g key={i}><title>{said(m)}</title>
        {m.until ? <rect x={x(m.at)} y={top} width={Math.max(1, x(m.until) - x(m.at))} height={H} className="tl-band" /> : <line x1={x(m.at)} x2={x(m.at)} y1={top} y2={base} className="tl-tick" />}
      </g>)}
      <text x={2} y={9} className="open-tick">{max.toLocaleString()}</text>
      <line x1={0} x2={W} y1={12} y2={12} className="open-gridline" />
      <polyline points={minutes.map(m => `${x(m.t).toFixed(1)},${y(m.participants).toFixed(1)}`).join(" ")} className="tl-participants" />
      {lines.map((points, i) => <polyline key={i} points={points} className="tl-viewers" />)}
      {minutes.map(m => m.arrivals > 0 && <rect key={m.t} x={x(m.t)} y={base + 20 - m.arrivals / arrivalsMax * 18} width={bw} height={m.arrivals / arrivalsMax * 18} className="tl-arrival"><title>{`${clock(m.t)}: ${m.arrivals} arrived`}</title></rect>)}
      {moments.map((m, i) => <g key={m.at} className="tl-moment"><title>{events.find(e => e.key === `d${m.at}`)?.text}</title>
        <circle cx={x(m.at)} cy={y(viewersAt(m.at) ?? m.before)} r={7} />
        <text x={x(m.at)} y={y(viewersAt(m.at) ?? m.before) + 3} textAnchor="middle">{i + 1}</text>
      </g>)}
      {[0, 1, 2, 3, 4, 5].map(k => { const tx = W * k / 5; return <text key={k} x={tx} y={height - 4} textAnchor={anchor(tx)} className="open-tick">{clock(new Date(start + span * k / 5).toISOString())}</text>; })}
    </svg>
    <figcaption className="open-legend small-text">
      <span className="open-swatch tl-swatch-line" /> Viewers <span className="open-swatch tl-swatch-dim" /> Taking part (polls, predictions, the board) <span className="open-swatch tl-swatch-arrival" /> New arrivals
      {bands.length > 0 && <> <span className="open-swatch tl-swatch-band" /> Shaded: {bands.join(", ")}</>}
      {ticks.length > 0 && <> <span className="open-swatch tl-swatch-tick" /> Lines: {ticks.join(", ")}</>}
      {moments.length > 0 && <> · Numbered dots: the biggest changes</>}
    </figcaption>
    {events.length > 0 && <ol className="timeline-list">{events.map(e => <li key={e.key} tabIndex={0}>{e.text}</li>)}</ol>}
  </figure>;
}
