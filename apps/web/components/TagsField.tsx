"use client";
import { useId, useState } from "react";
import { MAX_TAGS, normalizeTag, splitTags } from "../lib/tags";

/**
 * Stream tags as one comma-separated field (docs/CHANNEL_ADDITIONS.md "Stream tags"). Keeps its own
 * text so commas and spaces can be typed; the parent gets the list. Remount it (key) to reset.
 */
export function TagsField({ value, disabled, onChange }: { value: string[]; disabled?: boolean; onChange: (tags: string[]) => void }) {
  const [text, setText] = useState(value.join(", "));
  const hint = useId();
  const tags = splitTags(text);
  const problem = tags.length > MAX_TAGS ? `Use up to ${MAX_TAGS} tags.`
    : tags.some(t => !normalizeTag(t)) ? "Use tags of 2–25 letters or numbers, with spaces between words." : "";
  return <label className="field">
    <span>Tags</span>
    <input value={text} maxLength={200} disabled={disabled} aria-describedby={hint} aria-invalid={problem ? true : undefined} placeholder="speedrun, first playthrough, cozy"
      onChange={event => { setText(event.target.value); onChange(splitTags(event.target.value)); }} />
    <small id={hint}>{problem || `Up to ${MAX_TAGS}, separated by commas. Viewers can find your stream by them in search and Browse.`}</small>
  </label>;
}
