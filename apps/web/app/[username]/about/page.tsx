import { redirect } from "next/navigation";
import { ChannelFrame } from "../../../components/ChannelFrame";
import { SetupSection, Sponsors, type About } from "../../../components/AboutSections";
import { channelMetadata, loadChannel, type ChannelParams } from "../../../lib/channel";
import { apiGet } from "../../../lib/server-api";

export async function generateMetadata({ params }: { params: ChannelParams }) {
  return channelMetadata((await params).username, "About");
}
export default async function AboutTab({ params }: { params: ChannelParams }) {
  const data = await loadChannel((await params).username);
  // No About content yet: Home, not a "channel doesn't exist" page (it exists).
  if (!data.tabs.about) redirect(`/${data.channel.username}`);
  const name = data.channel.username;
  const about = (await apiGet<About>(`/api/channels/${encodeURIComponent(name)}/about`)).data;
  const owner = data.viewer.is_owner;
  return <ChannelFrame data={data} path={`/${name}/about`}>
    <Sponsors about={about} prompt={owner} />
    <SetupSection about={about} prompt={owner} />
  </ChannelFrame>;
}
