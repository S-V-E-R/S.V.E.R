import type { Result } from "./api";

export type LinkProblem = { title: string; body: string; retry: boolean };

/**
 * What the Beacons tab shows instead of a linked Beacon, or null when it can play. The app has no 18+
 * confirmation yet, so an 18+ Beacon gets a message, not the server's prompt to confirm.
 */
export function linkProblem(id: string, result: Result<{ beacon?: { id: string; mature: boolean } }>): LinkProblem | null {
  const adult = { title: "This Beacon is 18+", body: "The app doesn't open links to 18+ Beacons yet.", retry: false };
  if (result.ok && result.data.beacon?.id === id) return result.data.beacon.mature ? adult : null;
  // `/beacons/feed` and `/beacons/shelf` answer 200 with no Beacon in them.
  if (result.ok || result.status === 404 || result.status === 400) return { title: "This Beacon isn't available", body: "It was removed, or the link is wrong.", retry: false };
  // The server asks only guests to confirm their age (`accessible` in beacons/mod.rs). Any other refusal,
  // such as under 18, a block or a ban, says why.
  if (result.status === 403) return result.error.startsWith("Confirm ") ? adult : { title: "You can't watch this Beacon", body: result.error, retry: false };
  return { title: "This Beacon didn't load", body: result.error, retry: true };
}
