"use client";
import { FormEvent, useEffect, useRef, useState } from "react";
import { send } from "../../lib/client-api";
import { forgetObs, KEY, listenToObs, Voice } from "../../lib/obs-mic";

type Saved = { password: string; mic: string };

/** Clips when the streamer reacts: listens to the microphone in OBS and tells S.V.E.R, which otherwise only hears the whole mix. */
export function Reactions({ username, live }: { username: string; live: boolean }) {
  const [saved, setSaved] = useState<Saved | null>(null);
  const [connected, setConnected] = useState(false);
  const [names, setNames] = useState<string[]>([]);
  const [hearing, setHearing] = useState(false);
  const [muted, setMuted] = useState(false);
  const [note, setNote] = useState("");
  // Read by the level events, which outlive a render.
  const now = useRef({ mic: "", live });
  useEffect(() => { now.current = { mic: saved?.mic ?? "", live }; }, [saved, live]);
  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect -- localStorage only exists in the browser
    try { setSaved(JSON.parse(localStorage.getItem(KEY) ?? "null")); } catch { /* nothing usable saved */ }
  }, []);
  function keep(next: Saved | null) {
    if (!next) forgetObs(); else try { localStorage.setItem(KEY, JSON.stringify(next)); } catch { /* works until the dock closes */ }
    setSaved(next);
  }
  const password = saved?.password, mic = saved?.mic;
  useEffect(() => {
    if (password === undefined) return;
    let stop = () => {}, retry: ReturnType<typeof setTimeout>, shown = "", reported = -Infinity;
    let voice = new Voice(), listening = "";
    const connect = () => {
      stop = listenToObs(password, {
        ready: found => { setConnected(true); setNote(""); if (!now.current.mic && found) keep({ password, mic: found }); },
        levels: levels => {
          const list = [...levels.keys()].sort();
          if (list.join("\n") !== shown) { shown = list.join("\n"); setNames(list); }
          const { mic, live } = now.current;
          if (mic !== listening) { listening = mic; voice = new Voice(); }
          const at = performance.now() / 1000;
          const peak = levels.get(mic) ?? null;
          const game = Math.max(0, ...[...levels].map(([name, level]) => name === mic ? 0 : level ?? 0));
          const reaction = voice.level(peak ?? 0, game, at);
          // Muted or gone from OBS: S.V.E.R goes back to loud moments.
          const hears = peak !== null && voice.hearing(at);
          setMuted(peak === null);
          setHearing(hears);
          if (live && (reaction || (hears && at - reported >= 60))) {
            reported = at;
            void send("POST", `/api/channels/${encodeURIComponent(username)}/reaction`, { reacted: !!reaction, ...reaction });
          }
        },
        closed: wrong => {
          setConnected(false); setHearing(false);
          setNote(wrong ? "OBS didn't accept that password." : "OBS isn't answering. Turn on Tools → WebSocket Server Settings → Enable WebSocket server.");
          if (wrong) keep(null); else retry = setTimeout(connect, 10000);
        },
      });
    };
    connect();
    return () => { clearTimeout(retry); stop(); };
  }, [password, username]);
  function start(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setNote("");
    keep({ password: String(new FormData(event.currentTarget).get("password")), mic: "" });
  }
  return <section className="panel stack" aria-label="Reaction clips">
    <strong>Reaction clips</strong>
    {!saved ? <>
      <p className="small-text">Suggest clips when you react, not when the game is loud. In OBS, open Tools → WebSocket Server Settings, turn the server on, choose Show Connect Info and copy the password here. It stays in this dock and is never sent to S.V.E.R.</p>
      <form className="row wrap" onSubmit={start}>
        <label className="field"><span>OBS WebSocket password</span><input name="password" type="password" autoComplete="off" /></label>
        <button className="small">Connect</button>
      </form>
    </> : <>
      {connected && <label className="field"><span>Your microphone</span><select value={mic} onChange={e => keep({ ...saved, mic: e.target.value })}>
        <option value="">Choose…</option>
        {[...new Set([...names, ...(mic ? [mic] : [])])].map(name => <option key={name}>{name}</option>)}
      </select></label>}
      <p className="small-text" role="status">{!connected ? note || "Connecting to OBS…" : !mic ? "Choose the source that carries only your voice." : muted ? "Your microphone is muted in OBS." : hearing ? "Hearing you. Clips follow your reactions." : "Talk normally for about 30 seconds so it learns your voice."}</p>
      <button type="button" className="small quiet" onClick={() => { keep(null); setConnected(false); setNote(""); }}>Turn off</button>
    </>}
    {!saved && note && <p role="alert" className="form-message error">{note}</p>}
  </section>;
}
