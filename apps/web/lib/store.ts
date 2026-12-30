// Creator storefronts (docs/STOREFRONTS.md): the shapes the store API returns, and their labels.
import type { Sizes } from "./types";

export type StoreImage = { key: string; small: string; large: string };
export type License = "PERSONAL" | "ON_STREAM" | "COMMERCIAL";
export type Compatibility = "OBS" | "SVER_DESKTOP" | "SVER_OVERLAYS" | "STREAMLABS";
export type ListingStatus = "DRAFT" | "LISTED" | "UNLISTED";
export type ScanStatus = "UPLOADING" | "SCANNING" | "CLEAN" | "REJECTED";

export type StoreOwner = { username: string; display_name: string; avatar: Sizes; faction: string | null; theme_variant?: string | null };
export type BoothCard = { id: string; slug: string; title: string; price_cents: number; pwyw: boolean; license: License; image: StoreImage | null };
export type Booth = { owner: StoreOwner; products: BoothCard[]; sales_open: boolean };
export type Item = {
  id: string; slug: string; title: string; description: string; price_cents: number; pwyw: boolean; license: License;
  compatibility: Compatibility[]; download_limit: number | null; images: StoreImage[];
  file: { filename: string; bytes: number | null; version: number; updated_at: string } | null;
  owner: StoreOwner; sales_open: boolean; can_report: boolean;
};

export type StudioFile = { id: string; version: number; filename: string; bytes: number | null; status: ScanStatus; note: string | null; created_at: string };
export type StudioProduct = {
  id: string; slug: string; title: string; description: string; price_cents: number; pwyw: boolean; license: License;
  compatibility: Compatibility[]; download_limit: number | null; images: StoreImage[]; status: ListingStatus; removed: boolean; files: StudioFile[];
};
export type StudioView = { booth: { status: "OPEN" | "CLOSED" } | null; can_sell: boolean; uploads: boolean; sales_open: boolean; max_file_bytes: number; products: StudioProduct[] };

export const LICENSES: Record<License, string> = { PERSONAL: "Personal use", ON_STREAM: "On-stream use", COMMERCIAL: "Commercial use" };
export const COMPATIBILITY: Record<Compatibility, string> = { OBS: "OBS", SVER_DESKTOP: "S.V.E.R Desktop", SVER_OVERLAYS: "S.V.E.R overlays", STREAMLABS: "Streamlabs" };
export const LISTING_STATUS: Record<ListingStatus, string> = { DRAFT: "Draft", LISTED: "Listed", UNLISTED: "Unlisted" };
export const SCAN_STATUS: Record<ScanStatus, string> = { UPLOADING: "Waiting for upload", SCANNING: "Checking", CLEAN: "Ready", REJECTED: "Rejected" };

/** "$5", "$4.99"; a pay-what-you-want price is the minimum, so it reads "$5+". */
export function price(cents: number, pwyw = false): string {
  const amount = `$${(cents / 100).toLocaleString("en-US", { minimumFractionDigits: cents % 100 ? 2 : 0, maximumFractionDigits: 2 })}`;
  return pwyw ? `${amount}+` : amount;
}

/** Dollars typed in a price field, as cents; null when it isn't a price. */
export function cents(input: string): number | null {
  // Commas only as thousands separators, so "3,00" is refused rather than read as $300.
  const match = /^\$?\s*(\d{1,6}|\d{1,3}(?:,\d{3})+)(?:\.(\d{1,2}))?$/.exec(input.trim());
  if (!match) return null;
  return Number(match[1].replaceAll(",", "")) * 100 + Number((match[2] ?? "").padEnd(2, "0"));
}

/** "48 KB", "3.2 MB". */
export function fileSize(bytes: number | null): string {
  if (bytes == null) return "";
  if (bytes < 1024) return `${bytes} B`;
  const [value, unit] = bytes < 1024 * 1024 ? [bytes / 1024, "KB"] : [bytes / (1024 * 1024), "MB"];
  return `${value < 10 ? value.toFixed(1).replace(/\.0$/, "") : Math.round(value)} ${unit}`;
}

/** The newest file that passed its checks: what buyers get. */
export const liveFile = (files: StudioFile[]) => files.find(f => f.status === "CLEAN") ?? null;

export const boothPath = (username: string) => `/store/${username}`;
export const itemPath = (username: string, slug: string) => `/store/${username}/${slug}`;
