/** Account deletion rules shared by src/delete-account.tsx, app/sign-in.tsx and the test (no React Native imports). Copied from apps/web/app/screens.tsx. */
import type { Result } from "./api";

/** The shape of `send` in ./api. It is passed in because a value import of ./api pulls in the secure store, which the test cannot load. */
type Send = <T>(method: string, path: string, body?: unknown) => Promise<Result<T>>;

/** What deletion touches, shown before the button. `partial`: at least one check failed. */
export type Affected = {
  subs: { username: string; display_name: string; paid_through: string }[];
  plan: { tier: string; paid_through: string } | null;
  founder: number | null;
  earningsCents: number;
  valor: number;
  adTenths: number;
  discord: boolean;
  partial: boolean;
};

/** The part of `GET /api/supporters` read here. */
type Supporters = { mine: { plan: Affected["plan"]; founder: { number: number } | null } | null };

// The phone's own date, as the website shows it. The erasure cutoff is an instant, so a UTC date would be a day late west of UTC.
const longDate = (at: string) => new Date(at).toLocaleDateString("en-US", { year: "numeric", month: "long", day: "numeric" });
const dollars = (cents: number) => `$${(cents / 100).toFixed(2)}`;
// Ad Valor is counted in tenths of a cent. The wallet shows it to the tenth, so this does too.
const adDollars = (tenths: number) => `$${(tenths / 1000).toFixed(3)}`;
const founderNumber = (n: number) => `#${String(n).padStart(3, "0")}`;
// The names the website shows (apps/web/lib/supporters.ts). A tier this build does not know is shown as sent.
const tierNames: Record<string, string | undefined> = { wolfsworn: "Wolfsworn", greycloak: "Greycloak" };

/** `send` never fails by throwing, so one failed check leaves the others standing. */
export async function loadAffected(send: Send): Promise<Affected> {
  const [subs, supporters, wallet, payouts, adValor, me] = await Promise.all([
    send<{ subscriptions: Affected["subs"] }>("GET", "/api/me/subscriptions"),
    send<Supporters>("GET", "/api/supporters"),
    send<{ valor: number }>("GET", "/api/me/wallet"),
    send<{ available_cents: number; pending_cents: number }>("GET", "/api/me/payouts/summary"),
    send<{ balance_tenths: number }>("GET", "/api/me/ad-valor"),
    send<{ providers: string[] }>("GET", "/api/auth/me"),
  ]);
  return {
    subs: subs.ok ? subs.data.subscriptions : [],
    plan: supporters.ok ? (supporters.data.mine?.plan ?? null) : null,
    founder: supporters.ok ? (supporters.data.mine?.founder?.number ?? null) : null,
    earningsCents: payouts.ok ? payouts.data.available_cents + payouts.data.pending_cents : 0,
    valor: wallet.ok ? wallet.data.valor : 0,
    adTenths: adValor.ok ? adValor.data.balance_tenths : 0,
    discord: me.ok && me.data.providers.includes("discord"),
    partial: !(subs.ok && supporters.ok && wallet.ok && payouts.ok && adValor.ok && me.ok),
  };
}

/** The "Before you go" lines, worded as on the website's account page. */
export function deletionWarnings(affected: Affected): string[] {
  const stops = "stops renewing. You can't use it while deletion is pending, and it ends when the account is erased.";
  const lines = affected.subs.map(s => `Your ${s.display_name || s.username} subscription (paid through ${longDate(s.paid_through)}) ${stops}`);
  if (affected.plan) lines.push(`Your ${tierNames[affected.plan.tier] ?? affected.plan.tier} membership (paid through ${longDate(affected.plan.paid_through)}) ${stops}`);
  if (affected.founder !== null) lines.push(`Founder number ${founderNumber(affected.founder)} will be released.`);
  if (affected.earningsCents > 0) lines.push(`${dollars(affected.earningsCents)} in earnings will be paid to your bank before the account is erased. Erasure waits until it's paid.`);
  if (affected.valor > 0) lines.push(`Your ${affected.valor} Valor will be lost. Valor can't be refunded or moved.`);
  if (affected.adTenths > 0) lines.push(`Your ${adDollars(affected.adTenths)} in Ad Valor will be lost. It can't be cashed out yet.`);
  if (affected.discord) lines.push("What our Discord bot keeps about you, such as XP, rank, birthday and tickets, will be deleted. Moderation records and the private staff log stay.");
  lines.push("Your username stays reserved for 30 days after the account is erased, then anyone can take it.");
  if (affected.partial) lines.push("We couldn't check everything tied to your account. You can still continue.");
  return lines;
}

/** Confirms the password, then schedules deletion. A refused password stops there, so nothing is scheduled on a guess. */
export async function scheduleDeletion(send: Send, password: string, code: string): Promise<Result<{ deletion_due: string }>> {
  const confirmed = await send<{ confirmed: boolean }>("POST", "/api/auth/reauth", { password });
  if (!confirmed.ok) return confirmed;
  // An authenticator code is checked as sent, so stray spaces around it are dropped here.
  return send<{ deletion_due: string }>("POST", "/api/auth/account/delete", { code: code.trim() });
}

export function erasureNote(due: string): string {
  if (Number.isNaN(new Date(due).getTime())) return "Your account is scheduled for deletion.";
  return `Your account will be erased on or after ${longDate(due)}. To keep it, log in before then and choose Keep my account.`;
}
