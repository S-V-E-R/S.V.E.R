"use client";
import { type RefObject, useEffect, useRef, useState } from "react";
import { send } from "../lib/client-api";

/** "Live 1 h 12 min", refreshed every 30 seconds. */
export function Uptime({ since }: { since: string }) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => { const timer = setInterval(() => setNow(Date.now()), 30_000); return () => clearInterval(timer); }, []);
  const m = Math.max(0, Math.floor((now - Date.parse(since)) / 60_000));
  return <span className="muted" title={`Started ${new Date(since).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}`}>Live {m < 60 ? `${m} min` : m < 1440 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${Math.floor(m / 1440)} d ${Math.floor(m / 60) % 24} h`}</span>;
}

type Transport = "webrtc" | "hls" | null;
const PROBLEMS: [string, string][] = [["stutter", "It stutters or freezes"], ["no_audio", "No sound"], ["wont_load", "It won't load"], ["out_of_sync", "Sound and picture are out of sync"], ["blurry", "It's blurry"], ["distorted", "The picture or sound is distorted"]];

/** What this player can measure right now. How far behind the live edge is known only over HLS. */
function measure(video: HTMLVideoElement | null, transport: Transport) {
  if (!video) return null;
  const quality = video.getVideoPlaybackQuality?.();
  const edge = video.seekable.length ? video.seekable.end(video.seekable.length - 1) : NaN;
  const behind = transport === "hls" && Number.isFinite(edge) ? Math.max(0, edge - video.currentTime) : null;
  return { width: video.videoWidth, height: video.videoHeight, dropped: quality?.droppedVideoFrames ?? null, total: quality?.totalVideoFrames ?? null, behind };
}

/**
 * Player settings: "Stats for nerds" over the video, and a one-tap "Report playback problem" with
 * fixed choices, sent with what the player measured so staff can tell encoder from delivery. The streamer sees only how many viewers reported each.
 * `low` is the 480p option, present while the stream offers it.
 */
export function PlayerSettings({ username, broadcast, video, transport, browserId, low }: { username: string; broadcast: string; video: RefObject<HTMLVideoElement | null>; transport: Transport; browserId: () => string; low?: { on: boolean; set: (on: boolean) => void } }) {
  const [open, setOpen] = useState(false);
  const toggle = useRef<HTMLButtonElement>(null);
  const [stats, setStats] = useState(false);
  const [reporting, setReporting] = useState(false);
  const [message, setMessage] = useState("");
  const [, tick] = useState(0);
  useEffect(() => {
    if (!stats) return;
    const timer = setInterval(() => tick(n => n + 1), 1000);
    return () => clearInterval(timer);
  }, [stats]);
  const now = stats ? measure(video.current, transport) : null;
  async function report(kind: string) {
    const m = measure(video.current, transport);
    const result = await send("POST", `/api/channels/${encodeURIComponent(username)}/live/problem`, {
      broadcast_id: broadcast, browser_id: browserId(), kind, transport: transport ?? undefined,
      delay_ms: m?.behind != null ? Math.round(m.behind * 1000) : undefined, height: m?.height || undefined, dropped_frames: m?.dropped ?? undefined,
    });
    setReporting(false);
    setMessage(result.ok ? "Thanks. The streamer sees how many viewers report this, without names." : result.error);
  }
  return <>
    {/* eslint-disable-next-line jsx-a11y/no-static-element-interactions -- catches Escape bubbling up from the menu's buttons; the span itself is never focused */}
    <span className="menu player-menu" onKeyDown={e => { if (e.key === "Escape" && open) { setOpen(false); toggle.current?.focus(); } }}>
      <button ref={toggle} type="button" className="small quiet" aria-expanded={open} onClick={() => setOpen(!open)}>Settings <span aria-hidden="true">▾</span></button>
      {open && <span className="menu-list panel">
        {low && <button type="button" aria-pressed={low.on} className="link-button" onClick={() => { low.set(!low.on); setOpen(false); }} title="Uses less data on a slow connection">{low.on ? "Back to source quality" : "Play at 480p"}</button>}
        <button type="button" aria-pressed={stats} className="link-button" onClick={() => { setStats(!stats); setOpen(false); }}>Stats for nerds</button>
        <button type="button" className="link-button" onClick={() => { setReporting(true); setMessage(""); setOpen(false); }}>Report playback problem</button>
      </span>}
    </span>
    {now && <dl className="player-stats" aria-label="Playback stats">
      <dt>Delivery</dt><dd>{transport === "webrtc" ? "WebRTC (direct)" : transport === "hls" ? "HLS (CDN)" : "Starting"}</dd>
      <dt>Resolution</dt><dd>{now.height ? `${now.width}×${now.height}` : "—"}</dd>
      {now.behind != null && <><dt>Behind live</dt><dd>{now.behind.toFixed(1)} s</dd></>}
      {now.total != null && <><dt>Dropped frames</dt><dd>{now.dropped?.toLocaleString()} of {now.total.toLocaleString()}</dd></>}
      <dd><button type="button" className="small quiet" onClick={() => setStats(false)}>Close</button></dd>
    </dl>}
    {reporting && <fieldset className="panel inline-panel playback-problem">
      <legend>What went wrong?</legend>
      {PROBLEMS.map(([kind, label]) => <button key={kind} type="button" className="small quiet" onClick={() => void report(kind)}>{label}</button>)}
      <button type="button" className="small quiet" onClick={() => setReporting(false)}>Cancel</button>
    </fieldset>}
    {message && <span role="status" className="small-text">{message}</span>}
  </>;
}
