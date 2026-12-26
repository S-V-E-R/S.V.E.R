"use client";
import Link from "next/link";
import { useSearchParams } from "next/navigation";
import { FormEvent, useCallback, useState } from "react";
import { Section, Status, type SaveState } from "../../../components/Form";
import { UserChip } from "../../../components/UserChip";
import { send, useLoad } from "../../../lib/client-api";
import { UsernameInput } from "../../../components/UsernameInput";
import type { Chip } from "../../../lib/types";

type View = {
  role: string;
  settings: { slow_mode_seconds: number; block_links: boolean; banned_words: string[]; overlay_fade_seconds?: number; allow_signatures?: boolean; min_loyalty?: number; gifs?: string; min_account_days?: number; keep_history?: boolean };
  moderators: Chip[];
  vips?: Chip[];
  restrictions: { user: Chip; kind: "timeout" | "ban"; until: string | null }[];
  log: { action: string; actor_role: string; actor: string | null; target: string | null; reason: string; created_at: string; detail?: Evidence }[];
  reviews: ({ id: string; action: "timeout" | "ban"; actor: string | null; target: string | null; created_at: string; theirs: boolean; shared?: boolean; channel_ban?: boolean } & Evidence)[];
};
type Evidence = { chat?: { user: string; body: string; at: string; deleted: boolean }[]; clip?: string | null };

/** What the team sees for a timeout or ban: the chat before it and the stream's last minute. */
function EvidenceView({ chat, clip, target }: Evidence & { target: string | null }) {
  if (!chat && !clip) return null;
  return <details><summary>Evidence</summary>
    {clip ? <p><a href={`/clips/${clip}`} target="_blank" rel="noreferrer">Watch the minute before it</a> (private to your team, kept 90 days)</p> : <p className="muted">No video: the stream wasn&apos;t recording.</p>}
    {chat && chat.length > 0 ? <ol className="list">{chat.map((m, i) => <li key={i} className={m.user === target ? "" : "muted"}>
      <span className="muted">{time(m.at)}</span> <strong>@{m.user}</strong>: {m.body}{m.deleted && " (deleted)"}
    </li>)}</ol> : <p className="muted">No chat in the 10 minutes before.</p>}
  </details>;
}
const label = (action: string) => action.replaceAll("_", " ");
const when = (iso: string) => new Date(iso).toLocaleString("en-US", { dateStyle: "medium", timeStyle: "short" });
const time = (iso: string) => new Date(iso).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });

/** Chat rules, moderators, timeouts/bans, reviews and the log: the owner's channel, or `?channel=`
 * for a channel the viewer moderates. */
export default function ChatStudio() {
  const channel = useSearchParams().get("channel");
  // Keyed, so going from one channel's tools to another's starts fresh and never saves to the wrong one.
  return <ChatTools key={channel} channel={channel} />;
}
function ChatTools({ channel }: { channel: string | null }) {
  const [username, setUsername] = useState("");
  const [view, setView] = useState<View | null>(null);
  const [error, setError] = useState("");
  const [reviewState, setReviewState] = useState<SaveState>({});
  const [words, setWords] = useState("");
  const [state, setState] = useState<SaveState>({});
  const [modState, setModState] = useState<SaveState>({});
  const [vipState, setVipState] = useState<SaveState>({});
  const [sweepState, setSweepState] = useState<SaveState>({});
  const [restrictState, setRestrictState] = useState<SaveState>({});
  const [sanction, setSanction] = useState<"timeout" | "ban">("timeout");
  const base = username ? `/api/channels/${encodeURIComponent(username)}` : "";

  const load = useCallback(async () => {
    let name = channel;
    if (!name) {
      const me = await send<{ username: string }>("GET", "/api/auth/me");
      if (!me.ok) return;
      name = me.data.username;
    }
    setUsername(name);
    const r = await send<View>("GET", `/api/channels/${encodeURIComponent(name)}/chat/moderation`);
    if (r.ok) { setView(r.data); setWords(r.data.settings.banned_words.join("\n")); } else setError(r.error);
  }, [channel]);
  useLoad(load);
  if (!view) return error ? <p role="alert">{error}</p> : <p className="loading">Loading…</p>;

  async function saveRules(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const result = await send("PUT", `${base}/chat/settings`, {
      slow_mode_seconds: Number(form.get("slow")), block_links: form.get("links") === "on",
      banned_words: words.split("\n").map(w => w.trim()).filter(Boolean), reason: "Updated in Creator Studio",
      overlay_fade_seconds: Number(form.get("fade")) || 30,
      allow_signatures: form.get("signatures") === "on",
      min_loyalty: Number(form.get("loyalty")),
      gifs: form.get("gifs"),
      min_account_days: Number(form.get("age")),
      keep_history: form.get("history") === "on",
    });
    setState(result.ok ? { saved: "Chat rules saved." } : result);
    if (result.ok) load();
  }
  async function sweep(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const minutes = Number(form.get("minutes")), days = Number(form.get("days"));
    if (!window.confirm(`Ban every account younger than ${days} days that chatted or followed in the last ${minutes} minutes?`)) return;
    const result = await send<{ banned: number }>("POST", `${base}/chat/sweep`, { minutes, account_days: days, reason: form.get("reason") });
    setSweepState(result.ok ? { saved: result.data.banned === 0 ? "No accounts matched." : `Banned ${result.data.banned} account${result.data.banned === 1 ? "" : "s"} and removed their follows and messages.` } : result);
    if (result.ok) load();
  }
  async function appoint(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const input = new FormData(event.currentTarget).get("username");
    const result = await send("POST", `${base}/moderators`, { username: input });
    setModState(result.ok ? { saved: "Moderator added." } : result.status === 403 && result.error.includes("Confirm") ? { error: "Confirm your sign-in method again on the Account page, then retry." } : result);
    if (result.ok) load();
  }
  async function dismiss(name: string) {
    if (!window.confirm(`Remove @${name} as a moderator?`)) return;
    const result = await send("DELETE", `${base}/moderators/${encodeURIComponent(name)}`);
    setModState(result.ok ? { saved: "Moderator removed." } : result);
    if (result.ok) load();
  }
  async function addVip(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const result = await send("POST", `${base}/vips`, { username: new FormData(form).get("username") });
    setVipState(result.ok ? { saved: "VIP added." } : result);
    if (result.ok) { form.reset(); load(); }
  }
  async function removeVip(name: string) {
    if (!window.confirm(`Remove @${name} as a VIP?`)) return;
    const result = await send("DELETE", `${base}/vips/${encodeURIComponent(name)}`);
    setVipState(result.ok ? { saved: "VIP removed." } : result);
    if (result.ok) load();
  }
  async function lift(name: string, kind: string) {
    const result = await send("DELETE", `${base}/chat/restrictions/${encodeURIComponent(name)}/${kind}`, {});
    setRestrictState(result.ok ? { saved: kind === "ban" ? "Ban lifted." : "Timeout lifted." } : result);
    if (result.ok) load();
  }
  async function restrict(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const v = new FormData(form);
    const name = String(v.get("username") ?? "").trim().replace(/^@/, "");
    if (sanction === "ban" && !window.confirm(`Ban @${name} from this chat? They also can't watch here while signed in.`)) return;
    const result = await send("POST", `${base}/chat/restrictions`, { username: name, kind: sanction, seconds: sanction === "timeout" ? Number(v.get("minutes")) * 60 : undefined, reason: v.get("reason") });
    setRestrictState(result.ok ? { saved: sanction === "ban" ? `@${name} is banned.` : `@${name} is timed out.` } : result);
    if (result.ok) { form.reset(); load(); }
  }

  async function review(event: FormEvent<HTMLFormElement>, id: string) {
    event.preventDefault();
    const keep = (event.nativeEvent as SubmitEvent).submitter?.getAttribute("value") === "keep";
    const reason = String(new FormData(event.currentTarget).get("reason") ?? "").trim();
    if (keep && !reason) { setReviewState({ error: "Give a reason to keep it." }); return; }
    const result = await send("POST", `${base}/chat/reviews/${encodeURIComponent(id)}`, { keep, reason });
    setReviewState(result.ok ? { saved: keep ? "Kept with your reason." : "Undone." } : result);
    if (result.ok) load();
  }

  const s = view.settings;
  return <><h1>Chat{view.role !== "owner" && <> · <Link href={`/${username}`}>@{username}</Link></>}</h1>
    {view.reviews.length > 0 && <Section title={`Waiting for review (${view.reviews.length})`} intro="Timeouts and bans take effect right away. Give each one a reason to keep it, or undo it. Unreviewed bans stay in place.">
      <ul className="list">{view.reviews.map(r => <li key={r.id} className="stack">
        <span><strong>{r.action === "ban" ? "Ban" : "Timeout"}</strong> of @{r.target} · <span className="muted">{when(r.created_at)}</span>{r.theirs && <> · by @{r.actor} <span className="badge">No reason given</span></>}</span>
        {r.shared && <span className="muted small">In a co-stream&apos;s shared chat.{r.channel_ban ? " It also banned them from this channel, after the co-stream too; undo lifts both." : ""}</span>}
        <EvidenceView chat={r.chat} clip={r.clip} target={r.target} />
        <form className="row" onSubmit={e => review(e, r.id)}>
          <label className="field"><span>Reason</span><input name="reason" maxLength={500} /></label>
          <button type="submit" value="keep" className="small">Keep</button>
          <button type="submit" value="undo" className="small quiet">Undo</button>
        </form>
      </li>)}</ul>
      <Status state={reviewState} />
    </Section>}
    <Section title="Rules" intro="Slow mode and the link rule don't apply to you, your moderators or your VIPs. Banned words apply to everyone.">
      <form onSubmit={saveRules} className="stack">
        <label className="field"><span>Slow mode (0 for off, or 3–120 seconds between messages)</span><input name="slow" type="number" min={0} max={120} defaultValue={s.slow_mode_seconds} /></label>
        <label className="row"><input name="links" type="checkbox" defaultChecked={s.block_links} /> Block links</label>
        <label className="row"><input name="signatures" type="checkbox" defaultChecked={s.allow_signatures ?? true} /> Show other channels&apos; signature emotes in my chat</label>
        <label className="row"><input name="history" type="checkbox" defaultChecked={s.keep_history ?? false} aria-describedby="history-note" /> Keep chat from past streams</label>
        <small id="history-note" className="muted">Off: each stream starts with an empty chat. On: chat also shows recent messages from streams in the last 7 days. Your pinned message stays either way. A change shows in open chats after a reload.</small>
        <label className="field narrow"><span>Who can chat (you, your moderators and VIPs always can)</span><select name="loyalty" defaultValue={s.min_loyalty ?? 0}>
          <option value={0}>Everyone</option><option value={1}>Regular and above (200 Engagement Valor earned here)</option><option value={2}>Devoted and above (1,000)</option><option value={3}>Veteran and above (5,000)</option><option value={4}>Legend only (20,000)</option>
        </select></label>
        <label className="field narrow"><span>Account age to chat (you, your moderators and VIPs always can)</span><select name="age" defaultValue={s.min_account_days ?? 0}>
          <option value={0}>Any age</option><option value={1}>At least 1 day old</option><option value={7}>At least 1 week old</option><option value={30}>At least 30 days old</option><option value={90}>At least 90 days old</option>
        </select></label>
        <label className="field narrow"><span>Who can send GIFs (slow mode and timeouts apply)</span><select name="gifs" defaultValue={s.gifs ?? "everyone"}>
          <option value="everyone">Everyone</option><option value="followers">Followers</option><option value="subscribers">Subscribers</option><option value="off">Nobody (GIFs off)</option>
        </select></label>
        <label className="field"><span>Banned words or phrases (one per line, up to 200)</span><textarea value={words} onChange={e => setWords(e.target.value)} rows={5} /><small>Whole words only; add * to match more (ass* also blocks assassin). Spaced-out letters, stretched letters and swaps like a$$ are caught.</small></label>
        <label className="field narrow"><span>OBS chat overlay: seconds each message stays (10–120)</span><input name="fade" type="number" min={10} max={120} defaultValue={s.overlay_fade_seconds ?? 30} /></label>
        <button type="submit" className="small">Save rules</button>
        <Status state={state} />
      </form>
    </Section>
    <Section title="After a raid" intro="Ban every new account that chatted or followed recently, and remove their follows and messages. You, your moderators and staff are never included. Each ban is logged and can be lifted.">
      <form onSubmit={sweep} className="stack">
        <div className="row">
          <label className="field narrow"><span>Chatted or followed in the last</span><select name="minutes" defaultValue={10}>
            <option value={5}>5 minutes</option><option value={10}>10 minutes</option><option value={30}>30 minutes</option><option value={60}>60 minutes</option>
          </select></label>
          <label className="field narrow"><span>Accounts younger than</span><select name="days" defaultValue={7}>
            <option value={1}>1 day</option><option value={7}>1 week</option><option value={30}>30 days</option><option value={90}>90 days</option>
          </select></label>
        </div>
        <label className="field"><span>Reason (shown in the log)</span><input name="reason" maxLength={500} defaultValue="Hate raid" required /></label>
        <button type="submit" className="small">Ban matching accounts</button>
        <Status state={sweepState} />
      </form>
    </Section>
    <Section title="Chat in OBS" intro="Your chat can sit in OBS as a dock you type in, or on stream as an overlay.">
      <p><strong>Dock:</strong> in OBS choose View → Docks → Custom Browser Docks, name it Chat, and paste <code>{`${location.origin}/${username}/chat?dock=1`}</code>. Sign in with email inside the dock; Google may refuse to sign in inside OBS.</p>
      <p><strong>Overlay:</strong> add a Browser source with <code>{`${location.origin}/${username}/chat?overlay=1`}</code>. It is read-only with a transparent background; messages fade after the time set in Rules, and deleted messages disappear.</p>
    </Section>
    <Section title="Moderators" intro="Moderators can delete messages, time out and ban chatters, and change these rules. They can't act on you, each other or staff.">
      <ul className="list">{view.moderators.length === 0 ? <li className="muted">No moderators yet.</li> : view.moderators.map(m => <li key={m.username} className="row between"><UserChip user={m} />{view.role === "owner" && m.username && <button type="button" className="small quiet" onClick={() => dismiss(m.username!)}>Remove</button>}</li>)}</ul>
      {view.role === "owner" && <form onSubmit={appoint} className="row"><UsernameInput label="Add a moderator by username" required /><button type="submit" className="small">Add</button></form>}
      <Status state={modState} />
    </Section>
    <Section title="VIPs" intro="VIPs get a badge and skip slow mode, the link block, subscribers-only and followers-only chat, and the account-age and rank limits. Banned words and AutoMod still apply, and VIPs can't moderate. You and your moderators can add and remove them, up to 100.">
      <ul className="list">{!view.vips?.length ? <li className="muted">No VIPs yet.</li> : view.vips.map(v => <li key={v.username} className="row between"><UserChip user={v} />{v.username && <button type="button" className="small quiet" onClick={() => removeVip(v.username!)}>Remove</button>}</li>)}</ul>
      {view.role !== "staff" && <form onSubmit={addVip} className="row"><UsernameInput label="Add a VIP by username" required /><button type="submit" className="small">Add</button></form>}
      <Status state={vipState} />
    </Section>
    <Section title="Timeouts and bans" intro="A ban stops someone chatting and watching here while signed in.">
      <ul className="list">{view.restrictions.length === 0 ? <li className="muted">Nobody is timed out or banned.</li> : view.restrictions.map(r => <li key={`${r.user.username}-${r.kind}`} className="row between">
        <span><UserChip user={r.user} /> {r.kind === "ban" ? "Banned" : `Timed out until ${when(r.until!)}`}</span>
        {r.user.username && <button type="button" className="small quiet" onClick={() => lift(r.user.username!, r.kind)}>Lift</button>}
      </li>)}</ul>
      <form onSubmit={restrict} className="stack">
        <div className="row wrap">
          <UsernameInput label="Time out or ban by username" required />
          <label className="field narrow"><span>Action</span><select value={sanction} onChange={e => setSanction(e.target.value === "ban" ? "ban" : "timeout")}>
            <option value="timeout">Timeout</option><option value="ban">Ban</option>
          </select></label>
          {sanction === "timeout" && <label className="field narrow"><span>Minutes (up to 14 days)</span><input name="minutes" type="number" min={1} max={20160} defaultValue={10} required /></label>}
        </div>
        <label className="field"><span>Reason (optional; without one it waits for review)</span><input name="reason" maxLength={500} /></label>
        <button type="submit" className="small">{sanction === "ban" ? "Ban" : "Time out"}</button>
      </form>
      <Status state={restrictState} />
    </Section>
    <Section title="Moderation log" intro="The latest 50 actions in your chat.">
      <ul className="list">{view.log.length === 0 ? <li className="muted">Nothing yet.</li> : view.log.map((l, i) => <li key={i}>
        <span className="muted">{when(l.created_at)}</span> {l.actor ? `@${l.actor}` : "Someone"} ({l.actor_role}) {label(l.action)}{l.target && ` @${l.target}`}: {l.reason}
        {(l.action === "timeout" || l.action === "ban") && l.detail && <EvidenceView chat={l.detail.chat} clip={l.detail.clip} target={l.target} />}
      </li>)}</ul>
    </Section>
  </>;
}
