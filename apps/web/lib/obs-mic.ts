/** Reaction clips from OBS: the dock reads the microphone's own level from OBS's WebSocket server, apart from the game. */

/** Where the dock keeps the OBS password and the chosen microphone, in this browser only. */
export const KEY = "sver-obs-mic";
/** Signing out on this device also forgets them. */
export function forgetObs() { try { localStorage.removeItem(KEY); } catch { /* storage blocked: nothing was kept */ } }

/** OBS WebSocket v5: base64(sha256(base64(sha256(password + salt)) + challenge)). */
export async function obsAuth(password: string, salt: string, challenge: string) {
  const hash = async (text: string) => btoa(String.fromCharCode(...new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text)))));
  return hash(await hash(password + salt) + challenge);
}

/** How loud one sound is against its own usual, second by second, in decibels. */
class Loudness {
  private at: number | null = null;
  private start = 0;
  private sum = 0;
  private heard = 0;
  private before: number | null = null;
  private mean = 0;
  private variance = 0;
  /** Seconds with sound so far. */
  seconds = 0;
  private floor: number;
  constructor(floor: number) { this.floor = floor; }
  /** Takes a peak (0 to 1); at the end of each second, how far the last 2 were above usual (null: too quiet or still learning), otherwise undefined. */
  add(peak: number, now: number) {
    if (this.at === null) this.start = now;
    const dt = this.at === null ? 0 : Math.min(Math.max(now - this.at, 0), 1);
    this.at = now;
    if (peak >= this.floor) { this.sum += peak * dt; this.heard += dt; }
    if (now - this.start < 1) return undefined;
    // The pauses between words don't count, and neither does a knock.
    const level = this.heard >= 0.4 ? 20 * Math.log10(this.sum / this.heard) : null;
    const pair = level === null || this.before === null ? null : (level + this.before) / 2;
    this.start = now; this.sum = 0; this.heard = 0; this.before = level;
    if (pair === null) return null;
    const db = pair - this.mean, sd = db / Math.max(Math.sqrt(this.variance), 1.5), known = this.seconds >= 30;
    // The usual follows the last 5 minutes of sound.
    const share = 1 / Math.min(++this.seconds, 300);
    this.mean += db * share;
    this.variance = (1 - share) * (this.variance + share * db * db);
    return known ? { db, sd } : null;
  }
}

/** How far above usual the voice and the rest of the sound were, in standard deviations. */
export type Reaction = { voice: number; game: number };
/** The streamer's voice against how they usually talk, with the game's sound beside it. Levels are peaks, 0 to 1; times are in seconds. */
export class Voice {
  private voice = new Loudness(0.05);
  private sound = new Loudness(0.01);
  private games: number[] = [];
  private heardAt = -Infinity;
  private reactedAt = -Infinity;
  private reacted = 0;
  private rising: { best: number; since: number } | null = null;
  /** Takes one level of each; a reaction once its loudest second is known, at most one every 15 seconds unless it is clearly stronger. */
  level(peak: number, game: number, now: number): Reaction | null {
    if (peak >= 0.05) this.heardAt = now;
    const sound = this.sound.add(game, now), voice = this.voice.add(peak, now);
    if (sound !== undefined) this.games = [...this.games, sound?.sd ?? 0].slice(-10);
    if (voice === undefined) return null;
    // shortcut: 2 deviations and 3 dB are first guesses; tune them on recordings with a separate mic track.
    const up = voice !== null && voice.sd >= 2 && voice.db >= 3;
    if (up && !this.rising && (now - this.reactedAt >= 15 || voice.sd >= this.reacted + 1)) this.rising = { best: 0, since: now };
    if (!this.rising) return null;
    if (up) this.rising.best = Math.max(this.rising.best, voice.sd);
    if (up && now - this.rising.since < 4) return null;
    const { best } = this.rising;
    this.rising = null;
    this.reactedAt = now;
    this.reacted = best;
    return { voice: best, game: Math.max(0, ...this.games) };
  }
  /** Whether the microphone is known to work: 30 seconds of talking heard, the last within 10 minutes. */
  hearing(now: number) { return this.voice.seconds >= 30 && now - this.heardAt < 600; }
}

type Listener = {
  /** Connected: the microphone OBS itself calls "Mic/Aux", if it has one. */
  ready: (mic: string | null) => void;
  /** About 20 times a second: every sound source's peak as streamed, null while it's muted. */
  levels: (levels: Map<string, number | null>) => void;
  closed: (wrongPassword: boolean) => void;
};
type Meter = { inputName: string; inputLevelsMul: number[][] };
/** Each channel is [average, peak, peak before mute and volume]: sound only in the last is a muted source. */
export function peaks(inputs: Meter[]) {
  const top = (input: Meter, at: number) => Math.max(0, ...input.inputLevelsMul.map(channel => channel[at]));
  return new Map(inputs.map(input => [input.inputName, top(input, 1) === 0 && top(input, 2) > 0 ? null : top(input, 1)]));
}
/** Listens to OBS's sound levels on this computer; returns a function that stops. */
export function listenToObs(password: string, on: Listener, url = "ws://127.0.0.1:4455") {
  const socket = new WebSocket(url, "obswebsocket.json");
  socket.onmessage = async event => {
    const { op, d } = JSON.parse(event.data);
    if (op === 0) {
      const authentication = d.authentication && await obsAuth(password, d.authentication.salt, d.authentication.challenge);
      // Only the high-volume InputVolumeMeters events.
      socket.send(JSON.stringify({ op: 1, d: { rpcVersion: 1, eventSubscriptions: 1 << 16, authentication } }));
    } else if (op === 2) socket.send(JSON.stringify({ op: 6, d: { requestType: "GetSpecialInputs", requestId: "mic" } }));
    else if (op === 7) on.ready(d.responseData?.mic1 ?? null);
    else if (op === 5) on.levels(peaks(d.eventData.inputs));
  };
  socket.onclose = event => on.closed(event.code === 4009);
  return () => { socket.onclose = null; socket.onmessage = null; socket.close(); };
}
