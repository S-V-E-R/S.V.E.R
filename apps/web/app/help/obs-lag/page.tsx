import Link from "next/link";
import { Guide, guideMeta } from "../../../components/Guide";

export const metadata = guideMeta("/help/obs-lag");

/** General steps checked against OBS's own knowledge base (connection and encoding troubleshooting), December 29, 2026. */
export default function ObsLag() {
  return <Guide path="/help/obs-lag" intro="Three different problems look the same to a viewer. OBS can tell you which one you have, so check before you change anything.">
    <section>
      <h2>Find the cause</h2>
      <p>In OBS, open View → Stats while you stream, and watch which number climbs.</p>
      <ul>
        <li><strong>Dropped frames (network):</strong> your connection can&apos;t carry the bitrate you set.</li>
        <li><strong>Skipped frames due to encoding lag:</strong> your encoder can&apos;t keep up. OBS may also say “Encoding overloaded”.</li>
        <li><strong>Frames missed due to rendering lag:</strong> your graphics card is too busy to draw your scene.</li>
      </ul>
      <p>If none of them climb, OBS is fine. Look at your settings or the viewer&apos;s connection, further down.</p>
    </section>
    <section>
      <h2>Fix dropped frames</h2>
      <ol>
        <li>Use a network cable instead of Wi-Fi.</li>
        <li>Lower Video Bitrate in Settings → Output. About 75% of your steady upload speed is a sensible ceiling.</li>
        <li>Pause downloads, cloud backups and other uploads on your network.</li>
        <li>Turn off your VPN, and any “network boost” software that came with your PC.</li>
        <li>Restart your modem and router, and update your network driver.</li>
        <li>If it keeps happening at a low bitrate, contact your internet provider. Tell them the times it drops.</li>
      </ol>
    </section>
    <section>
      <h2>Fix encoding lag</h2>
      <ol>
        <li>If you use x264, switch to a hardware encoder (NVIDIA, AMD or Intel) or choose a faster CPU preset.</li>
        <li>Lower Output Resolution in Settings → Video, for example to 1280×720.</li>
        <li>Lower the frame rate from 60 to 30.</li>
        <li>Close other programs that use your processor or graphics card.</li>
      </ol>
    </section>
    <section>
      <h2>Fix rendering lag</h2>
      <ol>
        <li>Cap your game&apos;s frame rate or turn on V-Sync, so the game leaves room for OBS.</li>
        <li>Lower the game&apos;s graphics settings.</li>
        <li>On Windows, run OBS as administrator.</li>
        <li>Remove Browser sources and filters you don&apos;t need.</li>
      </ol>
    </section>
    <section>
      <h2>When OBS looks fine</h2>
      <ul>
        <li><strong>Seconds behind, arriving in chunks or skipping ahead on S.V.E.R:</strong> check the input health readings in <Link href="/studio/stream">Creator Studio</Link>. The keyframe interval should read “1 second or less” and B-frames “Off”. <Link href="/help/obs-setup">Set up OBS</Link> shows where to change them. Restart the stream afterwards.</li>
        <li><strong>Sound that drifts late:</strong> an audio device probably stalled, and OBS keeps the extra delay until you restart it. Its log says “Max audio buffering reached”. Restart OBS before you go live.</li>
        <li><strong>Only one viewer has trouble:</strong> it&apos;s probably their connection. Ask someone else before you change your settings.</li>
      </ul>
      <p>OBS locks its output settings while you&apos;re streaming or recording. Stop both, make one change, then test again.</p>
    </section>
  </Guide>;
}
