"use client";
import { useCallback, useEffect, useRef, useState } from "react";

/** The browser's own signal that the tab is being left (Chrome and Edge); TypeScript doesn't list it yet. */
const ENTER_PIP = "enterpictureinpicture" as MediaSessionAction;

/**
 * Keeps a playing stream in sight (docs/DESIGN.md "Mini player"). Scrolled past, the player shrinks
 * into the corner (`.mini`) while its slot keeps its height, so the page never jumps and the video
 * element never moves in the document, which would restart it. When the tab is left, browsers with
 * automatic picture-in-picture float the video over other windows and put it back on return.
 * `enabled`: false for the muted tiles of a co-stream, so only the one being heard follows.
 */
export function useMiniPlayer(enabled: boolean) {
  const slot = useRef<HTMLDivElement | null>(null);
  // Set while the viewer is past the player: the height its slot keeps, and whether they closed the mini.
  const [past, setPast] = useState<{ height: number; closed: boolean } | null>(null);
  const ref = useCallback((node: HTMLDivElement | null) => {
    slot.current = node;
    if (!node || !enabled) return;
    let away = false;
    // Only a playing stream follows. Pausing it in the corner keeps it there, so it can be resumed.
    // The slot's first video is the stream or its recording; an ad's comes after it.
    const dock = () => {
      const video = node.querySelector("video");
      if (away && video && !video.paused && !document.fullscreenElement) setPast(was => was ?? { height: node.offsetHeight, closed: false });
    };
    const observer = new IntersectionObserver(entries => {
      const entry = entries[entries.length - 1]!;
      away = entry.intersectionRatio < 0.25 && entry.boundingClientRect.top < 0;
      if (away) dock(); else setPast(null);
    }, { threshold: 0.25, rootMargin: "-88px 0px 0px 0px" }); // The sticky top bar covers 88px.
    observer.observe(node);
    node.addEventListener("playing", dock, true); // Media events don't bubble.
    return () => { slot.current = null; observer.disconnect(); node.removeEventListener("playing", dock, true); };
  }, [enabled]);
  useEffect(() => {
    if (!enabled || !("mediaSession" in navigator)) return;
    const set = (handler: MediaSessionActionHandler | null) => {
      try { navigator.mediaSession.setActionHandler(ENTER_PIP, handler); } catch { /* this browser has no automatic picture-in-picture */ }
    };
    set(() => { void slot.current?.querySelector("video")?.requestPictureInPicture().catch(() => {}); });
    return () => set(null);
  }, [enabled]);
  const focus = () => slot.current?.querySelector("video")?.focus({ preventScroll: true });
  return {
    ref,
    mini: enabled && !!past && !past.closed,
    height: enabled ? past?.height : undefined,
    back: () => { slot.current?.scrollIntoView({ block: "center" }); focus(); },
    close: () => { setPast(was => was && { ...was, closed: true }); focus(); },
  };
}

/** The bar on top of the mini player, outside the picture so it covers nothing. */
export function MiniBar({ back, close }: { back: () => void; close: () => void }) {
  return <div className="mini-bar" role="group" aria-label="Mini player">
    <button type="button" className="small quiet" onClick={back}>Back to stream</button>
    <button type="button" className="small quiet" aria-label="Close mini player" title="Close (the sound keeps playing)" onClick={close}>×</button>
  </div>;
}
