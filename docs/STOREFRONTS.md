# Creator storefronts: one booth, three ways to sell

Joe's plan of December 4, 2026, checked the same day against this repo, the legacy `S-V-E-R/Website` and `S-V-E-R/Core` repos, and Fourthwall's, Stripe's and the IRS's published docs. Corrections from that check are already applied here. Joe's decisions so far: a **10% platform fee**, a **$3 minimum price**, the official store on Fourthwall, and cosmetics priced only in a new earned balance.

**Status:** specified, not started. It isn't one of the nine modules and doesn't start until Joe says so. It follows the launch blockers.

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
- **Buyers at S.V.E.R checkout:** the existing `card_gate` in `support.rs` ([SUPPORT.md](SUPPORT.md)): signed in and verified, nobody under 13, a one-time guardian confirmation for ages 13 to 17 (and for accounts with no date of birth), and the $50 monthly cap for under-18s. The cap counts booth orders and open booth checkouts with Valor and subscriptions.
- **Merch buyers:** S.V.E.R can't enforce the guardian rule or the cap on Fourthwall's checkout, so booths hide merch add-to-cart from under-18 accounts.

## Digital goods

| Need | How |
| --- | --- |
| Storage | A private bucket or prefix with its own env vars, kept apart from public profile media. The S3 client in `media.rs` already does uploads (`presign_put`). |
| Delivery | The ticket-and-stream pattern of `videos/delivery.rs`: the API checks a short-lived HMAC ticket and streams the file, which also enforces per-purchase download limits. A Library page lists purchases and re-downloads. |
| Upload checks | Size limits, SHA-256, magic-byte checks (pattern: `media::sniff`), a malware scan and zip inspection that rejects executables and scripts in overlay packs. The scanner, zip inspector and quarantine state are new work. Scanning runs in its own lease-based worker modeled on `videos/worker.rs` (its own `*_jobs` table, `FOR UPDATE SKIP LOCKED`, its own loop in `main.rs`), not in the 30-second `jobs::tick`. |
| Stolen assets | An indexed SHA-256 across every seller's files blocks exact copies. Near-copies of images can use `media::frames::image_hash` on PNGs and previews, sent to staff review. That needs a policy decision, and it won't catch zips, fonts or cropped copies. |
| Versions | Each product keeps file versions, and buyers get updates. |
| Listings | Title, stable slug, previews (images, short video), file types, compatibility (OBS, S.V.E.R overlays) and a license: personal, on-stream or commercial. |
| Pricing | Fixed price, or pay what you want above a minimum. The site-wide minimum is **$3** (Joe). |
| Native extras | One-click install of S.V.E.R alert themes, overlay widgets and CrowdSync board packs. |

Refunds: final sale unless the file is broken or not as described. Staff refund from the console as today (`money.rs`), and Stripe's webhook posts the reversal.

## Commissions

1. **List:** the creator sets price, what's included, turnaround time, revisions and open slots.
2. **Pay:** the buyer pays up front with a brief and reference files.
3. **Accept:** the creator accepts within 72 hours, or the buyer is refunded automatically.
4. **Deliver:** files are delivered through S.V.E.R, with the revisions the listing allows.
5. **Confirm:** the buyer confirms, or it confirms itself after 7 days.
6. **Pay out:** the creator's share moves from held to earnings and goes out on the next payday.

- **Disputes (policy needed):** the buyer can open one before confirmation. Staff decide from the order thread, which is kept while a dispute is open. The policy still needs: what counts as delivered, revision limits, partial refunds, and repeat-offender limits on both sides (counted from dispute records).
- **Holding money:** S.V.E.R already charges on its own account and pays creators by transfer on payday (`payouts.rs`), so a commission is held only in the ledger, not at Stripe. Stripe sets no maximum time between a charge and a transfer, and it has no escrow. The money sits in the platform balance, refunds come out of it, and card refunds stay pending up to 45 days if the balance is short. Pick the windows above for buyers' sake, not for a Stripe limit.
- **Card disputes:** S.V.E.R is merchant of record, so its balance is debited first. The existing `disputed()` code recovers from the creator's later earnings, as [SUPPORT.md](SUPPORT.md) describes.
- **Wording (lawyer):** call it a held or protected payment, never escrow. A lawyer checks the wording and the money-transmitter question.

## Merch through Fourthwall

| Piece | How |
| --- | --- |
| Connect | A S.V.E.R Fourthwall app. Creators connect with OAuth from a new Studio → Merch page (`/studio/merch`, in the Earnings group). Apps installed on other creators' shops must be published, which means Fourthwall review first: a description, Learn More URL, icon, demo video and support email, with no generative art. Review has no published timeline, and Fourthwall's two sources disagree on whether to submit through developer settings or Discord. |
| Booth products | S.V.E.R reads each shop's products and collections. Add-to-cart goes to that shop's Storefront cart and hosted checkout. |
| Orders | Webhooks verified with `X-Fourthwall-Hmac-Apps-SHA256` (the app's HMAC key, not the shop's webhook secret) and stored in a `fourthwall_events` table that mirrors `stripe_events`. A reconciliation job polls each shop's Orders API (`order_read` scope, `updatedAt` filter) and upserts by order id, so a missed or early `ORDER_UPDATED` can't double-count. Cancellations come from order status. It stays under 100 requests per 10 seconds per shop. |
| Studio line | A Merch line labeled "paid by Fourthwall": display only, never in the ledger or payday. It shows the order total unless Fourthwall's payload carries the creator's profit. |
| Alerts | `ORDER_PLACED` emits a new channel event kind through `events::emit`. That needs the kind in `overlays.rs` (`KINDS`, `alert_of`, settings validation), `bot.rs` for chat lines, and the block filter in `events.rs`. "Anonymous" is a booth setting on S.V.E.R's side. `alerts.rs` is only for a "you made a sale" notice to the seller. Alerts can stay webhook-only, since a missed alert does no harm. |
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
3. Fourthwall checkout can't apply MERCH.md's under-18 guardian rule or $50 cap. The store is linked, not embedded, and the link is hidden from under-18 accounts.
4. Creator merch is creators' own Fourthwall shops, not a revenue split by creator tier.
5. MERCH.md's rule stays: buying merch never changes faction influence, MAGNet, tiers or progression.

Before launch: Joe signs Fourthwall's terms, and a lawyer updates the Terms of Service, privacy policy (addresses go to Fourthwall) and refund policy.

## Booths, the mall and sharing

| Feature | How |
| --- | --- |
| URLs | `/store/{username}` for a booth and `/store/{username}/{item-slug}` for an item. A booth is keyed by its owner, so a renamed creator's old booth links follow the existing `/oldname` redirect. Item slugs are set at creation and never change. `store` is already reserved in `reserved.rs`; it also has to be added to `STATIC` in `apps/web/proxy.ts`, or every request wastes a channel lookup and sign-in can't return the buyer to the page. |
| Mall | `/store` with search and a faction filter. Order is organic only. Design reference: the legacy `src/modules/pod-store` (CreatorStorePage, MarketplacePage, FactionFilter, StoreSetupWizard, PricingStep, cart) and the legacy storefront module (below). |
| Short links | Not `/s/`, which is a permanent channel alias in `proxy.ts`, as are `/u/` and `/@`. Use a segment of one or two characters (no username can be that short), added to `RESERVED` and `STATIC`, or a separate short domain. Joe picks. |
| Previews | Open Graph and Twitter tags (image, price, creator, faction), with the canonical URL, following `channelMetadata` in `lib/channel.ts` and the clip previews. |
| Share button | Reuse `components/ShareButton.tsx`. Item shares carry `?ref=` for a signed-in sharer, as videos and Beacons do today (`lib/share.ts`). Add a prefilled X intent; Discord uses the preview tags. |
| Chat unfurl | A first-party booth or item link in S.V.E.R chat shows a small card (image, title, price), even where outside links are blocked. Rate-limited. |
| Live pin | One product pinned under the player while live, with a share button. `!shop` replies with the short link. Reference: legacy `src/components/dashboard/StreamProductPinPanel.tsx` and `src/components/watch/StreamProductBanner.tsx`, which used `/api/storefront/me/stream-pin`. |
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

Not decided. PR #393 (open, unmerged) would count paid support toward the creator's faction: once per supporter per channel per UTC day, only if the buyer was Trusted-watching that live broadcast when paying, never by amount. If it merges, digital goods and commissions could count the same way through `factions::support`, which means off-stream booth purchases earn nothing. Merch never counts (MERCH.md), and a Fourthwall order carries no S.V.E.R session anyway. Until Joe decides, purchases earn no influence.

## Money

**Ledger:** a store checkout is a `checkout_sessions` row with a new `store` kind (the check was last widened in `0111_ad_network.sql`) and its own `checkout_pairs` arm, built from `share_pairs`:

- The full charge posts `usd:stripe` → `usd:store`, a new revenue account so store income shows on its own.
- The creator's share posts `usd:platform` → `usd:earnings:{creator}`. For a commission, it posts to `usd:held:{creator}` instead, and `commission_release` moves it to earnings on confirmation.
- S.V.E.R's fee is the remainder, never posted on its own, as with subscriptions and tributes.
- The buyer fee is a line in the same transaction.

**Kinds:** `store_purchase` (matching `gift_purchase`, `wall_purchase` and `ad_purchase`), `commission_held` and `commission_release`. Refunds and chargebacks use the existing `refund`, `dispute` and `dispute_won` posted by `support.rs` `refunded()` and `disputed()`, which then cover store orders with no new kinds. A refund before release reverses the held leg. Add `store_purchase` to the Open data lists in `open_data.rs`.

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
| Name colors | Chat name, user card | WCAG AA on every theme. No silver (supporters). Faction color stays the default. |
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
| War participation | 1 per 10 influence, at most 20 a day; +5 for a weekly war council vote; a season-end bonus | Converts only `chat` and `raid` influence earned after the member's `joined_at`. Not `watch` or `stream` (already paid above), not `support` (money), not `discord` (not Trusted). |
| Achievements | One-time 25, 50, 100 or 250 by band | Keyed by achievement id. The paid support achievements (`first_tribute`, `first_sub`, `tributes_10/50/200`, `faithful`, `sub_months_12/24`, `subscribed_5`) grant none. |

- **Weekly cap:** 150 across watching and streaming.
- **No alt detection:** S.V.E.R has no account-linking signal, and [LIVE_STREAMS.md](LIVE_STREAMS.md) chose not to link accounts by IP or device. The guards are verification, Trusted playback (which already filters crowded networks and hosting networks), the own-stream rule and the caps. Linking alts would need Joe's decision and a privacy review.
- **Pacing:** a regular earns about 20 a day (12 watching plus some war), and a near-capped streamer about 40.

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
- **Idempotency:** each grant's reference is unique: `renown:{source}:{id}`, where the id is an influence row, an achievement id or a minute bucket.

**Shown on** `/wallet` beside Purchased Valor and Ad Valor, labeled "earned, not money", with an earn history. That makes four balances a user may see, so the labels must be clear everywhere.

**Review monthly:** Renown issued, spent and held per active user. Tune prices and rotations before earn rates.

## Data model

Migration numbers are picked at build time, above the ranges other branches hold.

| Table | Key fields |
| --- | --- |
| `booths` | owner_user_id (primary key), banner, status |
| `store_products` | id, booth's owner, kind (digital, commission), slug (unique per booth, fixed), title, price_cents, pwyw_min_cents, license, compatibility text[], download_limit, status; for commissions: turnaround_days, slots_open, revisions_included, accept_window_hours |
| `store_product_media` | product_id, kind (image, video), storage_key, position |
| `digital_assets` | id, product_id, version, storage_key, sha256 (indexed), scan_status |
| `store_orders`, `store_order_lines` | order: buyer, checkout session, status; line: product, price, platform and creator split at sale, tax |
| `entitlements`, `download_events` | buyer, product, version; one row per download |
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
| `renown_grants` | id, user_id, source (war, achievement, watch, stream), source_ref (unique), amount, granted_at, ledger_transaction_id |
| `renown_caps` | user_id, day, source, granted |

**Timers:** accept windows and auto-confirm run from a `store::tick` called in `jobs::tick`. **Email:** store emails go through `jobs::queue_email`.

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
| 1. Official store, booths, digital goods | Official Fourthwall store linked from the footer and faction pages; booths, uploads with scanning, listings, licenses, cart, Checkout with Stripe Tax, Library, ledger postings, itemized Studio earnings, refunds, reports and takedowns, the store kill switch; share button and preview tags | A creator sells a pack and is paid on payday; a replayed Checkout webhook posts once; a refund reverses it; an under-18 buyer is held to the guardian rule and the cap |
| 2. Fourthwall merch | App review, OAuth connect, referral signup once the official store reaches Affiliate Plus, product sync, per-shop cart, webhooks with reconciliation, display-only Merch line, alerts | A connected shop's sale shows once in the booth, an alert and Studio, even when a webhook is missed or repeated |
| 3. Commissions | Listings with slots, held payments, the accept window and automatic refund, delivery, auto-confirm, order threads, disputes in the staff console | A commission completes and pays on payday; one that isn't accepted refunds itself; a dispute is decided by policy |
| 4. Mall, live and sharing | Mall search and faction filter (organic order), live pin, `!shop`, short links, chat unfurl, QR codes, store traffic sources | Buyers find and share booths without help |
| 5a. Renown | Ledger unit and kinds, the four sources with caps, earn history, wallet display | Renown accrues correctly for a few weeks, with replays never granting twice |
| 5b. Cosmetic shop | Catalog, inventory, equip, seasonal and faction drops | A viewer buys and equips a title with Renown |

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
| Fourthwall | App review route and timeline, scopes, and limits for a multi-shop app; does the order payload include the creator's profit? |
| Stripe | Who files 1099s for our Express accounts today, and any review for holding commission money for weeks |
| Accountant | Form types for digital sales and commissions; marketplace facilitator registration |
| Lawyer | Commission terms and held-payment wording; license templates; listing content and takedown policy; Renown terms |
