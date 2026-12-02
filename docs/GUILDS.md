# Guilds

Decided by Joe on October 3, 2026. Builds as its own step right after Module 4 (Factions). Guilds were dropped from the first plan because factions already give everyone a side; they're back because they do something factions can't: let streamers from **different factions** form a team.

A guild is a group of streamers: a stream team, a creator collective, or a real org (an esports team or community that streams together). Viewers follow a guild to see all its members' streams in one place.

Brand sponsorships and deals are a separate, later feature (Phase 4, with ads), not part of guilds.

Implemented October 5, 2026. Joe explicitly included co-streaming in this step: the squad-view and shared-chat behavior in [Support](SUPPORT.md) moves forward with Guilds. Payment collection and revenue settlement remain with Support; there are no payment controls before that module exists.

Leadership rules changed December 1, 2026 by Joe: a guild leader must be 18 or older, on every path that makes someone leader (creating a guild, transferring leadership, succession, and staff reassignment once it ships). Leaders who are under 18 or have no birth date on file today keep their guild; nothing removes them automatically, and staff can reassign the guild. Defaults recorded December 1, 2026, from the orgs spec's recommendations:

- Succession uses the leader check (good standing, verified email, not banned, 18 or older). The stricter transfer checks (2FA, account and membership at least 30 days old) apply only to transfers, so a forced succession doesn't archive a guild that has willing adult officers.
- A missing birth date fails the age check, so a candidate without one is skipped.
- The designated successor is set through the guild actions (`successor`, `successor_accept`, `successor_decline`) instead of a separate `PUT /api/guilds/{slug}/successor` route. The successor needs no extra sign-in confirmation.
- Naming a successor sends them a required notice, in-site and by email to a verified address, with no notification setting and not hidden by a guild mute.

## Who can do what

- **Create a guild:** a verified account with 2FA, 18 or older, that has streamed on S.V.E.R at least once. A person can lead (own) one guild.
- **Members:** streamers, from any faction. A streamer can be in up to **3 guilds** and picks one to show as their chat badge.
- **Viewers:** follow a guild. Following a guild shows its live members in the viewer's Following list and sidebar.
- **Roles inside a guild:** Leader (one, 18 or older; can transfer leadership), Officers (chosen by the leader), Members.
- **Designated successor:** the leader can name one adult officer to take over first if the leader's account is deleted or banned. The officer must accept on the guild page and can decline or step back at any time. Demoting them, or their leaving the guild, clears the choice.

## Joining is by application

- Every member joins through an **application**. A streamer opens the guild page, writes a short message (up to 500 characters) and applies. Leaders and officers review applications in the guild's settings and accept or decline, with an optional note.
- Leaders and officers can **invite a streamer to apply**; the streamer still sends the application, so nobody is added without choosing to join.
- A guild can close applications for a while ("Not recruiting").
- One open application per streamer per guild; a declined streamer can apply again after 7 days.
- Applications from a streamer the guild has blocked, or from an account that is banned or restricted, are refused.
- Members can leave at any time. Leaders and officers can remove members (officers can't remove other officers or the leader). Every membership change is logged for the guild.

## What a guild has at launch

- **Guild page** at `sver.tv/g/{name}`: banner, avatar, tagline, about, members (live first, with each member's faction crest), a combined schedule of members' streams, the Apply button, and Follow.
- **Guild emblem badge:** each guild uploads a custom emblem (its avatar). In chat, a member's chosen guild shows as that emblem, a small badge next to their name after their faction crest, instead of a text tag. Hovering or tapping it shows the guild's name and links to its page. Members can hide it.
  - The guild's 2 to 5 character tag (for example `NOW`) stays as the emblem's label: it's what screen readers announce, and it shows in place of the emblem where images can't (Linked chat replies, notifications, plain-text views).
  - Emblems are square PNG or WebP, at least 112 px, shown at 18 px in chat and larger on the guild page and member lists. They follow the same review, report and removal rules as custom emotes, and can't imitate S.V.E.R, faction crests or verified marks.
- **Team shortcuts:** in Creator Studio, quick raid, host and co-stream invite with guildmates who are live, and an option to add guildmates to the auto-host list.
- **Verified orgs:** staff can verify a guild that represents a real organization (esports team, creator collective, company), shown with a verified mark. Verification requests go through the admin queue.

## Names and safety

- Guild names (3 to 40 characters), URL names and tags are unique, follow the username and banned-word rules, and can't impersonate staff, factions or verified orgs.
- Guild pages and text can be reported like profiles; staff can rename, reset or disband a guild that breaks the Community Guidelines.
- If a leader's account is deleted or banned, leadership passes to the designated successor if they accepted, otherwise to the longest-serving officer. The new leader must be 18 or older, in good standing and not banned; if no officer qualifies, the guild is archived.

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
- Guild admission and leadership changes serialize in Postgres. Deleting or banning a leader promotes the accepted designated successor, then the oldest eligible officer, who does not already lead another guild. Every change of leader is recorded in `entity_owner_history` (migration 0189, which also adds the ownership transfer tables the transfer flow uses). Orphaned archives without a remaining content owner are retained for staff only.
- Emblems use the existing image processor, storage, review queue and Take It Down quarantine. Guild application, decision and invitation alerts and co-stream invitations reuse the notification/push queue with separate preferences and guild muting.
- Co-stream reads take no lock (review fix, October 17, 2026). The co-stream page, members' watch pages, shared-chat reads and sends, and open sockets all read the roster with ended streams and ineligible accounts left out; a co-stream whose host's stream ended reads as ended at once. Membership changes serialize on one lock, then the co-stream's own roster lock, which a shared-chat send or moderation action holds shared until it commits. The worker, and a create, invite or answer (for the co-streams those people are in), repair the stored roster. An open shared-chat socket re-checks the viewer's access at most once a second.
- Shared rooms have separate history and moderation restrictions. They inherit every participant's channel bans and sending rules. They do not contribute to faction influence or MAGNet chat signals. Each player keeps its normal media transport and playback lease.
- `scripts/dev.ps1 test` includes the Postgres Guilds/co-stream acceptance scenario: admission caps, applications, badges, follows, schedules, notifications, succession, media review/removal, staff actions, room isolation and live WebSocket revocation.
- The `guild_transfer` test in `tests/streams.rs` covers the leader age rule (create, the guild list's create button, and transfer) and the designated successor: naming, accepting, declining, demotion, priority over senior officers, and skipping an unaccepted or under-age successor.
- After building the web app, `node scripts/check-teams.cjs [path-to-playwright]` checks populated pages at 1440, 390 and 320 px, four advancing HLS videos, exclusive audio and both chat modes. Requires FFmpeg and Edge. Set `SVER_SCREENSHOTS=1` to write desktop/phone captures under ignored `tmp/`.
