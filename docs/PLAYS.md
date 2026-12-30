# S.V.E.R Plays

Expanded October 3, 2026 by Joe. S.V.E.R Plays is S.V.E.R's own always-on channel where chat plays a game together, and an AI player keeps it going when nobody is watching. It stays its own project (the runner lives in the `S-V-E-R/Plays` repo) and talks to the platform only through the internal interface in [LIVE_STREAMS.md](LIVE_STREAMS.md#sver-plays). This file is the product spec for both sides.

## What it is

- A game runs in an emulator on the server, and its video is sent to S.V.E.R like any other stream.
- Chat controls it: viewers type commands (`up`, `a`, `start` …) or use the vote panel under the player.
- When no verified viewer is watching, the AI player takes over so the game never stops. As soon as a real viewer is counted, control goes back to chat.
- It is also the stream S.V.E.R uses to monitor live delivery and viewer integrity, because it is always on.

## Games

- **The game cycles**, like the games any streamer plays. Pokémon Yellow is the current game. When a game is finished, or on a schedule, the community votes on the next game from the Plays library (see "Next game" below).
- Each game is an adapter in the Plays runner: controls, a save state, and the game events it can read (for milestones).
- The runner keeps one shared community save per game, written every 60 seconds and on stop, and restores it after a restart.
- Ownership note: every game in the library is run from a legally owned copy, and S.V.E.R never distributes game files, saves or AI models. Before rewards attach to a game, a lawyer reviews running it as S.V.E.R's own channel.

## When it's built

| Step | When | What |
| --- | --- | --- |
| 1. Move | Right after Live streams closes | Plays runs on the new API: integrity-based control gate, counted-session votes, Democracy and Anarchy, stream-time vote windows, the controller board (the first CrowdSync board), reliability fixes |
| 2. Fill empty moments | With MAGNet (Module 5) | Plays is always listed on the homepage, after every live creator, and fills MAGNet channels when nothing else is live |
| 3. Faction credit | With Factions (Module 4) | Milestones credited to the faction whose votes drove them |
| 4. Rewards and milestones | With Support (Module 6) | Capped Engagement Valor for voting; milestones and badges from real game events |
| 5. Next game vote | After step 4 | The community picks the next game from the library |
| With CrowdSync (Module 7) | | CrowdSync generalizes the Plays board so every streamer can build boards |

## Who can control the game

Decided earlier, in [LIVE_STREAMS.md](LIVE_STREAMS.md#sver-plays):
- The AI player plays only after no signed-in, verified viewer has been counted for the grace period (60 seconds). Missing or stale counts mean chat mode: humans always win.
- A vote counts only if the voter has a Counted or Trusted viewing session on the Plays broadcast. Chat-only accounts, guests and excluded sessions can't vote.

## Input modes

- **Democracy (default):** each window, every eligible viewer gets one vote; the most-voted command runs; ties are random; an empty window runs nothing. Window length scales with the number of counted voters (3 to 6 seconds, as in legacy).
- **Anarchy:** every eligible command runs in order, limited to one command per viewer per second and a total of 10 commands per second (**Proposed**).
- **Switching modes:** chat votes on the mode. A switch needs a clear majority of counted viewers (**Proposed:** 75% of votes in a 30-second vote, at most once every 5 minutes), so a few accounts can't flip it.
- **Fair for delayed viewers:** vote windows run on stream time. A viewer 3–5 seconds behind gets the same window as a viewer 1 second behind, and votes are matched to the window the viewer was actually watching.
- The command list is per game; `select` and other disruptive commands can be limited in Anarchy.

## The controller board (decided October 3, 2026)

Plays is the **first CrowdSync board**. It is built in step 1 using CrowdSync's board format ([CROWDSYNC.md](CROWDSYNC.md)), so it proves the board design early; Module 7 later opens board building to every streamer. The design is on the S.V.E.R design canvas ("Watch pages: S.V.E.R Plays").

- **Placement:** directly under the player, above the streamer bar's details; chat stays on the right. On phones it stacks under the player.
- **Controller:** laid out like a game controller: D-pad on the left, Select and Start in the middle, B and A on the right. The buttons come from the current game's command list. Each button shows its live share of the current window's votes as a percentage and a fill; the leading button is outlined; the viewer's own vote is highlighted. Real buttons, keyboard reachable, with labels for screen readers.
- **Control status bar:** the mode (Democracy or Anarchy), who is in control ("Chat is in control" or "AI is playing · vote to take over"), a countdown to the next input in stream time with a progress bar, and the viewer's current vote.
- **Input history strip:** the last 10 inputs that ran, each marked with the faction color of the voters who won it.
- **Faction tug-of-war:** each faction's share of winning votes this hour.
- **Milestone tracker:** progress to the next milestone (for example "Badge 3 of 8") and the last milestone with its faction credit.
- **Mode switch:** a vote bar showing progress toward the 75% needed, with a Vote button and the time left.
- **Chat:** typed commands still count as votes and show as small command chips; the window results and milestones appear as quiet system lines.
- Guests see the board but get a sign-in prompt instead of voting; viewers without a counted session see why they can't vote yet.

## Rewards and milestones (step 4)

- **Voting earns the Plays channel's Engagement Valor**, capped per account per day (**Proposed:** 200 a day). Only Trusted sessions earn.
- **Milestones come from the real game**, read by the game's adapter: badges, captures, story beats, levels, finishing the game. The legacy "expedition" meters, which never read the game, are dropped.
- Each milestone appears on stream and in a Plays milestones page with the date, and everyone whose votes counted in the hour before it gets a Plays badge for that milestone.
- No Purchased Valor or money is involved.

## Faction credit (step 3)

- When a milestone happens, the faction with the most counted votes in the windows leading to it gets the credit.
- A Plays faction leaderboard shows milestones per faction for each game and season.
- Faction influence from Plays counts only as ordinary chat participation, under its existing cap. The legacy +50 influence per window is dropped.

## Filling empty moments (step 2)

- Plays stays discoverable at all times: it is always in the homepage's live row, browse and "Up next", so viewers can find it and play along even while creators are live.
- Creators always come first there. Plays is listed after every live creator and never takes a turn at the top of the rotation; it leads only when no creator is live (decided November 16, 2026).
- MAGNet channels are stricter: a lane features Plays only when nothing else is live and eligible, per [MAGNET.md](MAGNET.md).
- Not built yet: the "S.V.E.R Plays: no one's live right now, play along" label for when Plays is filling an empty view.

## Next game (step 5)

- When the current game is finished, or at a scheduled rotation, chat votes on the next game from the library (3 to 5 choices shown on stream).
- The vote uses the same counted-viewer rules. The current game's save is kept, so it can come back later.

## Reliability fixes (step 1)

Review fixes, October 16, 2026 (from an independent review): a vote counts only from a signed-in, verified account with a Counted or Trusted session on the Plays broadcast, on buttons and in chat; the AI's viewer count is those same people (guests and chat-only accounts never keep the AI off); a button press is checked for bans and timeouts but never goes through chat's AutoMod or slow mode; ties are random. The watchdog also reads the runner's own heartbeat, so a hung game loop (whose audio still keeps the stream's segments coming) or an AI-mode picture that hasn't changed for three minutes restarts the game (how that is measured changed on December 29, below); an unreachable origin no longer counts as a stopped picture. Still open from step 1: stream-time and voter-scaled windows, Anarchy and the mode-switch vote, and the controller board.

Command bus, October 16, 2026 (review finding 2.3): the runner and the bridge no longer use the legacy stack's shared, unauthenticated Redis. Plays has its own Redis container, listening only on the server's loopback interface, on its own Docker network, with no persistence and a 16 MB limit. Its password lives only in root-only server files; the container copies it to a tmpfs before Redis drops to its own user, so it never appears in `docker inspect` or a process list. Logs show the Redis host only (`start.sh`) and Redis errors by class (S-V-E-R/Plays#9). The password rotation steps are in the private operations notes.

Stalled story, November 16, 2026: the AI paced two tiles for 12 days and nothing noticed, because the picture kept changing. The runner's heartbeat now carries the game's story marker (`progress` in `runner.json`: objective, badges and party levels for Pokémon Yellow), and the watchdog counts AI-mode time without any of those numbers passing its best so far (the AI's own rewinds replay old ground, which is not progress). After two hours (`PLAYS_STALL_SECONDS`) it reports "no story progress" through the same bridge and staff email, once, then once a day while it lasts; time under viewer control is not counted and the game is not restarted, since the same save would walk into the same spot.

False alarms, December 29, 2026: the AI walked in and out of one doorway from December 11, and the watchdog restarted the game 178 times between December 14 and 29. It compared one picture a minute, so a loop with only a few pictures could show it the same one three times running (the likeliest cause; the old log gave no reasons). The runner now looks every second and reports when the picture last changed (`changed` in `runner.json`), and only an AI-mode picture still for three minutes counts as stopped. Every restart is logged with its reason. Staff are emailed when a restart didn't bring the picture back, or once a day when there have been three or more restarts in 24 hours; a single restart that worked is only logged. A picture that starts and then freezes again after every restart is reported as repeated restarts. Reports stay up for 61 minutes, because Core emails at most once an hour and a ten-minute report soon after another alert was never sent. A new run of the game starts its story count afresh: the count had still been measuring against the run finished in November, so the stall was never reported as this run's. The stall count now watches the story objective alone: three hours of AI play (`PLAYS_STALL_SECONDS`) without a new furthest objective is reported, with its number. Level-ups had been resetting it, so an AI walking in circles through random battles was never reported.

Status, October 7, 2026: crash restart, Postgres vote state, the channel setting, no recording and co-streams were already in place. The stream now runs at real time: the adapter had emitted in-between frames faster than real time and the runner padded on top, so about 3 seconds of video went out per second and HLS viewers stalled. Every frame now takes one wall-clock slot, and ffmpeg stamps frames with the wall clock at a constant rate as a backstop. Alerts: `infra/plays/watchdog.py` runs every minute beside the game, restarts it after two checks without a moving picture (at most once every five minutes), and reports the problem through the bridge; Core emails staff admins when a problem, a silent bridge or an offline stream lasts more than two minutes, at most once an hour (migration `0047`). Game audio is on (October 7): each emulated frame's sound goes to a short queue, and a separate thread feeds ffmpeg exactly real-time audio, padding with silence and dropping the oldest samples past 200 ms, so audio can never stall the picture or the game. The legacy headless OBS service is disabled.

- The runner's start script currently keeps reporting "running" when the emulator crashes, because it waits on the endless video loop. It must exit and restart when either process stops.
- Vote state moves from one in-memory process to Postgres, so a restart doesn't lose votes or cooldowns.
- Alerts for a frozen picture, a stalled game or a stopped stream (Plays is the monitoring stream, so its own health must be watched).
- Smoother picture (more frequent input steps) and game audio, once their timing is verified.
- The username `sverplays` is no longer hardcoded; the Plays channel is a setting.
- Recording: the 24/7 Plays channel is never recorded or clipped (Module 8). Its segments are acknowledged and discarded, whatever its channel settings say, so it cannot fill recording storage.
- Co-streams: nobody signs in as the Plays channel, so it joins a co-stream as soon as it's invited, but only by the one streamer set in `plays_runtime.costream_host_id` (a user ID, set by an operator; migration `0041`). Invitations from anyone else stay pending and expire. In a merged co-stream's shared chat, game votes from chat count for the Plays channel (November 20, 2026), under the usual watching rule.

## Done when (step 1)

On the new API, Plays streams continuously; bots, guests and chat-only accounts can't vote or keep the AI off; a real viewer takes control back within about a minute; Democracy and Anarchy work and the mode switch needs a clear majority; the controller board shows live vote shares, the control status, input history, tug-of-war and milestones; votes from 1-second and 5-second viewers land in the right windows; a crash restarts the stream automatically and an alert fires on a frozen picture.
