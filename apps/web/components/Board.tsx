"use client";
import { ArrowIcon, BanIcon, BellIcon, CheckIcon, ClockIcon, CrossIcon, FactionIcon, HeartIcon, LockIcon, MessageIcon, MusicIcon, SearchIcon, ShieldIcon } from "./shell/Icons";
import Link from "next/link";
import { useCallback, useContext, useEffect, useId, useRef, useState } from "react";
import { send, useLoad } from "../lib/client-api";
import { useStored } from "../lib/stored";
import { WatchViewContext } from "./WatchLayout";
import { UsernameInput } from "./UsernameInput";
import { REDUCE_KEY, type BoardEvent } from "./BoardEffects";
import "../styles/boards.css";

export type Control = { id: string; kind: "button" | "label" | "text" | "goal" | "joystick" | "rally"; label: string; cost: number; cooldown_seconds: number; per_stream_limit: number | null; audience: "everyone" | "followers" | "subscribers" | "moderators"; effect: string; target: number | null; width: number; confirm?: boolean; color?: string; icon?: string };
export type BoardDef = { screens: { name: string; controls: Control[] }[] };
type View = { board: BoardDef | null; version: number; disabled: boolean; starting?: boolean; game_control?: boolean; screen?: number | null; live: boolean; overlay: boolean; goals: Record<string, number>; used: Record<string, number>; last_press: Record<string, string>; balance: number | null; signed_in: boolean; can_run: boolean; blocks: string[] | null; state?: Record<string, { label?: string; disabled?: boolean }> };
const AUDIENCE = { everyone: "", followers: "Followers", subscribers: "Subscribers", moderators: "Moderators" };
const STICK: ["up" | "left" | "right" | "down", number, number][] = [["up", 0, -1], ["left", -1, 0], ["right", 1, 0], ["down", 0, 1]];

/** Button styles (the lists are fixed in boards.rs): each colour is one of the site's theme palettes. */
export const BOARD_COLORS: Record<string, { name: string; theme: string }> = { steel: { name: "Steel", theme: "neutral" }, ember: { name: "Ember", theme: "myria" }, violet: { name: "Violet", theme: "aetheron" }, gold: { name: "Gold", theme: "glint" } };
export const BOARD_ICONS: Record<string, { name: string; Icon: (props: { size?: number }) => React.ReactNode }> = {
  heart: { name: "Heart", Icon: HeartIcon }, music: { name: "Music", Icon: MusicIcon }, bell: { name: "Bell", Icon: BellIcon }, shield: { name: "Shield", Icon: ShieldIcon },
  flag: { name: "Flag", Icon: FactionIcon }, clock: { name: "Clock", Icon: ClockIcon }, message: { name: "Message", Icon: MessageIcon }, check: { name: "Check", Icon: CheckIcon },
  cross: { name: "Cross", Icon: CrossIcon }, ban: { name: "No entry", Icon: BanIcon }, lock: { name: "Lock", Icon: LockIcon }, search: { name: "Search", Icon: SearchIcon },
};
/** A styled button's colour: it wears that theme's tokens, so it is beveled like every button. */
const tone = (c: Control) => (c.color && BOARD_COLORS[c.color] ? { "data-theme": BOARD_COLORS[c.color].theme } : {});
function Mark({ c }: { c: Control }) {
  const Icon = c.icon ? BOARD_ICONS[c.icon]?.Icon : undefined;
  return Icon ? <Icon size={14} /> : null;
}

const price = (c: Control) => (c.cost ? `${c.cost.toLocaleString("en-US")} Engagement Valor` : "Free") + (AUDIENCE[c.audience] ? ` · ${AUDIENCE[c.audience]}` : "");
/** In a narrow panel's two columns, a wide control or anything but a button takes the whole row (boards.css), as in the app. */
const wide = (c: Control) => c.kind !== "button" || c.width >= 2 || undefined;

/** One control as viewers see it, with nothing to press: the catalog's and the builder's previews. */
export function ControlFace({ c, span }: { c: Control; span?: boolean }) {
  const style = span ? { gridColumn: `span ${c.width || 1}` } : undefined;
  if (c.kind === "label") return <p className="board-label" data-wide={wide(c)} style={style}>{c.label}</p>;
  if (c.kind === "goal") return <div className="board-goal" data-wide={wide(c)} style={style}><span>{c.label} · 0 / {c.target?.toLocaleString("en-US")}</span><progress max={c.target ?? 1} value={0} aria-label={c.label} /><small className="muted">{price(c)}</small></div>;
  const styled = c.kind === "button" || c.kind === "text";
  return <button type="button" className="board-face" data-wide={wide(c)} style={style} disabled {...(styled ? tone(c) : {})}>{styled && <Mark c={c} />}{c.label}<small>{c.kind === "joystick" ? "Joystick" : c.kind === "text" ? `Text · ${price(c)}` : price(c)}</small></button>;
}
/** A board drawn as viewers see it, with nothing to press: the catalog's preview of a listing's board. */
export function BoardPreview({ board }: { board: BoardDef }) {
  return <>{board.screens.map((s, i) => <div key={s.name + i}>
    {board.screens.length > 1 && <h3>{s.name}</h3>}
    <div className="board-grid">{s.controls.map(c => <ControlFace key={c.id} c={c} span />)}</div>
  </div>)}</>;
}

/**
 * A channel's CrowdSync board, over chat or under the player (docs/CROWDSYNC.md "Viewer panel"). It
 * starts open; hiding it is remembered, and a hidden board loads nothing. It shares the chat socket
 * for updates (via Chat's "sver:board" events), so a board published while someone watches appears.
 * `published`: the channel had a board when the page loaded.
 */
export function Board({ username, published }: { username: string; published: boolean }) {
  const path = `/api/channels/${encodeURIComponent(username)}/board`;
  const heading = useId();
  const layout = useContext(WatchViewContext);
  const [shown, setShown] = useStored("sver:board", "open", "");
  const open = shown !== "hidden";
  const [calmed, setCalmed] = useStored(REDUCE_KEY, "0");
  const [view, setView] = useState<View | null>(null);
  const [screen, setScreen] = useState(0);
  const [texts, setTexts] = useState<Record<string, string>>({});
  const [note, setNote] = useState("");
  const [failed, setFailed] = useState("");
  const [busy, setBusy] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  // The control pressed last, counted so the same one can ripple again.
  const [ripple, setRipple] = useState({ id: "", n: 0 });
  const [blockName, setBlockName] = useState("");
  const lastMove = useRef(0);
  // "Game confirms" presses waiting on the game: press ID → control label.
  const held = useRef(new Map<string, string>());
  // Presses the server never answered (the connection dropped): control ID and text → press ID.
  const unsure = useRef(new Map<string, string>());
  const load = useCallback(async () => {
    const r = await send<View>("GET", path);
    if (r.ok) { setView(r.data); setFailed(""); } else setFailed(r.error);
  }, [path]);
  const has = view ? !!view.board : published;
  // Nothing loads until the browser says whether this viewer keeps the board hidden.
  const active = open && shown !== "" && has;
  // The panel stays open for whole streams, so it re-reads what no event announces: the balance
  // earned by watching, and the stream starting or ending.
  useLoad(useCallback(async () => { if (active) await load(); }, [active, load]));
  useEffect(() => {
    if (!active) return;
    const refresh = setInterval(() => { if (!document.hidden) void load(); }, 60000);
    const tick = setInterval(() => setNow(Date.now()), 1000);
    return () => { clearInterval(refresh); clearInterval(tick); };
  }, [active, load]);
  const report = layout?.setHasBoard;
  useEffect(() => { report?.(has); }, [report, has]);
  useEffect(() => {
    let soon: ReturnType<typeof setTimeout> | undefined;
    const on = (event: Event) => {
      const { channel, event: e } = (event as CustomEvent<{ channel: string; event: BoardEvent }>).detail;
      if (channel !== username.toLowerCase()) return;
      // Every open page hears this at once, so the reloads spread over three seconds (as chat's do).
      if (e.type === "board") soon ??= setTimeout(() => { soon = undefined; void load(); }, Math.random() * 3000);
      // A connected game changed labels, availability or goal progress.
      else if ((e as { type: string }).type === "board_state") {
        const update = e as unknown as { state: View["state"]; goals: Record<string, number> };
        setView(v => v && { ...v, state: update.state, goals: update.goals });
      }
      // S.V.E.R Desktop turned game control on or off.
      else if ((e as { type: string }).type === "game_control") {
        const { on } = e as unknown as { on: boolean };
        setView(v => v && { ...v, game_control: on });
      }
      else if ((e as { type: string }).type === "board_result") {
        const result = e as unknown as { id: string; outcome: "captured" | "released" };
        const label = held.current.get(result.id);
        if (label === undefined) return;
        held.current.delete(result.id);
        setNote(result.outcome === "captured" ? `${label}: the game took it.` : `${label}: the game didn't take it, so it cost you nothing.`);
        if (result.outcome === "released") void load();
      }
      else if (e.type === "board_effect" && e.goal && e.control) {
        const id = e.control, progress = e.goal.progress;
        setView(v => v && { ...v, goals: { ...v.goals, [id]: progress } });
      }
    };
    window.addEventListener("sver:board", on);
    return () => { clearTimeout(soon); window.removeEventListener("sver:board", on); };
  }, [username, load]);

  async function press(control: Control, extra: Record<string, unknown> = {}) {
    if (!view) return;
    // Joystick moves are free and constant: they don't lock the other controls or clear their notes.
    if (control.kind === "joystick") {
      const r = await send("POST", `${path}/press`, { id: crypto.randomUUID(), version: view.version, control: control.id, ...extra });
      if (!r.ok) { setNote(r.error); if (r.status === 409) void load(); }
      return;
    }
    setBusy(true); setNote("");
    if (calmed !== "1") setRipple(r => ({ id: control.id, n: r.n + 1 }));
    // A press that got no answer may have been charged: pressing again sends the same ID, so it's charged once.
    const key = `${control.id}
${String(extra.text ?? "")}`;
    const id = unsure.current.get(key) ?? crypto.randomUUID();
    if (control.confirm) held.current.set(id, control.label);
    const r = await send<{ balance?: number; held?: boolean; repeat?: boolean }>("POST", `${path}/press`, { id, version: view.version, control: control.id, ...extra });
    setBusy(false);
    if (!r.ok && r.status === 0) unsure.current.set(key, id); else unsure.current.delete(key);
    if (!r.ok) {
      if (r.status !== 0) held.current.delete(id);
      setNote(r.error);
      if (r.status === 409) void load();
      return;
    }
    // Still waiting (a quick game may have answered already). If no answer arrives, the press is
    // released after a minute: reload then, so the refund shows.
    if (r.data.held && held.current.has(id)) {
      setNote(`${control.label}: waiting for the game…`);
      setTimeout(() => {
        if (!held.current.delete(id)) return;
        setNote(`${control.label}: the game didn't answer, so it cost you nothing.`);
        void load();
      }, 65000);
    }
    // The first try had gone through after all: the reply has no balance, so reload it.
    if (r.data.repeat) void load();
    setView(v => v && { ...v, balance: r.data.balance ?? v.balance, last_press: { ...v.last_press, [control.id]: new Date().toISOString() }, used: { ...v.used, [control.id]: (v.used[control.id] ?? 0) + 1 } });
    if (control.kind === "text") setTexts(t => ({ ...t, [control.id]: "" }));
  }
  function move(control: Control, x: number, y: number, at: number) {
    // The server allows 10 moves a second; stay under it (`at` is the click's timestamp).
    if (at - lastMove.current < 120) return;
    lastMove.current = at;
    void press(control, { x, y });
  }
  async function run(method: string, url: string, body?: unknown) {
    setNote("");
    const r = await send(method, url, body);
    if (r.ok) { setBlockName(""); await load(); } else setNote(r.error);
  }

  const board = view?.board;
  // A game may put the viewer in a group that sees one screen.
  const grouped = view?.screen ?? null;
  const current = board?.screens[Math.min(grouped ?? screen, board.screens.length - 1)];
  const canPress = !!view && view.signed_in && view.live && !view.disabled && !view.starting && view.balance !== null;
  /** Milliseconds until this viewer can press it again. */
  function cooling(c: Control) {
    const last = view?.last_press[c.id];
    return last && c.cooldown_seconds ? Math.max(0, Date.parse(last) + c.cooldown_seconds * 1000 - now) : 0;
  }
  function blocker(c: Control): string | null {
    if (!view) return "";
    const left = cooling(c);
    if (left) return `${Math.ceil(left / 1000)}s`;
    if (view.state?.[c.id]?.disabled) return "Unavailable";
    if (c.per_stream_limit && (view.used[c.id] ?? 0) >= c.per_stream_limit) return "Limit reached";
    if (c.target && (view.goals[c.id] ?? 0) >= c.target) return "Complete";
    if (view.balance !== null && view.balance < c.cost) return "Not enough";
    return null;
  }
  /** A press button's ripple and, while it cools down, a ring that empties. */
  const marks = (c: Control) => {
    const left = cooling(c);
    return <>
      {ripple.id === c.id && <span key={ripple.n} className="board-ripple" aria-hidden="true" onAnimationEnd={() => setRipple(r => ({ ...r, id: "" }))} />}
      {left > 0 && <svg className="board-ring" width="18" height="18" viewBox="0 0 18 18" aria-hidden="true"><circle cx="9" cy="9" r="7" pathLength={1} strokeDasharray="1" strokeDashoffset={1 - Math.min(1, left / (c.cooldown_seconds * 1000))} /></svg>}
    </>;
  };

  if (!has) return null;
  return <section className="board-panel panel" aria-labelledby={heading}>
    <div className="board-head">
      <h2 id={heading}>Board</h2>
      {layout?.boardPlace && <button type="button" className="link-button" onClick={layout.moveBoard}>{layout.boardPlace === "side" ? "Move under the player" : "Move above chat"}</button>}
      <button type="button" className="link-button" aria-expanded={open} onClick={() => setShown(open ? "hidden" : "open")}>{open ? "Hide" : "Show"}<span className="sr-only"> the board</span></button>
    </div>
    {!open ? null : !view || !board ? <p className="loading">{failed || "Loading…"}</p> : <>
      {view.balance != null && <p className="board-balance"><strong>{view.balance.toLocaleString("en-US")}</strong> Engagement Valor <span className="muted">· earned by watching</span></p>}
      {!canPress && <p className="small-text">{view.disabled ? "The board is paused." : view.starting ? "Starting… the game isn't listening yet." : !view.live ? "The board works while the stream is live." : !view.signed_in ? <><Link href="/login">Sign in</Link> and watch to use the board.</> : "This is your board. Try it in Creator Studio's test mode."}</p>}
      {/* Always in the page: a screen reader announces text added to a status, not a status that arrives with its text. */}
      <div role="status">{view.game_control && view.live && !view.disabled && !view.starting && <p className="small-text">Game control is on: some buttons press keys in the streamer&apos;s game.</p>}</div>
      {grouped !== null && current && <p className="small-text">Your group: <strong>{current.name}</strong></p>}
      {grouped === null && board.screens.length > 1 && <div className="board-screens" role="tablist">{board.screens.map((s, i) => <button key={s.name + i} type="button" role="tab" aria-selected={i === screen} className={i === screen ? "small" : "small quiet"} onClick={() => setScreen(i)}>{s.name}</button>)}</div>}
      {current && <div className="board-grid">{current.controls.map(base => ({ ...base, label: view.state?.[base.id]?.label ?? base.label })).map(c => {
        const span = { gridColumn: `span ${c.width}` };
        const why = blocker(c);
        const off = !canPress || busy || !!why;
        if (c.kind === "label") return <p key={c.id} className="board-label" data-wide={wide(c)} style={span}>{c.label}</p>;
        if (c.kind === "joystick") return <div key={c.id} data-wide={wide(c)} style={span}><span className="small">{c.label}</span><div className="board-stick" role="group" aria-label={c.label}>{STICK.map(([arrow, x, y]) => <button key={arrow} type="button" className="small quiet" disabled={!canPress} aria-label={`${c.label} ${arrow}`} onClick={e => move(c, x, y, e.timeStamp)}><ArrowIcon dir={arrow} /></button>)}</div></div>;
        if (c.kind === "text") return <form key={c.id} data-wide={wide(c)} style={span} onSubmit={e => { e.preventDefault(); void press(c, { text: texts[c.id] ?? "" }); }}>
          <label className="field"><span>{c.label} <small className="muted">{price(c)}</small></span><input value={texts[c.id] ?? ""} maxLength={200} disabled={!canPress} onChange={e => setTexts(t => ({ ...t, [c.id]: e.target.value }))} /></label>
          <button className="small" disabled={off || !(texts[c.id] ?? "").trim()} {...tone(c)}>{marks(c)}<Mark c={c} />{why ?? "Send"}</button>
        </form>;
        if (c.kind === "goal") return <div key={c.id} className="board-goal" data-wide={wide(c)} style={span}>
          <span>{c.label} · {(view.goals[c.id] ?? 0).toLocaleString()} / {c.target?.toLocaleString()}</span>
          <progress max={c.target ?? 1} value={view.goals[c.id] ?? 0} aria-label={c.label} />
          <button type="button" className="small" disabled={off} onClick={() => press(c)}>{marks(c)}{why ?? `Add (${price(c)})`}</button>
        </div>;
        return <button key={c.id} type="button" data-wide={wide(c)} style={span} disabled={off} onClick={() => press(c)} {...(c.kind === "button" ? tone(c) : {})}>{marks(c)}{c.kind === "button" && <Mark c={c} />}{c.label}<small>{why ?? price(c)}</small></button>;
      })}</div>}
      <label className="checkbox"><input type="checkbox" checked={calmed === "1"} onChange={e => setCalmed(e.target.checked ? "1" : "0")} /> Reduce effects</label>
      {view.can_run && <div className="board-run">
        <button type="button" className="small quiet" onClick={() => run("PUT", `${path}/disabled`, { disabled: !view.disabled })}>{view.disabled ? "Resume the board" : "Pause all effects (panic)"}</button>
        <form className="row" onSubmit={e => { e.preventDefault(); if (blockName.trim()) void run("PUT", `${path}/blocks/${encodeURIComponent(blockName.trim())}`); }}>
          <UsernameInput label="Block from the board" name="block" value={blockName} onChange={setBlockName} />
          <button className="small quiet">Block</button>
        </form>
        {!!view.blocks?.length && <ul className="list">{view.blocks.map(name => <li key={name}>{name} <button type="button" className="link-button" onClick={() => run("DELETE", `${path}/blocks/${encodeURIComponent(name)}`)}>Unblock</button></li>)}</ul>}
      </div>}
      {note && <p role="status" className="form-message">{note}</p>}
    </>}
  </section>;
}
