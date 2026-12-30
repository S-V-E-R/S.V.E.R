/** Chat rules shared by src/chat.tsx and its test (no React Native imports). Copied from apps/web/components/Chat.tsx. */
import type { ChatMessage, OutsideSender } from "./types";

/** The website keeps the last 100 lines; so does the app. */
export function merge(current: ChatMessage[], incoming: ChatMessage[]): ChatMessage[] {
  const byId = new Map(current.map(message => [message.id, message]));
  for (const message of incoming) byId.set(message.id, message);
  return [...byId.values()].sort((a, b) => a.seq - b.seq).slice(-100);
}

/** A chat that now begins later than it did: a new stream cleared it (docs/LIVE_STREAMS.md, "Fresh chat each stream"). */
export const newStream = (before: number | null, now: number) => before !== null && now > before;

/** Subscriber badge milestones: 1, 3, 6, 9 and 12 months, then each further year (docs/SUPPORT.md). */
export function subBadge(months: number) {
  if (months >= 24) return `${Math.floor(months / 12)} years`;
  if (months >= 12) return "1 year";
  const step = [9, 6, 3].find(m => months >= m) ?? 1;
  return `${step} ${step === 1 ? "month" : "months"}`;
}

/** Channel loyalty ranks (docs/PROGRESSION.md section 5); Newcomers show nothing. */
export const LOYALTY = ["Newcomer", "Regular", "Devoted", "Veteran", "Legend"];
export const SUPPORTER_TIERS: Record<string, string> = { wolfsworn: "Wolfsworn", greycloak: "Greycloak" };
export const PLATFORM_NAMES: Record<string, string> = { twitch: "Twitch", youtube: "YouTube", kick: "Kick" };

/** "Twitch mod", "YouTube member", "Kick sub" or "Twitch broadcaster"; null without a role. */
export function outsideRole(outside: OutsideSender): string | null {
  if (!outside.role) return null;
  const platform = PLATFORM_NAMES[outside.platform] ?? outside.platform;
  const role = outside.role === "moderator" ? "mod" : outside.role === "subscriber" ? (outside.platform === "youtube" ? "member" : "sub") : "broadcaster";
  return `${platform} ${role}`;
}

export type Badge = { text: string; label?: string };

/** The badges before the name, as on the website (docs/LIVE_STREAMS.md "Badges"): platform or guild, one role, sub, supporter, loyalty rank and MAGNet. */
export function badges(message: ChatMessage, host: string | null): Badge[] {
  const outside = message.outside;
  if (outside) {
    if (outside.platform === "bot") return [{ text: "Bot", label: "This channel's bot" }];
    const platform = PLATFORM_NAMES[outside.platform] ?? outside.platform;
    const role = outsideRole(outside);
    return [
      { text: `${platform}${outside.channel ? ` · @${outside.channel}` : ""}`, label: `From ${platform}${outside.channel ? ` on @${outside.channel}'s stream` : ""}` },
      ...(role ? [{ text: role }] : []),
    ];
  }
  const { guild } = message.author;
  const { supporter, sub } = message;
  // A co-stream's other members are owners of their own channels: "Co-streamer" in the shared chat, as on the website.
  const role = message.role === "owner" ? (host && message.author.username?.toLowerCase() !== host.toLowerCase() ? "Co-streamer" : "Broadcaster")
    : message.role === "moderator" ? "Moderator" : message.role === "staff" ? "Staff" : null;
  const founder = supporter?.founder ? `#${String(supporter.founder).padStart(3, "0")}` : null;
  const tier = supporter ? `${SUPPORTER_TIERS[supporter.tier] ?? supporter.tier} supporter` : "";
  const rank = message.role !== "owner" && message.loyalty ? LOYALTY[message.loyalty] : undefined;
  const list: (Badge | null)[] = [
    guild ? { text: `[${guild.tag}]`, label: `Guild ${guild.name}` } : null,
    role ? { text: role } : message.editor ? { text: "Editor" } : message.vip ? { text: "VIP", label: "VIP of this channel" } : null,
    sub ? { text: `Sub ${subBadge(sub.months)}`, label: `Tier ${sub.tier} subscriber${sub.channel ? ` to ${sub.channel}` : ""}, ${subBadge(sub.months)}` } : null,
    supporter ? { text: founder ? `${tier} ${founder}` : tier, label: founder ? `${tier}, Founder ${founder}` : undefined } : null,
    rank ? { text: rank, label: `${rank}: loyalty rank in this channel` } : null,
    message.origin ? { text: "MAGNet" } : null,
  ];
  return list.filter((badge): badge is Badge => badge !== null);
}

/** Jittered exponential reconnect delay, capped at 30 s, so a deploy's reconnects spread out. */
export function retryDelay(attempt: number, random = Math.random()): number {
  return Math.min(30000, 1000 * 2 ** attempt) * (0.5 + random);
}

export function mentions(message: ChatMessage, username: string | null | undefined): boolean {
  return !!username && !!message.mentions?.some(name => name.toLowerCase() === username.toLowerCase());
}
