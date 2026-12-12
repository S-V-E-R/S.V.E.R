# Mobile app

The S.V.E.R app for iOS and Android (`apps/mobile`): a viewer app on the same Rust API as the website. Streaming, Creator Studio, the wallet and settings stay on sver.tv. Setup and push credentials are in `apps/mobile/README.md`.

Decided by Joe on October 21, 2026:

- **Expo (React Native, TypeScript)**, one codebase for iOS and Android, built with EAS. Bundle ID `tv.sver.app`. This is the only addition to the locked stack.
- **Viewer app first.** Going live from a phone isn't built yet; the WHIP and SRT ingest it would use already exist (`docs/DEVELOPER_PLATFORM.md`).
- **No purchases in the app.** Subscriptions, Valor, tributes, supporters and Wall seats may be shown if the viewer already has them, but there are no buy buttons and no links to buy. Buying stays on sver.tv, which keeps the app clear of store billing and out of the money ledgers.

## How it talks to the API

- The same endpoints and session cookie as the website. The app keeps the cookies the API sets in the device secure store and sends them back. Writes and the chat socket send the site `Origin`; the API's origin check is browser CSRF protection, which a native app gains nothing from bypassing.
- Live playback asks for `?transport=hls` and uses the native player (AVPlayer, ExoPlayer). WebRTC stays web-only.
- The `/live/beat` heartbeat is sent only while media advances. Guests asked for Turnstile are told the view may not count; the app never invents a token.
- Signup (it needs Turnstile) and password recovery open sver.tv. Account deletion is in the app, as the stores require: the Account screen lists what deletion affects, asks for the password (and an authenticator or recovery code when two-factor is on), and schedules it. Logging in during the 14-day grace period offers Keep my account.
- Go-live and existing push kinds reach the phone through Expo push, under the same switches as browser push (`docs/NOTIFICATIONS.md`).

## Reports and Take It Down

- Every live stream, Beacon and chat message has Report, plus Block for a S.V.E.R account's content, which both stores require for chat and video. Reports go to the same staff queue as the website's.
- Each report sheet starts with "Report an intimate image" in small dim text, as on the website. It opens the Take It Down request form on sver.tv ([TAKE_IT_DOWN.md](TAKE_IT_DOWN.md)) with the item filled in, using the same link as the website's report form, so the API hides the item while staff review the request. It shows when signed out too, since the form needs no account.
- "Take It Down requests" sits at the bottom of Home and of the Account (or Log in) screen, standing in for the website's footer link.

## v1 screens

1. **Log in**: password, then the authenticator code, with a button to type a recovery code instead. Links to create an account and recover a password. Signed in, the same screen is the account: Alerts, Log out, Delete your account, and Keep my account while deletion is pending.
2. **MAGNet**: the live rotation in API order, the featured stream, search, and recently live channels when nothing is on.
3. **Watch**: player, title, category, viewers, mature warning, hosting, and chat (read for everyone, send when signed in). Below the player: the SVER Plays controller on Plays channels, and CrowdSync (`docs/CROWDSYNC.md`): the channel's board, polls, predictions, counters, Faction Rally and Surge, with board effects over the video timed to this phone's distance from live. Board presses and predictions spend earned Engagement Valor only. **Skills are not offered in the app**: they spend Purchased Valor, which the stores treat as an in-app purchase. Chat shows a Skill when someone plays one from the website, and the same badges as the website (sub, supporter, Founder, guild, creator tier, MAGNet, tribute, linked Twitch/YouTube/Kick and bot lines), reply quotes, the pinned message and the shield-mode and subscriber-only notices. During a merged co-stream the app follows the shared chat as it starts and ends. Chat reconnects on its own and polls only while the socket is down and the app is in front. Owner and moderator tools (starting polls, resolving, counters, panic) stay on the website.
4. **Alerts**: the go-live push switch and this phone's registration.

## Screens now (November 2026 redesign)

The tab bar holds Home, Browse, Beacons, Following (signed in) and Log in or Account. `apps/mobile/README.md` lists the endpoints each one reads.

- **Home**: the featured stream with its reason and what is up next, MAGNet's spotlights, live channels you follow, and Live now in API order. It reads `/api/discovery/home`, which applies the viewer's language setting.
- **Browse**: genres of category tiles, live ones first, plus search for channels and categories. A category opens its live streams.
- **Beacons**: the short-video feed, with like, follow and report.
- **Following**: followed channels, live first, with Unfollow.
- **Watch**: player, streamer bar, a Play / Chat switch and the chosen pane, the order in `docs/DESIGN.md` "Phones". The app is upright everywhere else; Watch may turn sideways, where chat becomes a panel beside the video.
- **Account**: crest and side, Alerts, settings on sver.tv, Log out, and account deletion in the app (Keep my account while it is pending).

## After v1

- Channel pages.
- Provider sign-in (Google, Twitch, Discord, Kick): an app-intent OAuth start whose callback returns `sver://auth?code=…` with a one-time code, exchanged by `POST /api/auth/app-exchange` for a session. Until then a provider account adds a password through Forgot password on the website. Apple requires Sign in with Apple once Google sign-in is offered in the app.
- Emotes, raids and the up-next countdown.

## Done when

An iOS and an Android build installed from EAS can: log in with a password and with 2FA, browse MAGNet and search, open a live stream and play it under 10 seconds behind live, count as a viewer when signed in, read and send chat, receive a go-live push for a followed channel and open it, and log out. No screen has a buy button or a link to buy. `corepack pnpm typecheck`, `lint`, `test` and `bundle` pass in `apps/mobile`.
