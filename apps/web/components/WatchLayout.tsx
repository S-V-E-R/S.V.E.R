"use client";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";

type Pane = "play" | "chat";
// The viewer's choice, kept for the tab so it holds from stream to stream.
let chosen: Pane | null = null;
const listeners = new Set<() => void>();
function saved(): Pane | null {
  if (chosen) return chosen;
  try { const value = sessionStorage.getItem("watch-pane"); return value === "play" || value === "chat" ? value : null; } catch { return null; }
}
function choose(pane: Pane) {
  chosen = pane;
  try { sessionStorage.setItem("watch-pane", pane); } catch { /* storage blocked: this page only */ }
  listeners.forEach(listener => listener());
}
function subscribe(listener: () => void) { listeners.add(listener); return () => { listeners.delete(listener); }; }
// Chat hidden on wide screens (WatchView), kept for the tab like the pane.
let chatHiddenMemory: boolean | null = null;
function chatHidden(): boolean {
  if (chatHiddenMemory !== null) return chatHiddenMemory;
  try { return sessionStorage.getItem("watch-chat") === "hidden"; } catch { return false; }
}
function setChatHidden(hidden: boolean) {
  chatHiddenMemory = hidden;
  try { sessionStorage.setItem("watch-chat", hidden ? "hidden" : "shown"); } catch { /* storage blocked: this page only */ }
  listeners.forEach(listener => listener());
}
function onFullscreen(listener: () => void) { document.addEventListener("fullscreenchange", listener); return () => document.removeEventListener("fullscreenchange", listener); }
function toNewest() {
  // Hidden chat couldn't follow new messages: open it at the newest.
  requestAnimationFrame(() => { const list = document.querySelector(".watch > .chat .chat-messages"); if (list) list.scrollTop = list.scrollHeight; });
}

/**
 * The watch page's frame. On phones (under 960 px) a Play / Chat switch under the player shows
 * the stream's panels (Plays, CrowdSync, the board) or chat, one at a time, so both are one tap
 * from the player; wider screens show both and no switch (styles/discovery.css).
 * `play`: the channel has a board or Plays, so its panels open first.
 */
export function WatchLayout({ play, children }: { play: boolean; children: React.ReactNode }) {
  const pane = useSyncExternalStore(subscribe, saved, () => null) ?? (play ? "play" : "chat");
  const hidden = useSyncExternalStore(subscribe, chatHidden, () => false);
  const [unread, setUnread] = useState(false);
  useEffect(() => {
    const onMessage = () => { if (pane !== "chat") setUnread(true); };
    window.addEventListener("sver:chat-message", onMessage);
    return () => window.removeEventListener("sver:chat-message", onMessage);
  }, [pane]);
  function show(next: Pane) {
    choose(next);
    if (next !== "chat") return;
    setUnread(false);
    toNewest();
  }
  return <div className="channel watch" data-pane={pane} data-chat={hidden ? "hidden" : undefined}>
    <div className="watch-switch" role="group" aria-label="Show">
      <button type="button" className={pane === "play" ? "small" : "small quiet"} aria-pressed={pane === "play"} onClick={() => show("play")}>Play</button>
      <button type="button" className={pane === "chat" ? "small" : "small quiet"} aria-pressed={pane === "chat"} onClick={() => show("chat")}>Chat{unread && pane !== "chat" && <><span className="nav-dot" aria-hidden="true" /><span className="sr-only"> (new messages)</span></>}</button>
    </div>
    {children}
  </div>;
}

/**
 * Wide screens: Theater puts the stage and chat in full screen (the browser's own full screen,
 * Esc leaves), and Hide chat gives the player the chat's column, in theater or on the page.
 * A row under the stream's details, so it never covers the player (styles/discovery.css).
 */
export function WatchView() {
  const root = useRef<HTMLDivElement>(null);
  const hidden = useSyncExternalStore(subscribe, chatHidden, () => false);
  const theater = useSyncExternalStore(onFullscreen, () => !!root.current && document.fullscreenElement === root.current.closest(".channel.watch"), () => false);
  const canTheater = useSyncExternalStore(onFullscreen, () => document.fullscreenEnabled, () => false);
  // The layout and this row are wide-screen only: a window or tablet going narrow leaves theater.
  useEffect(() => {
    const narrow = window.matchMedia("(max-width: 959px)");
    const leave = () => { if (narrow.matches && document.fullscreenElement === root.current?.closest(".channel.watch")) void document.exitFullscreen(); };
    narrow.addEventListener("change", leave);
    return () => narrow.removeEventListener("change", leave);
  }, []);
  function toggleTheater() {
    if (theater) void document.exitFullscreen();
    else void root.current?.closest(".channel.watch")?.requestFullscreen().catch(() => {});
  }
  return <div ref={root} className="watch-view" role="group" aria-label="View">
    {canTheater && <button type="button" className="small quiet" onClick={toggleTheater} title={theater ? "Leave theater mode (Esc)" : "The stream and chat in full screen"}>{theater ? "Exit theater" : "Theater"}</button>}
    <button type="button" className="small quiet" onClick={() => { setChatHidden(!hidden); if (hidden) toNewest(); }}>{hidden ? "Show chat" : "Hide chat"}</button>
  </div>;
}
