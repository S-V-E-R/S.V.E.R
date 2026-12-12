import Link from "next/link";
import { Fragment } from "react";
import { notFound } from "next/navigation";
import { SectionTitle } from "../../components/SideMenu";
import { StaffStepUp } from "../../components/StepUp";
import { apiGet } from "../../lib/server-api";
import "../../styles/profiles.css";

// Admin's menu, by section. It also names each page in the tab title.
const MENU: [string, [string, string][]][] = [
  ["MODERATION", [["/admin/take-it-down", "Take It Down"], ["/admin/reports", "Reports"], ["/admin/copyright", "Copyright"], ["/admin/appeals", "Appeals"], ["/admin/bans", "Bans"], ["/admin/streams", "Live streams"], ["/admin/magnet", "MAGNet"], ["/admin/categories", "Categories"], ["/admin/factions", "Factions"], ["/admin/guilds", "Guilds"], ["/admin/integrity", "Integrity"], ["/admin/shine", "Good Works"], ["/admin/usernames", "Username claims"], ["/admin/media", "Media review"], ["/admin/catalog", "CrowdSync catalog"], ["/admin/parts", "Setup parts"]]],
  ["OPERATIONS", [["/admin/switches", "Switches and banner"], ["/admin/discord", "Discord bot"], ["/admin/money", "Money"], ["/admin/wall", "The Wall"], ["/admin/supporters", "Supporters"], ["/admin/ads/network", "Ad network"], ["/admin/ads", "Ads (test)"], ["/admin/ravens-eye", "Raven's Eye"], ["/admin/jobs", "Jobs"], ["/admin/audit", "Audit log"]]],
];

// Admin pages render only for staff with MFA; everyone else gets the site 404 (the API decides).
export const metadata = { title: "Admin | S.V.E.R", robots: { index: false, follow: false } };
export default async function AdminLayout({ children }: { children: React.ReactNode }) {
  const { status } = await apiGet("/api/admin/appeals");
  if (status !== 200) notFound();
  return <div className="settings-page">
    <SectionTitle section="Admin" links={MENU.flatMap(([, links]) => links)} />
    <nav className="settings-nav" aria-label="Admin"><Link href="/admin">Home</Link>{MENU.map(([section, links]) => <Fragment key={section}><span className="eyebrow">{section}</span>{links.map(([href, text]) => <Link key={href} href={href}>{text}</Link>)}</Fragment>)}</nav>
    <div className="settings-body">{children}</div>
    <StaffStepUp />
  </div>;
}
