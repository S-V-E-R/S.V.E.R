# Module 3: Live streams and chat

**Closed October 12, 2026 by user acceptance** after a real OBS run (AMD H.264, B-frames off): direct WebRTC about 0.2–0.4 s and CDN about 3.4–3.6 s glass-to-glass; a reconnect within 60 s kept the broadcast and its viewers; real playback drove the count; OBS captions reached viewers; a clip link posted to Discord played inline. Fixes found during the run: per-run media time and per-browser comparison in viewer integrity, a resuming broadcast stays public as RECONNECTING, the B-frames probe, and clip thumbnails from mid-GOP segments. Measured October 16, 2026: one SRS process serves WebRTC from a single thread, so its CPU (not host bandwidth) caps direct viewers across all streams, and an overloaded SRS drops the publisher; the global budget is set from that ceiling in private config, and larger audiences go to the CDN. Soak: SVER Plays has run as one unbroken broadcast for over nine days across many deploys.

Started October 3, 2026 at the user's direction. **Build history: stream backend, Creator Studio, player/accounting, chat/moderation, Take It Down, staff username resets and the initial viewer-integrity system are deployed. Chat social features, custom emotes, go-live alerts, raids, hosting, measured OBS warnings, staff stream operations and spike chat protection are implemented and deployed (October 4). The Bunny CDN path (signed per-stream URLs, cached segments) and the IPinfo network data are deployed (October 7). Load tests on October 8 and 16 set the WebRTC limits for automatic switching ([receipt](webrtc-capacity.json)), and the real-OBS run above closed the module.** Modules 1 and 2 are closed by user acceptance.

This document expands Module 3 of `PLATFORM_PLAN.md` (private), the security contract in [LOGIN.md](LOGIN.md), and the approved profile/moderation rules in [PROFILES.md](PROFILES.md). Existing plan requirements are identified below. Details marked **Proposed** are implementation defaults for review, not recorded user decisions. Engineering measurements remain open even if the product defaults are accepted.

## Required launch scope

- A verified account with working authenticator MFA can stream from OBS over RTMP, without an application. MFA is optional for viewers.
- A channel has one stream key and at most one active broadcast. Regenerating the key invalidates it immediately and disconnects its publisher.
- Title up to 140 characters and a category are editable before and during a broadcast. A disconnected encoder has **60 seconds** to resume the same broadcast.
- Small audiences use direct SRS WebRTC at about one second. Above a measured capacity threshold, the player switches automatically to delivery through Bunny with a **3–5-second** target. Standard HLS remains a compatibility fallback.
- No video re-encoding. SRS handles the audio conversion needed for WebRTC. Studio shows OBS guidance and warnings for B-frames, keyframe interval and excessive bitrate.
- Viewer counts represent playback sessions, update about every ten seconds, and do not count merely opening chat or the page.
- Verified signed-in users can send chat messages up to 500 characters. Join loads the latest 100 visible messages of the current stream (see "Fresh chat each stream"). Standard emoji are supported.
- Owners appoint channel moderators. Owners/moderators delete messages, time out users for 1 minute through 14 days, and ban/unban. Slow mode is off or 3–120 seconds; link blocking exempts owners/moderators; banned words automatically reject matching messages.
- Launch includes stream and chat reports/moderation. Reuse Module 2's staff permissions, report feedback, strikes and appeals. Its level-three strike opens a separate account-ban review; it never automatically bans an account.

Added October 3, 2026 by Joe: chat mentions, replies, a pinned message, badges and custom emotes; go-live alerts; raids; and hosting. They are specified in "Social features" below.

Viewbot detection was moved into this module by Joe on October 3, 2026 ("Viewer integrity" below).

WHIP and SRT ingest are built (October 8, 2026; [DEVELOPER_PLATFORM.md](DEVELOPER_PLATFORM.md), Section 5): Studio offers them beside RTMP, which stays the default. Deferred by the platform plan: alerts/overlays and chat replay (animated emotes were deferred too, and were built on Joe's ask on December 12, 2026; see Custom emotes). External-platform chat is Linked chat ([LINKED_CHAT.md](LINKED_CHAT.md)), built right after this module closes. VODs/clips are Module 8. CrowdSync is Module 7 ([CROWDSYNC.md](CROWDSYNC.md)). Faction influence belongs to Module 4. Subscriptions, Valor (Purchased and Engagement), co-streams and payouts are Module 6, Support ([SUPPORT.md](SUPPORT.md)). Discovery rotation and MAGNet belong to their own modules; this module supplies live state and categories without adding ranking rules.

## Investigation evidence

Read-only inspection on October 3 found:

| Area | Evidence and implication |
| --- | --- |
| Existing media runtime | `srs.service` and `srs-hook-proxy.service` are active on the production server. SRS reports **7.0.136**, with one active stream at inspection. This is inventory, not rebuild playback acceptance. |
| Existing configuration | `/opt/srs/trunk/conf/sver.conf` has `hls_fragment 1`, `hls_window 30`, `hls_wait_keyframe on`, `rtmp_to_rtc on`, and `gop_cache off`. No values were changed. |
| Legacy delivery settings | The legacy backend has SRS ingest/API and Bunny CDN URLs configured. `SRS_LLHLS_URL` and `BUNNY_CDN_TOKEN` are unset in that runtime. This does not establish the complete CDN configuration or prove absence of another packager. |
| Preservation | Both `sver-plays.service` and `sver-plays-obs.service` remain active. Existing media callbacks, streams, recordings and retention jobs must be preserved. |
| Current rebuild | Login provides `authorize_streaming`, recent-authentication/MFA proof, opaque sessions, encryption, rate limits and an existing worker. Module 2 has since added local migration `0004_profiles.sql` and profile/safety APIs and pages; its separate import/deployment work continues. |
| Latency/capacity | Short local capture-to-decode measurements now exist below. Both were later established: the October 12 OBS run measured latency on both paths, and the October 8 and 16 load tests measured WebRTC capacity ([receipt](webrtc-capacity.json)). |

SRS documents RTMP-to-WebRTC with AAC-to-Opus conversion and WHEP playback. Its HLS documentation warns about segment, encoder and player-buffer latency; an fMP4 setting alone does not establish a working low-latency delivery path. Validate the actual manifest, player and CDN behavior before making latency claims. [SRS WebRTC](https://ossrs.io/lts/en-us/docs/v7/doc/webrtc), [SRS HLS](https://ossrs.io/lts/en-us/docs/v7/doc/hls).

The October 2026 carryover triage read the legacy source, schemas and tests. No legacy tests were executed.

### Local media protocol proof — October 3

[`scripts/check-media.cjs`](../scripts/check-media.cjs) publishes synthetic H.264/AAC into disposable SRS containers. [`scripts/media-webrtc.py`](../scripts/media-webrtc.py) receives real WebRTC media. The [aggregate receipt](media-proof-local.json) records the latest successful run, pinned image IDs, input settings and measurements. Local run instructions are in the private `OPERATIONS.md` ("Module 3 local media proof").

Completed checks: SRS keeps the public stream name separate from the private `?key=` publish parameter; missing, wrong and duplicate credentials fail; playback manifests/segment paths omit the key; a second publisher cannot displace the first; actual HLS video and WebRTC audio/video decode; reconnect changes the media client; SRS kick plus fixture revocation rejects republish; a rotated old key and an unavailable hook both deny publish. The fixture's authorization is deliberately controlled: it does not exercise Login, profile eligibility, database transactions or the required persisted 60-second reconnect lifecycle.

An optional comparison uses the already-installed legacy LL-HLS worker image, unchanged. Its real CMAF parts and blocking reload work, malformed reload parameters fail, and the old publisher route disappears after reconnect. A low-latency receiver starts at the latest independent part and feeds successive parts into FFmpeg. The ordinary FFmpeg HLS receiver uses whole segments and buffers considerably more; neither receiver is a browser player. The worker reads completed one-second SRS HLS segments before producing 500-ms parts, so part duration alone cannot establish end-to-end latency.

Short local runs measured WebRTC around **0.12 seconds p95** and plain HLS around **3.2–3.4 seconds p95**. Part decoding measured **4.76–5.26 seconds p95**; full-segment playback through the LL-HLS reference measured roughly **7.1–12.9 seconds p95**. These are 40-frame capture-to-decode samples, not the sustained capture-to-display acceptance test. Even the fastest part result leaves little margin for CDN/browser delay. The receipt deliberately records `latency_acceptance: false`. Investigate packager/input buffering and qualify the actual browser/CDN path before adopting this worker or claiming the 3–5-second target.

The local SRS image is **7.0.157**, while the inspected live server runs **7.0.136**. Loopback-only ICE candidates are explicitly enabled in the test receiver; this does not prove public UDP/NAT connectivity. OBS UI compatibility, HLS audio decode, browser playback/fallback, Bunny token/cache/query behavior, real bitrate/region coverage, sustained latency and load capacity remain untested. No current publisher, legacy source/configuration, account, production service or database was changed by the proof.

Bunny's official documentation confirms directory-scoped HMAC-SHA256 tokens, inherited path-based authentication for relative media URLs, and `token_ignore_params=true` for queries added by a player. This establishes a documented mechanism, not the live pull-zone configuration. Actual `_HLS_msn`/`_HLS_part` forwarding, unbuffered blocking responses, cache policy, expiry renewal and origin isolation still need a separate staged check. [Bunny advanced token authentication](https://bunny.net/docs/cdn/security/token-authentication/advanced).

### Integrated Rust/SRS ingest proof — October 3

[`apps/api/crates/sver/tests/streams/real_media.rs`](../apps/api/crates/sver/tests/streams/real_media.rs) connects the actual Rust router and isolated Postgres schema to a disposable SRS 7.0.157 instance through an authenticated hook proxy. Creator requests exercise the router in process; SRS callbacks arrive over HTTP. FFmpeg sends synthetic H.264/AAC. The [receipt](stream-ingest-local.json) records real publish rejection, LIVE health, competing-publisher rejection, HLS audio/video decoding, reconnect retaining the broadcast ID/start time, rotation disconnecting and rejecting the old key, and Stop confirming disconnection and refusing auto-reconnect.

This test exposed a real control-path bug: SRS returns 302 for the slashless stream collection URL. The shared HTTP client intentionally refuses redirects, so polling had failed and valid publishers timed out. Inventory now requests `/api/v1/streams/` directly, and the controlled adapter reproduces the redirect. SRS can briefly retain its exclusive publishing token after the old publisher disappears from inventory; the real encoder test retries within the existing 60-second grace, as OBS does, rather than assuming immediate release.

Run explicitly with the local development environment loaded, from `apps/api`:

```powershell
cargo test --test streams real_media::real_srs_ingest -- --ignored --nocapture
```

Prerequisites: local Docker Desktop with `host.docker.internal` reaching host loopback, FFmpeg on PATH, and the already-installed SRS digest in the test plus `nginx:1.28-alpine`. It refuses remote Docker contexts and non-local databases, uses random loopback TCP ports, synthetic accounts and temporary configuration outside the workspace, and cleans its labeled containers/network, files and schema. It is ignored in the ordinary suite/CI because those media prerequisites are separate. No production endpoint, provider or mail service is used. This proof measures no latency and does not qualify OBS UI, WebRTC through the rebuilt player, browsers, CDN delivery, capacity or the live SRS version. The earlier independent WebRTC/LL-HLS protocol receipt remains separate.

## Module 2 integration

Use user IDs as channel ownership keys; never couple ownership to a mutable username. Use the shared canonical-name resolver and the existing hidden-channel rule for unknown, internal, deleted, held or restricted accounts.

Reuse `profiles`, `follows`, `user_blocks`, `war_council`, `staff_roles`, `reports`, `strikes`, `appeals`, `interim_restrictions` and `moderation_actions`. Do not create parallel copies of profile state or a second admin role system. Stream storage uses additive migration `0005_streams.sql`, after Module 2's `0004_profiles.sql`.

- The live player replaces the channel's offline banner in the existing slot. `/{username}/live` becomes a focused player/chat layout; `/watch/{username}` redirects there using the same canonical-name and rename-hold rules.
- `/following` puts live channels first, then retains its existing ordering. User cards and War Council tiles gain actual live indicators. War Council membership may highlight messages visually and never grants moderation authority.
- Pause the profile song while the live player plays; do not start two audio sources. Viewer-selected neutral/faction theme tokens remain shared; faction badges wait for Module 4.
- A Module 2 channel restriction also prevents broadcasting and chat participation under the proposed policy below. Its original rights to account standing and appeals remain intact.
- Feature integration follows the actual Module 2 schema/API as it lands. A prototype may use isolated fixtures, but must not claim those fixtures complete the dependency.

## Stream identity and credentials

**Implemented locally:** a random public media identifier distinct from a 256-bit publishing secret. A playback manifest, segment URL, WHEP exchange or public API response must never reveal that secret. The legacy provider used its stream key as a playback ID; that coupling is not ported.

The implemented OBS contract is a server URL ending in `/rebuild` plus a key field `<public_id>?key=<secret>`. Separate parameter forwarding works in the isolated FFmpeg/SRS proof; OBS UI acceptance remains open. An identifier without the secret fails publish authorization. Disable raw request/query logging on ingress/hooks, redact OBS diagnostics, and never store publisher-supplied paths as trusted URLs.

Store a digest for verification and an encrypted secret for repeat reveal, reusing Login's cryptography with distinct purpose, owner and generation binding. Metadata reads return only creation/revocation dates. Reveal/create/rotate use POST, exact-Origin validation, no-store responses, verified email, an eligible channel, MFA enrollment, recent primary authentication and a fresh authenticator/recovery proof. Reuse Login's `sensitive` and `authorize_streaming`; these checks are server-side.

**User-approved credential rules, October 3:** repeat reveal after recent password/OAuth confirmation and fresh authenticator/recovery proof; revoke on owner Stop, password reset, MFA disable and loss of streaming eligibility. These are implemented locally. Remaining platform-ban features are still proposed below.

- One credential row per owner; rotation changes its generation atomically. No key is created at account signup.
- Rotation commits revocation and a durable publisher-stop task together. Report a pending disconnect honestly if the SRS control call fails; retry it through the worker. Do not silently return a successful stop while the old publisher continues.
- MFA disable, loss of streaming eligibility, deletion, channel restriction or platform ban revoke the key and request immediate stop without the reconnect grace. Re-enrollment/restoration does not resurrect a revoked key.
- Password reset also revokes the publishing credential. Normal logout or an unrelated browser-session revoke does not interrupt OBS.
- Staff cannot reveal another user's key. Stream control is separate from account credential access.
- Rebuild credentials are newly issued. Legacy keys and configurations remain untouched, including sver-plays; there is no silent import, rotation or switch of its ingest.

## Ingest authorization and broadcast state

SRS callbacks are authenticated server-to-server, restricted to the expected media host, and matched against an explicit rebuild vhost/app. A browser Origin exception is limited to these authenticated callback routes. Do not expose the SRS administrative API through the public web proxy. Hook authentication failures and backend/database failures reject publishing.

Port legacy lifecycle locking and stale-callback protection to a Postgres transaction. Validate account eligibility on every publish attempt, including a repeated callback; cached success must not bypass a new revocation. Persist the publisher client ID plus a media-server instance identity so IDs reused after restart cannot match old callbacks.

| State | Entry and transition |
| --- | --- |
| OFFLINE | No open broadcast. An authorized publisher creates STARTING under the channel lock. |
| STARTING | Ingest accepted but media not yet confirmed. **Proposed:** 15-second startup deadline, then end with a diagnostic if no playable media arrives. |
| LIVE | Fresh media confirmed by server observation. Duplicate publish events from the same current publisher are idempotent. |
| RECONNECTING | Current publisher disconnected; persist one deadline at disconnect time + 60 seconds. A new authorized publisher before the deadline resumes the same broadcast ID and start time. |
| ENDED | Deadline elapsed, explicit stop, credential revocation or moderation. Never resurrect this row; a later allowed publish starts a new broadcast. |

One partial unique constraint permits only one STARTING/LIVE/RECONNECTING broadcast per owner. A different publisher is rejected while the current publisher is active. A stale unpublish for a previous publisher cannot end its replacement. Repeated disconnect callbacks do not extend the deadline. At exactly the deadline, the old broadcast has ended; serialize reconnect and expiry under the same lock.

Persist deadlines and recover them after API restart. SRS polling reconciles missing callbacks; a timer in one API process is not authoritative. Broadcast identity survives a reconnect, while media connection identity changes. Old cached segments must never become the new connection's live output; use non-reused segment identities and test this across restart/rotation.

Studio's Stop action closes the broadcast and revokes its key so OBS cannot instantly auto-reconnect against the owner's intent. It shows that consequence on the action and offers a new key after step-up. Media disconnection stays pending until inventory confirms the publisher is absent; a successful control acknowledgement alone is insufficient.

## Metadata, categories and OBS health

- Title: trimmed plain text, 1–140 Unicode characters; reject control characters and blank content. Escape at rendering. **Proposed:** default to "{username}'s stream" until edited.
- Category: required active catalog ID. Reuse the legacy category/genre vocabulary where compatible with the platform's faction genre map; no faction ownership or weighting yet. **Proposed:** begin with a small versioned seed catalog and staff management, without an external game-catalog dependency.
- Owner edits use a monotonic `revision`, returning 409 for a stale edit. A live title/category edit does not restart the broadcast or change its start time. Studio preserves unsaved edits and their revision during polling.
- Open watch pages show a saved title, category, language, or Mature or Paid promotion label within about 2 seconds: after the save commits, the API sends `{"type":"stream_info"}` to the channel's chat room, and each player re-reads `/live` after a random delay of up to 2 seconds so a large audience doesn't reload at once (2026-12-19). The player's 15-second `/live` poll still catches staff changes (category merges, Mature locks), which don't send it.
- **Proposed OBS baseline:** H.264/AAC, up to 1080p60, B-frames off, one-second keyframe interval; start testing at 6 Mbps video and 160 Kbps audio. A proposed 8 Mbps warning threshold is provisional until the media test establishes a safe cap. Never claim adaptive quality without actual additional encodes. The one additional encode is the 480p option below, a viewer's choice rather than automatic switching.
- Studio polls health about every five seconds. Derive bitrate and codec data from SRS and use a bounded media probe for keyframe/B-frame measurements if SRS lacks them. Display "Not measured" when data is missing. Never turn a missing measurement into a green pass.
- Report input disconnect, unsupported codec, excessive bitrate, bad keyframe interval and B-frames separately. These warnings are explanatory; load protection may reject an unsupported ingest, but must not silently transcode video.
- Implemented October 4 (`probe.rs`): every 30 seconds per LIVE broadcast, the API reads the stream's own HLS playlist and newest segment (bounded at 64 KB and 16 MB). The keyframe interval is the median segment length, because SRS cuts segments only at keyframes once a second has passed, so intervals under a second read as "1 second or less". B-frames are present when a video PES timestamp's DTS differs from its PTS. Studio warns above 2 seconds and whenever B-frames are on. The 5-second health update keeps these measured fields; a drop clears them, except the B-frames finding and the captions flag, which players act on; and a missing measurement still shows "Not measured". The parser is unit-tested on synthetic TS and was checked against real libx264 output (B-frames off → off, `-bf 2` → on). It has not yet been confirmed against SRS output from a real OBS stream.

- October 6: Studio warns in OBS connection when the saved title or category is missing (publishing is refused until both are saved, and OBS shows only a generic connection failure). Help has step-by-step OBS setup and troubleshooting (`/help#obs-setup`, `#obs-troubleshooting`). `GET /api/channels/{username}/overlay` is a public, cookie-free feed for creators' local OBS browser sources (live state, title, category, viewer and follower counts, all already public), served with `Access-Control-Allow-Origin: *`. The rebuild media server's HLS window is 12 seconds, so HLS viewers have a buffer instead of skipping ahead.

## Player and viewer accounting (phase 3) — October 3

- `GET /api/channels/{username}/live` is public: `{"live":false}` unless the broadcast is LIVE or RECONNECTING (STARTING is not public, except a broadcast that was live and is resuming, reported as RECONNECTING). It returns title, category, start time, viewer count, `is_owner` and playback URLs built from the optional `STREAM_WHEP_URL` and `STREAM_HLS_URL`. No publish secret appears in it. Preferred transport is WebRTC when offered, until the broadcast is moved to the CDN by the automatic switch below; then no WebRTC URL is offered. A broadcast whose probe found B-frames prefers HLS (WebRTC is still offered as a fallback): SRS drops B-frames on the WebRTC path, so direct viewers got a fraction of the frames (UrLocalGuru, 1080p60 with B-frames on, December 21, 2026). The finding (`health.b_frames_seen`) lasts through the five-second worker's rebuild of `health` and through a drop, so viewers don't switch paths each time (December 23, 2026). Changing B-frames in OBS means restarting the stream, so the first measurement after a reconnect that finds none clears it and viewers return to WebRTC. A failed measurement decides nothing, but the one after it may clear the finding too, also in the middle of a connection: if that one segment happens to have no reordered frames, viewers are on WebRTC until the next probe, about 30 seconds. Only segments cut since the current connection started are measured (their names carry the time), because the playlist can still end in the dropped connection's.
- `POST /api/channels/{username}/live/beat` is the playback lease. The player sends it every ten seconds only while media time advances. Signed-in viewers are keyed by account, guests by a digest of a random first-party browser ID (16–64 characters), never by IP. The owner never counts. A lease counts for 30 seconds after its last beat and is swept by the existing expiry job (`playback_leases`, migration `0006`). Rate limits: 240 beats per IP and 12 per viewer per minute.
- `LivePlayer` replaces the offline banner in the channel player slot and fills `/{username}/live`; `/watch/{name}` now redirects to the live view. It tries WebRTC (WHEP) with an eight-second startup timeout, then HLS (native, or hls.js where Media Source is needed), shows loading/reconnecting/blocked-autoplay/failed states with Retry, retries a dropped transport every three seconds (see "When the streamer drops" below), and uses native controls for keyboard, volume and captions (full screen is theater on a wide watch page: DESIGN.md, Watch page). One video element is reused, so mute/volume survive a transport switch. Since December 12, 2026 the startup timeout also covers a `play()` still waiting for its first frame (`lib/playback-start.ts`): before, a viewer whose network blocks WebRTC's UDP stayed on Loading for good, because the browser can leave such a connection waiting without marking it failed (seen in a cloud browser on sver.tv: still loading after two minutes, while `?transport=hls` played at once).
- Channel-ban playback denial for signed-in users (decision 1) needs the channel-ban table and lands with phase 4.
- **When the streamer drops (December 23, 2026, at Joe's direction).** A viewer who was watching never has to press anything after a drop inside the 60-second window: the player shows "Reconnecting…" and returns to the picture by itself, or shows the channel offline once the broadcast ends. On the website, a viewer who had paused stays paused and silent, and Play brings them to live. That holds for every restart of the broadcast they paused, not only a drop: 480p being withdrawn or offered again, the server preferring another transport, and their own choice of quality or captions (`held` in `lib/playback-start.ts`). A new broadcast plays, and so do Retry and Back to live.
  - *Gate.* A resumed broadcast is STARTING again until the worker confirms its media, about 5 to 10 seconds. `streams::authorize_playback` serves it meanwhile if it was confirmed live before (`confirmed_live_at`) and its startup deadline hasn't passed, matching the RECONNECTING that `/live` reports. A first start is still refused. The one rule covers playlists, segments, WHEP and the 480p rendition.
  - *Website.* hls.js never retries a refused or missing playlist, and SRS removes the playlist 30 seconds after the publisher leaves (`hls_dispose`), so `LivePlayer` starts again every 2 to 4 seconds (a random wait, because everyone watching lost the picture at once): while `/live` says RECONNECTING, and for up to 90 seconds after the picture was lost (`dropSince` in `lib/playback-start.ts`: the 60-second window, the 15-second startup deadline and confirmation). Then Retry appears; if the server later says RECONNECTING, it starts trying again. While the streamer is away only one transport is tried (`transports`), because the other would only play the last seconds over: the preferred one, or HLS for a viewer it last played for, whose network may block WebRTC. A hidden tab keeps asking `/live` every 15 seconds while it is trying again, so it stops when the broadcast ends; if `/live` can't be reached, its last answer no longer counts and the 90 seconds apply.
  - *Frozen picture.* A WebRTC connection can stay open with nothing arriving, and its clock (`currentTime`) runs on. While playing, `LivePlayer` looks every 3 seconds at what the connection delivered: decoded pictures, or bytes where pictures may rightly stop (a hidden tab, a paused video, a sound-only stream). After 5 seconds of nothing it asks `/live`, keeps asking while the streamer is away, and then starts again. Over HLS the clock is honest, and it starts again only after a known drop, because hls.js rides out a slow connection by itself. The rules are `arriving` and `stuck` in `lib/playback-start.ts`.
  - *Phone app.* The same rule. While the server says RECONNECTING it asks `/live` every 2 to 4 seconds instead of starting the player, because the old playlist would only play its last seconds again.
  - Trying again sends no heartbeat, so it never adds a viewer. On the website a heartbeat goes out only when media arrived since the last one (the same look as above), so a frozen picture stops counting too. A lease is still keyed by account or browser. Heartbeats sent while the broadcast resumes (STARTING) aren't recorded, so a returning viewer can be missing from the count for a few seconds, until their first heartbeat after it is confirmed live.
  - Not handled: a phone viewer who paused from the lock screen starts playing again after a drop. The app has no play button of its own to offer instead.
  - The media server's playlist after a real drop has not been checked with this change; the website was checked in Chrome against a stand-in that removes and refuses playlists the same way, and over WebRTC against a loopback connection that goes silent or closes. The phone app's recovery has not been run on a device.
- Covered by `tests/streams/playback.rs`: unknown channel, offline/STARTING/LIVE/RECONNECTING/ENDED visibility, URL shape, no secret, guest dedupe and renewal, invalid browser IDs, wrong broadcast, owner exclusion, expiry. Not yet verified in a real browser against SRS (WebRTC/HLS start, fallback timing, autoplay) or with CDN delivery; Following/user-card live badges are not added yet.

## Staff username resets (phase 4c, part 3) — October 4

- `POST /api/admin/users/{username}/username-reset` (staff: admin role, MFA, recent sign-in) with a required reason that the user sees. Staff, internal and deleted accounts can't be reset.
- Under the account lifecycle lock, the account gets a neutral, unused, unreserved, unheld name: `user` + 8 digits. Its identity, follows, content and sessions are unchanged.
- The impersonating name is held for 90 days **without a redirect**: it neither leads to the account nor can be claimed by anyone, including the account itself. Any older rename redirects the account still had are turned off too.
- Migration `0016`: `username_history` accepts `staff_reset` and gains a `note` holding the reason. A reset doesn't count toward the user's 60-day rename limit, so they can pick a new name right away. Audited as `username_reset`; the standing email is queued.
- A reset isn't separately appealable: staff attach a strike when the impersonation warrants one, and the user appeals that.
- Web: "Reset username" on the admin user page (moves to the new name afterwards) and "Username resets" on Settings → Standing.
- Covered by `tests/streams/resets.rs`.

## Account bans (phase 4c, part 2) — October 3

- Migration `0013`: `account_bans` (reason, message to the user, private staff note, issuer, optional end, optional related strike, `ACTIVE`/`LIFTED`/`OVERTURNED`). `appeals` now targets a strike *or* a ban (exactly one, enforced by a constraint), so ban appeals reuse the same table, limits and review separation.
- Staff (admin role, MFA, recent sign-in) ban from the admin user page: indefinite, or 1 hour to 365 days. Staff, internal accounts and yourself can't be banned, and an account has at most one ban in force. Issuing a ban in one transaction: restricts the account through `safety::recompute` (channel hidden, public actions refused, stream key revoked, broadcast stopped), ends every session through `auth::invalidate`, writes the audit row and queues the standing email.
- A banned account can still sign in, but the router (`bans::blocked_write`) refuses every write except `/api/auth/*` (security, logout, deletion), standing, strike and ban appeals, and cancelling the account's own channel subscriptions and supporter membership (December 23, 2026). The check is on the account, so password reset or another provider can't get around it, and it fails closed on a database error. Reads stay available.
- A timed ban ends by database time with no cleanup job. Old sessions and stream keys are never restored.
- An indefinite ban also stops the card subscriptions from and to the account ([SUPPORT.md](SUPPORT.md), "Subscriptions"; December 23, 2026); lifting it doesn't turn them back on.
- One appeal per ban within 14 days, 1–1000 characters. The issuer can't decide it while another MFA admin exists. Overturning ends the ban and recomputes the restriction. Staff can also lift a ban with a required note. An overturned strike flags any ban that references it for re-review (`review_requested_at`); it never cancels the ban.
- Web: "Account bans" with the appeal form on Settings → Standing, "Ban account" on the admin user page, and an Admin → Bans queue (appeals waiting, bans in force with re-review flags first, Lift).
- Covered by `tests/streams/bans.rs`.

## Stream and chat reports (phase 4c, part 1) — October 3

- Migration `0010` adds `chat_message` and `live_stream` to the Module 2 report targets. Reports, the admin queue, strikes and appeals are reused unchanged. Channel moderator actions never create platform strikes; staff decide that from the queue.
- A chat report is accepted only for a visible message. Its snapshot keeps the body, channel and send time, so the report outlives the seven-day chat expiry. Staff "remove content" tombstones the message and broadcasts the delete to open chats. It is not restored on appeal.
- A live-stream report targets the broadcast ID and is accepted only while the stream is LIVE or RECONNECTING. The snapshot records title, category, broadcast ID, start time and report time; no video is recorded as evidence. Staff "remove content" stops the stream through `streams::revoke`: the key is revoked, the broadcast ends with reason `revoked`, and a durable disconnect is queued for the worker. Video already delivered cannot be recalled, and a stop is never undone.
- Web: Report on other people's chat messages and "Report stream" on the live view, for signed-in viewers only. New labels on the admin queue filter and the reporter's history page.
- Covered by `tests/streams/reports.rs`. Account bans and staff username resets are below.

## Channel moderation (phase 4b) — October 3

- Migration `0008`: `channel_moderators`, `channel_restrictions` (timeout with an end, ban until lifted; a new timeout replaces the old end and never clears a ban), `chat_settings` (slow mode off or 3–120 s, link blocking, up to 200 banned phrases of 1–64 characters) and `channel_moderation_log`.
- `moderation.rs` implements the approved matrix. Roles are rechecked on every request: owner; appointed moderators who are still verified and eligible; staff with the admin role and MFA. Appointing needs the owner with a sign-in in the last five minutes; removal is the owner (same step-up) or staff. Nobody restricts the owner, themselves, a current moderator or staff (the owner removes a moderator first). Moderators cannot delete the owner's, other moderators' or staff messages.
- **Act first, review later (Joe, October 12, 2026; migration 0102).** A timeout or ban takes effect at once. Given without a reason, it is logged as "No reason given yet" and waits in Studio → Chat → Waiting for review until the moderator who gave it (or the owner or staff) keeps it with a reason or undoes it. When the stream ends, each moderator with waiting items gets one `mod_review` notification linking to `/studio/chat?channel=<name>`. An unreviewed ban stays in place and is flagged to the owner. Every timeout and ban saves evidence for the team: the channel's chat from the 10 minutes before (up to 30 messages, deleted ones marked; while the channel is in a co-stream, the shared chat too) and, when the stream is recording, a private clip of its last minute (`request_key` `evidence:<log id>`, kept 90 days, out of the library and every public list; nobody on the channel can delete it sooner). The chat evidence is dropped after 90 days as well, and an erased account's lines leave it at once. After the evidence is saved, the person's lines from those 10 minutes are removed from the channel's chat and its shared co-stream chat (chat, pop-outs, docks, the overlay and MAGNet all drop them); AutoMod timeouts do the same. Undo lifts only the restriction that entry gave: if someone has since given a newer timeout or ban of the same kind, that one stays (`lifted: false`). App tokens act for the owner or an appointed moderator only; staff moderate other channels from their own signed-in session. A shared co-stream chat's timeouts, bans, lifts and deletions follow the same rules (November 20, 2026): each is logged with `detail.squad` in every member channel's log, a timeout or ban saves evidence and clears the person's lines from the shared chat, and reviewing it in any member's Studio reviews it for all (undo lifts the shared-chat restriction). A shared-chat timeout ends on its own and stays in the shared chat; a shared-chat **ban** is also a channel ban, through the channel ban path (logged, evidence, recent lines cleared, no signed-in watching), in every member channel the person who gave it owns or moderates (staff: the host's channel only), and it lasts after the co-stream. Partner channels they don't moderate get only the shared-chat restriction. A channel that had already banned the person keeps that ban as its own. The ban's log row in each channel it added a channel ban to carries `detail.channel_ban`, and that channel ban starts at the log row's time, so lifting the shared ban from the shared chat lifts every channel ban it added, including in channels that have left the co-stream since (the lift is logged there too), and never a ban the channel gave before or since. Undoing one ban on review, while the channel is still in the co-stream, lifts the channel bans that ban added and no other shared ban's. Once a channel has left or the co-stream has ended, undoing that row on review lifts only that channel's own ban; the channel can also lift it like any ban. `GET /api/squads/{id}/chat/moderation` lists the channels a ban would cover (`bans`), and the chat's ban confirm names them; Studio's review list marks shared-chat items and says when one also banned the person from the channel. In shared chat staff delete any line, a member streamer any line but another member streamer's, and a moderator nothing protected in any member channel.
- Timeouts and bans keep a reason once reviewed; deleting a message, pinning, changing rules and lifting need none (Joe, October 12, 2026; logged as "Message deleted" unless one is given). Actions commit with their audit row. Deletes are idempotent tombstones broadcast as `{"type":"delete"}` and logged once. Timeouts are 60 s to 14 days and return a retry time on send.
- Sending applies, in order: ban/timeout, banned phrases (case-folded, whitespace-normalized literal match, no exemption), links (plain-text URL/domain detection; owner, moderators and staff exempt), slow mode (same exemptions, with retry time).
- Decision 1: a channel ban also refuses signed-in playback (`banned: true`, no URLs, heartbeats not counted). Logged-out viewing is unaffected.
- Web: moderator Delete/Timeout/Ban actions in the chat panel, plus inline quick tools (one-click delete, one-click 10-minute timeout, ban after one confirm, no reason asked: they wait for review, in shared co-stream chat too) and the owner's /mod, /unmod and Mod button, Studio → Chat for rules, moderators, active restrictions and the log, and the player's banned and no-playback states.
- Covered by `tests/streams/moderation.rs` and a unit test for link and phrase matching.
- Studio → Chat → Timeouts and bans also times out or bans by username, for someone who never chatted or whose messages scrolled away. Owners and moderators both see it; without a reason it waits for review like any other.

## Chat core (phase 4a) — October 3

- `chat_messages` (migration `0007`): client-generated UUID for idempotent retries, a server `seq` for ordering, bodies 1–500 characters, swept seven days after posting by the existing expiry job.
- `GET /api/channels/{username}/chat` returns the latest 100 visible messages (since migration 0231, from where the chat begins: "Fresh chat each stream"); `POST` sends; `/api/chat/ws?channel={username}` is the same-origin socket (Origin checked at handshake, session cookie only, 8 KiB frames, 30 connects per address per minute, 100 open sockets per address, 10,000 sockets per instance, 10 frames a second; an IPv6 /64 counts as one address). The server pings every 30 seconds and closes a socket that has been silent for 75. Sockets share one emote-catalog refresh per channel every 5 seconds. The socket subscribes before loading its snapshot, then forwards only newer `seq`s. A lagging reader is closed with code 4000 ("resync") and the client reconnects and reloads. Code 4003 is final: the chat became age-restricted for the viewer, or a shared co-stream chat ended or barred them; clients don't reconnect, read once to show why and check the room again. A channel's own socket sends `{"type":"room","squad"}` when the channel merges into a live co-stream or leaves one (read once per channel every 5 seconds), so open chats switch rooms without polling; snapshots carry the server's `now`, which the OBS overlay uses to fade backlog lines by their real age.
- One `send` path for HTTP and socket: session rechecked on every send; verified, eligible (not restricted, deleted or internal) senders only; NFC-normalized, trimmed plain text, at most four line breaks, no control, bidi-override or zero-width characters (as profile text, joiners that Persian, Hindi and similar spelling needs aside) and no character stacked with more than 8 marks; a block with the channel owner in either direction refuses the send; 2 per second and 20 per ten seconds per account. A retried ID returns the stored message; another author reusing an ID gets 409.
- Blocks between chatters hide each other in their own view (history and live), not for everyone. The channel's owner, moderators and staff (in shared chat: any member channel's; on MAGNet: the featured channels') still see people who block them, and hide only the people they block themselves; an appointment or removal applies to open sockets within seconds. Lines carry live `protected` (owner, moderator or staff now) and `moderator` flags beside the `role` they were sent with. A refused send says when to try again: `retry` (seconds) on the error JSON and on the socket's `error` frame.
- Fanout is one in-process `tokio::broadcast` hub: one API instance only, as specified. The web `Chat` panel sits beside the player on `/{username}/live`; if the socket cannot connect (for example through the Next development rewrite), it polls every four seconds and sends over HTTPS. Staging Nginx gets an upgraded `location = /api/chat/ws`.
- Covered by `tests/streams/chat.rs`, including a real WebSocket over TCP (dev-only `tokio-tungstenite`): origin refusal, snapshot, fanout, socket sends/acks, block filtering, malformed commands. Not yet: moderation (4b), reports/bans (4c), a real-browser run.

## Local backend and Studio implementation — October 3

`apps/api/crates/sver/src/streams.rs` and migration `0005_streams.sql` implement settings, the seeded category catalog, encrypted credentials, broadcasts, retired-publisher records and durable disconnect jobs. Account locks serialize publishing, key changes, expiry and revocation. Each callback binds the public ID and credential generation to SRS's server ID, process/boot service ID and client ID. The exact direct peer and `x-srs-secret` authenticate only the two hook routes; forwarded browser IP headers cannot satisfy that check. Publishing also checks the current private SRS version response, failing closed on an unavailable or different boot.

The five-second worker confirms H.264/AAC and increasing input bytes before marking LIVE, reconciles lost disconnect callbacks, recovers persisted startup/reconnect deadlines, and retries verified publisher disconnects. A late accepted publisher after Stop is detected from its retired identity and queued again. Deleting an account preserves its outstanding disconnect job. Polling failure means unknown media health, not an invented successful stop. Inventory is bounded to fewer than 1,000 streams; pagination and host capacity require qualification before that scale.

`/studio/stream` supplies title/category editing, key create/reveal/rotation, Stop and input health. Primary confirmation reuses password or linked-provider reauthentication; each key operation also requires a fresh MFA/recovery proof. Revealed keys stay only in component memory, hide after 60 seconds or when the tab is hidden, and late responses cannot redisplay a hidden key. Polling preserves unsaved form edits, stale writes return 409, and a stale media observation is labeled unconfirmed. Codec, dimensions and bitrate come from SRS; keyframe/B-frame measurements are explicitly unavailable until a real probe is added. OBS limits and catalog choices remain provisional engineering defaults.

`apps/api/crates/sver/tests/streams.rs` exercises the Rust API against isolated real Postgres and a controlled SRS HTTP adapter. Coverage includes step-up/proof replay, encrypted key binding, CSRF and forged callbacks, competing publishers, out-of-order events, reconnect boundaries, API/SRS restart, stale snapshots, stop/rotation races, failed or merely acknowledged disconnects, and revocation through restrictions, MFA disable, password reset and account erasure. `scripts/check-stream-studio.cjs` checks the component's edits, key lifecycle and pending/stale states. These checks are separate from the controlled-hook real-media harness; neither alone proves integrated Rust/SRS/OBS behavior or browser acceptance. Configuration and validation commands are in the private `OPERATIONS.md` ("Module 3 stream backend and studio").

## Playback and capacity

**Real-OBS measurement (October 7, 2026).** Joe streamed a stopwatch from OBS. Direct WebRTC read about 1.5 s behind the stopwatch on Joe's own screen (one reading; the absolute figure still needs a side-by-side screenshot per path). The CDN path (HLS through cdn.sver.tv) ran 3.41 s behind WebRTC in one session (three samples within 20 ms) and about 3.5 s in a second (frame-timed WebRTC ticks against bracketed CDN ticks), so about 5 s end to end, at the limit. The player then moved to hls.js in every browser that supports Media Source and holds about 2 s behind the live edge (`liveSyncDuration` 2, catch-up up to 1.1× speed, jump back past 6 s); re-measure after it.

Use native `RTCPeerConnection` for SRS WHEP, native HLS where supported, and an established HLS browser library where Media Source playback needs one. Reuse the legacy transport fallback behavior, not its multi-provider orchestration layers. Version/pinning decisions follow the media test.

The player has explicit loading, playing, reconnecting, offline and failed states. Preserve mute/volume across a transport switch, stop the retired transport, and show an actionable retry on total failure. Handle autoplay rejection with a play/unmute control. Keyboard operation, captions-track support when tracks exist, fullscreen, mobile layout and reduced motion are acceptance items; no fabricated caption feed is supplied.

**Proposed transport policy:**

1. The server supplies allowed transports and a preferred mode. Direct WebRTC admission is bounded by both a per-broadcast limit and a global server budget, measured with multiple simultaneous broadcasts. A client cannot bypass the budget by choosing WHEP itself.
2. Attempt the preferred transport. On WebRTC connection failure or an eight-second startup timeout, move to the tested CDN/fallback path rather than reconnecting forever.
3. Evaluate audience/capacity about every ten seconds. Exceeding the measured upper boundary for 30 seconds moves viewers to CDN. A lower boundary at 70% of that value for 120 seconds permits a return; no more than one policy switch per viewer per minute. Emergency capacity protection may act sooner.
4. Do not enable automatic scale switching until both delivery paths and switch behavior pass the media test. Test mode can force a path without setting a guessed production viewer threshold.

**Built October 8, 2026 (migration 0053, `playback::decide`/`tick`).** Both paths passed the latency test and the short load test measured the per-broadcast WebRTC limit, so the switch is built: every 5 seconds each live broadcast's audience (unexpired playback leases at any level that passed the security check, Turnstile or a verified account, since excluded viewers still use bandwidth; unchecked guest leases don't count, so a script can't force the switch) is checked against `STREAM_WEBRTC_PER_BROADCAST` and, when set, `STREAM_WEBRTC_GLOBAL` (private environment; unset means no switching). Over for 30 seconds moves the broadcast to the CDN; at or under 70% for 120 seconds moves it back. Under the global budget, smaller audiences keep WebRTC first, so the biggest streams move. In CDN mode `/live` offers no WHEP URL, and open players move at their next 15-second poll, keeping their lease, which also keeps each viewer to well under one switch a minute. A client that keeps an old WHEP URL is refused: nginx's playback auth subrequest goes to `streams.rs`, which refuses a WHEP request when the broadcast's delivery isn't WebRTC. The global budget was set the same day from the host's guaranteed bandwidth, then lowered on October 16 to fit the measured single-process ceiling ([receipt](webrtc-capacity.json)). Both values are in private config.

### 480p option

*Joe's decision, December 12, 2026: viewers on slow connections get a 480p choice, which ends "transmux only" for live streams. Built the same day (`low_quality.rs`), not yet deployed or load tested.*

- **What viewers see.** While a channel offers it, the player's Settings menu on the website has "Play at 480p", remembered per browser; the phone app has a "Play at 480p" button under the player, for that visit. The choice switches the player to the rendition on the same delivery path (WebRTC or the CDN). The source stays the default.
- **When a channel offers it.** The API runs one FFmpeg per broadcast that is live above 540p (the source height the media server reports), had a viewer in the last two minutes, and isn't the S.V.E.R Plays channel. It pulls the stream from the local media server, re-encodes the picture to 480 lines (H.264 main, at most 30 fps, about 1.2 Mbps, a keyframe every second, no B-frames), copies the audio, and publishes the result back as `{public_id}_480`. `/live` offers the rendition (`playback.low`) eight seconds after the encode starts, and drops it within one 15-second poll after the encode stops.
- **Limits.** `LOW_QUALITY_SOURCE` (the local RTMP app) turns it on; unset means off. `LOW_QUALITY_MAX` (default 2) caps encodes at once, because each takes about one CPU core; set it from a CPU test on the media server. Broadcasts are served oldest first and a running encode keeps its place, so audience size and money never decide who gets one. The "480p option" emergency switch stops every encode within a pass. An encode that fails backs off up to a minute.
- **How the media server treats it.** The publish hook accepts a rendition only with a key the API makes fresh at each start and only while its encode runs; it never starts, ends or records a broadcast. The playback gate serves a rendition's playlist, segments and WHEP under its broadcast's rules, so a stopped or banned stream stops its rendition too. The segment hook skips renditions, so recordings and clips keep the source.
- **Not checked yet.** CPU use per encode on the production host, whether closed captions survive the re-encode (the website player still turns captions on from the broadcast's probe), and real playback of the rendition over WebRTC and the CDN.

The accepted CDN objective remains 3–5 seconds, with the original done-when requiring under five seconds for the large-stream test. The existing HLS settings and an unset legacy LL-HLS endpoint do not demonstrate this. First measure the existing stack in an isolated deployment. If it misses the target, evaluate the smallest compatible low-latency packager/CDN configuration; changing the target, vendor or video-transcoding policy is a separate user decision.

Manifest responses must remain fresh at both origin and CDN; successful immutable segments can be cached. Verify actual query forwarding, cache keys, expiry/error caching, CORS, codecs and supported player behavior. A true LL-HLS claim requires observed partial segments and the necessary playlist/server-control behavior, not just short full segments or an fMP4 extension. Bunny settings and protocol compatibility still need direct validation; documentation lookup during triage did not establish them.

Restrict origin access so stopping a stream cannot be bypassed through an old origin URL. Issue playback access only for an eligible active broadcast. A moderation stop denies new playback immediately and terminates active media sessions; previously buffered bytes cannot be recalled. Measure and record the delivery cutoff, including any CDN token/cache lifetime, rather than promising instant disappearance of already delivered video.

## Viewer count

**Proposed:** create one short-lived playback lease per viewer/broadcast, issued by the backend after playback access is allowed. Authenticated viewers deduplicate by user ID across tabs/devices; anonymous viewers deduplicate by a first-party random browser ID across tabs. Do not merge unrelated people solely because they share an IP.

Count only a started player with progressing media and a heartbeat within 30 seconds. Send a heartbeat every ten seconds while playing; pause, ended media and prolonged stalled playback stop renewing it. A transport switch keeps the same lease. The creator's own preview, health probes and chat-only sockets are excluded. Return only aggregate counts publicly; no viewer identity list.

Correlate WebRTC leases with actual SRS sessions where possible. CDN playback heartbeats are client assertions, so corroborate with delivery telemetry when available and bound lease issuance/rates. This excludes obvious page/chat counts without claiming bot-proof unique humans; viewbot detection is specified in "Viewer integrity" below. Expired lease rows are cleaned by the existing worker.

## Chat protocol and persistence

**Proposed:** one same-origin WebSocket endpoint in the existing Rust API, with one channel subscription per connection. Ordinary HTTPS mutations and socket commands call the same validation/permission logic. Use the existing session cookie; never put an account token in a WebSocket URL.

- Validate Origin at handshake; derive user and roles on the server. Guests can read public chat; only verified eligible signed-in accounts can send. Recheck revocation/permissions on writes and close or downgrade stale sessions promptly. Unknown/deleted/restricted channels use the same hidden-channel outcome as profile reads.
- After subscribe, deliver a consistent latest-100 snapshot and then ordered changes with a server cursor, so join cannot miss messages between a history fetch and subscription. Reconnect deduplicates message IDs and reloads after a cursor gap. Message deletes and changed restrictions must also survive a reconnect.
- Message fields: ID, channel ID, author public identity, body, created time and presentation role. No email, IP, credential or internal moderation note is broadcast.
- Body: 1–500 Unicode characters after trimming, no HTML, no executable markup or non-text attachments. Standard emoji remain plain Unicode. **Proposed:** at most four line breaks, 8 KiB input frame cap, two sends per second plus 20 per ten seconds per account across sockets.
- A client-generated message ID makes retrying a successful send idempotent. Success is acknowledged only after persistence. Database failure means no accepted message. Rate/slow-mode reservation and insert must not race across multiple sockets.
- **Proposed:** chat remains available while a public channel is offline. Public history is always capped at the latest 100 visible messages; ordinary message bodies expire after seven days. A report retains its separate snapshot under Module 2's retention rule. No VOD chat replay or archive UI is added.
- Bound connection count, outbound buffers and send rates. Disconnect a lagging reader with a resumable error instead of retaining an unbounded queue. Deployment initially runs one API instance; multi-instance fanout must be established and tested before adding replicas. Do not introduce Redis only to duplicate Postgres state in this first implementation.

### Fresh chat each stream
Joe's direction, December 24, 2026 (migration 0231): each stream starts with an empty chat unless the streamer keeps past chat.

- **The setting:** Creator Studio → Chat → Rules, "Keep chat from past streams" (`chat_settings.keep_history`), off by default for every channel, existing ones included. Like the other chat rules, the owner, moderators and staff can change it, and the change is logged. It applies the next time a chat loads.
- **Where a chat begins:** when a broadcast is first confirmed live, it records the current chat sequence (`broadcasts.chat_seq`). A channel's own chat shows only messages after its latest stream's mark, still at most the latest 100 from the last seven days, linked platforms' lines and the bot's included. That covers the site, pop-out, OBS dock and overlay, the mobile app and the `history` call apps use.
- **Open chats** are cleared as the stream goes live, by a new `snapshot` frame. Every chat load carries `starts_after`, the sequence the chat begins after (0 when nothing is left out). When it rises, the website and the app also reset a reader who had scrolled up, so a page that was disconnected as the stream started clears when it returns. With past chat kept, open chats are left alone.
- **What doesn't clear it:** a dropped connection that returns within its 60 seconds (the same broadcast), or a start that never goes live. After the stream ends, its chat stays until the next stream begins. A drop longer than 60 seconds ends the broadcast, so coming back is a new stream with a fresh chat.
- **What stays:** the pinned message, until it's removed. Nothing is deleted early: hidden messages keep their seven-day expiry, and reports, moderation evidence, analytics and recordings' chat are unaffected. MAGNet's Hype rooms and a co-stream's shared chat keep their own history.
- Broadcasts from before the change have no mark, so a channel's chat is first cleared by its next stream.

## Channel moderation and blocking

**Proposed permissions:**

| Action | Owner | Appointed channel moderator | Platform admin |
| --- | --- | --- | --- |
| Delete a visible chat message | Yes | Yes | Yes, audited |
| Timeout/ban ordinary chatter | Yes | Yes | Yes, audited |
| Change slow mode, link block, banned words | Yes | Yes | Yes, audited |
| Appoint/remove channel moderators | Yes, step-up | No | Remove for safety, audited; owner manages appointments |
| Add/remove channel VIPs | Yes | Yes | Remove for safety, audited |
| Stop stream or restrict channel | Own stream | No | Yes, staff step-up |
| Reveal/rotate stream key | Own key, step-up | No | No access to another account's secret |
| Platform ban, strike, username reset | No | No | Yes, staff step-up |

A moderator cannot sanction the owner, themselves, another appointed moderator or platform staff. The owner can remove a moderator before sanctioning them. Staff-role changes remain operator-CLI only under Module 2; channel roles never grant `/admin` access. What platform staff do as staff in someone else's channel is logged twice: in that channel's log and in the staff audit log (`/admin/audit`), in the same transaction. That covers moderation, settings, the board, polls and predictions, clip reviews and channel-point redemptions; changing a counter or adding a recording marker isn't logged. Appointed moderators must have verified accounts in good standing; removal/restriction takes effect on the next action, not after a long permission cache expires.

- Timeout duration is an integer 60–1,209,600 seconds. A new timeout replaces the old end time and does not clear a ban. Expiry is checked against database time without waiting for a cleanup timer.
- Bans last until lifted. **Decided:** channel bans prevent chat and signed-in playback; this requires playback-access enforcement and still cannot prevent logged-out public viewing.
- Timeouts and bans require a reason of 1–500 characters; deletes don't. Writes and audit records commit together; broadcasts happen after commit. Retrying the same action is idempotent. Delete replaces visible content with a tombstone and does not send the deleted body to new joins.
- Slow mode exempts the owner, channel moderators and acting platform staff. The general abuse/send cap still applies. Display an accurate retry countdown.
- Link blocking examines normalized plain text for URLs/domains, including mixed case and common `www.`/scheme-less forms. Do not treat it as a complete obfuscation detector. Never fetch a link. Owners/moderators are exempt as required by the plan.
- **Proposed banned words:** up to 200 entries of 1–64 characters; Unicode case-folded literal phrase matching with whitespace normalization, no user regex. Reject matching sends before fanout and return a generic rules error. No role exemption for banned words unless the owner changes the list.
- Reuse Module 2's block relationship. A block with the channel owner prevents sending in that channel. Between ordinary chatters, hide each other's messages/history in their own view without muting them for everyone. Moderation reviewers can still inspect reported content under staff permissions. A user blocking a moderator does not defeat moderation.
- All moderation UI uses confirmation for destructive actions, clear duration/reason fields, and accessible focus restoration. Server authorization remains authoritative even when controls are hidden.
- **VIPs** (December 12, 2026; migration 0203): regulars the owner or a moderator picks out (`POST /api/channels/{name}/vips`, `DELETE /api/channels/{name}/vips/{username}`, or `/vip name` and `/unvip name` in chat), up to 100 per channel, each a verified account in good standing and not banned here. A VIP gets a VIP badge in chat and on the player card, and skips slow mode, the link block, subscribers-only chat, shield mode's followers-only gate and floors, the account-age limit and the loyalty rank gate. Banned words and AutoMod still apply, subscriber emotes stay for subscribers, and a VIP moderates nothing and isn't protected: moderators can time out or ban one. The sweep after a raid leaves VIPs out. Adds and removals go in the moderation log (`add_vip`, `remove_vip`).

### Hate-raid defenses
Added October 22, 2026, on top of verified followers (docs/PROFILES.md) and spike protection.
- **Follow alerts:** a follow alerts only once it counts (15 minutes of live watching), and a follower whose username contains one of the channel's banned words never reaches the overlay or the bot's greeting. The follow still counts. Usernames already refuse the site's abuse list at signup and rename.
- **Account age:** owners and moderators can require chatters' accounts to be at least 1, 7, 30 or 90 days old (`min_account_days`, 0 off). Channel roles are exempt.
- **Sweep, after a raid:** owners and moderators ban, in one action, every account younger than N days (1–90) that chatted or followed in the last M minutes (1–60), at most 500. Their follows of the channel and those messages are removed. It covers the channel's shared co-stream chat too, and those removals reach the shared room. The owner, moderators, staff, people already banned, and co-stream partners and their moderators are left out. Each ban gets its own log entry, sharing one evidence capture (chat and the last minute of stream), and is reviewed or lifted like any other. Studio asks for a reason, so a sweep doesn't fill the review queue.
- **Raids from followed channels only:** with this on, a raid is refused unless the owner follows the raiding channel. Hosting isn't limited.
- **Shield mode** (November 3, 2026; migration 0153): one switch that puts several protections up at once, built on spike protection's followers-only window (`chat_settings.followers_only_until`). Owners and moderators raise it from chat for 10, 30 or 60 minutes (the spike prompt raises it for 10); it always ends by itself and can be ended early. While it's up, for everyone without a channel role: only followers of at least 10 minutes can chat, accounts must be at least 7 days old, links are blocked and slow mode is at least 10 seconds (each one the stricter of the shield floor and the channel's own setting). Incoming raids are refused (`viewer_send_refusal` returns `shielded`); hosting isn't affected. Turning it on or off is logged like spike protection (`followers_only_on`/`off`, reason "Shield mode", with the minutes). Floors are constants in `moderation.rs`.
- **Not added:** mass-report protection (no report count acts on its own; staff review every report), and linking accounts by IP or device for ban evasion (raw IPs aren't stored, see docs/ADMIN.md).

## Platform moderation and appeals

Staff operations (October 4, `staff_streams.rs`, Admin → Live streams): staff see every open broadcast with channel, title, category, state, time live, the public/trusted/pending/excluded/raw session counts, measured OBS health and warnings, open stream reports and whether followers-only chat is on. Stop stream (reason required, staff window) ends the broadcast and revokes the key exactly like a report's remove-content action, and is recorded in `moderation_actions`. Staff also manage the category catalog: add a category with a genre, which is fixed at creation because factions group categories by genre; rename; or hide it from new choices while channels keep their current category. Every change is audited. Covered by `tests/streams/staff_streams.rs`.

Extend Module 2 reports with LIVE_STREAM and CHAT_MESSAGE targets. Snapshot title/category, broadcast ID/time and reported message text as applicable. Do not silently begin recording video evidence: live recording/VOD retention remains separately scoped. Stream reports can be reviewed against a currently live stream; ended content without a recording is explicitly unavailable.

Retain the approved warning, 72-hour restriction, indefinite level-three restriction, 24-hour interim maximum and strike-appeal rules. Channel moderator actions do not themselves create platform strikes. A platform admin decides whether a reported incident merits one.

**Proposed account-ban completion for Module 3:**

- Staff may impose a timed or indefinite participation ban with a required reason and user-facing message. A level-three review requests this decision; it does not preselect an outcome.
- Revoke ordinary sessions, chat connections and stream credentials, stop media, hide the channel, and refuse public-content mutations/follow/report actions while banned. Allow a newly authenticated restricted session only for security, logout, deletion and account-standing/appeal routes. Password reset or alternate OAuth must not bypass the ban.
- Keep ban decisions separate from strike rows. An overturned strike triggers re-review of a related ban; it does not silently cancel an independently reasoned ban. A timed ban expires by database time and does not restore old sessions or publishing keys.
- Give each ban one appeal within 14 days, with the same text limits, review separation, audit visibility and seven-day decision target as strike appeals. Generalize the existing appeal target with migration constraints rather than copy the whole workflow.
- Staff username resets for impersonation select an available neutral replacement under the user lock, preserve identity/relationships, and disable redirect for the impersonating old name while retaining an audit/hold. Do not expose or reassign reserved internal accounts. Users see the reason and can appeal the associated moderation decision.

These proposed account-ban and username-reset semantics extend the approved Module 2 rules and require product review before their implementation. They do not change existing accounts during specification work.

## API and storage outline

Studio routes, categories and the two SRS hook routes below are implemented locally. Other routes are proposed contracts. All authenticated mutations retain exact-Origin checking and server-side ownership checks. Public responses never include publish secrets, email addresses or staff notes.

| Surface | Proposed endpoints |
| --- | --- |
| Studio | `GET/PATCH /api/me/stream`; `POST /api/me/stream/key`, `/key/reveal`, `/key/rotate`, `/stop`; `GET /api/me/stream/health` |
| Viewer | `GET /api/channels/{username}/live`; `GET /api/categories`; `POST /api/playback/{broadcast_id}/sessions`; heartbeat/end routes bound to that playback lease |
| Media | Authenticated `POST /api/internal/srs/publish` and `/unpublish`; bounded private control and health polling; public WHEP proxy limited to authorized read sessions |
| Chat | `GET /api/channels/{username}/chat` (latest 100, see "Fresh chat each stream"); same-origin `/api/chat/ws`; message-delete, timeout, ban and settings mutations under `/api/channels/{username}/chat` |
| Roles | Owner-only add/remove under `/api/channels/{username}/moderators`; channel-scoped audit list with no unrelated staff notes |
| Staff | Extend Module 2 report/standing/appeal APIs; add stop-stream, account-ban and username-reset actions to its admin user surface |

New tables: stream settings/credentials, categories, broadcasts, playback leases, chat settings/messages, channel moderators and channel restrictions. Keep active-broadcast uniqueness and credential-generation checks in the database. Add durable pending media-stop records to the worker so external failures do not lose revocation work. Extend existing moderation tables for new targets and ban reviews rather than duplicating them.

On account erasure, remove credentials, leases, moderator memberships and ordinary chat bodies; preserve only the explicitly retained moderation evidence through the existing retention policy, with actor references anonymized as necessary. Stream revocation precedes destructive erasure. Legacy broadcast/chat/settings import is not implicit in the account migration; inventory and define a guarded rehearsal if it is requested. Never activate old credentials or old chat moderation grants through an unreviewed import.

## Viewer integrity (viewbot detection) — approved by Joe, October 3, 2026

Built inside Module 3 on top of the playback leases above, so every number S.V.E.R publishes or pays on is protected from day one. It replaces "viewbot detection remains deferred" in the viewer-count rules. The legacy design was reviewed: its principles carry over, but its implementation never received playback data in production, stored raw IP addresses and showed them to streamers, let a flagged streamer clear their own payout hold, and could freeze a channel's payouts because of bots someone else sent. Those are fixed here.

### Principles

- **Bots aimed at a channel never punish that channel.** Suspicious viewers are simply not counted. Penalties against a streamer (strikes, payout holds, tier removal) need staff review with evidence that the streamer or someone acting for them caused the traffic.
- **Nobody is ranked by viewer count anyway.** MAGNet never sorts by size, which removes most of the incentive to viewbot. Integrity protects what counts do drive: creator tiers, payouts, Ad Valor, faction influence and the public number.
- **No single signal decides.** A shared household, school or mobile network is normal. Decisions need several independent signals to agree.
- **Privacy first.** Raw IP addresses are never stored. Streamers see how many viewers were not counted, never who or why.
- **Fail safe for viewers.** If scoring is down, playback continues; new sessions simply wait to be counted.

### Session levels

Each playback lease gets one level, recalculated as heartbeats arrive:

| Level | Public viewer count | Trusted count (tiers, payouts, Ad Valor, influence) |
| --- | --- | --- |
| **Pending** (first 60 seconds, or until checks pass) | No | No |
| **Counted** | Yes | No |
| **Trusted** | Yes | Yes |
| **Excluded** | No | No |

- **Counted** needs: a passed Turnstile check for the session (invisible for normal browsers; signed-in verified accounts skip it), heartbeats with advancing media, and no exclusion signal.
- **Trusted** additionally needs: a signed-in, email-verified account in good standing, at least 2 minutes of watching with the page visible, and no risk signal above the private threshold. Guests are never trusted, which matches the rule that only verified accounts earn influence and Valor.
- **Excluded** sessions keep playing normally; they just don't count. A session can recover: exclusion is re-evaluated every few minutes, except for hard evidence (below), which lasts for the rest of that session.
- One account counts once per broadcast across all its tabs and devices (already true of leases).

### Signals

Collected from the playback lease heartbeats and the server, then scored by a background job:

- **Account:** signed in, verified, account age, 2FA, standing, follows the channel.
- **Network:** the client IP as reported by Cloudflare (the origin accepts traffic only from Cloudflare), looked up locally in the IPinfo Lite database (ASN and country, free for commercial use with attribution, refreshed daily). Hosting and VPN networks raise risk; residential and mobile networks don't.
- **Concentration:** many sessions on one broadcast from the same network prefix (hashed /24 for IPv4, /48 for IPv6) at once. A whole ISP sharing viewers is normal and never penalized.
- **Playback:** heartbeat regularity (perfectly metronomic timing is a bot signal), media time advancing in step with wall time, page visibility, stalls, and for WebRTC viewers, a matching live connection on SRS. CDN viewers get signed, per-lease playback URLs (Bunny token authentication) so a URL can't be shared to unregistered players.
- **Cohort:** a burst of new sessions joining within seconds that share network, browser build and behavior. A real raid (Module 3 raids) or a MAGNet handoff explains a burst and is never treated as suspicious.
- **Engagement (supporting only):** chat activity from the session's account. Absence of chat is never a penalty on its own.

Weights and thresholds live in the private tuning config loaded at runtime; the repo ships safe example values for tests and local development.

### Counts

| Count | Meaning | Used by |
| --- | --- | --- |
| Raw | All live leases | Operations only, never shown |
| Counted | Counted and Trusted sessions | The public viewer count |
| Trusted | Trusted sessions | Creator tiers, payouts and ad revenue, Ad Valor, faction influence, staff dashboards |

Snapshots of all three are stored every minute per live broadcast.

### Spikes and enforcement

- A sudden jump in sessions that is not explained by a raid, MAGNet handoff or go-live alert puts the new arrivals in a 5-minute provisional window measured from when they were flagged. They count only after it ends and only if they pass.
- Automatic actions are limited to not counting sessions. Optional chat protection during a spike (followers-only for 10 minutes) is offered to the streamer and moderators as a one-click prompt; it is never turned on silently and it always expires.
- A broadcast whose excluded share stays high across several windows opens a case in the staff integrity queue in `/admin`. Staff see aggregate evidence (counts, networks by type, timing patterns), never raw IPs.
- Only staff can act on a case: dismiss, hold payouts for review (which also keeps the channel out of MAGNet), pause tier promotion (until staff lift it), or issue a strike under the Profiles rules. Every action is audited and can be appealed like other strikes. A streamer can never clear their own case.

### What streamers see

Creator Studio shows the public count and, after the stream, "n viewers were not counted" with a short explanation of why counting can exclude viewers. No identities, networks or reasons per viewer.

### Privacy and retention

- IP addresses are kept only as keyed hashes (network prefix and full address) with a key rotated every 30 days, so they can't be reversed or linked across months.
- Session-level integrity rows are deleted 30 days after the broadcast ends. Per-broadcast snapshots are kept for 1 year; open staff cases keep their evidence until closed plus 1 year, or until staff lift a payout hold or tier pause they set.
- The Privacy Policy describes this counting in plain words.

### Storage and API outline

Extend `playback_leases` with level, risk score, flags, hashed network fields and Turnstile result; add `integrity_snapshots` (per broadcast per minute) and `integrity_cases` with audited staff actions. Heartbeats gain visibility, media time and stall fields. The IPinfo Lite file is downloaded by the worker daily and checked before swap; if it is stale, network signals lower their confidence instead of excluding anyone.

Automated coverage adds: guest and signed-in level transitions, Turnstile failure, metronomic heartbeat detection, household and carrier networks not penalized, hosting-network risk, provisional window timing, raid and MAGNet bursts not flagged, recovery from exclusion, counts used by each consumer, no raw IP stored or returned anywhere, staff-only case actions, and retention deletion.

### Implementation status — October 4, 2026

Built (`integrity.rs`, migration `0017`, `tests/streams/integrity.rs` and unit tests):

- Leases carry a level, risk, flags, keyed IP and /24-/48 network hashes (HMAC with the encryption key, re-keyed every 30 days; no raw IP anywhere), Welford heartbeat-interval statistics, visible watch time, media time and the Turnstile result. Heartbeats now send `visible`, `media_time` and, once when asked, a Turnstile token (action `playback`, skipped for verified accounts).
- Levels follow the table above. Soft signals: metronomic heartbeat timing and network concentration above a household-sized limit. One soft signal only blocks Trusted; exclusion needs two. Hard evidence: media time running ahead of the wall clock on repeated beats, which excludes the session for the rest of the broadcast. The background pass (every jobs tick) rescores live leases, so sessions recover when signals clear.
- Spikes: a burst of arrivals well above the recent rate gets a 5-minute provisional window. Bursts in a broadcast's first 10 minutes are treated as expected.
- The public count is Counted + Trusted. `integrity::counts` exposes raw/counted/trusted/excluded/pending for later modules. Snapshots about every minute; a sustained excluded share (example: 3 windows of at least 10 sessions, half excluded) opens one case per broadcast per 6 hours with aggregate evidence only. Staff (step-up) dismiss or act, recording payout-hold and tier-pause flags for Module 6; strikes go through the user's standing page. Audited. Admin → Integrity.
- Creator Studio shows, after a stream, how many viewers who watched a minute or more were never counted. The Privacy Policy describes the counting. Retention: leases 30 days after the broadcast ends (no longer deleted on expiry), snapshots 1 year, decided cases 1 year after decision. Account erasure removes the account's leases.
- Weights and thresholds: `integrity::Tuning` defaults are the example values; production reads private values from `INTEGRITY_TUNING_FILE` (JSON).

Built since (October 4): a raid explains its burst for two minutes. Go-live alerts go out as a stream starts, so the start-of-stream grace window covers them. Spike chat protection: while a provisional window is open, the owner and moderators see a one-click prompt in chat for followers-only chat for 10 minutes (migration 0023). It always ends by itself, can be ended early and is logged in the channel moderation log. Meanwhile only followers of at least 10 minutes and the channel's roles can chat. It is never turned on automatically. Covered by `tests/streams/staff_streams.rs`.

MAGNet handoffs (October 7): a committed feature in any lane explains arrival bursts for two minutes, including every featured member of a merged co-stream. The exemption reads server-side feature history, not the viewer's lane label. A countdown alone grants nothing, and an ongoing feature does not renew the window. Only the arrival-spike hold is skipped; security checks, existing provisional holds and all other integrity scoring still apply.

Built October 7: the IPinfo Lite network database (`ipinfo.rs`, migration `0046`). The API downloads it daily, uses a download only after it opens and answers a known address, and stops using a copy older than three days, so stale data removes the signal instead of excluding anyone. A viewer on a hosting or VPN network (the private `hosting_asns` list in the tuning file) carries one soft signal: still counted, never Trusted, excluded only together with another signal. The lease stores only that yes/no, never the address or network. Bunny CDN URLs are signed directory tokens for one stream's files (`playback::cdn_hls`); the expiry rounds up to a six-hour boundary so the URL stays the same between the player's polls. They are signed per stream, not per lease: without binding the viewer's IP (which can differ between IPv4 and IPv6 across the site and CDN) a per-lease URL is no harder to share, and the heartbeat lease is what counts a viewer either way.

Not built yet, with hooks left for them: SRS WebRTC connection matching and cohort detection beyond arrival rate. The Plays control gate is implemented below under "Dedicated SVER Plays test channel".

### S.V.E.R Plays

S.V.E.R Plays moves from the legacy backend to this API as soon as Module 3 closes, and becomes the dedicated always-on stream used to monitor live delivery and integrity. Plays stays its own project; it talks to this API only through the internal interface below.

- **Control gate (chat or AI player):** the API publishes, for the Plays channel only, the number of signed-in, verified viewers whose session is Counted or Trusted, refreshed every 5 seconds with a timestamp. The AI player may play only after that number has been 0 for the runner's grace period. A missing or stale value (older than 30 seconds) means chat mode: humans always win. Control goes back to chat as soon as one verified viewer is Counted (about 60 seconds after arriving), without waiting for Trusted.
- **Votes:** a chat vote counts only if the voter's account has a Counted or Trusted playback session on the Plays broadcast. Chat-only accounts and Excluded sessions can't vote. One vote per account per window, as in legacy.
- **Vote window:** scaled from the same verified-viewer count (legacy: 3 to 6 seconds).
- **Faction rewards from votes:** Trusted sessions only, matching the influence rule.
- **Interface:** an authenticated internal endpoint (or a Postgres notification consumed by the Plays bridge) providing the count and timestamp, plus the stream of chat commands from the Plays channel. No Redis is introduced for this.
- **Acceptance:** with Plays running on this API, bots and chat-only accounts can't keep the AI player off or steer votes, and a real viewer takes control back within about a minute.

## Social features (approved by Joe, October 3, 2026)

These were added to Module 3 after the core spec. They reuse the chat, moderation, block and playback-lease rules above. All numbers here were accepted by Joe as defaults on October 3, 2026 and can be tuned later.

### Chat additions

- **Mentions:** `@username` in a message is matched against real accounts on the server and highlighted for the person named. No notification outside chat.
- **Replies:** a message can reply to one visible message in the same channel. The reply shows a one-line quote (first 80 characters) of the original; if the original is deleted the quote reads "Message deleted" and never sends the deleted body.
- **Pinned message:** the owner or a moderator pins one message (an existing visible message or new text up to 500 characters). It stays until unpinned or replaced, survives reconnects, and is cleared if the pinned message is deleted. Pinning is audited like other moderator actions.
- **Badges:** Broadcaster, Moderator and Staff, decided on the server per message. Subscriber and Founder badges arrive with Support and the founders program. The sender's faction crest is separate (Module 4). Editor (December 11, 2026): a line from one of the channel's editors ([CHANNEL_ADDITIONS.md](CHANNEL_ADDITIONS.md#channel-editors)) shows an Editor badge, decided live like `moderator` (the message's `editor` field), on the website and the app. It gives no chat powers and doesn't protect the author from timeouts or bans.

#### Chat additions implementation — October 4, 2026

Migration `0019_chat_social.sql` adds reply references, matched mention identities, the sender's role at send time, and one pin row per channel. HTTP and WebSocket sends use the same validation. Whole `@username` tokens resolve to eligible accounts on the server; email addresses, unknown names and client-supplied badges do not create mentions or roles. Mentions highlight only inside chat.

Replies join the current original message and expose at most 80 characters on one line. Deleted, expired and blocked originals never supply a quote body; retries and live delivery use those same rules. A removed message clears its pin in the same database operation, including platform moderation and Take It Down. Active pins are retained until unpinned, replaced or removed; ordinary messages still expire after seven days. Owner/moderator pin changes require a reason and write the channel moderation log. Staff membership alone does not grant channel pin privileges.

The chat interface supports Reply/Cancel reply, Pin/Unpin and Send and pin, with persistent pins in socket snapshots and the HTTP fallback. Role labels are Broadcaster, Moderator and Staff. Integration coverage is in `tests/streams/chat_social.rs`; `node scripts/check-chat.cjs <path-to-jsdom>` checks rendering, safe text, composition, deletion and reconnect/fallback using synthetic events.

Deployed October 4 after a verified backup and a restore rehearsal that preserved all account rows. Migration 19 and a compatible rollback API passed on the restored database. Rust formatting, Clippy, the full standard Cargo suite, the development acceptance script, web typecheck/lint/build, the chat component checks and the secret scan passed (lint retains existing warnings outside chat). Synthetic desktop/phone browser checks covered the populated interface; public browser checks confirmed guest WebSocket snapshots, no uncaught errors and no horizontal overflow. Signed-in production chat actions have not been exercised. The opt-in real-media test was not rerun for this chat-only release.

Remaining in this module: the integrity integrations that need outside services (IPinfo Lite, Bunny signed URLs) and measured live-media acceptance with a real OBS stream (direct and CDN latency, capacity). Custom emotes, go-live alerts, raids and hosting are implemented below; staff stream operations are under "Platform moderation and appeals". No module closure is claimed.

### Custom emotes

- Any channel owner can upload up to **10** emotes usable by anyone in that channel's chat. Subscriber-only emote slots come with Support.
- PNG, WebP or GIF, square, at least 112 px, at most 1 MB upload. Served at 28, 56 and 112 px from the media bucket.
- Animated GIF, WebP and APNG uploads stay animated (December 12, 2026; migration `0211_animated_emotes.sql`): at most 60 frames and 1024 × 1024 px (every GIF is held to that size), each size stored as a looping animated WebP plus a first-frame still that chat shows to viewers who prefer reduced motion. Delays of 10 ms or less play at 100 ms, as browsers play them. Every frame's pixels are fingerprinted for the exact-copy removal checks ([TAKE_IT_DOWN.md](TAKE_IT_DOWN.md)). Emotes uploaded before then were stored as their first frame and stay still.
- Code: 3 to 20 ASCII letters and digits, case-sensitive, unique within the channel. A message token that exactly matches a code of the current channel renders as that emote; everything else stays text. No cross-channel use in this module; signature emotes ([CHANNEL_ADDITIONS.md](CHANNEL_ADDITIONS.md)) add one approved emote per channel that works everywhere.
- Emotes publish immediately. They can be reported (new report target EMOTE); staff can remove one, and removal is audited and can lead to a strike under the Profiles rules. Deleting an emote removes it from future rendering only.
- Banned-word and link rules apply to codes.

Implementation (October 4): `/studio/emotes` manages the owner's ten slots; `/admin/media` reviews published emotes through the existing audited report/strike action. Uploads use the shared bounded image decoder, first-frame conversion, metadata stripping, 28/56/112 WebP variants, media storage and exact-copy removal checks. Removed slots remain visible to their owner until deleted, so appeals can restore the original content without exceeding the quota. Deleting a slot never rewrites chat message text.

Chat uses the current channel catalog and case-sensitive, whitespace-delimited tokens. The picker is keyboard accessible; each emote has reporting and anonymous Take It Down access. Catalogs arrive with HTTP/socket history and refresh on upload/removal. Open sockets also check every five seconds for worker quarantine, appeal restoration and account deletion. An already delivered image cannot be recalled from a viewer's device.

Acceptance covers malformed/oversized images, minimum square dimensions, static variants/transparency/first-frame conversion, exact token matching and escaping, channel isolation, concurrent slot limits, owner/staff permissions, reports and strikes, restoration, shared-image deletion, account erasure, anonymous quarantine/dismissal/permanent removal and blocked reuploads. Synthetic desktop/phone browser checks cover Studio, chat insertion and the staff queue. This does not establish live provider delivery or close Module 3.

Deployment verification (October 4): migration 20 was rehearsed on an isolated restored backup before activation; existing user rows and earlier migration checksums were preserved. The release and fallback both passed Linux API checks, including emote moderation after fallback. Public desktop/phone browsers received emote catalogs over WebSocket with no uncaught errors or horizontal overflow. Signed-in production uploads and a live CDN removal were not exercised; upload/removal mutations were tested with isolated synthetic accounts. Rust checks, `scripts/dev.ps1 test`, web typecheck/lint/build, component checks and the secret scan passed. The existing nine web lint warnings remain; the opt-in real-SRS test was not rerun for this image/chat change.

### Go-live alerts

- Triggered when a broadcast starts. A reconnect inside the 60-second window is the same broadcast and sends nothing. At most one alert per channel every 6 hours.
- Three delivery methods, each switchable in settings: in-site notifications (the top-bar bell and a notifications list), browser push (standard Web Push with server-held VAPID keys, no outside service), and email through Resend. Email is opt-in; the others default on.
- Per-channel opt-out: a bell next to the Follow button turns alerts off for that channel without unfollowing. Unfollowing removes alerts too.
- Never sent to: the owner, users the owner blocked or banned, unverified or restricted accounts, or deleted accounts. Fan-out runs as Postgres-backed jobs, retried safely without duplicates.
- Email has a one-click unsubscribe and respects the account's notification settings. Push subscriptions that fail permanently are removed.
- In-site notifications are kept 30 days.
- Guild followers are alerted too (December 24, 2026, [GUILDS.md](GUILDS.md)): when a member of an active guild goes live, the guild's followers who don't follow that channel get one `guild_live` notice and push for the broadcast, under the same 6-hour limit and exclusions, plus guild mutes and blocks. No email.

Implementation (October 4; migration `0021_go_live_alerts.sql`, `alerts.rs`): the jobs pass fans out each broadcast once, when it first reaches LIVE, in one transaction that also marks the broadcast (`alert_state` sent/throttled/skipped), so retries never duplicate. Broadcasts that existed before the migration, or that end before LIVE, never alert. The 6-hour throttle counts only alerts actually sent. Viewer push reuses the staff VAPID keys and the site's one service worker; a push is dropped when the stream ends or after an hour, and a subscription the push service reports gone (404/410), or that can't be read, is deleted. Email uses the existing mail queue, expires after two hours and carries `List-Unsubscribe`/`List-Unsubscribe-Post` (RFC 8058) with an encrypted token. That one route is exempt from the Origin check and the ban write block, and it can only turn email off; turning alerts off is also allowed for banned accounts. Pages: `/notifications` (the top-bar bell), `/settings/notifications`, `/unsubscribe` and the bell next to Following. Bursts after an alert fall inside the integrity start-of-stream grace window. Go-live email is on by default since December 11, 2026 (migration `0201_go_live_email_default.sql`), as [NOTIFICATIONS.md](NOTIFICATIONS.md) specifies: it reaches verified addresses only, settings show it off until the address is verified, and saved choices, unsubscribes included, are kept.

Staff go-live alerts (December 19, 2026, Joe: "I need to personally know when someone goes live… especially… their very first stream"; migration `0217_staff_live_alerts.sql`, `staff_push::went_live`): the same fan-out tells every staff admin when a broadcast reaches LIVE, throttled or not, except their own. Since December 22, 2026 (Joe: only when "they're the only ones live with sver plays", a first stream, or back from a break) it does so only when nobody else is live but S.V.E.R Plays, when it's the channel's first broadcast to reach LIVE, or when the channel's last one ended more than 30 days ago (the same rule as Discover's "Back after a while"). S.V.E.R Plays itself never alerts. It sends a staff push to each browser where they turned on staff push alerts (until they sign out there), plus an email. A channel's first broadcast to reach LIVE is titled "First stream: name", a return "Back after a break: name", and their emails keep for a day; other go-live emails expire after two hours. Staff push jobs carry their own message (`staff_push_jobs.payload`); a job without one is still the urgent-removal alert, and only those count toward the frame-match alert's one-per-hour hold.

Automated coverage: `tests/streams/alerts.rs` (fan-out once, reconnect, throttle, staff go-live and first-stream alerts, excluded recipients, per-channel and per-method opt-outs, list/bell/read, one-click unsubscribe without Origin, stale push and 30-day retention) and `guild_live` in the same file (guild follower alerts). Not verified yet: real push delivery to a browser and a real Resend email.

### Raids

- A live owner starts a raid from Creator Studio or with `/raid username` in their own chat. The target must be live, not restricted, and accepting raids.
- The target can turn off incoming raids or block raids from specific channels. A target that blocked or banned the raider (or its owner) can't be raided by it.
- Viewers on the raider's stream see a 10-second countdown with Cancel, then their player moves to the target. Signed-in viewers banned from the target stay put.
- The target's chat gets a system line "name is raiding with n", where n counts playback leases that actually started on the target within 60 seconds and came from the raid. The count is never taken from the raider's viewer count.
- One raid per broadcast every 10 minutes; a raid can be cancelled by the raider during the countdown. A channel can start at most 3 raids in 10 minutes, cancelled ones included.
- Faction influence for raids into ally or enemy channels is added by Module 4, with weights in the private tuning config.
- Raids are audited (raider, target, time, arrivals).

### Hosting

- An offline channel can host one live channel. Its channel page shows the hosted stream with a "Hosting name" bar and a link to the target.
- Auto-host: a priority list of up to **10** channels chosen by the owner. When the owner is offline, the first live, eligible channel on the list is hosted.
- Hosting stops when the host goes live or the target goes offline; auto-host then moves to the next live channel on the list. When a raider ends their broadcast after a raid, their channel hosts the raid target.
- Targets can opt out of being hosted; the same block and ban rules as raids apply.
- Hosted viewers are counted for the target because they are real playback sessions on the target's broadcast; the host shows no count of its own.

Implementation of raids and hosting (October 4; migration `0022_raids_hosting.sql`, `raids.rs`, Creator Studio → Raids & hosting):

- Who may send viewers to whom is defined once, in the SQL function `viewer_send_refusal`: not yourself, both channels eligible, the target accepting raids/hosts, and no raid block, block in either direction or channel ban. Raid starts, raid execution, manual hosting, auto-host and the host stop check all call it. A refusal for a block or ban reads the same, so the sender can't tell which applies.
- A raid needs the raider LIVE and the target LIVE or RECONNECTING. One countdown per broadcast (unique index), and one raid per broadcast every 10 minutes, where a cancelled countdown doesn't count. A raider can start at most 3 in 10 minutes, cancelled ones included, because every start alerts the target. The countdown reaches viewers instantly over the raider's chat socket and also through the player's regular poll. At zero, each player asks `/api/raids/{id}`, which executes the raid once (rechecking the rules) and answers moved or failed. Signed-in viewers banned from the target never see it, and any viewer can choose Stay here. The 5-second stream worker also executes overdue raids.
- Arrivals: a viewer arriving through the raid link sends the raid ID with its playback beats, and only a lease that started on the target between 15 seconds before and 60 seconds after the move is tagged. Sixty seconds after the move, the worker counts tagged leases, stores the count (the raid row is the audit: raider, target, time, arrivals) and posts "name is raiding with n" to the target's open chats. That line isn't stored in chat history. A raid explains a burst in viewer integrity for two minutes.
- Hosting: an offline channel's live endpoint returns the hosted channel, and its player shows the target's stream under a "Hosting name" bar, so viewers count for the target. Every 5 seconds the worker stops hosts whose host went live, whose target went offline or whose rules no longer allow it. It then starts the raid host (once per raid, within a day, after the raider's broadcast ends) and auto-host (the first live, allowed channel in list order). While auto-host is on, stopping a host lets it pick again; the owner turns auto-host off to stop it.
- Coverage: `tests/streams/raids.rs` (eligibility, opt-outs, blocks, bans, countdown/cancel, 10-minute rule, the limit on starts, banned viewers, arrival counting that excludes earlier viewers, raid-to-host once, manual hosting, auto-host order and every stop condition). The chat component check still passes with the new commands and events. Not yet exercised with two real broadcasts and browsers.

### Storage and API outline

New tables: chat replies and pins (columns on chat messages plus a channel pin row), channel emotes, notification preferences (global and per channel), notifications, push subscriptions, raids, host settings and host state. New report target EMOTE. Endpoints live under `/api/channels/{username}/chat` (pin, unpin), `/api/me/emotes`, `/api/me/notifications`, `/api/me/push`, `/api/me/raids`, `/api/me/hosting`, and a per-follow alert toggle under `/api/channels/{username}/follow`.

Automated coverage adds: mention matching and XSS, reply-to-deleted, pin permissions and reconnect, emote validation and render rules, alert throttling and opt-outs, push failure cleanup, raid eligibility, blocks and arrival counting, and host start/stop transitions.

### Watch page additions — October 12, 2026

- **Info bar:** under the player, LIVE (and MATURE, PAID PROMOTION), title, category, viewers and uptime ("Live 1 h 12 min", from `started_at`), then **Settings** and Report stream.
- **Settings menu:** *Stats for nerds* over the video (delivery WebRTC or HLS, resolution, seconds behind live over HLS, dropped frames) and *Report playback problem*: one tap on a fixed choice (stutters, no sound, won't load, out of sync, blurry, distorted), sent with what the player measured. Guests may report; one report per viewer per broadcast every 10 minutes, 20 per IP per hour. Staff → Live streams shows the counts per broadcast (`playback_problems`, `POST /api/channels/{username}/live/problem`).
- **Standing pill:** in the streamer bar for signed-in viewers: their loyalty rank here, progress to the next rank, and Engagement Valor balance.
- **Most loyal this week:** at the top of chat, the five viewers who earned the most Engagement Valor in this channel this week (Monday 00:00 UTC), by watching, chatting and following. Never by spending (docs/CROWDSYNC.md). Banned, deleted and ineligible accounts are left out. A trigger on `engagement` keeps `week_earned`, so every way of earning counts and spending never lowers it (`GET /api/channels/{username}/loyalty`).

## Delivery phases and checks

1. **Media proof and concrete deployment design.** Use an isolated SRS instance/vhost with synthetic media and separate ports/output. Validate public-ID/secret separation, callback authentication, one-publisher enforcement, audio/video compatibility, CDN protocol/cache behavior, and fallback. No restart, hook switch or load test against the active sver-plays runtime. Save only aggregate measurements and sanitized configs in the repository.
2. **Stream backend and Studio.** Integrate the finished Profile eligibility contract; implement additive tables, state transitions, credentials, metadata and warnings. Test with real isolated Postgres and a controlled media-server adapter before real ingest.
3. **Player and viewer accounting.** Channel/focused watch layouts, actual transport switching, playback leases and live state in Following/user cards. Test desktop/mobile and network failures.
4. **Chat and moderation.** History/join ordering, rate limits, block filtering, channel roles/actions/settings and platform report/ban/appeal integration. Preserve Module 2's approved strike semantics.
5. **Staged deployment and live acceptance.** Back up current rebuild data/config, identify compatible rollback binaries/migrations, introduce isolated media routing, and validate OBS plus the real delivery path. Preservation and latency are explicit gates.

Media acceptance uses a timestamp burned into synthetic frames plus a receiver-side reference to measure capture-to-display delay, not just playlist distance. Record codec, bitrate, keyframe interval, host/version, client/browser, network region, sample count, p50/p95 delay, startup success, stalls, CPU and egress. **Proposed:** at least 30 observations per path/scenario over ten minutes, then repeat at increasing real playback concurrency and across multiple broadcasts. HTTP requests that fetch playlists alone are not WebRTC viewers. Synthetic load against paid/live infrastructure needs a concrete duration/traffic budget first.

Measure the largest stable direct-WebRTC load with headroom and derive both per-stream and global budgets; do not infer capacity from a configured maximum or the legacy report helper. The CDN run must meet the accepted 3–5-second objective under the selected test load, with the large-stream under-five-second requirement checked explicitly. If no tested configuration meets it, document the failure and resolve the media design before closure. The full method, scenarios, abort rules and budget formulas are in [LOAD_TEST.md](LOAD_TEST.md).

Required automated coverage:

- Invalid/revoked/leaked-public-ID publish, unverified/no-MFA/restricted/deleted owner, forged hooks, failed backend and key-rotation/publish races all fail safely.
- Concurrent publishers, duplicate/out-of-order callbacks, 59-second and deadline-boundary reconnect, lost callback, API restart, SRS restart and failed-stop retry.
- No publish secret in public API, manifests, segment paths, WHEP, logs, error responses or browser-visible diagnostics; no bypass through a direct origin/ingress alias.
- Media generation freshness after reconnect/rotation; forced WebRTC failure, CDN error, exhausted transports and repeated policy-boundary changes.
- Lease expiry/deduplication, pause/stall, guest playback, own preview exclusion, and switch without double counting.
- Guest/unverified sends, expired sessions, multiple sockets racing slow mode, 500/501 characters, idempotent retry, stored XSS, blocked links/words, deleted-message rejoin and buffer limits.
- Owner/moderator/staff permission matrix, peer protection, immediate demotion, timeout expiry, ban/unban, block filtering, reports, bans and appeals without privilege escalation.
- Regression checks for closed Login and Module 2 Profiles; new top-level routes remain covered by the reserved-name test.

## Product decisions (approved by Joe, October 3, 2026)

1. **Channel bans stop chat and signed-in watching.** A banned signed-in user cannot chat in the channel and is refused playback access while signed in; logged-out public viewing remains possible and is not claimed to be blocked.
2. Approved as proposed: offline public chat stays available; unreported message bodies expire after seven days; public history is the latest 100.
3. Approved as proposed: the moderation permission table, account bans with restricted sessions and one appeal within 14 days, and staff username resets for impersonation.
4. Approved as proposed: the small seeded category catalog, the OBS guidance and the playback-lease viewer-count rules. Capacity thresholds and the final bitrate cap remain measured engineering outcomes.

## Done when

A verified creator with MFA broadcasts from OBS; an anonymous viewer watches through tested direct and CDN paths at the accepted latency targets; a reconnect within 60 seconds retains the broadcast; real playback drives counts; verified users chat; channel moderators can delete, timeout and ban; slow mode/link/word rules work; staff can handle stream/chat reports with the approved standing/appeal behavior; and Studio shows measured OBS warnings. Mentions, replies, pins, badges and custom emotes work; followers get go-live alerts from the channels they choose, with per-channel opt-out; a raid moves viewers after a countdown and reports an accurate arrival count; manual hosting and auto-host start and stop correctly; viewer integrity levels, the three counts and the staff integrity queue work, and no raw IP is stored. Existing accounts, legacy data and sver-plays remain intact. Completing documentation or passing mocked media tests alone does not close this module.


## Dedicated SVER Plays test channel

Joe requested restoration of the existing 24/7 game channel and its viewer controls on October 5, 2026. This explicitly authorizes moving its publisher onto the rebuild ingest and connecting its separate game runtime. It supersedes the earlier instruction to leave that publisher's ingest unchanged. Preserve the emulator, ROM, model and durable save; do not migrate the legacy platform database or port CrowdSync rewards.

The preserved channel uses normal rebuild stream credentials, real MFA enrollment, authenticated SRS hooks and the standard player/counting/moderation path. It remains faction-neutral. Its encoder uses H.264/AAC with B-frames disabled and a one-second keyframe interval. The game supervisor restarts when a child exits and starts at boot; a control adapter has its own restart policy. Back up the game save and private configuration before switching the publisher. Keep the previous publisher configuration as the rollback.

The focused watch page supplies eight accessible controls: up, down, left, right, A, B, Start and Select. Verified eligible users get one vote per five-second round, shared across the buttons and plain button names in chat. Channel blocks, bans, timeouts, followers-only protection and chat content/slow-mode rules apply. The largest tally wins; ties use a deterministic draw varying with the round. Voting does not mint influence or Valor. Ordinary verified watch/chat influence follows Module 4's existing rules.

Migration 0025 stores one configured game channel, a digest of the private adapter token and the short-lived vote windows in Postgres. The API never connects to the legacy database or Redis. The HTTP adapter in `infra/plays/bridge.py` runs beside the separate Plays project and translates to that project's existing command/presence bus. Use dedicated command, presence and mode names so legacy services cannot compete. The runner persists its current mode for adapter recovery. Core exposes only aggregate votes, the caller's own vote, readiness and the last chosen command; it never exposes adapter credentials or voter identities.

The adapter authenticates each heartbeat with its private bearer token and the configured site Origin. Stale heartbeats, disconnected games and offline broadcasts disable voting. Only the most recently completed round may produce an input; old rounds are discarded on recovery. Dispatch is intentionally at most once: an interrupted HTTP delivery may lose a move, but a retry never presses the same button twice. The UI says “Last chosen”, not “executed”. Ten minutes of votes are retained for current-round handling; account deletion removes their votes.

Run `python scripts/check-plays-bridge.py` and `node scripts/check-plays.cjs <path-to-playwright>` after building the frontend. The integrated Rust stream suite covers the actual voting/adapter routes, verification, permissions, concurrent duplicate votes, chat deduplication, disconnected/offline rejection and replay/expiry. Use isolated fixtures for repeatable tests; the operational channel provides continuous real-media playback and reconnect checks. This does not establish CDN capacity or close the outstanding Live streams acceptance requirements.

Live restoration checks passed on October 5, 2026: advancing video in actual guest browsers over WebRTC and forced HLS fallback, a real verified button vote reaching the game, duplicate-vote rejection, adapter recovery, and a stopped game process saving and automatically recovering the same broadcast in approximately 14 seconds. This is a boot-enabled, supervised continuous source; a 24-hour soak has not yet been completed. The game source supplied silent AAC until October 7, 2026; it now carries the game's own sound, verified audible over CDN HLS and WebRTC. It is an FFmpeg/PyBoy source and does not replace the required OBS/CDN acceptance.

## Automatically refreshed game catalog

Creator Studio searches S.V.E.R's own Postgres catalog by title and alternative names. Wikidata and Steam supply game metadata in background workers; neither search, saving stream details nor publishing calls an external provider. This avoids Twitch/IGDB and any Amazon catalog dependency. Existing choices and staff additions work during provider outages.

**Steam feed.** With `STEAM_WEB_API_KEY` set (a free Steam Web API key), the same worker walks Steam's app list in 200-game pages, then asks hourly only for apps changed since the previous pass. Every Steam game with a store page, released or upcoming, enters the catalog as soon as Steam lists it, usually before launch. Its genre comes from Steam's player tags: the first tag that maps to a war group among the game's eight most-applied tags (FPS or Battle Royale -> `fps_battle_royale`, MOBA -> `rts_moba`, Farming Sim or Cozy -> `cozy_sandbox`, Platformer or Metroidvania -> `speedrunning`, Rhythm -> `music`, and so on). Steam games with no mappable tag stay out instead of filling the staff queue; notable ones still arrive through Wikidata, which queues them. Games Steam marks adult-only sexual content or frequent nudity are never offered; other mature content descriptors switch the Mature label on. A game Wikidata also knows is one entry: Wikidata's Steam app id (P1733) or an identical title links them, and Wikidata takes over a Steam entry nobody has chosen yet. That entry (matched by app id, or by its title when Wikidata has no app id and the title is unique) keeps Steam's tag genre and uses it whenever Wikidata's own genres settle none (only broad tags, two groups, or a genre with no group such as action-adventure), whichever source lists the game first; duplicate titles still go to staff. Until December 2026 Steam's genre was dropped there, which left about 89,500 Steam games, most big releases among them, unpickable; migration 0199 walks Steam once more to fill it in. A game never links by title to a staff category in a non-game genre (Art, Education & coding, Music, Crafting & making, Community events; migration 0199 undid such links and the art they fetched). Since December 11, 2026 platform games and Metroidvanias (any Wikidata label ending in platformer or platform game, Steam's Platformer tags) are Speedrunning, and rhythm, karaoke and dance games are Music, but only when no more specific group applies: Fall Guys stays a battle royale and a platform shooter a shooter, so no game that had a group loses or changes it, and a specific Steam genre beats a Wikidata platformer or rhythm one. A rhythm game's own Music category (never a staff Music category it shares a name with) still gets automatic cover art, and migration 0200 walks Steam again so games already read are reclassified (Wikidata's daily full sweep reclassifies its own). Choices keep stable ids (`wikidata-q…` or `steam…`).

**Cover art.** Every game category gets 3:4 cover art automatically, seconds after it first exists: Steam's library cover for its app id, else the top-rated static SteamGridDB cover for its Steam id or exact title (with `STEAMGRIDDB_API_KEY`, a free key). Only SteamGridDB's own file host is downloaded from. The image is decoded, cropped, re-encoded and stored in S.V.E.R's media storage at 300 and 600 px, so tiles never hotlink a provider. A category still without art is retried daily, since pre-release art often appears late, and automatic art is checked again weekly against Steam's full-size cover: a changed cover (a pre-release placeholder becoming the launch cover) replaces the stored one, an unchanged one is kept, and a failed request keeps what is there. The weekly check never falls back to Steam's smaller file or SteamGridDB, whose ranking shifts. Categories in non-game genres never get automatic art. Staff -> Categories shows each category's art and how many active ones have none; staff can upload art for any category (the only source for non-games such as Art and Coding), which is never replaced automatically, or remove it so a game fetches its art again. Both are audited. Browse and Home tiles show the art under a dark fade that keeps the name, turf and live count readable.

With `GAME_CATALOG_SYNC=1`, the worker imports recent/upcoming releases first (past 30 days through the next two years), then walks the full video-game catalog in resumable 200-game pages, ordered by the text of their ids (until December 2026 pages followed Wikidata's internal order instead and skipped about 3,600 games, Minecraft and Grand Theft Auto V among them). A complete sweep repeats after 24 hours. It uses persistent leases, bounded responses/timeouts and retry delays. The catalog is as current and complete as Wikidata's metadata and the last successful sweep; this is not a guarantee that every release appears instantly. Missing data never deletes a category.

Published genre tags map to the existing war groups: first/third-person shooters and battle royale -> `fps_battle_royale`; RPG/MMO -> `mmos_rpgs`; RTS/MOBA, strategy/4X, fighting, sports/racing, card/board, puzzle/simulation, cozy/sandbox and party games use their corresponding groups. Broad action/adventure tags alone do not choose a group. An explicit genre phrase in the short description is a fallback when no tag maps; ambiguous or negative prose is not classified. Conflicting groups and duplicate game titles go to staff review. No model or paid service is used.

Recognized games become selectable immediately from the local mirror. The first selection materializes a category transactionally, so unused imports do not flood Browse. Source IDs remain stable; refreshes never overwrite staff names, genres, hiding, dismissals or merges. Staff -> Categories shows sync health and the exceptions queue, with source metadata, editable catalog names, a genre choice and an audited reason. Staff can distinguish remakes or dismiss entries; existing season restrictions still apply to moving an established category.

The picker shows up to 10 matching suggestions beneath its labeled search input, alongside a native select with at most 50 choices. The closest names come first: an exact name, then an exact alternative title ("LoL"), then names that start with the search, then categories S.V.E.R already has (its own and every game someone has picked), then the rest of the catalog by name; an empty search opens on the categories S.V.E.R already has (December 23, 2026). Arrow keys and Enter, a click or a tap select a suggestion without submitting the form. Stale responses never replace the current search. It retains the selected category and unsaved title across searches and failures. These Studio/staff pages have no dedicated mockup and reuse the existing design-system forms. Run `node scripts/check-game-catalog.cjs <playwright-path>` for 1440/390 px screenshots and browser checks; `scripts/dev.ps1 test` covers the real Postgres import, aliases, classifications, staff preservation, leases and outage recovery, plus the Steam feed (tag genres, adult and unclassifiable games left out, merging with Wikidata) and stored cover art from both art sources.

## Game detection

Studio → Live stream → Stream details has **Suggest my category**, off by default. It is for streams where S.V.E.R can't know the game any other way, such as a console on a capture card. It only ever suggests: a banner in Studio offers **Switch to {game}** or **Not this game**, and the category changes only when the streamer accepts. Accepting saves through the normal stream details save, so chapters, highlights and clips follow the new category as usual, and a mature-rated game switches the Mature label on as the picker does.

**How it works.** The probe already makes a 640 px still of every live stream about once a minute for discovery cards. For channels with detection on, `streams/detect.rs`:

1. **Learns the layout.** Across the last 12 stills, the game is the biggest region that keeps changing; webcam frames, panels and goal bars stay put. That region (saved per channel as fractions of the frame) is what gets checked, so the overlay is never mistaken for the game. Until it is clear, the whole frame is used.
2. **Checks the game about every 3 minutes.** The cropped still becomes a CLIP ViT-B/32 image embedding (512 numbers) on one CPU thread, through the `candle` crates. Frames never leave the server and no outside service is called. Black and loading screens are skipped.
3. **Matches it against labeled examples.** The 5 closest examples by cosine similarity vote; a game needs all 5, each at least 0.88 similar (November 5, 2026; it was 3 votes at 0.85, see below). Anything less is "unknown", so a game nobody has labeled yet is never mistaken for the nearest known one.
4. **Suggests after 3 of 4 checks in a row** see the same other game (about 9 to 12 minutes). One unknown frame (menus, lobbies) among them keeps the count, a second starts it over (`detect_gaps`, migration 0156), and once suggested the suggestion stays through unknown frames; a frame showing the current category, or a game the streamer dismissed this broadcast, clears it. Choosing a category clears any pending suggestion.

**Where examples come from.** For 20 minutes after a streamer with detection on chooses a category, each checked still is saved as an example of it, unless it clearly shows another game. Accepting a suggestion counts as choosing. Each channel keeps its newest 200 examples per game; switching detection off deletes all of the channel's examples. Examples are embeddings, not pictures. Staff can seed a game from a recording with `sver-admin games seed <username> <category id> <dir of stills>`; the id can also be a catalog game nobody has streamed yet (`wikidata-q61478103` for Apex Legends), which becomes its category as picking it in Studio would.

**Setup.** `GAME_DETECTION_MODEL` points at `model.safetensors` from `openai/clip-vit-base-patch32` (MIT, revision `refs/pr/15`, 605 MB; only the 350 MB image half is kept in memory, loaded the first time a channel with detection on is live). Without it the Studio switch is hidden and nothing runs.

**Measured** (October 22, 2026, `detect::tests::recordings` on 472 stills from Joe's own MW4, League of Legends, Fortnite and WoW recordings, first half of each game as examples and second half as the test): 217 of 237 right and none wrong; the other 20 (17 of them MW4 menus, killcams and score screens) came back unknown, which never counts toward a suggestion. With each game hidden from the examples in turn, none of its stills was taken for another game. 146 ms per still on one thread. Limits: one channel's layout and one session per game, and four games that look nothing alike. MW4 against other Call of Duty games is untested until those are streamed or seeded.

**Switching games, measured on other people's streams** (November 5, 2026): 1,584 stills, one every 90 seconds, from 39 hours of YouTube streams of Apex Legends, Fortnite, League of Legends (two channels), Rainbow Six Siege, VALORANT and Warzone, with webcams, sub goals and other overlays on screen. Shooters sit close together in CLIP (0.93 to 0.95 between games), so the old rule (3 of 5 votes at 0.85) let a game nobody had labeled borrow a lookalike's votes: with each game hidden from the examples in turn, a stream that switched to it would have been offered the wrong game 19 to 20 times over the test half (an Apex stream offered VALORANT, Siege offered Warzone). Swept over cutoffs and vote rules on both halves of the footage, all 5 votes at 0.88 with 3 of 4 checks brings that to 0 and 2 (both shooter for shooter), reads no still as the wrong game (5 to 7 before), and adds about one check (3 minutes) on average before a labeled game is suggested: the median is 3 checks for League and Fortnite, 4 for Warzone and Siege, 5 for Apex and VALORANT. League examples from one channel recognized the other channel's League 149 of 159 times with none wrong. `detect::tests::recordings` now asserts this on the footage: no wrong reads past 1%, every game suggested, and no hidden game suggested as another (655 of 793 right, 0 wrong, 0 false suggestions). Not covered: Warzone against MW4, which share a HUD, until both have examples.
