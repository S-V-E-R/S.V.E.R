# S.V.E.R

Live streaming for people who play, build, and make. Three factions, one seasonal war over every category.

Building an app, bot, overlay or game on S.V.E.R? Start at https://sver.tv/developers and [integrations/](integrations).

Read `AGENTS.md` before working in this repo. What's built and what's left is in [docs/ROADMAP.md](docs/ROADMAP.md), also live at https://sver.tv/roadmap. Every module and system has its specification in [docs/](docs). The platform plan, operations notes and the work log are kept private; docs that mention `PLATFORM_PLAN.md`, `OPERATIONS.md` or `ChangeLog.md` refer to those.

## Specifications

- **Core modules:** [Login](docs/LOGIN.md), [Profiles](docs/PROFILES.md), [Live streams](docs/LIVE_STREAMS.md), [Factions](docs/FACTIONS.md), [MAGNet](docs/MAGNET.md), [Support](docs/SUPPORT.md), [CrowdSync](docs/CROWDSYNC.md), [VODs and clips](docs/VODS_CLIPS.md), [Beacons](docs/BEACONS.md)
- **Community:** [Guilds](docs/GUILDS.md), [Tournaments](docs/TOURNAMENTS.md), [Linked chat and restreaming](docs/LINKED_CHAT.md), [Community additions](docs/COMMUNITY.md), [Channel additions](docs/CHANNEL_ADDITIONS.md), [Notifications](docs/NOTIFICATIONS.md), [Discord bot](docs/DISCORD_BOT.md), [The Wall](docs/WALL.md)
- **Progression:** [Progression](docs/PROGRESSION.md), [Achievements and cosmetics](docs/ACHIEVEMENTS.md), [Platform supporters and Founders](docs/SUPPORTERS.md)
- **Creators and developers:** [Native alerts and overlays](docs/OVERLAYS.md), [OBS](docs/OBS.md), [SVER Desktop](docs/DESKTOP.md), [Developer platform](docs/DEVELOPER_PLATFORM.md), [S.V.E.R Plays](docs/PLAYS.md), [Fastmarch](docs/FASTMARCH.md)
- **Apps:** [Mobile app for iOS and Android](docs/MOBILE.md), [Store setup](docs/STORE_SETUP.md), [Store release](docs/STORE_RELEASE.md)
- **Revenue:** [S.V.E.R Ads](docs/ADVERTISERS.md), [Ad revenue sharing and Ad Valor](docs/ADS.md), [Merch store](docs/MERCH.md), [Creator storefronts](docs/STOREFRONTS.md)
- **Staff and safety:** [Admin tools](docs/ADMIN.md), [Viewer analytics](docs/ANALYTICS.md), [Recaps](docs/RECAPS.md), [Take It Down removals](docs/TAKE_IT_DOWN.md), [Load test](docs/LOAD_TEST.md)
- **Look and voice:** [Design](docs/DESIGN.md), [Mockups](docs/design/README.md), [Motion](docs/MOTION.md), [Copy](docs/COPY.md), [Lore](docs/LORE.md)

## Layout

```
apps/api      Rust backend (Axum, Tokio, SQLx); crates under apps/api/crates
apps/web      Next.js frontend (TypeScript, React)
apps/mobile   Expo app for iOS and Android (see apps/mobile/README.md)
migrations    SQLx migrations, applied by the API on startup
infra         Dockerfiles, Nginx, backup units, media server (SRS) config, the Plays bridge and watchdog, example tuning files
config        Example tuning files (production tuning stays private; more under infra)
integrations  Game SDKs (JavaScript, Unity, Unreal) with example games, a chat-game example, OBS bridge, Stream Deck plugin, automation bridge
scripts       Dev and publish scripts, component/navigation/media/Plays checks, /credits generator
docs          Module specifications and decision notes
```

SVER Desktop and the S.V.E.R Plays game runner are built outside this repository. Desktop talks to the platform through its API, and its Windows builds are published at https://github.com/S-V-E-R/desktop-releases. Plays' platform side (the bridge and watchdog in `infra/plays`) lives here; the game runner is its own project.

## Where to find a feature

Specs are in [docs/](docs). API paths are under `apps/api/crates/sver/src/`, web paths under `apps/web/` and mobile paths under `apps/mobile/`. A dash means that app has no screen of its own for it.

| Feature | Spec | API | Web | Mobile |
| --- | --- | --- | --- | --- |
| Sign-in and accounts | [LOGIN](docs/LOGIN.md) | `auth.rs`, `oauth.rs`, `account.rs`, `security.rs` | `app/login`, `app/signup`, `app/settings` | `app/sign-in.tsx`, `src/auth.tsx` |
| Profiles and channel pages | [PROFILES](docs/PROFILES.md), [CHANNEL_ADDITIONS](docs/CHANNEL_ADDITIONS.md) | `profiles.rs`, `social.rs`, `studio.rs`, `wall.rs`, `persona.rs` | `app/[username]`, `app/studio/channel` | `app/watch/[username].tsx` |
| Live streaming and playback | [LIVE_STREAMS](docs/LIVE_STREAMS.md) | `streams.rs`, `streams/`, `playback.rs`, `integrity.rs`, `raids.rs` | `app/[username]/live`, `app/studio/stream`, `components/LivePlayer.tsx` | `app/watch/[username].tsx`, `src/player.tsx` |
| Chat and moderation | [LIVE_STREAMS](docs/LIVE_STREAMS.md), [COMMUNITY](docs/COMMUNITY.md) | `chat.rs`, `moderation.rs`, `commands.rs`, `bot.rs`, `emotes.rs`, `outside_emotes.rs` | `components/Chat.tsx`, `app/studio/chat`, `app/studio/emotes` | `src/chat.tsx`, `src/mod-tools.tsx` |
| Linked chat, restreaming and Bluesky posts | [LINKED_CHAT](docs/LINKED_CHAT.md), [COMMUNITY](docs/COMMUNITY.md) | `linked_chat.rs`, `restream.rs`, `bluesky.rs` | `app/studio/linked-chat`, `app/studio/restream`, `app/studio/bluesky` | - |
| MAGNet and discovery | [MAGNET](docs/MAGNET.md) | `magnet.rs`, `discovery.rs` | `app/page.tsx`, `app/magnet`, `app/browse`, `app/search`, `components/home` | `app/(tabs)/index.tsx`, `app/(tabs)/browse.tsx` |
| Factions | [FACTIONS](docs/FACTIONS.md) | `factions/` | `app/factions`, `app/war-map`, `app/choose-side`, `lib/factions.ts` | `src/theme.ts` |
| Guilds, tournaments and co-streams | [GUILDS](docs/GUILDS.md), [TOURNAMENTS](docs/TOURNAMENTS.md) | `guilds/`, `squads.rs` | `app/guilds`, `app/g`, `app/squads`, `app/studio/squads` | `src/chat.tsx` (shared chat) |
| Subscriptions, Valor and payouts | [SUPPORT](docs/SUPPORT.md) | `support.rs`, `subs.rs`, `payouts.rs`, `ledger.rs`, `stripe.rs`, `tiers.rs`, `money.rs`, `app_store.rs`, `engagement.rs` (loyalty points and rewards) | `app/wallet`, `app/studio/payouts`, `app/studio/rewards`, `components/Subscribe.tsx` | `app/wallet.tsx`, `src/valor.tsx`, `src/subscribe.tsx` |
| Charity streams, Good Works and Lights | [SUPPORT](docs/SUPPORT.md) ("Shine") | `shine.rs`, `lights.rs` | `app/studio/shine`, `app/admin/shine` | - |
| CrowdSync and Plays | [CROWDSYNC](docs/CROWDSYNC.md), [PLAYS](docs/PLAYS.md) | `boards.rs`, `crowd.rs`, `skills.rs`, `surge.rs`, `gateway.rs`, `catalog.rs`, `plays.rs` | `app/crowdsync`, `app/studio/board`, `components/Board.tsx`, `components/PlaysControls.tsx` | `src/crowd.tsx`, `src/plays.tsx`, `src/skills.tsx` |
| VODs and clips | [VODS_CLIPS](docs/VODS_CLIPS.md) | `videos/` | `app/videos`, `app/clips`, `app/studio/videos` | - |
| Beacons | [BEACONS](docs/BEACONS.md) | `beacons/` | `app/beacons`, `app/studio/beacons` | `app/(tabs)/beacons.tsx` |
| Notifications and messages | [NOTIFICATIONS](docs/NOTIFICATIONS.md), [COMMUNITY](docs/COMMUNITY.md) | `alerts.rs`, `dms.rs`, `staff_push.rs`, `jobs.rs` (mail) | `app/notifications`, `app/messages`, `app/settings/notifications` | `app/alerts.tsx`, `src/push.ts` |
| Progression and achievements | [PROGRESSION](docs/PROGRESSION.md), [ACHIEVEMENTS](docs/ACHIEVEMENTS.md) | `progression.rs`, `achievements.rs` | `components/shell/DailyOrders.tsx`, `components/Achievements.tsx` | - |
| Staff, safety and Take It Down | [ADMIN](docs/ADMIN.md), [TAKE_IT_DOWN](docs/TAKE_IT_DOWN.md) | `safety.rs`, `safety/`, `take_down.rs`, `bans.rs`, `switches.rs`, `staff_console.rs`, `staff_streams.rs` | `app/admin`, `app/take-it-down` | `src/safety.tsx` (report and block) |
| Analytics and Open data | [ANALYTICS](docs/ANALYTICS.md), [CHANNEL_ADDITIONS](docs/CHANNEL_ADDITIONS.md) | `analytics.rs`, `analytics/`, `ravens_eye.rs`, `open_data.rs` | `app/studio/analytics`, `app/admin/ravens-eye`, `app/open-data` | - |
| Recaps | [RECAPS](docs/RECAPS.md) | `recaps.rs` | `app/recap` | - |
| Overlays, OBS and developer apps | [OVERLAYS](docs/OVERLAYS.md), [OBS](docs/OBS.md), [DEVELOPER_PLATFORM](docs/DEVELOPER_PLATFORM.md) | `overlays.rs`, `devapps.rs`, `events.rs`, `probe.rs` | `app/overlay`, `app/dock`, `app/developers`, `app/settings/developer`, `app/go` | - |
| Ads | [ADS](docs/ADS.md), [ADVERTISERS](docs/ADVERTISERS.md) | `ads.rs`, `adserve.rs`, `adnet.rs` | `app/advertise`, `app/admin/ads`, `components/Ads.tsx` | - |
| Storefronts, The Wall and supporters | [STOREFRONTS](docs/STOREFRONTS.md), [WALL](docs/WALL.md), [SUPPORTERS](docs/SUPPORTERS.md) | `store.rs`, `seats.rs`, `supporters.rs` | `app/store`, `app/wall`, `app/supporters` | `src/subscriptions.tsx` (cancel a membership) |
| Discord bot | [DISCORD_BOT](docs/DISCORD_BOT.md) | `discord/` | `app/studio/discord`, `app/admin/discord` | - |

Watch the names: `wall.rs` is the wall of posts on a profile. The Wall at `/wall` is `seats.rs`. Merch ([MERCH](docs/MERCH.md)) has no code of its own.

**Web** (`apps/web`): `app/` holds the routes, one folder per URL; `components/` the shared React parts; `lib/` data and logic, with `*.test.mts` tests beside it; `app/globals.css` and `styles/` the CSS.

**API** (`apps/api`): one crate, `crates/sver`. `src/lib.rs` has config, the router and request checks; `src/main.rs` starts the background loops; integration tests are in `tests/`.

## Local development

You need:

- Rust (the version in `rust-toolchain.toml`)
- Node 24 (pnpm comes through `corepack`)
- Docker Desktop
- FFmpeg with ffprobe, for the API tests

`scripts/dev.ps1` is written for Windows: it reads `%USERPROFILE%\SVER-dev\login.env` and runs `sver.exe`. On another system, set the same variables yourself and run `docker compose up -d --wait`, `cargo run` in `apps/api` and `corepack pnpm dev` in `apps/web`.

### First time

1. Make your settings file outside the repository. This never overwrites one you already have:

   ```powershell
   New-Item -ItemType Directory -Force "$env:USERPROFILE\SVER-dev" | Out-Null
   $config = "$env:USERPROFILE\SVER-dev\login.env"
   if (-not (Test-Path $config)) { Copy-Item login.env.example $config }
   ```

2. In that file, set three values. The rest of the example works as it is.
   - `SVER_DB_PASSWORD`: a password of your own, letters and digits.
   - `DATABASE_URL`: the same password in place of `YOUR_LOCAL_PASSWORD`.
   - `ENCRYPTION_KEY`: 32 random bytes in base64. This prints one:

     ```powershell
     $bytes = [byte[]]::new(32); [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes); [Convert]::ToBase64String($bytes)
     ```

3. Install the web packages: `cd apps/web; corepack pnpm install --frozen-lockfile; cd ../..`

### Run it

Start the database first, then the API (it applies the migrations as it starts), then the web app:

```powershell
./scripts/dev.ps1 database
./scripts/dev.ps1 api    # in its own terminal
./scripts/dev.ps1 web    # in another
```

Open http://localhost:3000. The mobile app has its own steps in [apps/mobile/README.md](apps/mobile/README.md).

Postgres is bound only to `127.0.0.1:15432`. Never point this service at a production database; it refuses a database containing the legacy Prisma/User tables. Development uses Cloudflare's official Turnstile test keys. With no Resend key, mail stays encrypted in the local `mail_jobs` table; `./scripts/dev.ps1 mail` writes verification and reset links to `%USERPROFILE%\SVER-dev\mail-preview.txt`, outside the workspace. Treat that file as sensitive and delete it after testing. Sign-in and sign-up show a provider's button only once its client ID and secret are configured; account settings list unconfigured providers as "Not configured yet" with Connect disabled.

## Checks

Run the checks for each app you touched. Each line starts at the repository root.

```powershell
./scripts/dev.ps1 database
./scripts/dev.ps1 test
cd apps/api; cargo fmt --check; cargo clippy --all-targets -- -D warnings
cd apps/web; corepack pnpm typecheck; corepack pnpm test; corepack pnpm lint; corepack pnpm build
cd apps/mobile; corepack pnpm typecheck; corepack pnpm test; corepack pnpm lint; corepack pnpm bundle
```

### What one command runs

| Command | Runs |
| --- | --- |
| `./scripts/dev.ps1 test` | Reserved names, WebSocket routes, the login, profiles (including Take It Down) and streams suites, unit tests |
| `corepack pnpm test` in `apps/web` | The tests in `lib/` (including the social-link URL templates); component checks for signup, chat, discovery, roadmap, shell, stream studio, Take It Down, push, mini player, board and season; the spacing check |
| `corepack pnpm test` in `apps/mobile` | The tests in `src/` |

The API tests need the local database named `sver_rebuild`, FFmpeg and ffprobe. Each run creates a uniquely named schema and removes only that schema. They use synthetic users and controlled HTTP responses, so no real email is sent. The video tests make real H.264/AAC segments and check the assembled MP4; they do not skip when FFmpeg is missing.

Two API tests guard shared lists. Reserved usernames are in `apps/api/crates/sver/src/reserved.rs`: `tests/reserved_routes.rs` fails if a top-level entry of `apps/web/app` or `apps/web/public`, or the first path segment of a `source` in `apps/web/next.config.ts`, is missing from it. `tests/websocket_routes.rs` fails when an API WebSocket route is not upgraded by `infra/nginx-sver-stage.conf`.

### What CI runs

On every pull request and every push to main (`.github/workflows/ci.yml`): everything above, plus the integration kit tests, the Plays bridge and watchdog checks, the `/credits` license check and a secret scan. After changing API crates or web dependencies, regenerate the license list with `node scripts/credits.mjs`; CI fails when `/credits` is stale.

### Run by hand

CI does not run these.

| Check | Command | Needs |
| --- | --- | --- |
| Teams, game catalog, Plays and factions pages | `node scripts/check-<teams, game-catalog, plays or factions>.cjs <path-to-playwright>` | A built web app (`pnpm build`), Microsoft Edge, and port 8080 free (stop your local API); run them one at a time |
| Navigation | `node scripts/check-navigation.mjs` | A built web app on port 13001, the local API, and the dev database in Docker (for another local Postgres, set `NAV_LOCAL_PSQL=1` and `DATABASE_URL`) |
| Profile pages | `node scripts/check-profile-parity.mjs [origin]` | About 4 minutes, a built web app (default `http://127.0.0.1:13001`), Chrome or Edge, `psql` on the path, `DATABASE_URL` for the local `sver_rebuild`, and the API run with `APP_ORIGIN` set to the web origin |
| Real media | `node scripts/check-media.cjs` | Docker and FFmpeg |
| The publish script | `./scripts/check-publish.ps1` | Git and gitleaks |

There are two more opt-in tests. The [Rust/SRS ingest test](docs/LIVE_STREAMS.md#integrated-rustsrs-ingest-proof--october-3) checks real callbacks, decoding, reconnect, rotation and Stop against a disposable media server; it does not show that OBS, browsers or the CDN work. For the live Resend simulator check, set `SVER_TEST_RESEND=1` only in the test process.

## Finding something to work on

- [docs/ROADMAP.md](docs/ROADMAP.md) says what is done and what is not.
- Most specs in [docs/](docs) have a "Done when" list; what is unmet or marked not built is what is left.
- Bug fixes are always welcome. Open an issue before building a new feature. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Provider and production setup

OAuth callbacks default to `APP_ORIGIN/api/auth/oauth/{google,twitch,discord,kick}/callback`. Optional `GOOGLE_REDIRECT_URI`, `TWITCH_REDIRECT_URI`, `DISCORD_REDIRECT_URI` and `KICK_REDIRECT_URI` preserve exact registered callbacks for both authorization and token exchange. They must be HTTPS (loopback HTTP is allowed for development), with no query or fragment, on the same `/api/auth/oauth/{provider}/callback` path. Sign-in scopes are Google `openid email profile`, Twitch `user:read:email`, Discord `identify email` and Kick `user:read`. Google, Discord and Kick send S256 PKCE; Twitch uses its documented confidential-client flow. YouTube (`YOUTUBE_CLIENT_ID`/`YOUTUBE_CLIENT_SECRET`, a separate Google project) is for linked chat only, never sign-in. When linking chat, Twitch, Kick and YouTube are asked for chat scopes instead of the sign-in ones ([docs/LINKED_CHAT.md](docs/LINKED_CHAT.md)).

Production requires `APP_ENV=production`, an HTTPS `APP_ORIGIN`, real Turnstile keys, `RESEND_API_KEY`, a verified `MAIL_FROM`, a durable encryption key and a dedicated clean database. Serve Next and `/api` on the same origin and bind the API privately. Production also requires `TRUSTED_PROXY_IP`, the proxy's address (`127.0.0.1` for a same-host nginx). The proxy must overwrite `X-Real-IP` with the real client IP (behind Cloudflare: `real_ip_header CF-Connecting-IP` with `set_real_ip_from` for Cloudflare's ranges) and block direct public access to the API; otherwise every per-IP limit becomes one shared bucket. The API also refuses to start in production without `FACTIONS_TUNING_FILE`, a private JSON file outside the repo that must set the season start (`starts_at`; see [docs/FACTIONS.md](docs/FACTIONS.md)). With recording storage enabled it also needs `VOD_TUNING_FILE`, and with `VOD_STORAGE=s3` it needs `BEACON_TUNING_FILE`. Recordings must go to a private bucket separate from the public profile-media bucket. Images are built from `infra/api.Dockerfile` and `infra/web.Dockerfile` (see `compose.stage.yaml`). `login.env.example` lists the main settings the API reads: streaming and CDN, recording and profile media storage, payments, the Discord bot, GIFs, outside emotes and private tuning files.

Passwords, stream keys and 2FA setup/recovery values never belong in logs. Back up the database and the encryption key separately. Point the external uptime monitor at `GET /api/ready` (200 when the database answers, 503 otherwise); `GET /api/health` is liveness only and never touches the database.

Take It Down deployment also needs `MEDIA_CLOUDFLARE_ZONE_ID` and `MEDIA_CLOUDFLARE_PURGE_TOKEN` with Cache Purge permission for the zone serving media. Verify a synthetic URL purge before activation; storage deletion alone does not remove cached copies. Configure `VAPID_PUBLIC_KEY`, `VAPID_PRIVATE_KEY` and `VAPID_SUBJECT`. These keys run all browser push: member notification alerts and the required staff removal alerts. Then enroll each staff browser from `/admin/take-it-down`. Mail and push use durable Postgres jobs. See [the removal spec and acceptance limits](docs/TAKE_IT_DOWN.md).

Phone push for the S.V.E.R app is separate from these browser push keys. Set `EXPO_ACCESS_TOKEN` (an Expo access token for the EAS project) on the API. Until it is set, the API stores phone tokens and does not send. FCM and APNs credentials are uploaded with `eas credentials`, not stored here. See `apps/mobile/README.md`.

## Contributing

To publish a change, use a feature branch, run the relevant checks, and stage only the files you want to commit:

```powershell
git switch -c my-change
git add -- path/to/changed-file
./scripts/publish.ps1 -Message "Describe the change"
```

The script requires Git and the gitleaks CLI. It scans for secrets, commits staged files and pushes the current branch to `origin` (override with `-Remote`). With nothing staged, it scans and pushes existing commits. It refuses `main`, `master` and staged private configuration/documentation; it leaves unstaged work alone. It does not merge, pull, rebase or deploy. Open a pull request after publishing; deployment to OVH remains a separate action. Run `./scripts/check-publish.ps1` to check the script against a disposable local Git remote.

S.V.E.R is open source. Read `CONTRIBUTING.md` to get started; outside contributors sign the CLA (`CLA.md`) once, through a bot on their first pull request. Report security problems privately as described in `SECURITY.md`.

## License

GNU Affero General Public License v3.0. See `LICENSE`. If you run a modified version of S.V.E.R as a service, you must publish your changes under the same license.
