# Copy deck

Taglines and descriptions carried over from the legacy site on October 3, 2026, at Joe's request. Use these exact lines when a page is built. They follow the copy rules in [DESIGN.md](DESIGN.md): no comparisons with other platforms, no personal hardship story.

## Site-wide (in use)

| Where | Copy |
| --- | --- |
| Home page title | S.V.E.R (SVER) Live Streaming — Find Your People. Forge Your Legacy. |
| Home page, one plain line above the banner for guests | S.V.E.R (SVER) is live streaming for people who play, build and make. |
| Site description | A live streaming platform built on community. Choose your faction, grow with your people, and get discovered: every live stream gets a fair turn. |
| Footer tagline | Your people are here. Your destiny is yours to forge. Choose your faction. |
| App manifest | S.V.E.R - Streaming Vigorously Ensures Revenue · "Join the warfront. Choose your faction. Stream with purpose." |
| About, "What we stand for" | At S.V.E.R you forge your destiny, with those around you or on your own. You only go as far as you allow yourself. |
| Factions page | Three factions. One family. · S.V.E.R is built on a simple truth: people do not just want to watch. They want to belong. |
| Factions, shared truth | Every type of creator belongs here. Your faction is not about what you stream. It is about how you show up. / No faction is better than another. Each is a different expression of the same drive to compete, grow, and build something that matters. / Myria grinds. Aetheron studies. Glint connects. None of them are wrong. All of them are necessary. |
| Help | Answers that get you unstuck. |
| Contact | We read everything. |
| Footer, beside the copyright | Matthew 5:16 (Joe's favorite verse; the reference only, small and dim, like the verse printed on a cup: discreet but easy to find) |

## Search

How S.V.E.R describes itself to search engines (December 29, 2026). The code is `apps/web/lib/seo.ts`.

- **Name:** S.V.E.R, with SVER and sver.tv listed as its other names. People type "sver", so the home page says SVER in plain text too.
- **Titles say what a page is** ("Browse live streams", "Fortnite live streams"), then the name.
- **Videos:** live streams, clips, recordings and Beacons carry the details Google needs to list a video. `robots.txt` lets crawlers fetch their stills and share files and keeps the rest of `/api/` closed.
- **Sitemap:** public pages, channels with something on them, guilds, public clips, recordings and Beacons, and categories streamed in the last 90 days. An empty category page has nothing of its own, so it stays out.
- **Streaming guides** (`GUIDES`, one page each under `/help`) answer a question people search for, on any platform first and on S.V.E.R second. Add one only when there is something true and useful to say. Check OBS steps against OBS's own knowledge base, and link other platforms' rules rather than repeat them.

## Factions (in use)

| | Myria | Aetheron | Glint |
| --- | --- | --- | --- |
| Title | The Vanguard | The Arcane | The Sovereign |
| Creed | Earn everything. Accept nothing. | Always learning. Never finished. | All are welcome. None are forgotten. |
| Belief | We believe nothing is given. Everything is earned through discipline and conviction. | We believe mastery comes from curiosity. Every answer is the start of a better question. | We believe the strongest force on any platform is a room where everyone belongs. |
| For | Creators who wake up and choose the hard path, who believe results are earned, not handed out. | Thinkers who would rather understand something completely than just beat it; teaching others is how they learn. | Hosts and community builders who make people feel seen, and who leave the door open behind them. |

## Lines for module pages

These modules have shipped. Not every line below is on its page.

| Page (module) | Copy |
| --- | --- |
| Home hero, signed out (MAGNet) | **Find your people. Forge your legacy.** Watch live channels, follow creators you care about, and build your community. |
| Home, closing call to action | **You only go as far as you let yourself.** You don't need the biggest channel or the loudest voice. You just need to show up. |
| Home, war map section (Factions) | Control the map. Own the platform. |
| Home, creators section | At S.V.E.R, your size doesn't define your value. Your passion does. |
| Faction hub header (Factions) | Declare your allegiance. · Choose the faction that fits how you build, learn, or lead. |
| MAGNet Hype (MAGNet) | Watch the most exciting moments on S.V.E.R, with every stream getting its turn. Lanes: "Watch the hottest live gaming moments", "Watch live art, builds and reveal moments", "Watch live music and performances". |
| Beacons (Beacons) | Stream moments, clips and community highlights that lead back to live channels. |
| Browse (MAGNet) | Discover live streams, creators and communities. |
| Creator tiers page (Support) | Scout, Trailblazer, Pioneer and Pathfinder: how the creator ladder works, including subscription splits and VOD retention. |
| Founders (Phase 2) | **Operation: Foundation.** Before we deploy, we secure the supply lines. |

## Not carried over

- Comparison copy (the "Everywhere else" table, blog posts naming other platforms, "alternative" search keywords).
- The public note about the founder's personal pledge on the Founders page.
- The legacy "TIDA Policy" page, which used the acronym for "Transparency, Integrity, Data, and Accountability". On the rebuilt site, TIDA means the Take It Down Act removal process.
