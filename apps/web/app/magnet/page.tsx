import Link from "next/link";
import { MagnetHype } from "../../components/MagnetHype";
import { currentAccount } from "../session";
import "../../styles/home.css";

import { publicMeta } from "../../lib/seo";
export const metadata = publicMeta("MAGNet: every live stream gets a turn | S.V.E.R", "MAGNet moves you to whichever stream is having a moment, and gives every stream its turn: 3 viewers or 3,000.", "/magnet");
export default async function GlobalHype() {
  const account = await currentAccount();
  return <div className="home"><header className="page-head"><span className="eyebrow">MAGNet</span><h1>Every stream gets a turn</h1><p className="lead">MAGNet moves you to whichever stream is having a moment, and gives every stream its turn: 3 viewers or 3,000. <Link href="/help/safety#magnet">How it stays fair</Link></p></header>
    <MagnetHype lane="global" account={account?.username ?? null} viewerFaction={account?.faction ?? null} /></div>;
}
