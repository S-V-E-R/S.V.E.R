# Admin tools

Specified October 4, 2026. This is the map of the staff console at `/admin`. Most of its pages are specified in the module that needs them. This doc lists them all in one place, sets the rules every page follows, and specifies the pieces no module owned: the home dashboard, staff roles beyond `admin`, emergency switches, the job queue, the audit log viewer and the site banner.

## Rules for every admin page

These carry over from [PROFILES.md](PROFILES.md), "Staff roles and the review queue":

- **Access:** a staff role and MFA are needed to see anything. Everyone else gets 404, for pages and the API alike.
- **Step-up:** changes need an MFA-verified session inside the staff window: unlocked for 15 minutes after a sign-in, password confirmation or authenticator/recovery-code confirmation; each staff action extends it by 15 more, up to 8 hours from the confirmation. Confirming with a code unlocks staff tools only, never account-security changes, which keep their own 5-minute rule (Joe, October 4, 2026; migration 0018). A lapsed window shows one prompt on any admin page and the refused change then finishes on its own.
- **Roles are granted only from the server**, with `sver-admin role grant|revoke`, never through the web. Channel roles (owner, channel moderator) never grant `/admin`.
- **Every change** needs a short note and writes a `moderation_actions` row in the same transaction. Logs carry fixed fields only, with no names, content or notes.
- **Least exposure:**
  - Staff see what the case needs and no more.
  - Emails and payment details show only on pages whose role allows them.
  - Raw IP addresses aren't stored anywhere, so they never show.
  - DMs are readable only through a report naming that conversation ([COMMUNITY.md](COMMUNITY.md)).
- **Tuning values stay out of the web.** Thresholds, weights and caps live in the private tuning config on the server and change through a deploy, not from a page, so a stolen staff session can't quietly change how the platform works.
- **Script policy** (December 21, 2026; `apps/web/proxy.ts`): `/admin` pages run only scripts that carry the response's one-time nonce and what those load, so an injected script or inline handler is blocked. Every other page sends the same policy as `Content-Security-Policy-Report-Only`: browsers log what it would block in their console and block nothing. The policy belongs to the page that was loaded, so opening `/admin` from a link on another page keeps that page's report-only policy until a reload. Before enforcing it everywhere: check that nothing Cloudflare adds to pages is blocked, and run live playback, Turnstile and sign-up under it.
- **Nobody acts on their own account**, and moderators and support staff can't act on another staff account. Only an admin can act on staff, and only an admin can act on another admin.
- **Decisions in your own favor:** dismissing a Take It Down request about your own content, rejecting a copyright notice about it, accepting your own counter-notice or restoring your content after one, releasing a username to yourself, approving a charity link you use, verifying your own Good Works amount and returning your own hidden Beacon each need another admin with 2FA. When no other admin can act, you may decide it yourself and the audit row is flagged `self_review`, so a legal deadline is never missed. Removing or hiding your own content is always allowed.
- **The last admin can't be removed:** the role command refuses to revoke the last remaining admin.
- **Self-review:** when the only staff member available made the original decision, they may decide its appeal with a required note, flagged `self_review` (already in Profiles).

## Staff roles

The single `admin` role grows into four roles, so moderators and support staff can be added later without handing out everything. Until anyone besides Joe has access, Joe holds `admin` and nothing else is needed.

| Area | admin | moderator | support | finance |
| --- | --- | --- | --- | --- |
| Reports, appeals, strikes, bans, user standing | Yes | Yes | View | No |
| Take It Down queue | Yes | Yes | No | No |
| Child safety (matches and NCMEC reports) | Yes | No | No | No |
| Copyright notices and counter-notices | Yes | Yes | No | No |
| Viewbot integrity cases | Yes | Yes | No | View |
| Categories, genres, setup parts, emotes | Yes | Yes | No | No |
| MAGNet controls and staff spotlights | Yes | Yes, including emergency stop | No | No |
| Account lookup (email, sign-in methods, MFA status) | Yes | No | Yes | No |
| Account recovery (lost MFA) | Yes | No | Yes, approved by a second staff member when one exists | No |
| Payments, payouts, refunds, chargebacks, guardian approvals | Yes | No | View | Yes |
| Valor ledger adjustments | Yes | No | No | Yes, approved by a second staff member when one exists |
| Emergency switches, site banner | Yes | Emergency switches only | No | No |
| Jobs, system health | Yes | View | View | View |
| Audit log | Yes | Own actions | Own actions | Own actions |

A person can hold more than one role. Every role needs MFA.

## Home (`/admin`)

One page answering "what needs me right now?":

- **Deadlines first:** open Take It Down requests with their 48-hour countdowns. Anything under 12 hours is shown in red.
- **Queue counts:** reports, appeals, integrity cases, copyright notices, guardian approvals, failed payouts and failed jobs, each linking to its queue.
- **Live now:** number of live streams, viewers by delivery path, active restreams and the Plays health status.
- **System:**
  - job queue backlog and its oldest job
  - email bounces in the last day
  - storage used by VODs, Highlights, clips and Beacons
  - the deployed version
- **Reminders:** the DMCA agent renewal ([VODS_CLIPS.md](VODS_CLIPS.md)) and any other dated legal task, 60 days ahead. *Not built.*

The page only reads. Every action happens on its own page.

## Pages by area

**Safety**

- **Reports and Appeals** (`/admin/reports`, `/admin/appeals`), **Users** (`/admin/users/{username}`) and **Bans**: already built in Profiles, then extended with the report targets each module adds:
  - live streams, chat messages and emotes
  - VODs, Highlights and clips
  - Beacons
  - guilds
  - DMs. A report shows "Read the reported messages" instead of the message: it opens the saved excerpt (who, when and the text), and each opening is logged (December 23, 2026; [COMMUNITY.md](COMMUNITY.md))
  - every other kind people can report; the queue's type filter lists them all

  Staff hear at once about a reported live stream or private message, and once a day about everything else waiting ([NOTIFICATIONS.md](NOTIFICATIONS.md), "Staff alerts").
- **Users page additions** (legacy had these without notes or notice):
  - End all sessions: support and admin only, needs a reason, and the user is told.
  - Resend a verification email.
  - Username reset for impersonation, as specified in Live streams.
  - Restore content: when an appeal is overturned, or a removal was a mistake.
  - Staff never set someone's email as verified, and never set a password.
- **Take It Down** (`/admin/take-it-down`): the request queue, countdowns, removal and copy-matching tools, and the 3-year records ([TAKE_IT_DOWN.md](TAKE_IT_DOWN.md)).
- **Child safety** (`/admin/child-safety`, admin only; planned, not built). There is no in-app hash matching, case page or NCMEC filing flow yet. Today's process:
  - **Matches:** a hash-matching scan of images served from the media domain is switched on at the CDN level. On a match it blocks the URL and emails staff.
  - **Removal:** staff remove and quarantine the image with the Take It Down staff tools, which also block exact copies.
  - **Media stays hidden:** staff work from the match details, not the media, unless viewing is unavoidable to confirm a report.
  - **NCMEC reports:** staff file the CyberTipline report by hand. A Take It Down request that involves a minor cannot close until staff record a reference.
- **Copyright** (`/admin/copyright`): notices, counter-notices, the waiting period before restoring content, and repeat-infringer counts ([VODS_CLIPS.md](VODS_CLIPS.md)).

**Integrity**

- **Viewbot cases** (`/admin/integrity`): flagged broadcasts with their count history and signals, and actions that can be appealed ([LIVE_STREAMS.md](LIVE_STREAMS.md)). Staff can pause a streamer's tier promotion on an open or actioned case and lift the pause later, each with a note and audited; an open case alone doesn't hold promotion ([SUPPORT.md](SUPPORT.md)). Staff can hold a streamer's payouts on an open or actioned case and lift the hold later, each with a note and audited; while held, payday and Early Pay skip them, and MAGNet doesn't feature them ([MAGNET.md](MAGNET.md)).

**Content**

- **Categories and genres** (`/admin/categories`): add, rename and merge categories, and assign each to a genre. A category can't move to another genre mid-season ([FACTIONS.md](FACTIONS.md)).
- **Setup parts** (`/admin/parts`): already built.
- **Media review** (`/admin/media`): one queue for uploads that need a look before or after they go public:
  - custom emotes
  - guild emblems ([GUILDS.md](GUILDS.md))
  - CrowdSync effect uploads ([CROWDSYNC.md](CROWDSYNC.md))
- **CrowdSync catalog** (`/admin/catalog`): new catalog listings and changes waiting for review, then everything public ([CROWDSYNC.md](CROWDSYNC.md), "Catalog"). Approve, reject with a reason the developer sees, or remove a listing; an approved listing stays public as it was while a change waits. Each action is in the audit log, and the number waiting is on the home page.
- **Guilds** (`/admin/guilds`): requests to verify a guild as a real organization, plus rename, reset or disband for guilds that break the rules, and reassign a guild's leader to a member who can lead (also brings back any archived guild; audited with the previous leader; another admin with 2FA must do it if you name yourself; with none, it's audited as a self-review) ([GUILDS.md](GUILDS.md)).
- **Plays** (`/admin/plays`; not built): start, stop and pause, the game library and rotation, and the health alerts ([PLAYS.md](PLAYS.md)). Legacy's Plays admin routes always failed their sign-in check, so this is rebuilt rather than ported.
- **MAGNet** (`/admin/magnet`): Hype channels on and off, force a stream on and release it, emergency stop, staff spotlights, and the 7-day decision log ([MAGNET.md](MAGNET.md)).
- **Factions** (`/admin/factions`):
  - The checkpoint and season timeline, read-only.
  - If a checkpoint job failed, staff can re-run it, and it runs exactly once.
  - The log of faction switches.
  - Staff can't change scores or territory by hand.

**Money** (`/admin/money`)

- **Read-only views** of payments, subscriptions, tributes, payouts and Early Pay, refunds and chargebacks, negative balances, and accounts waiting for guardian approval ([SUPPORT.md](SUPPORT.md)). Stripe stays the source of truth for card and bank details, which never show here.
- **Good Works badges:** review the amount a streamer reports raising for charity, with its proof, and award or decline the badge ([SUPPORT.md](SUPPORT.md)).
- **Tax forms:** Stripe holds streamers' tax information. Stripe doesn't file 1099s for S.V.E.R's Express accounts; filing any that are required is S.V.E.R's responsibility (SUPPORT.md, "Taxes"). This page shows only whether each streamer has finished Stripe setup, which doesn't prove a full tax ID is on file; the Stripe dashboard shows that. S.V.E.R doesn't collect W-9s itself.
- **Refunds** go through Stripe from this page and post reversing ledger entries.
- **Valor adjustments** are double-entry ledger rows with a reason. Any adjustment above a cap (in the private tuning config) needs a second staff member's approval once there's more than one person who can approve. Legacy allowed one admin to grant any amount. They are never edits to a balance.

*Money as built (October 10, 2026; `money.rs`):* `/admin/money` shows the latest 50 payments, subscription invoices, tributes, payouts and Early Pay, refunds and chargebacks; active subscription counts; negative Valor and earnings balances by username; payout accounts with Stripe-setup and guardian status. "Refund" sends a full refund to Stripe for a payment S.V.E.R took (the `charge.refunded` webhook posts the reversal). "Adjust Valor" posts a balanced `valor_adjustment` against `valor:adjustments` (up to 100,000 either way, never on the staff member's own account). Every action has a note and an audit row. The second approval above a private cap waits until someone besides Joe can approve.

**Operations**

- **Emergency switches** (`/admin/switches`): instant on and off for the risky features, to use during an incident.
  - The switches: sign-ups, going live, the 480p option, restreaming, Linked chat (per platform), clipping, Beacon uploads, DMs, purchases and payouts.
  - Turning one off shows a short message where the feature would be. It doesn't break pages.
  - Every flip is audited, and it can't reach any setting other than on and off.
  - *As built (October 10, 2026; `switches.rs`, migration 0077):* `/admin/switches` holds the switches and the banner. Sign-ups (every new account, email or OAuth), going live (the publish hook; running broadcasts continue), restreaming (relays stop within a pass), Linked chat per platform (outside messages dropped, replies refused), clipping (viewer clips), Beacon uploads, DMs (sending), purchases (Valor packs, subscriptions, upgrades, gifts) and payouts (Early Pay refused; payday waits until they're back on). A refusal reads "Paused right now: {feature}. Please try again soon." `GET /api/site` lists paused features and the banner for every page.
- **Site banner** (on `/admin/switches`): one dismissible message across the top of every page for maintenance or incidents, with an optional end time.
- **Jobs** (`/admin/jobs`): failed and stuck jobs from the Postgres queue (media, notifications, payouts, checkpoints), with their error and a retry button. A job retried by hand still runs exactly once.
  - *Jobs as built (October 10, 2026; `staff_console.rs`):* video, Beacon, push, email, staff push, board webhook and event webhook queues show waiting, stuck (tried, failed and overdue by 10 minutes) and gave-up counts, with up to 50 stuck jobs each and "Retry now" (a note; the job becomes due and its worker runs it once). Faction checkpoints and failed payouts are counted but retried elsewhere (`/admin/factions`) or not by hand. A retry that the worker would skip is refused with the reason instead: expired email, a webhook that was turned off, a Discord or Bluesky post for a stream that ended. Email that gave up after 10 attempts is wound back one attempt, so it gets one more send.
  - *Stalled recordings (October 11, 2026):* a read-only row counting live broadcasts whose recording or clipping window got no new segment for two minutes (storage outage, stuck spool). It adds to the home dashboard's stuck total; live clips and MAGNet spotlights already refuse a recording stalled for a minute.
- **Audit log** (`/admin/audit`): `moderation_actions`, searchable by staff member, action, target and date. It is read-only, and nobody can edit or delete rows, admins included.

*Home and audit log as built (October 10, 2026):* `/admin` shows Take It Down open requests, any past the 48-hour deadline (as an alert) and the next deadline, open reports, appeals, copyright and integrity cases, emotes awaiting review, stuck jobs, live broadcasts and switched-off features, and has each admin's own switch for sign-up alerts ([NOTIFICATIONS.md](NOTIFICATIONS.md), "Staff alerts"). `/admin/audit` searches by staff member, action, target and date, newest first, read-only.

## Raven's Eye (built October 10, 2026; `ravens_eye.rs`, migration 0083)

Joe's direction: staff platform analytics, not legacy's trust-and-safety console (its device fingerprints and IP bans break the rule that no admin page shows a raw IP; reports, strikes, appeals and the audit log already replace the rest). `/admin/ravens-eye` (staff) shows sign-ups, signed-in viewers, watch hours and peak viewers (real Counted and Trusted sessions from the integrity snapshots), streamers live, broadcast hours, chat messages and follows over 7, 30 or 90 days, each with a trend line; money moved by ledger kind; top channels by watch hours; top categories by broadcast hours (the recording's category, else the channel's current one); and faction joins. **Streams by category** (migration 0146): triggers record which category each broadcast was in and when (`broadcast_categories`, so a mid-stream switch splits the hours and a later change doesn't rewrite history; earlier broadcasts were filled from the recording's category, else the channel's); for the chosen range the page shows, per category and genre, hours streamed, distinct streamers, broadcasts, watch hours and peak viewers, SVER Plays left out unless ticked, plus ready-made lines ("40 hours of Minecraft have been streamed on S.V.E.R this week! sver.tv") with Copy and Post on X, which opens X with the text for staff to post. Each finished UTC day is computed once and stored (`ravens_eye_days`, filled back 90 days on the first run), because chat expires after 7 days; today is computed live. No IP, device or personal data. ClickHouse waits until event volume needs it.

Viewer analytics for the whole platform (November 3, 2026; [ANALYTICS.md](ANALYTICS.md)) sit at the bottom of Raven's Eye: sources, discovery lift, click-through, visit lengths, referring sites and the top channels, from `GET /api/admin/analytics`.

## Not carried over from legacy

| Legacy | Rebuild |
| --- | --- |
| IP and device bans, shared-IP lookups | Raw IPs aren't stored. Ban evasion shows up through viewer-integrity signals and account bans, and staff never see an IP address. |
| Shadowbans (never actually enforced) | Dropped. Every penalty is visible to the person and can be appealed. |
| Two separate role systems; a moderator could ban an admin | One role table, with the staff safeguards above. |
| Role changes from the web with no reason or last-admin guard | Command line only, with the last-admin guard and an audit row. |
| Separate audit tables for each feature, and many actions not logged | One audit log for every staff action. |
| Read-only feature-flag page driven by environment variables | Emergency switches that act instantly. |
| Force-verify email, and disable 2FA with no reason | Resend verification only. 2FA recovery goes through the audited recovery process. |
| Analytics and top-creator dashboards | Raven's Eye in Phase 2. The home page shows only what's needed to run things. |
| Creator applications, partnerships, mentorship | Dropped: anyone verified with 2FA can stream, and mentorship isn't returning. |
| OAuth key rotation page | Done from the server command line, never the web. |
| Plays admin routes that always failed their sign-in check | Rebuilt on the new rules. |

## Pages specified elsewhere

| Page | What it is | Spec |
| --- | --- | --- |
| `/admin/streams` | Live streams and staff stop | [LIVE_STREAMS.md](LIVE_STREAMS.md), "Staff operations" |
| `/admin/shine` | Good Works and charity links | [SUPPORT.md](SUPPORT.md), "Shine" |
| `/admin/usernames` | Username claims | [PROFILES.md](PROFILES.md), "Claiming an inactive username" |
| `/admin/discord` | Discord bot setup | [DISCORD_BOT.md](DISCORD_BOT.md) |
| `/admin/wall` | The Wall's tiles, refunds and prices | [WALL.md](WALL.md) |
| `/admin/supporters` | Supporters and Founders | [SUPPORTERS.md](SUPPORTERS.md) |
| `/admin/ads/network` | Ad review, rate card and inventory | [ADVERTISERS.md](ADVERTISERS.md) |
| `/admin/ads` | Test ad breaks | [ADS.md](ADS.md) |

## When each piece is built

- **Pages tied to a module** arrive with it. For example, Take It Down comes first in Live streams, Money comes with Support, and Factions comes with Factions.
- **Live streams** also adds the home dashboard, emergency switches, the site banner, the jobs page and the audit log viewer, because it's the first module that has to run live.
- **The new roles** (moderator, support, finance) come just before anyone besides Joe gets staff access. Until then, `admin` covers everything.

## Done when

1. Non-staff get 404 everywhere under `/admin` and its API, including a signed-in user who guesses a URL.
2. Each role sees exactly what the table above allows. A moderator gets 404 on Money, for example.
3. Every change needs step-up and a note, and writes an audit row. The audit log can't be edited by anyone.
4. Emergency switches turn a feature off in seconds with a clear message to users, and back on, with no deploy.
5. The home page shows Take It Down deadlines and queue counts accurately.
6. A failed job can be retried from the jobs page and still runs only once.
7. Nobody can act on their own account, moderators get refused on staff accounts, and the role command refuses to remove the last admin.
8. No admin page shows a raw IP address, a full card or bank number, or a DM outside a report.
