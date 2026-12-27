import type { Metadata } from "next";
import { notFound, redirect } from "next/navigation";
import { cache } from "react";
import { TournamentHub } from "../../../../../components/Tournaments";
import { publicMeta } from "../../../../../lib/seo";
import { apiGet } from "../../../../../lib/server-api";
import { formatText, teams, type TournamentPage } from "../../../../../lib/tournaments";
import "../../../../../styles/profiles.css";
import "../../../../../styles/teams.css";
type Params = Promise<{ name: string; id: string }>;
const load = cache(async (id: string) => apiGet<TournamentPage>(`/api/tournaments/${encodeURIComponent(id)}`));

export async function generateMetadata({ params }: { params: Params }): Promise<Metadata> {
  const { data } = await load((await params).id);
  if (!data) return { title: "Tournament | S.V.E.R", robots: { index: false, follow: false } };
  const { tournament: t, guild: g } = data;
  return publicMeta(`${t.title} | S.V.E.R`, `${t.category.name} ${teams(t.team_size)} tournament by ${g.name}. ${formatText(t)}.`, `/g/${g.slug}/tournaments/${t.id}`, g.avatar ?? undefined);
}
export default async function Tournament({ params, searchParams }: { params: Params; searchParams: Promise<{ join?: string }> }) {
  const [{ name, id }, { join }] = await Promise.all([params, searchParams]);
  const { status, data } = await load(id);
  if (status === 404) notFound();
  if (!data) return <p role="alert">This tournament could not be loaded. Please try again.</p>;
  const joinCode = typeof join === "string" ? join : "";
  if (data.guild.slug.toLowerCase() !== decodeURIComponent(name).toLowerCase()) redirect(`/g/${data.guild.slug}/tournaments/${id}${joinCode ? `?join=${encodeURIComponent(joinCode)}` : ""}`);
  return <TournamentHub initial={data} joinCode={joinCode} />;
}
