import Link from "next/link";
import { Crest } from "../Crest";
import { factionOf } from "../../lib/factions";
import { costreamLine, uptime, type LiveCard } from "./types";
import { LiveThumbnail } from "../LiveThumbnail";
import { languageName } from "../../lib/languages";

/** A live channel card for the homepage grids (Main mockup: "Live now", "Just went live"). */
/** `languages`: the viewer's; a stream in another language shows a language chip. */
export function StreamCard({ s, viewerFaction, fresh = false, languages }: { s: LiveCard; viewerFaction: string | null; fresh?: boolean; languages?: string[] }) {
  const foreign = !!s.language && !!languages && !languages.includes(s.language);
  const f = factionOf(s.faction);
  const ally = !!viewerFaction && s.faction === viewerFaction;
  return <Link href={`/${s.username}/live`} className={ally ? "stream-card ally" : "stream-card"} data-broadcast={s.broadcast_id}>
    <span className="stream-thumb">
      <LiveThumbnail src={s.thumbnail} label={s.category ?? s.display_name} />
      <span className="stream-tags"><span className="tag-live">Live</span>{s.mature && <span className="tag-label mature-tag">Mature</span>}{s.paid_promotion && <span className="tag-label">Paid promotion</span>}{ally && <span className="tag-ally">Ally</span>}{s.label && <span className="tag-label">{s.label}</span>}{foreign && <span className="tag-label">{languageName(s.language!)}</span>}</span>
      {fresh
        ? <span className="stream-started">Started {uptime(s.started_at)} ago</span>
        : <><span className="stream-uptime">{uptime(s.started_at)}</span><span className="stream-viewers">{s.viewers.toLocaleString()} watching</span></>}
    </span>
    <span className="stream-meta">
      <Crest faction={s.faction} initial={s.display_name.slice(0, 1).toUpperCase()} size={32} label={f?.name} />
      <span className="stream-text">
        <span className="stream-title">{s.title}</span>
        <span className="stream-name">{s.display_name}</span>
        {!!s.costream?.length && <span className="stream-costream">{costreamLine(s.costream)}</span>}
        {s.category && <span className="stream-category">{s.category}</span>}
        {!!s.tags?.length && <span className="stream-tag-list">{s.tags.slice(0, 3).join(" · ")}</span>}
      </span>
    </span>
  </Link>;
}
