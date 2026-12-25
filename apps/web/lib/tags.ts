/** Stream tags (docs/CHANNEL_ADDITIONS.md "Stream tags"); the API's rules are streams::tag. */
export const MAX_TAGS = 5;

/** A tag as the API stores it: folded, lowercase, single spaces. Null unless 2–25 letters, digits and spaces. */
export function normalizeTag(value: string): string | null {
  const tag = value.normalize("NFKC").toLowerCase().split(/\s+/).filter(Boolean).join(" ");
  const length = [...tag].length;
  return length >= 2 && length <= 25 && /^[\p{L}\p{N} ]+$/u.test(tag) ? tag : null;
}

/** Comma-separated text to the list sent to the API (the API checks and folds each one again). */
export const splitTags = (text: string) => text.split(",").map(t => t.trim()).filter(Boolean);

/** The Browse page for streams carrying `tag`. */
export const tagHref = (tag: string) => `/browse?tag=${encodeURIComponent(tag)}`;
