# Recaps

**Status: built December 29, 2026 at Joe's direction** (`recaps.rs`, migration 0243): a recap of each month, so people can track their growth, and one of the whole year. They live on the site at `/recap`. No email, push or notification is sent.

## What people get

- **`/recap`** lists every month and year the signed-in person has a recap for, newest first. It's in the player menu as Recaps, and Creator Studio → Growth links to it.
- **`/recap/2026-12` and `/recap/2026`** show one recap as a deck of cards: swiped on phones, stepped through with Back, Next or the arrow keys. Nothing moves on its own.
- **Home** shows one line when a recap is new: the year's from January 2 to January 31, otherwise last month's from the 2nd to the 8th. It goes away once that recap has been opened in the browser.
- **Share it**, the last card, is a 1080 × 1350 picture to download, or to send with the phone's share sheet. It's drawn on request for the signed-in person only and never stored or cached.

A card is left out when it has nothing to show, and so is any figure that's zero. Times under an hour are shown in minutes.

| Card | Shows |
| --- | --- |
| What you watched | Hours, against the month (or year) before; streams, channels, days, most days in a row |
| Your top channels | The five watched longest, with hours, streams, and since when they've followed the first |
| Your top categories | The five categories with the most hours |
| When you watch | The share of watch time in the morning, afternoon, evening and night, in the reader's own time zone |
| Your watching by month | Years only: hours each month |
| What you did | Channels followed, days chatted, clips made, achievements, XP and influence earned |
| Your streams | Hours live, against the period before; streams, days live, most days in a row, top three categories |
| Your viewers | Hours watched, different viewers (months only), average and peak viewers, chat messages, new followers |
| Your biggest stream | The stream with the most hours watched |
| Your growth | A month beside the month before, or a year's hours watched and new followers by month |

## Rules

- **Private.** Only the signed-in person can read theirs. A streamer's recap has totals only and never names a viewer.
- **Real viewers only.** Watching and viewers come from counted visits ([ANALYTICS.md](ANALYTICS.md)); a streamer's own time on their own channel doesn't count.
- **Never used for anything else:** not discovery, MAGNet, factions, tiers or money.
- **Blocks hold.** A channel that blocked the person, or that they blocked, is left out of their top channels.
- **People can turn it off.** Off, on `/recap`, deletes every recap at once and stops new ones. On again works out what the records still kept allow.

## How it works

Raw visits are deleted after 90 days, so a year can't be worked out at its end. `recaps::tick`, with the jobs loop at most once an hour, works out each month once, 26 hours after it ends (UTC), when the last day's totals have settled. It fills in any earlier month that hasn't been worked out, from the first day in `analytics_days`. A month whose visits are already partly deleted gets no viewing figures rather than wrong ones.

- `recaps`: one row per person and month: `viewer`, and `creator` if they went live.
- `recap_channels`: hours and streams per person, month and channel.
- `recap_runs`: the months done.

A year adds up its months, and appears once December has been worked out. Different viewers can't be added up across months, so a year doesn't show them.

`GET /api/me/recaps` (list), `GET /api/me/recaps/{2026|2026-12}` (one), `PUT /api/me/recaps {on}`. Signed-in only.

Both tables are in the data export, and are deleted with the account. Deleting a channel's account removes it from everyone's recaps; hours already added to their totals stay.

## Known limits

- **2026 is partial.** Watch time was first recorded on November 3, 2026 and chat totals on December 11, and the page says so.
- **2026's viewing has a deadline.** November is worked out only while all its days are within the 90 kept, so this has to be running in production by January 29, 2027, or November's viewing is left out.
- Months and days follow UTC, so a late evening in the Americas can land on the next day.
- A viewer's chat is shown as days, because messages are deleted after 7 days.
- Not in the phone app yet; the page works in the phone's browser.

## Done when

1. A closed month is worked out once from counted visits and survives the 90-day cleanup.
2. The year appears after December closes and adds up its months.
3. Only the person sees their recap, and turning recaps off deletes it.
4. The deck and the picture work at 1440 px and 390 px.
