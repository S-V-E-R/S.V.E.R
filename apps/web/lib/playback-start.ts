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
 */
export async function startPlaying(media: Media, started: Promise<void>, dropped: Promise<never>, onAutoMuted: () => void): Promise<boolean> {
  // Once this start is given up, a late refusal (the next transport's load aborts the pending
  // play()) must not mute or play the element for the transport after it.
  let abandoned = false;
  const playback = media.play().then(() => true, () => {
    if (abandoned || media.muted) return false;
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
