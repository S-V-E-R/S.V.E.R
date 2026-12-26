"use client";
import { useCallback, useRef, useState } from "react";

/** The browser's own signal that the tab is being left (Chrome and Edge); TypeScript doesn't list it yet. */
const ENTER_PIP = "enterpictureinpicture" as MediaSessionAction;

function onLeavingTab(handler: MediaSessionActionHandler | null) {
  try { navigator.mediaSession.setActionHandler(ENTER_PIP, handler); } catch { /* this browser has no automatic picture-in-picture */ }
}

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
    // The top bar hides 88px where it stays put; on narrow screens the watch page's scrolls away.
    // ponytail: read once, so resizing across that width docks a little early or late until the page reloads; watch resizes if that matters.
    const bar = document.querySelector(".topbar");
    const cover = bar && getComputedStyle(bar).position === "sticky" ? 88 : 0;
    // Only a playing stream follows. Pausing it in the corner keeps it there, so it can be resumed.
    // The slot's first video is the stream or its recording; an ad's comes after it.
    const dock = () => {
      const video = node.querySelector("video");
      // The exact height: offsetHeight rounds, and half a pixel moves the page.
      if (away && video && !video.paused && !document.fullscreenElement) setPast(was => was ?? { height: node.getBoundingClientRect().height, closed: false });
    };
    const observer = new IntersectionObserver(entries => {
      const entry = entries[entries.length - 1]!;
      // It comes back a little later than it leaves: browser zoom can round the kept height, and one shared line would let that flicker.
      away = entry.intersectionRatio < (away ? 0.3 : 0.25) && entry.boundingClientRect.top < cover;
      if (away) dock(); else setPast(null);
      // Below the screen counts as in view, so a jump straight past the player is seen.
    }, { threshold: [0.25, 0.3], rootMargin: `-${cover}px 0px 99999px 0px` });
    observer.observe(node);
    node.addEventListener("playing", dock, true); // Media events don't bubble.
    // Set and cleared with the slot, not in an effect: React clears every old ref before it sets a new
    // one, so a player taking over from another (a host going live) is never cleared by it.
    onLeavingTab(() => { void node.querySelector("video")?.requestPictureInPicture().catch(() => {}); });
    return () => { slot.current = null; observer.disconnect(); node.removeEventListener("playing", dock, true); onLeavingTab(null); };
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
