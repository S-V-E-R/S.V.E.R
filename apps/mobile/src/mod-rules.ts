import type { ChatMessage } from "./types";

/** The roles `GET …/chat/moderation` answers with (moderation.rs `view`); anyone else gets a 403. */
export type ModRole = "owner" | "moderator" | "staff";

export function modRole(value: unknown): ModRole | null {
  return value === "owner" || value === "moderator" || value === "staff" ? value : null;
}

/** Timeout lengths offered in the app, in minutes. The API takes 1 minute to 14 days (moderation.rs `restrict`). */
export const TIMEOUTS: [number, string][] = [[1, "1 minute"], [10, "10 minutes"], [60, "1 hour"], [1440, "24 hours"], [10080, "7 days"]];
/** Shield mode lengths the API accepts (moderation.rs SHIELD_MINUTES). */
export const SHIELD_MINUTES = [10, 30, 60] as const;
/** Slow mode choices: off, or 3–120 seconds between messages (moderation.rs `save_settings`). */
export const SLOW_SECONDS = [0, 3, 5, 10, 30, 60, 120] as const;

const own = (message: ChatMessage, me: string | null | undefined) => !!me && message.author.username?.toLowerCase() === me.toLowerCase();
/** Live `protected` from the chat line, else the role stored with it (the website's fallback, Chat.tsx). */
const isProtected = (message: ChatMessage) => message.protected ?? !!message.role;

/**
 * Mirrors the website (Chat.tsx `canDelete`): anyone with a role deletes their own lines, staff delete
 * anything, the owner anything in their own chat, moderators nothing protected. Lines from Twitch,
 * YouTube or Kick have no S.V.E.R account and aren't moderated here.
 */
export function canDelete(role: ModRole | null, me: string | null | undefined, message: ChatMessage): boolean {
  if (!role || !message.author.username || message.outside) return false;
  return own(message, me) || role === "staff" || role === "owner" || !isProtected(message);
}

/** Timeout and ban: never yourself or someone protected (the owner, moderators, staff). */
export function canSanction(role: ModRole | null, me: string | null | undefined, message: ChatMessage): boolean {
  return !!role && !!message.author.username && !message.outside && !own(message, me) && !isProtected(message);
}

/** Make or remove VIP: the owner and moderators, on someone not protected (Chat.tsx). */
export function canVip(role: ModRole | null, me: string | null | undefined, message: ChatMessage): boolean {
  return (role === "owner" || role === "moderator") && canSanction(role, me, message);
}

/** The body for `POST …/chat/restrictions`: no reason, so it takes effect now and waits for review in Studio. */
export function restriction(kind: "timeout" | "ban", username: string, minutes?: number): { username: string; kind: string; seconds?: number } {
  return kind === "timeout" ? { username, kind, seconds: (minutes ?? 10) * 60 } : { username, kind };
}

/** Chat rules from the moderation view that a slow mode change has to send back unchanged. */
export type ChatRules = { slow_mode_seconds: number; block_links: boolean; banned_words: string[] };

export function chatRules(value: unknown): ChatRules | null {
  if (!value || typeof value !== "object") return null;
  const v = value as Record<string, unknown>;
  if (typeof v.slow_mode_seconds !== "number" || typeof v.block_links !== "boolean" || !Array.isArray(v.banned_words)) return null;
  return { slow_mode_seconds: v.slow_mode_seconds, block_links: v.block_links, banned_words: v.banned_words.filter((w): w is string => typeof w === "string") };
}

/**
 * The body for `PUT …/chat/settings` that changes only slow mode. That endpoint replaces the link
 * block and banned words, so they go back as read; the other settings are optional there and stay.
 */
export function slowModeBody(rules: ChatRules, seconds: number): ChatRules & { reason: string } {
  return { slow_mode_seconds: seconds, block_links: rules.block_links, banned_words: rules.banned_words, reason: seconds ? `Slow mode ${seconds}s from the app` : "Slow mode off from the app" };
}

/** Whether a failed moderation lookup means the account can't moderate here (signed out, no role,
 * channel gone). Any other failure, like a timeout or a server error, keeps the tools it had. */
export function lostRole(status: number): boolean {
  return status === 401 || status === 403 || status === 404;
}

export function slowLabel(seconds: number): string {
  return seconds === 0 ? "Off" : seconds < 60 ? `${seconds} seconds` : seconds === 60 ? "1 minute" : `${seconds / 60} minutes`;
}
