# Viewer analytics

Added November 3, 2026 at Joe's direction (`analytics.rs`, migration 0155). Deepened December 11, 2026, also at Joe's direction (migration 0202): audience, follows lost, daily totals kept past 90 days, a timeline for each stream and content figures. The same report exists at three levels:

- **Creators:** Creator Studio → Analytics shows a streamer where their viewers come from, how long they stay, whether discovery brought them, how often a live card that was seen turned into a visit, who their audience is in totals, how each stream went minute by minute, and how their videos and Beacons do.
- **Staff:** Raven's Eye shows the same report for the whole platform, plus the top 20 channels by watch hours with each one's share from discovery (`GET /api/admin/analytics`, staff only).
- **Public:** Open data shows six weekly platform figures from it (below).

## Rules

- **Totals only.** A streamer never sees who watched; the smallest thing shown is a count.
- **Real viewers only.** A visit counts once viewer integrity (Module 3) rated its session Counted or Trusted. Pending and Excluded sessions are recorded but never shown.
- **Never used for anything else.** Analytics don't feed discovery, MAGNet, faction influence, creator tiers or money. The one other use is each person's own recap ([RECAPS.md](RECAPS.md)). A source the browser claims can't earn anything, so it can't be gamed for gain.
- **Small groups are combined.** Devices, countries and ages show a group only when it has 10 or more viewers, and they and the viewing-hours heatmap are withheld below 10 viewers (Audience, below).
- **Kept 90 days**, then deleted by the jobs loop: visits and follows lost. Deleting an account deletes its visits as a viewer. Each signed-in viewer's own monthly totals are kept for their recaps ([RECAPS.md](RECAPS.md)). Daily totals per channel are kept longer (below).

## Visits

A visit is a run of playback heartbeats (sent every 10 seconds while media advances) by one viewer on one broadcast. It ends when beats stop for 30 seconds, the same lapse as a playback lease, so leaving and coming back is a new visit. Each beat adds the time since the last one, at most 15 seconds, so a visit's length is time actually played. One row per visit in `watch_visits`: broadcast, channel, viewer key (the lease's key, a digest for guests), source, referring site, whether the viewer followed the channel when it started, start, last beat, seconds, whether it counted, and the device type and country (Audience, below).

## Sources

The first beat of a visit sets its source; later beats never change it.

| Source | Shown as | How it's known |
| --- | --- | --- |
| `home` | Home page | A click on the homepage (Live Now, rotation, shelves) |
| `magnet_channel` | Watched inside MAGNet | The server: the player is on a MAGNet channel that features this broadcast now |
| `magnet` | MAGNet → your channel | A click from a MAGNet page to the channel |
| `search`, `browse` | Search, Browse | A click on those pages |
| `following` | Following list | The sidebar's "Following · live" or the Following page |
| `alert` | Go-live alerts | Go-live push and email links carry `?src=alert`; the notifications page |
| `suggestion` | Suggested | Up next and the stream-end handoff on another watch page, and the signed-out sidebar picks |
| `raid` | Raids | The server: the beat carries a raid link |
| `host` | Hosts | The stream played inside an offline channel that is hosting it |
| `beacon`, `clip`, `video` | Beacons, Clips, Past broadcasts | A click from those pages |
| `faction` | Faction pages | A click from a faction page or the war map |
| `channel` | Your channel page | A click within the channel's own pages |
| `external` | Other websites | A full page load whose referrer is another site; only its host name is kept (`discord.com`) |
| `direct` | Direct or typed link | No referrer and no click |
| `other` | Other | Anything else |

How the browser knows: the site shell remembers, for one minute, the page (or the nearest section marked `data-src`) of the last internal link clicked and where it led (`lib/view-source.ts`). The player reads it once when it starts, if it led to this channel; otherwise it uses the referrer.

## Impressions

A live card counts as seen when at least half of it is on screen for a second, once per card per page view (`SeenCards`). Pages send them in batches to `POST /api/discovery/seen` (at most 48 cards, 60 requests a minute per address); only broadcasts live at that moment count, and a streamer's own card never counts for them. Stored per broadcast, surface and hour in `discovery_impressions`. Surfaces: the homepage (including the rotation), Browse, MAGNet pages and Up next on watch pages. Search, the Following page and faction pages don't show live cards with a broadcast yet, so they show visits without a click-through rate.

## What the streamer sees

Creator Studio → Analytics has four tabs, each keeping the chosen range (last 7 days, 30 days, 90 days or 12 months), and a page per stream:

- **Overview:** a one to three sentence summary in plain words, the main figures with their change on the same-length period before, a chart by day (watch hours with the part from discovery, viewers, follows gained and lost, chat messages, content views), top streams and the new, casual and regular split.
- **Content:** Content, below.
- **Audience:** Audience, below.
- **Reach:** the report below.
- **A stream:** Stream timeline, below.

`GET /api/me/analytics?days=7|30|90|365&tz=`, the signed-in streamer's own channel only. Visits are kept 90 days, so the parts built from visits cover at most the last 90 days (`range.raw_from`); the day series and the main figures come from daily totals and cover the whole range. `tz` is an IANA time zone name (the browser's), checked against the database's list, used only for the hour-by-day chart; anything else is refused, and it defaults to UTC. On top of the report below it returns:

- **By day** (`series`): one row per UTC day, zero-filled (Daily totals, below).
- **Main figures** (`kpis`): watch hours, hours live, average viewers (weighted by hours live), peak viewers, follows gained, lost and net, visits, chat messages, content views (VOD, Highlight, clip and Beacon views) and unique viewers, for the range and for the same-length period right before it (left out when that period has no data). Unique viewers need visits, so for 12 months they cover the last 90 days; they and the previous period's sources (`previous_sources`) are compared only for 7 and 30 days.
- **New, casual, regular** (`loyalty`): viewers whose first counted visit to the channel was in the range are new; viewers with counted visits on 5 or more different days in the last 90 are regular; the rest are casual. Visits are kept 90 days, so for the 90-day and 12-month views `new` is null (nothing before the range to compare with) and those viewers count as casual.
- **When your viewers are on S.V.E.R** (`when`): for the channel's viewers in the range, how many were watching anything on S.V.E.R in each hour of each weekday, in the streamer's time zone. Withheld (`null`) below 10 viewers, like devices: for a few viewers it would show one person's hours.
- **Categories:** per category streamed, hours live, average viewers, arrivals per live hour, follows and the average visit. A mid-stream category switch splits these; top 15 by hours live.
- **Follows lost** (`lost_follows`): Follows lost, below.
- **Devices, countries and ages:** Audience, below.

The report, shown in the Reach tab:

- **Overview:** watch hours, hours live, unique viewers, visits, average and peak concurrent viewers (integrity snapshots), average and median visit, new and returning viewers (returning means a counted visit before the range, within the 90 days kept), new follows, chatters, the share of watch time from followers and the share of visits signed in.
- **Where viewers come from:** per source, watch hours and their share, visits, viewers, average visit, the share that stayed 5 minutes or more, and follows (a signed-in viewer who wasn't a follower and followed during the visit or within 10 minutes).
- **Did discovery bring viewers?** New arrivals per live hour while on top of Live Now (turns someone saw, docs/MAGNET.md) and while featured on MAGNet, against the rest of the channel's live time, with the ratio. Also how many viewers watched inside MAGNet channels and how many of them then opened the channel.
- **Seen and clicked:** per surface, times the card was seen, visits from that surface and the click-through rate.
- **How long viewers stay:** visits under 1 minute, 1–5, 5–15, 15–60 and over an hour.
- **Other websites:** the top 10 referring sites.
- **By day:** watch hours, the part from discovery (Home, MAGNet, Browse, Search, Suggested, Faction pages) and viewers.
- **Broadcasts:** the last 30 in the range with category, length, watch hours, viewers, peak, average visit, new follows and the top source.

## Audience

Set once by the first beat of a visit; later beats never change it. Visits from before December 11, 2026, and anything that can't be told, show as Unknown.

- **Device type**, from the beat's request headers, first match wins: S.V.E.R Desktop (the beat carries the app's sign-in) is the desktop app; a user agent containing `okhttp` is the Android app; `CFNetwork` and `Darwin` is the iOS app; the `Sec-CH-UA-Mobile: ?1` header is a phone; `iPad` or `Tablet`, or `Android` without `Mobile`, is a tablet; `Mobi`, `iPhone`, `iPod` or `Android` is a phone; anything else is a computer. Only the type is stored, never the user agent.
- **Country**, two letters, from the same local IPinfo Lite file viewer integrity uses (no outside lookup). A missing or stale file, or no match, is Unknown. The IP address isn't stored.
- **Age**, signed-in viewers only, worked out when the report is asked for from the account's date of birth and the visit's start: 13–17, 18–24, 25–34, 35–44, 45–54 and 55+. Nothing extra is stored. Accounts without a date of birth are left out, and Studio says what share of viewers were signed in, since ages cover them only.

Each group shows viewers, watch hours and its share of the section's watch hours. Countries show the top 10 by watch hours, then Other.

**The floor is 10 viewers.** In devices, countries and ages, a group with fewer than 10 distinct viewers is folded into Other, which is shown whatever its size. A section with fewer than 10 viewers in the range is withheld (`null`; Studio says "Shown once 10 or more viewers watched in this range.").

**Never stored on a visit, and never sent to anyone:** the IP address, network, user agent, city or region. The viewer key never leaves the server. Raven's Eye and the platform report get no device, country or age data.

## Follows lost

Each time a follow ends, `follow_losses` gets a row: the channel, the time and why: the viewer unfollowed (`unfollow`), either side blocked the other (`block`), or a moderation sweep removed it (`removed`). Who unfollowed isn't kept. Each row also keeps when the follow began, so follows gained (the `follow_gains` view: standing follows plus ended ones) still count a follow that later ended, and following then unfollowing nets 0. Rows are kept 90 days.

## Daily totals

`analytics_days` keeps one row per channel per UTC day: watch hours and the part from discovery, visits, viewers, hours live, peak and average viewers, follows gained and lost, chat messages and chatters, VOD, Highlight and clip views, and Beacon views, watch hours and completions. `beacon_days` keeps views, watch hours and completions per Beacon per day. The jobs loop, at most once an hour, works out yesterday and the day before from the visits and other records (so late heartbeats settle) and fills in any day from 3 to 89 days ago that has no row yet (90 days ago is already partly pruned). Days with nothing are skipped. Today, and any day not yet worked out, is computed live.

They are kept as long as the channel exists and deleted with its account (a Beacon's with the Beacon). They're what the 12-month range reads once visits are gone.

- Chat is kept 7 days and Beacon plays 2 days, so days filled in from before December 11, 2026 show no chat and no Beacon views. Those figures start with this change.
- A recorded video's view counts on the day it first counted; views from before this change count on the day playback started.

## Stream timeline

`GET /api/me/analytics/broadcasts/{id}`, the streamer's own broadcasts only (any other is not found). It returns the stream's summary (minutes, peak and average viewers, viewers, watch hours, average visit, follows gained and lost, chat messages and chatters, or none once chat has expired after 7 days, and raid arrivals), its sources, and one point per minute from start to end (or now): viewers (Counted and Trusted, from that minute's integrity snapshot), arrivals (counted visits that started), people taking part in a surge, follows and unfollows.

**Markers** are public facts only, never a viewer's name: category switches, raids in (the raider and how many arrived) and out (the target), ad breaks, Live Now turns, MAGNet features (lane or reason in plain words), surge levels, polls and predictions (the question), reconnects (the stream dropped and came back, not its final end) and squad appearances.

**Moments** are the biggest 5-minute changes in viewers: a change counts when it's at least 3 viewers and at least 15% of the viewers at its start. Up to 3 drops and 3 rises are kept, biggest first, at least 10 minutes apart, each tied to the nearest marker that started up to 5 minutes before it or during it ("right after" or "around" it). Studio says them in words: "8:42 PM: viewers fell from 120 to 70 in 5 minutes, right after Category: Elden Ring."

## Content

`GET /api/me/analytics/content?days=7|30|90|365`:

- **Per kind:** live watch hours and visits; VOD, Highlight and clip views; Beacon views, watch hours, completions, likes, follows and live joins.
- **Top videos:** the 20 with the most views in the range, with lifetime views, average watch, length and status. Expired recordings stay listed (their status says so); deleted ones don't.
- **Top Beacons:** the 20 with the most views in the range, with completions and completion rate, likes, follows and live joins.
- **Top streams:** the 10 with the most watch hours in the range (within the 90 days of visits).
- **Brought you live viewers:** live visits that came from a Beacon, a clip or a video, with viewers and watch hours.

## The platform view

`report(None, from)` is the creator report with every channel included: totals across channels (new viewers are new to S.V.E.R within the 90 days kept), per-minute concurrent viewers summed across live channels, sources, click-through per surface, visit lengths, referring sites and days. The discovery comparison uses each channel's own Live Now and MAGNet windows against that channel's other live time, summed. Instead of one channel's broadcasts it lists the top 20 channels.

Concurrent viewers come from the integrity snapshots' `counted`, which is the public count and already includes Trusted sessions. Until December 21, 2026 the analytics here, Raven's Eye and the linked chat recap added `trusted` to it, so Trusted viewers counted twice; migration 0218 corrected the stored days.

## The growth feed

`GET /api/growth?days=1..90` gives an outside growth tracker totals for the last `days` × 24 hours (1 by default), never a person or a creator's channel. It needs `Authorization: Bearer <GROWTH_TOKEN>` and is not found without it. Three views:

- **Top level:** everything on S.V.E.R, staff and SVER Plays included.
- **`community`** (added December 21, 2026): accounts, active users, streams, live hours, viewers (new and returning), visits, watch hours, follows and chat by people outside S.V.E.R, away from SVER Plays. It leaves out anything done by staff, internal accounts or the Plays account, streams by them included. Watching, following or chatting on a staff member's own channel still counts. New means no counted visit anywhere on S.V.E.R before the range; follows are the ones still standing. There is no peak here, because the snapshots don't say who was watching. Staff watching signed out look like any guest.
- **`plays`:** the viewer totals for SVER Plays alone, whoever watched; null when there is no Plays channel.

## Open data

Weekly, on `/open-data` and in `weekly.csv` (computed with the other figures, `open_data.rs`): hours watched, the percent of watch time from discovery, the average visit in minutes, the percent of homepage card views that led to a visit, the percent of MAGNet viewers who then opened the channel, and arrivals per hour while featured (on top of Live Now or on MAGNet) as a multiple of the rate the rest of the time. Like creators' hours, they're hidden until 10 channels had viewers that week, so no single channel's numbers show. Live Now turns are kept 90 days for these figures; Studio → MAGNet still shows 30.

## Known ceilings

- One extra database write per heartbeat. Past a few thousand concurrent viewers, batch visit updates in memory and flush once a minute (`ponytail:` note in `analytics.rs`).
- Live Now turns and MAGNet features that overlap are both counted as exposed time.
- A source is the browser's claim, except MAGNet and raids. It's shown to the streamer only and affects nothing else.
- iPad Safari reports itself as a Mac, so it counts as a computer.
- The phone apps are told apart by their user agent, which another app could copy. It's shown to the streamer only and affects nothing else.
- Follows ended by deleting an account aren't counted as lost.
- Viewers per day are distinct that day only; they can't be added up across days. Unique viewers for a range come from visits, so they exist only within the 90 days kept.
- New, casual and regular look back over the 90 days of visits only, so on the 90-day and 12-month ranges almost every viewer counts as new or regular. A viewer who would be both counts as regular.
