import Link from "next/link";
import { redirect } from "next/navigation";
import { RecapSetting } from "../../components/Recap";
import { monthName, type RecapList } from "../../lib/recaps";
import { apiGet } from "../../lib/server-api";
import { currentAccount, loginPath } from "../session";
import "../../styles/profiles.css";
import "../../styles/recap.css";

export const metadata = { title: "Recaps | S.V.E.R", robots: { index: false, follow: false } };
/** /recap: every month and year this person has a recap for (docs/RECAPS.md). */
export default async function Recaps() {
  if (!(await currentAccount())) redirect(await loginPath());
  const { data } = await apiGet<RecapList>("/api/me/recaps");
  const years = [...new Set([...(data?.years ?? []), ...(data?.months ?? []).map(m => m.slice(0, 4))])].sort().reverse();
  return <div className="settings-page single"><div className="settings-body">
    <header className="page-head"><span className="eyebrow">Your account</span><h1>Recaps</h1><p className="lead">What you watched each month and how your channel grew, then the whole year in January. Only you can see them.</p></header>
    {!data ? <p className="notice" role="alert">Your recaps couldn&apos;t be loaded. Please refresh.</p> : <>
      {years.map(year => <section key={year} aria-labelledby={`y${year}`}><h2 id={`y${year}`}>{year}</h2>
        <ul className="recap-list">
          {data.years.includes(year) && <li><Link href={`/recap/${year}`} className="panel recap-year"><span className="eyebrow">Your year</span><strong>{year}</strong></Link></li>}
          {data.months.filter(m => m.startsWith(year)).map(m => <li key={m}><Link href={`/recap/${m}`} className="panel"><strong>{monthName(m)}</strong></Link></li>)}
        </ul></section>)}
      {data.on && !years.length && <p className="empty-state">Your first recap comes on the 2nd of next month, if you watch or stream before then. <Link href="/browse">Find something to watch</Link></p>}
      <RecapSetting on={data.on} />
    </>}
  </div></div>;
}
