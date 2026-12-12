"use client";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { send } from "../lib/client-api";
import { playingWithin, startHls, startWebRtc } from "./LivePlayer";
import { startPlaying } from "../lib/playback-start";

type Live = { live: boolean; playback?: { webrtc: string | null; hls: string | null; preferred: "webrtc" | "hls" } | null };

// Shown or hidden, remembered per browser (in memory only when storage is blocked).
const listeners = new Set<() => void>();
let memory: boolean | null = null;
function shown(): boolean {
  if (memory !== null) return memory;
  try { return localStorage.getItem("sver-studio-preview") === "on"; } catch { return false; }
}
function setShown(on: boolean) {
  memory = on;
  try { localStorage.setItem("sver-studio-preview", on ? "on" : "off"); } catch { /* storage blocked: this page only */ }
  listeners.forEach(listener => listener());
}
function onShown(listener: () => void) { listeners.add(listener); return () => { listeners.delete(listener); }; }

const visible = () => !document.hidden;
function onVisibility(listener: () => void) { document.addEventListener("visibilitychange", listener); return () => document.removeEventListener("visibilitychange", listener); }

/**
 * The creator's own stream as viewers get it, in Studio: the same playback URLs and transport
 * order as the watch page (WebRTC first when offered, HLS after an 8-second startup timeout).
 * Muted by default so a live microphone doesn't pick up the stream's own sound. It sends no
 * heartbeat, so it never counts as a viewer (docs/LIVE_STREAMS.md: "The creator's own preview …
 * excluded"). Off until the creator turns it on, and stopped while the tab is hidden: playing the
 * stream back downloads it while OBS uploads it, which a slow connection may not afford.
 */
export function StudioPreview({ username, startedAt }: { username: string; startedAt: string }) {
  const on = useSyncExternalStore(onShown, shown, () => false);
  const tabVisible = useSyncExternalStore(onVisibility, visible, () => true);
  const video = useRef<HTMLVideoElement>(null);
  const [phase, setPhase] = useState<"loading" | "playing" | "failed" | "unavailable">("loading");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    const element = video.current;
    if (!on || !tabVisible || !element) return;
    let stop: (() => void) | null = null;
    let cancelled = false;
    let playing = false;
    let dropStartup = () => {};
    const fail = () => { if (cancelled) return; if (playing) { stop?.(); stop = null; setPhase("failed"); } else dropStartup(); };
    void (async () => {
      setPhase("loading");
      const live = await send<Live>("GET", `/api/channels/${encodeURIComponent(username)}/live`);
      if (cancelled) return;
      const playback = live.ok && live.data.live ? live.data.playback : null;
      if (!playback || (!playback.webrtc && !playback.hls)) { setPhase("unavailable"); return; }
      const order = playback.preferred === "webrtc" ? [playback.webrtc, playback.hls] : [playback.hls, playback.webrtc];
      for (const url of order) {
        if (!url || cancelled) continue;
        try {
          const dropped = new Promise<never>((_, reject) => { dropStartup = () => reject(new Error("transport")); });
          dropped.catch(() => {});
          stop = url === playback.webrtc ? await startWebRtc(element, url, fail) : await startHls(element, url, fail);
          if (cancelled) break;
          const started = playingWithin(element, 8000);
          started.catch(() => {});
          // Bounded by the startup timeout: a play() still waiting for a first frame (a WebRTC
          // connection that never gets through) moves on to HLS instead of loading forever.
          const allowed = await startPlaying(element, started, dropped, () => {});
          if (!allowed) await Promise.race([started, dropped]);
          if (cancelled) break;
          playing = true;
          setPhase("playing");
          return;
        } catch {
          stop?.(); stop = null;
        }
      }
      if (!cancelled) setPhase("failed");
    })();
    return () => { cancelled = true; stop?.(); };
  }, [on, tabVisible, username, startedAt, attempt]);
  if (!on) return <div className="studio-preview">
    <button type="button" className="small quiet" onClick={() => setShown(true)}>Show preview</button>
    <p className="muted small">Watch your stream as viewers get it. It downloads the stream while OBS uploads it, so leave it off on a slow connection.</p>
  </div>;
  return <div className="studio-preview">
    <div className="studio-preview-frame">
      <video ref={video} controls playsInline muted autoPlay aria-label="Preview of your stream, as viewers see it" />
      {phase !== "playing" && <p className="player-status" role="status">{phase === "loading" ? "Loading preview…" : phase === "unavailable" ? "Preview isn't available for this broadcast." : "The preview stopped."}</p>}
    </div>
    <div className="row">
      {(phase === "failed" || phase === "unavailable") && <button type="button" className="small" onClick={() => setAttempt(n => n + 1)}>Retry preview</button>}
      <button type="button" className="small quiet" onClick={() => setShown(false)}>Hide preview</button>
    </div>
    <p className="muted small">Muted so your microphone doesn&apos;t pick up the stream&apos;s own sound; unmute it with headphones on. Your preview never counts as a viewer.</p>
  </div>;
}
