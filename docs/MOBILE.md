# Mobile app

The S.V.E.R app for iOS and Android (`apps/mobile`): a viewer app on the same Rust API as the website. Streaming, Creator Studio and settings stay on sver.tv. Setup and push credentials are in `apps/mobile/README.md`; the store release steps are in [STORE_RELEASE.md](STORE_RELEASE.md).

Decided by Joe on October 21, 2026:

- **Expo (React Native, TypeScript)**, one codebase for iOS and Android, built with EAS. iOS bundle ID `tv.sver.app`; Android package `tv.sver.mobile`, which reuses the Play listing of the previous mobile app. This is the only addition to the locked stack.
- **Viewer app first.** Going live from a phone isn't built yet; the WHIP and SRT ingest it would use already exist (`docs/DEVELOPER_PLATFORM.md`).

On November 18, 2026 Joe replaced the October rule "no purchases in the app" with the section below.

## Decided by Joe on November 18, 2026: full payments in the app

- **Buying Valor.** The app sells Valor packs through the App Store and Google Play, at the same prices as the website and at a flat 100 Valor per 99¢: no bonus Valor and no upcharge. Bonus Valor stays a website perk. Packs, prices and economics are in `docs/SUPPORT.md` "Store packs".
- **Spending Valor.** Tributes, Skills, Valor subscription months and gift subs work in the app, paid with Purchased Valor. Cards are never charged from the app: subscribing, upgrading or keeping a gifted subscription by card, and platform supporter subscriptions, stay on sver.tv. So does the gift setting. The app's wallet lists your subscriptions and your S.V.E.R membership and can cancel them, since that only stops a charge (December 23, 2026).
- **One link to sver.tv, United States only.** In the US storefront the Buy Valor section has one quiet line, "Bonus Valor packs are on sver.tv.", which opens the sver.tv wallet in the browser. The app reads the storefront from the store (the App Store storefront `USA`, the Google Play country `US`) and never shows the line anywhere else. On Android the line also needs the server switch `STORE_GOOGLE_US_LINK` (default off), which is turned on only after Joe enrolls in Google's US program for external links and the app makes the calls that program requires.
- **Storefronts at launch.** Packs go on sale first in the US and in storefronts with no VAT or low tax. Joe picks the list in App Store Connect and Play Console (`docs/STORE_SETUP.md`); nothing in the code chooses it. Where the store returns no packs, the app says the packs couldn't load and offers Try again.
- **Minors.** The same $50 a month cap and parent or guardian consent as the website, shared with card purchases. The app asks the server before it opens the store's purchase sheet. A purchase that still lands over the cap (for example Ask to Buy approved days later) has already been paid, so it is credited and flagged for staff, never dropped.

How it works:

- **The store's own server API is the only authority.** The app sends the server a transaction id (Apple) or purchase token (Google). The server asks Apple's or Google's API for that purchase with S.V.E.R's own credentials and credits only what the store reports as paid. It never trusts what the phone or a notification says. Notifications from the stores only tell the server to look again.
- **One idempotent credit.** Every claim, notification and refund check goes through one function, under a lock, keyed on the store's purchase id. A replayed or doubled claim credits once. Credits and refunds post to the existing double-entry ledger.
- **The purchase finishes only after the credit.** The app tells the store a purchase is done only once the server has credited it (or found nothing to credit). Anything else leaves it unfinished, so the store hands it back on the next launch.

## How it talks to the API

- The same endpoints and session cookie as the website. The app keeps the cookies the API sets in the device secure store and sends them back. Writes and the chat socket send the site `Origin`; the API's origin check is browser CSRF protection, which a native app gains nothing from bypassing.
- Live playback asks for `?transport=hls` and uses the native player (AVPlayer, ExoPlayer). WebRTC stays web-only. When the stream offers the 480p option (`docs/LIVE_STREAMS.md`), a "Play at 480p" button under the player switches to it for that visit (December 12, 2026).
- Live playback keeps going when the viewer leaves the app: picture-in-picture starts on its own (iOS, Android 12 and later), audio continues with the app closed, and the lock screen or notification shows the controls while the stream isn't muted (a muted stream leaves other apps' audio playing). Built with expo-video background playback and PiP, December 21, 2026. On iOS the view keeps counting in the background, reported as not visible like a hidden browser tab; Android pauses the app's timers there, so the view stops counting until the app is back in front. Needs a new native build: Expo Go skips config plugins, so PiP and background audio only work in a dev or store build. The Android build adds a media-playback foreground service, which Google Play asks to be declared in Play Console (use case and a short video) before the release goes out.
- The `/live/beat` heartbeat is sent only while media advances. Guests asked for Turnstile are told the view may not count; the app never invents a token.
- Signup (it needs Turnstile) and password recovery open sver.tv. Account deletion is in the app, as the stores require: the Account screen lists what deletion affects, asks for the password (and an authenticator or recovery code when two-factor is on), and schedules it. Logging in during the 14-day grace period offers Keep my account.
- Go-live and existing push kinds reach the phone through Expo push, under the same switches as browser push (`docs/NOTIFICATIONS.md`).
- Android App Links: `https://sver.tv/beacons…` and `https://sver.tv/{name}/live` open the app (Beacons tab, Watch); every other sver.tv page stays in the browser, so sign-up, password recovery, email links and Take It Down keep working (Joe, December 13, 2026). A link to one Beacon plays it first, then the feed continues, as on the website (Joe, December 24, 2026). An 18+ Beacon's link plays for a signed-in adult, as in the feed (Joe, December 24, 2026); a guest is offered "Log in", because the app has no 18+ confirmation yet, and it plays once they log in to an adult account. One that was removed or refuses this viewer, under 18 included, shows a plain message and "Watch other Beacons"; a failed connection also offers "Try again". `apps/mobile/README.md` "App Links" has the details.

## Reports and Take It Down

- Every live stream, Beacon and chat message has Report, plus Block for a S.V.E.R account's content, which both stores require for chat and video. Reports go to the same staff queue as the website's.
- Each report sheet starts with "Report an intimate image" in small dim text, as on the website. It opens the Take It Down request form on sver.tv ([TAKE_IT_DOWN.md](TAKE_IT_DOWN.md)) with the item filled in, using the same link as the website's report form, so the API hides the item while staff review the request. It shows when signed out too, since the form needs no account.
- "Take It Down requests" sits at the bottom of Home and of the Account (or Log in) screen, standing in for the website's footer link.

## v1 screens

1. **Log in**: password, then the authenticator code, with a button to type a recovery code instead. Links to create an account and recover a password. Signed in, the same screen is the account: Alerts, Log out, Delete your account, and Keep my account while deletion is pending.
2. **MAGNet**: the live rotation in API order, the featured stream, search, and recently live channels when nothing is on.
3. **Watch**: player, title, category, viewers, mature warning, Paid promotion label, hosting, and chat (read for everyone, send when signed in). Below the player: the SVER Plays controller on Plays channels, and CrowdSync (`docs/CROWDSYNC.md`): the channel's board, polls, predictions, counters, Faction Rally and Surge, with board effects over the video timed to this phone's distance from live. Board presses and predictions spend earned Engagement Valor only. Skills are played from the chat's Skills sheet with Purchased Valor (November 18, 2026, above). Chat shows the same badges as the website (guild, one role, sub, supporter with the Founder number, loyalty rank, MAGNet, tribute, linked Twitch/YouTube/Kick and bot lines), reply quotes, the pinned message and the shield-mode and subscriber-only notices. During a merged co-stream the app follows the shared chat as it starts and ends. Chat reconnects on its own and polls only while the socket is down and the app is in front. Owner and moderator tools (starting polls, resolving, counters, panic) stay on the website. When the stream offers the 480p option (`docs/LIVE_STREAMS.md`), a 480p toggle in the streamer bar switches to it for that visit (December 12, 2026).
4. **Alerts**: the go-live push switch, quiet hours, the daily go-live email (times are set on the website) and this phone's registration.

## Screens now (November 2026 redesign)

The tab bar holds Home, Browse, Beacons, Following (signed in) and Log in or Account. `apps/mobile/README.md` lists the endpoints each one reads.

- **Home**: the featured stream with its reason and what is up next, MAGNet's spotlights, live channels you follow, and Live now in API order. It reads `/api/discovery/home`, which applies the viewer's language setting.
- **Browse**: genres of category tiles, live ones first, plus search for channels and categories. A category opens its live streams.
- **Beacons**: the short-video feed, with like, follow, share and report. Share offers the same sheet as Watch (Joe, December 24, 2026).
- **Following**: followed channels, live first, with Unfollow. Moderators also get "You moderate" above them (December 25, 2026): the row opens the channel, where a live chat has the moderator tools, and Manage opens its Studio → Chat page on sver.tv for the rules, bans and moderation log.
- **Watch**: player, streamer bar (with Subscribe), a Play / Board / Chat switch (Board when the channel has one) and the chosen pane (chat has Tribute and Skills), the order in `docs/DESIGN.md` "Phones". The app is upright everywhere else; Watch may turn sideways, where chat becomes a panel beside the video. When the streamer drops, the player says "Reconnecting…" and comes back by itself (`docs/LIVE_STREAMS.md`, "When the streamer drops"; December 23, 2026). Share, in the video's top-right corner (live or offline, upright or sideways), offers Messages, X and More apps (the phone's own share sheet), with the same links as the website ([PROFILES.md](PROFILES.md) P1; Joe, December 24, 2026).
- **Account**: crest and side, Valor and subscriptions (your subscriptions with Cancel renewal, the balance and Buy Valor), Alerts, settings on sver.tv, Log out, and account deletion in the app (Keep my account while it is pending).
- **Log in with Google, Twitch, Discord or Kick (Android).** The app makes a random verifier and starts OAuth with intent `app` and the verifier's SHA-256 (base64url) as `challenge`. The provider page opens in the phone's browser (Custom Tabs, which Google requires). The callback doesn't need the app's cookie: it sends the browser to `sver://auth?code=…`, a one-time code good for two minutes, and the app trades it with its verifier at `POST /api/auth/app-exchange`. A wrong verifier burns the code, so another app that catches the link of a sign-in this app started can't use it. S.V.E.R also asks the provider to show its account or approval page every time, as when linking (whether Kick honors that isn't confirmed). The exchange is a normal login, so a 2FA account gets the code prompt. A provider login with no S.V.E.R account behind it comes back as `sver://auth?error=…`: sign-up stays on the website. iOS shows the password form only, because Apple requires Sign in with Apple beside other providers.

## After v1

- Channel pages.
- Sign in with Apple, then the provider buttons on iOS.
- Emotes, raids and the up-next countdown.
- **Proposed, not scheduled: fewer trips to sver.tv.** Joe, December 13, 2026: "Ideally the app should not need to open to any sites." Today the app opens the website for Create account, Forgot password, Settings, the Wallet's US bonus-pack line, Take It Down, and pushes for DMs, guilds and co-stream invites. The proposed order, each step for Joe to approve: a Turnstile sheet for the app (a small sver.tv page in a WebView that hands the token back, since Turnstile has no native SDK and the API checks the hostname); then Forgot password; Create account with the first-run steps; Reset and Verify screens with Android App Links for `/reset` and `/verify`; Take It Down; and account settings (blocked users, password, email, sessions, two-factor). Profile editing, Developer and Creator Studio stay on the website. The Wallet line stays as the November 18 decision above. Pushes for DMs, guilds and co-stream invites keep opening the website until the app has those screens.

## Done when

An iOS and an Android build installed from EAS can: log in with a password and with 2FA, browse MAGNet and search, open a live stream and play it under 10 seconds behind live, count as a viewer when signed in, read and send chat, receive a go-live push for a followed channel and open it, and log out. Valor packs are bought through the App Store and Google Play only; credits happen only after the server verifies them with the store. `corepack pnpm typecheck`, `lint`, `test` and `bundle` pass in `apps/mobile`.
