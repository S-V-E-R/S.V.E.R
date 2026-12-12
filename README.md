# S.V.E.R

Live streaming for people who play, build, and make. Three factions, one seasonal war over every category.

Read `AGENTS.md` before working in this repo. What's built and what's left is in [docs/ROADMAP.md](docs/ROADMAP.md), also live at https://sver.tv/roadmap. Every module and system has its specification in [docs/](docs). The platform plan, operations notes and the work log are kept private; docs that mention `PLATFORM_PLAN.md`, `OPERATIONS.md` or `ChangeLog.md` refer to those.

## Specifications

- **Core modules:** [Login](docs/LOGIN.md), [Profiles](docs/PROFILES.md), [Live streams](docs/LIVE_STREAMS.md), [Factions](docs/FACTIONS.md), [MAGNet](docs/MAGNET.md), [Support](docs/SUPPORT.md), [CrowdSync](docs/CROWDSYNC.md), [VODs and clips](docs/VODS_CLIPS.md), [Beacons](docs/BEACONS.md)
- **Community:** [Guilds](docs/GUILDS.md), [Linked chat and restreaming](docs/LINKED_CHAT.md), [Community additions](docs/COMMUNITY.md), [Channel additions](docs/CHANNEL_ADDITIONS.md), [Notifications](docs/NOTIFICATIONS.md), [Discord bot](docs/DISCORD_BOT.md), [The Wall](docs/WALL.md)
- **Progression:** [Progression](docs/PROGRESSION.md), [Achievements and cosmetics](docs/ACHIEVEMENTS.md), [Platform supporters and Founders](docs/SUPPORTERS.md)
- **Creators and developers:** [Native alerts and overlays](docs/OVERLAYS.md), [OBS](docs/OBS.md), [SVER Desktop](docs/DESKTOP.md), [Developer platform](docs/DEVELOPER_PLATFORM.md), [S.V.E.R Plays](docs/PLAYS.md), [Fastmarch](docs/FASTMARCH.md)
- **Apps:** [Mobile app for iOS and Android](docs/MOBILE.md)
- **Revenue:** [S.V.E.R Ads](docs/ADVERTISERS.md), [Ad revenue sharing and Ad Valor](docs/ADS.md), [Merch store](docs/MERCH.md), [Creator storefronts](docs/STOREFRONTS.md)
- **Staff and safety:** [Admin tools](docs/ADMIN.md), [Viewer analytics](docs/ANALYTICS.md), [Take It Down removals](docs/TAKE_IT_DOWN.md), [Load test](docs/LOAD_TEST.md)
- **Look and voice:** [Design](docs/DESIGN.md), [Motion](docs/MOTION.md), [Copy](docs/COPY.md), [Lore](docs/LORE.md)
- **Legacy carryover notes:** [Live streams legacy triage](docs/LIVE_STREAMS_LEGACY.md), [Profiles legacy parity](docs/PROFILES_PARITY.md) (October 2026 audits; they cite the retired legacy codebase and local working notes, neither of which is in this repository)

## Layout

```
apps/api      Rust backend (Axum, Tokio, SQLx); crates under apps/api/crates
apps/web      Next.js frontend (TypeScript, React)
apps/mobile   Expo app for iOS and Android (see apps/mobile/README.md)
migrations    SQLx migrations, applied by the API on startup
infra         Dockerfiles, Nginx, backup units, media server (SRS) config, the Plays bridge and watchdog, example tuning files
config        Example tuning files (production tuning stays private; more under infra)
integrations  Game SDKs (JavaScript, Unity, Unreal), OBS bridge, Stream Deck plugin, automation bridge
scripts       Dev and publish scripts, component/navigation/media/Plays checks, /credits generator, legacy exports
docs          Module specifications and decision notes
```

SVER Desktop and the S.V.E.R Plays game runner are built outside this repository. Desktop talks to the platform through the public API, and its builds are published at https://github.com/S-V-E-R/desktop-releases. Plays' platform side (the bridge and watchdog in `infra/plays`) lives here; the game runner is its own project.

## Local development

Install Rust (pinned by `rust-toolchain.toml`), Node 24 (pnpm comes through `corepack`) and Docker Desktop. Keep secrets outside this repository. Local configuration lives at `%USERPROFILE%\SVER-dev\login.env`; `login.env.example` lists the names. Generate your own database password and 32-byte encryption key. Never point this service at a production database; it refuses a database containing the legacy Prisma/User tables.

```powershell
./scripts/dev.ps1 database
# In separate terminals:
./scripts/dev.ps1 api
./scripts/dev.ps1 web
```

Open http://localhost:3000. Postgres is bound only to `127.0.0.1:15432`. Development uses Cloudflare's official Turnstile test keys. With no Resend key, mail stays encrypted in the local `mail_jobs` table; `./scripts/dev.ps1 mail` writes verification/reset links to `%USERPROFILE%\SVER-dev\mail-preview.txt`, outside the workspace. Treat that file as sensitive and delete it after testing. Sign-in and sign-up show a provider's button only once its client ID and secret are configured; account settings list unconfigured providers as "Not configured yet" with Connect disabled.

## Checks

Install FFmpeg and ffprobe on the test machine. Module 8's integration test generates synthetic H.264/AAC segments and verifies the assembled MP4; it does not skip media validation when those tools are missing.

```powershell
./scripts/dev.ps1 test                      # reserved and WebSocket routes, login, profiles, streams, unit tests
cd apps/api; cargo fmt --check; cargo clippy --all-targets -- -D warnings
cd apps/web; corepack pnpm typecheck; corepack pnpm test; corepack pnpm lint; corepack pnpm build
cd apps/mobile; corepack pnpm typecheck; corepack pnpm lint; corepack pnpm test; corepack pnpm bundle
```

CI runs the same checks on every pull request and every push to main (`.github/workflows/ci.yml`), plus the integration kit tests, the `/credits` license check and a scan for leaked secrets. Integration tests require a local database named `sver_rebuild`; each run creates a uniquely named schema and removes only that schema. They use synthetic users and controlled HTTP responses, so no real email is sent. For the explicit live Resend simulator check, set `SVER_TEST_RESEND=1` only in the test process.

Spacing check: `node scripts/check-spacing.cjs`. Browser-level checks: `node scripts/check-navigation.mjs` (against a built frontend on port 13001 and the local API), `node scripts/check-stream-studio.cjs <path-to-jsdom>` for a component check with mocked network traffic, and `node scripts/check-media.cjs` for the isolated real-media proof. The signup screens' jsdom check (`scripts/check-signup.cjs`) takes no argument and runs as part of `corepack pnpm test` in apps/web, so CI runs it too. The other `scripts/check-*.cjs` files (chat, discovery, factions, game catalog, Plays, roadmap, shell, teams) are component checks that take a path to jsdom or Playwright (whichever the script names) as their argument. After changing API crates or web dependencies, regenerate the license list with `node scripts/credits.mjs`; CI fails when `/credits` is stale.

Also local only, not run in CI: `node scripts/check-profile-parity.mjs [origin]` drives headless Chrome against a built frontend (default `http://127.0.0.1:13001`) with synthetic users; it needs `DATABASE_URL` pointing at the local `sver_rebuild` database and the API running with `APP_ORIGIN` set to the web origin. `node --test scripts/link-templates.test.mjs` tests the social-link URL templates. `python scripts/check-plays-bridge.py` and `python scripts/check-plays-watchdog.py` test the Plays bridge and watchdog in `infra/plays`; neither needs a running game or network.

The anonymous removal form also has a component check: `node scripts/check-take-it-down.cjs <path-to-jsdom>`. Its backend acceptance cases run within the Profiles integration suite, using generated non-sensitive images and a fake cache-purge service.

The opt-in Rust/SRS ingest test also checks real callbacks, media decoding, reconnect, rotation and Stop against an isolated database and disposable media server. See [prerequisites and run command](docs/LIVE_STREAMS.md#integrated-rustsrs-ingest-proof--october-3); it is separate from normal CI and does not establish OBS/browser/CDN acceptance.

The single reserved-username list is `apps/api/crates/sver/src/reserved.rs`; `tests/reserved_routes.rs` fails if any `apps/web/app` or `apps/web/public` top-level entry or the first path segment of any `source` (redirect, rewrite or header) in `apps/web/next.config.ts`, is not reserved. Likewise, every API WebSocket route must be upgraded by `infra/nginx-sver-stage.conf`; `tests/websocket_routes.rs` fails when one isn't.

## Provider and production setup

OAuth callbacks default to `APP_ORIGIN/api/auth/oauth/{google,twitch,discord,kick}/callback`. Optional `GOOGLE_REDIRECT_URI`, `TWITCH_REDIRECT_URI`, `DISCORD_REDIRECT_URI` and `KICK_REDIRECT_URI` preserve exact registered callbacks for both authorization and token exchange. They must be HTTPS (loopback HTTP is allowed for development), with no query or fragment, on the same `/api/auth/oauth/{provider}/callback` path. Sign-in scopes are Google `openid email profile`, Twitch `user:read:email`, Discord `identify email` and Kick `user:read`. Google, Discord and Kick send S256 PKCE; Twitch uses its documented confidential-client flow. YouTube (`YOUTUBE_CLIENT_ID`/`YOUTUBE_CLIENT_SECRET`, a separate Google project) is for linked chat only, never sign-in. When linking chat, Twitch, Kick and YouTube are asked for chat scopes instead of the sign-in ones ([docs/LINKED_CHAT.md](docs/LINKED_CHAT.md)).

Production requires `APP_ENV=production`, an HTTPS `APP_ORIGIN`, real Turnstile keys, `RESEND_API_KEY`, a verified `MAIL_FROM`, a durable encryption key and a dedicated clean database. Serve Next and `/api` on the same origin and bind the API privately. Production also requires `TRUSTED_PROXY_IP`, the proxy's address (`127.0.0.1` for a same-host nginx). The proxy must overwrite `X-Real-IP` with the real client IP (behind Cloudflare: `real_ip_header CF-Connecting-IP` with `set_real_ip_from` for Cloudflare's ranges) and block direct public access to the API; otherwise every per-IP limit becomes one shared bucket. The API also refuses to start in production without `FACTIONS_TUNING_FILE`, a private JSON file outside the repo that must set the season start (`starts_at`; see [docs/FACTIONS.md](docs/FACTIONS.md)). With recording storage enabled it also needs `VOD_TUNING_FILE`, and with `VOD_STORAGE=s3` it needs `BEACON_TUNING_FILE`. Recordings must go to a private bucket separate from the public profile-media bucket. Images are built from `infra/api.Dockerfile` and `infra/web.Dockerfile` (see `compose.stage.yaml`). `login.env.example` lists the main settings the API reads: streaming and CDN, recording and profile media storage, payments, the Discord bot, GIFs, outside emotes and private tuning files.

Passwords, stream keys and 2FA setup/recovery values never belong in logs. Back up the database and the encryption key separately. `sver-import-check` defaults to a disposable local rehearsal; its `--check-live` and `--apply-live` modes are restricted to the dedicated live database. Point the external uptime monitor at `GET /api/ready` (200 when the database answers, 503 otherwise); `GET /api/health` is liveness only and never touches the database.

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
