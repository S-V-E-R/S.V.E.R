"use client";
import { StatusMark } from "../../../components/shell/Icons";
import Link from "next/link";
import { FormEvent, useCallback, useEffect, useState } from "react";
import { BoardPreview, type BoardDef, type Control } from "../../../components/Board";
import { BoardBuilder } from "../../../components/BoardBuilder";
import { EffectStage, useShown, type BoardEvent } from "../../../components/BoardEffects";
import { CopyButton } from "../../../components/CopyButton";
import { Section, Status, type SaveState } from "../../../components/Form";
import { type History, push, redo, settle, start, undo } from "../../../lib/board-builder";
import { send, useLoad } from "../../../lib/client-api";

type Mine = {
  username: string; draft: BoardDef; published: BoardDef | null; version: number; published_at: string | null;
  disabled: boolean; moderators_run: boolean; overlay: { set: boolean; connected: boolean }; webhook_url: string | null;
  input_cap: number | null; typical_balance: number | null;
  /** The connection whose game set the live board, if one did. */
  set_by: string | null;
  library: { id: string; name: string; updated_at: string; from_game: boolean; from_catalog?: boolean }[]; library_max: number;
  /** After a load or import: controls whose effect was replaced with "none". */
  changed?: string[];
  checklist: { label: string; ok: boolean; required: boolean }[]; templates: { name: string; board: BoardDef }[];
  effects: string[]; custom_effects: { value: string; name: string }[]; kinds: Control["kind"][]; colors: string[]; icons: string[]; audiences: Control["audience"][]; webhook_secret?: string | null;
};
const TABS = [["build", "Build"], ["publish", "Test and publish"], ["skills", "Skills"], ["overlay", "Overlay"], ["advanced", "Advanced"]] as const;
type Tab = (typeof TABS)[number][0];
/** What a server reply does to the draft: leave it, take it as the saved copy, or take it as a new undoable step. */
type Take = "keep" | "settle" | "push";

/** Creator Studio → Board: build, test and publish the channel's CrowdSync board (docs/CROWDSYNC.md "Boards"). */
export default function StudioBoard() {
  const [mine, setMine] = useState<Mine | null>(null);
  const [history, setHistory] = useState<History<BoardDef> | null>(null);
  /** The draft as the server has it; the board is dirty when the present differs. */
  const [saved, setSaved] = useState<BoardDef | null>(null);
  const [tab, setTab] = useState<Tab>("build");
  const [screen, setScreen] = useState(0);
  const [busy, setBusy] = useState(false);
  const [state, setState] = useState<SaveState>({});
  const [webhook, setWebhook] = useState("");
  const [cap, setCap] = useState("");
  const [secret, setSecret] = useState<string | null>(null);
  const [overlayUrl, setOverlayUrl] = useState<string | null>(null);
  const [shown, add] = useShown();
  const [saveAs, setSaveAs] = useState("");
  const [libraryState, setLibraryState] = useState<SaveState>({});
  const [starterState, setStarterState] = useState<SaveState>({});
  const [connectionsKey, setConnectionsKey] = useState(0);
  const accept = useCallback((data: Mine, take: Take = "settle") => {
    setMine(data);
    if (take !== "keep") {
      setSaved(data.draft);
      setHistory(h => (!h ? start(data.draft) : take === "push" ? push(h, data.draft) : settle(h, data.draft)));
    }
    setWebhook(data.webhook_url ?? "");
    setCap(data.input_cap?.toString() ?? "");
  }, []);
  const load = useCallback(async () => {
    const r = await send<Mine>("GET", "/api/me/board");
    if (r.ok) accept(r.data); else setState({ error: r.error });
  }, [accept]);
  useLoad(load);
  // Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y on the Build tab, outside fields (they keep their own undo).
  useEffect(() => {
    if (tab !== "build") return;
    function onKey(e: KeyboardEvent) {
      const k = e.key.toLowerCase();
      if (!(e.ctrlKey || e.metaKey) || (k !== "z" && k !== "y") || (e.target instanceof Element && e.target.closest("input,textarea,select,[contenteditable]"))) return;
      e.preventDefault();
      setHistory(h => h && (k === "y" || e.shiftKey ? redo(h) : undo(h)));
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [tab]);
  if (!mine || !history) return state.error ? <p role="alert" className="form-message error">{state.error}</p> : <p className="loading">Loading…</p>;

  const board = history.present;
  const dirty = board !== saved;
  const current = board.screens[Math.min(screen, board.screens.length - 1)];
  const taken = new Set(board.screens.flatMap(s => s.controls.map(c => c.id)));
  function edit(next: BoardDef, key?: string) { setHistory(h => push(h!, next, key)); setState({}); }
  function editScreen(change: Partial<BoardDef["screens"][number]>, key?: string) {
    edit({ screens: board.screens.map((s, i) => (i === screen ? { ...s, ...change } : s)) }, key);
  }
  async function act(method: string, path: string, body?: unknown, done?: string, keepDraft = false) {
    setBusy(true); setState({}); setStarterState({});
    const r = await send<Mine>(method, path, body);
    setBusy(false);
    if (!r.ok) { setState({ error: r.error }); return null; }
    accept(r.data, keepDraft ? "keep" : "settle");
    if (done) setState({ saved: done });
    return r.data;
  }
  async function test(control: Control) {
    const r = await send<{ effect: BoardEvent }>("POST", "/api/me/board/test", { control: control.id });
    if (r.ok) add(r.data.effect); else setState({ error: r.error });
  }
  /** Library and file actions report under the library, not under the builder. */
  async function library(method: string, path: string, body: unknown, done: string, keepDraft: boolean) {
    setBusy(true); setLibraryState({});
    const r = await send<Mine>(method, path, body);
    setBusy(false);
    if (!r.ok) { setLibraryState({ error: r.error }); return; }
    accept(r.data, keepDraft ? "keep" : "push");
    if (!keepDraft) setScreen(0);
    setLibraryState({ saved: r.data.changed?.length ? `${done} These controls used Skills that aren't yours, so they now play no effect: ${r.data.changed.join(", ")}.` : done });
  }
  const replaceDraft = (name: string) => !dirty || window.confirm(`Load "${name}" into the draft? Your unsaved changes will be lost.`);
  function exportFile() {
    const name = saveAs.trim() || `${mine!.username} board`;
    const url = URL.createObjectURL(new Blob([JSON.stringify({ sver_board: 1, name, board }, null, 2)], { type: "application/json" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = `${name.replace(/[^\w -]+/g, "").trim() || "board"}.sverboard.json`;
    link.click();
    URL.revokeObjectURL(url);
  }
  async function importFile(file: File) {
    let parsed: unknown;
    try { parsed = JSON.parse(await file.text()); } catch { setLibraryState({ error: "That isn't a S.V.E.R board file." }); return; }
    if (replaceDraft(file.name)) await library("POST", "/api/me/board/import", parsed, "Imported into the draft. Check it, then publish.", false);
  }
  // The API lists the starter board first (boards.rs `templates`).
  const starter = mine.templates[0].board;
  async function switchOn() {
    if (board.screens.some(s => s.controls.length) && !window.confirm("The starter board replaces the draft you're building. Switch it on?")) return;
    setBusy(true); setState({}); setStarterState({});
    let r = await send<Mine>("PUT", "/api/me/board/draft", { board: starter });
    if (r.ok) { accept(r.data, "push"); setScreen(0); r = await send<Mine>("POST", "/api/me/board/publish"); }
    setBusy(false);
    if (r.ok) accept(r.data, "settle");
    setStarterState(!r.ok ? { error: r.error } : { saved: r.data.disabled ? "Your board is on your channel, and paused. Resume it under Test and publish." : "Your board is on your channel." });
  }
  const required = mine.checklist.filter(c => c.required && !c.ok);
  const live = `/api/channels/${encodeURIComponent(mine.username)}/board`;
  const testable = board.screens.flatMap(s => s.controls).filter(c => c.kind !== "label" && c.kind !== "joystick");
  const panel = (id: Tab) => ({ role: "tabpanel", id: `board-panel-${id}`, "aria-labelledby": `board-tab-${id}`, hidden: tab !== id });

  return <><h1>Board</h1>
    <p className="intro">Viewers use your board beside the stream. Presses spend your channel&apos;s Engagement Valor (or are free) and play effects on stream. <Link href={`/${mine.username}/live`}>See it on your channel</Link>.</p>
    {mine.set_by && <p role="status" className="form-message">Your board is set by <strong>{mine.set_by}</strong>. Your own board comes back when it disconnects. <button type="button" className="small" disabled={busy} onClick={async () => { await act("POST", "/api/me/board/take-back", undefined, "Your board is back, and that connection may no longer set it.", dirty); setConnectionsKey(k => k + 1); }}>Take it back</button></p>}
    {!mine.published && <Section title="Start with a ready-made board" intro="One click puts this on your channel. Two buttons are free; the rest cost a little Engagement Valor, which viewers earn here by watching, chatting and following. You can change it or take it down any time.">
      <BoardPreview board={starter} />
      <button type="button" disabled={busy} onClick={() => void switchOn()}>Switch it on</button>
    </Section>}
    <Status state={starterState} />
    <div className="board-screens studio-tabs" role="tablist" aria-label="Board settings">{TABS.map(([id, name]) => <button key={id} type="button" role="tab" id={`board-tab-${id}`} aria-controls={`board-panel-${id}`} aria-selected={tab === id} className={tab === id ? "small" : "small quiet"} onClick={() => { setTab(id); setState({}); }}>{name}</button>)}</div>

    <div {...panel("build")}>
      <Section title="Build" intro="Edits change only the draft. Viewers keep the published board until you publish again.">
        <div className="row wrap">
          <label className="field narrow"><span>Start from a template</span><select value="" onChange={e => { const t = mine.templates.find(x => x.name === e.target.value); if (t && window.confirm(`Replace the draft with "${t.name}"?`)) { edit(t.board); setScreen(0); } }}><option value="">Choose…</option>{mine.templates.map(t => <option key={t.name}>{t.name}</option>)}</select></label>
        </div>
        <div className="board-screens" role="tablist" aria-label="Screens">{board.screens.map((s, i) => <button key={i} type="button" role="tab" aria-selected={i === screen} className={i === screen ? "small" : "small quiet"} onClick={() => setScreen(i)}>{s.name || "Untitled"}</button>)}
          {board.screens.length < 4 && <button type="button" className="small quiet" onClick={() => { edit({ screens: [...board.screens, { name: `Screen ${board.screens.length + 1}`, controls: [] }] }); setScreen(board.screens.length); }}>+ Screen</button>}
        </div>
        <div className="row wrap">
          <label className="field narrow"><span>Screen name</span><input value={current.name} maxLength={30} onChange={e => editScreen({ name: e.target.value }, `screen:${screen}:name`)} /></label>
          {board.screens.length > 1 && <button type="button" className="small quiet" onClick={() => { edit({ screens: board.screens.filter((_, i) => i !== screen) }); setScreen(0); }}>Remove screen</button>}
        </div>
        <BoardBuilder key={screen} controls={current.controls} taken={taken} options={mine} saved={!dirty}
          onChange={(controls, key) => editScreen({ controls }, key)} onTest={c => { setTab("publish"); void test(c); }} />
        <div className="row wrap">
          <button type="button" disabled={busy || !dirty} onClick={() => act("PUT", "/api/me/board/draft", { board }, "Draft saved. Test it, then publish.")}>Save draft</button>
          <button type="button" className="quiet" disabled={!history.past.length} onClick={() => setHistory(h => h && undo(h))} title="Ctrl+Z">Undo</button>
          <button type="button" className="quiet" disabled={!history.future.length} onClick={() => setHistory(h => h && redo(h))} title="Ctrl+Shift+Z">Redo</button>
          {dirty && <span className="muted">Unsaved changes</span>}
        </div>
        <Status state={state} />
      </Section>
      <Section title="Library and files" intro={`Keep up to ${mine.library_max} boards beside your draft, and share a board as a file. Nothing here is live: load a board into the draft, then publish it.`}>
        <p><Link href="/crowdsync">How CrowdSync works, and any games and boards other people have shared</Link></p>
        {mine.library.length > 0 && <ul className="list">{mine.library.map(b => <li key={b.id}>
          <span><strong>{b.name}</strong> · {b.from_game ? "from a game · " : b.from_catalog ? "from the catalog · " : ""}saved {new Date(b.updated_at).toLocaleDateString()}</span>
          <span className="row wrap">
            <button type="button" className="small quiet" disabled={busy} onClick={() => { if (replaceDraft(b.name)) void library("POST", `/api/me/board/library/${b.id}/load`, undefined, `"${b.name}" is now your draft.`, false); }}>Load into draft</button>
            <button type="button" className="small quiet danger-text" disabled={busy} onClick={() => { if (window.confirm(`Delete "${b.name}" from your library?`)) void library("DELETE", `/api/me/board/library/${b.id}`, undefined, "Deleted.", true); }}>Delete</button>
          </span>
        </li>)}</ul>}
        <form className="row wrap" onSubmit={e => { e.preventDefault(); void library("POST", "/api/me/board/library", { name: saveAs, board }, "Saved to your library.", true); }}>
          <label className="field narrow"><span>Name</span><input value={saveAs} maxLength={40} required onChange={e => setSaveAs(e.target.value)} /></label>
          <button className="small" disabled={busy}>Save draft to library</button>
        </form>
        <div className="row wrap">
          <button type="button" className="small quiet" onClick={exportFile}>Export</button>
          <label className="field narrow"><span>Import a board file (.sverboard.json)</span><input type="file" accept=".json,application/json" onChange={e => { const file = e.currentTarget.files?.[0]; e.currentTarget.value = ""; if (file) void importFile(file); }} /></label>
        </div>
        <Status state={libraryState} />
      </Section>
    </div>

    <div {...panel("publish")}>
      <Section title="Test mode" intro="Test plays a control's effect here and in your OBS overlay. Nothing is charged or recorded, and viewers see nothing.">
        <div className="board-preview"><EffectStage events={shown} calm={false} /></div>
        {dirty ? <p className="muted">Save the draft on the Build tab to test it.</p>
          : <div className="row wrap">{testable.map(c => <button key={c.id} type="button" className="small quiet" onClick={() => void test(c)}>Test {c.label}</button>)}</div>}
      </Section>
      <Section title="Publish" intro={mine.published_at ? `Version ${mine.version} has been live since ${new Date(mine.published_at).toLocaleString()}. Publishing starts goals over.` : "Your board isn't published yet."}>
        <ul className="list">{mine.checklist.map(c => <li key={c.label}><StatusMark ok={c.ok} optional={!c.required} />{c.label}</li>)}</ul>
        <div className="row wrap">
          <button type="button" disabled={busy || dirty || required.length > 0} title={dirty ? "Save the draft first" : undefined} onClick={() => act("POST", "/api/me/board/publish", undefined, "Published.")}>Publish</button>
          {(mine.published || mine.disabled) && <button type="button" className="quiet" disabled={busy} onClick={async () => { const r = await send("PUT", `${live}/disabled`, { disabled: !mine.disabled }); if (r.ok) setMine({ ...mine, disabled: !mine.disabled }); else setState({ error: r.error }); }}>{!mine.disabled ? "Pause all effects (panic)" : mine.published ? "Resume the board" : "Resume effects"}</button>}
          {mine.published && !mine.set_by && <button type="button" className="quiet" disabled={busy} onClick={() => { if (window.confirm("Take the board off your channel? Your draft stays here.")) void act("DELETE", "/api/me/board/publish", undefined, "Your board is off your channel.", dirty); }}>Take it down</button>}
        </div>
        <Status state={state} />
      </Section>
    </div>

    <div {...panel("skills")}>
      <SkillSettings />
      <CustomSkills />
    </div>

    <div {...panel("overlay")}>
      <Section title="OBS overlay" intro="Add this private URL as a browser source over your whole scene (1920×1080). While it's connected, effects appear in your video instead of over the player, so every viewer sees them in sync.">
        <p>{mine.overlay.connected ? "Connected" : mine.overlay.set ? "Not connected right now" : "No overlay URL yet"}</p>
        {overlayUrl && <p className="form-message">Copy it now; it won&apos;t be shown again. <code>{overlayUrl}</code> <CopyButton value={overlayUrl} label="overlay URL" /></p>}
        <div className="row wrap">
          <button type="button" className="small" disabled={busy} onClick={async () => { if (mine.overlay.set && !window.confirm("Make a new URL? The old one stops working.")) return; const r = await send<{ url: string }>("POST", "/api/me/board/overlay"); if (r.ok) { setOverlayUrl(r.data.url); await load(); } else setState({ error: r.error }); }}>{mine.overlay.set ? "Make a new URL" : "Make the overlay URL"}</button>
          {mine.overlay.set && <button type="button" className="small quiet" disabled={busy} onClick={() => { setOverlayUrl(null); void act("DELETE", "/api/me/board/overlay", undefined, "Overlay URL turned off.", dirty); }}>Turn off</button>}
        </div>
        <Status state={state} />
      </Section>
    </div>

    <div {...panel("advanced")}>
      <Section title="Moderators, webhook and input cap" intro="Over the input cap, viewers see “Busy, try again”; a connected game can set it too. A webhook sends each press to your own HTTPS endpoint, signed with a secret (header SVER-Signature: t=timestamp,v1=HMAC-SHA256 of “timestamp.body”). Private network addresses are refused.">
        <form onSubmit={async e => {
          e.preventDefault();
          const data = await act("PUT", "/api/me/board/settings", { moderators_run: mine.moderators_run, webhook_url: webhook || null, input_cap: cap ? Number(cap) : null }, "Saved.", dirty);
          if (data?.webhook_secret) setSecret(data.webhook_secret);
        }}>
          <label className="checkbox"><input type="checkbox" checked={mine.moderators_run} onChange={async e => { const typed = [webhook, cap] as const; await act("PUT", "/api/me/board/settings", { moderators_run: e.target.checked, webhook_url: mine.webhook_url, input_cap: mine.input_cap }, "Saved.", dirty); setWebhook(typed[0]); setCap(typed[1]); }} /> Let my channel moderators pause the board and block viewers from it</label>
          <label className="field"><span>Webhook URL (optional)</span><input type="url" value={webhook} maxLength={500} placeholder="https://example.com/sver" onChange={e => setWebhook(e.target.value)} /></label>
          <label className="field narrow"><span>Input cap (presses and joystick moves a second sent to your game)</span><input type="number" min={1} max={100} placeholder="No cap" value={cap} onChange={e => setCap(e.target.value)} /></label>
          <button className="small" disabled={busy}>Save</button>
        </form>
        {secret && <p className="form-message">Signing secret, shown once: <code>{secret}</code> <CopyButton value={secret} label="signing secret" /></p>}
        <Status state={state} />
      </Section>
      <Connections key={connectionsKey} onChange={load} />
    </div>
  </>;
}

type Connection = { id: string; kind: "bridge" | "game"; name: string; may_define: boolean; created_at: string; last_used_at: string | null };
/**
 * Scoped tokens for the S.V.E.R bridge (OBS on your PC) and for games (docs/CROWDSYNC.md "Game
 * SDK"). They connect only to the integration gateway; the token is shown once.
 */
function Connections({ onChange }: { onChange: () => void }) {
  const [data, setData] = useState<{ tokens: Connection[]; gateway: string } | null>(null);
  const [draft, setDraft] = useState({ kind: "bridge" as Connection["kind"], name: "", may_define: false });
  const [fresh, setFresh] = useState<string | null>(null);
  const [state, setState] = useState<SaveState>({});
  const load = useCallback(async () => {
    const r = await send<{ tokens: Connection[]; gateway: string }>("GET", "/api/me/integrations");
    if (r.ok) setData(r.data);
  }, []);
  useLoad(load);
  if (!data) return null;
  async function create(e: React.FormEvent) {
    e.preventDefault();
    const r = await send<{ tokens: Connection[]; gateway: string; token: string }>("POST", "/api/me/integrations", draft);
    if (r.ok) { setData(r.data); setFresh(r.data.token); setDraft({ ...draft, name: "", may_define: false }); setState({}); } else setState({ error: r.error });
  }
  async function allow(c: Connection, on: boolean) {
    const r = await send<{ tokens: Connection[] }>("PUT", `/api/me/integrations/${c.id}`, { may_define: on });
    if (r.ok) { setData({ ...data!, tokens: r.data.tokens }); setState({}); onChange(); } else setState({ error: r.error });
  }
  async function revoke(c: Connection) {
    if (!window.confirm(`Disconnect ${c.name}? Its token stops working.`)) return;
    const r = await send<{ tokens: Connection[] }>("DELETE", `/api/me/integrations/${c.id}`);
    if (r.ok) setData({ ...data!, tokens: r.data.tokens }); else setState({ error: r.error });
  }
  return <Section title="Connections" intro="Connect the S.V.E.R bridge to switch OBS scenes and sources from board presses, or a game to receive presses, joystick moves and text, and update the board. A game with “May set my board” can replace your live board with its own while it is connected; yours comes back when it disconnects. Each connection has its own private token; disconnect it any time.">
    {data.tokens.length > 0 && <ul className="list">{data.tokens.map(c => <li key={c.id}>
      <span><strong>{c.name}</strong> · {c.kind === "bridge" ? "OBS bridge" : "Game"} · {c.last_used_at ? `last connected ${new Date(c.last_used_at).toLocaleString()}` : "never connected"}</span>
      {c.kind === "game" && <label className="checkbox"><input type="checkbox" checked={c.may_define} onChange={e => void allow(c, e.target.checked)} /> May set my board</label>}
      <button type="button" className="link-button" onClick={() => revoke(c)}>Disconnect</button>
    </li>)}</ul>}
    {fresh && <p className="form-message">Copy this token now; it won&apos;t be shown again. <code>{fresh}</code> <CopyButton value={fresh} label="connection token" /><br />Gateway: <code>{data.gateway}</code></p>}
    <form className="reward-form" onSubmit={create}>
      <label className="field narrow"><span>Type</span><select value={draft.kind} onChange={e => setDraft({ ...draft, kind: e.target.value as Connection["kind"] })}><option value="bridge">OBS bridge</option><option value="game">Game</option></select></label>
      <label className="field"><span>Name</span><input value={draft.name} maxLength={40} required placeholder={draft.kind === "bridge" ? "Streaming PC" : "My game"} onChange={e => setDraft({ ...draft, name: e.target.value })} /></label>
      {draft.kind === "game" && <label className="checkbox"><input type="checkbox" checked={draft.may_define} onChange={e => setDraft({ ...draft, may_define: e.target.checked })} /> May set my board</label>}
      <button className="small">Create token</button>
    </form>
    <p className="muted small">The bridge app and the game SDKs (JavaScript, Unity, Unreal) are in the S.V.E.R repository under <code>integrations/</code>.</p>
    <Status state={state} />
  </Section>;
}

type CustomSkill = { id: string; name: string; valor: number; image: string | null; audio: string | null };
type SkillsView = { custom: CustomSkill[]; prices: number[]; max_custom: number };
/** Custom Skills: the streamer's own image and/or sound, at the built-in price points only. */
function CustomSkills() {
  const [data, setData] = useState<SkillsView | null>(null);
  const [state, setState] = useState<SaveState>({});
  const load = useCallback(async () => {
    const r = await send<SkillsView>("GET", "/api/me/skills");
    if (r.ok) setData(r.data);
  }, []);
  useLoad(load);
  if (!data) return null;
  const apply = (r: Awaited<ReturnType<typeof send<SkillsView>>>, done: string) => { if (r.ok) { setData(r.data); setState({ saved: done }); } else setState(r); };
  async function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    apply(await send<SkillsView>("POST", "/api/me/skills/custom", { name: form.get("name"), valor: Number(form.get("valor")) }), "Added. Upload an image or sound to put it on sale.");
  }
  async function upload(skill: CustomSkill, slot: "image" | "sound", file: File) {
    const form = new FormData();
    form.append("file", file);
    setState({ saved: "Uploading…" });
    apply(await send<SkillsView>("POST", `/api/me/skills/custom/${encodeURIComponent(skill.id)}/${slot}`, form), slot === "image" ? "Image saved." : "Sound saved.");
  }
  async function remove(skill: CustomSkill) {
    if (!window.confirm(`Delete ${skill.name}? Past chat messages keep its name.`)) return;
    apply(await send<SkillsView>("DELETE", `/api/me/skills/custom/${encodeURIComponent(skill.id)}`), "Deleted.");
  }
  const pick = (skill: CustomSkill, slot: "image" | "sound") => (e: React.ChangeEvent<HTMLInputElement>) => { const f = e.currentTarget.files?.[0]; e.currentTarget.value = ""; if (f) void upload(skill, slot, f); };
  return <Section title="Your own Skills" intro={`Up to ${data.max_custom}, each with your own image (a sticker on stream) and/or sound (up to 10 seconds). Prices are the same points as S.V.E.R's Skills, and you earn 0.8¢ per Valor. A Skill goes on sale once it has an image or sound.`}>
    {data.custom.length > 0 && <ul className="list">{data.custom.map(s => <li key={s.id} className="stack">
      <p><strong>{s.name}</strong> · {s.valor} Valor · {s.image || s.audio ? "on sale" : "needs an image or sound"}</p>
      <div className="row wrap">
        <label className="field narrow"><span>Image{s.image ? " · set" : ""} (PNG, JPEG or WebP, up to 2 MB)</span><input type="file" accept="image/png,image/jpeg,image/webp" onChange={pick(s, "image")} /></label>
        <label className="field narrow"><span>Sound{s.audio ? " · set" : ""} (MP3, OGG or WAV, up to 1 MB)</span><input type="file" accept="audio/mpeg,audio/ogg,audio/wav,audio/x-wav" onChange={pick(s, "sound")} /></label>
        <button type="button" className="small quiet danger-text" onClick={() => void remove(s)}>Delete</button>
      </div>
    </li>)}</ul>}
    {data.custom.length < data.max_custom && <form onSubmit={create} className="row wrap">
      <label className="field narrow"><span>Name</span><input name="name" maxLength={30} required /></label>
      <label className="field narrow"><span>Price (Valor)</span><select name="valor" defaultValue={data.prices[1]}>{data.prices.map(p => <option key={p} value={p}>{p}</option>)}</select></label>
      <button type="submit" className="small">Add a Skill</button>
    </form>}
    <Status state={state} />
  </Section>;
}
const CATEGORY_NAMES: Record<string, string> = { sticker: "Stickers", fullscreen: "Full-screen moments", sound: "Sounds" };
/** Skill categories viewers can play on this channel (docs/CROWDSYNC.md "Skills"). */
function SkillSettings() {
  const [data, setData] = useState<{ categories: string[]; disabled: string[] } | null>(null);
  const [state, setState] = useState<SaveState>({});
  const load = useCallback(async () => {
    const r = await send<{ categories: string[]; disabled: string[] }>("GET", "/api/me/skills");
    if (r.ok) setData(r.data);
  }, []);
  useLoad(load);
  if (!data) return null;
  async function toggle(category: string, on: boolean) {
    const disabled = on ? data!.disabled.filter(c => c !== category) : [...data!.disabled, category];
    const r = await send<{ categories: string[]; disabled: string[] }>("PUT", "/api/me/skills", { disabled });
    if (r.ok) { setData(r.data); setState({ saved: "Saved." }); } else setState({ error: r.error });
  }
  return <Section title="Skills" intro="Viewers can play premium effects bought with Purchased Valor; you earn 0.8¢ per Valor, like a tribute. Switch off any kind you don't want on your stream. Pausing the board pauses Skills too.">
    {data.categories.map(c => <label key={c} className="checkbox"><input type="checkbox" checked={!data.disabled.includes(c)} onChange={e => void toggle(c, e.target.checked)} /> {CATEGORY_NAMES[c] ?? c}</label>)}
    <Status state={state} />
  </Section>;
}
