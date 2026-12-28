# Module 6: Support

Scoped October 3, 2026 by Joe. Builds after Module 5 (MAGNet), so the launch set (live, stable, chat, factions, MAGNet) isn't held up by payments work. Started October 5, 2026; built and switched to live Stripe keys October 6, 2026 (below), with the lawyer-reviewed Terms of Service and refund policy. Done.

This module lets viewers support streamers with money and loyalty, and gets streamers paid. It follows the closure rule: specify, build, then test against "Done when". All open items were decided by Joe on October 3, 2026.

## Scope

- Monetization eligibility and payout setup
- Creator tiers (Scout, Trailblazer, Pioneer, Pathfinder)
- Subscriptions (three tiers, gift subs, subscriber badges, emotes and chat mode)
- Purchased Valor and tributes
- Engagement Valor (per-channel loyalty points) and channel rewards
- Co-streams as a squad view
- Shine, part 1: charity streams and Good Works badges
- Payouts

Not in this module: Lights and Shine Moments (Phase 2, with Progression), Ad Valor and ad revenue sharing (Phase 4, with ads), Progression (Phase 2), alerts and overlays for tributes and subs (Phase 3), merch.

## Who can earn

Any account that is verified, has authenticator 2FA, and has finished Stripe Connect onboarding. There is no follower count or hours threshold. Accounts aged 13 to 17 (by date of birth) can earn only through an Express account owned by a parent or legal guardian, as Stripe requires: the guardian completes onboarding, accepts the Connected Account Agreement, and receives the payouts. A restricted or banned account stops earning new revenue while restricted; balances already earned stay owed to it under the Terms. As built (December 21, 2026): a subscription renewal, a gift paid after the restriction began, tributes and ad breaks credit the streamer nothing while it runs, and that share stays with S.V.E.R. The viewer still gets what they paid for. While a restriction with an end date runs, renewals keep charging until the viewer cancels; one with no end date stops them (December 23, 2026, "Subscriptions" below).

## Payments and the ledger

- Stripe Checkout for Valor packs and subscriptions on the website; the App Store and Google Play for Valor packs in the app (Store packs, below); Stripe Connect Express for payouts. Card data never touches S.V.E.R servers.
- Every money movement is a double-entry ledger row in Postgres (AGENTS.md). Balances are derived from the ledger, never stored only as a mutable number.
- Stripe webhooks are signature-checked and processed idempotently by event ID; a replayed or out-of-order event never double-credits.
- **Stripe's event bodies are never stored** (December 28, 2026, migration 0241, which also erased the ones saved before). They can hold a name, email, billing address and last digits. `stripe_events` keeps each event's ID, type, times and last error, so export and deletion have nothing to cover there. S.V.E.R's own purchase, invoice and payout rows and the ledger are the record for refunds, disputes and tax. To look into a failed event, find its ID in Stripe.
- Refunds and chargebacks post reversing entries. A chargeback on a Valor purchase can push the buyer's Purchased Valor balance negative, which locks spending until settled.
- Amounts are integer cents in USD, the only currency at launch; Stripe converts foreign cards. Valor earnings accrue in tenths of a cent and round down only at payout.
- Paying a creator counts toward their faction's influence by distinct supporters, never by amount, and only for a supporter watching the stream live (card payments: when Checkout opened; Joe, November 22, 2026). Refunds and disputes don't change it ([FACTIONS.md](FACTIONS.md) "Influence").

## Creator tiers

Carried over from legacy and decided by Joe on October 3, 2026. Every streamer starts at Scout.

| Over the last 90 days | Scout | Trailblazer | Pioneer | Pathfinder |
| --- | --- | --- | --- | --- |
| Streams | 0 | 8 | 30 | 120 |
| Stream hours | 0 | 15 | 80 | 300 |
| Average viewers | 0 | 5 | 20 | 60 |
| Followers | 0 | 150 | 800 | 2,500 |
| Subscribers | 0 | 0 | 8 | 40 |
| Unique viewers | 0 | 0 | 300 | 3,000 |
| Days active | 0 | 10 | 40 | 120 |
| **Subscription split to the streamer** | 65% | 70% | 75% | 80% |
| **Ad split: streamer / S.V.E.R / viewers (Phase 4)** | 65 / 30 / 5 | 70 / 25 / 5 | 75 / 20 / 5 | 80 / 15 / 5 |
| **VOD retention (Module 8)** | 24 hours | 48 hours | 72 hours | 7 days |

- A streamer moves up when they meet every requirement for the next tier. Checked weekly, Monday 00:01 Eastern. Tiers never go down.
- Each tier has a badge shown on the channel and on the player card (not on chat lines since December 27, 2026).
- Viewer numbers (average and unique viewers) use the Trusted count from Module 3 viewer integrity, so viewbotted viewers never help a streamer climb. Staff can pause a streamer's promotion on an integrity case, and lift the pause later. An open case alone never holds promotion: anyone can send bots at a channel (December 21, 2026).
- Valor tributes pay 0.8¢ per Valor at every tier.
- Legacy tier benefits not carried over: the discovery boost (MAGNet never ranks by size), and referrals, affiliate, partnerships and priority support (deferred).
- The ad split is recorded here so the tiers stay in one place; it applies once ads exist (Phase 4). Viewers' 5% becomes Ad Valor. The design and the test-data ledger are in [ADS.md](ADS.md).

## Subscriptions

- Tiers: $4.99, $9.99 and $24.99 a month. The streamer keeps 65% to 80% of the full price depending on their creator tier (below); S.V.E.R pays the card fees out of its share. Gift subs use the same split.
- Benefits:
  - Subscriber badge showing months subscribed: 1, 3, 6, 9, 12, then each further year.
  - Subscriber emotes: 5 slots at tier 1, 5 more at tier 2, 5 more at tier 3, on top of the channel's 10 open emotes from Module 3.
  - Subscriber-only chat mode the owner or a moderator can switch on.
  - No ads on that channel once ads exist.
- Gift subs: one month to a named viewer, or 5, 10 or 20 one-month gifts to random signed-in chatters in that channel who allow gifts (a setting, default on). A gifted month never auto-renews; the recipient can choose to keep the subscription, with the first charge when the gift ends ([CHANNEL_ADDITIONS.md](CHANNEL_ADDITIONS.md)).
- Paid by card (auto-renews monthly) or by Purchased Valor (one month at a time).
- Cancel anytime; benefits run to the end of the paid month. The wallet ("Your subscriptions", on the website and in the app) lists every card subscription that can still charge and cancels it, whatever state the channel is in: restricted, two-factor off, blocked either way, renamed or being deleted. One past its paid month while Stripe still retries the card is listed too; cancelling that one ends it at Stripe at once, because only that stops Stripe collecting the open invoice. The membership works the same way in "Support S.V.E.R" ([SUPPORTERS.md](SUPPORTERS.md)). A banned account can do this as well ([LIVE_STREAMS.md](LIVE_STREAMS.md), "Account bans"). (December 23, 2026.) Upgrading tiers takes effect immediately with Stripe's proration. A kept gift month can't be upgraded until its first card charge (December 21, 2026). Nor can a gifted or Valor month while an unpaid card renewal is still being retried; cancel that, then subscribe again.
- Deleting an account stops renewal of its card subscriptions and membership at once (November 10, 2026). A pending deletion locks the account, so its benefits can't be used, and they end when it is erased. Restoring the account turns back on the renewals that deletion stopped. Subscriptions to a deleted channel stop renewing when it is erased after 14 days. If Stripe can't be reached, the jobs loop retries, and nothing is erased until it succeeds.
- **A ban or restriction with no end date stops renewals** (Joe, December 23, 2026: "Stop renewals. No further charges. Each subscriber keeps the month they paid for and gets one email saying why it won't renew. If the ban or suspension is lifted, they subscribe again themselves. Suspensions with an end date don't stop renewals.").
  - It covers every card subscription and the membership of a member restricted with no end date, and every card subscription to a streamer restricted with no end date, by a ban or by a strike. Valor and gifted months have nothing to stop. A gift kept by card is stopped before its first charge.
  - A step in the jobs loop does it (`stop_restricted` in `subs.rs` and `supporters.rs`), so it also covers accounts restricted before it was built, and a Stripe failure is retried on the next pass. A restriction lifted before the step runs stops nothing.
  - A channel subscription ends at Stripe at once, while the paid month keeps running on S.V.E.R. So no open invoice is collected, and after the restriction is lifted the viewer can subscribe again straight away, with the first charge when the paid month ends. A membership stops at the end of its paid month, and the wallet can turn it back on after the restriction is lifted. Nothing starts again by itself.
  - The one email per subscription names the channel or membership and says that it won't renew, that nothing more will be charged and when the benefits end. For a restricted streamer it says only that the channel is unavailable. A restricted member is pointed to Settings, Account standing.
  - While a member is restricted with no end date, they can't start a card subscription, move a membership up or turn its renewal back on, so the wallet and the three-day reminder don't offer either (`renewal_blocked`). Paying with Valor is unchanged.
  - Staff see this in the confirmation before a ban with no end date and on the strike form, and the member reads it on Settings, Account standing.
- **Renewal terms** (California's automatic renewal law; added October 7, 2026): the Subscribe panel states the monthly price and that card subscriptions renew until cancelled right beside each card button, the same terms sit above Stripe Checkout's pay button (`custom_text`), and a new card subscription gets an acknowledgment email with the terms, the next charge date and how to cancel (in the wallet, December 23, 2026). Renewals don't send it again. The "keep a gifted subscription" step ([CHANNEL_ADDITIONS.md](CHANNEL_ADDITIONS.md)) must show the same terms when it's built.
- Buyers aged 13 to 17, and accounts with no date of birth on file (some imported accounts): before their first purchase a parent or guardian confirms, at checkout, that they are the cardholder and consent to the purchase. Purchases by an account under 18 are capped at $50 a calendar month (UTC), counting Valor bought in the app (Store packs, below), subscription upgrades (as the full monthly price difference) and card subscription renewals already charged that month and those still due before it ends, so a purchase can never leave a later renewal over the cap. A parent can report an unauthorized purchase through support for a refund, which reverses the Valor or subscription.

## Purchased Valor

- Bought by card in packs, with bonus Valor on bigger packs:

  | Price | Valor | Per 100 |
  | --- | --- | --- |
  | $0.99 | 100 | 99¢ |
  | $1.99 | 200 | 99.5¢ |
  | $4.99 | 525 | 95.0¢ |
  | $9.99 | 1,075 | 92.9¢ |
  | $19.99 | 2,200 | 90.9¢ |
  | $49.99 | 5,600 | 89.3¢ |
  | $99.99 | 11,500 | 86.9¢ |

- The streamer earns **0.8¢ per Valor** spent on them (tributes and Valor-paid subscriptions). S.V.E.R pays the card fees and keeps the rest. Every pack covers its costs except the $0.99 pack, where Stripe's 30¢ fee means S.V.E.R loses about 14¢ when all 100 Valor are spent; Joe accepted that as the entry price.
- Spent as **tributes** in chat (a viewer "pays tribute" with a message: minimum 10 Valor; the message is highlighted and shows the amount) and on subscriptions.
- No expiry. Not transferable between accounts. Viewers can't cash it out. Purchases are non-refundable except where the law or the refund policy says otherwise.
- Tributes obey chat rules: a tribute message that breaks banned-word or link rules is rejected before any Valor moves. A tribute to a channel that banned or blocked the viewer is refused.

### Store packs (App Store, Google Play)

Decided by Joe on November 18, 2026 (`docs/MOBILE.md`). The app sells Valor through the App Store and Google Play:

| Price | Valor |
| --- | --- |
| $0.99 | 100 |
| $1.99 | 200 |
| $4.99 | 500 |
| $9.99 | 1,000 |
| $19.99 | 2,000 |
| $49.99 | 5,000 |
| $99.99 | 10,000 |

- **No bonus.** Bonus Valor is a website perk. In the US storefront, store packs cost the same as the website's packs, with no upcharge; in other storefronts the store sets the local price. The product ids are `tv.sver.app.valor.100` to `tv.sver.app.valor.10000`, the same on both stores. The Valor amount comes from the server's pack list, never from the phone, and the app shows the store's own local price.
- **Economics.** The store keeps a fee, and the streamer still earns 0.8¢ per Valor, which is 80¢ per 100 Valor spent.
  - At a 15% fee (the reduced rate both stores offer smaller developers; Apple's needs enrollment in the Small Business Program), S.V.E.R nets about 84¢ per 100 Valor and keeps about 4¢ after the streamer's 80¢.
  - At 30%, it nets about 69¢, a loss of about 11¢ per 100 Valor spent.
  - **VAT.** Store prices include VAT, and the store takes its fee from what is left after the tax. A 99¢ price with 20% VAT leaves about 82.5¢, and a 15% fee leaves about 70¢. That is below the streamer's 80¢, so in VAT storefronts every pack loses money, and higher VAT rates lose more.
  - **Storefront decision:** packs go on sale first only in the US and in storefronts with no VAT or low tax. Joe picks them in App Store Connect and Play Console (`docs/STORE_SETUP.md`); the code doesn't choose. Opening a VAT storefront later means either accepting the loss or raising prices there, which would break "no upcharge". That is Joe's call. In a storefront without packs, the app says the packs couldn't load.
  - The ledger books store sales at the US list price (`usd:apple`, `usd:google`). The store's fee and taxes are reconciled later against the store's financial reports, the same way Stripe fees aren't posted today.
- **Link to the website, US only.** In the US storefront only, the app's Buy Valor section says "Bonus Valor packs are on sver.tv." and opens the website's wallet. Apple needs no extra permission for this in the US storefront. On Android, the link also needs `STORE_GOOGLE_US_LINK` turned on (default off). Turn it on only after Joe has enrolled in Google's US program for external links and the app makes the calls that program requires.
- **How a purchase is credited.**
  1. Before the store's purchase sheet opens, the app asks the server (`POST /api/me/wallet/store`). The server runs the same checks as card checkout: a verified email, the purchases switch, a known pack, the rate limit, then the under-13 refusal, parent or guardian consent and the $50 cap. It then holds that amount against the cap for 30 minutes and returns the account's store token.
  2. The app opens the store's purchase sheet with that token. The token is a random id with no personal data in it. It becomes Apple's app account token or Google's obfuscated account id.
  3. The app sends the purchase's transaction id or purchase token to the server. The server reads the purchase from the store's own API and credits the account the token belongs to. If the token belongs to a different account than the one signed in, that account gets the Valor.
  4. The app tells the store the purchase is finished only after the credit. Until then the store keeps handing the purchase back to the app.
- **What the pre-check can and can't do.** The pre-check stops our own app from opening a store sheet for a minor who is over the cap or has no consent. It binds only our app: the token stays the same for an account and isn't a secret, so the check can't stop a purchase made some other way. Two rules cover the rest:
  - A purchase with no token is never credited. It's refused and left unfinished, and Google Play refunds an unconsumed purchase on its own after 3 days.
  - A purchase that lands over the cap anyway (for example Ask to Buy approved days later) has already been paid, so it's credited and flagged: `over_cap` in its ledger detail, a warning in the server log, and a mark on the staff money page.
- **One $50 cap.** For accounts under 18, card checkouts, store purchases and store purchases the pre-check let through in the last 30 minutes add up to one $50 a month cap. A credited purchase replaces its hold.
- **Refunds.** Only Apple and Google can refund a store purchase. Buyers, and parents reporting a purchase made without their permission, ask the store. When the store refunds:
  - The Valor is removed in proportion to the refunded share (Apple's refund percentage, or the share of a Google purchase's quantity that was refunded). If it was already spent, the balance can go below zero, which locks spending. What that Valor paid creators is taken back, newest spend first, exactly as for a lost card dispute (`dispute_clawback`).
  - **Apple:** a refund notification makes the server re-read the purchase. Every hour the server also reads the last 2 days of Apple's notification history, so a missed notification is caught. If Apple reverses a refund, the Valor and the creators' earnings come back.
  - **Google:** a voided-purchase notification makes the server re-read that purchase. Every hour the server also reads Google's list of voided purchases for the full 30 days Google keeps; a purchase on that list is refunded even when Google can no longer show the purchase itself. A Google refund only ever grows; a later read never gives Valor back.
  - Ledger kinds: `store_purchase`, `store_refund` and `store_refund_reversed`. The staff money page lists store purchases and both refund kinds.
- **Notifications.** Apple and Google send purchase and refund notifications to `/api/store/apple/notifications/<secret>` and `/api/store/google/notifications/<secret>`, where `<secret>` is `STORE_NOTIFY_SECRET`. Any other path gets 404, and with the secret unset both endpoints are off. A notification's own contents are never trusted: it only tells the server which purchase to re-read from the store's API. A notification the server will never act on (an unknown token, a test purchase from someone not on the test list) gets 200, so the store stops sending it; a temporary failure gets 503, so the store tries again.
- **Test purchases.** App Review and testers buy in Apple's sandbox or as Google Play license testers, and those purchases cost nothing. The production server credits them only for accounts listed in `STORE_TEST_USERS`, posts them against `valor:test` so they stand out in the ledger, and credits at most `STORE_TEST_MONTHLY_VALOR` (default 2,000) per test account each calendar month (UTC). A test purchase over that limit is refused with "This account has used its test purchases for this month." and stays unfinished on the phone. Test Valor spends like any other Valor, and tributes from it pay real creators, so keep the list to the App Review demo account and accounts with no ties to any creator. A development server accepts only test purchases and refuses real ones, the same rule as live Stripe keys.
- **Configuration** (private env on the API host, never in the repo):
  - `APPLE_IAP_ISSUER_ID`, `APPLE_IAP_KEY_ID` and `APPLE_IAP_PRIVATE_KEY` (the contents of the `.p8` key file): all three or none. A partial set, or a key that won't load, stops the API at startup.
  - `GOOGLE_PLAY_SERVICE_ACCOUNT`: the Google Cloud service account's JSON key. If it's set but invalid, the API stops at startup.
  - `STORE_NOTIFY_SECRET`: the last part of both notification paths. A random value of at least 32 characters, using only letters, digits, `-` and `_`; anything else stops the API at startup.
  - `STORE_TEST_USERS`: S.V.E.R user ids, comma-separated, allowed to credit test purchases on production.
  - `STORE_TEST_MONTHLY_VALOR`: the monthly Valor limit per test account, a whole number (default 2,000).
  - `STORE_GOOGLE_US_LINK`: `true` shows the US link on Android; `false` or unset hides it. Any other value stops the API at startup.
  - With a store's keys unset, `/api/me/wallet` reports that store as off, and the pre-check and claims answer "Buying Valor in the app isn't available yet." Spending Valor in the app needs none of these.

## Engagement Valor

- A separate balance for each channel, earned by verified viewers in that channel only. No cash value; it can't be bought, transferred or spent elsewhere.
- Earned by real playback (playback leases, not open tabs) and by chatting, plus a one-time bonus for following. Rates live in the private tuning config with safe example values in the repo.
- Owners create rewards: name, cost, cooldown, per-stream limit, and optional text the viewer must enter. Built-in reward: highlight my message.
- Redemptions go to a Creator Studio queue where the owner or a moderator marks each done or refunds it. Refunds return the points.
- A channel ban freezes earning and spending in that channel.

## Co-streams (squad view)

On October 5, 2026, Joe brought co-stream viewing, invitations and shared chat forward into the Guilds step. Payment pooling and settlement still build with this module.

- A live owner invites 1 to 3 other live owners. When an invitee accepts, their stream joins the squad.
- The username field suggests channels as the host types, using the existing search that respects account visibility and blocks. Current members and pending invitees are omitted. Keyboard, mouse and touch selection fill the username; sending still requires the invitation action and the server rechecks eligibility.
- Live cards on Home, Browse and Up next say who a stream is co-streaming with ("Co-stream with Oak and Nova"), host first (Joe, December 26, 2026). A partner the viewer has blocked, or can't see for their age, is never named. It changes the card, never the order, and viewer counts stay separate.
- The squad page shows the streams side by side (stacked on phones). Viewers choose which stream they hear and whose chat they use; the others play muted.
- The host picks one of two modes when creating the squad:
  - **Separate:** each stream keeps its own chat, viewers, subs and tributes.
  - **Merged:** one shared chat for the whole squad. Money spent through the squad page while it runs (tributes, gift subs and the first month of new subs) is pooled and split equally among the members live at that moment; each member's share is then paid at their own tier split. Later renewals of a sub go to the channel the viewer picked.
- Each stream keeps its own viewer count and its own moderators. In merged mode, every member's moderators can moderate the shared chat, and a ban in any member's channel blocks that user from the shared chat. Shared-chat timeouts, bans, lifts and deletions appear in every member's Studio → Chat log; one given without a reason waits for review there like a channel one. A shared-chat ban is also a channel ban, lasting after the co-stream, in each member channel whose owner or moderator gave it (staff: the host's); lifting the shared ban lifts those channel bans too, never one the channel gave on its own ([LIVE_STREAMS.md](LIVE_STREAMS.md)). While a channel is in a live merged co-stream its own chat takes no new posts: a post there gets 409 with `squad`, the shared chat to switch to.
- Shared chat (November 20, 2026) shows every member's emotes, each marked with its channel (the host's wins a code two members share), each member's live polls, counters, Faction Rally, Surge and board updates, and each member's linked Twitch, Kick and YouTube chat from their time in it, badged with the member's name ([LINKED_CHAT.md](LINKED_CHAT.md); never in MAGNet). It is subscribers-only while any member's chat is, and followers-only until the latest member's ends. A sub badge there names its channel: the host's when the viewer subs there, otherwise the member channel they have subbed to longest. A ban, block or shared-chat restriction closes that viewer's open shared chat within about a second. An under-18 viewer's open channel or shared chat closes for good within seconds once it becomes mature-labeled (for example when a labeled guest joins), and their MAGNet chat stops showing the merged chat.
- Loyalty, Surge, faction credit and commands in shared chat (November 20, 2026; migration 0177): each line credits one member channel, never several: the one where the chatter has the most lifetime Engagement Valor, or the host's on a tie or when they have none. That channel gets the Engagement Valor for chatting (and pays a highlight), the faction influence, Surge participation and `!rally`, each under its usual rules (for example, only while watching that channel's stream), and the line's loyalty badge is that channel's. A Plays channel among the members counts game votes from shared chat. `!marker` adds a marker on every member stream the sender owns or moderates. `!commands` and counter commands use the host's first, else the first member (in join order) that has one; the bot's reply appears in the shared chat, not the member's own, and a counter changes only for the owner or a moderator of the channel it belongs to. Emote combos count the whole shared chat, whichever channel each line credits, and play on the stream of the member whose emote it is (the host's first). The shared chat's Rewards tab offers the credited channel's rewards (`credit` in `GET /api/squads/{id}/chat` and the socket's snapshot); Skills stay in each channel's own chat. MAGNet chat merged into a shared chat earns nothing there, as before.
- Any member can leave at any time (a request from someone who isn't in it changes and announces nothing); the squad ends when its host leaves or goes offline. Blocks and bans between members prevent invites.
- No video mixing or re-encoding: each stream is delivered exactly as in Module 3.

## Shine: charity streams and Good Works badges

Shine is S.V.E.R's recognition for doing good ("Let your light shine", Matthew 5:16). Part 1 ships in this module; Lights and Shine Moments come with Progression in Phase 2. Decided by Joe on October 3, 2026.

- **Charity streams:** a streamer marks a broadcast as a charity stream in Creator Studio and adds the charity's name and the link to the charity's own donation page. Viewers see a Shine banner on the stream with a "Donate to *charity*" button that opens the charity's page. **S.V.E.R never collects or holds charity money** in this module, which avoids the legal and tax work of handling donations. Collecting donations on S.V.E.R can come later as its own decision.
- **What a charity stream gets:** the Shine banner on the channel and watch page, a "Charity stream" label in browse and MAGNet reasons, and a short Shine entry on the channel's About tab after it ends. It does not change MAGNet's fair-turn rules or scoring.
- **Good Works badges:** after a charity stream, the streamer can submit the amount raised with proof (the charity's receipt or fundraiser page). Staff verify it in `/admin` and award a Good Works badge on the channel, showing the charity's name and the amount. Badges are permanent and audited; staff can revoke one if proof turns out false.
- **Rules:** only real registered charities (staff check during verification); the link must point to the charity or a recognized fundraising page for it; misleading charity claims are a Community Guidelines violation.
- **Staff approve each charity link first (Joe, October 17, 2026):** a link nobody has used before goes to staff (`/admin/shine`), and viewers see no banner, Donate button, "Charity stream" label or Beacon link until staff approve it. Staff approve the link together with the charity's name, which they can correct, and viewers always see that name, whatever a streamer types. Approval is once per link: after that it works at once for anyone who uses it, including a stream that's live when it's approved. Rejecting needs a reason the streamer sees in Creator Studio → Shine; withdrawing an approval stops the link at once, on Beacons already posted too. The streamer is notified either way.
- **Lights and Shine Moments (built October 10, 2026, Joe's answer to PROGRESSION.md Question 4; `lights.rs`, migration 0088):** a channel pins up to 10 of its own public clips and Highlights as Shine Moments on its page (Studio → Shine Moments; anything made private, held or removed drops off). Signed-in, verified viewers "Light it up": free, 3 a day, once per person per day, never yourself or across a block, with an optional 200-character message that follows the recipient's banned words and allows no links. The recipient gets a "Lights" notification and can hide any light. Messages stay public, and anyone who can see one except its giver can report it (Joe, October 17, 2026); staff removal takes the light off the page, and an overturned strike puts it back. Legacy charged Valor for lights and sold Beacon Mode (boosted visibility); both stay out: lights are recognition, not money, and nothing buys visibility.
- **Not included:** a single "Shine Score" ranking how good someone is. Legacy had one; it was dropped because it invites gaming.

## Payouts

Decided by Joe on October 3, 2026.

- **Payday every 2 weeks:** the streamer's whole available balance is paid out by standard transfer (arrives in about 2 business days). No minimum and no hold: earnings are available as soon as Stripe settles them. Joe kept this on December 22, 2026, over a proposed 5-day wait on card earnings.
- **Early Pay:** between paydays, a streamer can withdraw up to **75%** of what they've earned since the last payday, minus anything already withdrawn early. At most one Early Pay per day.
  - **Standard** (about 2 business days): free to the streamer.
  - **Instant** (minutes, to an eligible debit card): Stripe's 1% fee is paid by the streamer and shown before they confirm.
- **The 25% that stays until payday** covers refunds and disputes that arrive during the period. Whatever is left is paid on payday.
- **When Stripe's answer is unclear** (no response, a timeout, a Stripe-side error), a payout is never marked failed: it stays pending, still counted against the balance and the Early Pay limits, and the jobs loop finishes it after 5 minutes. It first asks Stripe whether the run's transfer exists (by its `sver_payout` metadata) and sends it again, with the same idempotency key, only if it doesn't. Only a definite refusal fails a run (October 16, 2026, after the money review).
- **Taxes:** S.V.E.R doesn't withhold taxes; streamers are independent creators, responsible for reporting and paying what they owe. Stripe may ask for their tax information during onboarding or later; finishing onboarding doesn't prove a full tax ID is on file. Corrected December 23, 2026: for Express accounts created the way ours are, Stripe's Connect tax-reporting guide says the platform files US 1099s, not Stripe. Which forms S.V.E.R files for 2026, and turning on Stripe's 1099 tools, wait on an accountant; until then the site promises no form. Creator Studio shows a reminder; an optional estimate of how much to set aside isn't built.
- S.V.E.R pays Stripe's standard payout fees (currently $2 per paid account per month plus 0.25% + 25¢ per payout).
- Stripe Chargeback Protection is turned on for Checkout payments (S.V.E.R pays its 0.4% fee). It reimburses fraud disputes only, up to its annual cap, and doesn't cover "cancelled subscription" or "not received" disputes or renewals outside Checkout.
- A dispute that isn't reimbursed reverses the streamer's share. If that share was already paid out, the streamer's balance goes negative and is recovered from their future earnings before the next payout or Early Pay.
- Guardian-owned payout accounts (ages 13 to 17) work the same way; payouts go to the guardian's account.
- Payout setup, Early Pay and payout history live in Creator Studio. Opening payout setup or the Stripe dashboard, where the bank account is chosen, needs a sign-in confirmed in the last five minutes and a fresh authenticator or recovery code, the same as the stream key (December 21, 2026).
- Earnings still owed to a deleted account are paid as one final payout before it is erased. Erasure waits until that payout is done.

## Before launch

- Terms of Service and a refund policy for paid features, reviewed by a lawyer.
- Stripe account in the company's name, with Connect enabled.

## Built so far

**Part 1: the ledger, payout setup, Purchased Valor and tributes.**

- The ledger (`ledger_transactions`, `ledger_entries`) is append-only, and the database rejects a transaction that doesn't sum to zero in each unit (`valor`, and `usd` in tenths of a cent). Each transaction has a unique reference (the Checkout Session, refund amount, dispute or chat message), so nothing posts twice.
- Creator Studio → Payouts creates a Stripe Connect Express account and sends the creator to Stripe-hosted onboarding (a guardian onboards for ages 13 to 17); once onboarding is finished the button opens the Express dashboard. A channel can receive tributes once the owner is verified, has authenticator 2FA and has finished onboarding.
- `/wallet` (the "Valor" link) shows the balance and the seven packs. Buying opens Stripe Checkout (expires after 30 minutes). Valor is credited only by the webhook. Buyers aged 13 to 17 need a one-time guardian confirmation and are held to $50 a calendar month, counting checkouts still open.
- Tributes: the chat's Tribute button attaches 10 or more Valor to a message. The message passes every chat rule (bans, blocks, timeouts, followers-only, banned words and links) before any Valor moves; the message and the ledger entries commit together. The streamer earns 0.8¢ per Valor.
- Refunds reverse Valor in proportion to the cumulative amount refunded; a chargeback reverses the disputed Valor and a won dispute restores it. A negative balance locks spending. When disputed Valor (November 10, 2026) or refunded Valor (December 21, 2026) was already spent, what it paid creators is taken back too, newest tribute or Valor month first, for as much Valor as the refund or dispute left the wallet short (`dispute_clawback`, listing the spends it took from); the buyer's balance stays negative, and a won dispute posts the earnings back. The buyer's wallet is read from the ledger, so this still applies after their account is erased.

**Configuration** (private env, never in the repo): `STRIPE_SECRET_KEY` (test keys only outside production; the API refuses an `sk_live_` key in development), `STRIPE_WEBHOOK_SECRET` (comma-separated when the platform and Connect endpoints have separate secrets) and optionally `STRIPE_API_URL` for tests.

**Webhook:** `POST /api/stripe/webhook`, signature-checked (5-minute tolerance). Events: `checkout.session.completed`, `checkout.session.async_payment_succeeded`, `checkout.session.expired`, `charge.refunded`, `charge.dispute.created`, `charge.dispute.updated`, `charge.dispute.funds_withdrawn`, `charge.dispute.closed` on the platform endpoint (a dispute inquiry, status `warning_*`, takes no money and reverses nothing; November 11, 2026), `invoice.paid`, `customer.subscription.updated` and `customer.subscription.deleted` on the platform endpoint (part 2), and `account.updated` on a Connect ("connected accounts") endpoint. Any other event from a connected account (one with `account` set) is recorded and ignored, whatever its metadata says. Every event's ID is recorded before processing; a failed or early event returns 503 so Stripe retries it.

**Part 2: subscriptions.**

- A channel page shows **Subscribe** once the channel can earn. Card subscriptions go through Stripe Checkout and renew monthly; each paid invoice extends the subscription to the end of its billing period and credits the streamer's share. Since Stripe API version 2025-03-31.basil an invoice's subscription and metadata are read from `parent.subscription_details`, and its payment from Invoice Payments.
- One month can also be paid with Purchased Valor (499, 999 or 2,499 Valor), at 0.8¢ per Valor to the streamer. A viewer with an auto-renewing card subscription upgrades it (charged now, prorated) or cancels it (benefits run to the end of the paid month).
- The streamer's share follows their creator tier (Scout 65% until the weekly check in part 4 promotes them); the split is applied to card subscriptions and card gifts.
- Gift subs: one month to a named viewer, or 5, 10 or 20 to random signed-in chatters from the last day who allow gifts (a setting on `/wallet`, default on). Gifts never go to the gifter, the owner, someone banned or blocked, or someone with an auto-renewing subscription there. Card gifts reserve their recipients at checkout and grant them when Stripe confirms the payment.
- Badges show months subscribed (1, 3, 6, 9, 12, then each year). Each tier has 5 subscriber-emote slots on top of the 10 open emotes; only subscribers of that tier or higher (and channel roles) can send them. Owners and moderators can switch on subscriber-only chat.
- Refunds and disputes of subscription payments and card gifts reverse the streamer's share in proportion; a full refund of a subscription payment also ends its benefits. A subscription payment lost to a dispute ends its benefits and renewal the same way, a dispute reverses only what refunds haven't already reversed, a $0 trial invoice (keeping a gifted month) never changes the tier, and a subscriber can cancel renewal on a channel that is suspended or pending deletion (November 10, 2026; from the wallet, December 23, 2026).

**Part 3: Engagement Valor and channel rewards.**

- Verified viewers earn in each channel separately: watch points for each interval of real playback (a lease that viewer integrity counts, on a live stream), chat points at most once per cooldown, and a one-time follow bonus that refollowing never repeats. Rates come from `ENGAGEMENT_TUNING_FILE`; `config/engagement.example.json` holds the safe defaults.
- Channel rewards (Creator Studio → Rewards, up to 49 plus the built-in one): name, cost, cooldown, per-stream limit, and optional text the viewer must enter (one line, under chat's rules for hidden and piled-up characters). The built-in "Highlight my message" is paid inside the chat message, so nothing is spent unless the message passes every chat rule.
- Redemptions wait in the Studio queue; the owner or a moderator marks each done or refunds it, which returns the points. Retried redemptions are idempotent by request ID.
- A channel ban freezes earning and spending in that channel.

**Part 4: creator tiers, payouts, pooled co-stream money and Shine.**

- Creator tiers are checked every Monday at 00:01 Eastern (once per week, recorded in `support_runs`) against the last 90 days: streams, stream hours, average Trusted viewers (integrity snapshots), followers, active subscribers, unique Trusted viewers (recorded once a minute while live) and days active. A streamer moves to the highest tier whose every requirement is met; tiers never go down, and a pause staff set on an integrity case holds promotion until they lift it. The tier sets the split for card subscriptions and gifts (65/70/75/80%) and shows as a badge on the channel and the player card. Creator Studio → Payouts shows progress toward the next tier.
- Payouts: payday every 2 weeks (Fridays at noon Eastern, from October 9, 2026) transfers each creator's whole available balance to their Express account. Early Pay withdraws up to 75% of what was earned since the last payday, less earlier Early Pay, once per Eastern day: standard (free) or instant (an instant payout from the Express balance; the 1% fee is withheld, and refunded if the instant payout isn't available). Pending payouts count against the balance; ledger entries post only after Stripe accepts the transfer. Staff can hold payouts on an integrity case, while it is open or when they close it as actioned: payday skips the creator and Early Pay is refused (Studio → Payouts says payouts are on hold) until staff lift the hold, which is audited. A case that holds payouts or pauses promotion is kept past the usual one-year retention until staff lift it. A negative balance is recovered from later earnings before anything is paid.
- Merged co-streams: tributes in the shared chat, Valor months and gifts bought through the squad page are split equally among the members live then (members who can earn); a card subscription's first month is split equally and each part paid at that member's own tier split (renewals go to the chosen channel). Each payment stores its shares, so refunds and disputes reverse exactly.
- Shine: Creator Studio → Shine sets a charity and its donation page (https only). A live stream with a charity gets a charity stream record, written when the broadcast goes live or when the charity is saved during one (never on a channel view); the channel shows a Shine banner with a donate link, browse cards and MAGNet reasons say "Charity stream", and past charity streams are listed. After the stream ends the streamer submits the amount raised with a proof link; staff verify it in `/admin/shine` into a Good Works badge (charity and amount), reject it, or later revoke it, each with an audited reason.

**Live cutover (October 6, 2026):** test-mode payment data was cleared, live webhook destinations replaced the legacy billing webhook, and legacy creators' connected accounts were imported from the restored legacy backup (`Wallet.stripeAccountId`), so they don't onboard again.

## Done when

An eligible streamer finishes payout setup; a viewer subscribes at each tier by card and by Valor, gifts subs, buys Valor and pays tribute; every transaction balances in the ledger and survives webhook retries, refunds and chargebacks; a streamer creates rewards and fulfills redemptions; a charity stream shows its Shine banner and donate link, and staff verify a submitted amount into a Good Works badge; a squad of up to 4 streams plays together in both modes, and merged-mode revenue splits correctly; weekly tier checks promote streamers and change their split and VOD retention; a payday payout and a standard and instant Early Pay (capped at 75%, once a day) reach a Stripe test account, and a dispute after payout is recovered from later earnings.
