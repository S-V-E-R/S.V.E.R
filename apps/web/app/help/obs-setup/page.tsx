import Link from "next/link";
import { Guide, guideMeta } from "../../../components/Guide";

export const metadata = guideMeta("/help/obs-setup");

/** The settings follow docs/LIVE_STREAMS.md (OBS baseline) and docs/OBS.md. */
export default function ObsSetup() {
  return <Guide path="/help/obs-setup" intro="Connect OBS Studio, pick settings that play smoothly, and test before anyone is watching.">
    <section>
      <h2>Before you start</h2>
      <ul>
        <li>Install OBS Studio from <a href="https://obsproject.com" rel="noopener">obsproject.com</a>. It&apos;s free.</li>
        <li>Use a wired connection if you can. Wi-Fi is a common cause of a stream that stutters.</li>
        <li>Run a speed test and note your upload speed. The settings below need about 10 Mbps of upload to leave room for everything else.</li>
        <li>To stream on S.V.E.R, verify your email and turn on two-factor authentication in <Link href="/account">Account security</Link>. There&apos;s no application and no follower minimum.</li>
      </ul>
    </section>
    <section>
      <h2>Connect OBS</h2>
      <ol>
        <li>In <Link href="/studio/stream">Creator Studio → Live stream</Link>, save a title and category. S.V.E.R refuses the connection until both are saved.</li>
        <li>Create or show your stream key, then copy the Server and Stream key fields. Anyone with your key can stream as you, so never show it on screen.</li>
        <li>In OBS, open Settings → Stream and choose Service: Custom.</li>
        <li>Paste the Server. Paste the whole Stream key, including the part after <code>?key=</code>.</li>
      </ol>
      <p>Skip OBS&apos;s Auto-Configuration Wizard. Its bandwidth test can fail even when streaming works.</p>
    </section>
    <section>
      <h2>Choose your settings</h2>
      <p>Open Settings → Output, set Output Mode to Advanced, and use the Streaming tab.</p>
      <ul>
        <li><strong>Encoder:</strong> H.264. A hardware encoder (NVIDIA, AMD or Intel) leaves your processor free for the game. Use x264 if you don&apos;t have one.</li>
        <li><strong>Rate Control:</strong> CBR.</li>
        <li><strong>Bitrate:</strong> 6000 Kbps. If your upload speed is under about 10 Mbps, lower the bitrate, the resolution or both.</li>
        <li><strong>Keyframe Interval:</strong> 1 s. Not 0, which means automatic.</li>
        <li><strong>B-frames:</strong> 0. With x264, set Tune to zerolatency, which turns them off.</li>
        <li><strong>Audio:</strong> AAC at 160 Kbps.</li>
        <li><strong>Settings → Video:</strong> an output resolution up to 1920×1080, at up to 60 frames per second. 1280×720 is a good choice for a slower connection or an older PC.</li>
      </ul>
      <p>The keyframe and B-frame settings are what keep playback about a second behind you on S.V.E.R. Other platforms may ask for different values.</p>
    </section>
    <section>
      <h2>Test it</h2>
      <ol>
        <li>Press Start Recording, talk and play for a minute, then watch the file. Check that your voice is louder than the game. A recording never leaves your PC.</li>
        <li>Press Start Streaming. You&apos;re live once OBS connects, and Studio shows it within a few seconds.</li>
        <li>Look at the input health readings in <Link href="/studio/stream">Creator Studio</Link>. The keyframe interval should read “1 second or less” and B-frames should read “Off”.</li>
      </ol>
      <p>If OBS won&apos;t connect, see <Link href="/help/obs-failed-to-connect">OBS says “Failed to connect to server”</Link>. If the picture stutters, see <Link href="/help/obs-lag">OBS stream lagging or dropping frames</Link>.</p>
    </section>
    <section>
      <h2>Add your alerts and chat</h2>
      <ul>
        <li><strong>Alerts:</strong> make a link in <Link href="/studio/overlays">Creator Studio → Alerts &amp; overlays</Link> and add it to OBS as a Browser source.</li>
        <li><strong>Studio inside OBS:</strong> choose View → Docks → Custom Browser Docks, name it S.V.E.R and paste <code>https://sver.tv/dock</code>. Add another named Chat with <code>https://sver.tv/your-name/chat?dock=1</code>. Sign in with email inside the dock.</li>
      </ul>
    </section>
  </Guide>;
}
