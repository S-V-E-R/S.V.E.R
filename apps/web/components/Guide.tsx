import Link from "next/link";
import SitePage from "./SitePage";
import { GUIDES, publicMeta } from "../lib/seo";

type Path = (typeof GUIDES)[number]["path"];
const find = (path: Path) => GUIDES.find(g => g.path === path)!;

export function guideMeta(path: Path) {
  const guide = find(path);
  return publicMeta(`${guide.title} | S.V.E.R`, guide.description, path);
}

/** One streaming guide: the steps, then links to the others. */
export function Guide({ path, intro, children }: { path: Path; intro: string; children: React.ReactNode }) {
  return <SitePage path={path} title={find(path).title} intro={intro}>
    {children}
    <section>
      <h2>More guides</h2>
      <ul>
        {GUIDES.filter(g => g.path !== path).map(g => <li key={g.path}><Link href={g.path}>{g.title}</Link></li>)}
        <li><Link href="/help">All help topics</Link></li>
      </ul>
    </section>
  </SitePage>;
}
