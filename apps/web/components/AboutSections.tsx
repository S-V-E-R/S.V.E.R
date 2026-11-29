import Link from "next/link";
import { CopyButton } from "./CopyButton";
import { ReportButton } from "./Report";
import { groupByCategory, kindLabel, setupLabel } from "../lib/setup-parts";

type Sponsor = { id: string; name: string; description: string; link: string; discount_code: string; category: string; logo: string | null };
type Setup = { category: string; name: string; note: string; link: string | null; kind?: string | null };
type SetupPhoto = { id: string; image: { "400": string; "1600": string }; alt: string };
/** GET /api/channels/{username}/about. */
export type About = { bio: string; sponsors: Sponsor[]; setup: Setup[]; setup_title?: string; setup_description?: string; setup_photos?: SetupPhoto[]; viewer?: { can_report: boolean } };
const label = (value: string) => value.toLowerCase().replaceAll("_", " ").replace(/^./, c => c.toUpperCase());

export const hasSponsors = (about: About | null) => !!about?.sponsors.length;
export const hasSetup = (about: About | null) => !!(about?.setup.length || about?.setup_photos?.length || about?.setup_title || about?.setup_description);

/** Sponsors, on the About tab and as a Home section. `prompt` shows the owner an add link when empty. */
export function Sponsors({ about, prompt }: { about: About | null; prompt: boolean }) {
  if (!hasSponsors(about) && !prompt) return null;
  return <section className="panel section"><h2>Sponsors</h2>
    {about?.sponsors.length ? <ul className="cards">{about.sponsors.map(s => <li key={s.id} className="panel">
      {/* eslint-disable-next-line @next/next/no-img-element */}
      {s.logo && <img src={s.logo} alt={`${s.name} logo`} width={64} height={64} />}
      <div><a href={s.link} rel="sponsored nofollow noopener noreferrer" target="_blank"><strong>{s.name}</strong></a><small className="muted">{label(s.category)}</small>{s.description && <p>{s.description}</p>}{s.discount_code && <p className="row tight">Code: <code>{s.discount_code}</code><CopyButton value={s.discount_code} label={`${s.name} discount code`} /></p>}</div>
    </li>)}</ul> : <p className="muted">Add sponsors in <Link href="/studio/channel/sponsors">Creator Studio</Link>.</p>}
  </section>;
}

/** Streaming setup: title, description, photos and gear by category. */
export function SetupSection({ about, prompt }: { about: About | null; prompt: boolean }) {
  if (!hasSetup(about) && !prompt) return null;
  return <section className="panel section setup-section">{about?.setup_title && <p className="eyebrow">Streaming setup</p>}<h2>{about?.setup_title || "Streaming setup"}</h2>
    {about?.setup_description && <p className="setup-description">{about.setup_description}</p>}
    {!!about?.setup_photos?.length && <ul className="setup-photos">{about.setup_photos.map((p, i) => <li key={p.id}>
      {/* eslint-disable-next-line @next/next/no-img-element */}
      <a href={p.image["1600"]} target="_blank" rel="noopener"><img src={p.image["400"]} alt={p.alt || `Setup photo ${i + 1}`} loading="lazy" /></a>
      {about.viewer?.can_report && <ReportButton target={{ target_type: "setup_photo", target_id: p.id }} />}
    </li>)}</ul>}
    {about?.setup.length ? <dl className="setup">{groupByCategory(about.setup).map(([category, items]) => <div key={category}><dt>{setupLabel(category)}</dt>{items.map((s, i) => <dd key={i}>{s.link ? <a href={s.link} rel="sponsored nofollow noopener noreferrer" target="_blank">{s.name}</a> : s.name}{kindLabel(s.kind) && <small className="muted"> · {kindLabel(s.kind)}</small>}{s.note && <small className="muted"> — {s.note}</small>}</dd>)}</div>)}</dl> : (prompt && <p className="muted">List your gear in <Link href="/studio/channel/setup">Creator Studio</Link>.</p>)}
  </section>;
}
