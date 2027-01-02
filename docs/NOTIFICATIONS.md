# Notifications

Specified October 4, 2026. One notification system serves every module. Its foundation is built in Live streams (Module 3) together with go-live alerts ([LIVE_STREAMS.md](LIVE_STREAMS.md)), which already need the notification table, the top-bar bell, browser push and email. Each later module adds its own types to the catalog below when it's built. This also schedules the "notification work" [PROFILES.md](PROFILES.md) left unscheduled.

The goal is fewer, better notifications. Each one should be something the person would want to know, and they control how it reaches them.

## Where notifications appear

- **The bell** in the top bar ([DESIGN.md](DESIGN.md)) shows an unread count (up to "99+") and opens a panel with the latest 20.
- **The notifications page** (`/notifications`) lists everything from the last 30 days, with filters (All, Channels, Community, Money, Account) and "Mark all as read".
- **Live updates:** while a page is open, new notifications arrive over the live connection the site already keeps for chat and live state. There's no polling and no separate socket.
- **Browser push** uses standard Web Push with server-held VAPID keys and no outside service. Push messages are encrypted to the browser by the Web Push standard itself. On iPhone and iPad, push works only once the site is installed to the home screen (the installable web app in [COMMUNITY.md](COMMUNITY.md)), and the settings page says so.
- **The S.V.E.R app** registers an Expo push token (`POST /api/me/push/expo`). The API sends through Expo's push service, which then uses FCM and APNs. That credential is `EXPO_ACCESS_TOKEN` on the server. It is not Web Push and it does not use the staff VAPID key. The same push switches apply: the go-live push switch, the per-channel follow bell, and the per-type push switch for guilds, co-streams, direct messages and lights. Kinds that are in-site only are not sent to the phone. Nothing is sent to promote paid visibility. Setup for a device is in `apps/mobile/README.md`.
- **Push follows the sign-in** (December 21, 2026, migration 0220). A browser or phone gets push only through the sign-in that turned it on. Signing out, revoking that session, changing the password, any other change that signs out other devices, a password reset, "Sign out everywhere" and an 11th sign-in (which signs out the oldest device) stop it on the devices they sign out, staff alerts included. The phone app registers again at its next signed-in launch; a browser has to turn push on again. A signed-in browser refreshes the tie on each full page load (`PATCH /api/me/push`, which never turns push on). A sign-in that only lapses after 30 days away keeps its alerts until one of the above. A device that hasn't visited since the migration has no recorded sign-in: it keeps its alerts, except that revoking any session or signing out other devices removes it.
- **Email** goes through Resend, using Login's encrypted mail-job queue with idempotency keys.
- **Sending order and speed** (December 27, 2026, migration 0240; `jobs::send_mail`, `alerts::deliver`). Account mail (verification, resets, notices) always goes before go-live and digest emails. Those go up to 100 in one request, at most 1,000 a pass. A group is saved before it is sent and retries under the same idempotency key, so nobody gets it twice. If the provider refuses a group, each email in it is then sent alone. Phone pushes go up to 100 in one request, at most 2,000 a pass, and browser go-live pushes 50 at a time, at most 1,000 a pass. A pass runs about every 30 seconds. Push jobs, staff alerts included, are set aside for five minutes while they are sent, so signing out does not wait for the push service or fail; if the API stops midway, they are sent again. **Daily limit** (December 28, 2026, migration 0242): `MAIL_DAILY_LIMIT` is what the mail plan allows in a UTC day (100 unless set; 0 for no limit). Go-live and digest emails stop once 60% of it is used, and the rest is kept for account email. People no push can reach get theirs first. A group keeps its share while it waits for a retry. An email left over is dropped when it expires; that person's push and in-site alerts still arrive as usual. Raise the setting when the plan changes.

## Settings (`/settings/notifications`)

- **By type:** each type in the catalog has its own in-site, push and email switches, with the defaults shown in the catalog.
- **Required notices:** some notices can't be turned off: account security, money, legal requests, and account standing. They are marked "Required" with the reason.
- **By channel:** the bell next to Follow turns a channel's go-live alerts off without unfollowing (already in Live streams). The same page lists every muted channel so they're easy to undo.
- **Quiet hours:** a time range (in the person's time zone) when push and email wait, then arrive as one summary afterward. In-site notifications still collect.
  - Off by default for adults.
  - On from 10 PM to 8 AM by default for under-18 accounts.
  - Required security notices ignore quiet hours.
  - The time zone is the one the person's browser or phone last reported, or US Eastern until one has. Old zone names some browsers report are saved under the current name, and one the database doesn't know is ignored. The settings page shows it.
- **Email digest:** instead of separate emails, a daily summary at a time the person picks. Required notices always send right away. Off by default; the hour starts at 6 PM.
- **As built** (Joe chose this on December 26, 2026; `alerts/hold.rs`, migration 0234). The choices below are defaults Joe can change:
  - A push that has to wait is recorded once per person in `held_alerts`, and one summary push goes to all their devices: "While you were away: 2 channels are live. New messages in 3 conversations. 1 other notification." It opens `/notifications` and isn't a row in the list. If only one thing waited, that alert arrives as itself.
  - The summary leaves out streams that ended, notices already read, and anything since unfollowed, muted, blocked or turned off. It also leaves out a channel that has since banned the person, or been marked mature when they are under 18; so does the held email. If nothing is left, nothing is sent.
  - The only optional emails held are go-live emails. After quiet hours, one email lists the channels still live. The digest lists every followed channel that went live since the last one, ended or not, and quiet hours don't move it, because the person picked its hour. With nothing to list, no email is sent.
  - Guild leadership notices are required, so they ignore quiet hours and the caps. Report updates keep their own once-a-day email.
  - The website sets the times and the hour. The app has the two on/off switches.
- **Message previews:** whether push and email show the text of a DM. Off by default, so a lock screen shows "New message from *name*" only.

## Rules every notification follows

- **No notification from someone you've blocked**, or from a channel or guild you've muted. System notices (a guild leadership transfer accepted, lapsing, completing or stopping) arrive even when the other side is blocked. Every leadership notice (transfer or staff reassignment) also ignores guild mutes and the guild decisions setting, and is emailed to a verified address whatever the person's email settings. See [GUILDS.md](GUILDS.md).
- **Grouping:** related notifications merge into one ("Ana and 11 others followed you", "6 clips are waiting for approval") instead of stacking up. A group updates in place and becomes unread again when something new joins it.
- **Limits:** a cap on push messages per person per hour and per day. Above the cap, they wait for the next summary. Exact caps live in the private tuning config.
  - As built: `ALERTS_TUNING_FILE` (`push_per_hour`, `push_per_day`; the code holds example values). An alert counts once however many devices it reaches. Alerts over a cap collect for an hour, then go out as one summary once the person is back under both caps.
  - Go-live alerts keep their existing limit: one per channel every 6 hours. Guild go-live alerts share that limit, and a person gets one go-live notice per broadcast even when they follow the channel and several of its guilds.
- **Email is only for things worth an inbox:**
  - Optional emails have a one-click unsubscribe (including the header mail apps use) that turns off that type.
  - Optional emails end with S.V.E.R's postal address, as CAN-SPAM requires of commercial email: SVER LLC's registered DMCA agent address from `/dmca`, unless the server sets `MAIL_POSTAL_ADDRESS`. Change both together if the address moves.
  - Unverified addresses never get mail.
  - Product news is a separate opt-in that is off by default, and under-18 accounts never get it.
- **No sensitive content in push or email:** no report details, strike reasons, payment amounts beyond the person's own, or other people's private information. Those link to the page that shows them after sign-in.
- **Failed push subscriptions are removed.** Bounced or complaining email addresses stop receiving optional email until re-verified.
- **Retention:** in-site notifications are deleted after 30 days. Delivery records (sent, failed, bounced) are kept 30 days for troubleshooting, then deleted.
- **Accessibility:** the unread count is announced to screen readers, and every notification is readable without its icon.

## Catalog

Defaults: **S** in-site, **P** push, **E** email. **Required** means always on for the channels listed.

| Module | Notification | Who gets it | Default |
| --- | --- | --- | --- |
| Login | New sign-in from a new device or place; password, email or 2FA changed; account deletion requested | The account owner | S + E, Required |
| Profiles | New follower (grouped) | Channel owner | S |
| Profiles | New wall post, or a reply to your post | Wall owner, post author | S |
| Profiles | Report outcome | Reporter | S; E opt-in (the existing generic digest) |
| Profiles | Strike or appeal decision | The account | S + E, Required (the existing generic email) |
| Live streams | A followed channel went live | Followers, minus muted channels | S + P; E opt-in |
| Live streams | Incoming raid, or someone is hosting you | Streamer | S, plus a toast in Studio while live |
| Take It Down | Request received, status changes, outcome | Requester (by email; may have no account) | E, Required |
| Take It Down | A request about your content | Uploader | S + E, Required |
| Multistream | A restream destination failed or disconnected | Streamer | S + P, plus a Studio toast |
| Factions | The season is over: who won, your badge if you earned it, and that switching is open ([FACTIONS.md](FACTIONS.md), "Seasons"). One per season, with no setting of its own | Members | S |
| Factions | Weekly checkpoint results; war council vote is open (not built) | Members | S |
| Guilds | New application | Guild leaders and officers | S + P |
| Guilds | Your application was accepted or declined; you were invited | Applicant or invitee | S + P |
| Guilds | A member of a guild you follow went live | Guild followers who don't follow that channel, minus muted guilds | S + P |
| Tournaments | Check-in opened; your match is ready; the start time changed; cancelled; you were removed; captains reported different scores; invited to cast | Captains; managers for a dispute; the invited caster. A guild mute stops only the invitation | S + P |
| Guilds | Leadership offered, accepted, cancelled (including when one side leaves or is removed), lapsed, completed or stopped, or reassigned by staff (can't be muted or turned off) | Leader and the member offered it, except whoever acted; for staff reassignment, the old and new leader and any member whose offer it cancels | S + P + E, Required (E to a verified address) |
| Direct messages | New message (grouped per conversation) | Recipient | S + P |
| MAGNet | You're up next, or you're in the spotlight now | Streamer | S + P, plus a Studio toast |
| Support | New subscriber, gift sub, tribute (grouped) | Streamer | S |
| Support | Receipt; subscription renewing, renewed, failed or ended | Buyer | E, Required (receipts); S for the rest |
| Support | Guardian approval needed for an under-18 purchase or payout account | Guardian (by email) | E, Required |
| Support | Payday sent, Early Pay sent, payout problem, chargeback | Streamer | S + E, Required |
| Support | Creator tier promotion | Streamer | S + E |
| Support | Your gifted month ends in 3 days; keep the subscription ([CHANNEL_ADDITIONS.md](CHANNEL_ADDITIONS.md)) | Gift recipient | S |
| CrowdSync | A prediction you joined was resolved | Participant | S |
| VODs and clips | Clips waiting for approval (grouped) | Streamer and mods | S |
| VODs and clips | Your clip was approved, published or removed | Clipper | S |
| VODs and clips | Highlight storage nearly full | Streamer | S |
| VODs and clips | Copyright claim or counter-notice about your content | Uploader | S + E, Required |
| Beacons | Beacon published, processing failed, or removed | Creator | S |

Not notified: chat mentions (they're highlighted in chat only, per Live streams), new Beacons from followed creators (go-live alerts cover it), and likes or views.

Guild go-live alerts (built December 24, 2026; the choices below are defaults Joe can change):

- Both the go-live switches (In-site, Push) and the "Guild members going live" switch must be on, so someone who turned go-live alerts off isn't alerted this way instead. A guild go-live never sends email.
- Following a channel with its bell turned off also stops guild go-live alerts for that channel.
- A person gets one go-live notice per broadcast, and the 6-hour limit is per channel, shared with channel followers. There is no limit across a guild: ten members going live in a day is ten alerts.
- Muting the guild hides its earlier notices and drops pushes still waiting to go out.
- The notice says why it came: the push reads "From Wolf Pack, a guild you follow.", and the notifications list shows the guild beside the channel.

## Staff alerts

Staff alerts go only to accounts that hold the staff role: a push to each browser where they turned staff push on, and an email to their verified address, which also reaches staff with no push. They aren't on the bell or the notifications page.

| Alert | When | Channels |
| --- | --- | --- |
| New Take It Down request ([TAKE_IT_DOWN.md](TAKE_IT_DOWN.md)) | At once, then hourly after 24 hours | P + E |
| New report about a live stream or a private message | At once | P + E |
| Everything else waiting: other reports, strike and ban appeals, viewer integrity cases | One daily summary at 9:00 AM Eastern | P + E |
| Media that matches removed media, reported by S.V.E.R itself | At once, unless one from the last hour is still undelivered | P |
| Someone goes live ([LIVE_STREAMS.md](LIVE_STREAMS.md), "Staff go-live alerts") | At once | P; E only for a first stream or a return after 30 days |
| New sign-ups, only for an admin who turned them on | At most every 15 minutes | P |
| Plays health ([PLAYS.md](PLAYS.md)) | At once, at most one an hour | E |
| MAGNet can't read a game's players- or squads-left counter any more ([MAGNET.md](MAGNET.md), "When a counter stops being read") | At most once a week for each game | P + E |
| Copyright notices and counter-notices ([VODS_CLIPS.md](VODS_CLIPS.md)) | At once | E |
| DMCA agent renewal, 60 days before it's due ([VODS_CLIPS.md](VODS_CLIPS.md)) | Not built | |

**Reports, appeals and cases (Joe, December 23, 2026: "Urgent now, rest daily"; `staff_push.rs`, migration 0227):**

- Only the first open report someone files on a live stream or a private message alerts. More reports on it while one is open don't; once staff close them, a new report alerts again. S.V.E.R's own match report on the same stream doesn't count as the first, because it only sends a push. Each private message counts by itself, so reporting several from one conversation alerts once for each.
- Staff who are the person reported aren't alerted, because they can't act on it. The daily summary still counts it.
- The alert says only that a live stream or a private message was reported and opens the Reports queue on that kind. No names, note, reason or message text appear in a push or an email; the same goes for the summary.
- It is queued with the report. If it can't be queued, the report is still saved and the summary counts it.
- The summary lists what is open with a count and a link for each kind, urgent reports still open included. With nothing waiting it isn't sent, and something that arrives later that day waits for the next morning. Each day is recorded when its summary is queued (`support_runs`, kind `staff_summary`), so a restart or retry never sends a second one; if S.V.E.R was down at 9:00, it goes out when it's back that day.
- Someone who no longer holds the staff role gets neither. Signing out ends push on that browser, and email still arrives.

**Sign-ups (Joe, December 29, 2026: "let only me know when someone registers an account"; `staff_push::signups`, migration 0245):** off for everyone until an admin turns on "Sign-up alerts" on the staff console's home (`/admin`), and that choice covers only their own account. The push names the new account, or counts them and names the newest three. The first sign-up after a quiet spell arrives within about a minute; others wait until 15 minutes after the last alert and come together. It counts accounts as they are made, before the email is verified. There is no email, because each one would use the daily email limit that verification mail needs.

Except for sign-up alerts, staff alerts can't be turned off while someone holds the staff role.

A browser has one push subscription, so staff push and viewer push share it and are saved separately. Turning off viewer push in settings keeps the browser's subscription while staff push still uses it, and that button shows whether this account saved viewer push for this browser. `/admin/take-it-down` shows how many of the signed-in admin's browsers get staff push, and says plainly when none do. When the push service reports a staff subscription gone (404/410), it is removed and the API logs `staff_push_event=subscription outcome=removed reason=gone`, with no account or endpoint.

## Outage and backup alerts

Joe, January 2, 2027: yes to both, but not as more GitHub email. They post to a private Discord channel through its webhook, because S.V.E.R's own push and email stop when the site is down.

- **Site down:** `.github/workflows/site-check.yml` loads the home page and `/api/ready` from GitHub about every 15 minutes (GitHub can run it late). Three failed tries over about two minutes count as down. It posts once when the site goes down and once when it's back. The run itself never fails, so it sends no email. It needs the `ALERT_WEBHOOK` repository secret; running it by hand with "test" ticked posts a test message.
- **Backup failed:** `sver-rebuild-backup.service` starts `infra/backup/sver-rebuild-backup-failed.service` when the nightly backup fails. It reads `ALERT_WEBHOOK` from a root-only file on the server. Installed on the server January 2, 2027. It doesn't notice a backup that never started, or a failed offsite copy.

## Data

- **notifications:** recipient, type, grouping key, actors (up to a few, plus a count), target, read time, created time.
- **notification preferences:** global and per channel, per type and channel. This already exists in Live streams and gains the per-type columns.
- **push subscriptions:** already in Live streams.
- **deliveries:** one row per push or email attempt, with status, for troubleshooting.

Delivery runs as jobs in the Postgres queue, with a lease and idempotency keys, so a notification is never sent twice. No Redis.

## Legacy notes

Legacy kept notification preferences and a notifications list, but most types were stubs. Wall-post notifications were muted by default and never sent. The rebuild keeps one catalog, so a type exists only once a module actually sends it.

## Done when

**Status:** not all of this is met yet. Items 2, 6, 8 and 9 hold. Item 3 holds in desktop browsers and is pending a real iPhone test: install to the home screen, `PushManager` present, a go-live push arrives, OAuth sign-in returns into the installed app, and the session persists. Item 1 is partly met: opening `/notifications` marks everything read, there are no filters, and only go-live notifications are grouped. Item 4 is partly met: the digest is built, but only go-live email has one-click unsubscribe. Items 5 (quiet hours) and 7 (push caps) are built and covered by `tests/streams/alerts_hold.rs` (December 26, 2026), and not yet observed in production. Settings also has no muted-channels list.

1. The bell, the panel and `/notifications` show live unread counts and grouped notifications, and mark as read across tabs.
2. Each type obeys its settings. Required notices can't be turned off. Per-channel mutes and blocks always suppress.
3. Push works in desktop browsers and in the installed web app on phones, and failed subscriptions are cleaned up.
4. Email respects one-click unsubscribe, verification and the digest setting.
5. Quiet hours hold back push and email and send one summary afterward. Under-18 accounts have quiet hours on by default.
6. DM previews stay hidden unless turned on.
7. Hourly and daily push caps hold under a burst (for example, a raid plus many follows).
8. No notification is ever sent twice after a worker restart.
9. Notifications older than 30 days are deleted.
