// Starting a loaded live transport (docs/LIVE_STREAMS.md "Player and viewer accounting").

type Media = { muted: boolean; play(): Promise<void> };

/**
 * Plays a transport that has just been attached. `started` resolves on the first "playing" event
 * and rejects at the startup timeout; `dropped` rejects when the transport fails.
 *
 * Resolves true once media plays. Resolves false when even muted autoplay is refused: the stream
 * stays loaded behind a Play button and no timeout tears it down while the viewer decides.
 * Rejects on the timeout or a drop, also while play() is still waiting for the first frame, which
 * is what a WebRTC connection that never gets through looks like (UDP blocked by a firewall or
 * VPN). The caller then moves on to the next transport.
 *
 * `hold`: the viewer has paused (held), so nothing is played for them. `started` is then the first
 * loaded picture, and it waits for their Play. Asked again when play() is refused, because pausing
 * before the first picture ends it like a refused autoplay.
 */
export async function startPlaying(media: Media, started: Promise<void>, dropped: Promise<never>, onAutoMuted: () => void, hold: () => boolean = () => false): Promise<boolean> {
  if (hold()) { await Promise.race([dropped, started]); return true; }
  // Once this start is given up, a late refusal (the next transport's load aborts the pending
  // play()) must not mute or play the element for the transport after it.
  let abandoned = false;
  const playback = media.play().then(() => true, () => {
    if (abandoned || media.muted || hold()) return false;
    // Browsers may refuse autoplay with sound: start muted, with an Unmute button.
    media.muted = true;
    onAutoMuted();
    return media.play().then(() => true, () => false);
  });
  try {
    const allowed = await Promise.race([dropped, started.then(() => true), playback]);
    if (allowed) await Promise.race([dropped, started]);
    return allowed;
  } catch (error) {
    abandoned = true;
    throw error;
  }
}

/** Where the viewer pressed pause: the video element, and the broadcast in it. */
export type Pause = { media: unknown; broadcast: string } | null;
/**
 * Whether a restart keeps the viewer paused, whatever caused it: a drop, 480p being withdrawn, the
 * server preferring another transport, or their own choice of quality or captions. A new broadcast,
 * or a new player (back from Rewind, or past the mature warning), plays.
 */
export function held(pause: Pause, media: unknown, broadcast: string): boolean {
  return pause !== null && pause.media === media && pause.broadcast === broadcast;
}

export type Transport = "webrtc" | "hls";
/**
 * The transports to try, in order. While the streamer is away only one, because the other would only
 * play the last seconds over: the preferred one, or HLS if that is what last played (this viewer's
 * network may block WebRTC).
 */
export function transports(preferred: Transport, away: boolean, played: Transport | null): Transport[] {
  if (away) return [played === "hls" ? "hls" : preferred];
  return preferred === "webrtc" ? ["webrtc", "hls"] : ["hls", "webrtc"];
}

/**
 * How long a player keeps trying by itself after a drop: the 60-second reconnect window, then up to
 * 15 seconds for the returning stream to start and a few more to be confirmed live.
 */
export const DROP_WINDOW = 90_000;
/**
 * Called when the picture stops or a start fails: since when a drop has kept it away, or null when
 * it isn't one and the viewer gets Retry. `dropped`: it was playing, or the server says the
 * streamer is reconnecting; either starts the window again.
 */
export function dropSince(since: number | null, dropped: boolean, now: number): number | null {
  if (dropped) return now;
  return since !== null && now - since < DROP_WINDOW ? since : null;
}

/** What has reached the viewer so far. `rtc`: the WebRTC connection's own counts, because over WebRTC currentTime runs on with nothing arriving. */
export type Arrived = { time: number; rtc?: { frames: number; bytes: number } };
/**
 * Whether media arrived between two looks. Over WebRTC that is decoded pictures; bytes stand in where
 * pictures may rightly stop: nobody is looking (`seen` false: a hidden tab, a paused video) or the
 * stream has only sound.
 */
export function arriving(was: Arrived, now: Arrived, seen: boolean): boolean {
  if (!was.rtc || !now.rtc) return now.time !== was.time;
  return now.rtc.frames > was.rtc.frames || ((!seen || now.rtc.frames === 0) && now.rtc.bytes > was.rtc.bytes);
}
/**
 * What to do about a picture that has stood still for `ms`. Ask the server first, and keep asking
 * while the streamer is away: starting again then would only play the last seconds over. HLS is left
 * to hls.js, which rides out a slow connection and picks a returning stream up by itself, unless it
 * is still stuck after a known drop. (HLS carries the big audiences, so it doesn't ask meanwhile.)
 */
export function stuck(ms: number, now: Arrived, dropped: boolean, away: boolean, asked: boolean): "wait" | "ask" | "restart" {
  if (ms < 5000 || (!now.rtc && (away || !dropped))) return "wait";
  return away || !asked ? "ask" : "restart";
}
