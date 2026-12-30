import { cache } from "react";
import { isFaction, type Faction } from "../lib/factions";
import { cookies, headers } from "next/headers";
import type { LogoStyle } from "../components/LogoStyle";
import { apiGet, apiOrigin } from "../lib/server-api";
import type { Chip } from "../lib/types";

export const currentAccount = cache(async (): Promise<{ username: string; faction: Faction | null; theme_variant: string | null; email_verified: boolean; deletion_due: string | null; logo_style: LogoStyle } | null> => {
  const jar = await cookies();
  if (!jar.has("__Host-sver") && !jar.has("sver_dev")) return null;
  try {
    const response = await fetch(`${apiOrigin()}/api/auth/me`, { headers: { cookie: jar.toString() }, cache: "no-store" });
    if (!response.ok) return null;
    const account = await response.json();
    return typeof account.username === "string" ? { username: account.username, faction: isFaction(account.faction) ? account.faction : null, theme_variant: account.theme_variant ?? null, email_verified: account.email_verified === true, deletion_due: account.deletion_due ?? null, logo_style: account.logo_style === "male" || account.logo_style === "female" ? account.logo_style : "default" } : null;
  } catch {
    return null;
  }
});

const meAlerts = cache(async (): Promise<Record<string, unknown> | null> => {
  const jar = await cookies();
  try {
    const response = await fetch(`${apiOrigin()}/api/me/alerts`, { headers: { cookie: jar.toString() }, cache: "no-store" });
    return response.ok ? await response.json() : null;
  } catch {
    return null;
  }
});
/** Unread report notices or unacknowledged strikes, for the Settings dot (Module 2). */
export async function hasAlerts(): Promise<boolean> {
  const alerts = await meAlerts();
  return !!alerts && (Number(alerts.unread_reports) > 0 || Number(alerts.new_strikes) > 0 || Number(alerts.notifications) > 0);
}
/** Staff with MFA get a number for urgent removal requests; everyone else gets null. */
export async function seesUrgentRemovals(): Promise<boolean> {
  return typeof (await meAlerts())?.urgent_take_down === "number";
}
/** Channels the viewer was appointed to moderate, live first: the sidebar and /following list them. */
export const moderatedChannels = cache(async (): Promise<Chip[]> => (await apiGet<{ channels: Chip[] }>("/api/me/moderating")).data?.channels ?? []);
/** Where a signed-in page sends a signed-out visitor: the login screen, told which page to come back to (proxy.ts sets the header). */
export async function loginPath(): Promise<string> {
  const path = (await headers()).get("x-sver-path") ?? "";
  // Only a path on this site. The login screen checks `next` again before it follows it.
  return path.startsWith("/") && !path.startsWith("//") ? `/login?${new URLSearchParams({ next: path })}` : "/login";
}
