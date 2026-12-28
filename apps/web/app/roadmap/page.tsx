import Link from "next/link";
import SitePage from "../../components/SitePage";
import RoadmapProgress from "./progress";
import { parseRoadmap, type Roadmap } from "./data";
import { apiOrigin } from "../../lib/server-api";
import { publicMeta } from "../../lib/seo";

export const metadata = publicMeta("Roadmap | S.V.E.R", "What is available on S.V.E.R and what comes next: accounts, profiles, live streams, factions and fair discovery.", "/roadmap");

export default async function RoadmapPage() {
  let roadmap: Roadmap | null = null;
  try {
    const response = await fetch(`${apiOrigin()}/api/roadmap`, { cache: "no-store", signal: AbortSignal.timeout(5000) });
    if (response.ok) roadmap = parseRoadmap(await response.json());
  } catch {
    // The live client retries; never substitute invented completion statuses.
  }
  return <SitePage path="/roadmap" title="The road ahead" intro="What you can use today and what comes next." wide>
    <p className="notice">This is the build order, not a set of release dates. Progress below follows the roadmap published with the running server.</p>
    <RoadmapProgress initial={roadmap} />
    <section aria-labelledby="pages-title">
      <h2 id="pages-title">Alongside the modules</h2>
      <p className="site-prose">The <Link href="/about">About</Link>, <Link href="/help">Help & FAQ</Link>, <Link href="/developers">Developers</Link>, <Link href="/open-data">Open data</Link>, faction information and policy pages are live. The public <Link href="/take-it-down">Take It Down request form</Link> and removal workflow are in place.</p>
    </section>
    <section aria-labelledby="later-title">
      <h2 id="later-title">After the core</h2>
      <p>Several of these shipped early. What is still ahead is planned work, with no promised release date.</p>
      <div className="roadmap-later">
        <section className="frame"><p className="eyebrow">Live now</p><h3>Earnings, rewards & creator tools</h3><p>Creator payouts are live: subscriptions, gift subs, tributes and Skills are paid out every two weeks through Stripe, with Early Pay in between (see <Link href="/terms">Creator earnings and payouts</Link>). Valor, progression, achievements, native alerts and overlays, and linked chat and restreaming are live too.</p></section>
        <section className="frame"><p className="eyebrow">Live now</p><h3>Guilds, tournaments & co-streams</h3><p>Streamers from any faction can team up in a <Link href="/guilds">guild</Link>, host tournaments with brackets, casters and OBS overlays, and co-stream with up to four channels and one shared chat.</p></section>
        <section className="frame"><p className="eyebrow">Live now</p><h3>Apps & games</h3><p>Developers can build on sign-in, live events, webhooks and chat, and connect games to the board beside a stream. Start on the <Link href="/developers">Developers page</Link>, or browse the <Link href="/crowdsync">CrowdSync catalog</Link>.</p></section>
        <section className="frame"><p className="eyebrow">In progress</p><h3>Phone app & creator stores</h3><p>The Android app is in public testing, with test builds on <a href="https://github.com/S-V-E-R/S.V.E.R/releases">GitHub</a>. It isn&apos;t in the App Store or Google Play yet. Creator stores can be set up in Creator Studio, but checkout isn&apos;t built.</p></section>
        <section className="frame"><p className="eyebrow">Later</p><h3>Ads and viewer earnings</h3><p>Ads and Ad Valor are not live yet. When ads arrive, the viewers who watched will share in what they earn.</p></section>
      </div>
    </section>
    <section className="site-prose" aria-labelledby="updates-title">
      <h2 id="updates-title">Follow the work</h2>
      <p>S.V.E.R is open source under AGPL-3.0. The <a href="https://github.com/S-V-E-R/S.V.E.R">source repository</a> and <a href="https://github.com/S-V-E-R/S.V.E.R/blob/main/docs/ROADMAP.md">development roadmap</a> track the work. If something available today is broken, <Link href="/contact">contact support</Link>.</p>
    </section>
  </SitePage>;
}
