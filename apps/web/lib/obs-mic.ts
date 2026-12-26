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

/** Levels are peaks, 0 to 1; times are in seconds. The same rules as S.V.E.R Desktop's mic highlights. */
export class Voice {
  private at: number | null = null;
  private fast = 0;
  private usual = 0;
  private speech = 0;
  private heardAt = -Infinity;
  private reactedAt = -Infinity;
  /** Takes one level; true once per reaction: about 2 seconds well above how the streamer usually talks. */
  level(peak: number, now: number) {
    const dt = this.at === null ? 0 : Math.min(Math.max(now - this.at, 0), 1);
    this.at = now;
    this.fast += (peak - this.fast) * Math.min(dt / 2, 1);
    // Only talking counts as usual, not the silence between; the first minute is a plain average.
    if (peak >= 0.05 && dt > 0) {
      this.speech += dt;
      this.heardAt = now;
      this.usual += (peak - this.usual) * dt / Math.min(this.speech, 60);
    }
    // shortcut: 1.5 times is a first guess; tune it on recordings with a separate mic track.
    const reacted = this.speech >= 10 && this.fast >= 0.3 && this.fast >= 1.5 * this.usual && now - this.reactedAt >= 60;
    if (reacted) this.reactedAt = now;
    return reacted;
  }
  /** Whether the microphone is known to work: 10 seconds of talking heard, the last within 10 minutes. */
  hearing(now: number) { return this.speech >= 10 && now - this.heardAt < 600; }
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
