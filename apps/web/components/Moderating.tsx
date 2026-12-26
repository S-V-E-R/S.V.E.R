import Link from "next/link";
import type { Chip } from "../lib/types";
import { Crest } from "./Crest";
import { UserChip } from "./UserChip";

const SIDEBAR_MAX = 5;
const watch = (c: Chip) => c.live ? `/${c.username}/live` : `/${c.username}`;
const manage = (c: Chip) => `/studio/chat?channel=${encodeURIComponent(c.username ?? "")}`;

/** Sidebar "You moderate" (docs/DESIGN.md): the name opens the channel, Manage opens its chat tools. Nothing for non-moderators. */
export function ModeratingSide({ channels }: { channels: Chip[] }) {
  if (channels.length === 0) return null;
  return <section className="side-section" aria-labelledby="side-mod">
    <div className="side-label"><span id="side-mod">You moderate</span>{channels.length > SIDEBAR_MAX && <Link href="/following#moderating">See all {channels.length}</Link>}</div>
    <ul className="side-channels">{channels.slice(0, SIDEBAR_MAX).map(c => <li key={c.username} className="side-moderated">
      <Link href={watch(c)}>
        <Crest faction={c.faction ?? null} initial={c.display_name.slice(0, 1).toUpperCase()} size={30} />
        <span className="side-channel-text"><span className="side-channel-name">{c.display_name}</span></span>
        {c.live && <span className="side-channel-count"><span className="live-dot" aria-hidden="true" />Live</span>}
      </Link>
      <Link href={manage(c)} className="side-manage" aria-label={`Manage ${c.display_name}`}>Manage</Link>
    </li>)}</ul>
  </section>;
}

/** Every channel the viewer moderates, on /following. */
export function ModeratingList({ channels }: { channels: Chip[] }) {
  if (channels.length === 0) return null;
  return <section id="moderating" className="panel section following-all" aria-labelledby="mod-h">
    <h2 id="mod-h">Channels you moderate</h2>
    <ul className="people">{channels.map(c => <li key={c.username} className="person-row">
      <UserChip user={c} size={40} />
      <span className="moderated-links">
        <Link href={watch(c)} className="button small quiet" aria-label={`${c.live ? "Watch" : "View"} ${c.display_name}`}>{c.live ? "Watch" : "View"}</Link>
        <Link href={manage(c)} className="button small" aria-label={`Manage ${c.display_name}`}>Manage</Link>
      </span>
    </li>)}</ul>
  </section>;
}
