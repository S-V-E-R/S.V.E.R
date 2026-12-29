import Link from "next/link";
import { PolicyPage } from "../../components/SitePage";
import { publicMeta } from "../../lib/seo";

export const metadata = publicMeta("Privacy Policy | S.V.E.R", "What information S.V.E.R collects, how it is used, and how to manage your data.", "/privacy");

export default function PrivacyPage() {
  return <PolicyPage path="/privacy" title="Privacy Policy" intro="What we collect, why we need it, and the choices you have." summary={[
    "We use account, activity and technical information to operate and secure S.V.E.R.",
    "Your published channel details, follows and public posts can be seen by others.",
    "We do not sell personal information or use it to train AI; service providers help us run the Platform.",
    "Manage your information in settings or contact us about a privacy request.",
  ]} sections={[
    { title: "Information we collect", content: <>
      <p>S.V.E.R collects information you provide when you create an account, use the Platform or contact us:</p>
      <ul>
        <li><strong>Account information:</strong> email, username, date of birth, password hash, verification status, linked sign-in accounts, account security settings and when you last used your account. Passwords are stored as hashes, not readable passwords.</li>
        <li><strong>Share links:</strong> a link someone shares can include their public username (<span className="muted">?ref=</span>). If you enlist from that link, we store that username on your account so we can see which links lead to new accounts. It is not sold, it is not shown on your page, and it does not change who gets seen.</li>
        <li><strong>Channel information:</strong> display name, bio, images, links, follows, Wall posts, fan art, schedule and other details you choose to publish.</li>
        <li><strong>Streaming and chat:</strong> stream titles and categories, broadcast sessions, playback activity needed to count viewers, and chat messages.</li>
        <li><strong>Viewer counting:</strong> while you watch a live stream, your player tells us every few seconds that it is still playing and whether the page is visible. To keep automated traffic out of viewer counts, we keep only scrambled forms of your IP address and network, re-scrambled every 30 days so they can&apos;t be reversed or linked over time. We never store or show your actual IP address, and streamers never see who was or wasn&apos;t counted. These session records are deleted 30 days after the stream ends.</li>
        <li><strong>Viewer analytics:</strong> with each visit to a stream we record a coarse device type (computer, phone, tablet or app) and your country, looked up from your IP address, which is not stored. For signed-in viewers we also use your age bracket, worked out from your date of birth. We use these only to show streamers totals: they never see who watched, and groups of fewer than 10 viewers are combined. Visits are kept 90 days and used only for these totals, for platform-wide totals such as those on <Link href="/open-data">Open data</Link>, and for your own recaps.</li>
        <li><strong>Recaps:</strong> if you have an account, we add up each month what you watched (hours, channels, categories and times of day), what you did on S.V.E.R and, if you stream, how your channel did. This makes your monthly and yearly recaps, which only you can see. We keep these totals until you delete your account or turn recaps off on the <Link href="/recap">Recaps</Link> page, which deletes them.</li>
        <li><strong>Automatic clips:</strong> while you stream with clip suggestions on, we note moments that might make a good clip, such as loud sound, a busy chat or a win, and delete each note after 30 days. With reaction clips, the OBS dock or S.V.E.R Desktop measures how loud your microphone and your other stream sounds are on your own computer. It tells us only that it can hear you, when you react, and how far above usual your voice and those sounds were. We keep the time of its last message with your recording. It never sends us the microphone&apos;s sound.</li>
        <li><strong>Tournaments:</strong> if you sign up for a guild&apos;s tournament, your team, matches and results are public. Your in-game name is shown only to that tournament&apos;s players and the guild&apos;s leader and officers.</li>
        <li><strong>Safety and support:</strong> reports, reported-content snapshots, moderation actions, appeals and messages you send us.</li>
        <li><strong>Notification time zone:</strong> if you turn on push alerts or save your notification settings, we keep the time zone your browser or phone last reported (such as America/New_York). We use it only to time your quiet hours and daily email.</li>
        <li><strong>Technical information:</strong> IP addresses, browser and device information, session records and service logs used for operation, security and troubleshooting.</li>
      </ul>
      <p>When you sign in with Google, Twitch, Discord or Kick, we receive a provider account identifier and the email and profile information returned for the requested sign-in permissions. We use this to identify your account and complete sign-in or linking. We do not receive your password for that provider.</p>
      <p>If you stream and choose <strong>Linked chat</strong>, you link your account on Twitch, YouTube or Kick with permission to read your channel&apos;s chat and post as you. We keep that access encrypted, use it only while you&apos;re live and when you reply, and delete it when you unlink or your account is erased. Chat from those platforms is shown in your S.V.E.R chat; for each message we store the platform, the sender&apos;s ID, name and role there, and the text, for 7 days. Like the rest of your public chat, anyone can read it, including apps that connect to S.V.E.R. Linking YouTube uses the YouTube API Services: by linking it you agree to the <a href="https://www.youtube.com/t/terms" target="_blank" rel="noopener noreferrer">YouTube Terms of Service</a>, and Google handles data under the <a href="https://policies.google.com/privacy" target="_blank" rel="noopener noreferrer">Google Privacy Policy</a>. We use YouTube access only to find your live broadcast, read its chat (including the messages YouTube deletes and the people it bans, so they&apos;re hidden here too) and post your replies; besides those chat messages, we keep only your channel&apos;s ID and handle while it&apos;s linked, which we check with YouTube every week, and the ID and name of anyone you mute from that chat. Our use of information received from Google APIs adheres to the <a href="https://developers.google.com/terms/api-services-user-data-policy" target="_blank" rel="noopener noreferrer">Google API Services User Data Policy</a>. You can remove our access by unlinking in Creator Studio or in your <a href="https://myaccount.google.com/permissions" target="_blank" rel="noopener noreferrer">Google Account permissions</a>; if you remove it there, we notice within about a week and delete what we kept of your link a week after that. <strong>Direct messages</strong> are stored encrypted and deleted 12 months after they&apos;re sent, or sooner if either person&apos;s account is erased. They aren&apos;t end-to-end encrypted: if you report a message, S.V.E.R keeps a sealed copy of it and up to 20 messages before it for the report, and only staff reviewing that report can open it, with every access logged. If you choose <strong>Restream</strong>, we store the stream keys you give us, encrypted, and send your stream to those platforms while you&apos;re live. <strong>GIFs in chat</strong> come from KLIPY: when you open the GIF search, your browser sends your search words and a random-looking ID derived from your account (never your name or email) straight to KLIPY, and GIFs load from KLIPY&apos;s servers. A GIF you send is stored as a link to KLIPY&apos;s copy, like any chat message. If you link your Discord account and join a Discord server where a streamer added the <strong>S.V.E.R Discord bot</strong>, the bot gives you that server&apos;s roles for your subscription to that streamer, your faction and your guild, using only your Discord user ID; it takes them back when they no longer apply or when you unlink Discord. If you add the bot yourself in Creator Studio, we keep the ID of the Discord account you add it with, to check that you still manage that server, and delete it when you remove the bot.</p>
      <p>Information transferred from an earlier S.V.E.R account may be retained to preserve that account and its profile, linked accounts and relationships.</p>
    </> },
    { title: "How we use information", content: <>
      <ul>
        <li>Create and secure accounts, verify age eligibility, authenticate sign-ins and recover access.</li>
        <li>Provide channel pages, following, streaming, chat and other features you use.</li>
        <li>Send verification, recovery, security and requested report-update emails.</li>
        <li>Prevent spam, abuse and unauthorized access; investigate reports and enforce our <Link href="/guidelines">Community Guidelines</Link>.</li>
        <li>Diagnose problems, maintain the service and respond to legal obligations and requests.</li>
      </ul>
      <p>We do not use your information, streams, videos, chat or other content to train artificial intelligence or machine-learning models, and we do not sell or license any of it to anyone for that purpose. Public pages can be seen by anyone, including automated services we don&apos;t control.</p>
    </> },
    { title: "Public information and sharing", content: <>
      <p>Your channel, username, display name, published profile details, public posts, and follower and following lists are visible to other people. Public chat can be read without an account. Do not publish information you want to keep private. Your email, date of birth and account security details are not part of your public profile.</p>
      <p>We do not sell your personal information or use third-party advertising cookies. We share information with service providers as needed to run S.V.E.R, and may disclose information when legally required or necessary to protect people, enforce our terms or address abuse.</p>
      <p>Providers include OVH for hosting, Cloudflare for network protection, Turnstile bot checks, file storage and visitor statistics, Bunny CDN for delivering live video, Stripe for card payments and creator payouts, Resend for email, and Google, Twitch, Discord and Kick when you choose their sign-in options. Fonts are served directly by S.V.E.R. These providers process connection information and other data needed to deliver their services under their own privacy policies.</p>
      <p><strong>Payments:</strong> when you buy something with a card or set up payouts, you enter your card, bank, identity and tax details with Stripe. We never receive your full card or bank account number. Stripe sends us payment records, which can include your name, email, billing address and the last digits of your card or bank account. We give Stripe your S.V.E.R account ID, what you&apos;re buying, your email for some receipts and, if you subscribe to a creator while watching them live, which stream you&apos;re watching. For payouts, we also give it your channel link and whether a parent or guardian owns the payout account. We keep a record of your purchases, refunds, earnings and payouts. Valor bought in our app is paid for through the App Store or Google Play, which handle your payment details.</p>
      <p><strong>Visitor statistics:</strong> Cloudflare Web Analytics runs a small script on our pages that measures visits and how fast pages load. Cloudflare says it uses no cookies or browser storage and doesn&apos;t fingerprint visitors.</p>
      <p>If you open external links or choose to load an embedded profile song, that third-party service receives your connection information and handles it under its own policy.</p>
    </> },
    { title: "Cookies and browser storage", content: <>
      <p>We use cookies to maintain sign-in sessions and protect authentication flows, including provider sign-in and two-factor checks. Session cookies last up to 30 days and renew with activity. You can revoke sessions in <Link href="/account">Account security</Link>.</p>
      <p>Browser storage may remember playback or song preferences and an anonymous playback identifier used to count active viewers. If you turn on reaction clips in the OBS dock, your OBS password and the microphone you chose stay in that browser until you turn it off or sign out there, and are never sent to us. Blocking cookies or storage can prevent sign-in or affect those features. Turnstile and embedded services may use their own storage for security or their requested functionality.</p>
    </> },
    { title: "Retention and deletion", content: <>
      <p><Link href="/take-it-down">Take It Down requests</Link> store the requester’s name, email, authority, signature and date, content locations, review actions, outcome and notices for three years. Access is limited to authorized staff. Requester contact details are not disclosed to the uploader. Evidence subject to a legal preservation duty is retained as required.</p>
      <p>We retain account information while your account is active. Account deletion has a 14-day grace period; you can cancel it by signing in during that time. After the grace period, the account erasure process removes account data and handles associated content.</p>
      <p>Ordinary chat messages expire after seven days. Reports may preserve a separate copy of reported text or media for review; report snapshots are scheduled for removal 90 days after resolution. Some moderation audit records remain to document actions taken.</p>
      <p>Deletion from the active service does not immediately erase backup copies. Backups expire through their retention cycle. Information needed for legal obligations, security investigations or preservation of an earlier account may require separate review. Contact us if you need help with such a record.</p>
    </> },
    { title: "Our Discord server", content: <>
      <p>In the S.V.E.R Discord server, our bot keeps these under your Discord user ID, whether or not you have a S.V.E.R account:</p>
      <ul>
        <li><strong>Activity:</strong> when you joined, your XP, rank, faction, points, quests and achievements, and totals such as messages sent and minutes in voice. While you&apos;re in a voice channel, which one.</li>
        <li><strong>What you give it:</strong> your birthday and time zone, streamer profile, linked channels, schedule, World of Warcraft character and runs, reminders and mentoring, and your part in events, polls, giveaways and collabs.</li>
        <li><strong>Messages:</strong> a copy of each message for 1 day, or for 30 days if it&apos;s deleted, so staff can act on abuse. If you edit or delete it, or the bot removes it, its text also goes in the staff log below. Signs of spam or abuse, and which messages were support questions, are kept 30 days.</li>
        <li><strong>Tickets:</strong> the messages for 30 days after the ticket closes. A record of the ticket and a transcript in a private staff channel stay after that.</li>
        <li><strong>Moderation records:</strong> warnings, mutes, kicks, bans, open restrictions and staff notes, with no set end date.</li>
        <li><strong>Staff log:</strong> a private channel only staff can see. With your user ID, the bot posts the text of messages you edit or delete and of posts it removes, when you join or leave, when a ticket opens or closes, and moderation actions and alerts. These posts have no set end date.</li>
      </ul>
      <p>In other streamers&apos; servers that use our bot, it keeps which roles it gave you. If you add it to a server, it keeps that you did. A World of Warcraft run you submit also goes to Chromely&apos;s leaderboard, without your Discord ID. Deleting your account here doesn&apos;t remove it there.</p>
      <p>If your Discord account is linked when your S.V.E.R account is erased, we delete what the bot keeps about you, including your tickets and their transcripts. It can&apos;t be brought back: if you return, you start at zero XP. These stay:</p>
      <ul>
        <li>Moderation records and the staff log, with the message text copied there.</li>
        <li>Events, polls and giveaways you started, for the people in them, without your ID.</li>
        <li>What you did as staff, and that you added the bot to a server another channel uses.</li>
      </ul>
      <p>Other posts in the server&apos;s channels stay on Discord, including the bot&apos;s posts that name you, such as welcomes, rank-ups, achievements and birthdays. You can delete your own; the staff log keeps the text of one you delete.</p>
      <p>Not linked, or no S.V.E.R account? Email <a href="mailto:privacy@sver.tv">privacy@sver.tv</a> with your Discord user ID and we&apos;ll delete the same things once you&apos;ve shown the account is yours.</p>
    </> },
    { title: "Your choices and requests", content: <>
      <p>You can update your public information in <Link href="/settings/profile">Profile settings</Link>. In <Link href="/account">Account security</Link>, you can manage connected providers, revoke sessions and request deletion. You must keep at least one usable sign-in method when unlinking a provider.</p>
      <p>For a copy of your personal information, corrections, deletion or other privacy requests, email <a href="mailto:privacy@sver.tv">privacy@sver.tv</a>. You do not need to sign in to contact us. We may ask for information needed to verify ownership before disclosing or changing private data. Your rights and any exceptions depend on the law that applies to you.</p>
    </> },
    { title: "Security and children", content: <>
      <p>We use HTTPS, password hashing, session controls and two-factor authentication to protect accounts. No service can guarantee complete security. Keep credentials private and contact <a href="mailto:support@sver.tv">support@sver.tv</a> if you suspect account misuse.</p>
      <p>S.V.E.R is not intended for children under 13. We do not knowingly collect account information from children under 13. If you believe a child has provided personal information, email <a href="mailto:privacy@sver.tv">privacy@sver.tv</a>.</p>
    </> },
    { title: "International use, changes and contact", content: <>
      <p>S.V.E.R operates from the United States and uses service providers that may process data in other countries. Data protection laws may differ from those where you live.</p>
      <p>We will post updates here and notify you of significant changes on the Platform or by email. For questions, contact <a href="mailto:privacy@sver.tv">privacy@sver.tv</a> or visit <Link href="/contact">Contact</Link>.</p>
    </> },
  ]} />;
}
