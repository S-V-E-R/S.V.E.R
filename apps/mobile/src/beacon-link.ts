import type { Result } from "./api";

export type LinkProblem = { title: string; body: string; retry: boolean };

/**
 * What the Beacons tab shows instead of a linked Beacon, or null when it can play. The app has no 18+
 * confirmation yet, so an 18+ Beacon gets a message, not the server's prompt to confirm.
 */
export function linkProblem(id: string, result: Result<{ beacon?: { id: string; mature: boolean } }>, signedIn: boolean): LinkProblem | null {
  const adult = { title: "This Beacon is 18+", body: "The app doesn't open links to 18+ Beacons yet.", retry: false };
  if (result.ok && result.data.beacon?.id === id) return result.data.beacon.mature ? adult : null;
  // `/beacons/feed` and `/beacons/shelf` answer 200 with no Beacon in them.
  if (result.ok || result.status === 404 || result.status === 400) return { title: "This Beacon isn't available", body: "It was removed, or the link is wrong.", retry: false };
  // Signed out, age is the only refusal. Signed in, the server says which: under 18, or a block or ban.
  if (result.status === 403) return signedIn ? { title: "You can't watch this Beacon", body: result.error, retry: false } : adult;
  return { title: "This Beacon didn't load", body: result.error, retry: true };
}
