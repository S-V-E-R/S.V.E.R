import { notFound, redirect } from "next/navigation";
import { TournamentForm } from "../../../../../../components/Tournaments";
import { apiGet } from "../../../../../../lib/server-api";
import type { TournamentPage } from "../../../../../../lib/tournaments";
import { currentAccount, loginPath } from "../../../../../session";
import "../../../../../../styles/profiles.css";
import "../../../../../../styles/teams.css";
export const metadata = { title: "Edit tournament | S.V.E.R", robots: { index: false, follow: false } };
export default async function EditTournament({ params }: { params: Promise<{ id: string }> }) {
  if (!await currentAccount()) redirect(await loginPath());
  const { status, data } = await apiGet<TournamentPage>(`/api/tournaments/${encodeURIComponent((await params).id)}`);
  if (status === 404) notFound();
  if (!data) return <p role="alert">This tournament could not be loaded. Please try again.</p>;
  if (!data.viewer.can_manage || data.tournament.status !== "OPEN") redirect(`/g/${data.guild.slug}/tournaments/${data.tournament.id}`);
  return <div className="guild-page"><h1>Edit tournament</h1>{data.entries.length > 0 && <p>People have signed up, so the game, team size and 18+ setting stay as they are. If you change the start time, everyone is told and checks in again.</p>}<TournamentForm slug={data.guild.slug} initial={data.tournament} /></div>;
}
