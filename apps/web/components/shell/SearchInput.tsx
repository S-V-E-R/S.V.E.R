"use client";
import Link from "next/link";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { send } from "../../lib/client-api";
import type { Chip } from "../../lib/types";
import { Avatar } from "../Avatar";

/**
 * The top-bar search field. From the first letter it lists the channels whose name starts with
 * what's typed (docs/MAGNET.md "Search"), and each letter narrows the list. Enter without a
 * highlighted channel runs the full search.
 */
export function SearchInput({ query }: { query: string }) {
  const [text, setText] = useState(query);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const [found, setFound] = useState<{ q: string; channels: Chip[] } | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const q = text.trim().replace(/^@/, "").toLowerCase();

  useEffect(() => {
    if (!open || !q) return;
    let stopped = false;
    const timer = setTimeout(async () => {
      const result = await send<{ channels: Chip[] }>("GET", `/api/search/channels?q=${encodeURIComponent(q)}`);
      if (stopped) return;
      setFound(result.ok ? { q, channels: result.data.channels.filter(c => c.username) } : null);
      setActive(-1);
    }, 120);
    return () => { stopped = true; clearTimeout(timer); };
  }, [open, q]);

  // Until the next answer lands, the last list stays only if it's about the same start of a name.
  const current = open && q && found && (q.startsWith(found.q) || (found.channels.length > 0 && found.q.startsWith(q))) ? found : null;
  const channels = current?.channels ?? [];
  const expanded = channels.length > 0;
  useEffect(() => { if (active >= 0) document.getElementById(`site-search-${active}`)?.scrollIntoView({ block: "nearest" }); }, [active]);

  function close() { setOpen(false); setActive(-1); }
  function key(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      setOpen(true);
      if (expanded) setActive(event.key === "ArrowDown" ? Math.min(active + 1, channels.length - 1) : Math.max(active - 1, -1));
    } else if (event.key === "Enter" && expanded && active >= 0) {
      event.preventDefault();
      // A real click, so the link opens as usual and the view counts as coming from search.
      document.getElementById(`site-search-${active}`)?.click();
    } else if (event.key === "Escape" && current) {
      event.preventDefault(); // The first Escape closes the list; the next clears the field.
      close();
    }
  }

  return <>
    <input ref={input} id="site-search" name="q" type="search" placeholder="Search channels, categories and Beacons" minLength={2} maxLength={50} autoComplete="off" spellCheck={false} value={text}
      role="combobox" aria-autocomplete="list" aria-expanded={expanded} aria-controls={expanded ? "site-search-list" : undefined} aria-activedescendant={expanded && active >= 0 ? `site-search-${active}` : undefined}
      onChange={event => { setText(event.target.value); setOpen(true); setActive(-1); }} onFocus={() => setOpen(true)} onBlur={close} onKeyDown={key} />
    {/* Pressing the list keeps focus in the field, so it doesn't close before the click lands. */}
    {expanded && <div id="site-search-list" role="listbox" aria-label="Channels" className="search-list" data-src="search" tabIndex={-1} onMouseDown={event => event.preventDefault()}>
      {channels.map((c, i) => <Link key={c.username} id={`site-search-${i}`} role="option" aria-selected={i === active} tabIndex={-1} prefetch={false} href={c.live ? `/${c.username}/live` : `/${c.username}`}
        onMouseMove={() => setActive(i)} onClick={() => { setText(""); close(); input.current?.blur(); }}>
        <span aria-hidden="true"><Avatar sizes={c.avatar} name={c.display_name} size={32} /></span>
        <span className="search-name"><strong>{c.display_name}</strong> <span className="muted">@{c.username}</span></span>
        {c.live && <span className="live badge">Live</span>}
      </Link>)}
    </div>}
    <span role="status" className={current && !expanded ? "search-list search-none" : "sr-only"}>{current && !expanded ? `No channel names start with “${q}”.${q.length > 1 ? " Press Enter to search everything." : ""}` : ""}</span>
  </>;
}
