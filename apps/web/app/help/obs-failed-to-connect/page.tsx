import Link from "next/link";
import { Guide, guideMeta } from "../../../components/Guide";

export const metadata = guideMeta("/help/obs-failed-to-connect");

/** General steps checked against OBS's own knowledge base (Stream Connection Troubleshooting), December 29, 2026. */
export default function ObsFailedToConnect() {
  return <Guide path="/help/obs-failed-to-connect" intro="OBS shows the same message for almost every reason, so work down this list. The most common causes come first.">
    <section>
      <h2>On any platform</h2>
      <ol>
        <li><strong>Copy the server and stream key again.</strong> In OBS, open Settings → Stream, clear both fields and paste them fresh. A missing character or an extra space is enough to fail, and a key you&apos;ve replaced stops working.</li>
        <li><strong>Check the service.</strong> If Service is set to a different platform than the key belongs to, OBS sends the key to the wrong place.</li>
        <li><strong>Turn off your VPN</strong> and try again.</li>
        <li><strong>Check your firewall or antivirus.</strong> Turn it off for one test. If OBS connects, turn the protection straight back on and add an exception for OBS.</li>
        <li><strong>Reset OBS&apos;s network settings.</strong> In Settings → Advanced → Network, set Bind to IP to Default. If that changes nothing, try IP Family: IPv4 Only, and put it back if it doesn&apos;t help.</li>
        <li><strong>Restart your modem and router.</strong></li>
        <li><strong>Try another network,</strong> such as your phone&apos;s hotspot. If OBS connects there, your router, school or workplace network is blocking the connection.</li>
      </ol>
    </section>
    <section>
      <h2>On S.V.E.R</h2>
      <p>S.V.E.R refuses a connection that isn&apos;t ready, and OBS can&apos;t show the reason. Check that:</p>
      <ul>
        <li>Your title and category are saved in <Link href="/studio/stream">Creator Studio → Live stream</Link>. Studio warns you when they aren&apos;t.</li>
        <li>Service is set to Custom, and you pasted the whole Stream key, including the part after <code>?key=</code>.</li>
        <li>Your email is verified and two-factor authentication is on. Turning it off or resetting your password cancels your key.</li>
        <li>Your channel is in good standing. See <Link href="/settings/standing">Account standing</Link>.</li>
        <li>You aren&apos;t already live from another copy of OBS or another computer.</li>
        <li>Your network allows outgoing connections to the server&apos;s port, the number after the colon in the Server address.</li>
      </ul>
    </section>
    <section>
      <h2>If OBS connects, then stops</h2>
      <ul>
        <li><strong>It stops after about 15 seconds on S.V.E.R:</strong> OBS connected but didn&apos;t send H.264 video with AAC audio. Check both in Settings → Output.</li>
        <li><strong>It drops now and then:</strong> that&apos;s usually the network. See <Link href="/help/obs-lag">OBS stream lagging or dropping frames</Link>. On S.V.E.R you have 60 seconds to reconnect and carry on with the same broadcast.</li>
      </ul>
      <p>Still stuck? <Link href="/contact">Contact us</Link> with your username, what OBS says and what you&apos;ve tried. Never send your stream key.</p>
    </section>
  </Guide>;
}
