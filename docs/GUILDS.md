# Guilds

Decided by Joe on October 3, 2026. Builds as its own step right after Module 4 (Factions). Guilds were dropped from the first plan because factions already give everyone a side; they're back because they do something factions can't: let streamers from **different factions** form a team.

A guild is a group of streamers: a stream team, a creator collective, or a real org (an esports team or community that streams together). Viewers follow a guild to see all its members' streams in one place.

Brand sponsorships and deals are a separate, later feature (Phase 4, with ads), not part of guilds.

Implemented October 5, 2026. Joe explicitly included co-streaming in this step: the squad-view and shared-chat behavior in [Support](SUPPORT.md) moves forward with Guilds. Payment collection and revenue settlement remain with Support; there are no payment controls before that module exists.

## Who can do what

- **Create a guild:** a verified account with authenticator 2FA, 18 or older, that has streamed on S.V.E.R at least once. A person can lead (own) one guild. (18+ decided by Joe, December 2, 2026; leaders already under 18 keep their guild but can't receive leadership again until they turn 18.)
- **Members:** streamers, from any faction. A streamer can be in up to **3 guilds** and picks one to show as their chat badge.
- **Viewers:** follow a guild. Following a guild shows its live members in the viewer's Following list and sidebar.
- **Roles inside a guild:** Leader (one; can offer leadership to a member), Officers (chosen by the leader, who must have signed in within the last 5 minutes; nobody is notified when officers are appointed or removed, but it's in the guild log; staff actions show there as "Staff", never the staff member's name), Members.

## Leadership transfer

- The leader offers leadership to a member from the members list, confirming with a recent sign-in and an authenticator or recovery code. The member must have been in the guild for 30 days, have an account at least 30 days old and not lead another guild; only these reasons refuse an offer.
- The member accepts the same way, and must then be able to lead (verified, in good standing, authenticator 2FA, 18 or older). If they can't, only they see why (an account with no date of birth on file is told so), so an offer never tells the leader a member's age. The transfer then completes 7 days later if the leader hasn't changed and the member still qualifies; the old leader becomes an officer. If the member doesn't qualify at that moment for a reason that can pass (a restriction, a 2FA or email reset, a pending deletion, leading another guild), the worker keeps checking for up to 7 more days and completes it as soon as every check passes; after that, or at once if the leader changed, the guild is no longer active or the member left, the transfer stops and the leader has to offer again (Joe, December 4, 2026). The "stopped" notice gives no reason, but since age was already checked at acceptance it does hint to the leader that the member lost 2FA, verification or their good standing, or now leads another guild (accepted by Joe, December 4, 2026). An offer nobody accepts lapses after 7 days. One transfer per guild at a time.
- Either side can cancel until it completes, with one click and no re-confirmation, so a leader whose account was misused can stop it quickly. While a member has a pending offer, only the leader can remove them from the guild; if the leader is away, staff reassignment is the way out (Joe, December 4, 2026). A member who declines can't be offered leadership again for 7 days, so a leader can't wear them down with repeated offers (Joe, December 4, 2026). If either side leaves or is removed, the transfer is cancelled and the other side is told, except that a leader can't leave while an accepted transfer is cooling off: they cancel it first or wait for it to complete.
- Notices go in-site and by push. Leadership notices (every transfer step and staff reassignment) ignore guild mutes and the guild decisions setting, so someone using the leader's account can't silence the cooling-off (Joe, December 4, 2026). They also go by email to the person's verified address (none if it isn't verified), with no unsubscribe: one email per notice, so offering again after a cancel or a lapse emails again. Notices nobody caused just then (lapsed, completed or stopped, a banned or deleted leader's offer ending, staff reassignment), and the leader's "accepted" notice (their cue to cancel during the cooling-off), are system notices, so they show even if the other side has since been banned, deleted or restricted, or either side has blocked the other, and they don't name staff. Because they're filed without the guild, they still show after the guild is archived or removed. Offers are accepted on the website (tapping the notice in the phone app opens the guild page there).
- Each step (offered, accepted, cancelled, lapsed, completed or stopped) is logged for the guild, and the other side is notified (the person who acted isn't). Hard-deleting an account removes its transfers without a notice.
- Staff can reassign the leader to a member who can lead (for example when the leader is missing or the guild is disputed). This also brings back any archived guild, whether no officer could take over or the last leader left, as long as no member would end up in more than three active guilds; it keeps its name and tag, but not its verified mark. The new leader, the previous leader (if any) and a member with a cancelled offer are notified, and the action is audited with a required note and the previous leader. Staff can't make themselves leader while another admin with 2FA exists; with none, it's audited as a self-review. Disbanding or removing a guild cancels any pending transfer (logged, no notice), so restoring the guild doesn't resume it.
- Any change of leader (a completed transfer, staff reassignment or succession) clears the guild's verified mark, as a rename does; the new leader asks for verification again. There's no limit on how often a guild changes hands: the 30-day tenure and the two 7-day windows already slow it down (both decided by Joe, December 4, 2026).

## Joining is by application

- Every member joins through an **application**. A streamer opens the guild page, writes a short message (up to 500 characters) and applies. Leaders and officers review applications in the guild's settings and accept or decline, with an optional note.
- Leaders and officers can **invite a streamer to apply**; the streamer still sends the application, so nobody is added without choosing to join.
- A guild can close applications for a while ("Not recruiting").
- One open application per streamer per guild; a declined streamer can apply again after 7 days.
- Applications from a streamer the guild has blocked, or from an account that is banned or restricted, are refused.
- Members can leave at any time. A leader with officers transfers leadership first; a leader with no officers can leave (not while an accepted transfer is cooling off), and the guild is then archived. Leaders and officers can remove members (officers can't remove other officers, the leader, or a member with a pending leadership offer). Every membership change is logged for the guild.

## What a guild has at launch

- **Guild page** at `sver.tv/g/{name}`: banner, avatar, tagline, about, members (live first, with each member's faction crest), a combined schedule of members' streams, the Apply button, and Follow.
- **Guild emblem badge:** each guild uploads a custom emblem (its avatar). In chat, a member's chosen guild shows as that emblem, a small badge next to their name after their faction crest, instead of a text tag. Hovering or tapping it shows the guild's name and links to its page. Members can hide it.
  - The guild's 2 to 5 character tag (for example `NOW`) stays as the emblem's label: it's what screen readers announce, and it shows in place of the emblem where images can't (Linked chat replies, notifications, plain-text views).
  - Emblems are square PNG or WebP, at least 112 px, shown at 18 px in chat and larger on the guild page and member lists. They follow the same review, report and removal rules as custom emotes, and can't imitate S.V.E.R, faction crests or verified marks.
- **Team shortcuts:** in Creator Studio, quick raid, host and co-stream invite with guildmates who are live, and an option to add guildmates to the auto-host list.
- **Verified orgs:** staff can verify a guild that represents a real organization (esports team, creator collective, company), shown with a verified mark. Verification requests go through the admin queue.

## Names and safety

- Guild names (3 to 40 characters), URL names and tags are unique, follow the username and banned-word rules, and can't impersonate staff, factions or verified orgs.
- Guild pages and text can be reported like profiles; staff can rename, reset or disband a guild that breaks the Community Guidelines, and can reassign its leader.
- If a leader is banned with no end date or for 14 days or more (Joe, December 4, 2026; the membership isn't restored when the ban ends), or their account is deleted (once its 14-day restore window has passed), leadership passes to the longest-serving officer who can lead and meets the transfer bar (30 days in the guild, a 30-day-old account), or the guild is archived if there is none. A shorter ban leaves them leader and the guild unchanged; while banned they can't act in it, and nobody banned can receive a transfer. Staff can reassign the leader at any time, and can bring an archived guild back the same way.

## What guilds don't do

- No effect on MAGNet or faction influence. Guilds are about streamers backing each other, not about discovery advantages.
- No shared money, guild currency or guild-wide subscriptions at launch.
- No brand deals (Phase 4, "Sponsorships").

## Legacy notes

The legacy guilds module allowed one guild per person with invite-only recruitment. Kept: name, URL name, tag, tagline, branding, verified flag, member titles. Changed: up to 3 guilds, joining only by application, cross-faction teams as the purpose.

## Done when

A streamer creates a guild; others apply and are accepted or declined by the leader and officers; an invited streamer applies and joins; a streamer belongs to 3 guilds and shows one guild's emblem badge in chat, with the tag as its label; the guild page shows live members first and a combined schedule; viewers follow a guild and see its live members; team shortcuts raid, host and invite guildmates; staff verify an org and can rename or disband a guild; nothing about guilds changes MAGNet or influence.

## Implementation and checks

- Directory `/guilds`, public pages `/g/{name}`, management `/g/{name}/settings`, Creator Studio `/studio/guilds` (co-streams on the same page; `/studio/squads` redirects there), squad management `/squads/{id}`, staff review `/admin/guilds`.
- Co-stream viewing (changed October 6, 2026 by Joe): every member's watch page `/{username}/live` shows the co-stream: all streams by default, that streamer full width with the others in a row below, or only one of them, audio from one stream at a time, and one merged chat. New co-streams always use merged chat; `GET /api/channels/{username}/squad` finds a channel's live co-stream.
- Guild admission and leadership changes serialize in Postgres. Deleting (after the 14-day restore window) or banning a leader with no end date or for 14 days or more (`bans::long`) promotes the oldest officer who can lead, meets the transfer bar and does not already lead another guild. The worker also completes accepted transfers after the cooling-off and lapses unanswered offers (`guild_transfers`, migration 0196); a decline is kept on the membership (`guild_members.offer_declined_at`, migration 0213). Orphaned archives without a remaining content owner are retained for staff only.
- Emblems use the existing image processor, storage, review queue and Take It Down quarantine. Guild application, decision and invitation alerts and co-stream invitations reuse the notification/push queue with separate preferences and guild muting, except leadership notices, which neither can hide.
- Co-stream reads take no lock (review fix, October 17, 2026). The co-stream page, members' watch pages, shared-chat reads and sends, and open sockets all read the roster with ended streams and ineligible accounts left out; a co-stream whose host's stream ended reads as ended at once. Membership changes serialize on one lock, then the co-stream's own roster lock, which a shared-chat send or moderation action holds shared until it commits. The worker, and a create, invite or answer (for the co-streams those people are in), repair the stored roster. Someone with no part in a co-stream never takes the lock: leaving, answering, cancelling an invitation and Studio's list check for a membership, an invitation or the host first (December 22, 2026). An open shared-chat socket re-checks the viewer's access at most once a second.
- Shared rooms have separate history and moderation restrictions. They inherit every participant's channel bans and sending rules. They do not contribute to faction influence or MAGNet chat signals. Each player keeps its normal media transport and playback lease.
- `scripts/dev.ps1 test` includes the Postgres Guilds/co-stream acceptance scenario: admission caps, applications, badges, follows, schedules, notifications, leadership transfer (offer, decline and the 7-day re-offer cooldown, accept, cooling-off, a temporary failure retried then completed or stopped after 7 days, a permanent failure stopped at once, tenure and account-age checks, an under-18 member refused only at acceptance, an officer unable to remove the member offered, cancellation when one side leaves), staff reassignment (including bringing back an archived guild, shown as "Staff" in the guild log), succession (skipping an officer who can't lead), media review/removal, staff actions, room isolation and live WebSocket revocation.
- After building the web app, `node scripts/check-teams.cjs [path-to-playwright]` checks populated pages at 1440, 390 and 320 px, four advancing HLS videos, exclusive audio and both chat modes. Requires FFmpeg and Edge. Set `SVER_SCREENSHOTS=1` to write desktop/phone captures under ignored `tmp/`.
