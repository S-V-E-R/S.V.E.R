"use client";
import { createContext, useContext, useRef, useState } from "react";
import { usePathname } from "next/navigation";
import type { Song } from "../lib/types";

const origins = { youtube: "https://www.youtube-nocookie.com", soundcloud: "https://w.soundcloud.com" } as const;
type Track = NonNullable<Song>;

/** Messages that set the owner's default volume (0-100) through the provider's player API. */
export function volumeMessages(provider: "youtube" | "soundcloud", volume: number) {
  const value = Math.max(0, Math.min(100, Math.round(volume)));
  return provider === "youtube"
    ? [JSON.stringify({ event: "listening", id: "sver-song" }), JSON.stringify({ event: "command", func: "setVolume", args: [value] })]
    : [JSON.stringify({ method: "setVolume", value })];
}

/** The provider iframe, started at the owner's default volume. Only ever created after a click. */
function Frame({ song }: { song: Track }) {
  const frame = useRef<HTMLIFrameElement>(null);
  const timers = useRef<ReturnType<typeof setTimeout>[]>([]);
  const src = song.provider === "youtube"
    ? `${origins.youtube}/embed/${encodeURIComponent(song.media_id)}?autoplay=1&rel=0&enablejsapi=1&origin=${encodeURIComponent(window.location.origin)}`
    : `${origins.soundcloud}/player/?url=${encodeURIComponent(`https://api.soundcloud.com/tracks/${song.media_id}`)}&auto_play=true&visual=false`;
  // Players finish initialising after the frame's load event, so the volume is sent a few times.
  function applyVolume() {
    timers.current.forEach(clearTimeout);
    timers.current = [0, 600, 1500, 3000].map(delay => setTimeout(() => {
      const target = frame.current?.contentWindow;
      if (target) for (const message of volumeMessages(song.provider, song.volume ?? 70)) target.postMessage(message, origins[song.provider]);
    }, delay));
  }
  return <iframe ref={frame} className="song-frame" src={src} title={song.title || "Profile song"} allow="autoplay; encrypted-media" onLoad={applyVolume} referrerPolicy="strict-origin-when-cross-origin" sandbox="allow-scripts allow-same-origin allow-popups" />;
}

/** The channel's song, playing across its tabs (set by `SongHost` in the channel layout). */
const SongContext = createContext<{ playing: Track | null; play: (song: Track | null) => void } | null>(null);

/**
 * Holds the profile song for one channel, so it keeps playing while a visitor moves between the
 * channel's tabs (Home, Wall, About…). It stops on the watch page and pop-out chat, where the
 * stream has the sound, and when the visitor leaves the channel (the layout is keyed by username).
 */
export function SongHost({ children }: { children: React.ReactNode }) {
  const [playing, setPlaying] = useState<Track | null>(null);
  const watching = /\/(live|chat)(\/|$)/.test(usePathname() ?? "");
  // Adjusting state while rendering: leaving for the stream stops the song, so coming back never restarts it unasked.
  if (watching && playing) setPlaying(null);
  return <SongContext.Provider value={{ playing, play: setPlaying }}>
    {children}
    {playing && !watching && <aside className="song-dock panel" aria-label="Now playing">
      <Frame song={playing} />
      <div className="row between"><small><strong>{playing.title || "Profile song"}</strong>{playing.artist && <> · {playing.artist}</>}</small>
        <button type="button" className="small quiet" onClick={() => setPlaying(null)}>Stop</button></div>
    </aside>}
  </SongContext.Provider>;
}

/** Compact song card. Nothing autoplays on page load: the provider iframe is created only after the
 *  visitor clicks Play (docs/PROFILES.md, "Profile song"). On a channel page it plays in the dock,
 *  which survives tab changes; elsewhere (the editor preview) it plays in place. */
export function SongPlayer({ song, why }: { song: Track; why?: string }) {
  const host = useContext(SongContext);
  const [inline, setInline] = useState(false);
  const title = song.title || "Profile song";
  const playing = host ? host.playing?.media_id === song.media_id : inline;
  if (playing && !host) return <section className="song panel" aria-label="Profile song"><Frame song={song} /></section>;
  return <section className="song panel" aria-label="Profile song">
    <button type="button" className="song-start quiet" aria-pressed={playing} onClick={() => host ? host.play(playing ? null : song) : setInline(true)}>
      {/* eslint-disable-next-line @next/next/no-img-element */}
      {song.thumbnail ? <img src={song.thumbnail} alt="" width={64} height={48} /> : <span className="song-icon" aria-hidden="true"><svg width="20" height="20" viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeLinecap="round"><path d="M4.5 9V2.5l5-1V8" /><circle cx="3.2" cy="9" r="1.3" /><circle cx="8.2" cy="8" r="1.3" /></svg></span>}
      <span><strong>{title}</strong>{song.artist && <small>{song.artist}</small>}{why && <small className="song-why">{why}</small>}
        <small className="song-play">{playing
          ? <><svg aria-hidden="true" width="10" height="10" viewBox="0 0 12 12"><path d="M3 3h6v6H3z" fill="currentColor" /></svg> Stop</>
          : <><svg aria-hidden="true" width="10" height="10" viewBox="0 0 12 12"><path d="M3 2l7 4-7 4z" fill="currentColor" /></svg> Play</>}</small></span>
    </button>
  </section>;
}
