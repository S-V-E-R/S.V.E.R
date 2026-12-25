import type { Result } from "./api";

export type LinkProblem = { title: string; body: string; retry: boolean; login?: boolean };

/**
 * What the Beacons tab shows instead of a linked Beacon, or null when it can play. The server decides who
 * may watch an 18+ Beacon. The app has no 18+ confirmation for guests yet, so they are offered Log in.
 */
export function linkProblem(id: string, result: Result<{ beacon?: { id: string } }>): LinkProblem | null {
  if (result.ok && result.data.beacon?.id === id) return null;
  // `/beacons/feed` and `/beacons/shelf` answer 200 with no Beacon in them.
  if (result.ok || result.status === 404 || result.status === 400) return { title: "This Beacon isn't available", body: "It was removed, or the link is wrong.", retry: false };
  // The server asks only guests to confirm their age (`accessible` in beacons/mod.rs). Any other refusal,
  // such as under 18, a block or a ban, says why.
  if (result.status === 403 && result.error.startsWith("Confirm ")) return { title: "This Beacon is 18+", body: "If you're 18 or older, log in to watch it in the app.", retry: false, login: true };
  if (result.status === 403) return { title: "You can't watch this Beacon", body: result.error, retry: false };
  return { title: "This Beacon didn't load", body: result.error, retry: true };
}
