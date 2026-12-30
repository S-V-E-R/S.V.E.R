# Module 4: Factions

Specified October 4, 2026 from the plan's decisions and Joe's answers that day. Implementation started at Joe's explicit request while the remaining Live streams acceptance and follow-on steps stay open. Guilds follow separately ([GUILDS.md](GUILDS.md)).

Three factions fight a seasonal war over the genres people stream. Every account belongs to one. The war is won by effort, not size or money.

## The factions

| | Myria | Aetheron | Glint |
| --- | --- | --- | --- |
| Title | The Vanguard | The Arcane | The Sovereign |
| Creed | Earn everything. Accept nothing. | Always learning. Never finished. | All are welcome. None are forgotten. |
| Values | Discipline, Conviction, Endurance | Curiosity, Mastery, Discovery | Belonging, Trust, Momentum |
| Color | `#FF9A1F` | `#A68BFF` | `#E9C35A` |

Copy, beliefs and lore follow [COPY.md](COPY.md) and the live Factions page; the world, relics, homelands, founders and bot voices are canon in [LORE.md](LORE.md) (approved by Joe, October 6, 2026). Glint is community-first: its legacy "merchant empire" lore, map names ("Glint Treasury", "Glint Bazaar") and emotes ("stonks", "coin") are rewritten around hosts, gatherings and belonging; the title "The Sovereign" stays. Artists belong to Aetheron. Joe confirmed the three current crests as approved original artwork on October 4, 2026.

## Membership

- **Choosing a side shipped early** (October 4, 2026, with the UI rebuild): sign-up step 2, the one free switch within 7 days, the switch log, and faction colors and crests across the site. Accounts that existed before choose on their next visit (the sidebar and the home banner send them to the onboarding wizard at `/welcome`). Everything else in this spec still arrives with Module 4.
- **Every account has a faction**, chosen at sign-up step 2 ("Choose your side", [DESIGN.md](DESIGN.md)). This applies to viewers and streamers alike (legacy limited factions to creator accounts).
- Accounts imported from legacy keep their legacy faction; accounts with none choose on their next sign-in.
- **Switching:** one free switch during the first 7 days after choosing; after that, only in the gap between seasons. Every switch is logged. The welcome page says which applies: the free switch and its deadline while it can still be used, the date the break closes, or the date switching opens again.
- Switching never affects guild membership (guilds are cross-faction).
- Influence already earned stays with the faction it was earned for.

## Genres and the map

- **Genres** are groups of categories (games and creative types). Each category belongs to exactly one genre; staff manage the list in `/admin`, and a category can't move to another genre mid-season.
- **Season home turf** (from the Factions page):
  - Myria: FPS & battle royale; Fighting; Sports & racing; Speedrunning; Crafting & making.
  - Aetheron: RTS & MOBA; Strategy & 4X; Card & board; Puzzle & simulation; Art; Education & coding.
  - Glint: Community events; MMOs & RPGs; Co-op & party; Cozy & sandbox; Music.
  - Any other genre starts **neutral**.
- **The war map** is a RISK-style map: each genre is a territory, grouped into each faction's home region, colored by its current holder, with this week's standings when you hover or tap it. Drawn as a light inline SVG (no large images).
- On phones, and for anyone who prefers it, the same data shows as a **genre board**: one tile per genre with the holder's crest and live standing bars.
- Each genre has a fixed spot on the map (migration `0043_war_map.sql`) and each faction one capital among its home genres; neighbors are the territories that touch on the map. Genres added later appear in the free spot nearest the middle of the map until a migration gives them a permanent one. At launch, adjacency and capitals have no rules attached. RISK-style rules (for example, only attacking neighboring territories) can be added later without changing the data.

## Influence

- **Sources:** streaming time, watch time, chat, and support. Effort-weighted: streaming and watch time count most, chat and support less. Support counts by the number of distinct supporters, never by dollars. Exact weights live in the private tuning config.
- **Who earns:** verified accounts with Trusted playback sessions only (Module 3 viewer integrity). Chat influence is capped per person per hour; every source has a per-person daily cap, counted in UTC inside the same database transaction as the award.
- Streaming influence requires a verified broadcaster, confirmed advancing live media and at least one Trusted viewer (Joe, October 4, 2026). The broadcaster's own preview never supplies that viewer.
- **Where it counts:** in the genre of the stream's category. Viewers' watch time and chat count for their own faction in the genre they're watching.
- **Support:** a payment to a creator counts its supporter once per channel per UTC day for that channel's faction, in the genre it's streaming, while the supporter watches it live as a Trusted viewer. Tributes, subscriptions (by Valor or card, renewals and upgrades included) and gift subscriptions (for the gifter) count; Skills don't ([CROWDSYNC.md](CROWDSYNC.md)), nor do Valor packs or payments to S.V.E.R itself ([SUPPORTERS.md](SUPPORTERS.md)). A card subscription or gift counts if the buyer was watching when they opened Stripe Checkout, since it settles after they've left the stream (Joe, November 22, 2026); a renewal or upgrade counts if they're watching when Stripe charges. In a merged co-stream, each member the payment pays counts the supporter once. Refunds and disputes neither add influence nor take it back.
- **Enemy turf:** streaming or watching in a genre held by another faction earns **1.5×**. Nothing counts in the break, so the watch page doesn't promise it then, category tiles say "Your turf" without "defend it", and nothing is marked contested.
- **War council target:** each faction's members vote each week on one target genre; the winning target earns that faction **+10%** influence there for the following week. Votes and tallies are visible only to the faction's members, and voter identities are never shown.
- **No home-capital bonus**, no fortification, sieges or Valor-bought defenses (legacy systems dropped).
- Every award is a row in an append-only influence ledger with an idempotency key, so nothing is counted twice.

## Weekly checkpoints

- Each week (Monday 00:00 UTC) is its own battle. Standings show live all week; genres only change hands at the checkpoint.
- **Size balancing:** a faction's score in a genre is its influence there divided by its number of **active members** (made a trusted contribution in the last 14 days, counted only for the faction they're in now, so one person never counts for two), with a minimum divisor in private tuning so a tiny faction can't win a genre with one person. There is no minimum contribution and no account-age wait: one trusted contribution counts from day one (Joe, October 16, 2026).
- **Flipping:** a challenger takes a held genre when its balanced score beats the holder's by more than the privately configured margin. Ties and narrow leads go to the holder.
- **Pending flips** (decided December 30, 2026): while a week runs, the war API names who would take each genre if it ended now (`pending`), by the same rule the checkpoint uses. The map, the genre board and the category tiles then say "Flipping to Myria" in the taker's color, and the map and board add "If the week ended now, Myria would take this from Aetheron.", so the holder's side can answer in time. The holder, its crest, the scoreboard and the enemy-turf bonus don't change until the checkpoint. A lead too narrow to flip reads "Contested". The war map refreshes every 30 seconds; other pages show the standings from when they loaded, and a hub refreshes every two minutes. The API names only the faction, never the margin. Nothing is pending in the break, and a finished week's recorded result has no pending flips.
- **Neutral genres** are claimed by the first faction to reach a minimum influence there (tuning) and lead by the margin.
- Weekly influence resets after each checkpoint; the week's results are kept for history and the hub.

## Seasons

- Three calendar months, with a seven-day break between seasons (when switching is open; Joe, October 4, 2026).
- **Winner:** the faction holding the most genres at the final checkpoint. Ties go to the faction with the most genre-weeks held during the season: each week counts whoever held a genre during that week, so week 1 counts and a flip at the final checkpoint doesn't.
- **Rewards:** members of the winning faction who earned influence for it during the season (verified, eligible accounts) get a season badge, the "Season N champion" tile on their profile ([PROFILES.md](PROFILES.md), "Showcase strip"; there is no profile banner, Joe, December 24, 2026); the faction is featured on the homepage for the next season; and 100 bonus Valor for those who earned enough influence (Joe, December 25, 2026).
  - **Featured on home** (built December 25, 2026): all through the next season the front-line banner carries a rule in the winner's color and "Season N champion" with its crest, linked to its hub. Joint winners share it. It is identity only: discovery doesn't change.
  - **Bonus Valor** (built December 25, 2026): a rewarded member needs at least the influence that 10 hours of watching gives, earned for the winning faction that season from any source (Joe, December 25, 2026). That is ten times what one hour of watching earns at the plain rate, or ten times the daily watch cap if the cap is lower, so the cap can't put it out of reach. Bonuses such as enemy turf count toward the total. Winners below it still get the badge. the amount is `season_valor` in tuning; 0 leaves rewards owed, to be credited once it is set. A background step credits each such member's wallet once, usually within a minute of the season ending, against the ledger account `valor:rewards`. It spends like any Valor, so S.V.E.R pays the creators it is spent on with no purchase behind it. A member restricted since the season ended is paid if the restriction lifts.
- **Telling members** (built December 24, 2026, migration 0230): when the season ends, every eligible member gets one notification on the bell, never a push or an email. It names the winner, says whether their side won and whether they earned the badge and bonus Valor, and says switching is open. The bot posts the result once on Discord ([DISCORD_BOT.md](DISCORD_BOT.md)). Through the break the war map, hubs and home name the winner, and the war map and hubs keep the Hill's final holder and say how each genre's last battle ended ("Myria led the last battle by 3.0%"), from the scores recorded at the final checkpoint, so members switching sides don't change them; hubs head the objective "Faction objective" and list the last battle's contributors under "Last battle" instead of "This week"; the next season's war map and hubs say who won the last one.
- **The last battle** (Joe, December 24, 2026): the final week ends with the season, so it can be shorter than a week, and it counts as a full battle. No week follows it, so the war map and hubs say it is the last one and the council vote and moderator election are closed until the next season. That week's target and moderators still apply.
- **Dates:** the season's end, the next season's start and the switching dates show in the reader's own time with the hour. Before the page's scripts load they show in UTC, marked "UTC".
- **Rollover:** every genre returns to its faction's **home turf** for the new season; neutral genres return to neutral. All influence starts at zero.
- **Season 1** starts on deployment (Joe, October 4, 2026). The 7-day free switch applies from each person's own choice. Joe authorized conservative starting influence weights and caps in private server tuning.
- Season jobs are durable and replayable: a missed checkpoint or rollover runs once when the worker recovers, never twice. A checkpoint that fails is undone whole and retried every 30 seconds, with the failure shown in `/admin/factions`; until it succeeds nothing earns influence, but chat, playback, payments and pages carry on (December 25, 2026: a failed checkpoint used to fail them too).

## Faction hub

`/factions/{faction}` for members (other factions see a public version without the private parts):

- The war map or board, this week's standings and the season scoreboard.
- **This week's target** (war council vote, members only).
- **Contribution leaderboard:** members ranked by influence earned this week (in the break, in the last battle) and season (effort-based; no spending ranks).
- **Suggested streamers:** live members of the faction, in fair rotation (MAGNet rules; never by viewer count).
- **Faction board:** members-only posts (up to 500 characters), reportable, with slow mode; staff and faction-chosen moderators can remove posts.
- **Board moderator elections:** verified members vote weekly for consenting candidates from their faction. The top three candidates with at least three votes each serve the following week (Joe, October 4, 2026). Leaving the faction or losing eligibility removes that authority.
- Member directory, paged.

## Elsewhere on the site

- **Theme:** the site uses the signed-in user's faction colors; channel pages use the owner's ([DESIGN.md](DESIGN.md)).
- **MAGNet:** home-turf weight in homepage rotation for genres the viewer's faction holds ([MAGNET.md](MAGNET.md)). Hype channels stay faction-neutral.
- **Chat:** faction crests next to names; bots greet cross-faction raiders ([COMMUNITY.md](COMMUNITY.md)).
- **Raids** into ally or enemy channels earn influence under the normal rules and caps (weights in tuning). Built October 10, 2026 (migration 0096): when a raid's arrivals are counted, the raiding streamer earns `raid_points` in the target's genre if the target is a faction member, live with Trusted playback, and at least one viewer actually arrived. One award per raid; the raider's daily raid cap (`raid_daily_cap`) binds. The council-target bonus and faction events apply; the enemy-turf bonus is for time-based influence only.

## Skirmish Hour

The first faction event (Phase 4), built October 10, 2026 by Joe's decision (`factions/skirmish.rs`, migration 0092).

- Staff schedule a Skirmish Hour in `/admin/factions`: on the hour (UTC), at least an hour and at most 60 days ahead, never overlapping another. They can cancel one before it starts. Both are step-up and audited.
- The war map and every faction hub announce the next one and show when one is running.
- During the hour every influence source counts **double**. The doubling happens before the per-person daily and hourly caps, so the caps still bind: bots and grinders gain nothing beyond the usual limits, and anti-farming rules are unchanged.

## Territory Spotlight and Raid Night

Built October 10, 2026 by Joe's decision (more faction events, each 2x under the usual caps; migration 0094).

- **Territory Spotlight:** every UTC day one genre is spotlighted, and influence earned there counts double until midnight UTC. It is the current week's closest race between the top two factions among this season's territories, picked on the day's first use and kept for the day; before anyone has influence that week, a genre picked by the date. No staff action needed.
- **Raid Night:** staff schedule it beside Skirmish Hours (3 hours, same rules: on the hour, an hour to 60 days ahead, no overlap with another Raid Night, audited). During it, a viewer whose playback came from a raid by a streamer of another faction earns double watch influence, and the streamer who made that cross-faction raid earns double raid influence (Joe chose to combine both, October 10, 2026).
- **Events never stack:** any number of them at once still means 2x, and the per-person caps always apply after.
- The war map and hubs show today's spotlight and the next or running Raid Night.

## King of the Hill

Built October 11, 2026 by Joe's decision (migration 0099); the numbers are **Proposed**.

- Each season has one **Hill**: a genre picked when the season starts (neutral genres first, then by the season number, so it's never chosen by hand).
- All season, influence earned in the Hill counts double. Like every faction event it never stacks (2x at most) and the per-person caps still apply.
- **Winner-take-all:** whoever holds the Hill when the season ends gets it counted as 2 extra territories in the season tally, so a close season can turn on it.
- The war map and hubs name the Hill and who holds it now.

## Not in this module

Other faction events (Skirmish Hour, Territory Spotlight, Raid Night and King of the Hill are built above), faction ranks and titles (Progression, Phase 2), faction prediction markets (dropped), Discord-sourced influence (built later with the [Discord bot](DISCORD_BOT.md)), faction chat rooms (the faction board covers it).

## Legacy notes

Reviewed October 4, 2026. Kept: faction copy and colors, the append-only ledger with idempotency keys, durable season rollover, an underdog balance (now by active members), the war council and members-only board, the paged directory. Fixed: factions were creator-only; control flipped on every write; season winner was raw influence (favoring the biggest faction); chat and poll influence were never produced; support counted by amount; no session-trust checks; caps checked outside the transaction; the council strategy tally and voter IDs were readable by anyone logged in; guilds required one faction. Dropped: capitals, fortification, sieges, adjacency bonuses, fog of war, Discord-sourced influence (since rebuilt by the Discord bot), faction prediction markets, wall-post rank requirements, the "Tricolor" event name.

## Done when

New users choose a faction at sign-up and imported users keep theirs; the 7-day and between-season switching rules hold; trusted streaming, watching, chatting and supporting earn influence with caps, enemy-turf and council bonuses; the Monday checkpoint flips genres by size-balanced margin, keeps ties with the holder and claims neutral genres; a season ends with the right winner, rewards and a reset to home turf; the map, board and hub show correct live standings; faction-private data is only visible to members; nothing is counted twice when a job replays.

## Implementation and operation

`FACTIONS_TUNING_FILE` points to a private JSON file outside the source tree; production requires it and an explicit `starts_at`. `config/factions.example.json` contains demonstration values only. Copy it outside the repo for local testing. Without a file, local development leaves the season unstarted so unrelated module tests remain isolated. Production values must never be committed.

The first and final weeks may be partial weeks. The final checkpoint runs at the season end. An exact tie after both specified tiebreaks produces joint winners. Enemy-territory bonuses apply to streaming and watching; the council bonus applies to every source. The launch support rule counts each supporter once per broadcaster per UTC day. Module 6 calls `factions::support` in its settlement transaction with a stable event ID (the tribute's message, the Valor payment's request, the checkout or the invoice) and the broadcasts `factions::watching` found when the supporter paid, kept with a card checkout (a subscription's `sver_watched` metadata) until it settles; the public API cannot mint influence. Season rewards are the one place this module moves Valor, through `ledger::post`.

The board uses the existing staff reports and appeals workflow. Weekly moderators can remove posts from their own faction with a reason. Genre creation, renames, category moves and merges require staff step-up and an audit note. Across-genre moves and merges are blocked during a season.

Memberships from the first S.V.E.R were imported once; the import tool was removed on December 25, 2026.

## Review fixes (October 16, 2026)

An outside review of the war code led to these changes (migration 0115):
- Season rewards need influence earned for the winning faction that season, from a verified, eligible account, so joining the winner at the end, or with alt accounts, earns nothing.
- The genre-weeks tie-break counts who held each genre during each week (`previous_holder`), and the hub scoreboard includes the Hill bonus, so it matches the real result.
- Watching or chatting in your own channel never earns influence; chat influence is keyed to the sender and the message's id.
- A raid or chat that earned nothing because of a cap is recorded at 0 points, so retrying it later can't earn.
- Switching during the season break never uses up the free switch.
- The war map, hubs and "my faction" no longer take the war lock: they run a due checkpoint only if nobody else is, then read without blocking influence awards.
- **Decided by Joe (October 16, 2026):** no minimum and no waiting period. A new member counts as active from their first trusted contribution, and can vote for board moderators from the moment they join. Dilution by alts is left to the existing guards: verified email, trusted sessions, one faction per person and the private minimum divisor.

