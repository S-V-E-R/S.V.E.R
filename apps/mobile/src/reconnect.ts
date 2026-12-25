// The website's rule, kept the same (apps/web/lib/playback-start.ts).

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
