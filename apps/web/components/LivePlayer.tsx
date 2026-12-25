"use client";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useCallback, useContext, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { send, useLoad } from "../lib/client-api";
import { PlayerEffects } from "./BoardEffects";
import { ReportButton, TakeDownLink } from "./Report";
import { LocalTime } from "./Text";
import { Turnstile } from "./Turnstile";
import { UpNext } from "./UpNext";
import { RecordedPlayer } from "./RecordedPlayer";
import { LiveVideoTools } from "./LiveVideoTools";
import { PlayerSettings, Uptime } from "./PlayerSettings";
import { CaptionOverlay, type CaptionStyle } from "./CaptionOverlay";
import { AdBreak } from "./Ads";
import { MiniBar, useMiniPlayer } from "./MiniPlayer";
import { PlayerView, WatchViewContext } from "./WatchLayout";
import { takeSource } from "../lib/view-source";
import { type Arrived, type Pause, type Transport, arriving, dropSince, held, startPlaying, stuck, transports } from "../lib/playback-start";
import { tagHref } from "../lib/tags";

type Playback = { webrtc: string | null; hls: string | null; preferred: "webrtc" | "hls"; low?: { webrtc: string | null; hls: string | null } | null };
type Raid = { id: string; status: "countdown" | "cancelled" | "moved" | "failed"; execute_at: string; target: { username: string; display_name: string; mature?: boolean } };
type WarActivity = { code: string; title: string; detail: string; counts: boolean; rules: string[]; checkpoint_at: string | null; faction: string | null };
type Live =
  | { live: false; hosting?: { username: string; display_name: string } }
  | { live: true; broadcast_id: string; state: "LIVE" | "RECONNECTING"; title: string; category: string | null; tags?: string[]; started_at: string; viewers: number; is_owner: boolean; banned?: boolean; mature?: boolean; paid_promotion?: boolean; mature_warn?: boolean; mature_blocked?: boolean; playback: Playback | null; raid?: Raid | null; captions?: boolean; caption_style?: CaptionStyle; ad_break?: { id: string; ends_at: string; sample?: boolean } | null; war?: WarActivity };
// "reconnecting" waits to try again after a drop; "retrying" is that try.
type Phase = "loading" | "playing" | "reconnecting" | "retrying" | "blocked" | "failed";

let cachedBrowserId = "";
/** Random first-party ID so a guest counts once across tabs. Never derived from the IP. */
function browserId() {
  if (cachedBrowserId) return cachedBrowserId;
  try {
    cachedBrowserId = localStorage.getItem("sver-browser") || crypto.randomUUID();
    localStorage.setItem("sver-browser", cachedBrowserId);
  } catch {
    cachedBrowserId = crypto.randomUUID();
  }
  return cachedBrowserId;
}

/** SRS WHEP: one recvonly offer, the answer comes back in the response body. */
// Mature label (docs/CHANNEL_ADDITIONS.md): an adult's or guest's "Watch" lasts 30 days per channel
// when signed in, and for the browser session when signed out.
const MATURE_KEY = "sver:mature-ok:";
const matureListeners = new Set<() => void>();
function matureStore(signedIn: boolean): Storage | null {
  try { return signedIn ? localStorage : sessionStorage; } catch { return null; }
}
function matureAccepted(username: string, signedIn: boolean): boolean {
  try { return Number(matureStore(signedIn)?.getItem(MATURE_KEY + username.toLowerCase()) ?? 0) > Date.now(); } catch { return false; }
}
function acceptMature(username: string, signedIn: boolean) {
  try { matureStore(signedIn)?.setItem(MATURE_KEY + username.toLowerCase(), String(Date.now() + 30 * 86_400_000)); } catch { /* storage unavailable: ask again next time */ }
  matureListeners.forEach(listener => listener());
}
function onMature(listener: () => void) { matureListeners.add(listener); return () => { matureListeners.delete(listener); }; }

// Closed captions on or off, remembered per browser (in memory only when storage is blocked).
const captionListeners = new Set<() => void>();
let captionsMemory: boolean | null = null;
function captionsPreferred(): boolean {
  if (captionsMemory !== null) return captionsMemory;
  try { return localStorage.getItem("sver-captions") === "on"; } catch { return false; }
}
function setCaptionsPreferred(on: boolean) {
  captionsMemory = on;
  try { localStorage.setItem("sver-captions", on ? "on" : "off"); } catch { /* storage blocked: this page only */ }
  captionListeners.forEach(listener => listener());
}
function onCaptions(listener: () => void) { captionListeners.add(listener); return () => { captionListeners.delete(listener); }; }

// The 480p option (docs/LIVE_STREAMS.md), remembered per browser like captions.
const qualityListeners = new Set<() => void>();
let lowMemory: boolean | null = null;
function lowPreferred(): boolean {
  if (lowMemory !== null) return lowMemory;
  try { return localStorage.getItem("sver-quality") === "480"; } catch { return false; }
}
function setLowPreferred(on: boolean) {
  lowMemory = on;
  try { localStorage.setItem("sver-quality", on ? "480" : "source"); } catch { /* storage blocked: this page only */ }
  qualityListeners.forEach(listener => listener());
}
function onQuality(listener: () => void) { qualityListeners.add(listener); return () => { qualityListeners.delete(listener); }; }

// The connection feeding each video, for what it has really delivered.
const peers = new WeakMap<HTMLVideoElement, RTCPeerConnection>();
async function arrived(video: HTMLVideoElement): Promise<Arrived> {
  const stats = await peers.get(video)?.getStats().catch(() => null);
  if (!stats) return { time: video.currentTime };
  const rtc = { frames: 0, bytes: 0 };
  stats.forEach(report => {
    if (report.type !== "inbound-rtp") return;
    rtc.frames += report.framesDecoded ?? 0;
    rtc.bytes += report.bytesReceived ?? 0;
  });
  return { time: video.currentTime, rtc };
}

export async function startWebRtc(video: HTMLVideoElement, url: string, onFatal: () => void, abandoned?: AbortSignal): Promise<() => void> {
  const pc = new RTCPeerConnection();
  // Given up before the answer came: closed at once, or it would take the video over when it does.
  abandoned?.addEventListener("abort", () => pc.close());
  pc.addTransceiver("video", { direction: "recvonly" });
  pc.addTransceiver("audio", { direction: "recvonly" });
  const stream = new MediaStream();
  pc.ontrack = event => { stream.addTrack(event.track); video.srcObject = stream; };
  pc.onconnectionstatechange = () => { if (pc.connectionState === "failed" || pc.connectionState === "disconnected") onFatal(); };
  try {
    await pc.setLocalDescription(await pc.createOffer());
    const response = await fetch(url, { method: "POST", body: pc.localDescription?.sdp, headers: { "Content-Type": "application/sdp" }, signal: AbortSignal.timeout(8000) });
    if (!response.ok) throw new Error("WebRTC playback was refused.");
    await pc.setRemoteDescription({ type: "answer", sdp: await response.text() });
  } catch (error) {
    pc.close();
    throw error;
  }
  peers.set(video, pc);
  return () => { peers.delete(video); pc.close(); video.srcObject = null; };
}

export async function startHls(video: HTMLVideoElement, url: string, onFatal: () => void): Promise<() => void> {
  // hls.js wherever Media Source works, so the live-edge settings below apply in every browser
  // (some now play HLS natively, with their own, deeper buffering); native HLS only without it.
  const { default: Hls } = await import("hls.js");
  if (!Hls.isSupported()) {
    if (!video.canPlayType("application/vnd.apple.mpegurl")) throw new Error("This browser can't play the stream.");
    video.src = url;
    video.addEventListener("error", onFatal);
    return () => { video.removeEventListener("error", onFatal); video.removeAttribute("src"); video.load(); };
  }
  // Measured October 7, 2026: with the defaults the CDN path ran 3.5 s behind direct WebRTC
  // (about 5 s end to end, the limit). Hold about 2 s behind the live edge (1-second segments),
  // jump back past 6 s, and after a stall catch up by playing up to 10% faster.
  const hls = new Hls({ lowLatencyMode: true, liveSyncDuration: 2, liveMaxLatencyDuration: 6, maxLiveSyncPlaybackRate: 1.1 });
  hls.on(Hls.Events.ERROR, (_event, data) => { if (data.fatal) onFatal(); });
  hls.loadSource(url);
  hls.attachMedia(video);
  return () => hls.destroy();
}

/** Resolves when media is actually playing (or on another `event`), rejects after `ms` (the WebRTC startup timeout). */
export function playingWithin(video: HTMLVideoElement, ms: number, event: "playing" | "loadeddata" = "playing") {
  return new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => { video.removeEventListener(event, done); reject(new Error("timeout")); }, ms);
    function done() { clearTimeout(timer); resolve(); }
    video.addEventListener(event, done, { once: true });
  });
}

/**
 * Live player for a channel. Shows `children` (the offline banner) when the channel isn't live.
 * `initialLive` (what the server saw) shows a loading note instead of that banner until the first load.
 * WebRTC first when offered; on failure or an 8-second startup timeout it falls back to HLS.
 * Uses native controls for keyboard, volume and captions; full screen is theater on a watch page.
 */
export function LivePlayer({ username, focused = false, signedIn = false, nested = false, magnetLane, muted, onUnmute, followRaids = true, initialLive = false, children }: { username: string; focused?: boolean; signedIn?: boolean; nested?: boolean; magnetLane?: string; muted?: boolean; onUnmute?: () => void; followRaids?: boolean; initialLive?: boolean; children?: React.ReactNode }) {
  const router = useRouter();
  const [live, setLive] = useState<Live | null>(null);
  const [unreachable, setUnreachable] = useState(false);
  const [lastRaid, setLastRaid] = useState<Raid | null>(null);
  const [phase, setPhase] = useState<Phase>("loading");
  // Autoplay with sound was refused, so the stream started muted; the Unmute button turns it on.
  const [autoMuted, setAutoMuted] = useState(false);
  // Which transport is playing, so board effects wait for this player's own delay.
  const [transport, setTransport] = useState<Transport | null>(null);
  const played = useRef<Transport | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [rewind, setRewind] = useState<string | null>(null);
  // Paused by the viewer (a stray click on the video pauses it): offer the way back to live.
  const [paused, setPaused] = useState(false);
  // What they paused, so no restart plays it for them (held).
  const pause = useRef<Pause>(null);
  // Closed captions from OBS (docs/COMMUNITY.md). Browsers drop caption data from WebRTC, so
  // turning them on plays the stream over HLS, a few seconds further behind live.
  const captionsOn = useSyncExternalStore(onCaptions, captionsPreferred, () => false);
  const lowOn = useSyncExternalStore(onQuality, lowPreferred, () => false);
  const video = useRef<HTMLVideoElement>(null);
  // On a watch page full screen is theater, so chat can stay: our button replaces the browser's
  // (Chrome and Edge; others don't let a page hide theirs).
  const theater = !!useContext(WatchViewContext)?.canTheater;
  // Scrolled past, the stream follows in the corner; of a co-stream, only the tile being heard.
  const { ref: slot, mini, height, back, close } = useMiniPlayer(!muted);
  // During a streamer's ad break the stream keeps playing behind the ad, muted (docs/ADVERTISERS.md).
  const [adOn, setAdOn] = useState(false);
  useEffect(() => {
    const element = video.current;
    if (!element || !adOn) return;
    const was = element.muted;
    element.muted = true;
    return () => {
      const playing = !element.paused;
      element.muted = was;
      if (!playing || !element.paused) return;
      // Opened mid-break and never clicked: the browser refused the sound and paused the stream,
      // so keep it playing muted with the Unmute button.
      element.muted = true;
      setAutoMuted(true);
      void element.play().catch(() => {});
    };
  }, [adOn]);
  // Guests pass a security check once per session before they count (viewer integrity).
  const [sitekey, setSitekey] = useState<string | null>(null);
  const token = useRef("");
  const onToken = useCallback((value: string) => { token.current = value; }, []);
  const path = `/api/channels/${encodeURIComponent(username)}/live`;
  // Raids: pushed over chat for an instant start, otherwise found by the regular poll.
  const [pushed, setPushed] = useState<Raid | null | undefined>(undefined);
  const [stayed, setStayed] = useState("");
  const [now, setNow] = useState(() => Date.now());
  const arrivedFrom = useRef<string | null>(null);
  useEffect(() => { arrivedFrom.current = new URLSearchParams(window.location.search).get("raid"); }, []);
  // How this viewer got here, for the streamer's analytics; a hosted stream counts as a host.
  const viewSource = useRef<{ source: string; referrer?: string }>({ source: "direct" });
  useEffect(() => { viewSource.current = nested ? { source: "host" } : takeSource(username); }, [nested, username]);
  useEffect(() => {
    const onRaid = (event: Event) => {
      const detail = (event as CustomEvent<{ channel: string; raid: Raid | null }>).detail;
      if (detail.channel === username.toLowerCase()) setPushed(detail.raid);
    };
    window.addEventListener("sver:raid", onRaid);
    return () => window.removeEventListener("sver:raid", onRaid);
  }, [username]);

  const load = useCallback(async () => {
    // `?transport=hls` on the page asks for HLS (the CDN path), e.g. for latency checks.
    const hlsOnly = new URLSearchParams(window.location.search).get("transport") === "hls";
    const result = await send<Live>("GET", hlsOnly ? `${path}?transport=hls` : path);
    // A failed load isn't "offline": before anything has loaded it shows an error with a retry.
    setUnreachable(!result.ok);
    if (!result.ok) return;
    const data = result.data;
    // An ad break that starts while the tab is hidden waits until it's back: a floating stream would
    // only go silent, with the ad and its note out of sight.
    setLive(was => document.hidden && data.live ? { ...data, ad_break: was?.live ? was.ad_break : null } : data);
    if (result.data.live) setLastRaid(result.data.raid ?? null);
  }, [path]);
  useLoad(load);
  // A hidden tab asks only while it floats or is trying again, or it would never learn that the stream ended.
  const trying = !!live?.live && (phase === "reconnecting" || phase === "retrying");
  useEffect(() => {
    const timer = setInterval(() => { if (!document.hidden || trying || (video.current && document.pictureInPictureElement === video.current)) void load(); }, 15000);
    return () => clearInterval(timer);
  }, [load, trying]);
  // A saved title or category is pushed over chat; each viewer waits up to 2s so they don't all reload at once.
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const onInfo = (event: Event) => {
      if ((event as CustomEvent<{ channel: string }>).detail.channel !== username.toLowerCase()) return;
      clearTimeout(timer);
      timer = setTimeout(() => void load(), Math.random() * 2000);
    };
    window.addEventListener("sver:stream-info", onInfo);
    return () => { clearTimeout(timer); window.removeEventListener("sver:stream-info", onInfo); };
  }, [username, load]);

  const broadcast = live?.live ? live.broadcast_id : null;
  // Plain strings so a poll returning the same URLs does not restart playback.
  // The 480p choice applies while the stream offers it; otherwise the source plays.
  const low = live?.live ? live.playback?.low ?? null : null;
  const source = low && lowOn ? low : live?.live ? live.playback : null;
  const webrtc = source?.webrtc ?? null;
  const hls = source?.hls ?? null;
  // A renewed CDN token changes the URL but not the stream: keep playing, use the newest on a restart.
  const hlsKey = hls?.replace(/\/bcdn_token=[^/]*/, "") ?? null;
  const hlsUrl = useRef(hls);
  useEffect(() => { hlsUrl.current = hls; }, [hls]);
  const preferred = live?.live ? live.playback?.preferred ?? null : null;
  // The streamer dropped, or is back but not confirmed live yet. An old answer doesn't count: with
  // the server out of reach the player stops after its window instead of trying for good.
  const away = !unreachable && !!live?.live && live.state === "RECONNECTING";
  const awayNow = useRef(away);
  useEffect(() => { awayNow.current = away; }, [away]);
  // Since when a drop has kept the picture from this viewer; null while it plays (dropSince).
  const down = useRef<number | null>(null);
  const isOwner = live?.live ? live.is_owner : false;
  const captioned = !!(live?.live && live.captions);
  // Captions come on for an ad break, so muted viewers keep following along (docs/ADS.md).
  const wantCaptions = captioned && (captionsOn || adOn);
  const accepted = useSyncExternalStore(onMature, () => matureAccepted(username, !!signedIn), () => false);
  // A labeled stream waits behind the warning: nothing plays until the viewer chooses Watch.
  const warning = !!(live?.live && live.mature && live.mature_warn !== false && !live.is_owner && !accepted);
  // Remember that this page saw the stream live, so its end can offer the next stream.
  const [ended, setEnded] = useState(false);
  const wasLive = useRef(false);
  useEffect(() => {
    if (live?.live) wasLive.current = true;
    else if (live && wasLive.current && !isOwner) setEnded(true);
  }, [live, isOwner]);
  // The last raid seen while live: a stream can end during a raid's countdown, and the raid still
  // takes viewers along (it wins over the stream-end countdown).
  const polled = live?.live ? live.raid ?? null : lastRaid;
  const raid = pushed === undefined ? polled : pushed;
  const counting = followRaids && raid && raid.status !== "cancelled" && raid.status !== "failed" && stayed !== raid.id ? raid : null;
  const moving = useRef("");
  useEffect(() => { if (video.current && muted !== undefined) video.current.muted = muted; }, [muted, broadcast]);

  // Countdown: at zero the player asks whether the raid went ahead, then moves to the target.
  useEffect(() => {
    if (!counting) return;
    const timer = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(timer);
  }, [counting]);
  useEffect(() => {
    if (!counting || isOwner || now < Date.parse(counting.execute_at) || moving.current === counting.id) return;
    moving.current = counting.id;
    void send<Raid>("GET", `/api/raids/${counting.id}`).then(result => {
      // A full page load on purpose: the target gets a fresh player, chat socket and raid link.
      // eslint-disable-next-line @next/next/no-location-assign-relative-destination
      if (result.ok && result.data.status === "moved") window.location.assign(`/${result.data.target.username}${focused ? "/live" : ""}?raid=${counting.id}`);
      else setStayed(counting.id);
    });
  }, [counting, now, isOwner, focused]);

  // Start (or restart, on `attempt`) playback for the current broadcast; the cleanup stops the retired transport.
  useEffect(() => {
    const element = video.current;
    if (rewind || warning || !broadcast || !element || (!webrtc && !hlsKey)) return;
    let stop: (() => void) | null = null;
    let cancelled = false;
    const abandoned = new AbortController();
    // A transport error once playing reconnects; one during startup moves on to the next transport.
    let playing = false;
    let dropStartup = () => {};
    const lost = (dropped: boolean) => {
      down.current = dropSince(down.current, dropped, Date.now());
      setPhase(down.current === null ? "failed" : "reconnecting");
      // Giving up on what may be an old poll: ask whether the streamer is reconnecting.
      if (down.current === null) void load();
    };
    const fail = () => {
      if (cancelled) return;
      if (!playing) { dropStartup(); return; }
      playing = false;
      lost(true);
      // Know whether the streamer is away before trying again.
      void load();
    };
    (async () => {
      setPhase(down.current === null ? "loading" : "retrying");
      const hold = () => held(pause.current, element, broadcast);
      const order = transports(preferred === "webrtc" && !wantCaptions ? "webrtc" : "hls", down.current !== null && awayNow.current, played.current);
      for (const kind of order) {
        const url = kind === "webrtc" ? webrtc : hlsUrl.current;
        if (!url || cancelled) continue;
        try {
          const dropped = new Promise<never>((_, reject) => { dropStartup = () => reject(new Error("transport")); });
          dropped.catch(() => {});
          stop = kind === "webrtc" ? await startWebRtc(element, url, fail, abandoned.signal) : await startHls(element, url, fail);
          if (cancelled) { stop(); break; }
          const started = playingWithin(element, 8000, hold() ? "loadeddata" : "playing");
          started.catch(() => {});
          // Muted autoplay if sound is refused; behind a Play button if even that is refused. The
          // 8-second timeout also covers a play() still waiting for a first frame, so a direct
          // connection that never gets through moves on to HLS instead of loading forever.
          const allowed = await startPlaying(element, started, dropped, () => { if (!cancelled) setAutoMuted(true); }, hold);
          if (!allowed) { playing = true; if (!cancelled) { setPhase("blocked"); setTransport(kind); } return; }
          playing = true;
          if (!cancelled) { down.current = null; played.current = kind; setPhase("playing"); setTransport(kind); }
          return;
        } catch {
          stop?.();
          stop = null;
        }
      }
      if (!cancelled) lost(awayNow.current);
    })();
    return () => { cancelled = true; abandoned.abort(); stop?.(); };
  }, [broadcast, webrtc, hlsKey, preferred, attempt, rewind, warning, wantCaptions, load]);

  // An error screen gives way once the server says the streamer dropped.
  if (phase === "failed" && away) setPhase("reconnecting");
  // Try again a few seconds later, for as long as the drop may last; the broadcast ending stops it.
  // Everyone watching lost the picture at once, so each waits a slightly different time.
  useEffect(() => {
    if (phase !== "reconnecting") return;
    const timer = setTimeout(() => setAttempt(n => n + 1), 2000 + Math.random() * 2000);
    return () => clearTimeout(timer);
  }, [phase]);

  // While it plays, look every 3 seconds whether media really arrives. A transport that never noticed
  // a drop can sit on its last frame for good: ask the server, then restart it (stuck).
  const watched = useRef(false);
  useEffect(() => {
    watched.current = false;
    if (phase !== "playing") return;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let was: Arrived | null = null;
    let movedAt = Date.now();
    let dropped = false;
    let asked = false;
    const look = async () => {
      const element = video.current;
      const now = element && await arrived(element);
      if (cancelled) return;
      if (awayNow.current) dropped = true;
      const pausedNow = !!element?.paused && !element.ended;
      if (!now || !was || (pausedNow && !now.rtc) || arriving(was, now, !document.hidden && !pausedNow)) {
        if (now && was && !pausedNow) watched.current = true;
        movedAt = Date.now();
        dropped = awayNow.current;
        asked = false;
      } else {
        const next = stuck(Date.now() - movedAt, now, dropped, awayNow.current, asked);
        if (next === "restart") { down.current = Date.now(); setAttempt(n => n + 1); return; }
        if (next === "ask") { asked = !awayNow.current; void load(); }
      }
      was = now;
      timer = setTimeout(look, 3000);
    };
    void look();
    return () => { cancelled = true; clearTimeout(timer); };
  }, [phase, load]);

  // Heartbeat only when media really arrived since the last one; the owner's own preview is never counted.
  useEffect(() => {
    if (!broadcast || isOwner) return;
    // Each attached media (a WebRTC stream, an hls.js blob) has its own timeline, so media_time is
    // reported from the start of the current one: a reload or transport switch then reads as going
    // back, which the server ignores, instead of a jump ahead that excludes the viewer.
    let run: { media: unknown; base: number; last: number } = { media: null, base: 0, last: -1 };
    const timer = setInterval(() => {
      const element = video.current;
      if (!element || element.paused || !watched.current) return;
      watched.current = false;
      const media = element.srcObject ?? element.currentSrc;
      if (media !== run.media) run = { media, base: element.currentTime, last: -1 };
      if (element.currentTime <= run.last) return;
      run.last = element.currentTime;
      const check = token.current;
      token.current = "";
      void send<{ recorded: boolean; needs_turnstile?: boolean }>("POST", `${path}/beat`, { broadcast_id: broadcast, browser_id: browserId(), visible: !document.hidden, media_time: element.currentTime - run.base, turnstile: check || undefined, raid: arrivedFrom.current || undefined, magnet: magnetLane, source: viewSource.current.source, referrer: viewSource.current.referrer }).then(async result => {
        if (!result.ok || !result.data.needs_turnstile) { setSitekey(null); return; }
        const config = await send<{ turnstile_site_key: string }>("GET", "/api/auth/config");
        if (config.ok) setSitekey(config.data.turnstile_site_key);
      });
    }, 10000);
    return () => clearInterval(timer);
  }, [broadcast, isOwner, path, magnetLane]);

  const raidBar = counting && <div className="raid-countdown" role="status">
    {isOwner ? <>Raiding <strong>{counting.target.display_name}</strong> <span aria-hidden="true">in {Math.max(0, Math.ceil((Date.parse(counting.execute_at) - now) / 1000))}s</span><span className="sr-only">within 10 seconds</span>{counting.target.mature && <> (labeled mature: viewers under 18 stay behind)</>} <button type="button" className="small quiet" onClick={() => void send("DELETE", "/api/me/raids").then(r => { if (r.ok) setPushed(null); })}>Cancel raid</button></>
      : <>Raiding <strong>{counting.target.display_name}</strong> <span aria-hidden="true">in {Math.max(0, Math.ceil((Date.parse(counting.execute_at) - now) / 1000))}s</span><span className="sr-only">within 10 seconds</span> <button type="button" className="small quiet" onClick={() => setStayed(counting.id)}>Stay here</button></>}
  </div>;
  if (!live && unreachable) return <div className="live-player"><div className="panel" role="alert"><p>The stream couldn&apos;t be loaded.</p><button type="button" className="small" onClick={() => void load()}>Try again</button></div></div>;
  if (!live && initialLive) return <div className="live-player player-loading"><p className="panel" role="status">Loading the stream…</p></div>;
  if (!live?.live) {
    // An offline channel hosting a live one shows that stream; its viewers count for the target.
    if (live?.hosting && !nested) return <div className="hosting">
      <p className="hosting-bar">Hosting <Link href={`/${live.hosting.username}`}>{live.hosting.display_name}</Link></p>
      <LivePlayer username={live.hosting.username} focused={focused} signedIn={signedIn} nested>{children}</LivePlayer>
    </div>;
    return <>{counting ? raidBar : ended && !nested && <UpNext username={username} focused={focused} />}{children}</>;
  }
  // What's on shows whatever the player can do: title, category, tags, LIVE and uptime.
  const tags = live.tags?.map(tag => <Link key={tag} href={tagHref(tag)} className="chip stream-tag">{tag}</Link>);
  const meta = <div className="live-meta"><span className="live badge">Live</span>{live.mature && <> <span className="chip mature-tag">Mature</span></>}{live.paid_promotion && <> <span className="badge paid-tag">Paid promotion</span></>} <strong>{live.title}</strong>{live.category && <span className="chip">{live.category}</span>}{tags} <span className="muted">{live.viewers.toLocaleString()} watching · <Uptime since={live.started_at} /></span> {!focused && !nested && <Link href={`/${username}/live`}>Watch with chat</Link>}</div>;
  if (live.mature_blocked) return <div className="live-player"><p className="panel" role="status">This stream is labeled mature, so it isn&apos;t available on your account.</p>{meta}{!nested && <UpNext username={username} focused={focused} />}</div>;
  if (warning) return <div className="live-player"><div className="panel mature-warning" role="region" aria-label="Mature stream">
    <p><span className="chip mature-tag">Mature</span> <strong>{live.title}</strong> is labeled mature: it may include violent or horror games, strong language or mature themes.</p>
    <div className="row"><button type="button" onClick={() => acceptMature(username, !!signedIn)}>Watch</button><button type="button" className="quiet" onClick={() => history.length > 1 ? history.back() : router.push("/")}>Go back</button></div>
  </div></div>;
  if (live.banned || (!webrtc && !hls)) return <div className="live-player"><p className="panel" role="status">{live.banned ? "You're banned from this channel, so the stream isn't available while you're signed in." : "This stream can't be played here yet."}</p>{meta}{live.war && <WarActivityNote war={live.war} />}</div>;
  const status = away || phase === "reconnecting" || phase === "retrying" ? "Reconnecting…" : phase === "loading" ? "Loading the stream…" : null;
  // The frame (the video and what is drawn over it) is separate from the details under it, so
  // the phone watch page can pin the frame while the rest scrolls (styles/discovery.css).
  return <div className="live-shell"><div ref={slot} className="live-slot" style={{ minHeight: height }}><div className={`live-player${focused ? " focused" : ""}${adOn ? " ad-on" : ""}${mini ? " mini" : ""}`}>
    {/* eslint-disable-next-line jsx-a11y/media-has-caption -- captions ride in the stream (CEA-608) and show through CaptionOverlay; there is no caption file to attach */}
    {rewind ? <RecordedPlayer id={rewind} autoPlay /> : <video ref={video} controls controlsList={theater ? "nofullscreen" : undefined} playsInline muted={muted} onVolumeChange={event => { if (!event.currentTarget.muted) { setAutoMuted(false); onUnmute?.(); } }} onPause={event => { setPaused(true); if (broadcast && !event.currentTarget.ended) pause.current = { media: event.currentTarget, broadcast }; }} onPlay={() => { setPaused(false); pause.current = null; }} onPlaying={() => setPhase(now => now === "blocked" ? "playing" : now)} aria-label={`${live.title}, live`} />}
    {!rewind && <PlayerEffects username={username} video={video} transport={transport} />}
    {!rewind && status && <p className="player-status" role="status">{status}</p>}
    {!rewind && live.ad_break && (live.ad_break.sample || !live.is_owner) && <AdBreak key={live.ad_break.id} username={username} endsAt={live.ad_break.ends_at} sample={!!live.ad_break.sample} muted={!!muted || autoMuted} signedIn={!!signedIn} captioned={!!captioned} onActive={setAdOn} />}
    {!rewind && phase === "blocked" && <button type="button" className="player-action" onClick={() => {
      const element = video.current;
      if (!element) return;
      const empty = element.readyState < 2;
      // Inside the tap, because some browsers (an iPhone saving power) refuse any later play().
      void element.play().catch(() => {});
      // Nothing loaded yet (paused before the first picture): start again, so a silent connection still moves on.
      if (empty) { pause.current = null; setAttempt(n => n + 1); }
    }}>Play</button>}
    {!rewind && paused && phase === "playing" && <button type="button" className="player-action" onClick={() => {
      const element = video.current;
      if (!element) return;
      // WebRTC is always live; HLS jumps to its live edge.
      if (element.seekable.length) element.currentTime = Math.max(0, element.seekable.end(element.seekable.length - 1) - 2);
      void element.play();
    }}>Jump to live</button>}
    {!rewind && autoMuted && phase === "playing" && <button type="button" className="player-action" onClick={() => { if (video.current) video.current.muted = false; }}>Unmute</button>}
    {!rewind && captioned && <CaptionOverlay key={transport ?? ""} video={video} on={wantCaptions} channel={live.caption_style} isOwner={live.is_owner} />}
    {!rewind && captioned && <button type="button" className="player-cc small" aria-pressed={captionsOn} onClick={() => setCaptionsPreferred(!captionsOn)} title={captionsOn ? "Turn captions off" : "Turn captions on (the stream plays a few seconds further behind live)"}>CC</button>}
    {!rewind && phase === "failed" && <div className="player-action" role="alert"><p>The stream couldn&apos;t be played.</p><button type="button" onClick={() => { pause.current = null; setAttempt(n => n + 1); }}>Retry</button></div>}
    {!rewind && theater && <PlayerView video={video} />}
    {raidBar}
    {mini && <MiniBar back={back} close={close} />}
  </div></div><div className="live-details">
    <LiveVideoTools username={username} signedIn={signedIn || live.is_owner} rewind={!!rewind} onRewind={setRewind} />
    {sitekey && <Turnstile sitekey={sitekey} action="playback" onToken={onToken} size={nested ? "compact" : "normal"} />}
    <div className="live-meta"><span className="live badge">Live</span>{live.mature && <> <span className="chip mature-tag">Mature</span></>}{live.paid_promotion && <> <span className="badge paid-tag">Paid promotion</span></>} <strong>{live.title}</strong>{live.category && <span className="chip">{live.category}</span>}{tags} <span className="muted">{live.viewers.toLocaleString()} watching · <Uptime since={live.started_at} /></span> {!focused && !nested && <Link href={`/${username}/live`}>Watch with chat</Link>}
      {!rewind && <PlayerSettings username={username} broadcast={live.broadcast_id} video={video} transport={transport} browserId={browserId} low={live.playback?.low ? { on: lowOn, set: setLowPreferred } : undefined} />}
      {signedIn && !live.is_owner ? <ReportButton target={{ target_type: "live_stream", target_id: live.broadcast_id }} label="Report stream" /> : <TakeDownLink target={{ target_type: "live_stream", target_id: live.broadcast_id }} />}</div>
    {live.war && <WarActivityNote war={live.war} />}
  </div></div>;
}

/** Eligibility for this broadcast. The polite note speaks only when the status code changes, not on every poll. */
function WarActivityNote({ war }: { war: WarActivity }) {
  const seen = useRef(war.code);
  const [spoken, setSpoken] = useState("");
  useEffect(() => {
    if (seen.current === war.code) return;
    seen.current = war.code;
    setSpoken(war.title);
  }, [war.code, war.title]);
  const when = war.checkpoint_at ? <LocalTime iso={war.checkpoint_at} /> : null;
  return <aside className="war-activity panel" aria-labelledby="war-activity-title">
    <h2 id="war-activity-title">{war.title}</h2>
    <p className="war-activity-links">{war.code === "signed_out" && <><Link href="/login">Log in</Link>{" · "}</>}{war.code === "no_faction" && <><Link href="/welcome">Choose your side</Link>{" · "}</>}{war.code === "unverified" && <><Link href="/account">Account security</Link>{" · "}</>}{war.faction && <Link href={`/factions/${war.faction}#objective`}>Your faction&apos;s objective</Link>}{war.faction && " · "}<Link href="/war-map">War map</Link></p>
    <details>
      <summary>What counts</summary>
      <p>{war.detail}</p>
      {when && <p>If it qualifies, it counts toward the checkpoint at {when}. The checkpoint is when ground can change.</p>}
      <ul>{war.rules.map(rule => <li key={rule}>{rule}</li>)}</ul>
    </details>
    <p className="sr-only" aria-live="polite">{spoken}</p>
  </aside>;
}
