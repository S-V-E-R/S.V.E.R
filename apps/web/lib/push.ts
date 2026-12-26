import { send } from "./client-api";

async function currentEndpoint() {
  if (!("serviceWorker" in navigator)) return null;
  const registration = await navigator.serviceWorker.getRegistration("/");
  return (await registration?.pushManager?.getSubscription())?.endpoint ?? null;
}

/**
 * Ties this browser's push alerts to the current sign-in, so ending that sign-in ends them
 * (docs/NOTIFICATIONS.md). Never turns alerts on. Returns this browser's push address while
 * go-live alerts are on here, else null.
 */
export async function linkPush() {
  const endpoint = await currentEndpoint().catch(() => null);
  if (!endpoint) return null;
  const linked = await send<{ saved: boolean }>("PATCH", "/api/me/push", { endpoint, timezone: Intl.DateTimeFormat().resolvedOptions().timeZone });
  return linked.ok && !linked.data.saved ? null : endpoint;
}
