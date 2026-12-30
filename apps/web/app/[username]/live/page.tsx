import Link from "next/link";
import { SeenCards } from "../../../components/SeenCards";
import { Board } from "../../../components/Board";
import { CoStreamChat } from "../../../components/CoStreamChat";
import { Crowd } from "../../../components/Crowd";
import { LivePlayer } from "../../../components/LivePlayer";
import { WatchLayout, WatchView } from "../../../components/WatchLayout";
import { PlaysControls } from "../../../components/PlaysControls";
import { EditStreamInfo } from "../../../components/EditStreamInfo";
import { channelMetadata, loadChannel, type ChannelParams } from "../../../lib/channel";
import { currentAccount } from "../../session";
import { Crest } from "../../../components/FactionIdentity";
import { factionInfo } from "../../../lib/factions";
import { themeOf } from "../../../lib/theme";
import { Avatar } from "../../../components/Avatar";
import { ChannelActions } from "../../../components/ChannelActions";
import { EffortLeaders, StandingPill } from "../../../components/Loyalty";
import { SectionHead, StreamGrid } from "../../../components/home/Shelves";
import type { LiveCard } from "../../../components/home/types";
import { TurfStrip } from "../../../components/TurfStrip";
import { TrailerCard } from "../../../components/TrailerCard";
import type { War } from "../../../lib/war";
import { apiGet } from "../../../lib/server-api";
import { JsonLd } from "../../../components/JsonLd";
import { broadcastJsonLd } from "../../../lib/seo";
import { GuildLink } from "../../../components/Guilds";
import { CoStreamPlayers, type Squad } from "../../../components/Squads";
import "../../../styles/profiles.css";
import "../../../styles/home.css";
import "../../../styles/teams.css";

export async function generateMetadata({ params }: { params: ChannelParams }) {
  return channelMetadata((await params).username, "Live");
}

/**
 * Focused watch layout (docs/DESIGN.md "Watch page"): 16:9 player, streamer bar, the stream's
 * interactive panels (Plays, polls, rally), Up next, and at 340 px the board over chat. Chat stays open while offline.
 */
export default async function Live({ params }: { params: ChannelParams }) {
  const data = await loadChannel((await params).username);
  const c = data.channel;
  const [account, suggestions, costream, war, listing] = await Promise.all([currentAccount(), apiGet<{ items: LiveCard[] }>(`/api/channels/${encodeURIComponent(c.username)}/suggestions`), apiGet<{ squad: Squad | null }>(`/api/channels/${encodeURIComponent(c.username)}/squad`), apiGet<War>("/api/factions/war"), apiGet<{ items: LiveCard[] }>("/api/discovery/live")]);
  // Whose ground this stream is on: its genre's holder this week (docs/FACTIONS.md).
  const genreId = listing.data?.items.find(s => s.username === c.username)?.genre ?? null;
  const ground = genreId ? war.data?.genres.find(g => g.id === genreId) ?? null : null;
  const squad = costream.data?.squad ?? null;
  const next = suggestions.data?.items.slice(0, 4) ?? [];
  // The streamer's colors frame their stream (player and streamer bar); everything that belongs to
  // the viewer (Up next, rally, chat) stays in the viewer's own colors, so ALLY and "Rally for
  // Myria" always mean the viewer's side.
  const description = c.bio?.trim() ? c.bio.slice(0, 200) : c.streaming_category ? `Live: ${c.streaming_category}` : `${c.display_name} is live on S.V.E.R`;
  return <WatchLayout plays={!!c.plays} board={!!c.board}><SeenCards surface="suggestion" />
    {c.live && <JsonLd data={broadcastJsonLd({ username: c.username, name: c.display_name, description, image: c.live_preview ? `https://sver.tv${c.live_preview}` : c.avatar?.["400"], started: c.live_started_at ?? undefined })} />}
    <div className="watch-main">
    {ground && <TurfStrip genre={{ id: ground.id, name: ground.name }} holder={ground.holder} viewer={account?.faction ?? null} onBreak={!!war.data?.season?.finished} />}
    <div className="watch-stage" {...themeOf(c)}>
    {squad ? <CoStreamPlayers initial={squad} focus={c.username} account={account?.username ?? null} /> : <div className="watch-player">
    <LivePlayer username={c.username} focused signedIn={!!account} initialLive={!!c.live}>
      <section className={c.trailer ? "watch-offline has-trailer" : "watch-offline"} aria-label="Stream">
        {c.trailer ? <TrailerCard trailer={c.trailer} heading="Watch the trailer" /> : <h2>{c.display_name} is offline</h2>}
        <p>{c.trailer && <span className="muted">{c.display_name} is offline right now. </span>}<Link className="button quiet" href={`/${c.username}?home`}>Go to the channel</Link></p>
      </section>
    </LivePlayer>
    </div>}
    <WatchView />
    <section className="streamer-bar" aria-label="Streamer">
      <Link href={`/${c.username}?home`} aria-label={`${c.display_name}'s channel`}>{c.faction ? <Crest faction={c.faction} size={48} /> : <Avatar sizes={c.avatar} name={c.display_name} size={48} />}</Link>
      <div className="streamer-name"><h1><Link href={`/${c.username}?home`}>{c.display_name}</Link></h1><p className="handle">@{c.username}</p><p className="streamer-tags">{c.faction && <Link href={`/factions/${c.faction}`} className="badge faction-tag">{factionInfo(c.faction).name}</Link>}{c.guild && <GuildLink guild={c.guild} />}<span className="muted">{c.follower_count.toLocaleString()} followers</span></p></div>
      {account && <StandingPill username={c.username} />}
      <ChannelActions username={c.username} displayName={c.display_name} viewer={data.viewer} path={`/${c.username}/live`} credit={account?.username ?? null} />
      {account && <EditStreamInfo username={c.username} />}
    </section>
    </div>
    <div className="watch-interact">
      {c.plays && <PlaysControls username={c.username} />}
      <Crowd username={c.username} signedIn={!!account} />
    </div>
    </div>
    <div className="watch-side">
      <Board username={c.username} published={!!c.board} />
      <CoStreamChat initial={squad} username={c.username} account={account?.username ?? null} top={<EffortLeaders username={c.username} />} />
    </div>
    <section className="watch-next" aria-labelledby="up-next"><SectionHead id="up-next" title="Up next" note="Same genre first, then same faction" href="/browse" link="Browse" />{next.length ? <StreamGrid streams={next} viewerFaction={account?.faction ?? null} /> : <p className="shelf-empty panel">{suggestions.data ? "No other streams are live right now." : "Live channels couldn’t be loaded."} <Link href="/">Explore the homepage</Link></p>}</section>
  </WatchLayout>;
}
