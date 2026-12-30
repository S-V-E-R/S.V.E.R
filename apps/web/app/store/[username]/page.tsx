import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";
import { cache } from "react";
import { Avatar } from "../../../components/Avatar";
import { ShareButton } from "../../../components/ShareButton";
import { currentAccount } from "../../session";
import { publicMeta } from "../../../lib/seo";
import { apiGet } from "../../../lib/server-api";
import { themeOf } from "../../../lib/theme";
import { LICENSES, boothPath, itemPath, price, type Booth } from "../../../lib/store";
import "../../../styles/store.css";

type Params = Promise<{ username: string }>;
const loadBooth = cache((username: string) => apiGet<Booth>(`/api/store/${encodeURIComponent(username)}`));

export async function generateMetadata({ params }: { params: Params }): Promise<Metadata> {
  const { data } = await loadBooth((await params).username);
  if (!data) return { title: "Store | S.V.E.R", robots: { index: false, follow: false } };
  const name = data.owner.display_name;
  return publicMeta(`${name}'s store | S.V.E.R`, `Digital goods from ${name} on S.V.E.R.`, boothPath(data.owner.username), data.products.find(p => p.image)?.image?.large);
}

/** A creator's booth: their listed items. It wears the owner's faction, like their channel. */
export default async function BoothPage({ params }: { params: Params }) {
  const [result, account] = await Promise.all([loadBooth((await params).username), currentAccount()]);
  if (result.status === 404) notFound();
  if (!result.data) return <p role="alert" className="notice error">This store couldn&apos;t load. Try again in a moment.</p>;
  const { owner, products } = result.data;
  return <div className="store-page" {...themeOf(owner)}>
    <header className="page-head store-head">
      <Avatar sizes={owner.avatar} name={owner.display_name} size={64} />
      <div className="grow">
        <span className="eyebrow">Store</span>
        <h1>{owner.display_name}</h1>
        <p className="lead"><Link href={`/${owner.username}`}>@{owner.username}</Link></p>
      </div>
      <ShareButton path={boothPath(owner.username)} title={`${owner.display_name}'s store on S.V.E.R`} credit={account?.username ?? null} networks />
    </header>
    {products.length
      ? <ul className="store-grid">{products.map(p => <li key={p.id}>
        <Link href={itemPath(owner.username, p.slug)} className="store-card panel">
          {/* eslint-disable-next-line @next/next/no-img-element -- media CDN image */}
          {p.image ? <img src={p.image.small} alt="" width={400} height={400} loading="lazy" /> : <span className="store-card-blank" aria-hidden="true" />}
          <strong>{p.title}</strong>
          <span className="store-card-meta"><span className="store-price">{price(p.price_cents, p.pwyw)}</span> · {LICENSES[p.license]}</span>
        </Link>
      </li>)}</ul>
      : <div className="empty-state"><p>Nothing for sale here yet.</p><p><Link href={`/${owner.username}`}>Visit {owner.display_name}&apos;s channel</Link></p></div>}
  </div>;
}
