"use client";
import type { Occurrence } from "../lib/types";
import { useBrowser } from "./Text";

/** Occurrences shown in the viewer's own zone, with the channel's zone noted. The server render (and the first client
 *  render, so hydration matches) uses the channel's zone, or UTC without one, and says which. */
export function Occurrences({ items, zone }: { items: Occurrence[]; zone: string | null }) {
  const browser = useBrowser();
  const at = (iso: string, options: Intl.DateTimeFormatOptions) =>
    new Date(iso).toLocaleString(browser ? undefined : "en-US", { ...options, timeZone: browser ? undefined : zone ?? "UTC" });
  const day = (iso: string) => at(iso, { weekday: "long", month: "short", day: "numeric" });
  const time = (iso: string) => at(iso, { hour: "numeric", minute: "2-digit" });
  const place = zone?.replaceAll("_", " ");
  return <>
    <ul className="occurrences">{items.map(o => <li key={`${o.kind}-${o.start_at}`}><strong>{day(o.start_at)}</strong><span>{time(o.start_at)} – {time(o.end_at)}</span><span>{o.label || (o.kind === "event" ? "Event" : "Stream")}</span>{o.kind === "event" && <span className="badge">Event</span>}</li>)}</ul>
    <p className="muted small-print">{browser ? <>Times shown in your time zone.{place && ` Channel time zone: ${place}.`}</> : `Times shown in ${place ? `the channel's time zone, ${place}` : "UTC"}.`}</p>
  </>;
}
