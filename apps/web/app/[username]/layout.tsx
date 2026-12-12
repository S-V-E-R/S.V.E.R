import { SongHost } from "../../components/SongPlayer";

/** Every channel tab shares one song host, so the profile song keeps playing between tabs. */
export default async function ChannelLayout({ children, params }: { children: React.ReactNode; params: Promise<{ username: string }> }) {
  return <SongHost key={(await params).username.toLowerCase()}>{children}</SongHost>;
}
