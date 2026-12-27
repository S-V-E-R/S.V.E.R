# Module 5: MAGNet

The product name is **MAGNet**. Its channels, chat and Creator Studio labels use that name.

Expanded October 3, 2026 by Joe. **Built October 5, 2026: discovery, spotlights, thumbnails, MAGNet and MAGNet chat (below). Co-streams on MAGNet built October 6, 2026.**

**Closed October 15, 2026 by user acceptance** with three streams live at once in production: every stream reached the top of Live Now within one rotation cycle (3-minute slots), and a stream ending and restarting mid-cycle skipped no one; the watch page's Up next listed the other live streams, same genre first; ending a stream moved its open player to the next one; search found channels and categories, accents ignored; faction and genre filters returned the right streams; a signed-out visitor reached a live stream in one click; empty lanes show recent channels. MAGNet is how S.V.E.R moves viewers between live streams. It has three parts:

1. **Discovery:** the homepage, browse, search, watch-page suggestions and the stream-end countdown, all in fair rotation.
2. **MAGNet channels:** channels a viewer can sit on while MAGNet moves them to whichever stream is having a moment, and gives every stream its turn. It reinvents an idea from an earlier platform's auto-switching channel, with fairness built in.
3. **Spotlights:** short featured slots for first streams, returning creators and staff picks.

It follows the closure rule: specify, build, then test against "Done when". All numbers here were accepted by Joe as defaults on October 3, 2026 and can be tuned later; weights and thresholds for scoring live in the private tuning config, with safe example values in the repo.

## Rules that apply everywhere

- **Never by size.** No list, rotation or score uses viewer count, follower count or "viewers gained". Signals are measured against each stream's own normal level, so a 3-viewer stream can spike as easily as a 3,000-viewer one.
- **No money.** Subscriptions, tributes, gifts or any payment never raise a stream's chances. There are no paid votes or paid boosts.
- **Only real people count.** Every signal comes from Counted or Trusted sessions and verified accounts (Module 3 viewer integrity).
- **Every turn is explained.** Viewers see one line on why a stream is showing; streamers see more detail in Creator Studio.
- **Light pages.** One video player at a time; previews are still images, never a second player.

## Discovery

Carried over from the plan:

- **Homepage, signed out:** live now from all three factions, plus the war map and a sign-up prompt.
- **Homepage, signed in:** Following (live first), Live now, From your faction, Just went live, and the war map.
- **Fair rotation:** Live now and every category list are ordered by rotation. Every few minutes the order reshuffles so each live stream spends time in the top row. Streams in the viewer's faction's home genres get extra rotation weight (the home-turf boost).
- **Browse:** by genre, then category, each in fair rotation with a faction filter.
- **Search:** channels and categories by name, live channels first, and guilds by name or tag, those with someone live first ([GUILDS.md](GUILDS.md)). The top-bar search box also lists channels as you type (Joe, December 26, 2026): from the first letter, every channel whose username or display name starts with what's typed, live ones first, then A to Z, narrowing with each letter.
- **Watch page:** suggests other live streams: same genre first, then same faction, then anything live.
- **Stream end:** viewers are offered the next stream (same order) with a 10-second countdown and Cancel. A raid in progress takes priority over this.
- **Nothing live:** never an empty grid; show recently live channels and the war map.

Implementation (October 5; `discovery.rs`, migration `0026_discovery.sql`):

- **Fair rotation** (`rotate`, `leader`): live streams sit in a cycle ordered by start time. A shared pointer (`discovery_rotation`, migration `0048`) names the stream at the top and moves one place every 3 minutes (`ROTATE_SECONDS`); the rest follow in cycle order. Streams that start join the end of the cycle and ended streams drop out without moving anyone else, so every stream is first within one cycle even while others come and go (October 7: the earlier `slot % count` start skipped streams whenever the count changed). After the first place, streams in the viewer's faction's home genres (`faction_genres.home`) come first, the home-turf boost. Inputs are start time, genre and the viewer's faction only. Unit tests prove every stream reaches the top within the cycle with and without streams starting and ending, the boost, and that viewer counts change nothing; the API test repeats the last check with 40 counted sessions. Requests that arrive together share one read of the live list and one move of the pointer (December 27, 2026).
- **Public stream** = LIVE, or RECONNECTING inside its grace window, on an eligible (not restricted or deleted) channel. Channels the viewer blocked, or that blocked the viewer, are left out of that viewer's lists.
- **Endpoints:** `GET /api/discovery/home` (following live, live in rotation, the viewer's faction, just went live under 30 minutes, spotlights, recently live in the last 14 days when nothing is live), `GET /api/discovery/live?genre=&category=&faction=`, `GET /api/discovery/browse` (genres → categories with live counts), `GET /api/search?q=` (2–50 characters, literal substring, live channels first, then categories), `GET /api/search/channels?q=` (1–50 characters, channels whose name starts with it, 50 at most, with the same blocks and mature-label rules) and `GET /api/channels/{username}/suggestions` (same genre, then same faction, then anything; it works just after a stream ends). The old `/api/streams` and `/api/live` lists are removed.
- **Web:** the home page, `/browse`, `/search` (with the top-bar search box; its channel list works by mouse, touch and arrow keys, Enter opens the highlighted channel or runs the full search, Escape closes it), Up next on the watch page, and the stream-end countdown (`UpNext`: 10 seconds with Cancel, shown only to viewers who saw the stream live). A raid still counting down when the stream ends keeps its countdown and moves viewers to the raid target; Up next appears only when no raid is pending. Cards show the live still and a New creator / Returning creator label.
- **Spotlights:** automatic for a first broadcast ever and for a return after 30+ days away (derived from broadcast history, so no table). Staff spotlights (Admin → Live streams) have a public reason of up to 120 characters, last 1–14 days, allow one active per channel with a 7-day cooldown (serialized per channel), and both creating and ending one are audited.
- **Thumbnails** (`probe.rs`): the OBS-health probe already fetches each live stream's newest HLS segment every 30 seconds; about once a minute ffmpeg scales the segment's first 30 frames and keeps the most representative one (its `thumbnail` filter) as a 640-pixel WebP, so a fade or a game's black transition at the segment's start doesn't become the card for a minute (the stream is never re-encoded). Each still gets a new key, the previous one is deleted, and ended streams' stills are swept. The API image gains `ffmpeg`.
- Coverage: `discovery` unit tests, `tests/streams/discovery.rs`, `scripts/check-discovery.cjs` and the updated shell check.

## MAGNet channels

### Channels

- **Global MAGNet** at `/magnet`, plus **one MAGNet lane per genre** (`/magnet/{genre}`), using the genres defined by Module 4. Each channel runs its own engine with its own rotation, hold times and cooldowns.
- **Faction MAGNet channels** (built October 10, 2026, Joe's decision): one lane per faction (`/magnet/myria`, `/magnet/aetheron`, `/magnet/glint`) featuring only that faction's members' streams, in any genre, with the same engine, fairness rules, chat merging and holding card as every lane. Each faction hub links to its channel.

### Who can be featured

A stream is eligible when it is:
- live for at least 60 seconds and not reconnecting;
- in a category allowed by the content rules;
- not opted out. **Every channel is eligible by default**; a streamer can opt out of MAGNet in Creator Studio at any time, effective at the next tick;
- from a channel that isn't restricted and whose payouts staff aren't holding over an integrity case. An open case alone never counts: anyone can send bots at a channel (December 21, 2026).

S.V.E.R Plays and other system channels are featured only when nothing else is live.

### How a channel decides

The engine ticks every 10 seconds per channel. Each switch is one of two kinds:

- **Moment switch:** goes to the eligible stream with the strongest moment right now, if it clearly beats the current stream (once a game moment is over, any moment will do); of equal moments, to the stream that has waited longest.
- **Fair-turn switch:** goes to the eligible stream that has waited longest since it was last featured (never-featured streams first), regardless of moment score.

Timing:
- **A game moment is shown to its end** (Joe's decision, December 23, 2026; before, moments and fair turns strictly alternated and a moment kept the channel for up to 8 minutes). While the featured stream is in a final circle, a clutch or a win, nothing pulls the channel away, not even a raid elsewhere, for at most **12 minutes** on one stream. A stream that was alone on the channel when another went live is also shown to the end of its circle, however long it had been on.
- **When a turn came for a game moment, it ends with that moment**: straight to another moment if there is one, else to a fair turn. A featured stream holds for at least **45 seconds**.
- Any other turn (a fair turn, a chat burst, a raid, even with a game moment in it) lasts **2 to 8 minutes**: a moment elsewhere may end it after 2, and a fair turn comes at 8.
- After **3 moments in a row**, or once moments have run for **4 minutes** in a row, the next switch is a fair turn, whatever else is on: a moment elsewhere still ends a chat burst or a raid after 2 minutes, but the fair turn comes next.
- A stream's moments are at least **5 minutes** apart, and it gets no more once they add up to **10 minutes** on that channel in the past hour. Time it had the channel to itself, or by a staff pick, doesn't count.
- A fair turn skips a stream featured in the last **30 minutes**, unless nothing else is eligible (no dead air).

Because a fair turn comes after at most three moments and turns are limited, every eligible stream in a channel is featured within a bounded time: at most about 11 minutes for each stream live, in some 1,000 simulated days built to be hard (some streams in one long moment after another, the rest quiet).

If the engine fails, the channel holds its current stream; if that stream ends, it falls back to any live eligible stream, then to the "nothing live" view.

### What counts as a moment

Room signals only at launch, each compared with that stream's own recent baseline:

- **Chat burst:** distinct verified chatters per minute well above the stream's normal. Repeated messages, emote-only spam and brand-new accounts count for less.
- **Follow burst:** new follows per minute above the stream's normal.
- **Raid arriving:** a raid (Module 3) landing on the stream.
- **Streamer flag:** a "Flag this moment" button in Creator Studio and `/flag` in chat. It counts only together with another elevated signal, with a cooldown (once every 10 minutes).
- **Game win** (October 25, 2026; migration 0149): a win the game detector sees on screen in the last 90 seconds ("Just won the match", "Just won a round") scores a fixed amount, above a chat burst and below a raid. It uses the frames the auto-clip detector already reads from recorded segments (MW4 today, the category set on the stream). Every live stream has those segments whatever its recording and clip settings, except a channel whose recording staff restricted for copyright. Wins are kept a day in `game_moments`.
- **Endgame** (Clutch Zone, November 3, 2026, Joe's decision to make it a moment rather than its own lane): a Fortnite or Call of Duty: Warzone stream with 10 or fewer players left ("Endgame: 4 players left") or an Apex Legends stream with 3 or fewer squads left ("Endgame: 3 squads left") scores like a win, so the global and battle royale lanes switch to final circles under the same fairness rules. `videos/hud.rs` reads the game's counter from the first frame of each recorded segment: CLIP can't read numbers, so the counter is cut at the stream's own resolution (inside the learned game area) and its digits matched against 10 digit templates per game, searching where the last digit sits and the gap to the next (Apex's 1 is narrow; Fortnite has two HUD scales). Trained on half of the hand-labeled frames and tested on the other half: Fortnite 175 of 181 (7 hours of footage; 5 of the 6 misses read nothing), Apex 191 of 191 (2 hours), Warzone 205 of 232 (7 hours; its see-through counter often reads nothing against a bright sky, and every wrong read dropped a digit). Warzone covers the "Call of Duty: Warzone" and "Warzone 2.0" categories, not Mobile. Misses tend to drop a digit (40 read as 4), so a read counts only within 8 of the last plausible one, a lone misread can't fake an endgame, and 1 never counts (it only shows behind the win screen). An endgame must be seen falling in from above the threshold in the same match, or last a minute and keep falling when the stream was joined in its endgame (a low number that never changes doesn't count): between matches Warzone shows a countdown in the counter's place that falls like an endgame for half a minute. Replayed over the footage, this finds every match's endgame (Fortnite 20, Apex 11, Warzone 9) and none of the countdowns.
- **When a counter stops being read** (Joe, December 24, 2026: "build the staff alert"; migration 0229; `videos::auto::counter_checked`): a game update can move or redraw a counter, and MAGNet would then quietly stop catching that game's final circles. So for Fortnite, Apex Legends and Warzone it keeps, per channel, how long the game has streamed since anyone's counter was last seen counting down (`game_counters`). Seen counting down means at least 20 plausible reads in one match, over at least 90 seconds, that fell by 3 or more. A match clock in the counter's place doesn't do that when its seconds are read, since they start again every minute; that covers the clocks Fortnite and Apex draw today. A clock read by its minutes, a plain countdown longer than 90 seconds or a number that keeps wobbling would still pass for the counter, and the alert would stay silent. On the saved footage the longest wait for it was 12 minutes in 7.4 hours of Fortnite, 3 in 2.1 hours of Apex and 98 in 6.9 hours of Warzone (45 the next longest), so 3 hours leaves Warzone less than twice its worst. Read in the wrong place, or on VALORANT, League, Siege or each other's footage, it never happened, except that Warzone's reader can read Fortnite's players left. Staff get a push and an email when a channel where the counter was read before streams 3 hours of the game without it, or when two channels where it was never read each do. One channel that never showed it isn't enough, because a webcam may cover it. The alert names the game and links the stream, since that streamer's layout or a mode without the counter can look the same. Anyone's next read starts the hours again. Each game alerts at most once a week, and again after a week if it still isn't read, so someone who also plays a mode without the counter doesn't set it off over and over, and a false alarm doesn't hide a real one for long. It covers these three counters only: wins, banners and VALORANT clutches come too rarely to tell a quiet stretch from a broken detector.
- **League of Legends inhibitors** (November 4, 2026): League has no counter, but announces an inhibitor falling with "Ally super minions now spawning!" (the streamer's team took one) or "Enemy super minions now spawning!" (they lost one) in the banner at the top of the screen. `hud::Banner` matches the banner's text rows against one template for each, and a match is a game moment, "Took an inhibitor" or "Lost an inhibitor", scored like a win. In 12 hours of footage (7,999 keyframes, every other banner included) 31 of 32 inhibitor banners matched, the miss caught mid-fade, with no false matches. Today's client draws the same banners higher and smaller and also announces Baron ("Your team has slain Baron Nashor!"), so League segments are read in both positions. In the current one only the bright text is matched (the small text sits on a see-through banner): in 4 hours of 2025 footage (2,372 keyframes) all 11 inhibitor and 2 Baron banners matched, the next-closest banner ("Your team has slain the Voidgrubs!") stayed at 0.36 against a 0.44 threshold, and a real segment reads "Took Baron". Baron rests on only two examples, and the losing side's banners in the current position ("Enemy super minions…", "Enemy team has slain Baron Nashor!") never came up, so they aren't matched yet.
- **Rainbow Six Siege clutches** (November 4, 2026): when a team is down to its last player Siege shows "1 VS n" in the upper middle of the screen. `hud::SIEGE` matches the "1 VS" (sliding up to 4 pixels, since the centred line moves with the width of n) and the "1" on its own, because the whole line can't tell a 1 from a 3; a match is a game moment, "Clutch: last one standing", scored like a win. Across 3.7 hours of footage (3,212 keyframes, every other "n VS m" and operator banner included) all 13 clutch banners matched and nothing else did: other banners score at most 0.65 on the "1" alone, clutch banners 0.82 or more. Categories are matched in any case, without ™ or ®, so "Tom Clancy's Rainbow Six® Siege X" counts too.
- **VALORANT clutches** (November 4, 2026): VALORANT's top bar shows only the agents still alive, packed toward the centre. `hud::VALORANT` checks each portrait slot for a face's detail (an empty slot is the bar's flat tint; across 2.6 hours of footage, empty slots measured under 9 and portraits 27 and up) and calls it a clutch when the streamer's team is down to its centre slot and at least one enemy is alive, in two segments in a row: "Clutch: 1 vs 3". Over 1,865 keyframes that found 33 clutch rounds, every flagged frame checked by eye; the settings menu, whose text lands in the slots, never counts because its one "portrait" isn't in the centre slot. A dead teammate waiting on a revive shows as a dark silhouette and counts as down, which is right for a clutch. The streamer may be the one spectating the last teammate; the moment is still that team's clutch. Every endgame or clutch segment refreshes the moment, so it lasts while the count does and ends 30 seconds after the counter leaves the screen; no endgame in the footage has a gap that long between reads (a death that returns to the lobby, or the Victory Royale screen). Not handled yet: a streamer who stays to spectate after dying keeps showing the counter and could still be featured; no footage of that has been available to tell it apart.
- **Faked game moments** (December 23, 2026): a game moment counts only if the picture is moving in every quarter of the game area within the segment (`probe::moving`; how much is private tuning with a safe default). All 13 real segments of six games moved in every quarter; still pictures cut from them didn't, plain or with a large webcam, a chat box or a scrolling strip over them. Modern Warfare 4's win screens haven't been measured. A signal that stays on for 10 minutes stops counting until it has been off for 90 seconds. This isn't proof against someone determined, so the limits of 5 minutes apart and 10 minutes an hour bound what that gets them (simulated on a channel with 8 live, one stream faking moments all day got 18% of the time beside quiet streams and 30% beside streams in matches), and staff see every switch in the decision log.
- **Crowd** (October 25, 2026): viewers pressing free board controls or voting in polls this minute, against the stream's own normal, under the same rules as chat (verified accounts, real viewers of the stream, the streamer left out, a floor of 3, and not before there's a normal). Paid presses and predictions never count, so a moment can't be bought. A merged co-stream adds its members' crowds.

Not used: viewer count, follower totals, money, faction (MAGNet channels are faction-neutral; the homepage keeps its home-turf weighting).

Later add-ons: game-API detectors, and on-screen detection for more games than MW4 (faction MAGNet channels, CrowdSync activity and MW4 wins are built). Vision needs frame decoding, so it must be measured against the transmux-only rule before it is added.

### What the viewer sees

- One player showing the featured stream, its title, streamer, category and a one-line reason ("Chat is going off", "Fair turn: hasn't been featured today", "Just raided by …").
- Before a switch: a **5-second countdown** with a still preview card of the next stream and a **Stay** button. Stay opens the current stream on its own channel page and leaves the MAGNet channel.
- Under the player: a bar and "Moves on in about *n* minutes". A turn that came for a game moment says "when this moment ends" instead. No time is given for the only stream live, a staff pick, or a turn running past 8 minutes, and the line is hidden during a countdown. The page follows switches in a background tab too, for people listening.
- Chat works as described in "MAGNet chat" below.
- Viewers on a MAGNet channel are ordinary playback sessions on the featured broadcast, so they count for that stream like any other viewer.
- Discovery labels where true: First feature, Returning creator, New creator.
- **After a switch** (added October 7, 2026): a viewer who watched the previous stream gets a "You just watched" card under the player with a one-tap Follow (Log in to follow when signed out) and a link back to that stream (or its channel if it has ended). It lists every member of a merged co-stream. It stays until the next switch replaces it or the viewer dismisses it, for at most 10 minutes. It isn't shown to viewers who only saw the holding card, for their own channel's Follow, or where either side has blocked the other. Follows from it show in the streamer's feature history like any other follow from MAGNet viewers, and never count toward moments.

### MAGNet chat

Each MAGNet channel has its **own chat**, separate from every streamer's channel chat. It merges with the featured stream's chat during a feature and detaches when MAGNet moves on.

- **Between features** (countdown, nothing live): MAGNet chat is its own room. During the countdown it shows "Chat joins *streamer* in 5…".
- **During a feature (merged):** MAGNet chat and the featured channel's chat show each other's messages in real time. Messages from the MAGNet side carry the MAGNet mark so the streamer and their community can see who came from MAGNet. Viewers on the channel page and on the MAGNet channel are in the same conversation.
- **After the switch (detached):** the link closes. Messages sent during the merge stay in both histories; new messages stay in the room they were sent in. The streamer's chat is back to just their channel. A message from an earlier merge that is deleted later (by a moderator, a sweep or staff) also leaves open MAGNet rooms.
- **Open rooms follow the merge without reloading:** a co-stream forming or ending mid-feature, or a streamer turning chat merging off in Studio, moves open MAGNet chats to the right room at the next engine tick (at once for the Studio setting). A countdown resends nothing; the switch itself does, once for every open room on the lane.
- **The channel's rules apply to everything that crosses into it:** its slow mode, link blocking, banned words, followers-only and subscriber-only modes. The channel's moderators can delete MAGNet messages that crossed into their chat and time out or ban those users from their channel.
- **Viewers banned from (or timed out in, or blocked by) the featured channel:** a channel ban means no chat and no signed-in watching (Module 3), and MAGNet doesn't create a way around it. For as long as that channel is featured, the banned viewer:
  - sees a holding card instead of the stream ("This stream isn't available to you. MAGNet moves on in about *n* minutes", or "when this moment ends" or "when it's another stream's turn" when no time is known), with links to other live streams in the same lane;
  - can read MAGNet chat but can't send, because MAGNet chat is merged into that channel's conversation ("Chat resumes when MAGNet moves on");
  - gets no playback session on that broadcast, so they aren't counted as its viewer.
  
  When MAGNet switches, video and chat come back automatically. A timeout works the same way until it expires. If the viewer has blocked the streamer, they get the same holding card. One banned viewer never stops a stream from being featured. As everywhere, signed-out viewing can't be blocked.
- **Flood protection for small channels:** MAGNet senders get an extra slow mode in the merged channel (one message every 3 seconds per person) on top of the channel's own rules. The streamer can turn off chat merging for their channel and stay in MAGNet; MAGNet viewers then chat only in MAGNet chat.
- **MAGNet chat itself** is moderated by staff and follows the platform chat rules (500 characters, latest 100 on join, 7-day expiry, reports).
- **No feedback loop:** messages from the MAGNet side never count toward the featured stream's chat-burst signal, so being featured can't keep a stream featured.

### Co-streams on MAGNet

Co-streams (Module 6, Support) can be picked up by MAGNet:

- **Separate squads:** each member stays its own candidate. When one is featured, the player shows "Co-streaming with …" with links to the others; MAGNet chat merges with that member's chat only.
- **Merged squads:** the squad is **one candidate**. Its moment signals come from the squad's shared chat and all members' follows; its fair-turn wait is the longest wait among its members. When featured, the MAGNet player shows the squad's focused stream with small tabs to switch between members (still one video player), and MAGNet chat merges with the squad's shared chat. Each member's opt-out applies: an opted-out member is left out of the featured squad.
- **Cooldown:** a featured squad puts all its members on the normal cooldown, so a squad can't take repeated turns through different members.
- **Viewers and money:** MAGNet viewers watching a squad count for the stream they're watching. Support spent through the MAGNet channel while a merged squad is featured follows the squad's pooled split.

### What the streamer sees

In Creator Studio:
- Live: whether they're featured, on which channel, and why.
- After: feature history with how long each feature lasted and how many MAGNet viewers stayed to follow or chat (shown to the streamer only, never used for scoring).
- Settings: opt out of MAGNet; turn chat merging off or on; the flag-moment button.
- Last 30 days (November 3, 2026; migration 0154): turns at the top of Live Now that viewers saw, with new follows during a turn or the 10 minutes after, and totals of the feature history. A turn is recorded once per 3-minute slot when the homepage's rotation is loaded (`rotation_turns`, kept 90 days for viewer analytics; this view shows 30), so slots nobody looked at aren't counted. Shown to the streamer only, never used for scoring.

### Staff controls

In `/admin`: enable or disable each MAGNet channel, force a stream onto a channel and release it, emergency stop, and the decision log (each decision with its candidates, signals and reason; kept 7 days). Every staff action is audited.

### Implementation of MAGNet (October 5; `magnet.rs`, migration `0027_magnet.sql`)

- **Lanes:** `global` plus one per Module 4 genre (`magnet_lanes`, created by the engine). Each lane ticks every 10 seconds with the 5-second media pass. `decide` is a pure function of the lane state and candidates. Its `Candidate` type has no field for viewer count, followers or money, so none can affect selection.
- **Eligibility:** LIVE (not reconnecting) for 60+ seconds, an active category (the lane's genre on genre lanes), not opted out, an eligible channel and no integrity case on which staff hold payouts. S.V.E.R Plays (`plays_runtime`) is a candidate only when nothing else is eligible.
- **Switching** (rules of December 23, 2026): `decide` implements the timing under "How a channel decides". `LaneState` carries whether the turn is a switch to a game moment and how many moments ran since the last fair turn and for how long, read from `magnet_features` and `game_moments`. When the lane holds a staff pick or the only stream left, `current_kind` and the open feature's `kind` become `forced` or `only`, so the page stops giving a time and that turn doesn't count as a moment; `last_kind` and `last_moment_at` on `magnet_lanes` are no longer used. A moment must clearly beat the current stream (1.5×) while its turn is still running. Fair turns go to the stream that has waited longest on that lane (never-featured first). A lone eligible stream holds. If the featured stream ends or becomes ineligible, the lane falls back at once; if nothing is eligible, it clears. A failed tick holds the current stream. A unit simulation of a day of matches checks that most finishes are on screen and that no stream waits more than 11 minutes per stream live, worst days included. In simulated days of irregular matches (old rules, then new) the share of finishes shown went from 25% to 79% with 4 streams, 27% to 69% with 8 and 11% to 37% with 20, and the longest wait from 24 minutes to 28 with 4, 65 to 46 with 8 and 138 to 79 with 20. On days built to be hard, the longest wait found was 43 minutes with 4 live (24 under the old rules), 76 with 8 (69) and 208 with 20 (224); on a single such day it can be up to 19, 31 and 56 minutes longer than under the old rules. These assume every endgame is read.
- **Signals** (each against the stream's own last 30 minutes; hardened October 7, below): distinct verified chatters per minute (accounts under 7 days count half; MAGNet-side messages never count), verified follows per minute, a raid arriving in the last 2 minutes, and the streamer's flag. The flag adds only to another elevated signal and can be used once every 10 minutes (Studio button or `/flag`). Thresholds come from `MAGNET_TUNING_FILE`; the repo holds safe defaults.
- **Viewers:** `/magnet` and `/magnet/{genre}`. A switch is announced 5 seconds ahead with a still of the next stream and Stay. The player plays the featured broadcast, so its sessions count for that stream; leases are tagged with the lane for Studio history only. Viewers banned from, timed out in, or blocked by the featured channel get the holding card (no playback session) with other streams in the lane.
- **MAGNet chat:** a lane's own room stores `chat_messages` with no channel and `origin` = the lane. A feature is marked `merged` (migration `0049`) once its chat merges, and the room's history keeps the channel's messages from every merged feature window, so the conversation from a merge stays after the switch while new channel messages stay in the channel. While a stream is featured and its streamer allows merging, MAGNet messages are sent through that channel's normal chat path, so all its rules apply, plus 3 seconds per MAGNet sender. They're stored in its chat with `origin`, shown with the MAGNet mark, moderatable by its moderators, and excluded from burst signals. The room shows its own messages plus the channel's chat since the feature began, and detaches at the next switch (`/api/magnet/{lane}/chat`, `/api/magnet/{lane}/ws`). Held viewers can read but not send. While merged, the room's snapshot carries the merged chat's `emotes` (a merged co-stream's members' united) and `allow_signatures`, and an emote change there is sent on as an `emotes` frame; MAGNet's own room has none. Room messages can be reported, and staff removal updates open rooms.
- **Studio** (Creator Studio → MAGNet): featured now, opt-out, chat merging, the flag, and 30-day history with MAGNet viewers and who followed or chatted. **Staff** (Admin → MAGNet): lanes, enable/disable, force/release, emergency stop and the decision log, all audited.
- **Co-streams** (October 6): `candidates` folds a live merged squad's eligible members into one `Candidate` whose `members` lists their broadcasts; opted-out or otherwise ineligible members are left out, and a squad with one eligible member is an ordinary candidate. Its chat signal reads the squad's shared chat (members and MAGNet-side messages never count), follows and flags add up across members, a raid on any member counts, and its wait is the oldest `last_featured` among them. The host is shown first, unless another member is in a game moment when the switch happens (December 23, 2026; a squad already on screen keeps its picture, and viewers have the tabs); showing any member counts as showing the unit, and staff can force any member. A feature writes one `magnet_features` row per member, so they share the cooldown and each sees it in Studio. `/api/magnet/{lane}` returns the squad: tabs for a merged squad's featured members (one player), links for a separate squad's other members. While a merged squad is featured, MAGNet chat merges with its shared chat under every member's rules (`co_stream` in the room snapshot); a ban, timeout or block by any member, or a shared-chat restriction, gives the holding card. Chat merging needs every member to allow it. Tributes still can't be sent from MAGNet chat, so the pooled split has nothing to route yet.
- Coverage: the `magnet` unit tests (timing, game moments shown to their end, limits, cooldowns, own-baseline signals, finishes and waits over a day, a co-stream as one unit) and `tests/streams/magnet.rs` (eligibility, countdown and switch, a small-stream chat burst, the no-feedback rule, holding, MAGNet chat merge and detach, channel rules and slow mode, reports and removal, Studio, staff and audit; a merged squad as one candidate without its opted-out member, shared cooldown, tabs, holding on any member's ban, chat merged into the shared chat, a shared-chat moment). `tests/streams/teams.rs` checks MAGNet chat shows a featured squad's shared room, and `scripts/check-discovery.cjs` the tabs and co-stream links.

### Hardening (October 7, 2026; migration `0044_magnet_hardening.sql`)

A review against the auto-switching channel MAGNet reinvents found that its moment detection was its weakest point: whatever it read could be gamed, broke without warning, or rewarded being featured. MAGNet's room signals are hardened the same way:

- **Only real viewers count.** A chatter or new follower counts toward a stream's moment only if viewer integrity counted their session on that broadcast (for a merged co-stream, on any member's) and doesn't exclude it now. Chatting or following without watching does nothing. The baseline follows the same rule, so the comparison stays like for like.
- **MAGNet's own audience never counts.** People MAGNet brought to a stream (sessions tagged with the lane) are left out of its chat and follow signals. Before this, follows from MAGNet viewers raised the featured stream's score and made it harder for another stream to beat it. A session is tagged only if it started while that lane was featuring the broadcast, so a client can't tag any other session.
- **No money in signals.** Tributes and Skills (paid messages) are left out of chat signals.
- **Low-effort chat counts half** (`low_effort_weight`): a chatter whose messages in the minute were all emote-only (only the channel's emotes) or copy-pasted (the same text another chatter sent in that room within a minute). Accounts under 7 days still count half (`new_account_weight`); the two multiply.
- **Raids** count as a moment only if at least one viewer the integrity check doesn't exclude actually arrived with the raid, and only the first raid between two channels (either direction) in `raid_repeat_hours` (24). Friends trading raids can't trade moments.
- **Viewers MAGNet sends don't look like viewbots.** A committed feature explains every arrival on its broadcasts for its first two minutes (`magnet::explains_burst`). After that, the arrival-spike rule still leaves out sessions MAGNet brought: those tagged with a lane that was featuring the broadcast when they started, so a tag alone proves nothing. A small stream's MAGNet audience counts for it straight away instead of sitting in a 5-minute provisional window; other sudden arrivals on the same stream still trigger it.
- **Countdown recovery.** If the next stream ends or becomes ineligible during the 5-second countdown, the countdown is cancelled (`cancelled` in the decision log) and the lane decides again in the same tick. If the current stream ended too, the lane falls back at once instead of showing nothing until the next tick.
- **Ended staff picks are released** automatically (`released` in the decision log), so Admin never shows a force that can no longer take effect.
- **Lane health.** A lane whose ticks fail keeps holding its stream, as before, and records since when (`failing_since`, `failures`). Admin → MAGNet marks a lane as stalled when its ticks are failing or it hasn't ticked for six ticks. One successful tick clears it.
- **"You just watched"**: `GET /api/magnet/{lane}` returns `previous` (the lane's last feature that ended in the past 10 minutes: its reason and each member's name, avatar, whether they're live, whether the viewer follows them, and whether it's the viewer's own channel; channels either side blocked are left out). The page shows the card only for streams it actually played (`JustWatched`). The MAGNet page's column now stacks in the player area of the watch grid, so the card sits under the player and above chat on phones. `tests/streams/magnet.rs` covers the API (signed out and in, following, blocks) and `scripts/check-discovery.cjs` the card (only after watching, never after a holding card, one-tap Follow, dismiss).
- Coverage: the hardening scenario in `tests/streams/magnet.rs` (non-viewers, MAGNet's audience, copy-paste, emote-only, paid messages, follows, raids with and without arrivals and a raid traded back, countdown recovery, the stale force, stalled lanes and the spike rule).

Considered and not adopted: a split-screen of several moments at once breaks the one-player rule, and computer-vision detection stays a later add-on (game state read from pixels breaks whenever a game changes its interface; game APIs come first).

### Fairness review (October 16, 2026)

An outside review of the code found ways around the rules above; all are closed (migration 0114):
- **No moments before there's a normal.** Chat and follow signals count only once a broadcast (or merged co-stream) has 10 minutes of history (`baseline_min_seconds`). Before that its baseline is near zero, so the score would be a raw count, which favors big rooms, and a restart would reset it. A raid still counts at once.
- **Categories settle before genre lanes.** A stream joins a genre lane only once its category has been unchanged for 10 minutes (`category_settle_seconds`, `stream_settings.category_changed_at`), so hopping categories can't collect a first-time turn on every lane. Global and faction lanes don't depend on category.
- **Only first follows count.** Follow signals use `follow_firsts`, so unfollowing and following again can't fake a burst.
- **Squads share the cooldown, as specified.** A merged squad's wait is still its longest-waiting member's, but its cooldown runs from any member's latest feature.
- **What a viewer can't watch stays hidden everywhere on the page.** The countdown preview and holding-card suggestions leave out labeled streams for under-18 viewers and blocked channels, as do staff spotlights and "recently live".
- **A restart isn't "just went live".** A broadcast starting within 30 minutes of the owner's previous one ending is a restart.
- **Side features can't stall a lane.** A failing spotlight chapter rolls back only itself.
- Staff can force only a stream the lane could show; staff spotlights rotate at the front of the list; `language=mine` with no languages doesn't empty the list; rotation and thumbnails no longer hold extra database connections.

### Audit (November 16, 2026)

A review of the built module against this spec. Fixed:
- **A mature-labeled channel's chat stays closed to under-18 accounts in MAGNet chat.** The channel's own chat was already closed to them, and sending from MAGNet chat was refused, but the merged room still showed them that channel's messages. Now the room leaves those messages out for them (from this merge and earlier ones, and for a merged co-stream with one labeled member), sends them no new ones while the merge lasts, and shows "Chat resumes when MAGNet moves on". A featured co-stream's member list leaves out what the viewer can't watch, as every other list there does: labeled members for under-18 accounts, and channels blocked in either direction (December 21, 2026).
- **The countdown lasts 5 seconds.** A lane that announced a switch wasn't looked at again until its next 10-second tick, so the countdown sat at 0 for another 5 to 10 seconds. A lane is now due as soon as its countdown ends (the engine's pass runs every 5 seconds, so a switch can land a second early).
- **First feature** is shown until one of the streamer's features has ended. It counted feature rows before, so the label disappeared whenever two lanes (Global and their faction's) picked a new stream in the same tick.
- **The decision log** records the crowd and game-detector signals too, so a "Just won the match" or "Chat is playing along" switch can be explained from the log.
- Screen readers hear a countdown once, not once a second.
- **Creators take priority over S.V.E.R Plays in discovery** (Joe's decision, November 16, 2026). Plays stays in Live Now, browse, search and Up next so viewers can find it and play along, but it is listed after every live creator, the rotation pointer moves through creators only (Plays takes no 3-minute turn at the top while one is live), and Up next offers it only after every creator. With no creator live it is first, as before. MAGNet lanes are unchanged: they feature Plays only when nothing else is eligible.

## Spotlights

- **Automatic:** a stream gets a spotlight slot on the homepage the first time it ever goes live, and when it returns after 30 or more days away.
- **Staff spotlights:** a short reason shown publicly; at most 14 days long; at most one active per channel; a 7-day cooldown before the same channel again; audited.
- Spotlights rotate like everything else; there is no paid spotlight.

## Thumbnails

Preview cards need a still image of each live stream. Generate one keyframe snapshot per live stream about once a minute. This decodes a single frame and never re-encodes or alters the stream.

Cards and the homepage rotation show the full frame inside their 16:9 area, with letterboxing when needed. Visible stills refresh about once a minute; hidden tabs and offscreen cards do no refresh work. Missing, failed or stale captures show the category label. The image endpoint resolves the latest capture when requested, so a lazy image cannot refer to a previously deleted still. It serves only eligible live/reconnecting broadcasts and captures less than three minutes old, with no browser caching and no playback lease.

## Storage and API outline

Chat messages gain an origin (channel or MAGNet channel) so merged messages can be shown, moderated and excluded from burst signals. Tables: MAGNet channels and their state (current, pending and forced stream; lock and hold times), per-stream feature history and cooldowns, the decision log, streamer MAGNet settings, flag moments, spotlights. Signals are computed from existing chat, follow and raid data plus playback-lease levels; no new tracking of viewers. A Postgres-backed job runs the engines; the realtime switch and countdown events go over the existing WebSocket. No Redis.

## Not in this module

- Computer vision and game-API detectors, CrowdSync signals (later).
- Surge (a collective hype event funded by support) belongs with Support or later, and never feeds MAGNet.
- Auto-clips of featured moments belong to Module 8 (VODs and clips).
- Personalization from watch history.

## Legacy notes

The legacy MAGNet was reviewed on October 3, 2026. Kept: hold, maximum-duration and no-cooldown-when-alone rules, public reasons, creator reasoning, opt-out, spotlight limits, and "game API first, vision second, audio never decides". Dropped: paid votes and money-weighted scoring, viewer-count inputs, the 120-setting configuration, the unused machine-learning model registry, two pre-buffered video players, and the vision pipeline that never ran in production.

## Labels and language (October 6, 2026)

The mature label and stream language ([CHANNEL_ADDITIONS.md](CHANNEL_ADDITIONS.md)) never change rotation order. Language filters narrow a list; mature-labeled streams are removed after ordering for under-18 viewers only, the same way blocks are.

## Done when

A signed-out visitor reaches a live stream in one click from the homepage; every live stream reaches the top row within a rotation cycle; the watch page and stream-end countdown move viewers to another live stream; search finds channels and categories; empty states show recent channels. On the Global MAGNet channel and each genre lane: a chat or follow burst on a small stream triggers a moment switch with a countdown and a reason; a game moment is shown to its end, a fair turn comes after at most three moments (or 4 minutes of them) and every eligible stream is featured within the bound; hold, maximum time, limits and cooldowns work; opted-out, restricted and integrity-flagged streams never appear; MAGNet chat merges with the featured chat under the channel's rules and detaches on switch, viewers banned from the featured channel get the holding card and can't send until it switches, and merged messages don't count toward the burst signal; merged co-stream squads are featured as one unit; money and viewer count provably have no effect on selection; streamers see their feature history; staff can force, release and stop a channel.
