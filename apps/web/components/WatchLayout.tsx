"use client";
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, useSyncExternalStore, type RefObject } from "react";
import { useStored } from "../lib/stored";

type Pane = "play" | "board" | "chat";
// The viewer's choice, kept for the tab so it holds from stream to stream.
let chosen: Pane | null = null;
const listeners = new Set<() => void>();
function saved(): Pane | null {
  if (chosen) return chosen;
  try { const value = sessionStorage.getItem("watch-pane"); return value === "play" || value === "board" || value === "chat" ? value : null; } catch { return null; }
}
function choose(pane: Pane) {
  chosen = pane;
  try { sessionStorage.setItem("watch-pane", pane); } catch { /* storage blocked: this page only */ }
  listeners.forEach(listener => listener());
}
function subscribe(listener: () => void) { listeners.add(listener); return () => { listeners.delete(listener); }; }
// Chat hidden on wide screens, kept for the tab like the pane.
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
  requestAnimationFrame(() => { const list = document.querySelector(".watch-side > .chat .chat-messages"); if (list) list.scrollTop = list.scrollHeight; });
}

// Theater's layout is wide-screen only (styles/discovery.css); narrower windows keep the video's own full screen.
const WIDE = "(min-width: 960px)";
function onWide(listener: () => void) { const media = window.matchMedia(WIDE); media.addEventListener("change", listener); return () => media.removeEventListener("change", listener); }
// The browser's own control bar at the bottom of the video, where a double-click is not on the picture.
// shortcut: browsers don't expose its height, so this is the tallest measured; custom controls would replace it.
const NATIVE_BAR = 72;

type View = {
  canTheater: boolean; theater: boolean; hidden: boolean; toggleTheater: () => void; toggleChat: () => void;
  /** Where the board sits on wide screens; null where there is no choice (a phone, theater, or chat hidden). */
  boardPlace: "side" | "under" | null; moveBoard: () => void;
  /** The board panel says whether the channel has a board now: one can be published or taken down mid-stream. */
  setHasBoard: (has: boolean) => void;
};
/**
 * Theater (the watch page's stage and chat in the browser's full screen; Esc leaves) and Hide chat.
 * Null outside a watch page, and for co-stream tiles, which keep the browser's own full screen.
 */
export const WatchViewContext = createContext<View | null>(null);

/**
 * The watch page's frame. On phones (under 960 px) a Play / Board / Chat switch under the player
 * shows the stream's panels (Plays, polls, rally), the board or chat, one at a time, so each is one
 * tap from the player; wider screens show all of them and no switch (styles/discovery.css). There the
 * board sits over chat in its column, or under the player: the viewer's choice, remembered.
 * `plays` and `board`: what the channel has, so that opens first.
 */
export function WatchLayout({ plays, board, children }: { plays: boolean; board: boolean; children: React.ReactNode }) {
  const [hasBoard, setHas] = useState(board);
  // The page had no board, now or earlier: from then on only a tap opens one, so a board that arrives
  // or comes back never pulls anyone out of chat.
  const [lost, setLost] = useState(!board);
  const setHasBoard = useCallback((has: boolean) => { setHas(has); if (!has) setLost(true); }, []);
  const [boardShown] = useStored("sver:board", "open");
  const picked = useSyncExternalStore(subscribe, saved, () => null);
  // A board the viewer keeps hidden doesn't open first.
  const pane = (picked === "board" && lost ? null : picked) ?? (plays ? "play" : !lost && boardShown !== "hidden" ? "board" : "chat");
  const [place, setPlace] = useStored("sver:board-place", "side");
  const hidden = useSyncExternalStore(subscribe, chatHidden, () => false);
  const root = useRef<HTMLDivElement>(null);
  const wide = useSyncExternalStore(onWide, () => window.matchMedia(WIDE).matches, () => false);
  const fullscreen = useSyncExternalStore(onFullscreen, () => document.fullscreenEnabled, () => false);
  const theater = useSyncExternalStore(onFullscreen, () => !!root.current && document.fullscreenElement === root.current, () => false);
  const toggleTheater = useCallback(() => {
    // Also leaves the video's own full screen (Firefox and Safari still offer it), never theater on top of it.
    if (document.fullscreenElement) void document.exitFullscreen();
    else void root.current?.requestFullscreen().catch(() => {});
  }, []);
  const toggleChat = useCallback(() => { const was = chatHidden(); setChatHidden(!was); if (was) toNewest(); }, []);
  const boardPlace = !wide || hidden || theater ? null : place === "under" ? "under" : "side";
  const view = useMemo(() => ({ canTheater: fullscreen && wide, theater, hidden, toggleTheater, toggleChat, boardPlace, moveBoard: () => setPlace(boardPlace === "side" ? "under" : "side"), setHasBoard }) satisfies View,
    // setPlace only writes to the module's store.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [fullscreen, wide, theater, hidden, toggleTheater, toggleChat, boardPlace, setHasBoard]);
  // A window or tablet going narrow leaves theater.
  useEffect(() => { if (theater && !wide) void document.exitFullscreen(); }, [theater, wide]);
  const [unread, setUnread] = useState(false);
  // Chat can also open by itself, when a board is taken down.
  if (unread && pane === "chat") setUnread(false);
  useEffect(() => {
    const onMessage = () => { if (pane !== "chat") setUnread(true); };
    window.addEventListener("sver:chat-message", onMessage);
    return () => window.removeEventListener("sver:chat-message", onMessage);
  }, [pane]);
  function show(next: Pane) {
    if (next === "board") setLost(false);
    choose(next);
    if (next === "chat") toNewest();
  }
  return <WatchViewContext.Provider value={view}><div ref={root} className="channel watch" data-pane={pane} data-chat={hidden ? "hidden" : undefined} data-board={place === "under" ? "under" : "side"}>
    <div className="watch-switch" role="group" aria-label="Show">
      <button type="button" className={pane === "play" ? "small" : "small quiet"} aria-pressed={pane === "play"} onClick={() => show("play")}>Play</button>
      {hasBoard && <button type="button" className={pane === "board" ? "small" : "small quiet"} aria-pressed={pane === "board"} onClick={() => show("board")}>Board</button>}
      <button type="button" className={pane === "chat" ? "small" : "small quiet"} aria-pressed={pane === "chat"} onClick={() => show("chat")}>Chat{unread && pane !== "chat" && <><span className="nav-dot" aria-hidden="true" /><span className="sr-only"> (new messages)</span></>}</button>
    </div>
    {children}
  </div></WatchViewContext.Provider>;
}

/**
 * Wide screens: Theater and Hide chat in a row under the stream's details, for when no player here
 * holds them (PlayerView): a co-stream, a recording, the mature warning, an offline channel.
 */
export function WatchView() {
  const view = useContext(WatchViewContext);
  // Touch screens lose this row in theater, so focus follows to the player's own button.
  const opened = useRef(false);
  const theater = !!view?.theater;
  useEffect(() => {
    if (theater && opened.current) document.querySelector<HTMLButtonElement>(".player-full")?.focus();
    opened.current = false;
  }, [theater]);
  if (!view) return null;
  return <div className="watch-view" role="group" aria-label="View">
    {view.canTheater && <button type="button" className="small quiet" onClick={() => { opened.current = !view.theater; view.toggleTheater(); }} title={view.theater ? "Leave theater mode (Esc)" : "The stream and chat in full screen"}>{view.theater ? "Exit theater" : "Theater"}</button>}
    <button type="button" className="small quiet" onClick={view.toggleChat}>{view.hidden ? "Show chat" : "Hide chat"}</button>
  </div>;
}

/**
 * The same two controls inside the player, over its bottom-right corner: full screen here means
 * theater, so chat can stay. A double-click on the picture does the same in Chrome and Edge. They
 * show while the pointer moves over the player, after a tap, or with the keyboard on them, and take
 * no clicks while hidden, so a tap never shows and presses a button at once.
 */
export function PlayerView({ video }: { video: RefObject<HTMLVideoElement | null> }) {
  const view = useContext(WatchViewContext);
  const root = useRef<HTMLDivElement>(null);
  const [shown, setShown] = useState(false);
  const toggle = view?.toggleTheater;
  useEffect(() => {
    const player = root.current?.parentElement;
    if (!player || !toggle) return;
    let idle: ReturnType<typeof setTimeout> | undefined;
    const hide = () => { clearTimeout(idle); setShown(false); };
    const show = () => { clearTimeout(idle); setShown(true); idle = setTimeout(hide, 3000); };
    // A finger or pen may have no hover ("leaves" as it lifts), so a tap shows them for a while instead,
    // late enough that a double-tap's second tap can't land on one.
    const move = (event: PointerEvent) => { if (event.pointerType === "mouse") show(); };
    const leave = (event: PointerEvent) => { if (event.pointerType === "mouse") hide(); };
    const tap = () => { clearTimeout(idle); idle = setTimeout(show, 300); };
    // Firefox and Safari open the video's own full screen on a double-click and a page can't stop them,
    // so it is ours only where the page can also hide the browser's button.
    const ours = "controlsList" in HTMLVideoElement.prototype;
    // A double-click counts from where it began: its first click pauses the video, which can put
    // the "Jump to live" button under the second.
    let onPicture = false;
    const click = (event: MouseEvent) => {
      if ((event as PointerEvent).pointerType !== "mouse") tap();
      if (event.detail !== 1) return;
      const bar = (video.current?.getBoundingClientRect().bottom ?? 0) - NATIVE_BAR;
      onPicture = event.target === video.current && event.clientY < bar;
    };
    // Captured before it reaches the browser's controls, some of which would open their own full screen.
    const double = (event: MouseEvent) => {
      if (!ours || !onPicture) return;
      event.preventDefault();
      event.stopPropagation();
      toggle();
    };
    player.addEventListener("pointermove", move);
    player.addEventListener("pointerleave", leave);
    player.addEventListener("click", click, true);
    player.addEventListener("dblclick", double, true);
    return () => {
      clearTimeout(idle);
      player.removeEventListener("pointermove", move);
      player.removeEventListener("pointerleave", leave);
      player.removeEventListener("click", click, true);
      player.removeEventListener("dblclick", double, true);
    };
  }, [video, toggle]);
  if (!view) return null;
  return <div ref={root} className={shown ? "player-view shown" : "player-view"} role="group" aria-label="View">
    <button type="button" className="small quiet" onClick={view.toggleChat}>{view.hidden ? "Show chat" : "Hide chat"}</button>
    <button type="button" className="small quiet player-full" onClick={view.toggleTheater} aria-label={view.theater ? "Exit full screen" : "Full screen"} title={view.theater ? "Exit full screen (Esc)" : "Full screen (theater: chat stays, hide it any time)"}>
      <svg width="20" height="20" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true"><path d={view.theater ? "M7 2v5H2M13 2v5h5M7 18v-5H2M13 18v-5h5" : "M2 7V2h5M18 7V2h-5M2 13v5h5M18 13v5h-5"} /></svg>
    </button>
  </div>;
}
