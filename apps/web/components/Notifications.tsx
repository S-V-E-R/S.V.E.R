"use client";
import Link from "next/link";
import { useCallback, useState } from "react";
import { send, useLoad } from "../lib/client-api";
import { collapseLive } from "../lib/notifications";
import { linkPush } from "../lib/push";
import type { Sizes } from "../lib/types";
import { Avatar } from "./Avatar";
import { Section } from "./Form";
import { BellIcon, MutedIcon } from "./shell/Icons";
import { Ago } from "./Text";

type CommunityKind = "guild_application" | "guild_decision" | "guild_invite" | "squad_invite" | "dm" | "light" | "guild_live" | "tournament";
/** In-site only (no settings row): "Your subscription ends in 3 days" (docs/CHANNEL_ADDITIONS.md), "A webhook was turned off". */
type NoticeKind = CommunityKind | "sub_ending" | "hook_disabled" | "mod_review" | "good_works" | "achievement" | "tier" | "season";
const names: Record<CommunityKind, string> = { guild_application: "New guild applications", guild_decision: "Guild application decisions", guild_invite: "Invitations to apply to guilds", squad_invite: "Co-stream invitations", dm: "Direct messages", light: "Lights", guild_live: "Guild members going live", tournament: "Tournaments you play, run or cast" };
/** A go-live from a channel you follow ("live") or from a member of a guild you follow ("guild_live", with that guild). */
type GoLive = { live: boolean; channel: { username: string; display_name: string; avatar: Sizes }; guild: { slug: string; name: string } | null };
type Item = { id: string; created_at: string; read: boolean } & ({ kind: "live" } & GoLive | { kind: "guild_live" } & GoLive | { kind: Exclude<NoticeKind, "guild_live">; payload: { title: string; body: string; url: string } });
type QuietHours = { on: boolean; start: string; end: string };
type Settings = { site: boolean; push: boolean; email: boolean; push_devices: number; push_key: string; quiet: QuietHours; digest: { on: boolean; hour: number }; timezone: string; community: { kind: CommunityKind; site: boolean; push: boolean }[] };

/** The notifications list (last 30 days), with one go-live row per channel. Opening it marks everything read. */
export function NotificationList({ reports, strikes }: { reports: number; strikes: number }) {
  const [items, setItems] = useState<Item[] | null>(null);
  const [error, setError] = useState("");
  const load = useCallback(async () => {
    const result = await send<{ items: Item[] }>("GET", "/api/me/notifications");
    if (!result.ok) { setError(result.error); return; }
    setItems(result.data.items);
    if (result.data.items.some(item => !item.read)) { await send("POST", "/api/me/notifications/read"); window.dispatchEvent(new Event("sver:alerts-read")); }
  }, []);
  useLoad(load);
  return <>
    {reports > 0 && <p className="panel inline-panel"><Link href="/settings/reports">Action was taken on {reports === 1 ? "a report" : `${reports} reports`} you made.</Link></p>}
    {strikes > 0 && <p className="panel inline-panel"><Link href="/settings/standing">There&apos;s a new notice about your account standing.</Link></p>}
    {error && <p role="alert" className="form-message error">{error}</p>}
    {!items ? <p className="loading">Loading…</p> : items.length === 0
      ? <p className="muted">No notifications yet.</p>
      : <ul className="list notifications">{collapseLive(items).map(item => <li key={item.id} className={item.read ? "row" : "row unread"}>
        {(item.kind === "live" || item.kind === "guild_live") && <Avatar sizes={item.channel.avatar} name={item.channel.display_name} size={40} />}
        <span>{item.kind === "live" || item.kind === "guild_live" ? <>{item.live && <><span className="live badge">Live</span> </>}<Link href={`/${item.channel.username}${item.live ? "/live" : ""}`}><strong>{item.channel.display_name}</strong> {item.live ? "is live" : "went live"}</Link>{item.guild && <> · <Link href={`/g/${item.guild.slug}`}>{item.guild.name}</Link></>}</> : <Link href={item.payload.url}><strong>{item.payload.title}</strong> · {item.payload.body}</Link>}
          <br /><Ago iso={item.created_at} className="muted" />{item.times > 1 && <span className="muted"> · {item.times} times in the last 30 days</span>}</span>
        {!item.read && <span className="sr-only">New</span>}
      </li>)}</ul>}
  </>;
}

const zone = () => Intl.DateTimeFormat().resolvedOptions().timeZone;
/** "6:00 PM", or "18:00" where that's how the reader writes times. */
const hourLabel = (hour: number) => new Date(2000, 0, 1, hour).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

/** Quiet hours, with the times saved together: a time field passes through half-typed values. */
function QuietForm({ quiet, timezone, busy, save }: { quiet: QuietHours; timezone: string; busy: boolean; save: (quiet: QuietHours) => void }) {
  const [start, setStart] = useState(quiet.start);
  const [end, setEnd] = useState(quiet.end);
  return <Section title="Quiet hours" intro="Push alerts and go-live emails wait, then arrive as one summary afterward. The bell still collects everything, and required notices always arrive.">
    <label className="checkbox"><input type="checkbox" disabled={busy} checked={quiet.on} onChange={e => save({ ...quiet, on: e.target.checked })} /> Use quiet hours</label>
    {quiet.on && <form onSubmit={e => { e.preventDefault(); save({ on: true, start, end }); }}>
      <label className="field narrow"><span>From</span><input type="time" required disabled={busy} value={start} onChange={e => setStart(e.target.value)} /></label>
      <label className="field narrow"><span>To</span><input type="time" required disabled={busy} value={end} onChange={e => setEnd(e.target.value)} /></label>
      <button type="submit" className="small" disabled={busy || (start === quiet.start && end === quiet.end)}>Save times</button>
    </form>}
    {quiet.on && <p className="muted">Times are in {timezone.replaceAll("_", " ")}.</p>}
  </Section>;
}

/** Subscribes this browser to push through the site's service worker. */
async function subscribe(publicKey: string) {
  if (!("serviceWorker" in navigator) || !("PushManager" in window)) throw new Error("This browser doesn't support push alerts. On iPhone or iPad, add S.V.E.R to your home screen first.");
  if (!publicKey) throw new Error("Push alerts aren't available yet.");
  if (await Notification.requestPermission() !== "granted") throw new Error("Allow notifications for S.V.E.R in your browser settings first.");
  const registration = await navigator.serviceWorker.register("/staff-push.js", { scope: "/" });
  await navigator.serviceWorker.ready;
  const key = Uint8Array.from(atob(publicKey.replaceAll("-", "+").replaceAll("_", "/")), char => char.charCodeAt(0));
  const subscription = await registration.pushManager.getSubscription() || await registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key });
  const saved = await send("POST", "/api/me/push", subscription.toJSON());
  if (!saved.ok) throw new Error(saved.error);
}

/** Settings → Notifications: the three delivery methods and push on this browser. */
export function NotificationSettings() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [here, setHere] = useState<string | null>(null);
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const load = useCallback(async () => {
    const result = await send<Settings>("GET", "/api/me/notifications/settings");
    if (result.ok) setSettings(result.data); else setMessage(result.error);
    setHere(await linkPush());
  }, []);
  useLoad(load);
  async function save(change: Partial<Pick<Settings, "site" | "push" | "email" | "community" | "quiet" | "digest">>) {
    // One save at a time (the inputs are disabled meanwhile), so a quick second change can't overwrite the first.
    if (!settings || busy) return;
    setBusy(true);
    const next = { ...settings, ...change };
    const result = await send<Settings>("PUT", "/api/me/notifications/settings", { site: next.site, push: next.push, email: next.email, community: next.community, quiet: change.quiet, digest: change.digest, timezone: zone() });
    if (result.ok) { setSettings(result.data); setMessage("Saved."); } else setMessage(result.error);
    setBusy(false);
  }
  async function togglePush() {
    if (!settings) return;
    setBusy(true); setMessage("");
    try {
      if (here) {
        const removed = await send<{ staff_push: boolean }>("DELETE", "/api/me/push", { endpoint: here });
        if (!removed.ok) throw new Error(removed.error);
        // The browser forgets it too, unless staff push still uses the same subscription.
        if (!removed.data.staff_push) {
          const registration = await navigator.serviceWorker.getRegistration("/");
          await (await registration?.pushManager.getSubscription())?.unsubscribe();
        }
        setMessage("Push alerts are off on this browser.");
      } else {
        await subscribe(settings.push_key);
        setMessage("Push alerts are on for this browser.");
      }
      await load();
    } catch (error) { setMessage(error instanceof Error ? error.message : "Push alerts couldn't be changed."); }
    setBusy(false);
  }
  if (!settings) return message ? <p role="alert" className="form-message error">{message}</p> : <p className="loading">Loading…</p>;
  return <>
    <Section title="Go-live alerts" intro="When a channel you follow goes live (at most once every 6 hours per channel). Turn alerts off for one channel with the bell next to Following on its page. Turning these off also stops alerts for guild members going live. Push also reaches the S.V.E.R app on a phone that has registered.">
      <label className="checkbox"><input type="checkbox" disabled={busy} checked={settings.site} onChange={e => save({ site: e.target.checked })} /> In-site notifications (the bell at the top)</label>
      <label className="checkbox"><input type="checkbox" disabled={busy} checked={settings.push} onChange={e => save({ push: e.target.checked })} /> Push notifications</label>
      <label className="checkbox"><input type="checkbox" disabled={busy} checked={settings.email} onChange={e => save({ email: e.target.checked })} /> Email (every email has a one-click unsubscribe)</label>
      {settings.email && <label className="checkbox"><input type="checkbox" disabled={busy} checked={settings.digest.on} onChange={e => save({ digest: { ...settings.digest, on: e.target.checked } })} /> Send one daily email instead of one per stream</label>}
      {settings.email && settings.digest.on && <label className="field narrow"><span>Send it at</span><select disabled={busy} value={settings.digest.hour} onChange={e => save({ digest: { on: true, hour: Number(e.target.value) } })}>{Array.from({ length: 24 }, (_, hour) => <option key={hour} value={hour}>{hourLabel(hour)}</option>)}</select></label>}
    </Section>
    <QuietForm quiet={settings.quiet} timezone={settings.timezone} busy={busy} save={quiet => save({ quiet })} />
    <Section title="Guilds & co-streams" intro="Choose how each team event reaches you. You can also mute a guild from its page.">
      {settings.community.map(t => <fieldset key={t.kind}><legend>{names[t.kind]}</legend>{(["site", "push"] as const).map(channel => <label key={channel} className="checkbox"><input type="checkbox" disabled={busy} checked={t[channel]} onChange={e => save({ community: settings.community.map(c => c.kind === t.kind ? { ...c, [channel]: e.target.checked } : c) })} />{channel === "site" ? "In-site" : "Push"}</label>)}</fieldset>)}
    </Section>
    <Section title="This browser" intro={`Push alerts are on for ${settings.push_devices} browser${settings.push_devices === 1 ? "" : "s"} on your account. Signing out of a browser turns them off there.`}>
      <button type="button" className="small" disabled={busy || (!here && !settings.push && !settings.community.some(t => t.push))} onClick={togglePush}>{here ? "Turn off push on this browser" : "Turn on push on this browser"}</button>
    </Section>
    {message && <p role="status" className="form-message">{message}</p>}
  </>;
}

/** The bell next to Following: go-live alerts for this one channel, without unfollowing. */
export function AlertBell({ username, initial }: { username: string; initial: boolean }) {
  const [on, setOn] = useState(initial);
  const [error, setError] = useState("");
  async function toggle() {
    const result = await send<{ alerts: boolean }>("PATCH", `/api/channels/${encodeURIComponent(username)}/follow`, { alerts: !on });
    if (result.ok) { setOn(result.data.alerts); setError(""); } else setError(result.error);
  }
  return <>
    <button type="button" className="small quiet" aria-pressed={on} aria-label={on ? `Go-live alerts on for @${username}` : `Go-live alerts off for @${username}`} title={on ? "Turn off go-live alerts" : "Turn on go-live alerts"} onClick={toggle}>{on ? <BellIcon size={16} /> : <MutedIcon size={16} />}</button>
    {error && <p role="alert" className="form-message">{error}</p>}
  </>;
}

/** The page an email's unsubscribe link opens; the token is in the link. */
export function Unsubscribe() {
  const [state, setState] = useState<"ready" | "busy" | "done" | string>("ready");
  async function confirm() {
    setState("busy");
    const token = new URLSearchParams(window.location.search).get("token") ?? "";
    const result = await send("POST", `/api/notifications/unsubscribe?token=${encodeURIComponent(token)}`);
    setState(result.ok ? "done" : result.error);
  }
  if (state === "done") return <p role="status">You won&apos;t get go-live emails anymore. You can turn them back on in <Link href="/settings/notifications">notification settings</Link>.</p>;
  return <>
    <p>Stop all go-live emails from S.V.E.R? In-site and push alerts aren&apos;t affected.</p>
    <button type="button" disabled={state === "busy"} onClick={confirm}>Stop go-live emails</button>
    {state !== "ready" && state !== "busy" && <p role="alert" className="form-message error">{state}</p>}
  </>;
}
