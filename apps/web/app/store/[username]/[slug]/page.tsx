import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";
import { cache } from "react";
import { ReportButton } from "../../../../components/Report";
import { ShareButton } from "../../../../components/ShareButton";
import { currentAccount } from "../../../session";
import { publicMeta } from "../../../../lib/seo";
import { apiGet } from "../../../../lib/server-api";
import { themeOf } from "../../../../lib/theme";
import { COMPATIBILITY, LICENSES, boothPath, fileSize, itemPath, price, type Item } from "../../../../lib/store";
import "../../../../styles/store.css";

type Params = Promise<{ username: string; slug: string }>;
const loadItem = cache((username: string, slug: string) => apiGet<Item>(`/api/store/${encodeURIComponent(username)}/${encodeURIComponent(slug)}`));

export async function generateMetadata({ params }: { params: Params }): Promise<Metadata> {
  const { username, slug } = await params;
  const { data } = await loadItem(username, slug);
  if (!data) return { title: "Store | S.V.E.R", robots: { index: false, follow: false } };
  const summary = data.description.replace(/\s+/g, " ").trim().slice(0, 200) || `${LICENSES[data.license]} · ${price(data.price_cents, data.pwyw)}`;
  return publicMeta(`${data.title} by ${data.owner.display_name} | S.V.E.R`, summary, itemPath(data.owner.username, data.slug), data.images[0]?.large);
}

/** One listing: its previews, price, license, what it works with and the file buyers get. */
export default async function ItemPage({ params }: { params: Params }) {
  const { username, slug } = await params;
  const [result, account] = await Promise.all([loadItem(username, slug), currentAccount()]);
  if (result.status === 404) notFound();
  if (!result.data) return <p role="alert" className="notice error">This item couldn&apos;t load. Try again in a moment.</p>;
  const item = result.data;
  const { owner } = item;
  const [cover, ...more] = item.images;
  return <div className="store-page" {...themeOf(owner)}>
    <p><Link href={boothPath(owner.username)}>← {owner.display_name}&apos;s store</Link></p>
    <article className="store-item panel">
      <div className="store-gallery">
        {/* eslint-disable-next-line @next/next/no-img-element -- media CDN image */}
        {cover ? <img src={cover.large} alt={item.title} width={1600} height={1600} /> : <span className="store-card-blank" aria-hidden="true" />}
        {more.length > 0 && <ul className="store-thumbs">{more.map((image, i) => <li key={image.key}>
          <a href={image.large}>
            {/* eslint-disable-next-line @next/next/no-img-element -- media CDN image */}
            <img src={image.small} alt={`${item.title}, preview ${i + 2}`} width={120} height={120} loading="lazy" />
          </a>
        </li>)}</ul>}
      </div>
      <div className="store-item-info">
        <span className="eyebrow">{LICENSES[item.license]}</span>
        <h1>{item.title}</h1>
        <p className="store-price store-price-large">{price(item.price_cents, item.pwyw)}{item.pwyw && <span className="muted"> · pay what you want</span>}</p>
        {/* Checkout comes in the next part of storefronts phase 1. */}
        <p className="muted">Checkout isn&apos;t open yet.</p>
        {item.description && <p className="store-description">{item.description}</p>}
        <dl className="store-facts">
          <dt>Seller</dt><dd><Link href={`/${owner.username}`}>{owner.display_name}</Link></dd>
          {item.compatibility.length > 0 && <><dt>Works with</dt><dd>{item.compatibility.map(c => COMPATIBILITY[c]).join(", ")}</dd></>}
          {item.file && <><dt>File</dt><dd>{item.file.filename}{item.file.bytes ? ` · ${fileSize(item.file.bytes)}` : ""}</dd>
            <dt>Updated</dt><dd>{new Date(item.file.updated_at).toLocaleDateString("en-US", { month: "long", day: "numeric", year: "numeric", timeZone: "UTC" })}</dd></>}
          <dt>Downloads</dt><dd>{item.download_limit ? `Up to ${item.download_limit} per buyer` : "Unlimited"}</dd>
        </dl>
        <div className="row wrap">
          <ShareButton path={itemPath(owner.username, item.slug)} title={`${item.title} by ${owner.display_name} on S.V.E.R`} credit={account?.username ?? null} networks />
          {item.can_report && <ReportButton target={{ target_type: "store_product", target_id: item.id }} label="Report this listing" />}
        </div>
      </div>
    </article>
  </div>;
}
