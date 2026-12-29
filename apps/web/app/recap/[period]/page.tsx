import Link from "next/link";
import { notFound, redirect } from "next/navigation";
import { RecapDeck } from "../../../components/Recap";
import { gaps, isYear, periodName, type Recap } from "../../../lib/recaps";
import { apiGet } from "../../../lib/server-api";
import { currentAccount, loginPath } from "../../session";
import "../../../styles/profiles.css";
import "../../../styles/recap.css";

export const metadata = { title: "Your recap | S.V.E.R", robots: { index: false, follow: false } };
/** /recap/2026 or /recap/2026-12: one recap, as a deck of cards (docs/RECAPS.md). */
export default async function RecapPage({ params }: { params: Promise<{ period: string }> }) {
  const account = await currentAccount();
  if (!account) redirect(await loginPath());
  const { period } = await params;
  const { status, data } = await apiGet<Recap>(`/api/me/recaps/${encodeURIComponent(period)}`);
  if (status === 404) notFound();
  return <div className="settings-page single"><div className="settings-body recap-page">
    <header className="page-head"><span className="eyebrow">{isYear(period) ? "Your year" : "Your month"}</span><h1>{data ? periodName(period) : "Recap"}</h1><p className="lead">Only you can see this. <Link href="/recap">All your recaps</Link></p></header>
    {data ? <><RecapDeck recap={data} username={account.username} faction={account.faction} /><p className="small-text muted">{gaps(data)}</p></>
      : <p className="notice" role="alert">Your recap couldn&apos;t be loaded. Please refresh.</p>}
  </div></div>;
}
