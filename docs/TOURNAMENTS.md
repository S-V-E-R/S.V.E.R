# Guild tournaments and casters

**Status:** built December 26, 2026 at Joe's direction ("It's easy to market to orgs if we already support what they're trying to do"), with the formats, rosters, records and caster showcase from the two outlines Joe sent the same day. Live since December 27, 2026. Shipped early: not one of the nine modules.

A guild runs its own tournament on S.V.E.R: signups, check-in, matches, results, casters and OBS overlays. A viewer can follow it without an account.

## Who can do what

| Person | Can |
| --- | --- |
| Guild leader and officers | Host, edit, seed, start and cancel; check in or remove entries; set and correct results; set match times; invite casters and give them matches |
| Any verified account in good standing | Sign up, or join a team by its captain's link. They don't need to be in the guild. Someone the guild blocked, or who has a block with its leader, can't |
| Captain (whoever signed the team up; a solo player is their own) | Share the team link (its code is in the `#` part, so it never reaches a server log), remove teammates, check in, report scores, withdraw |
| Caster | Accept or decline, take matches, choose the match on the cast |
| Everyone, signed out included | See the page, bracket, standings, teams, casters and overlays |

## Setup

- **Formats:** single elimination (optional third-place match), double elimination (optional bracket reset), Swiss, and round robin (up to 16 entries). Swiss and round robin can end in a single or double elimination playoff.
- **Teams:** solo to 10 a side, with up to 5 substitutes. 4 to 64 entries. Teams lock at the start.
- **Matches:** best of 1, 3, 5 or 7, with a separate length for the final.
- **18+:** optional, by the date of birth on the account. Picking a game with a mature rating switches it on in the form.
- **Changes:** once someone has signed up, the game, team size and 18+ setting are fixed, and substitutes can only go up. A new start time clears check-ins and tells every captain.
- A guild can have 3 open or running tournaments at once.

## From signup to result

1. **Signups** stay open until the start or until it's full. A player gives an in-game name, which only the tournament's players and the guild's managers see.
2. **Check-in** opens an hour before the start. A team needs its full size to check in, and a teammate leaving undoes it.
3. **Start** is a manager's button, from the start time on. Entries that didn't check in are removed. Seeds the managers set come first; the rest are drawn at random. Two entries are enough.
4. **Scores:** both captains report. The same score from both stands; different scores go to the managers. A manager can set a result, or a forfeit, at any time.
5. **Corrections:** a manager can change a result until a match that depends on it has been played or has a score reported. Correcting a Swiss result draws the next round again.
6. **Withdrawals** after the start give the opponent the match. A tournament ends when no match is left, and shows its champion and places.

A tournament nobody starts within a day of its start time is cancelled, as is any open or running one when its guild closes.

## How matches are drawn (`guilds/bracket.rs`)

- **Elimination:** seeds are spread so 1 and 2 can only meet at the end, and byes go to the best seeds. In double elimination, people who drop to the lower bracket are placed away from those they already played. With the reset on, whoever comes from the lower bracket has to win the grand final twice.
- **Swiss:** either a set number of rounds (3 to 9) or play until 2 to 4 wins (through) or the same number of losses (out). Each round pairs equal records, upper half against lower half by seed, with no rematch while another pairing exists. When a group is uneven, as few pairs as possible cross records. An odd one out gets a bye, which counts as a win; nobody gets a second while someone hasn't had one.
- **Round robin:** everyone plays everyone once. With an odd number, one entry rests each round.
- **Standings:** record, then Buchholz (wins of everyone they played), then Sonneborn-Berger (wins of everyone they beat), then game difference, then seed.
- **Playoff:** everyone who reached the wins, or the top 2, 4, 8 or 16, seeded by the standings.

## Casters

Up to four, each play-by-play, analyst or host. An invitation is private until accepted. Casters are shown with their role and matches, and with a Watch link while they're live. To show players' streams beside their own, a caster uses a [co-stream](SUPPORT.md).

## Overlays

Three public OBS browser sources, refreshed every five seconds: `/overlay/tournament/{id}` (the match on the cast, with its casters), `?view=bracket` and `?view=standings`. The last two scale to fit the source. To stay readable, the bracket starts at the round of 16, or in double elimination at the first rounds with four matches or fewer; the page shows every round.

## Records

A player's matches won and lost show beside their name in a tournament. Finished tournaments, with place and record, and tournaments cast are on the channel's About tab. Byes don't count; forfeits do.

## Rules

- **No money moves through S.V.E.R.** There are no entry fees and no held prize money. The guild provides any prizes, and the form and page say so.
- Tournaments change nothing in MAGNet, XP, Valor or faction influence.
- The form tells hosts to check the publisher's tournament rules, since some games need a license.
- A tournament can be reported and removed like a guild page (`tournament` in `safety.rs`), and carries the Take It Down link.
- Notifications ([NOTIFICATIONS.md](NOTIFICATIONS.md)) go only to people taking part or running it. Hosting and cancelling are in the guild's log. Starts, removals and results set by a manager are in the tournament's own log, which its managers see.

## Not built

- Entry fees, prize pools and payouts: Joe's decision, and they need legal advice first.
- Game statistics (kills, maps, agents), which need each game's own data; group stages; waitlists; sponsor placements; leaderboards across tournaments; embeds on other sites; exports.

## Done when

A guild hosts a tournament in each format; solo players and teams with substitutes sign up and check in; matching reports advance a match and different ones go to the guild; a correction, a withdrawal and a bye all land right; a Swiss stage feeds its playoff; casters accept, take matches and show an overlay; the champion and records appear; nothing changes discovery. Covered by `guild_tournaments` (`tests/streams/tournaments.rs`), the unit tests in `bracket.rs` and `lib/tournaments.test.mts`. Left: one real tournament on the live site, and Joe's acceptance.

## Implementation

- API: `guilds/tournaments.rs` (rules and routes), `guilds/bracket.rs` (matches and standings, no database). Migration `0238_guild_tournaments.sql`: `tournaments`, `tournament_entries`, `tournament_players`, `tournament_casters`, `tournament_matches`, `tournament_cast`, `tournament_events`. Every action locks the tournament's row.
- `GET /api/tournaments` (open, and running ones that started in the last two weeks), `GET` and `POST /api/guilds/{slug}/tournaments`, `GET` and `PATCH /api/tournaments/{id}`, `POST /api/tournaments/{id}/actions`, `GET /api/channels/{username}/tournaments`.
- Web: `/g/{name}/tournaments/new`, `/g/{name}/tournaments/{id}` and `/edit`; lists on the guild page and `/guilds`, only once there is one.
