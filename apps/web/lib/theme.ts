import { isFaction, type Faction } from "./factions";
export type Theme = "neutral" | Faction;
export function themeFor(account: { faction?: unknown } | null): Theme { return isFaction(account?.faction) ? account.faction : "neutral"; }
/** The attributes that put someone's faction colors, in the variant they picked, on an element (docs/PROFILES.md "Theme variants"). */
export function themeOf(person: { faction?: unknown; theme_variant?: string | null } | null) { return { "data-theme": themeFor(person), "data-variant": person?.theme_variant || undefined }; }
