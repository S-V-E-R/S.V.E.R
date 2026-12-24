# S.V.E.R Ads: our own network of approved ads

Decided by Joe on October 16, 2026. The long-term goal is gaming ads from a third-party provider ([ADS.md](ADS.md)). Until S.V.E.R's audience is large enough to interest one, **S.V.E.R runs its own ad network**: advertisers buy campaigns directly, staff approve every ad, and **every campaign gets 100% of the verified impressions it paid for**.

Joe's decisions:

- **Pricing:** a fixed rate card. Staff set a price per 1,000 verified impressions (CPM) for each placement. There is no auction.
- **Buyers:** self-serve. Advertisers sign up, upload their ad, choose impressions, dates and targeting, and pay upfront. A campaign starts only after staff approve its ad.
- **Placements:** streamer ad breaks, Beacons feed cards and labelled site placements.
- **Shortfall (hybrid):** a campaign keeps running until 100% is delivered, even past its end date. Once the end date has passed, the advertiser may withdraw instead and is refunded for every impression not yet delivered.

Joe approved this spec as written, including every **Proposed** default, on October 16, 2026.

**Build step 1 built October 16, 2026** (migration 0111, `adnet.rs`, `/advertise`, Staff → Ad network): the rate card, advertiser accounts, ad uploads (pictures through the image pipeline; videos probed and re-encoded to 720p H.264/AAC with a poster frame) and staff review, quotes with admission control (held checkouts count against inventory), Stripe checkout into each campaign's prepaid ledger account, late payments, cancellation, withdrawal after the end date, staff refunds, and a full refund when an ad is never approved within 30 days. **Ad sales stay off** behind the "Ad sales" switch. Uploads are limited to 11 MB (the server's 12 MB request limit), so a 30-second video should be exported at about 3 Mbps. Stripe Tax waits for the tax decision in step 4: with it off, the checkout total is the quoted price. 

**Build step 2 built October 16, 2026** (migration 0112, `adserve.rs`, `components/Ads.tsx`):
- **Serving:** in ad breaks (in the corner of the player beside the stream, which keeps playing muted with captions; see [ADS.md](ADS.md) "Ad breaks never get in the way"), as a feed card after every 8th Beacon, and in a labelled slot on Home and Browse.
- **Viewers who turned ads off** ([ADS.md](ADS.md) "Turning ads off") are never served, so they're not in the forecast either; inventory only counts people who see ads.
- **Pacing:** the campaign furthest behind its even daily schedule is served first; a campaign at or ahead of today's target waits. One past its end date is served first until whole (the make-good).
- **Tickets and verification:** every ad served gets a single-use ticket. It counts only when the session is still Counted or Trusted (breaks) or a signed-in account in good standing (feed and site), the ad was visible and advancing for 2 s of video or 1 s of a picture (checked against the server's clock), and it isn't a repeat: the same ad once per 10 minutes, a campaign 3 times a day. Otherwise it's rejected with its reason (expired, hidden, too_short, unverified_session, frequency_cap, campaign_full). The last impression marks a campaign delivered, and a campaign never counts more than it paid for.
- **Clicks:** go through `/api/ads/click/{ticket}`.
- **Streamers:** turn ads on in Creator Studio (only channels that can earn) and start 30, 60 or 90-second breaks, at least 10 minutes apart.
- **Forecast:** after 7 days of data it becomes measured (eligible viewers a day times the verified rate) instead of staff's estimate.
- **Known limits:** players find a new break at their next `/live` poll (up to 15 seconds), and feed and site genre targeting reads the channels a viewer follows.

**Build step 3 built October 16, 2026** (`adserve.rs` settlement, no migration):
- **Settlement:** each verified impression posts one balanced `ad_impression` transaction. Its value is the step of the campaign's running total (paid × delivered ÷ ordered), so a finished campaign moves exactly what was paid, to the tenth of a cent. The prepaid account → `usd:ads` (ad revenue). The streamer's tier share (breaks only, when the channel can earn) and the viewer's 5% (signed in, 13 or older, Trusted) are paid out of `usd:platform`; S.V.E.R keeps the rest and every rounding. A campaign stopped early by withdrawal or a staff refund sweeps its unused prepaid balance (`ad_unused`). A full refund or lost chargeback made outside the campaign's flow takes the settled revenue back from `usd:ads` (`ad_taken_back`); shares already paid to streamers and viewers stay paid, at S.V.E.R's cost.
- **Dashboards:** advertisers see served, verified, rejected by reason, clicks and verified per day for each campaign; streamers see ad earnings in Creator Studio (they join the payout balance); viewers see Ad Valor in Wallet; staff see ad revenue by placement and split, and rejected-impression reasons, on Staff → Ad network.
- **Reporting:** Raven's Eye money by kind shows `ad_purchase`, `ad_impression`, `ad_unused` and `ad_taken_back`; open data has an "Ad revenue" line (`ads_cents`, gross before the shares).

**Review fixes, October 16, 2026** (migration 0116, from an independent review of steps 1 to 3):
- One person's serves and reports now run one at a time, so parallel tabs or scripts can't slip past the frequency caps.
- Feed and site ads need an account that watched for real within 7 days (a Counted or Trusted live session, or a counted Beacon view). On top of the per-campaign caps, a person counts for at most 20 verified impressions a day.
- The measured forecast counts each eligible viewer once a day per placement, not each request.
- A refund made outside the campaign's own flow stops the campaign, and the job refunds the rest of the undelivered part. An open chargeback pauses the campaign; winning resumes it and losing ends it.
- A refund Stripe definitely declines waits on Staff → Ad network with Stripe's reason, and staff retry it.
- A payment that lands after its hold lapsed is re-checked against inventory. A campaign accepted late keeps its length from the day it's accepted.
- Clicks count on verified impressions only, rate-limited per network.
- Streamers' and viewers' shares accumulate per account, so a share under a tenth of a cent per impression is still paid as it adds up.
- Ad-break videos are 15 to 30 seconds long.

Next: step 4, the terms, privacy and tax work before sales open.

## How the guarantee works

S.V.E.R can only promise impressions it can actually serve. Three rules keep the promise.

1. **Sell only what exists (admission control).** When an advertiser picks impressions, dates and targeting, the checkout quotes them only if the forecast covers it:
   - **Forecast:** verified impressions per placement, genre and day, from the last 14 days of real delivery: eligible viewers a day (each counted once per placement) times the share of served ads that verified. **Proposed:** before there's history, staff set a starting estimate.
   - **Safety margin:** sellable = forecast × 70% (**Proposed**), minus impressions already promised to running and accepted campaigns in the same window.
   - If the request doesn't fit, the advertiser sees the most that fits and the soonest dates that would fit the full amount. They can't buy more than that.
2. **Pace delivery.** Each campaign aims for an even daily share between its start and end. When choosing which ad to serve, campaigns furthest behind schedule go first; a campaign ahead of schedule waits.
3. **Make it good.** A campaign that reaches its end date unfinished keeps running at top priority until delivered, at no extra charge. From the end date on, its dashboard offers **Withdraw and refund the rest**: the undelivered impressions are refunded to the original card (Stripe partial refund), and the campaign stops.

The forecast, committed and sellable numbers are on the staff page, so staff can see how close inventory is to sold out.

## What counts as an impression

An impression counts only when a real, watching person saw the ad. The checks reuse viewer integrity ([LIVE_STREAMS.md](LIVE_STREAMS.md) "Viewer integrity") and Beacons view counting ([BEACONS.md](BEACONS.md)):

- **Who:** a playback session at the Counted or Trusted level, or, for the feed and site, a signed-in account in good standing that had a Counted or Trusted live session or a counted Beacon view in the last 7 days. Sessions marked Pending, Excluded or flagged as automation never count.
- **Seen:** the page is visible and the ad is on screen. A video ad counts after 2 seconds of advancing playback with at least half of it in view; an image counts after 1 second with half in view (**Proposed**, following the common industry measures). The player reports this with signed, single-use impression tickets, so a replayed or forged report is rejected. Visibility itself is reported by the viewer's browser; the server checks the time against its own clock, and the session checks above are what keep scripts out.
- **Once:** at most one impression per person per ad per 10 minutes, and a frequency cap per person per campaign per day (**Proposed: 3**). Duplicates from the same browser or account across tabs count once. Across all campaigns, a person counts for at most 20 verified impressions a day.
- **Proof for advertisers:** the dashboard shows impressions served, impressions verified and impressions rejected, with the reason (hidden tab, too short, session not verified, frequency cap, automation). Only verified impressions are billed.

## Placements

| Placement | Format | Where | Who earns |
| --- | --- | --- | --- |
| Streamer ad break | Video, 15 to 30 s, 16:9 | Plays in the corner of the player during a break the streamer starts; the stream keeps playing beside it, muted with captions | Streamer, viewers' pool, S.V.E.R ([split](#the-split)) |
| Beacons feed card | Video or image, 9:16, up to 30 s | A card marked "Ad" every 8 Beacons in the feed (**Proposed**) | Viewers' pool, S.V.E.R |
| Site placement | Image, 16:9 | One labelled slot on Home and Browse, outside every shelf | Viewers' pool, S.V.E.R |

- **Ad breaks stay as designed in [ADS.md](ADS.md):** never a pre-roll; ads are off for a channel until the streamer turns them on; the streamer starts each break (30, 60 or 90 s) from Creator Studio, the Stream Deck plugin or the API. Subscribers of a channel never see its ads.
- **No placement touches discovery.** Ads never change MAGNet, Browse order, search, faction influence or creator tiers, the same separation as the Wall ([WALL.md](WALL.md)). Ads are always labelled "Ad", with the advertiser's name.
- **Under 18:** only ads approved as teen-safe in review.

## Targeting

Kept simple so the forecast stays honest:

- **Placements:** any of the three.
- **Genres:** all, or chosen genres from the territory map ([FACTIONS.md](FACTIONS.md)). For feed cards and the site slot, genre means the genres the viewer watches most.
- **Language:** all, or chosen stream languages.
- **Audience:** all ages (teen-safe ads only) or 18+.

No personal-data targeting, no tracking across other sites and no third-party pixels.

## The split

Each verified impression's price (the campaign's CPM ÷ 1,000) is split when it's verified, in tenths of a cent like the rest of the ledger. Rounding always goes to S.V.E.R, so the split never creates money.

| Placement | Streamer | Viewers | S.V.E.R |
| --- | --- | --- | --- |
| Ad break | By creator tier: 65% Scout, 70% Trailblazer, 75% Pioneer, 80% Pathfinder ([SUPPORT.md](SUPPORT.md) "Creator tiers") | 5% | The rest |
| Beacons feed card | none | 5% | 95% |
| Site placement | none | 5% | 95% |

- **Viewers' 5%:** goes to the viewer who saw the ad, as Ad Valor, when they're signed in, Trusted (on the broadcast for a break, on any live session in the last 7 days for the feed and site) and 13 or older; otherwise S.V.E.R keeps it. Shares accumulate per account in fractions of a tenth of a cent, so a 5% share smaller than the ledger's unit is still paid as it adds up ([ADS.md](ADS.md) "Ad Valor").
- **Streamers** must be able to earn ([SUPPORT.md](SUPPORT.md) "Who can earn"); otherwise the streamer's share goes to S.V.E.R. Earnings join the streamer's existing payout balance (Stripe Connect).
- **The streamer's own views** of their own break never count.

## Money

- **Upfront payment:** the advertiser pays the quoted total with Stripe Checkout (one-time payment, card). **Proposed:** Stripe Tax on, since digital advertising is taxable in some US states.
- **Ledger** (double-entry, like Support):
  - On payment: `usd:stripe` → `usd:ads:prepaid:<campaign>`.
  - On each verified impression: prepaid → `usd:ads` (revenue), and `usd:platform` pays `usd:earnings:<streamer>` and `usd:adv:<viewer>` their shares.
  - On withdrawal or rejection: prepaid remainder → refund through Stripe.
- **Rejected ads** (never approved) are refunded in full. Each campaign shows its invoice and refunds.
- **Minimum order (Proposed):** 1,000 impressions; the rate card has a minimum spend per campaign.
- **The `test` book** from ADS.md stays for staff testing; real campaigns use a `live` book.

## Advertisers

- **Account:** any S.V.E.R account with a verified email and an authenticator, plus business details (company or person name, website, billing country). Advertising is 18+.
- **Ad review:** staff check every ad before it runs, against the ad rules below. They approve, approve as teen-safe, or reject with a reason; the advertiser can upload a fixed version. Edits to an approved ad go back to review. So does every approved ad when the advertiser changes their business name or website: it stops showing until staff approve it again, and an approval counts only for the name staff saw. An unfinished campaign can switch to another of the advertiser's ads, which shows once it's approved.
- **Ad rules (Proposed):** gaming, creator tools, hardware, software and creator-friendly brands welcome. Not allowed: gambling and betting (including skin gambling and loot-box sites), crypto and NFTs, adult content, politics, weapons, tobacco and vaping, alcohol for under-21 audiences, misleading claims, other streaming platforms. Landing pages must match the ad.
- **Click-through:** an ad can link to one https address. Clicks go through `/ad/click/{id}` (counted for the dashboard, no tracking parameters added by S.V.E.R).

## Dashboards

- **Advertisers (`/advertise`):** campaigns with ordered, delivered and remaining impressions, a daily delivery chart against the pace line, verified vs. rejected impressions with reasons, impressions by placement and genre, clicks, spend, invoices, and Withdraw (after the end date, when not finished). A new campaign shows the live quote and availability.
- **Streamers (Creator Studio → Ads):** the ads switch, Run ad break, breaks run, verified impressions and ad earnings per day.
- **Viewers (Wallet):** Ad Valor balance and history.
- **Staff (`/admin/ads/network`):** the review queue, the rate card, inventory (forecast, committed, sellable per placement and day), every campaign's pace, rejected-impression reasons, refunds, and ad revenue by placement and split. Raven's Eye and open data get an "Ads" line.

## Build order

1. Rate card, advertiser accounts, ad upload and review, the quote with admission control, Stripe checkout and refunds. Sales stay behind an "Ad sales" switch, off by default.
2. Serving in all three placements, impression tickets and verification, pacing and the make-good rule.
3. Settlement into the ledger, the four dashboards, Raven's Eye and open data.
4. **Before sales open:** advertiser terms, the privacy policy and the Terms of Service updated for ads and Ad Valor, lawyer review, the tax decision. Then Joe opens the switch.

## Done when

1. An advertiser buys 1,000 impressions on a rate-card quote; the campaign doesn't start until staff approve the ad.
2. The quote refuses more impressions than the forecast can deliver in the chosen window.
3. Only verified impressions count, and the dashboard shows served, verified and rejected with reasons. Automated sessions, hidden tabs and repeat views don't count.
4. A campaign that misses its end date keeps running until 100% is delivered; after the end date the advertiser can withdraw and is refunded exactly the undelivered part.
5. Each verified impression's money lands in the right ledger accounts by placement and tier, and the totals match the advertiser's payment minus refunds.
6. Streamers, viewers and staff see their ad revenue; ads never change discovery.
