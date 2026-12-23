# Creator storefronts: one booth, three ways to sell

Joe's plan of December 4, 2026, checked the same day against this repo, the legacy `S-V-E-R/Website` and `S-V-E-R/Core` repos, and Fourthwall's, Stripe's and the IRS's published docs. Corrections from that check are already applied here. Joe's decisions so far: a **10% platform fee**, a **$3 minimum price**, the official store on Fourthwall, and cosmetics priced only in a new earned balance. On December 5: no Renown welcome grant, merch and the store link show to everyone, and the mall lists every creator's products so buyers can find merch without visiting a channel.

**Status:** specified; Joe started phase 1 on December 5, 2026. It isn't one of the nine modules. His phase 1 decisions that day:
- The official store link is built behind a setting and stays hidden until S.V.E.R's Fourthwall shop exists.
- Uploads are scanned by ClamAV (`clamd`) running on the server beside the API.
- Stripe Tax isn't set up on the live account yet, so store sales stay switched off until tax registration is done.

**What it revives:** the Profiles triage archived the legacy shop and storefront tabs ([PROFILES_PARITY.md](PROFILES_PARITY.md)). Booths bring them back as their own feature. Module 2 stays closed.

## The shape

Every creator gets a booth at `/store/{username}` that shows three kinds of product. Digital goods and commissions go through S.V.E.R checkout and the S.V.E.R ledger. Merch comes from the creator's own Fourthwall shop and checks out there.

| | Digital goods | Commissions | Merch |
| --- | --- | --- | --- |
| Seller | S.V.E.R; the creator is paid through Connect | S.V.E.R; the creator is paid through Connect | Fourthwall, from the creator's own shop |
| Checkout | S.V.E.R cart, Stripe Checkout | S.V.E.R cart, Stripe Checkout | Fourthwall's hosted checkout, one per shop |
| Sales tax | S.V.E.R, through Stripe Tax | S.V.E.R, through Stripe Tax | Fourthwall |
| Refunds | Final sale unless the file is broken or not as described | Automatic if not accepted; disputes by S.V.E.R's rules | Fourthwall's policy |
| Payout | Biweekly payday | Biweekly payday after the buyer confirms | Fourthwall pays the creator monthly |
| Creator sees it in | Studio → Payouts, itemized | Studio → Payouts, held then payable | Studio → Payouts, "paid by Fourthwall", display only |
| S.V.E.R earns | 10% | 10%, plus an optional buyer fee | Nothing, except Fourthwall referral rewards |

Fourthwall is the seller of record for merch, so S.V.E.R carries no shipping, returns or physical-goods liability. The cost is two checkouts when a buyer wants both merch and a digital item.

## Who can sell and who can buy

- **Sellers:** the same rule as earning today (`support::can_earn`): verified, authenticator 2FA, finished Stripe onboarding. Under-18 creators only through guardian-owned accounts. US sellers only at launch (see Tax).
- **Buyers at S.V.E.R checkout:** signed in and verified (`profiles::signed_in` and `profiles::ensure_verified`, which every checkout handler calls before the gate), then the existing `card_gate` in `support.rs` ([SUPPORT.md](SUPPORT.md)): nobody under 13, and for ages 13 to 17 and accounts with no date of birth, a one-time guardian confirmation and the $50 monthly cap. The cap counts booth orders and open booth checkouts with Valor and subscriptions. It counts pre-tax amounts, since tax isn't known when the checkout starts.
- **Merch buyers:** merch and the store link show to everyone, signed in or not, at any age (Joe). S.V.E.R can't enforce the guardian rule or the cap on Fourthwall's checkout, so a merch purchase is between the buyer and Fourthwall under Fourthwall's terms, and merch doesn't count toward the $50 cap.

## Digital goods

| Need | How |
| --- | --- |
| Storage | The private recording store (the `videos` storage), kept apart from public profile media: uploads land in `store-uploads/`, files that pass the checks live under `store/{product}/`. The S3 client in `media.rs` does the uploads (`presign_put`). The upload link doesn't enforce the 100 MB limit: the server checks the size after the upload. |
| Delivery | The ticket-and-stream pattern of `videos/delivery.rs`: the API mints a short-lived sealed ticket (`security::seal` with its own purpose, as `videos::ticket` does) and streams the file with HTTP Range support. The download limit is checked, and one `download_events` row written, when a ticket is minted, not on each file request, because Range turns one download into many requests. Delivery refuses a revoked entitlement and any version whose scan isn't clean. A Library page lists purchases and re-downloads. |
| Upload checks | Size limits, SHA-256, magic-byte checks (pattern: `media::sniff`), a malware scan and zip inspection that rejects executables and scripts in overlay packs. The scanner, zip inspector and quarantine state are new work. Scanning runs in its own lease-based worker modeled on `videos/worker.rs` (its own `*_jobs` table, `FOR UPDATE SKIP LOCKED`, its own loop in `main.rs`), not in the 30-second `jobs::tick`. |
| Stolen assets | An indexed SHA-256 across every seller's files blocks exact copies. Near-copies of images can use `media::frames::image_hash` on PNGs and previews, sent to staff review. That needs a policy decision, and it won't catch zips, fonts or cropped copies. |
| Versions | Each product keeps file versions, and buyers get updates. |
| Listings | Title, stable slug, previews (images, short video), file types, compatibility (OBS, S.V.E.R overlays) and a license: personal, on-stream or commercial. |
| Pricing | Fixed price, or pay what you want above a minimum. The site-wide minimum is **$3** (Joe). |
| Native extras (later) | One-click install of S.V.E.R alert themes, overlay widgets and CrowdSync board packs. |

Refunds: final sale unless the file is broken or not as described. Staff refund one order line from a new per-line action in `/admin/money` (today's action refunds whole payments only); see Money.

**Access after removal:**
- A refund, or a chargeback that is lost or accepted, revokes that line's entitlement.
- A creator unlisting a product, or a closed or suspended booth, keeps buyers' access to the last version that passed its scan.
- An upheld DMCA notice, a Take It Down removal or a malware finding revokes every entitlement to the affected version and blocks its download. Whether buyers are refunded then is a policy question (Lawyer).
- Store orders and lines are never cascaded on account erasure. They follow `checkout_sessions` (`ON DELETE SET NULL`) and keep a snapshot of the seller and product title, so tax, refund and dispute records survive. A new `store` step in `profile_jobs::erase` deletes the erased buyer's entitlements and download events. Whether sold files stay downloadable after the seller is erased is a policy question (Lawyer); until then, store files are kept out of the `media_objects` owner deletion.

## Commissions

1. **List:** the creator sets price, what's included, turnaround time, revisions and open slots.
2. **Pay:** the buyer pays up front with a brief and reference files.
3. **Accept:** the creator accepts within 72 hours, or the buyer is refunded automatically.
4. **Deliver:** files are delivered through S.V.E.R, with the revisions the listing allows.
5. **Confirm:** the buyer confirms, or it confirms itself after 7 days.
6. **Pay out:** the creator's share moves from held to earnings and goes out on the next payday.

- **Disputes (policy needed):** the buyer can open one before confirmation. Staff decide from the order thread, which is kept while a dispute is open. The policy still needs: what counts as delivered, revision limits, partial refunds, and repeat-offender limits on both sides (counted from dispute records).
- **Slots:** `slots_open` is how many commissions can be in progress at once. A slot is held by a line for that product in an open store checkout (a checkout stays open 31 minutes), and by a `commissions` row in requested, accepted, delivered or disputed status. It is freed when the checkout expires, or the commission is confirmed or refunded. Starting a checkout takes `ledger::lock` on `commission-slots:{product_id}` for each commission in the cart, in id order, and refuses the product once the held count reaches `slots_open`. A full listing shows as closed. Paid checkouts don't count: their status never changes after payment, and the order is already counted through its `commissions` row.
- **When a creator can't sell:** if a creator loses `can_earn` (2FA removed, Stripe onboarding incomplete, a deletion request) or has an active account ban, the booth stops taking commission orders, the creator can't accept, and unaccepted commissions refund at once. Accepted commissions still finish for a creator who only lost `can_earn`. A banned creator can't deliver (`bans::blocked_write`), so their accepted, undelivered commissions refund when the ban starts. Delivered ones keep their confirm and dispute windows. Released money is ordinary earnings: a staff hold (`integrity_cases.hold_payouts`) holds it at payday, and a ban doesn't, because balances already earned stay owed ([SUPPORT.md](SUPPORT.md) "Who can earn").
- **Deletion:** at a deletion request, undelivered commissions refund, and delivered ones confirm or are decided by dispute as usual inside the 14-day grace period. `payouts::settle_before_erasure` returns false while the account has an open commission, as seller or buyer, or a non-zero `usd:held:{creator}` balance, so the final payout includes every release.
- **Holding money:** S.V.E.R already charges on its own account and pays creators by transfer on payday (`payouts.rs`), so a commission is held only in the ledger, not at Stripe. Stripe sets no maximum time between a charge and a transfer, and it has no escrow. The money sits in the platform balance, refunds come out of it, and card refunds stay pending up to 45 days if the balance is short. Pick the windows above for buyers' sake, not for a Stripe limit.
- **Card disputes:** S.V.E.R is merchant of record, so its balance is debited first. Before release, the reversal comes out of held and the commission can't release; after release, it comes out of the creator's earnings and is recovered from later earnings, as [SUPPORT.md](SUPPORT.md) describes. See Money for how.
- **Wording (lawyer):** call it a held or protected payment, never escrow. A lawyer checks the wording and the money-transmitter question.

## Merch through Fourthwall

| Piece | How |
| --- | --- |
| Connect | A S.V.E.R Fourthwall app. Creators connect with OAuth from a new Studio → Merch page (`/studio/merch`, in the Earnings group). Apps installed on other creators' shops must be published, which means Fourthwall review first: a description, Learn More URL, icon, demo video and support email, with no generative art. Review has no published timeline, and Fourthwall's two sources disagree on whether to submit through developer settings or Discord. |
| Booth products | S.V.E.R syncs each shop's products and collections and stores their title, image, price and link, so the mall can search them. Add-to-cart goes to that shop's Storefront cart and hosted checkout. |
| Orders | Webhooks verified with `X-Fourthwall-Hmac-Apps-SHA256` (the app's HMAC key, not the shop's webhook secret) and stored in a `fourthwall_events` table that mirrors `stripe_events`. A reconciliation job polls each shop's Orders API (`order_read` scope, `updatedAt` filter) and upserts by order id, so a missed or early `ORDER_UPDATED` can't double-count. Cancellations come from order status. It stays under 100 requests per 10 seconds per shop. |
| Studio line | A Merch line labeled "paid by Fourthwall": display only, never in the ledger or payday. Fourthwall's order has no profit field (`amounts` is subtotal, shipping, tax, donation, discount, gift cards and total). Each order shows estimated profit, the sum of item `price − cost` less the order discount, labeled "estimate, before Fourthwall fees"; if an item has no cost, it shows the item subtotal labeled "sales, not your earnings". Never `amounts.total`, which includes shipping, tax and donation. Period profit totals can come from the Reports API (`analytics_read` scope). |
| Alerts | `ORDER_PLACED` emits a new private channel event kind through `events::emit`. That needs the kind in `events.rs` `PRIVATE` and the [DEVELOPER_PLATFORM.md](DEVELOPER_PLATFORM.md) topic list (so Studio, the OBS dock, apps, webhooks and the automation bridge can subscribe), in `overlays.rs` (`KINDS`, `alert_of`, defaults, settings validation) and in `bot.rs` (`EVENTS`, `Event`, the line tables, `drain`). It also needs a migration widening the `stream_activity` kind check (0142) and `bot_events_kind_check` (0087); without it, `emit` fails on the activity insert and rolls back the webhook's transaction. A Fourthwall buyer isn't a S.V.E.R account, so the name goes under `from` (which `overlays::alert` already falls back to), not `user`, and the username block filter in `events.rs` doesn't apply. The name and any message are checked against the channel's banned words and link rule before emitting, and dropped (the alert says "Someone", with no message) if they fail or the booth's "Anonymous" setting is on. `alerts.rs` is only for a "you made a sale" notice to the seller. Alerts can stay webhook-only, since a missed alert does no harm. |
| Legal | Booth pages that list merch name Fourthwall as the seller and link its Merchandise Terms and privacy policy. |
| Limits | Product creation is limited to 5 a minute per shop. Free shops get 50 listings and Pro shops 500 (active and hidden count, archived don't). There's no API for price edits, refunds or payouts. |

**Referrals:** every Fourthwall account has a referral link from signup. The rewards are tiered:

| Tier | Unlock | Reward per referred creator |
| --- | --- | --- |
| General Referrer | Signup | $10 after their 3rd sale, at most 3 referrals |
| Standard Affiliate | $100 profit | $5 at signup plus $10 after 3 sales, no cap |
| Affiliate Plus | $1,000 lifetime sales (help center) or profit (marketing page), or 50 referrals | 10% of physical product costs for 12 months, plus $10 shop credit (up to 20 a month) |

New creators without a shop sign up through S.V.E.R's link, then connect. The referral covers new accounts only. The flow discloses the referral. S.V.E.R starts routing creators through it once its own shop reaches Affiliate Plus, after confirming with Fourthwall that a platform may do this at scale.

## The official S.V.E.R store

S.V.E.R's own Fourthwall shop sells crest and faction merch and keeps the margin. It launches in phase 1, and its sales unlock Affiliate Plus. It replaces the store design in [MERCH.md](MERCH.md):

1. No print-on-demand vendor behind S.V.E.R's Stripe Checkout. That drops MERCH.md's ledger rows, vendor API, order emails and Settings → Orders.
2. Launch moves from Phase 4 to phase 1 here.
3. Fourthwall checkout can't apply MERCH.md's under-18 guardian rule or $50 cap. The store is linked, not embedded, and the link shows to everyone; Fourthwall's terms govern who can buy.
4. Creator merch is creators' own Fourthwall shops, not a revenue split by creator tier.
5. MERCH.md's rule stays: buying merch never changes faction influence, MAGNet, tiers or progression.

Before launch: Joe signs Fourthwall's terms, and a lawyer updates the Terms of Service, privacy policy (addresses go to Fourthwall) and refund policy.

## Phase 1 progress

**Built (API):**
- Booths: `GET`/`PUT /api/me/booth`. Opening one needs the earning rule (`support::can_earn`).
- Listings, from draft to listed or unlisted: `/api/me/store/products`. Slugs are fixed, and up to 6 preview images are stored at setup-photo sizes.
- File versions. Browsers upload to `store-uploads/{file}` in the private recording store; only a file that passes is copied to its own key under `store/{product}/`, so what's served is what was checked. A listing with an open report can't be deleted (it can be unlisted). Up to 20 versions per listing, not counting rejected ones.
- The scan worker (`store::scan_one`, its own loop in `main.rs`). In order, it checks size (100 MB), file type and that the file name's extension matches it, a ZIP hidden after another type, and ZIP contents (programs, scripts including OBS Lua ones, disk images, nested archives, unsafe or mismatched names, a directory whose size, counts and offset disagree, encryption, ZIP64). Storage and clamd failures are retried 5 times, then the file is rejected. Then it sends the file to clamd with INSTREAM (`STORE_CLAMD_ADDR`), and last refuses exact copies of another booth's files.
- Private objects are deleted through a queue (`store_file_deletions`, drained by `store::maintain` in the same loop): staged uploads, deleted listings and erased accounts. Take It Down removes a listing's preview image.
- Public booth and item reads: `GET /api/store/{username}[/{slug}]`.
- `store_product` reports, with staff removal and restore.
- The "Store sales" switch, seeded off.

**Built (web):**
- Studio → Store (`/studio/store`, under Earnings): open or close the booth, create listings, edit them, add preview images, upload file versions with progress, watch the checks finish, and delete a listing.
- The booth page `/store/{username}` and the item page `/store/{username}/{slug}`. Both wear the owner's faction, have share links and previews, and the item page has a report button. They say checkout isn't open yet.
- `store` is in `STATIC` in `proxy.ts`, and a `store` branch sends old or miscased names to the current booth (302 during a rename hold, 308 for casing).

**Next:** cart, Checkout and the ledger; Library downloads; line refunds; the official store link. The `/store` mall page and booth sitemap entries need their own API reads; product JSON-LD comes with Checkout, once there is an offer to describe.

**Server setup before uploads open:** install ClamAV's `clamd` and `freshclam` on the API host, set these in `clamd.conf`, then set `STORE_CLAMD_ADDR=127.0.0.1:3310`: `TCPSocket 3310`, `TCPAddr 127.0.0.1`, `StreamMaxLength 100M`, `MaxFileSize 500M`, `MaxScanSize 1000M` and `AlertExceedsMax yes`. The last one is required: without it clamd skips what is past its limits and still answers OK, so a pack that unpacks too large would count as clean. With it, such a pack is refused. Until then, production refuses store uploads (503). On S3, add a bucket lifecycle rule that expires `store-uploads/` after 2 days, for uploads that were started and never finished. The API deletes a finished or refused upload itself, 20 minutes later, when its upload link has expired.

**Not built yet:** checking that a seller is in the US. No seller country is stored today; Checkout will read it from the Stripe account. Booth reports (a booth has no text of its own yet).

## Booths, the mall and sharing

| Feature | How |
| --- | --- |
| URLs | `/store/{username}` for a booth and `/store/{username}/{item-slug}` for an item. Item slugs are set at creation and never change. `store` is already reserved in `reserved.rs`; it also has to be added to `STATIC` in `apps/web/proxy.ts`, or every request wastes a channel lookup and sign-in can't return the buyer to the page. A booth is keyed by its owner, but the proxy's rename and casing redirect only resolves the first path segment, which `STATIC` skips. So `proxy.ts` gets a `store` branch: for `/store/{username}[/...]` it resolves the second segment through `GET /api/channels/{username}/resolve` and redirects with the existing `to()` (308 to the canonical casing, 302 no-store to the new name during a rename hold), still setting `x-sver-path`. Old booth links redirect only while the 30-day rename hold lasts; after that someone else can claim the name. Short links are the durable form. |
| Mall | `/store` lists products from every booth, so a buyer can find a creator's merch without ever watching them or visiting their channel. Search covers digital goods, commissions and every connected shop's merch (from the stored product sync), with kind and faction filters. Results are products, each linking to its item page and its booth. The official S.V.E.R store connects like any shop and has its own section. Every booth links back to the mall and the official store. Order is organic only. Design reference: the legacy `src/modules/pod-store` (CreatorStorePage, MarketplacePage, FactionFilter, StoreSetupWizard, PricingStep, cart) and the legacy storefront module (below). |
| Short links | Not `/s/`, which is a permanent channel alias in `proxy.ts`, as are `/u/` and `/@`. Use a segment of one or two characters (no username can be that short), added to `RESERVED` and `STATIC`, or a separate short domain. Joe picks. |
| Previews | Open Graph and Twitter tags (image, price, creator, faction), with the canonical URL, following `channelMetadata` in `lib/channel.ts` and the clip previews. |
| Share button | Reuse `components/ShareButton.tsx` with `networks`, which already gives a prefilled X intent, a Reddit link and a Discord copy-link button. Item shares carry `?ref=` for a signed-in sharer, as videos and Beacons do today (`lib/share.ts`). Discord unfurls the link from the preview tags. |
| Chat unfurl | A first-party booth or item link in S.V.E.R chat shows a small card, even where outside links are blocked: an item shows image, title and price; a booth shows its name, the pinned or first few products and a Visit store button. Rate-limited. |
| Live pin | One product pinned under the player while live, with a share button (`booths.pinned_product_id`, kept between streams and cleared when the product is hidden or removed). `!shop` replies with the channel's booth short link (and the pinned product while live), which the chat unfurl shows as the booth's shop card; from the booth, the mall and the official store are one click away. A channel without a booth gets the mall link. Add `shop` to `BUILT_IN` in `commands.rs` so new custom commands can't take it. A channel that already has a custom `shop` to advertise its own things keeps it (Joe), and the built-in stays silent there (it checks `chat_commands` first, as the custom lookup does, including shared chat); Studio → Commands tells those creators the built-in takes over if they delete theirs. Reference: legacy `src/components/dashboard/StreamProductPinPanel.tsx` and `src/components/watch/StreamProductBanner.tsx`, which used `/api/storefront/me/stream-pin`. |
| Attribution | `ref` records who shared (creator, viewer or stream), for analytics only. Shares never change mall order and never earn money or influence. |
| Traffic sources | A `store_visits` table beside `watch_visits` (`watch_visits` needs a broadcast). It uses the same source list and `referrer_host()`, plus `utm_source`, `utm_medium` and `utm_campaign`: totals only, 90-day retention, no raw IPs or full referrer URLs. Shown in Studio → Analytics and Raven's Eye. |
| QR codes | Booth or item QR codes, PNG and SVG, pointing at the short link. |
| Embeds (later) | An item card at `/embed/item/{id}`. Only video and clip embeds exist today (`/embed/{id}`); channel embeds are only planned. |

**Legacy prior art:** besides the Printful pod-store, the legacy Website had a creator storefront for digital and service products with orders, stats and limited downloads: `src/lib/api/storefront-dashboard.ts`, `storefront-public-client.ts`, `src/app/(app)/dashboard/storefront`, `src/app/(app)/[username]/storefront` and `/api/storefront/*` in `S-V-E-R/Core`. Its 10% fee is `COMMERCE_PERCENT: 10` in `vendor/shared/src/constants/platform.ts`. It's a reference only, re-implemented here, never imported.

## Rules and safety

- **Content policy** for listings and a report button on every listing and booth. That means `store_product` and `booth` in `safety.rs` `TARGETS` with target, owner, current-content, removal and restore functions in the store module (pattern: `lights.rs`), and a migration widening `reports_target_type_check`.
- **IP takedowns** go through the existing DMCA flow in `videos/copyright.rs`: a listing column on `copyright_cases`, a wider target check, item links accepted, and hide and restore for listings. Upheld notices count toward the existing repeat-infringer rule (3 upheld in 12 months), not a separate store rule.
- **Take It Down** covers listings by adding a listing kind to `take_down.rs`.
- **Kill switch:** a "Store sales" emergency switch in `switches.rs` pauses new checkouts.
- **Mobile:** no booths in app v1, and no buy buttons or links to buy anywhere in the app ([MOBILE.md](MOBILE.md)). Showing booths later needs a MOBILE.md decision.

## Factions

Not decided. PR #393 (open, unmerged) would count paid support toward the creator's faction: once per supporter per channel per UTC day, only if the buyer was Trusted-watching that live broadcast when paying, never by amount. If it merges, digital goods and commissions could count the same way through `factions::support`, which means off-stream booth purchases earn nothing. Merch never counts (MERCH.md). A booth-created Fourthwall cart can carry metadata onto the order (`OrderV1.metadata`), but whoever creates the cart sets it, so it is no proof of the buyer and never counts toward influence. Until Joe decides, purchases earn no influence.

## Money

**Ledger:** a store checkout is a `checkout_sessions` row with a new `store` kind (the check was last widened in `0111_ad_network.sql`) and its own `checkout_pairs` arm. The arm builds its pairs directly, as the `wall` and `ad` arms do, because `share_pairs` hard-codes `usd:stripe` → `usd:sales` and `usd:earnings:*`:

- Prices are tax-exclusive. `amount_cents` holds the pre-tax total (prices plus any buyer fee). `paid()` today rejects a checkout whose `amount_total` differs from `amount_cents`, so the store arm checks `amount_subtotal` instead and records `total_details.amount_tax` on the order and on each line.
- The pre-tax charge posts `usd:stripe` → `usd:store`, a new revenue account so store income shows on its own. The tax posts `usd:stripe` → `usd:tax:sales`, a liability paid down when S.V.E.R remits. Tax is never revenue or part of the fee remainder.
- The creator's share posts `usd:platform` → `usd:earnings:{creator}`. For a commission, it posts to `usd:held:{creator}` instead, inside the same transaction (as `ad_purchase` posts to `usd:ads:prepaid:{campaign}`). On confirmation, `commission_release` moves whatever refunds and disputes have left of that commission's share from held to earnings.
- S.V.E.R's fee is the remainder, never posted on its own, as with subscriptions and tributes.
- The buyer fee is a line in the same transaction.

**Refunds are per line.** `refunded()` and `disputed()` reverse every pair of a payment in proportion. Reused as they are, one line's refund would claw back from every creator in the cart, and the console refunds only whole payments. So:

- A line refund (staff, the automatic refund of an unaccepted commission, a dispute decision) first records a `store_refunds` row: the order line, and cents including that line's tax and any buyer fee. Then it calls Stripe `refunds` with that `amount`, idempotency key `store-refund-{id}` and metadata naming the line.
- `refunded()` hands `store` checkouts to a `store::refunded` hook, as it already does with `adnet::refunded`, and never posts its proportional reversal for them. The hook matches the rise in the charge's `amount_refunded` against the recorded line refunds (the `ad_campaigns.refund_cents` pattern) and reverses only those lines. A refund nobody recorded, such as one made in Stripe's dashboard, is spread over the lines not yet refunded, in proportion.
- A chargeback covers the whole charge, so `disputed()` hands off to `store::disputed`, which reverses each line in proportion.
- Each reversal takes the creator's share from wherever it sits at the time. Before release, that's `usd:held:{creator}`, and the same transaction marks the commission refunded or disputed so release skips it (an open chargeback blocks release until it's won). After release, it's `usd:earnings:{creator}`, which may go negative and is recovered from later earnings, as with disputes today. A won dispute posts back where the money came from.

**Kinds:** `store_purchase` (matching `gift_purchase`, `wall_purchase` and `ad_purchase`) and `commission_release`. The store hooks post the existing `refund`, `dispute` and `dispute_won`.

**Open data:** a separate monthly `store_cents` metric in `open_data.rs` (store sales less refunds, like `wall_cents`). Store kinds stay out of `creators_cents` and `platform_cents`: their query reads Valor for unlisted kinds and counts only `usd:earnings`, so a held commission would show as S.V.E.R's money.

**Fee:** a constant `STORE_FEE_PERCENT = 10` in code, in the style of `payouts::INSTANT_FEE_PERCENT`. Each order line stores its split at sale time, as `sub_invoices.share_tenths` does, so a later change never rewrites past sales. Booths have no fee column, and there's no Pro tier or paid placement.

**Stripe Tax** is new work: register, set the platform's tax registrations, send `automatic_tax[enabled]=true` and the digital-goods and services tax codes on the store Checkout, and collect the billing address. It costs 0.5% of each order where S.V.E.R is registered.

**Studio:** creators have no itemized earnings view today. `/studio/payouts` shows one balance, the next payday, Early Pay and payout runs. Booths need an earnings-by-source endpoint and list there: sales, held commissions, and the display-only Merch line.

**Illustrative sales** (domestic card at 2.9% + $0.30, S.V.E.R absorbing fees; "with tax" adds Stripe Tax at 0.5% and Express payout volume at 0.25% of the creator's share):

| Sale | Buyer pays | Card fee | S.V.E.R gross | Net, card only | Net, with tax |
| --- | ---: | ---: | ---: | ---: | ---: |
| $20 overlay pack | $20.00 | $0.88 | $2.00 | $1.12 | about $0.97 |
| $3 overlay (the minimum) | $3.00 | $0.39 | $0.30 | -$0.09 | about -$0.11 |
| $50 commission + 5% buyer fee | $52.50 | $1.82 | $7.50 | $5.68 | about $5.31 |

- International cards cost 1.5% more, plus 1% for currency conversion.
- Connect also charges $2 per creator per month with a payout and $0.25 per payout. That cost is shared with subscriptions and tributes, but for a creator whose only income is a few small sales, it outweighs the fee.
- At a 10% fee, break-even is about $4.23. **Joe chose $3 knowing the smallest sales lose a little.**

**Official store example:** a $30 tee with a $12 product cost earns an $18.00 margin. Fourthwall's processing fee of 2.9% + $0.30 on the whole order leaves about $16.83, less 2.9% of shipping and tax. International cards and PayPal cost more.

**Referred creator example:** a $30 tee with a $12 product cost from a shop on Affiliate Plus pays S.V.E.R $1.20 for the first 12 months.

**Principle:** creators never pay for exposure. No paid placement, featured spots or boosted ranking.

## Cosmetic marketplace

S.V.E.R sells looks, never reach. Cosmetics cost only the new earned balance (working name **Renown**). They are never sold for cash and never touch ranking, MAGNet, influence or money ([ACHIEVEMENTS.md](ACHIEVEMENTS.md)). Purchased Valor (creators' money), Engagement Valor and Ad Valor are unchanged.

| Item | Shows on | Rules |
| --- | --- | --- |
| Titles | Under the name on the user card, profile and chat hover | Catalog titles first. Custom titles later, through the banned-word filter and staff review. They must look different from the faction rank titles ([PROGRESSION.md](PROGRESSION.md) section 2). |
| Name colors | Chat name, user card | WCAG AA on every theme. No silver (supporters), and no color close to a faction's (Myria ember, Aetheron violet, Glint gold), so a name never reads as another faction. Faction color stays the default and the crest always shows beside the name. This amends ACHIEVEMENTS.md ("always in your faction's colors") and DESIGN.md's chat-name rule, which the supporter silver name already overrides; update both when this ships. |
| Frames | Avatar on profile, user card, chat | Code-drawn only: no image frames, no glows ([PROFILES.md](PROFILES.md) "Still never"). Distinct from level frames and supporter brackets. |
| Badges | One shop badge slot in chat and the profile showcase | Never replaces loyalty, sub, moderator or supporter badges. |
| Overlays | Purchase alerts may use the buyer's equipped color | Nothing shows on booths or affects ranking. |

- **Equip:** one title, color, frame and shop badge at a time, in `CosmeticsEditor` on `/settings/profile#look`.
- **Off-limits looks:** the supporter looks in [SUPPORTERS.md](SUPPORTERS.md) (Wolf mark, silver player-card brackets, walking frame line, silver name). Achievement and level cosmetics stay earned-only.
- **Drops:** rarity tiers by price, seasonal and limited items, and faction-exclusive items. Every item is chosen directly at a shown price. No random rewards.
- **Refunds:** within 24 hours if never equipped. Staff can revoke an item for abuse, with an audited reason, and the balance is returned if a revocation was wrong.

### Renown

- **Earned only:** never bought, transferred, gifted or cashed out, and it has no cash value. Verified accounts only.
- **Freezes:** a site ban or suspension freezes earning and spending. Channel bans don't, since Renown isn't a channel balance.
- **Rank:** any rank or display uses lifetime earned, so spending never lowers it.
- **Expiry:** none.
- **Name:** avoid "Marks", because supporter and Founder marks are paid.

| Source | Rate and cap (example values; real ones in private tuning) | Guards |
| --- | --- | --- |
| Watching | 1 per 10 minutes, at most 12 a day | Credited per heartbeat like `factions::watch`: Trusted on this beat and the last, visible, media advancing. Not your own stream. One counted stream at a time. |
| Streaming | 1 per 10 minutes live with at least one Trusted viewer, at most 12 a day | Never the broadcaster's own sessions. Staff integrity holds freeze it. |
| War participation | 1 per influence point, at most 20 a day (the example faction caps allow 10 chat and 10 raid influence a day, and raid influence goes only to the raiding streamer); +5 for a weekly war council vote; a season-end bonus | Converts only `chat` and `raid` influence earned after the later of the member's `joined_at` and Renown's launch. Rows capped to 0 points grant nothing. Not `watch` or `stream` (already paid above), not `support` (money), not `discord` (not Trusted). Set the rate together with `daily_caps[2]`, `chat_hourly_cap` and `raid_daily_cap` in the private faction tuning. |
| Achievements | One-time 25, 50, 100 or 250 by band | Keyed by achievement id. Achievements counted from paid support grant none: the viewer ones (`first_tribute`, `first_sub`, `tributes_10/50/200`, `faithful`, `sub_months_12/24`, `subscribed_5`) and the whole Subscribers category (`supported`, `subs_now_3/40/100`, `subs_10`, `subs_ever_25/100/500`, `sub_months_in_10/100/500/2500`), which creators could otherwise buy at a discount by subscribing to each other. Any future achievement counted from tributes or `channel_subs` grants none too. |

- **Weekly cap:** 150 across watching and streaming.
- **No alt detection:** S.V.E.R has no account-linking signal, and [LIVE_STREAMS.md](LIVE_STREAMS.md) chose not to link accounts by IP or device. The guards are verification, Trusted playback (which already filters crowded networks and hosting networks), the own-stream rule and the caps. Linking alts would need Joe's decision and a privacy review.
- **Start:** everyone starts at zero on launch day, with no backfill. Achievements count only if earned on or after launch, and influence, council votes and season bonuses only if they come after it (a season that began before launch pays a prorated bonus or none). No welcome grant for existing members (Joe).
- **Pacing:** a regular who watches two hours and chats earns about 20 a day (12 watching plus up to 10 chat), and a near-capped streamer up to about 40 (the weekly cap's 21 a day plus chat and raids).

| Rarity | Example price | At 20 a day |
| --- | ---: | ---: |
| Common | 300 | about 2 weeks |
| Rare | 900 | about 6 weeks |
| Epic | 2,500 | about 4 months |
| Legendary | 6,000 | about 10 months |
| Seasonal | at most 1,500 | inside its ~92-day season |

Seasonal items must be earnable during their own season, so they're priced below Epic.

**Ledger:**
- **Unit:** a new unit `renown`, which means widening `ledger_entries_unit_check` (set in `0030_support_ledger.sql`).
- **Accounts:** `renown:{user}`, `renown:issued` and `renown:spent`.
- **Kinds:** `renown_grant`, `renown_spend`, `renown_refund` and `renown_revoke`.
- **No mixing:** never in the same transaction as `usd` or `valor`.
- **Idempotency:** ledger references are unique site-wide, so each one includes the user: `renown:{source}:{user}:{id}`. The sources and their ids are `influence` (a `faction_influence` row with points above 0), `council` (a `faction_weeks` id), `season` (a `faction_seasons` id), `achievement` (an achievement id), and `watch` or `stream` (a minute bucket). The war daily cap of 20 applies to influence grants only; the council and season bonuses sit outside it.

**Shown on** `/wallet` beside Purchased Valor and Ad Valor, labeled "earned, not money", with an earn history. That makes four balances a user may see, so the labels must be clear everywhere.

**Review monthly:** Renown issued, spent and held per active user. Tune prices and rotations before earn rates.

## Data model

Migration numbers are picked at build time, above the ranges other branches hold.

| Table | Key fields |
| --- | --- |
| `booths` | owner_user_id (primary key), banner, status, merch_alerts_anonymous, pinned_product_id (nullable) |
| `store_products` | id, booth's owner, kind (digital, commission), slug (unique per booth, fixed), title, price_cents, pwyw_min_cents, license, compatibility text[], download_limit, status; for commissions: turnaround_days, slots_open, revisions_included, accept_window_hours |
| `store_product_media` | product_id, kind (image, video), storage_key, position |
| `digital_assets` | id, product_id, version, storage_key, sha256 (indexed), scan_status |
| `store_orders`, `store_order_lines` | order: buyer (`ON DELETE SET NULL`), checkout session, tax_cents, status; line: product (`SET NULL`), seller and title snapshot, price, platform and creator split at sale, tax, refunded_cents |
| `store_refunds` | id, order_line_id, cents (with tax and buyer fee), reason, status, created_by, created_at |
| `entitlements`, `download_events` | entitlement: buyer, product, order_line_id, revoked_at, revoke_reason; download: entitlement_id, version, one row per minted ticket |
| `store_scan_jobs` | lease-based scan queue |
| `commissions` | order_line_id, brief, buyer_fee, accept_by, delivered_at, confirm_by, refunded_cents, status (requested, accepted, delivered, confirmed, refunded, disputed) |
| `commission_files` | commission_id, role (reference, delivery), version, revision_no, storage_key, sha256, scan_status |
| `commission_messages` | commission_id, sender_id, body, created_at; kept while a dispute is open |
| `commission_disputes` | commission_id, opened_by, reason, evidence, status, decision, decided_by, decided_at, refund_cents |
| `fourthwall_connections` | user_id, shop_id, encrypted tokens, scopes, status, last_synced_at |
| `fourthwall_events` | event id (primary key), shop_id, type, payload, received_at, processed_at, error |
| `merch_orders` | fourthwall_order_id (unique), connection_id, totals as sent, display name and message if sent, status, placed_at, alerted_at |
| `share_links` | code (unique), owner, product_id (nullable), created_by, created_at |
| `store_visits` | owner, product_id, viewer_key, source, referrer_host, ref_kind, ref_id, utm_source, utm_medium, utm_campaign, counted, started_at |
| `cosmetic_items` | id, kind (title, color, frame, badge), name, asset, price_renown, rarity, faction (nullable), available_from, available_to, stock_limit |
| `user_cosmetic_inventory` | user_id, item_id, acquired_at, first_equipped_at, source (shop, earned), revoked_at |
| `user_cosmetics` (existing) | add equipped_title, equipped_color, equipped_frame (separate from the level `frame`), equipped_badge |
| `cosmetic_purchases` | id, user_id, item_id, renown, ledger_transaction_id, refunded_at |
| `renown_grants` | id, user_id, source (influence, council, season, achievement, watch, stream), source_ref, amount, granted_at, ledger_transaction_id; unique (user_id, source, source_ref) |
| `renown_caps` | user_id, day, source, granted |

**Timers:** accept windows and auto-confirm run from a `store::tick` called in `jobs::tick`. **Email:** store emails go through `jobs::queue_address`, as tier, payout and copyright notices do (`jobs::queue_email` only sends verify and reset links).

## Tax

- **Who files 1099s:** our docs say Stripe handles streamers' tax forms ([SUPPORT.md](SUPPORT.md), [ADMIN.md](ADMIN.md), `/studio/payouts`). Stripe's Connect docs say Stripe files 1099-K only where it controls pricing; otherwise, as with our Express accounts, the platform files them. This already applies to subscriptions and tributes. Ask Stripe and an accountant.
- **Forms:** royalties go on 1099-MISC box 2 from $10. Services go on 1099-NEC from $2,000 for 2026. Commissions look like services; digital goods may be sales of copies rather than royalties. An accountant decides.
- **International sellers:** withholding only applies to US-source royalties, and S.V.E.R would be the withholding agent filing 1042 and 1042-S itself, because Stripe doesn't. That reverses SUPPORT.md's "S.V.E.R doesn't withhold taxes". Launch with US sellers only.
- **Sales tax:** many states make a marketplace facilitator collect sales tax on digital goods it sells, so S.V.E.R tracks thresholds from the first sale.
- **Merch:** Fourthwall pays creators and handles their tax forms.

## Alternatives considered

- **One S.V.E.R-owned Fourthwall shop for every creator:**
  - What it would have offered: one cart and one ledger, and pooled sales clear the $25 payout minimum.
  - Why it was rejected: it needs Fourthwall's written OK, puts clawbacks, payouts, tax forms and every booth's IP risk on S.V.E.R, and shares one listing cap and rate limit across every booth.
- **Partner Dashboard shops:** rejected because they need an agency partnership with Fourthwall and still pay out per shop.

## Phases

| Phase | Scope | Done when |
| --- | --- | --- |
| 1. Official store, booths, digital goods | Official Fourthwall store linked from the footer and faction pages; booths, uploads with scanning, listings, licenses, cart, Checkout with Stripe Tax, Library, ledger postings, itemized Studio earnings, refunds, reports and takedowns, the store kill switch; share button and preview tags | A creator sells a pack and is paid on payday; a replayed Checkout webhook posts once; a refund reverses it; refunding one line of a two-creator cart reverses only that line; a taxed checkout posts tax to `usd:tax:sales`; an under-18 buyer is held to the guardian rule and the cap; the official-store link shows to every visitor, signed in or not |
| 2. Fourthwall merch | App review, OAuth connect, referral signup once the official store reaches Affiliate Plus, product sync, per-shop cart, webhooks with reconciliation, display-only Merch line, alerts | A connected shop's sale shows once in the booth, an alert and Studio, even when a webhook is missed or repeated; merch add-to-cart shows to every visitor |
| 3. Commissions | Listings with slots, held payments, the accept window and automatic refund, delivery, auto-confirm, order threads, disputes in the staff console | A commission completes and pays on payday; one that isn't accepted refunds itself; two buyers can't both pay for the last slot; a refund and a chargeback, each before and after release, take the creator's share once from the right account and never leave `usd:held` negative; a dispute is decided by policy |
| 4. Mall, live and sharing | Mall search and faction filter (organic order), live pin, `!shop`, short links, chat unfurl, QR codes, store traffic sources | Mall search returns products from every booth, merch included, and the official store, in organic order; a signed-out visitor finds and opens a creator's merch from the mall without visiting their channel; a short link and QR code reach the item; `!shop` posts the booth's shop card, which reaches the booth and from there the mall; a chat unfurl shows the card; a visit from a shared link records its source once |
| 5a. Renown | Ledger unit and kinds, the four sources with caps, earn history, wallet display | Renown accrues correctly for a few weeks, with replays never granting twice, two users earning the same achievement both granted, and nothing granted for activity before launch |
| 5b. Cosmetic shop | Catalog, inventory, equip, seasonal and faction drops, equipped color in purchase alerts | A viewer buys and equips a title with Renown |

Phase 5 can run alongside phases 2 to 4.

## Risks

1. S.V.E.R owes sales tax on digital goods as a marketplace facilitator.
2. Commission disputes and chargebacks hit S.V.E.R's balance first.
3. Malware or stolen assets in overlay packs damage trust.
4. Sales at the $3 minimum lose a little after card fees.
5. Merch income rests on the official store reaching Affiliate Plus, and each referral pays for only 12 months.
6. Creators need a Fourthwall account for merch, and mixed carts check out twice.
7. The 1099 question already affects subscriptions and tributes.
8. Renown inflates if caps are loose, or a tiny streamer farms it with one friendly Trusted viewer.
9. Four balances confuse people unless every label is clear.
10. Chat unfurls and short links can be abused for spam.

## Open questions

| For | Question |
| --- | --- |
| Joe | Buyer fee on commissions (5%?), and the 72-hour accept and 7-day confirm windows |
| Joe | Whether digital goods and commissions earn faction influence if PR #393 merges |
| Joe | The official store's first products |
| Joe | The balance's name (Renown, Honor or Glory), its rates and caps, and whether streaming needs more than one Trusted viewer |
| Joe | Custom titles, and whether faction-exclusive items fit the faction rules |
| Joe | The short-link path or domain |
| Joe | Near-copy image matching for stolen assets |
| Fourthwall | May S.V.E.R route new creators through its referral at scale; is Affiliate Plus measured in sales or profit; is there a platform revenue share? |
| Fourthwall | App review route and timeline, scopes, and limits for a multi-shop app |
| Stripe | Who files 1099s for our Express accounts today, and any review for holding commission money for weeks |
| Accountant | Form types for digital sales and commissions; marketplace facilitator registration |
| Lawyer | Commission terms and held-payment wording; license templates; listing content and takedown policy, including refunds after a takedown and whether sold files stay available after the seller's account is erased; showing merch to minors under Fourthwall's terms; Renown terms |
