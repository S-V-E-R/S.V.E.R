"use client";
import { type RefObject, useCallback, useEffect, useRef, useState } from "react";
import { send, useLoad } from "../lib/client-api";
import { browserId } from "../lib/beacons";
import "../styles/ads.css";

/** An ad handed over by /api/ads/serve, with its single-use impression ticket (docs/ADVERTISERS.md). */
export type ServedAd = { ticket: string; kind: "video" | "image"; src: string; poster: string; title: string; advertiser: string | null; click: string; min_ms: number; duration_ms: number | null };

/** Guests turn ads off per browser; accounts turn them off in Settings → Preferences (docs/ADS.md "Turning ads off"). */
export function adsOffHere(): boolean {
  try { return localStorage.getItem("sver-ads") === "off"; } catch { return false; }
}
/** Turns ads back on in this browser: a guest's choice here would outlive signing in. */
export function adsOnHere() {
  try { localStorage.removeItem("sver-ads"); } catch { /* storage blocked: nothing was saved here */ }
}
/** Turns ads off for this viewer: on the account when signed in, otherwise in this browser. */
export async function turnAdsOff(signedIn: boolean): Promise<string | null> {
  if (signedIn) {
    const r = await send("PUT", "/api/me/preferences", { ads_off: true });
    return r.ok ? null : r.error;
  }
  try { localStorage.setItem("sver-ads", "off"); return null; } catch { return "Your browser blocked saving this. Sign in to turn ads off for your account."; }
}
/** What turning ads off costs, said before it happens. */
export const ADS_OFF_WARNING = "You won't see ads anywhere on S.V.E.R, and you won't earn Ad Valor, your share of the ads you watch. Streamers still earn from everyone else.";

/** What a staff test break shows, to the person who started it and nobody else (docs/ADS.md). It
 * has no ticket, so it's never reported or counted. */
const SAMPLE_AD: ServedAd = { ticket: "", kind: "image", src: "/icons/og-default.png", poster: "", title: "Sample ad", advertiser: "Sample", click: "/admin/ads", min_ms: 0, duration_ms: null };

export async function fetchAd(placement: "break" | "feed" | "site", channel?: string): Promise<ServedAd | null> {
  if (adsOffHere()) return null;
  const r = await send<{ ad: ServedAd | null }>("POST", "/api/ads/serve", { placement, channel, browser_id: browserId() });
  return r.ok ? r.data.ad : null;
}

/** Reports the impression once it really happened: at least half the ad on screen, the page
 * visible and, for video, playback advancing, for the ad's minimum time. The server checks again. */
function useImpression(ad: ServedAd, box: RefObject<HTMLElement | null>, media: RefObject<HTMLVideoElement | null>) {
  useEffect(() => {
    const element = box.current;
    if (!element || !ad.ticket) return;
    let inView = false;
    let seen = 0;
    let last = performance.now();
    let lastTime = -1;
    let sent = false;
    const observer = new IntersectionObserver(([entry]) => { inView = (entry?.intersectionRatio ?? 0) >= 0.5; }, { threshold: [0, 0.5, 1] });
    observer.observe(element);
    const timer = setInterval(() => {
      const now = performance.now();
      const step = now - last;
      last = now;
      const video = media.current;
      const advancing = ad.kind === "image" || (!!video && !video.paused && video.currentTime !== lastTime);
      if (video) lastTime = video.currentTime;
      if (inView && !document.hidden && advancing) seen += step;
      if (!sent && seen >= ad.min_ms + 150) {
        sent = true;
        void send("POST", "/api/ads/impressions", { ticket: ad.ticket, browser_id: browserId(), visible_ms: Math.round(seen), visible: true });
      }
    }, 250);
    return () => { clearInterval(timer); observer.disconnect(); };
  }, [ad, box, media]);
}

/** One ad, always labelled with its advertiser. A video ad plays by itself, so it has a Pause
 * button (WCAG 2.2.2); a paused ad isn't watched, so it doesn't count toward the impression. */
export function AdFrame({ ad, className = "", muted = true, onEnd }: { ad: ServedAd; className?: string; muted?: boolean; onEnd?: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  const media = useRef<HTMLVideoElement>(null);
  const [paused, setPaused] = useState(false);
  useImpression(ad, box, media);
  function playPause() {
    const video = media.current;
    if (!video) return;
    if (video.paused) void video.play().catch(() => {}); else video.pause();
  }
  return <aside ref={box} className={`ad ${className}`} aria-label={`Ad from ${ad.advertiser ?? "an advertiser"}`}>
    <span className="ad-head">
      <span className="ad-label">Ad{ad.advertiser ? ` · ${ad.advertiser}` : ""}</span>
      {ad.kind === "video" && <button type="button" className="small quiet ad-pause" onClick={playPause}>{paused ? "Play" : "Pause"}<span className="sr-only"> ad</span></button>}
    </span>
    {ad.kind === "video"
      // eslint-disable-next-line jsx-a11y/media-has-caption -- video ads have no caption files yet
      ? <video ref={media} src={ad.src} poster={ad.poster} autoPlay playsInline muted={muted} onEnded={onEnd} onPlay={() => setPaused(false)} onPause={() => setPaused(true)} aria-label={ad.title} />
      : <img src={ad.src} alt={ad.title} />}
    <a className="button small ad-link" href={ad.click} target="_blank" rel="sponsored noopener">{ad.title}</a>
  </aside>;
}

/**
 * A streamer's ad break (docs/ADS.md "Ad breaks never get in the way"). The stream never stops or
 * hides: it moves to the top-left of the player, muted with captions on, and the ad plays in the
 * corner beside it. Chat, rallies and the board keep working; anyone can turn ads off from here.
 */
export function AdBreak({ username, endsAt, sample, muted, signedIn, captioned, onActive }: { username: string; endsAt: string; sample: boolean; muted: boolean; signedIn: boolean; captioned: boolean; onActive: (on: boolean) => void }) {
  const [ad, setAd] = useState<ServedAd | null>(null);
  const [left, setLeft] = useState(() => Math.max(0, Math.round((Date.parse(endsAt) - Date.now()) / 1000)));
  const [done, setDone] = useState(false);
  const [asking, setAsking] = useState(false);
  const [note, setNote] = useState("");
  useEffect(() => {
    let stopped = false;
    void (sample ? Promise.resolve(SAMPLE_AD) : fetchAd("break", username)).then(served => {
      if (stopped) return;
      setAd(served);
      onActive(!!served);
    });
    return () => { stopped = true; onActive(false); };
  }, [username, endsAt, sample, onActive]);
  useEffect(() => {
    const timer = setInterval(() => {
      const seconds = Math.max(0, Math.round((Date.parse(endsAt) - Date.now()) / 1000));
      setLeft(seconds);
      if (seconds === 0) { setDone(true); onActive(false); }
    }, 1000);
    return () => clearInterval(timer);
  }, [endsAt, onActive]);
  async function off() {
    if (sample) { setNote("This is a sample, so your ad setting didn't change."); setAsking(false); return; }
    const error = await turnAdsOff(signedIn);
    if (error) { setNote(error); return; }
    setDone(true); onActive(false);
  }
  if (!ad || done) return null;
  return <>
    <AdFrame ad={ad} className="ad-break" muted={muted} onEnd={() => { setDone(true); onActive(false); }} />
    <div className="ad-break-note" role="status">
      <p><strong>{sample ? "Test break, only for you" : "Ad break"}</strong> · <span aria-hidden="true">back to full size in {left} s.</span><span className="sr-only">back to full size when the ad ends.</span> {captioned ? "The stream keeps going, muted, with captions on." : "The stream keeps going, muted."}</p>
      {asking
        ? <p className="ad-off-ask">{ADS_OFF_WARNING} <button type="button" className="small" onClick={() => void off()}>Turn off ads</button> <button type="button" className="small quiet" onClick={() => setAsking(false)}>Keep them</button></p>
        : <button type="button" className="link-button" onClick={() => setAsking(true)}>Turn off ads</button>}
      {note && <p role="alert">{note}</p>}
    </div>
  </>;
}

/** The labelled site slot on Home and Browse (signed-in viewers only). */
export function AdSlot({ signedIn }: { signedIn: boolean }) {
  const [ad, setAd] = useState<ServedAd | null>(null);
  useEffect(() => {
    if (!signedIn) return;
    let stopped = false;
    void fetchAd("site").then(served => { if (!stopped) setAd(served); });
    return () => { stopped = true; };
  }, [signedIn]);
  return ad ? <AdFrame ad={ad} className="ad-site" /> : null;
}

type StudioAdsView = { enabled: boolean; can_earn: boolean; live: boolean; running: { id: string; ends_at: string } | null; next_break_at: string | null; lengths: number[]; breaks: { id: string; starts_at: string; impressions: number }[]; earnings: Earned };
type Earned = { total_tenths: number; days: { day: string; tenths: number; impressions: number }[] };
const money = (tenths: number) => `$${(tenths / 1000).toFixed(3)}`;
/** Creator Studio: the ads switch and Run ad break. Never automatic, never a pre-roll. */
export function StudioAds() {
  const [view, setView] = useState<StudioAdsView | null>(null);
  const [message, setMessage] = useState("");
  const load = useCallback(async () => { const r = await send<StudioAdsView>("GET", "/api/me/ads"); if (r.ok) setView(r.data); }, []);
  useLoad(load);
  async function toggle(enabled: boolean) {
    const r = await send("PUT", "/api/me/ads", { enabled });
    setMessage(r.ok ? (enabled ? "Ads are on. Start a break whenever it suits your stream." : "Ads are off.") : r.error);
    void load();
  }
  async function start(seconds: number) {
    const r = await send("POST", "/api/me/ads/breaks", { seconds });
    setMessage(r.ok ? `A ${seconds}-second ad break is running.` : r.error);
    void load();
  }
  if (!view) return null;
  return <section className="panel section" aria-labelledby="ads-h">
    <h2 id="ads-h">Ads</h2>
    <p className="muted small">During a break your stream keeps playing beside the ad, muted, so turn on captions in OBS and viewers can keep following along. Viewers can turn ads off.</p>
    <p className="muted small">Ads are off until you turn them on, and only play during breaks you start: never before your stream. Subscribers never see them. You earn your tier&apos;s share of each verified impression.</p>
    {!view.can_earn ? <p className="small">Set up payouts first: ad earnings go to your payout balance.</p>
      : <label className="check"><input type="checkbox" checked={view.enabled} onChange={e => void toggle(e.target.checked)} /> Run ads on my channel</label>}
    {view.enabled && view.can_earn && <div className="row wrap">
      {view.lengths.map(s => <button key={s} type="button" className="small" disabled={!view.live || !!view.running || !!view.next_break_at} onClick={() => void start(s)}>Run {s}-second break</button>)}
    </div>}
    {view.enabled && !view.live && <p className="muted small">Go live to start a break.</p>}
    {view.next_break_at && !view.running && <p className="muted small">Next break available at {new Date(view.next_break_at).toLocaleTimeString()}.</p>}
    {view.earnings.total_tenths > 0 && <p className="small">Ad earnings: <strong>{money(view.earnings.total_tenths)}</strong> in all{view.earnings.days.length > 0 ? `, ${money(view.earnings.days[0]!.tenths)} on ${view.earnings.days[0]!.day}` : ""}. They join your payout balance.</p>}
    {view.breaks.length > 0 && <ul className="list small">{view.breaks.map(b => <li key={b.id}>{new Date(b.starts_at).toLocaleString()} · {b.impressions} verified impressions</li>)}</ul>}
    {message && <p role="status" className="form-message">{message}</p>}
  </section>;
}

/** Wallet: the viewer's Ad Valor, their 5% of the ads they watched (docs/ADS.md "Ad Valor"). */
export function AdValorWallet() {
  const [view, setView] = useState<{ balance_tenths: number; earned: Earned } | null>(null);
  const load = useCallback(async () => { const r = await send<{ balance_tenths: number; earned: Earned }>("GET", "/api/me/ad-valor"); if (r.ok) setView(r.data); }, []);
  useLoad(load);
  if (!view || (view.balance_tenths === 0 && view.earned.days.length === 0)) return null;
  return <section className="panel section" aria-labelledby="adv-h">
    <h2 id="adv-h">Ad Valor</h2>
    <p>You have <strong>{money(view.balance_tenths)}</strong> from the ads you watched. It will pay for subscriptions, and cash out once you&apos;re 18.</p>
    {view.earned.days.length > 0 && <ul className="list small">{view.earned.days.map(d => <li key={d.day}>{d.day} · {d.impressions} ads · {money(d.tenths)}</li>)}</ul>}
  </section>;
}
