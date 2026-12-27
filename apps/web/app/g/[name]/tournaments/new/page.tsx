import Link from "next/link";
import { notFound, redirect } from "next/navigation";
import { TournamentForm } from "../../../../../components/Tournaments";
import type { GuildPage } from "../../../../../lib/guilds";
import { apiGet } from "../../../../../lib/server-api";
import { currentAccount, loginPath } from "../../../../session";
import "../../../../../styles/profiles.css";
import "../../../../../styles/teams.css";
export const metadata = { title: "Host a tournament | S.V.E.R", robots: { index: false, follow: false } };
export default async function NewTournament({ params }: { params: Promise<{ name: string }> }) {
  if (!await currentAccount()) redirect(await loginPath());
  const { name } = await params;
  const { status, data } = await apiGet<GuildPage>(`/api/guilds/${encodeURIComponent(name)}`);
  if (status === 404) notFound();
  if (!data) return <p role="alert">This guild could not be loaded. Please try again.</p>;
  if (!data.viewer.can_manage || data.guild.status !== "ACTIVE") redirect(`/g/${encodeURIComponent(name)}`);
  return <div className="guild-page"><p><Link href={`/g/${data.guild.slug}`}>{data.guild.name}</Link></p><h1>Host a tournament</h1><TournamentForm slug={data.guild.slug} /></div>;
}
