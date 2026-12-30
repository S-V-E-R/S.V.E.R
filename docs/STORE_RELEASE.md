# Store release

How the phone app (`apps/mobile`, [MOBILE.md](MOBILE.md)) goes into the App Store and Google Play. The code side is ready: store build profiles in `apps/mobile/eas.json`, the encryption answer in `app.config.ts`, and a **Store build** workflow (`.github/workflows/store.yml`) that starts builds on EAS by hand. The accounts, the forms below and pressing Submit are Joe's, because each store signs its terms with the account holder.

The app already meets the store rules that usually hold a first review back: report and block on chat lines, Beacons and streams (`src/safety.tsx`), account deletion inside the app, Valor sold only through the store's own purchases ([STORE_SETUP.md](STORE_SETUP.md)), and no third-party sign-in on iOS (so Sign in with Apple isn't required; Android has Log in with Google, Twitch, Discord and Kick).

## 1. Accounts (Joe)

- **Expo:** the free account `joethechode` owns the EAS project `@joethechode/sver`, whose id is in `apps/mobile/app.config.ts`. Make an access token at expo.dev → Account settings → Access tokens for the `EXPO_TOKEN` repository secret. The free plan includes a small number of builds a month; one build per store per release fits in it.
- **Apple Developer Program:** $99 a year. Enrol as an organization if S.V.E.R has a D-U-N-S number, so the listing shows the company rather than a personal name. In App Store Connect, add the app with bundle ID `tv.sver.app`.
- **Google Play Console:** $25 once. A **personal** account made after November 13, 2023 must run a closed test with at least 12 testers who stay opted in for 14 days in a row before it can ask for production access. An **organization** account (it also needs a D-U-N-S number) skips that test. The Android package is `tv.sver.mobile`, the listing of the previous S.V.E.R mobile app, so no new app is created and its installs get this app as an update. Two things carry over from that listing: the first EAS build must be signed with its **upload key** (give the old keystore to `npx eas-cli credentials` → Android), or, if that key is lost, request an upload key reset in Play Console → App integrity with the certificate EAS prints; and the build number must be higher than the old app's last `versionCode` (set it once with `npx eas-cli build:version:set -p android`). If that listing already passed the closed test and reached production, the 12-tester test doesn't apply again.
- **Push:** the steps in `apps/mobile/README.md` "Push on a device" (FCM key for Android, APNs key for iOS, `EXPO_ACCESS_TOKEN` on the API host). Without them the store app works but go-live alerts don't arrive.

## 2. Build and send

1. GitHub → Actions → **Store build** → Run workflow. Pick the store, and tick "Send the finished builds" once the store listing exists. EAS asks nothing in CI, so the first iOS build needs its signing set up once from a computer: `npx eas-cli credentials` → iOS, and let EAS create the distribution certificate and profile. Android signing is created by EAS on the first build; Google Play App Signing then holds the real key, separate from the sideload APK key.
2. Builds go to App Store Connect (TestFlight) and to the Play Console internal track as drafts. Nothing is published until Joe submits a release for review in each console.
3. Every store build gets the next build number on EAS. The version shown in the store is `version` in `app.config.ts`.

## 3. Store listing (draft text)

Written from what the app does today. Change any of it.

- **Name:** S.V.E.R
- **Subtitle (Apple, 30 characters):** Live streams with a fair turn
- **Short description (Google, 80 characters):** Watch live streams where every streamer gets a fair turn, and join the chat.
- **Category:** Entertainment
- **Keywords (Apple, 100 characters):** live streaming,streams,gaming,watch live,chat,factions,small streamers,creators,go live alerts
- **Description:**

  S.V.E.R is live streaming for people who play, build and make.

  MAGNet gives every live stream a fair turn. Streams come up in rotation, not by viewer count, so you find people you'd never see on a front page.

  - Watch any live stream and chat with the streamer and viewers.
  - Get an alert when a channel you follow goes live.
  - Join polls, predictions and the channel's board with Valor you earn by watching.
  - Scroll Beacons, short vertical moments from streams.
  - See which channels you follow are live, with the app in your faction's colors.

  Report and block are on every chat line, Beacon and stream. Mature streams ask before they play.

  Valor is sold in the app and can be spent on tributes, Skills and one-month subscriptions. Watching and chatting are free.

- **Links:** privacy policy `https://sver.tv/privacy`, terms `https://sver.tv/terms`, support `https://sver.tv/help`, contact `https://sver.tv/contact`.
- **Account deletion link (Google asks for one):** `https://sver.tv/account`, where a signed-in user schedules deletion (Account security). The help center or `privacy@sver.tv` covers someone who can't sign in.

## 4. Privacy answers (Joe confirms)

From the app's own calls and the [privacy policy](https://sver.tv/privacy). Nothing is used for tracking across other companies' apps, nothing is sold, and all of it travels over HTTPS.

| Data | Why | Apple label | Google Data safety |
| --- | --- | --- | --- |
| Email and username (sign-in) | Account | Contact info, User ID: linked to the user, app functionality | Personal info: email address, user IDs; collected, required for sign-in |
| Chat messages, reports | The chat and safety features | User content: linked, app functionality | Messages: other in-app messages; App activity: other user-generated content |
| Watching heartbeat, device type (phone, tablet, app) | Viewer counts and streamers' totals | Usage data: product interaction, linked when signed in, analytics and app functionality | App activity: app interactions |
| Country from the IP address (the IP isn't stored) | Streamers' country totals | See below | See below |
| Valor purchases (the store's transaction ID or purchase token; never card details) | Crediting Valor, refunds | Purchases: linked, app functionality | Financial info: purchase history |
| Expo push token | Go-live alerts | Identifiers: device ID, linked, app functionality | Device or other IDs |
| Service logs | Security and troubleshooting | Diagnostics, not linked | App info and performance: diagnostics |

**Country:** whether a country looked up from the IP address counts as location depends on each store's wording at the time. Declaring it as coarse (Apple) or approximate (Google) location is the cautious choice. Joe's call.

Users can delete their data: yes, in the app (Account) and on the website.

## 5. Age rating and review notes (Joe confirms)

- **Content:** user-generated chat and live video from anyone with an account, moderated (AutoMod, moderators, reports), with a mature label that asks before playing. No gambling, no unrestricted web browser. The app sells Valor (in-app purchases), so say yes where a questionnaire asks about digital purchases. In both questionnaires, answer yes to user-generated content and to users being able to talk to each other. The mature label is the answer most likely to raise the rating.
- **Review account:** Apple's reviewers need a working login. Make a plain account for review, without two-factor, and put its username and password in App Review Information (never in this repo). Note that streams may be offline during review, and that 24/7 SVER Plays is always live.
- **Purchases:** Valor packs use Apple's or Google's own purchase sheet. Valor pays for tributes, Skills, one-month subscriptions and gift subs. The app never charges a card. In the US storefront one line says bonus Valor packs are on sver.tv ([MOBILE.md](MOBILE.md), "One link to sver.tv"). The review account must be listed in `STORE_TEST_USERS`, or its test purchase is refused ([STORE_SETUP.md](STORE_SETUP.md)).

## 6. Screenshots

Taken on a real phone or a simulator once the build is installed. Apple: 6.9-inch iPhone (1320 × 2868) and, because the app supports iPad (`supportsTablet: true`), 13-inch iPad (2064 × 2752). Google: at least 2 phone screenshots (each side between 320 and 3840 pixels, the long side at most twice the short one) and a 1024 × 500 feature graphic. Suggested set: MAGNet, a live stream with chat, CrowdSync on a stream, Beacons, go-live alerts.

To skip the iPad screenshots, set `supportsTablet` to `false` before the first store build; it can't be turned off later without dropping iPad users.
