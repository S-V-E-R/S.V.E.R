import Link from "next/link";
import SitePage from "../../components/SitePage";
import { publicMeta } from "../../lib/seo";

export const metadata = publicMeta("Developers | S.V.E.R", "Build apps, bots, overlays and tools on S.V.E.R: sign-in, scopes, the API, live events and webhooks.", "/developers");

// Mirrors devapps.rs SCOPES and events.rs PUBLIC/PRIVATE (docs/DEVELOPER_PLATFORM.md); update both together.
const scopes = [
  ["user:read", "See the person's username, display name and faction"],
  ["channel:read", "See who chatted during their live stream, and how many people are watching"],
  ["chat:read", "Read chat as them"],
  ["chat:write", "Send chat messages as them"],
  ["channel:moderate", "Delete messages, time out and ban in chats they own or moderate"],
  ["channel:edit", "Change their stream's title, category, language, tags and labels"],
  ["channel:run", "Run raids, polls, predictions, highlight markers, reaction clips and the board's pause"],
  ["events:private", "Receive their channel's private events, such as subscriptions and tributes"],
  ["board:control", "Control their CrowdSync board like a connected game (setting the whole board also needs their “May set my board”)"],
  ["whispers:read", "Read their direct messages as they arrive"],
] as const;

const publicTopics = [
  ["channel:{name}:live", "Went live or offline"],
  ["channel:{name}:update", "Title, category and profile changes"],
  ["channel:{name}:follows", "The follower count, never who followed"],
  ["channel:{name}:raids", "Raids coming in"],
  ["channel:{name}:costream", "Co-stream members"],
  ["channel:{name}:board", "CrowdSync presses, results and board changes"],
  ["channel:{name}:poll", "A poll's start, votes and close"],
  ["channel:{name}:prediction", "A prediction's start, votes and close"],
  ["channel:{name}:surge", "Surge levels"],
  ["faction:{slug}:war", "Weekly checkpoint results"],
  ["chat:{name}", "Chat messages and deletions"],
] as const;

const privateTopics = [
  ["channel:{name}:follows:detail", "Who followed"],
  ["channel:{name}:subs", "New, renewed and gifted subscriptions"],
  ["channel:{name}:tributes", "Tributes"],
  ["channel:{name}:skills", "Skills used"],
  ["channel:{name}:moderation", "The moderation log"],
  ["channel:{name}:raid:incoming", "A raid's countdown starting"],
] as const;

const calls = [
  ["GET /api/v1/me", "The signed-in person: their permanent ID for your app, username, display name and faction (user:read)"],
  ["GET /api/v1/channels/{name}", "A channel: live, title, category, faction and followers, plus the category_id and revision a title change needs (client ID only)"],
  ["PATCH /api/me/stream", "Change the title, category, language, tags and labels. Send title, category_id and the current revision; an old revision is refused (channel:edit)"],
  ["POST /api/me/raids", "Start a raid (channel:run)"],
  ["DELETE /api/me/raids", "Cancel a raid that is counting down (channel:run)"],
  ["POST /api/channels/{name}/polls", "Start a poll or prediction (channel:run)"],
  ["POST /api/channels/{name}/polls/{id}/close", "Close one (channel:run)"],
  ["POST /api/channels/{name}/marker", "Add a highlight marker (channel:run)"],
  ["POST /api/channels/{name}/reaction", "Suggest a clip when the streamer reacts (channel:run)"],
  ["PUT /api/channels/{name}/board/disabled", "Pause or resume the CrowdSync board (channel:run)"],
  ["GET /api/channels/{name}/chatters", "Who has chatted during the live stream, and how many are watching (channel:read)"],
  ["DELETE /api/channels/{name}/chat/messages/{id}", "Delete a chat message. Send a JSON body; its reason can be empty (channel:moderate)"],
  ["POST /api/channels/{name}/chat/restrictions", "Time someone out for 60 seconds to 14 days, or ban them: username, kind (timeout or ban), seconds for a timeout, and an optional reason (channel:moderate)"],
  ["GET /api/me/overlays/activity", "The channel's last 50 alerts: follows, subscriptions, tributes, Skills and raids (events:private)"],
] as const;

const sections = [
  ["start", "Get started"], ["sign-in", "Sign-in"], ["scopes", "Scopes"], ["api", "API"],
  ["events", "Live events"], ["chat-games", "Chat games"], ["webhooks", "Webhooks"], ["catalog", "CrowdSync catalog"], ["rules", "Rules"],
] as const;

function Table({ head, rows }: { head: [string, string]; rows: readonly (readonly [string, string])[] }) {
  return <div className="dev-table"><table>
    <thead><tr><th scope="col">{head[0]}</th><th scope="col">{head[1]}</th></tr></thead>
    <tbody>{rows.map(([a, b]) => <tr key={a}><td><code>{a}</code></td><td>{b}</td></tr>)}</tbody>
  </table></div>;
}

/** Public developer docs (docs/DEVELOPER_PLATFORM.md, as built). /dev redirects here. */
export default function DevelopersPage() {
  return <SitePage path="/developers" title="Developers" intro="Build apps, bots, overlays and tools for S.V.E.R. Sign people in, read channels, run their stream's actions and react to live events as they happen." wide>
    <div className="policy-layout">
      <nav className="policy-contents" aria-label="On this page">
        <h2>On this page</h2>
        <ol>{sections.map(([id, title]) => <li key={id}><a href={`#${id}`}>{title}</a></li>)}</ol>
      </nav>
      <div className="policy-text">
        <section id="start">
          <h2>Get started</h2>
          <ol>
            <li>Verify your email and turn on two-factor sign-in.</li>
            <li>Register an app in <Link href="/settings/developer">Settings → Developer</Link>. You can have up to 10. Each one gets a public client ID.</li>
            <li>Add redirect URIs: <code>https://</code>, or <code>http://127.0.0.1</code> on any port for desktop apps.</li>
            <li>Server apps can create a client secret. It&apos;s shown once, so store it safely. You can rotate it at any time.</li>
          </ol>
          <p>Every API call sends your client ID in an <code>SVER-Client-Id</code> header, including public reads.</p>
        </section>

        <section id="sign-in">
          <h2>Sign-in</h2>
          <p>S.V.E.R uses OAuth 2.1: authorization code with PKCE (<code>S256</code>) for every app, and no implicit flow. Send people to:</p>
          <pre><code>{`https://sver.tv/oauth/authorize?response_type=code
  &client_id=YOUR_CLIENT_ID
  &redirect_uri=https://example.com/callback
  &scope=user:read chat:read
  &state=RANDOM
  &code_challenge=BASE64URL_SHA256_OF_VERIFIER
  &code_challenge_method=S256`}</code></pre>
          <p>They see your app&apos;s name, icon and owner, and each scope in plain words. If they allow it, you get a <code>code</code> that works once and lasts 10 minutes. Exchange it at <code>POST https://sver.tv/api/oauth/token</code> (form-encoded):</p>
          <pre><code>{`grant_type=authorization_code&code=…&redirect_uri=…&client_id=…&code_verifier=…
(server apps also send client_secret=…)

→ {"access_token":"…","token_type":"Bearer","expires_in":3600,
   "refresh_token":"…","scope":"user:read chat:read"}`}</code></pre>
          <p>Access tokens last 1 hour. Refresh tokens last 60 days and work once: <code>grant_type=refresh_token</code> returns a new pair. Reusing an old refresh token revokes the whole grant. <code>POST /api/oauth/revoke</code> ends a grant, and people can disconnect your app at any time in Settings → Connected apps.</p>
          <h3>Devices without a browser</h3>
          <p>For desktop, TV and console apps, use device sign-in (RFC 8628). <code>POST /api/oauth/device</code> with <code>client_id</code> and <code>scope</code> returns a 6-character code to show, like <code>BCD-FGH</code>. The person enters it at <Link href="/go">sver.tv/go</Link>. Poll the token endpoint with <code>grant_type=urn:ietf:params:oauth:grant-type:device_code</code> no faster than every 5 seconds. Codes expire after 10 minutes.</p>
          <h3 id="crowdsync-games">CrowdSync games</h3>
          <p>A game connects to a streamer&apos;s board the same way: device sign-in with the <code>board:control</code> scope, then the board gateway at <code>wss://sver.tv/api/integrations/ws</code> with the access token and your client ID. Register the game without a client secret; the client ID is public and is all a game needs. The board SDKs for JavaScript, Unity and Unreal do this for you: give them the client ID, show the code they hand you, and they keep and renew the sign-in. On the approval screen the streamer can tick &ldquo;May set my board&rdquo; to let the game bring its own board. A browser game can call the device, token and revoke endpoints from its own site.</p>
        </section>

        <section id="scopes">
          <h2>Scopes</h2>
          <p>Ask only for what your app needs. Scopes are separated by spaces.</p>
          <Table head={["Scope", "Lets your app"]} rows={scopes} />
        </section>

        <section id="api">
          <h2>API</h2>
          <p>The base URL is <code>https://sver.tv/api</code>. Send <code>SVER-Client-Id</code> on every call, and <code>Authorization: Bearer ACCESS_TOKEN</code> when acting as someone. A web page on another site can call only the sign-in endpoints (device, token and revoke); make other calls from a server or a desktop app.</p>
          <Table head={["Call", "What it does"]} rows={calls} />
          <p>Each app can make 600 calls a minute for each person it acts for; calls without a token count per app and address instead. Sign-in has its own limits: 120 token requests a minute per app and address, and 20 device codes an hour per address. A WebSocket connection takes at most 10 method calls a second. Every response includes <code>RateLimit-Limit</code>, <code>RateLimit-Remaining</code> and <code>RateLimit-Reset</code>. Over the limit, you get <code>429</code> with <code>Retry-After</code>.</p>
        </section>

        <section id="events">
          <h2>Live events</h2>
          <p>Use one WebSocket instead of polling:</p>
          <pre><code>{`wss://sver.tv/api/events?client_id=YOUR_CLIENT_ID&access_token=OPTIONAL

→ {"type":"method","id":1,"method":"subscribe","params":{"topics":["channel:joe:live"]}}
← {"type":"reply","id":1,…}
← {"type":"event","id":42,"topic":"channel:joe:live","data":{"live":true},"at":"…"}`}</code></pre>
          <p>Other methods are <code>unsubscribe</code>, <code>ping</code>, <code>history</code> (the last 50 chat messages, from the latest stream unless the channel keeps past chat) and <code>send</code> (chat, with <code>chat:write</code>). After a reconnect, subscribe again with <code>since</code> set to your last event ID to replay the past 5 minutes. A connection can have up to 200 topics, and each app and person up to 10 connections. Without a token, that is per app and address, and an address can open 30 connections a minute across all apps.</p>
          <h3>Public topics (client ID only)</h3>
          <Table head={["Topic", "Events"]} rows={publicTopics} />
          <h3>Private topics (owner or moderator, with events:private)</h3>
          <Table head={["Topic", "Events"]} rows={privateTopics} />
          <p>With a person&apos;s own token, you can also subscribe to <code>{"user:{name}:notifications"}</code> (<code>user:read</code>) and <code>{"user:{name}:whispers"}</code> (<code>whispers:read</code>).</p>
        </section>

        <section id="chat-games">
          <h2>Chat games</h2>
          <p>For a game people join by typing in chat, such as <code>!play</code>:</p>
          <ol>
            <li>Sign the streamer in with device sign-in and the scopes <code>user:read chat:write</code>. <code>GET /api/v1/me</code> gives you their username.</li>
            <li>Subscribe to <code>{"chat:{name}"}</code> on the live events socket. Each message looks like this, with more fields for badges and replies:</li>
          </ol>
          <pre><code>{`{"type":"event","topic":"chat:joe","data":{"type":"message","message":{
  "id":"…","body":"!play","created_at":"…",
  "author":{"id":"PERMANENT_ID","username":"ann","display_name":"Ann",…},
  "role":null,"moderator":false,"vip":false,"sub":{"tier":1,"months":3},…}}}`}</code></pre>
          <ul>
            <li><strong>Who typed it:</strong> S.V.E.R signs people in before they can chat, and only accounts with a verified email can. You don&apos;t need to check the player again.</li>
            <li><strong>Save progress by <code>author.id</code>, not by name.</strong> It stays the same when someone changes their username, and an old username can go to someone else. The ID belongs to your app: the same person has a different one in every other app. If a player signs in to your game or site, <code>GET /api/v1/me</code> returns the same <code>id</code>.</li>
            <li><strong>Players on Twitch, YouTube and Kick:</strong> if the streamer has linked those chats, their messages arrive here too, with an <code>outside</code> object and no <code>author.id</code>. To let those people play, save them by <code>outside.platform</code> and <code>outside.sender_id</code> together, and show <code>outside.name</code>. They have no S.V.E.R account, so S.V.E.R hasn&apos;t checked who they are or filtered their names: check <code>outside.name</code> before you post it. If your game already reads one of those chats itself, skip its lines here, or its players join twice.</li>
            <li><strong>Saved YouTube players:</strong> YouTube lets apps keep its data for at most 30 days without refreshing it. Delete a YouTube player&apos;s ID and name once they haven&apos;t played for 30 days.</li>
            <li><strong>Skip lines where <code>outside.platform</code> is <code>bot</code>.</strong> They come from the channel&apos;s bot.</li>
            <li><strong>Subscribers, moderators and VIPs:</strong> <code>sub</code> is null without an active subscription, and <code>moderator</code> and <code>vip</code> are true or false. The streamer is the author whose <code>id</code> matches their own <code>GET /api/v1/me</code>.</li>
            <li><strong>Co-streams:</strong> when streamers merge their chats, the topic delivers the shared chat, and <code>send</code> posts there. If you follow several of them, the same message arrives on each topic with the same <code>id</code>. In shared chat, <code>sub</code>, <code>moderator</code> and <code>vip</code> count for any of the streamers&apos; channels.</li>
            <li><strong>Posting:</strong> <code>send</code> posts as the streamer, under the chat&apos;s limits of 2 messages a second and 20 in 10 seconds. Announce results together, not one line per player. Your messages show in S.V.E.R chat only, not on Twitch, YouTube or Kick.</li>
            <li><strong>Slow mode, followers-only and subscribers-only chat</strong> also apply to <code>!play</code>.</li>
          </ul>
          <p>A complete example is on <a href="https://github.com/S-V-E-R/S.V.E.R/tree/main/integrations/chat-game">GitHub</a>. For buttons beside the stream instead of chat commands, use a <a href="#crowdsync-games">CrowdSync board</a>.</p>
        </section>

        <section id="webhooks">
          <h2>Webhooks</h2>
          <p>Get the same events posted to your server. <code>POST /api/hooks</code> with <code>{`{"topics":[…],"url":"https://…"}`}</code> returns a signing secret once. <code>GET /api/hooks</code> lists your hooks and <code>{"DELETE /api/hooks/{id}"}</code> removes one. You can also manage them in Settings → Developer. Each hook takes up to 50 topics, and each person can have 20 hooks. Apps register hooks with the person&apos;s bearer token.</p>
          <p>Each delivery is the event JSON with an <code>SVER-Signature: t=TIMESTAMP,v1=HEX</code> header, where <code>v1</code> is the HMAC-SHA256 of <code>TIMESTAMP.BODY</code> with your secret. Check it, and reject old timestamps. Failed deliveries are tried up to 8 times in all, with the gap doubling from 10 seconds. After 50 failures in a row the hook turns off and you get a notification. Private and local addresses are refused.</p>
        </section>

        <section id="catalog">
          <h2>CrowdSync catalog</h2>
          <p>The <Link href="/crowdsync">catalog</Link> is where streamers find CrowdSync games and ready-made boards. Each app can have one listing. Send it in from <Link href="/settings/developer">Settings → Developer</Link>, under the app.</p>
          <ul>
            <li><strong>What a listing has:</strong> a name (3 to 40 characters), a one-line summary (up to 120), a description (up to 2,000), an <code>https://</code> link to the game&apos;s store page or site (a normal web address, not an IP address or a sver.tv page), your app&apos;s icon and up to 4 screenshots.</li>
            <li><strong>The board:</strong> either a board streamers can add to their library (your draft, a board from your library or a <code>.sverboard.json</code> file), or &ldquo;this game sets its own board&rdquo; for a game that defines it when connected. Effects that use your own Skills become &ldquo;none&rdquo;, because other channels don&apos;t have them.</li>
            <li><strong>Review:</strong> staff review every new listing and every change before it appears. While a change waits, the listing stays up as it was. If staff reject or remove a listing, you see the reason and can send it in again.</li>
            <li><strong>What&apos;s allowed:</strong> nothing banned by the <Link href="/guidelines">Community Guidelines</Link>; no gambling or betting; nothing that lets a viewer pay for an advantage over other viewers; no one else&apos;s name, art or trademarks without permission; a link that leads to the game or its maker; screenshots of the actual game or board.</li>
            <li><strong>Order:</strong> listings are shown newest first and searched by name. There is no ranking by spending and no paid placement.</li>
            <li><strong>Counts:</strong> a listing shows how many channels added its board (or, for a game with its own board, how many connected it). It never shows who.</li>
            <li><strong>Your name:</strong> the listing shows your display name and links to your channel. Under-18 developers aren&apos;t named.</li>
            <li>Images go through the same checks as every upload, and a <Link href="/take-it-down">Take It Down request</Link> removes them. Suspending an app hides its listing.</li>
          </ul>
        </section>

        <section id="rules">
          <h2>Rules</h2>
          <ul>
            <li>Third-party apps can never move money: no Valor spending, tributes, Skills, payouts or purchases. The one exception: a game with &ldquo;Game confirms&rdquo; on decides whether a viewer&apos;s board press is charged or refunded. S.V.E.R Desktop, our own app, can press CrowdSync buttons for a viewer, spending their Engagement Valor, but only when that viewer clicks.</li>
            <li>Events and responses never include email, IP address or internal IDs. The permanent ID your app sees for a person works only in your app. Under-18 accounts never appear by name in public events.</li>
            <li>Follow the <Link href="/terms">Terms</Link> and <Link href="/guidelines">Community Guidelines</Link>. Staff can suspend an app that breaks them.</li>
            <li>SDKs for JavaScript, Unity and Unreal, the OBS bridge, the Stream Deck plugin and the bridge for Streamer.bot and SAMMI are open source on <a href="https://github.com/S-V-E-R/S.V.E.R/tree/main/integrations">GitHub</a>. Questions? <Link href="/contact">Get in touch</Link>.</li>
          </ul>
        </section>
      </div>
    </div>
  </SitePage>;
}
