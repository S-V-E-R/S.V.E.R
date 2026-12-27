import type { Faction } from "./factions";
export type Sizes = Record<string, string> | null;
export type Chip = { username: string | null; display_name: string; avatar: Sizes; linked: boolean; deleted: boolean; live?: boolean; faction?: Faction | null; guild?: { slug: string; name: string; tag: string; image: string | null } | null; name_style?: string | null };
export type Link = { platform: string; url: string };
/** The channel trailer (docs/PROFILES.md "Channel trailer"): one of the owner's own public clips or Highlights, or a YouTube video. */
export type Trailer = { provider: "youtube" | "sver"; media_id: string; url: string; title: string | null; thumbnail: string | null } | null;
export type Song = { provider: "youtube" | "soundcloud"; media_id: string; title: string | null; artist: string | null; thumbnail: string | null; volume: number } | null;
export type Viewer = { signed_in: boolean; is_owner: boolean; following: boolean; alerts?: boolean; blocked: boolean; interaction_blocked: boolean; can_message?: boolean; relationship?: Relationship };
/** The signed-in visitor's own ties to a channel (docs/PROFILES.md "Persona pass"). */
export type Relationship = { loyalty: string | null; following_since: string | null; on_their_council: boolean; on_your_council: boolean };
export type Reply = { id: string; author: Chip; body: string | null; status: string; status_label: string | null; created_at: string; can_delete: boolean; can_report: boolean };
export type Post = Reply & { sticker?: string | null; first_to_sign?: boolean; pinned_position: number | null; like_count: number; liked: boolean; reply_count: number; replies: Reply[]; more_replies: boolean; can_pin: boolean };
export type WallViewer = { can_post: boolean; reason: string | null; is_owner: boolean; can_react?: boolean };
export type Occurrence = { start_at: string; end_at: string; label: string; kind: "weekly" | "event"; live: boolean };
/** Shine on a channel (docs/SUPPORT.md): the live charity banner, Good Works badges and past charity streams. */
export type Shine = { live: { name: string; url: string } | null; badges: { charity: string; raised_cents: number; verified_at: string }[]; history: { charity: string; url: string; started_at: string; raised_cents: number | null }[] };
/** Creator tier names, by tier (docs/SUPPORT.md "Creator tiers"). */
export const CREATOR_TIERS = ["Scout", "Trailblazer", "Pioneer", "Pathfinder"];
/** Subscriber badge milestones: 1, 3, 6, 9 and 12 months, then each further year (docs/SUPPORT.md). */
export function subBadge(months: number) {
  if (months >= 24) return `${Math.floor(months / 12)} years`;
  if (months >= 12) return "1 year";
  const step = [9, 6, 3].find(m => months >= m) ?? 1;
  return `${step} ${step === 1 ? "month" : "months"}`;
}
/** A page block: About text, a panel, quotes, a game shelf or an answered prompt. */
export type PageBlock = { type: "ABOUT" | "PANEL" | "QUOTES" | "GAME_SHELF" | "PROMPT"; enabled: boolean; config: { body?: string; title?: string; quotes?: { text: string; attribution: string }[]; games?: string[]; question?: string; answer?: string } };
export const HOME_SECTIONS = ["trailer", "about_me", "war_council", "wall", "up_next", "videos", "shine", "achievements", "activity", "sponsors", "setup"] as const;
export type HomeSection = typeof HOME_SECTIONS[number];
export const SECTION_NAMES: Record<HomeSection, string> = { trailer: "Trailer", about_me: "About me", war_council: "War Council", wall: "Wall", up_next: "Up next", videos: "Latest videos", shine: "Shine", achievements: "Achievements", activity: "Recent activity", sponsors: "Sponsors", setup: "Streaming setup" };
/** A guild (an org) in a War Council seat. */
export type GuildSeat = { slug: string; name: string; tag: string; verified: boolean; image: string | null };
/** Who someone is on their page: level, title, frame, showcase, Currently, layout and theme (docs/PROFILES.md "Persona pass"). */
export type Persona = {
  level?: number; title?: string; frame?: number;
  showcase?: { key: string; name: string; description?: string; earned_at: string | null }[];
  currently?: { verb: string; label: string; text: string } | null;
  streaming_category?: string | null; streamed?: boolean; has_videos?: boolean; has_beacons?: boolean;
  song_why?: string; theme_variant?: string | null; layout?: "stream" | "persona"; home_order?: HomeSection[]; home_hidden?: HomeSection[];
};
export type Channel = {
  channel: { plays?: boolean; board?: boolean; username: string; display_name: string; bio: string; mood_emoji: string; status_text: string; avatar: Sizes; banner: Sizes; joined_at: string; follower_count: number; following_count: number; links: Link[]; song: Song; song_notice: string | null; trailer: Trailer; live: boolean; live_preview?: string | null; live_started_at?: string | null; faction: Faction | null; /** The guild they chose to show, as in chat. */ guild?: Chip["guild"]; season_rewards: { season: number; faction: Faction; awarded_at: string; valor_pending: boolean }[]; creator_tier?: number; shine?: Shine; supporter?: import("../components/Supporter").SupporterMarks; discord_rank?: { name: string; level: number; faction: Faction | null } | null } & Persona;
  tabs: { wall: boolean; schedule: boolean; about: boolean; fan_art: boolean; videos?: boolean; beacons?: boolean };
  /** About me blocks, shown on Home (docs/PROFILES.md "Persona pass"). */
  blocks?: PageBlock[];
  fan_art_enabled: boolean;
  /** Owner-editable header copy with defaults resolved (docs/PROFILES.md, P9). */
  header: { label: string | null; welcome: string | null; intro_title: string; intro_body: string; vibe: string };
  war_council: { members: { position: number; user: Chip | null; guild: GuildSeat | null; crown: boolean }[]; unavailable_count: number };
  wall_preview: { pinned: Post[]; latest: Post[]; viewer: WallViewer };
  schedule_next: { timezone: string | null; items: Occurrence[] };
  viewer: Viewer;
  redirect_to?: string;
};
export const platformNames: Record<string, string> = { twitch: "Twitch", youtube: "YouTube", kick: "Kick", tiktok: "TikTok", instagram: "Instagram", x: "X", bluesky: "Bluesky", discord: "Discord", facebook: "Facebook", patreon: "Patreon", kofi: "Ko-fi", fourthwall: "Fourthwall", website: "Website" };
/** Profile URL templates for the social-link handle field, as legacy built them (docs/PROFILES.md, "Social links"). */
export const linkTemplates: Record<string, (handle: string) => string> = {
  twitch: h => `https://twitch.tv/${h}`, youtube: h => `https://youtube.com/@${h}`, kick: h => `https://kick.com/${h}`, tiktok: h => `https://tiktok.com/@${h}`,
  instagram: h => `https://instagram.com/${h}`, x: h => `https://x.com/${h}`, bluesky: h => `https://bsky.app/profile/${h}`, discord: h => `https://discord.gg/${h}`,
  facebook: h => `https://facebook.com/${h}`, patreon: h => `https://patreon.com/${h}`, kofi: h => `https://ko-fi.com/${h}`, fourthwall: h => `https://${h}.4thwall.com`, website: h => `https://${h}`,
};
/** A typed URL (any scheme) is kept for the server to validate; a handle, with or without "@", becomes the platform's profile URL. */
export function linkUrl(platform: string, value: string) {
  const typed = value.trim();
  if (!typed || /^[a-z][a-z0-9+.-]*:/i.test(typed)) return typed;
  // "twitch.tv/name" (an address typed without https://) is an address, not a handle.
  if (platform === "website" || /^[a-z0-9-]+(\.[a-z0-9-]+)+\//i.test(typed)) return linkTemplates.website(typed.replace(/^\/+/, ""));
  return (linkTemplates[platform] || linkTemplates.website)(encodeURIComponent(typed.replace(/^@/, "")));
}
/** Host shown next to a social link, without "www.". */
export const linkHost = (url: string) => { try { return new URL(url).host.replace(/^www\./, ""); } catch { return ""; } };
export const followedOn = (iso: string) => new Date(iso).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric", timeZone: "UTC" });
export const reasons: [string, string][] = [["spam", "Spam"], ["harassment", "Harassment or bullying"], ["hate", "Hate speech"], ["sexual", "Sexual content"], ["violence", "Violence or threats"], ["impersonation", "Impersonation"], ["private_information", "Private information"], ["copyright", "Copyright"], ["mature_label", "Should be labeled mature"], ["other", "Something else"]];
export const joined = (iso: string) => new Date(iso).toLocaleDateString("en-US", { month: "long", year: "numeric", timeZone: "UTC" });
/** One channel activity event (docs/PROFILES.md, P7). Kinds unknown to this build are not rendered. */
export type ActivityItem = { id: string; kind: string; created_at: string; subject: Chip | null; data: Record<string, unknown> };
