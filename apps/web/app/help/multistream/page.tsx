import Link from "next/link";
import { Guide, guideMeta } from "../../../components/Guide";

export const metadata = guideMeta("/help/multistream");

/** How S.V.E.R's side works: docs/LINKED_CHAT.md. Other platforms' rules change, so this links the reader to them instead of repeating them. */
export default function Multistream() {
  return <Guide path="/help/multistream" intro="Multistreaming sends one show to more than one platform, so people can watch where they already are. You're encouraged to do it on S.V.E.R.">
    <section>
      <h2>Two ways to do it</h2>
      <ul>
        <li><strong>Your PC sends a copy to each platform.</strong> This needs an OBS plugin, and your upload speed has to carry every copy. Three platforms at 6 Mbps each is 18 Mbps, all the time.</li>
        <li><strong>You send one stream, and a service passes it on.</strong> Your PC and your connection do the same work as for one platform.</li>
      </ul>
      <p>S.V.E.R does the second. You stream here as usual, and it relays the same video to up to three other platforms without re-encoding it, so they get the quality you send.</p>
    </section>
    <section>
      <h2>Set it up on S.V.E.R</h2>
      <ol>
        <li>Get your stream working here first. <Link href="/help/obs-setup">How to set up OBS to stream</Link> has the steps.</li>
        <li>Find your stream key in the other platform&apos;s streaming settings.</li>
        <li>In <Link href="/studio/restream">Creator Studio → Restream</Link>, choose Twitch, YouTube, Kick or Custom RTMP and paste the key. Twitch and YouTube fill in the server for you. For Kick or a custom platform, paste the server address too.</li>
        <li>Go live on S.V.E.R. Each destination you&apos;ve switched on goes live with you, and Studio shows the status of each one.</li>
      </ol>
      <p>Your keys are stored encrypted and never shown again. If one platform drops, S.V.E.R reconnects to it, and your stream here carries on.</p>
      <p>If Studio says “Key rejected”, copy the key from that platform again and choose Replace key.</p>
    </section>
    <section>
      <h2>Keep up with every chat</h2>
      <p>Link your Twitch, YouTube and Kick accounts in <Link href="/studio/linked-chat">Creator Studio → Linked chat</Link>. While you&apos;re live, their messages appear in your S.V.E.R chat, marked with the platform they came from. You can reply from there, and your reply is posted on that platform from your own account.</p>
    </section>
    <section>
      <h2>Check before you go live</h2>
      <ul>
        <li><strong>Each platform&apos;s rules.</strong> Some limit multistreaming, or don&apos;t allow another platform&apos;s chat inside the video. Rules change, so read the current ones, and check any contract you&apos;ve signed.</li>
        <li><strong>Your settings.</strong> Every platform gets the same video. If one asks for a lower bitrate than you send, lower yours.</li>
        <li><strong>Where to send people.</strong> Pick one place for your schedule and links, so viewers know where to find you next time.</li>
      </ul>
    </section>
  </Guide>;
}
