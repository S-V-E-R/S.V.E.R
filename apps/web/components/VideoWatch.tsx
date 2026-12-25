"use client";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useCallback, useEffect, useRef, useState } from "react";
import { send, useLoad } from "../lib/client-api";
import type { Chip } from "../lib/types";
import { duration, type VideoPage } from "../lib/videos";
import { RecordedPlayer } from "./RecordedPlayer";
import { VideoCut } from "./VideoCut";
import { ReportButton, TakeDownLink, type ReportTarget } from "./Report";
import { ShareButton } from "./ShareButton";
import { timestampParam } from "../lib/share";
import { Crest } from "./FactionIdentity";
import { LocalTime } from "./Text";

/** The same role badges as live chat. */
const ROLES = { owner: "Broadcaster", moderator: "Moderator", staff: "Staff" } as const;

function Replay({ id, at, ageAck }: { id: string; at: number; ageAck: boolean }) {
  const [messages, setMessages] = useState<{ id: string; offset_ms: number; author: Chip; role?: keyof typeof ROLES | null; body: string }[]>([]);
  const [note, setNote] = useState("");
  const position = useRef(at);
  useEffect(() => { position.current = at; }, [at]);
  useEffect(() => {
    let stopped = false;
    let fetched = -1;
    async function load() {
      // Paused or hidden: the messages for this moment are already shown.
      const at = position.current;
      if (document.hidden || at === fetched) return;
      const result = await send<{ enabled: boolean; messages: typeof messages }>("GET", `/api/videos/${id}/chat?at_ms=${at}&age_ack=${ageAck}`);
      if (stopped) return;
      if (result.ok) { fetched = at; setMessages(result.data.messages); setNote(result.data.enabled ? "" : "Chat replay is turned off."); }
      else { setMessages([]); setNote(result.error); }
    }
    void load(); const timer = setInterval(() => void load(), 3000);
    return () => { stopped = true; clearInterval(timer); };
  }, [id, ageAck]);
  return <aside className="video-replay panel" aria-label="Chat replay"><h2>Chat replay</h2><p className="muted">Messages from this moment in the broadcast.</p>{note ? <p role="status">{note}</p> : <ol>{messages.map(m => <li key={m.id}><time>{duration(m.offset_ms)}</time>{m.author.faction && <Crest faction={m.author.faction} size={14} />} <strong className="faction-name" data-faction={m.author.faction ?? undefined} data-style={m.author.name_style ?? undefined}>{m.author.display_name}</strong>{m.role && <> <span className="badge">{ROLES[m.role]}</span></>} {m.body}</li>)}</ol>}</aside>;
}
export function VideoWatch({ id, initial = null, embed = false, credit = null }: { id: string; initial?: VideoPage | null; embed?: boolean; credit?: string | null }) {
  const [data, setData] = useState(initial);
  const [ageAck, setAgeAck] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const router = useRouter();
  const [cut, setCut] = useState<"CLIP" | "HIGHLIGHT" | null>(null);
  const [time, setTime] = useState(0);
  const [download, setDownload] = useState("");
  const [deleting, setDeleting] = useState(false);
  const load = useCallback(async () => {
    const result = await send<VideoPage>("GET", `/api/videos/${id}?age_ack=${ageAck}`);
    if (result.ok) { setData(result.data); setError(""); } else { setData(null); setError(result.error); }
  }, [id, ageAck]);
  useLoad(load);
  // Poll only while the video is processing, so the page updates when it is ready.
  const processing = data?.video.status === "PROCESSING";
  useEffect(() => { if (!processing) return; const timer = setInterval(() => { if (!document.hidden) void load(); }, 15000); return () => clearInterval(timer); }, [load, processing]);
  async function action(method: string, path: string, body?: unknown) { const result = await send(method, path, body); setMessage(result.ok ? "Saved." : result.error); if (result.ok) await load(); return result.ok; }
  async function requestDownload() { const result = await send<{ url?: string }>("POST", `/api/videos/${id}/download`); if (result.ok) { setDownload(result.data.url ?? ""); setMessage(result.data.url ? "Your download is ready." : "Your MP4 is being prepared. Check again shortly."); } else setMessage(result.error); }
  if (!data) return <section className="panel video-manage"><h1>Recording</h1><p role="status">{error || "Loading…"}</p>{error.startsWith("Confirm that you are 18") && <button onClick={() => setAgeAck(true)} disabled={ageAck}>I am 18 or older</button>} {error && <Link href="/login">Sign in</Link>}</section>;
  const v = data.video;
  const target: ReportTarget = { target_type: v.kind === "CLIP" ? "clip" : v.kind === "HIGHLIGHT" ? "highlight" : "vod", target_id: id };
  const player = v.status === "PROCESSING" ? <p className="panel" role="status">Your video is processing. This page will update when it is ready.</p> : !v.recording ? <p className="panel">Recording is off for this broadcast. You can create a clip from the last two minutes.</p> : <RecordedPlayer id={id} ageAck={ageAck} chapters={embed ? [] : data.chapters} onTime={setTime} />;
  if (embed) return <section className="video-embed">{player}<footer><a href={`/${data.channel.username}/live`} target="_blank" rel="noopener noreferrer">{data.channel.display_name} on S.V.E.R</a>{v.paid_promotion && " · Paid promotion"}</footer></section>;
  return <div className="video-watch"><section>
    {player}<h1>{v.title}</h1>
    {v.paid_promotion && <p><span className="badge">Paid promotion</span></p>}
    <p><Link href={`/${data.channel.username}`}>{data.channel.display_name}</Link> · {v.category} {v.faction && <>· <Link href={`/factions/${v.faction}`}>{v.faction}</Link></>}</p>
    <p className="muted">{duration(v.duration_ms)} · {v.views.toLocaleString("en-US")} views · <LocalTime iso={v.started_at} options={{ dateStyle: "medium" }} /> {v.expires_at && <>· Available until <LocalTime iso={v.expires_at} /></>}</p>
    {v.approval === "PENDING" && <p className="notice">This clip is waiting for approval.</p>}
    <div className="video-actions">
      {data.live && <Link className="button" href={`/${data.channel.username}/live`}>Watch live</Link>}
      {data.signed_in && v.kind !== "CLIP" && data.clip_permission !== "OFF" && <button className="quiet" onClick={() => setCut(cut === "CLIP" ? null : "CLIP")}>Create clip</button>}
      {data.can_highlight && v.recording && v.kind === "VOD" && <button className="quiet" onClick={() => setCut(cut === "HIGHLIGHT" ? null : "HIGHLIGHT")}>Save Highlight</button>}
      <ShareButton path={`/${v.kind === "CLIP" ? "clips" : "videos"}/${id}`} title={v.title} className="quiet" credit={credit} networks params={() => ({ t: timestampParam(time) })} />
      {data.is_owner && v.kind === "CLIP" && v.status === "READY" && v.approval === "APPROVED" && <Link className="button quiet" href={`/studio/beacons?clip=${id}`}>Make a Beacon</Link>}
      {data.can_download && v.kind !== "CLIP" && <button className="quiet" onClick={() => void requestDownload()}>Prepare download</button>}
      {download && <a className="button" href={download}>Download MP4</a>}
      {data.signed_in && !data.is_owner ? <ReportButton target={target} /> : <TakeDownLink target={target} />}
      {/* Confirmed right where Delete was clicked: a panel further down the page went unseen. */}
      {data.can_delete && (deleting
        // eslint-disable-next-line jsx-a11y/no-autofocus -- Delete unmounts on click, so focus moves to the safe choice in the confirm that replaces it
        ? <span className="row" role="group" aria-labelledby="delete-question"><span id="delete-question">{v.kind === "CLIP" ? "Delete this clip, its files and any Beacons made from it?" : "Delete this recording and its files?"} This can&apos;t be undone.</span><button className="danger" onClick={async () => { const result = await send("DELETE", `/api/videos/${id}`); if (result.ok) router.push(`/${data.channel.username}`); else { setMessage(result.error); setDeleting(false); } }}>Delete permanently</button><button className="quiet" autoFocus onClick={() => setDeleting(false)}>Cancel</button></span>
        : <button className="quiet" onClick={() => setDeleting(true)}>Delete</button>)}
    </div>
    {message && <p role="status">{message}</p>}
    {cut && <VideoCut key={`${id}-${cut}`} video={v} highlight={cut === "HIGHLIGHT"} ageAck={ageAck} />}
    {data.can_manage && v.kind === "CLIP" && v.approval === "PENDING" && <form className="panel video-manage" onSubmit={async e => { e.preventDefault(); const f = new FormData(e.currentTarget); await action("POST", `/api/videos/${id}/approval`, { approve: f.get("decision") === "approve", reason: f.get("reason") }); }}><h2>Review clip</h2><label className="field"><span>Decision</span><select name="decision"><option value="approve">Approve</option><option value="reject">Reject and delete</option></select></label><label className="field"><span>Reason</span><input name="reason" required maxLength={500} /></label><button>Save decision</button></form>}
    {data.is_owner && <details className="panel video-manage"><summary>Manage recording</summary>
      <form onSubmit={async e => { e.preventDefault(); const f = new FormData(e.currentTarget); await action("PATCH", `/api/videos/${id}`, { title: f.get("title"), visibility: f.get("visibility") }); }}><label className="field"><span>Title</span><input key={v.title} name="title" defaultValue={v.title} maxLength={v.kind === "CLIP" ? 100 : 140} required /></label><label className="field"><span>Visibility</span><select key={v.visibility} name="visibility" defaultValue={v.visibility}><option value="PUBLIC">Public</option><option value="SUBSCRIBERS">Subscribers</option><option value="PRIVATE">Private: you and your mods</option></select></label><button>Save</button></form>
      {v.kind !== "CLIP" && <p><button className="quiet" onClick={() => void action("POST", `/api/videos/${id}/thumbnail`, { offset_ms: time })}>Use frame at {duration(time)} as thumbnail</button></p>}
      {data.chapters.length > 0 && <><h2>Chapters</h2>{data.chapters.map(c => <form className="row" key={c.id} onSubmit={async e => { e.preventDefault(); await action("PUT", `/api/videos/${id}/chapters`, { id: c.id, label: new FormData(e.currentTarget).get("label") }); }}><span>{duration(c.offset_ms)}</span><label className="field"><span className="sr-only">Chapter label</span><input key={c.label} name="label" required defaultValue={c.label} maxLength={100} /></label><button className="small">Rename</button><button className="small quiet" type="button" onClick={() => void action("PUT", `/api/videos/${id}/chapters`, { id: c.id, merge_next: true })}>Merge next</button><button className="small quiet" type="button" onClick={() => void action("PUT", `/api/videos/${id}/chapters`, { id: c.id })}>Remove</button></form>)}</>}
    </details>}
  </section>{data.chat_replay && <Replay id={id} at={time} ageAck={ageAck} />}</div>;
}
