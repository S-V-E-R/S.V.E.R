# Design system

This is the source of truth for how S.V.E.R looks. Build every page against it. If a page needs something this file doesn't cover, follow its spirit and add the rule here in the same change.

Approved by Joe on October 2, 2026 (reference mockup: "S.V.E.R Homepage Concept", version 4). This file gives the rules; the rendered mockups in [design/README.md](design/README.md) show the approved layout of each page. Build pages to match both.

## The idea in one paragraph

S.V.E.R looks like a game client, not a generic streaming site. The layout is the familiar streaming structure (top bar, left sidebar, rows of content) so nobody has to learn it, but the chrome has personality: framed panels with corner brackets, beveled metal buttons, Cinzel headings, and progression on screen. **The whole site takes the color of the signed-in user's faction.** Signed out, it's neutral steel. Ornament is done in CSS and inline SVG only: no glows, no gradient washes, no large decorative images. Pages must stay light on low-end PCs and slow connections.

## Themes

The server sets `data-theme` on `<html>` from the signed-in user's faction: `myria`, `aetheron`, `glint`, or `neutral` when signed out or when the user has no faction yet. It is server-rendered, so there's no flash of the wrong theme. `data-variant` beside it carries the color variant the person picked, if not the default ([PROFILES.md](PROFILES.md), "Theme variants"). Components use only the tokens below, never raw faction colors, except where they show *another* user's faction (a streamer's crest, an Ally or Enemy turf tag), which uses the fixed faction colors.

| Token | neutral | myria | aetheron | glint | Used for |
| --- | --- | --- | --- | --- | --- |
| `--accent` | `#C9CED6` | `#FF9A1F` | `#A68BFF` | `#E9C35A` | Corner brackets, active nav bar, focus ring, progress fill, links |
| `--accent-light` | `#ECEEF2` | `#FFC56E` | `#D3C6FF` | `#F8E6A8` | Logo, headings, bevel highlight, outline-button text |
| `--accent-dark` | `#5A606C` | `#8A4A06` | `#4B2A9A` | `#7E5F14` | Bevel shadow, progress start |
| `--accent-deep` | `#12151C` | `#2A1604` | `#1C1038` | `#0A1A3C` | Top-of-page tint behind the content |
| `--line` | accent at 32% opacity | | | | Panel borders, rules |
| `--field-line` | accent at 65% opacity | | | | Form field and search box borders (at least 3:1 against the page, WCAG 1.4.11) |
| `--tint` | accent at 7% opacity | | | | Panel fill tint |

Shared tokens, the same in every theme:

| Token | Value | Used for |
| --- | --- | --- |
| `--bg` | `#07080B` | Page background |
| `--surface` | `rgba(8, 9, 13, 0.85)` | Panel base |
| `--ink` | `#F2F0EA` | Body text |
| `--ink-muted` | `#A3A6AE` | Secondary text |
| `--ink-dim` | `#8E929B` | Labels, timestamps |
| `--live` | `#E5262E` | LIVE tag only |
| `--myria`, `--aetheron`, `--glint` | `#FF9A1F`, `#A68BFF`, `#E9C35A` | Other users' faction marks |

Page background: `radial-gradient(90% 60% at 50% 0%, var(--accent-deep), var(--bg) 70%) var(--bg)`. This is the one gradient allowed besides button bevels and progress bars.

Faction crests live in `apps/web/public/factions/{myria,aetheron,glint}.webp` (256 px). Use them at 18 to 56 px as identity marks. Never redraw them, add glows, or use them as large background art on content pages.

## Type

Load fonts with `next/font/google` so they're self-hosted and subset. No `@import` of Google Fonts in CSS, and no Inter, Roboto or Arial as the body face.

| Role | Font | Weight | Size |
| --- | --- | --- | --- |
| Logo, section headings, buttons | Cinzel | 700 to 800 | Logo 28 to 30 px; section headings 22 to 24 px; buttons 15 to 16 px with 0.1em tracking |
| Labels, tags, counts | Barlow Condensed | 600 to 700 | 11 to 16 px, uppercase, 0.1 to 0.2em tracking |
| Body and UI text | Barlow | 400 to 600 | 15 px base, 1.45 to 1.5 line height |

## Components

**Framed panel.** 1 px `--line` border, background `linear-gradient(180deg, var(--tint), rgba(0,0,0,.25)), var(--surface)`, and 2 px `--accent` L-shaped brackets on all four corners (12 to 18 px long). Used for the player card, daily orders, the front-line banner, the featured carousel and the Beacons shelf. Square corners everywhere; no border-radius on panels or buttons. One way to draw all four brackets with a single pseudo-element:

```css
.frame { position: relative; }
.frame::before {
  content: ""; position: absolute; inset: -1px; pointer-events: none;
  --b: linear-gradient(var(--accent), var(--accent));
  background:
    var(--b) top left / 16px 2px no-repeat,    var(--b) top left / 2px 16px no-repeat,
    var(--b) top right / 16px 2px no-repeat,   var(--b) top right / 2px 16px no-repeat,
    var(--b) bottom left / 16px 2px no-repeat, var(--b) bottom left / 2px 16px no-repeat,
    var(--b) bottom right / 16px 2px no-repeat, var(--b) bottom right / 2px 16px no-repeat;
}
```

**Section heading.** Cinzel 800, `--accent-light`, followed by a small `--accent` diamond (8 px square rotated 45°), a short `--ink-dim` description, and a 1 px `--line` rule filling the rest of the row, with a "View all" link at the end in Barlow Condensed.

**Primary button (beveled).** Background `linear-gradient(180deg, var(--accent-light) 0%, var(--accent) 45%, var(--accent) 72%, var(--accent-dark) 100%)`, so the label always sits on plain accent (at least 6.9:1), 1 px `--accent-light` border, `box-shadow: inset 0 1px 0 rgba(255,255,255,.4), inset 0 -2px 0 rgba(0,0,0,.35)`, text `#0A0A0C` in Cinzel. Minimum 44 px tall.

**Outline button.** Transparent dark fill (`rgba(0,0,0,.35)`), 1 px `--accent` border, `--accent-light` Cinzel text. Pressed or selected state fills with `--accent`.

**Tags** (Barlow Condensed 700, uppercase, tight padding, no radius):
- `LIVE`: `--live` background, white text.
- `ALLY`: `--accent` background, dark text. Shown on streams from the viewer's own faction.
- `ENEMY TURF`: dark background, text in the color of the faction that holds the category.
- Viewer count, duration: dark translucent background, `--ink` text.

**Stream card.** 16:9 thumbnail with a 1 px border (`--accent` when it's an ally stream, otherwise `rgba(242,240,234,.08)`), tags in the corners, then the streamer's crest (32 px), a two-line title, streamer name and a category chip.

**Progress bar.** Dark track, fill `linear-gradient(90deg, var(--accent-dark), var(--accent))`, no glow.

**Motion.** CSS transitions everywhere, honoring reduced motion. Two signature moments, the welcome ceremony and the season reveal, use Motion (MIT) loaded only on those screens ([MOTION.md](MOTION.md)). No Three.js or canvas effects: the video player owns the GPU.

**Charts.** Inline SVG or CSS from the shared chart components, theme tokens only, no chart library and no canvas. One `--accent` series; `--ink-dim` for a secondary or previous series; a part of a whole (the discovery share of watch hours) is hatched in the same color. Every chart has an `aria-label` that sums it up in words and a "Show as a table" fallback. Motion only through CSS transitions, off under reduced motion.

**Icons.** Inline SVG strokes (`currentColor`), about 18 px. No emoji and no Unicode symbol glyphs (◈ ✦ ⌁) as icons.

## Layout

**Top bar:** Cinzel S.V.E.R logo in `--accent-light` → flexible space → search field (channels, categories, Beacons), with a list of matching channels under it while typing → flexible space. Signed in: Valor balances (Phase 2), notifications button with a count badge, and the player chip (crest, username, "Lv 14 · Veteran"). Signed out: Log in, and an "Enlist" primary button.

**Left sidebar (about 268 px; hidden below 960 px):**
1. Player card (signed in): crest with a hex level badge, username, faction title, XP bar. Levels and XP arrive with Progression in Phase 2; until then the card shows the crest, name and faction.
2. Navigation: Home, Browse, Beacons, War map, and the user's faction hub. The active item gets a 3 px `--accent` left bar and a `--tint` background.
3. Daily orders panel (Phase 2).
4. "Following · live" when signed in, "Picked for you" when signed out, marked with the MAGNet mark: three 4×10 px bars in the three faction colors (M.A.G. = Myria, Aetheron, Glint).
5. "You moderate" (December 25, 2026), only for people appointed as a channel moderator: up to five channels, live first. The name opens the channel and Manage opens its chat tools (`/studio/chat?channel=`). "See all" goes to the full list on Following.

**Home, in order:** the front-line banner (faction standing and a call to action written for the viewer's faction; "Pick a side" when signed out) → MAGNet rotation carousel → Live now → Beacons shelf (9:16 cards) → Just went live → Territories (categories, each with the holding faction's crest) → Latest clips → footer.

Factions are a hint on most pages: crests, Ally and Enemy turf tags, territory status and the front-line banner. The faction hub and war map are where they take center stage.

## Pages

Every page uses the same shell (top bar, sidebar, main column) unless noted. Utility pages (auth, settings, account, admin) are calmer: corner brackets only on the outer panel, no banners or tags.

**Landing (home, signed out).** The homepage above, with the signed-out variations: theme `neutral`, sidebar shows "Picked for you", and the front-line banner shows the season standing (a three-part bar), the three crests and an "Enlist" button. Clicking a crest goes to sign-up with that faction preselected. No separate marketing page: the first thing a visitor sees is live streams.

**Sign up, log in, verify, reset, 2FA, OAuth sign-up.** One centered framed panel, 440 px wide, Cinzel title, no sidebar; the top bar shows only the logo and a "Log in" or "Enlist" link. Sign-up is five steps shown as hex-numbered markers (Account, Your side, Profile, Follow, Ready; the onboarding wizard at `/welcome` runs steps 2 to 5). Step 1: provider buttons (Google, Twitch, Discord) as full-width outline buttons, then email, username (with the "sver.tv/username" preview), password (10+ characters), date of birth (13+, never shown) and the Turnstile check. After an email sign-up the same panel becomes "Check your email": the address the link went to, that the link works for 24 hours, a "Continue to your side" button and an outline "Resend email" button; provider sign-ups skip it. Step 2, "Choose your side", widens to about 1000 px: three crest cards side by side, each with the faction name, epithet, creed and belief; the chosen faction's story appears below them (lore, who belongs, what it rejects, home turf, values). The button reads "Enlist in Myria", and the one-free-switch-in-7-days rule is stated under the cards. It can't be skipped. The page stays neutral until you enlist. After enlisting, "Welcome to Myria": crest, title and creed, lore, and what changes now (colors, crest, the factions page, the switch rule). Only real, built benefits are listed. Step 3, Profile: avatar, display name and bio, skippable. Step 4, Follow: up to 8 channels, live first, then the viewer's faction, never ranked by counts, skippable. Step 5, Ready: faction and follow chips, the confirm-email message when unconfirmed (browse and watch now; chat and going live unlock after confirming), quick links, and "Enter S.V.E.R". Log in errors appear as a framed notice with a `--live` left bar and the remaining attempts.

**Channel page (`/username`).**
- Header: a wide banner (16:5) inside a framed panel; avatar (96 px) overlapping its bottom-left edge with the owner's crest beside it; display name in Cinzel, `@username` beneath, faction tag, mood/status line, social links, and Follow (primary) on the right with the follower count.
- If live, the player sits above the tabs with a LIVE tag; offline, the banner carries "Offline" and the next scheduled stream.
- Tabs in Barlow Condensed: Home, Wall, Schedule, About, Fan art (when enabled), Followers, Following. Active tab: `--accent` underline.
- Home tab: War Council (Top 8) as a 4×2 grid of small player cards (avatar, crest, name, live dot), the profile song as a compact one-line player, sponsors as a logo row, then the owner's custom blocks in framed panels.
- Wall: posts in framed panels, newest first, pinned posts on top with a pin mark; replies indented one level.
- **Colors (decided by Joe, October 3, 2026):** inside the channel area (banner frame, tabs, accents, channel panels) the page uses the *owner's* faction theme, so each channel is its owner's territory; the site chrome (top bar, sidebar, footer) stays in the viewer's theme. An owner with no faction yet uses neutral.

**Watch page.** Player first and largest (16:9), chat to its right at 340 px (below the player on narrow screens). Under the player: streamer bar (crest, name, title, category chip, faction tag, Follow), then "Up next" from MAGNet. Chat messages show the sender's crest (14 px) and name in their faction color; moderator actions in a small hover menu. When the stream ends, a framed overlay offers the next stream with a 10-second countdown and Cancel. On wide screens, full screen is theater: the player and chat together in the browser's full screen (Esc leaves). The full-screen and Hide chat buttons sit in the player's bottom-right corner, above the browser's control bar, while the mouse moves over it, after a tap, or with keyboard focus; Hide chat gives the player chat's column, in theater or on the page, remembered for the tab. In Chrome and Edge the browser's own full-screen button is off and double-clicking the picture opens theater; Firefox and Safari don't let a page change either, so there both still show the video alone. Co-stream tiles keep the browser's full screen for one stream. When no player holds the buttons (a co-stream, a recording, offline), they are a row under the stream's details, which touch screens also have outside theater (December 21, 2026).

**Mini player (Joe, December 24, 2026).** A playing stream stays in sight when the viewer moves on, on the watch page, channel pages, MAGNet and squads (`components/MiniPlayer.tsx`).
- **Scrolling past it:** once less than a quarter of the player shows, it shrinks into the bottom-right corner, beside chat and never over it, with Back to stream and Close above the picture. It goes back once a little more, 30%, shows, so it never flickers between the two. Its place on the page stays open, so nothing jumps and the video never restarts; the page gets room under the footer, so every footer link can be scrolled clear of it. Close puts it away until the viewer has been back to the player; the sound keeps playing. A paused stream doesn't follow, but one paused in the corner stays there. Where chat sits under the player, the mini player goes to the top so it never covers the chat box. Held upright, phones keep the watch page's pinned player instead. In a co-stream, the stream being heard follows, lined up with its own tile on wide screens. An ad break in the mini player gets about the width a phone's player gives it, less on a sideways phone so the buttons stay in view.
- **Leaving the tab:** in Chrome and Edge on a computer, the stream floats over other windows and returns on its own when the tab is back. The browser decides: it needs sound playing and a site the viewer uses often, and it may ask first. A muted stream doesn't float. An ad break that starts while the tab is hidden waits until it's back, so the floating stream never goes silent for an ad nobody can see. Other browsers keep their own picture-in-picture button. While it floats, the view is reported as not visible, like any hidden tab and the phone app's picture-in-picture (MOBILE.md).
- Recordings and clips on their own pages don't follow yet. Opening another page on the site still ends playback.

**Chat bar (Emotes, Signature, Rewards, Skills).** One row under the message box, its buttons splitting the chat column evenly. Each opens a panel over the bottom of the chat with a fixed 4-wide grid of tiles, 12 to a page with ‹ › page buttons; the panel never scrolls, in either direction (Joe, October 11, 2026). Reporting an emote is one "Report an emote" mode for the tab, not a link under every tile.

**Browse.** Genre tabs across the top (grouped by holding faction, each with its crest), then category tiles at 3:4 with the holder's crest in the corner and the live count. A category page lists its live streams in fair rotation, with faction and language filters. Mature-labeled streams carry a MATURE tag (dark background, `--ink` text) and open behind a framed warning ([CHANNEL_ADDITIONS.md](CHANNEL_ADDITIONS.md)).

**Following.** Live channels first as stream cards, then offline channels as a compact list (crest, name, last live).

**Settings, account, Creator Studio.** Two columns: a section list on the left in a framed panel, forms on the right. Inputs: dark fill, 1 px `--field-line` border, a 2 px `--accent` outline on focus, labels in Barlow Condensed above the field. Destructive actions (delete account, regenerate stream key) use an outline button in `--live` and a confirm step. Studio shows the stream key behind 2FA, the recommended OBS settings, and warnings (bitrate too high, B-frames on) as framed notices with a `--live` left bar.

**Faction hub (`/factions/{faction}`).** The one place a crest is shown large (up to 160 px). Header with crest, name, epithet and creed in that faction's theme regardless of the viewer's; season standing; contribution leaderboard as player cards (rank, crest, name, influence); live streams from the faction; territories it holds.

**War map.** A RISK-style continent drawn from small hex tiles: each genre is a territory with a fixed spot, its home region named in the sea beside it, filled in the holder's color with the lead percentage. Region frontiers are heavy dark lines, coasts a pale sand line, and each faction's capital carries its crest. Contested territories are hatched with a dashed white edge and a CONTESTED tag. One set to flip at the checkpoint is striped in the taker's color and tagged FLIPPING TO that faction, and its fill stays the holder's; in the break between seasons nothing can change hands, so nothing is marked contested. The lore from the Faction Bible dresses the map: capitals are labeled with their homeland cities (The Kiln, ringed by the crater where the Beacon fell; Selenne; Aurel), the Pale Moon hangs in the sky beside Aetheron, the sea is the Static and darkens toward the edges, the title reads "The Known World" with the season's year (Season 1 is 301 AF), and unheld ground is "Unclaimed". Before anything is hovered, the side panel shows the five terms of the Accord; a territory's panel adds its capital story, the founder its people claim, and the holder's battle cry. Hovering lifts a territory and shows this week's standings (in the break, how the last battle ended) in a side panel; selecting one zooms the map to it (drag to pan, "Full map" or Esc to return). Beside it: standings per faction and a short numbered list of how ground is taken.

**Beacons feed.** One 9:16 video at a time, centered on desktop and full screen on phones, with a right-side rail: creator crest and name, like, view count, and Live now when the creator is streaming. Swipe or arrow keys move between Beacons.

**Info pages (About, Factions, Roadmap, Help).** No sidebar. Top bar with the logo, a short nav (Home, Browse, Factions, Roadmap, About; the current page underlined in `--accent`), Log in and Enlist. Content in a centered column (920 to 1240 px), opening with a small label, a Cinzel headline (50 to 54 px) and a one-paragraph lead, then sections with the standard section heading. End with a framed call-to-action panel. Factions shows each faction in its own colors in a three-column grid (crest 150 px, name, epithet, creed, values, who it's for, home turf, lore, Join button). Roadmap shows the modules on a vertical track with diamond nodes and a status chip (Done filled, In progress outlined bright, Started outlined, Planned dim), then later phases as cards.

**Legal pages (Terms, Privacy, Guidelines, DMCA, Take It Down).** Same top bar, tabs across the top to switch policy. Each policy: title, "Last updated · Effective" dates, a framed "The short version" box with 3 to 5 plain bullets and a note that the full text is what applies, then a sticky "On this page" list on the left and numbered sections on the right. The Take It Down tab is a request page instead: plain-language explanation, a framed "What happens next" list (confirmation, removal of the content and identical copies within 48 hours, follow-up), and a framed request form that works without an account.

**Footer (every page).** Logo, the footer tagline from [COPY.md](COPY.md), links to About, Factions, Roadmap, Help, Terms, Privacy, Guidelines, DMCA, **Take It Down requests** (required to be clearly visible from the homepage), Contact, and (once built) Open data, Credits, the Wall and Support S.V.E.R (`/supporters`), and "© SVER LLC".

While pages are being restored, navigation includes only working destinations. The information-page top bar offers Home, Factions, Roadmap, About and Help; Contact stays in the footer. Add Browse when it exists. Contact uses the information-page layout. Before Module 4, faction cards link to an explanation of the planned joining rules; signup does not select or reserve a faction. The information page uses 150 px crests as specified above, while marks elsewhere keep their smaller sizes. Faction cards use their own theme tokens without changing the surrounding site theme, and stack in one column below 960 px. Roadmap status is always written in text as well as distinguished by styling. This does not close the outstanding Take It Down request page and removal-process requirement. Legal contents lists become a normal list above the text below 960 px; keep the short summary and full policy available at every screen size.

**Errors and empty states.** Short and plain ("This channel doesn't exist." / "Nothing live right now."), inside a framed panel, with one useful next step. When nothing is live, show recently live channels and the war map, never a blank grid.

**Phones (below 960 px).** The main places (Home, Browse, MAGNet, Beacons, and Following when signed in) sit in a bar along the bottom. The sidebar becomes a drawer opened from a menu button in the top bar, with the links and followed live channels first and Daily Orders folded under them. Below 700 px the top bar is one row: menu, logo, a search icon that opens into its own row when tapped, Messages, Notifications and the account crest; grids drop to one or two columns; the watch page stacks the player, the streamer bar, a Play / Board / Chat switch, then the chosen pane, so the channel's name and Follow stay next to the video. Play shows the stream's panels (Plays, polls, rally) and opens first when the channel has Plays; Board is there when the channel has one and otherwise opens first; Chat shows chat and carries a dot when messages arrive while it is tucked away; the choice holds for the tab. The top bar scrolls away on this page and, held upright, the video stays pinned at the top while the page scrolls under it, so the stream and its board share the screen (sideways the video would fill the screen, so it scrolls), and the war note keeps only its heading, links and "What counts". The phone app follows the same order. Turned sideways, its player fills the screen and chat opens as a fixed-width panel on the right, toggled from the player's controls; the rest of the app stays upright.

### Home, sidebar and watch, as built (October 6, 2026)

The discovery modules have shipped, so the earlier interim rules are retired. Where this file and [design/README.md](design/README.md) disagreed, the README's rules apply: no "Soon" rows or disabled links, and a section is left out until its module supplies real data (Beacons today). Leave a section out rather than show an empty one; the one exception is Live now, which shows recently live channels and the war map when nothing is live.

- **Home:** for guests, one plain line saying what S.V.E.R is ([COPY.md](COPY.md)), then the front-line banner (the real season standing: leading faction, contested count and the three-part bar, which is left out until any territory is held, and last season's champion, with a top rule in its color), MAGNet rotation (spotlights first, with their reason), Live now, From your faction (signed in), Just went live, Territories (8 tiles, linking to Browse), Latest clips.
- **Sidebar:** player card, then Home, Browse, MAGNet (the MAGNet mark as its icon), War map, and the faction hub (or Factions without a side). Then Following · live (signed in) or Picked for you (signed out, MAGNet's rotation), each row with crest, name, category and viewer count. Daily orders and Beacons join when their modules ship.
- **Player menu:** the top-bar player chip opens My channel, Following, Creator Studio, Valor, Settings and Account security.
- **Watch page:** grid areas player, streamer, interact (Plays and CrowdSync panels, plain panels), Up next, with chat in its own column. The channel's board sits at the top of that column or, if the viewer moves it, under the streamer bar (December 24, 2026; [CROWDSYNC.md](CROWDSYNC.md), "Viewer panel, as built"). The title and category chip sit under the player with the LIVE tag; the streamer bar carries the faction tag.
- **Take It Down:** every content surface keeps its "Report an intimate image" link, in small dim text so it never competes with the actions beside it. The footer link stays as it is.

### UI review decisions (October 16, 2026)

Approved by Joe after the Fable UI review. These hold for every page from now on.

- **Page heads.** Every top-level page opens with `.page-head`: an eyebrow, the Cinzel h1 and one lead line. The diamond-and-rule pattern is only for sections inside a page.
- **Spacing.** Gaps and padding use the `--space-1` to `--space-7` scale (4, 8, 12, 16, 24, 32 and 48 px). Hairlines of 1 to 3 px and layout sizes above 48 px in steps of 8 are allowed; `scripts/check-spacing.cjs` enforces it.
- **Chips.** One `.chip` style. Tags are small; chips you can press are 44 px tall. Chip and tab rows scroll sideways on phones instead of wrapping.
- **Empty states.** `.empty-state`: framed, with a next step ("No channels match." plus a link to Browse).
- **Side menus.** Creator Studio and Settings share `SideMenu`: framed, the current page marked, and on phones folded behind one button that names the current page. The Studio menu is six short folding groups (Go live, Chat & community, Tools, Channel page, Earnings, Recordings) with only the current page's group open; Shine Moments, co-streams and the War Council live on the Shine, Guilds and Channel overview pages.
- **Studio live stream.** "Go live in three steps" comes first (title and category, stream key, start in OBS), then Stream details, the OBS connection, the status in plain words ("OBS isn't connected yet"), OBS setup, editors and ads last.
- **Sign-up.** Step 1 shows the three crests with "You'll pick your side next". The username field shows "Your channel: sver.tv/{name}" once it's free. The stepper stays on one line; on phones only the current step keeps its label. Only configured sign-in providers are shown, never disabled placeholders.
- **Channel page.** No banner means the owner's crest and home city (The Kiln, Selenne, Aurel) on the faction tint. There's no stock page label or welcome line. Owners don't see the take-down link on their own page.
- **War map.** The map comes first, with "How ground is taken" under the Accord. Touch screens get "tap" copy instead of "hover". The standing and season notices follow the map.
- **Faction hub.** "Live with {faction}" comes before the story. Season dates show the day and hour in the reader's own time (December 24, 2026: the day alone, in UTC, was a day late for people in the US). The scoreboard says "6 territories" and "weeks of ground held".
- **Watch page.** The turf strip above the player says whose ground the stream is on, and on enemy turf that watching counts 1.5×, except in the break between seasons. Only the stage wears the streamer's theme. The chat sign-in prompt sits where the message box would be.
- **Shell.** The top bar is solid and the sidebar is sticky. Sidebar live rows say "Live" instead of a 0 count. The info-page menu includes Browse, and its Enlist button is 44 px tall.
- **Plain words.** No internals in copy: "Engagement Valor", not "EV", in daily orders; orders say what to do ("Press a button on a channel's board"). Reroll is a small text action.

## Copy

- Short, direct, specific. Say what something does ("Every live stream gets a turn here, whether it has 3 viewers or 3,000"), not slogans.
- No generic filler taglines or mood lines in the chrome ("A new chapter begins", "Stream • Connect • Belong"). S.V.E.R's own taglines in [COPY.md](COPY.md) are the exception and are used where that file says.
- Never compare S.V.E.R to other platforms.
- Game vocabulary where it fits the war (Enlist, territory, orders, ally), plain words everywhere else.

## Not allowed

- Glows, neon edges, blurred light behind elements, glassmorphism.
- Gradient washes on panels or cards (besides the page tint, bevels and progress bars above).
- Rounded "soft" cards and pill buttons.
- Large decorative images or AI-generated art in the interface.
- Default framework palettes (Tailwind orange, stock blue).

### Module 4 activation

Faction membership supplies the site's server-rendered theme, player-card crest and hub navigation. The War map link is active; Browse and Beacons remain labeled with their planned modules. The front-line banner now uses real weekly ownership and a three-part season bar. Guest crest links preselect the signup choice, and signed-in members can review switching rules at `/choose-faction`. Channel content uses its owner's theme while the shell stays in the viewer's theme. No levels, XP or active daily orders are implied.

The map is inline SVG generated from each genre's map spot (no images besides the small capital crests) and colored by current ownership; the side panel shows balanced scores. Keyboard users can tab through territories and select one with Enter or Space. Motion is off under reduced-motion settings. Phones use the complete genre board with standing bars. Hub data and the map refresh every 30 seconds while visible. A won season shows as a "Season N champion" tile with a small crest ([PROFILES.md](PROFILES.md), "Showcase strip"); there is no season banner.


### Dedicated Plays channel

The dedicated game channel adds a framed Play together panel below its streamer bar, with a keyboard-accessible directional pad, A/B/Start/Select buttons, live aggregate votes and a five-second countdown. Guests can watch; verified members can vote. Disconnected controls disable immediately. On phones, the pad and round status stack without shrinking the buttons. Its profile has a Watch and play link. This is the requested Plays restoration; the general CrowdSync controls remain separate.

### Guilds and co-streams

These routes have no dedicated mockup. They reuse the channel header, plain content panels, Creator Studio navigation, existing live player and chat patterns. Only the guild header uses corner brackets. The viewer's theme stays in place across a cross-faction guild; each member keeps their own crest. Guild emblems appear at 18 px after the faction crest in chat, with an accessible tag label and a text fallback.

The squad page uses a two-column stream grid and a 340 px chat column on wide screens. Chat follows the players on smaller screens, and players stack on phones. Each stream has a labeled audio button; selecting it mutes every other stream. Guild management uses native forms and disclosure controls. Screenshots from `scripts/check-teams.cjs` cover desktop and phone layouts, plus overflow checks at 320 px.

### Tournaments

No mockup (December 26, 2026). A tournament page follows the guild pages: plain panels, no corner brackets. Bracket matches are bordered tiles joined by 1 px `--accent` lines, rounds left to right, scrolling sideways inside their own box on phones. The winner's row is tinted and bold, the match on the cast has an `--accent` border, and a standings row that is through has a 3 px `--accent` left bar. State is always in words too, never color alone. OBS overlays use the same parts on a solid panel.

### Recordings and clips

VODs, Highlights and clips reuse the site shell, 16:9 player, plain action buttons and chat-column layout. Chapters are keyboard-reachable timestamp buttons beneath the player. On phones, playback and actions precede chat replay; the clip editor uses labeled native range inputs. Recording management and copyright cases reuse Creator Studio and staff-console panels. These pages have no dedicated mockups.

The channel Videos tab groups Highlights, Past broadcasts and Clips. The homepage Latest clips shelf uses real public clip thumbnails and duration labels in the approved position; empty libraries show a short explanation. Private signed thumbnails bypass the public image optimizer. Copyright notices extend the existing legal-page layout and form patterns.

### Quiet hours, watch and notifications (November 15, 2026)

- **Territories and Browse.** Categories with anything live come first; the rest keep war-map order, alphabetical inside a genre. A tile or genre tab shows its live count only when it is above zero. Live or not is the only signal: never how many are live or watching.
- **Home.** Live now is left out when its one stream is the one already in the MAGNet rotation. With nothing live it still shows recently live channels and the war map.
- **Watch page.** The war note is one compact row at every width: its heading, its links (with Log in, Choose your side or Account security when that is what's missing) and "What counts", which unfolds the detail. On wide screens it sits under the streamer bar, so the channel's name and Follow stay next to the video.
- **Notifications.** One go-live row per channel: the newest, with how many there were in the last 30 days, a LIVE tag while the channel is live, and relative times.
- **War map on phones.** Each scoreboard column stacks the faction, its territories and its weeks of ground held. The genre board follows the standing directly, with "How ground is taken", "After a loss", "Across factions" and the checkpoint history after it; each genre card is compact (holder, lead, the three scores in a row, a score that doesn't fit beside its bar dropping under it) and leaves out its homeland and neighbors, which belong to the drawn map.
- **Footer.** Three labeled columns (S.V.E.R, Help & data, Rules) instead of one wrapped row; two across on phones. Take It Down requests stays in Rules.
- **Search.** Matching categories are Browse's tiles, with art, holder and live count.
- **MAGNet lanes.** A lane with nothing live is dimmed, never hidden.
- **Phones.** Home's front-line banner drops its second sentence; Browse's genre groups scroll sideways as one row.
- **Small things.** Scrollbars take the theme's accent. Valor packs sit four across (two on phones). The Beacons feed shows its up and down buttons only when there is more than one Beacon.
- **Following.** A Live now section of stream cards first (or a one-line empty state), then everyone followed, one channel per row with live channels first, a LIVE tag, the follow date and a quiet Unfollow. "Last live" for offline channels waits on the API. Moderators also get "Channels you moderate" between the two, with Watch (View when offline) and Manage on each row.
- **Faction hub.** Members get "Members' quarters" as the header's button, with Changing sides as a text link; visitors get Join. A row of chips under the header jumps to each part of the page. Order: standing, this week's objective (Vote and Read the board are buttons; in the break it is "Faction objective", without them), Live, Members' quarters (members), story, clips, contributions, genre standings (folded until opened), the member directory, then "After a loss" and "Across factions".
