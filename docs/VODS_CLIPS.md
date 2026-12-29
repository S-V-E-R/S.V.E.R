# Module 8: VODs and clips

**Closed October 15, 2026 by user acceptance** after a production run: a broadcast recorded automatically and was watchable within seconds of ending; a signed-out viewer rewound the live recording to its start; an expired VOD returned 404 with its files gone; chapters came from category changes, `!marker` and MAGNet spotlights, and only the streamer could rename them; a Highlight kept playing after its VOD expired and counted against the cap; live, trimmed and VOD clips worked for the streamer and a viewer, approval held a viewer's clip until approved, and deleting a clip removed every file; chat replay on the VOD, a clip and a Highlight left out a deleted message; a clip's decoded frames matched the source exactly (codec copy). Visibility and ticket expiry were verified in production on October 12, and a clip link played inline on Discord. Fixes found during the run: clipping at the live edge, and duplicate MAGNet spotlight chapters.

Specified October 4, 2026, from the plan's decisions and Joe's answers that day. This module builds after CrowdSync (Module 7). Beacons (Module 9) builds on it.

Live streams are recorded so people can catch up. Streamers keep their best moments as Highlights, and viewers clip moments to share. Everything links back to the live channel.

## Principles

- **Transmux only.** Recordings, Highlights and clips reuse the stream's own video segments, the same ones SRS already produces for HLS. Nothing is re-encoded; the platform's only re-encodes are Beacons (Module 9) and advertiser videos ([ADVERTISERS.md](ADVERTISERS.md)). This keeps CPU near zero and quality identical to the live stream.
- **Private storage.** All media sits in private storage and plays through short-lived signed URLs. A file key is never guessable, and a URL is never public by itself. This fixes legacy's public bucket, where hidden and deleted media stayed reachable.
- **Every setting is enforced.** Visibility, chat replay and clip permissions are checked on the server for every request. Legacy saved several of these settings but never enforced them.
- **Deleting removes everything.** Deleting a recording or clip removes every file it owns (segments, thumbnail, playlist) and purges the CDN cache.

## Recording (VODs)

- **On by default and public.** Streamers can turn recording off, or set VOD visibility to Public, Subscribers or Private (only the streamer and their mods).
- **How it records:** as SRS writes each HLS segment, a worker copies it to private storage and appends it to the broadcast's playlist. Nothing is written to a local recording disk, so the disk can't fill up. Each broadcast (one publish session, including reconnects within the 60-second grace) is one VOD.
- **Durable jobs.** Copying segments, finishing the playlist, thumbnails and expiry are jobs in a Postgres queue with a processing lease, so each runs exactly once even after a crash. No request waits on media work.
- **Thumbnails** are taken from a keyframe of an existing segment. The streamer can pick another frame.
- **Rewind while live.** When recording is on, viewers can scrub back to the start of the current broadcast and jump back to live. When recording is off, the player offers only the short live window, and the UI never shows a longer bar than it can really play.
- **Retention follows the creator tier** in [SUPPORT.md](SUPPORT.md): Scout 24 hours, Trailblazer 48 hours, Pioneer 72 hours, Pathfinder 7 days, counted from when the broadcast ends. A tier upgrade extends every VOD that hasn't expired yet. A retention job deletes the files first, then marks the row expired (legacy's sound design, kept).
- **The VOD page** shows the title, category, faction, date, length, chapters and a "Watch live" button whenever the channel is live. View counts use Counted viewers from Module 3 viewer integrity.
- **Downloads:** streamers and their editors can download their own VODs and Highlights as an MP4. It's assembled from the stored segments with no re-encode. Viewers can't download.

## Chapters and markers

- **Automatic chapters** start at every category change and every MAGNet spotlight moment.
- **Markers:** the streamer and their mods add one with the `!marker` chat command (an optional label) or a dashboard button. In merged co-stream shared chat, `!marker` marks every member stream the sender owns or moderates. Markers become chapters the streamer can rename, merge or remove.
- Chapters show on the VOD's scrub bar and in a list under the player.

## Highlights (kept permanently)

- The streamer cuts sections of a VOD and saves them as **Highlights**. Highlights never expire.
- Cuts snap to segment boundaries (about 1–2 seconds), so no re-encode is needed. A Highlight owns copies of the segments it uses, so it survives after its VOD expires.
- Total Highlight time is capped by tier (approved October 6, 2026): Scout 10 hours, Trailblazer 25, Pioneer 50, Pathfinder 100. A streamer at the cap deletes a Highlight to save another. Moving down a tier never deletes anything; tiers never go down anyway.
- Highlights have their own title, thumbnail and visibility, and appear on the channel's Videos tab ahead of VODs.

## Clips

- **Who can clip:** by default, any signed-in viewer. Streamers can change this to Followers, Subscribers, Mods, or Off. Signed-out visitors can't clip. Accounts with a chat ban or timeout on the channel can't clip it.
- **Length:** 5–60 seconds; the default is the last 30 seconds. The clip editor lets the viewer drag the start and end within the last 2 minutes of the live stream, or anywhere in a VOD or Highlight.
- **Clipping still works with recording off.** The worker keeps a rolling 2-minute window of segments for clipping only, and deletes them as they age out.
- **Rate limits:** per viewer per hour and per channel. Exact numbers live in the private tuning config. Only clips that are made count; a refused attempt does not.
- **Processing:** a background job joins the clip's segments into one MP4 with no re-encode (the 1-second keyframe interval keeps cuts clean) and takes a thumbnail. A single file is what link previews and embeds need.
- **Titles** are up to 100 characters and go through the same automod as chat.
- **Optional approval:** streamers can require approval before clips go public. Clips by the streamer, their mods and their editors skip the queue, and only those people can approve or reject one (December 26, 2026; before, S.V.E.R staff could too). Editors here are the ones added in Studio → Videos & clips. Staff can watch a waiting clip and act on reports. Every approval and rejection is logged. Rejecting deletes the clip, so it works only while the clip is waiting for approval.
- **Clips never expire.** They're short, and they're how channels get found. The streamer can delete any clip of their channel, and the clipper can delete their own. Moderators can't delete clips. The clip saved as evidence for a timeout or ban ([LIVE_STREAMS.md](LIVE_STREAMS.md)) can't be deleted by anyone on the channel for its 90 days; a removal request, a copyright notice, staff action and account deletion still remove it.
- **Each clip keeps** its channel, broadcast, category, faction, clipper, and the chat messages from its time window (copied at creation, since chat bodies expire after 7 days).
- **Sharing:** every clip has its own page, an embed player, oEmbed, and preview tags so a link posted to Discord, X or Reddit shows the video, image and title. The player shows the channel name and a link to the live channel. Clips aren't watermarked, because that would need a re-encode.
- **Beacons:** a clip can be turned into a Beacon in Module 9, which makes the 9:16 version. Only clips the streamer approves can become Beacons. The streamer picks the clip in Creator Studio, or with "Make a Beacon" on the clip's page. Choosing it is the approval, and it's logged. The Beacon carries the moving watermark. The clip itself stays a watermark-free transmux, and removing the clip removes its Beacons.

## Chat replay

- VODs replay chat alongside the video, synced to the broadcast time, while the original messages still exist (7 days, matching the longest retention).
- Highlights and clips carry their own copy of the chat from their time window, so their replay never runs out.
- A merged co-stream replays its shared chat on every member's recording, for the time that member was in it (migration 0174 records each stay). The host's recording no longer picks up shared lines from outside its own stay. Guests of co-streams that ended before that migration get only their own channel's chat.
- Deleted and moderated messages never appear in replay. Streamers can turn chat replay off.
- Replay lines show the author's crest, faction-coloured name and role badge (Broadcaster, Moderator, Staff), as live chat does.

## MAGNet auto-clips

- When MAGNet spotlights a channel for a moment, it suggests a clip of that moment. A turn where nothing just happened (a fair turn, the only stream live, the previous stream ending, a staff pick) or that a raid brought only marks the recording with a chapter (December 26, 2026; before, every turn suggested a clip, and that clip then blocked real moments for two minutes). Length depends on content type: about 35 seconds for gaming, 60 for creative and music, 45 otherwise.
- Suggestions go to the streamer's approval queue and are never published automatically.
- They use MAGNet's room signals only, never money or viewer count ([MAGNET.md](MAGNET.md)).

## Automatic clip suggestions

Added October 23, 2026, after Joe asked for clips from console streams on a capture card, where no tool can read the game itself. Two kinds of moment that work for any game, plus one game-specific detector (`videos/auto.rs`):

- **Room moments.** Every 10 seconds, MAGNet's own signals (chat or new follows well above the stream's normal, under all of MAGNet's anti-gaming rules) are checked for every live stream, not only when a lane features it. A raid or the streamer's flag doesn't count here: neither is something that happened in the last 35 seconds. The clip is titled with the reason ("Chat is going off").
- **Loud moments.** Each recorded segment's audio (about 2 seconds) is decoded to 8 kHz mono and its loudest 400 ms measured. A segment at least 15 dB above the median of the stream's last 90 segments (about 3 minutes), and no quieter than -30 dBFS, is a "Loud moment". The stream's audio is one mix, so this can't tell the streamer's voice from gunfire: it finds loud moments, not reactions specifically. Measured on Joe's two MW4 sessions (3.7 hours): 5 to 8.5 an hour, mostly fights, plus a round win and a level-up menu.

- **MW4 wins.** While a stream's category is Call of Duty: Modern Warfare 4 and the game detection model is configured ([LIVE_STREAMS.md](LIVE_STREAMS.md) "Game detection"), the first frame of each recorded segment (the 640-pixel still, cropped to the channel's learned game area when there is one) is embedded with CLIP and voted on against 184 labeled screens from Joe's recordings (`videos/mw4_screens.bin`: the VICTORY splash and board, ROUND WIN, and as "other" DEFEAT, ROUND LOSS, mid-match scoreboards, killcams, menus and gameplay). CLIP sees an end-of-match board but can't read the word on it, so a frame with 5% or more clearly red pixels in the top of the game area is never a win: MW4 draws losses in red (7% to 10% on the recordings) and wins in teal (3% at most). The clip is titled "Victory" or "Round win". MW4's own kill banners and BEST PLAY are not used: they show killcams of the streamer's deaths and other players' plays. Measured across Joe's two sessions (each session's examples judging the other's frames): no false wins, including all 5 losses; 5 of 7 victories caught (the 2 missed were splash-only modes whose splash had no counterpart in the other session) and 2 of 3 round wins (with no round-win examples in the other session). `auto::tests::mw4_screens` repeats the measurement and writes the file from labeled frames.

Each moment becomes a 35-second clip through the same path as MAGNet spotlights: pending until the streamer approves it in Studio → Videos & clips (where it can be watched first), never while clipping is off, held or copyright-restricted. A moment within 2 minutes of another suggestion (MAGNet's included) isn't offered again, and a recording gets at most 6 suggestions an hour. The thresholds, gap and cap are private tuning (`VOD_TUNING_FILE`); the repo's defaults are the values above. On by default; Studio → Videos & clips → **Suggest clips automatically** switches it off.

- **Reactions** (December 26, 2026, Joe's idea). The stream arrives as one sound mix, so the website can't tell a shout from gunfire. S.V.E.R Desktop and the OBS dock ([OBS.md](OBS.md)) can: they have the microphone on its own. (The dock does this today; the Desktop part is written but not in a release as of 0.1.11.) When the voice stays well above how the streamer usually talks, they call `POST /api/channels/{name}/reaction` (`channel:run`, owner or moderator) with `{"reacted":true}`, which notes a "Streamer reaction". About once a minute while they hear the microphone they send `false`; for 3 minutes after either, loud moments in the mix make no clip (`REACTIONS_ONLY`). Streams from OBS without the dock's reaction clips, from a console, or with the microphone muted in OBS or silent for 10 minutes, keep plain loud moments. Reactions are for clips only, not a MAGNet moment: an app's word can't move the spotlight. **In context (Joe's idea; migration 0237).** The dock learns the average level of the voice, in decibels and only while talking, over the last 5 minutes of it, and how much it normally varies; it does the same for everything else in OBS. A reaction is 2 seconds of voice at least 2 standard deviations and 3 dB above usual, sent with both numbers (`voice`, `game`). The API then looks at what else was going on: game sound 2.5 deviations above its usual, at least 3 people chatting and twice the usual number, or a raid, subscription, tribute or Skill. With any of those it becomes a clip titled after it ("Reaction to a raid"); with none the voice must be 3.5 deviations up (`auto_reaction_alone_sd` in the tuning file), or it is kept as `UNBACKED` with no clip. Follows don't count: they come all the time. All of these are first guesses, not measured on recordings yet; with simulated ordinary talk they make about one or two false suggestions an hour. A stronger reaction replaces a weaker one still waiting for its clip. A webcam microphone or voice changer that also carries the voice counts as game sound. Game sound from speakers that the microphone picks up can look like a raised voice. An app that sends no numbers is taken at its word.

- **Endgames** (December 26, 2026). In Fortnite, Call of Duty: Warzone and Apex Legends, the players-left (or squads-left) counter MAGNet already reads ([MAGNET.md](MAGNET.md) "Endgame") also suggests a clip, if the picture is moving. The moment moves along with the count while it is being read, so a match makes one clip: 25 seconds before the last count and 10 after it, titled with that count ("Endgame: 2 players left"). It waits 30 seconds after the last count, in case a map or menu is hiding it. It shows how the match ended, which may be another player's win if the streamer was watching by then. Not measured on recordings yet.

**What the clip shows** (December 26, 2026). A loud moment's, a reaction's or a win's clip is 25 seconds before it and 10 seconds after, so it shows what happened and not only what led up to it; before, the clip ended on the loud segment itself. Chat reacts late, so a room moment is still the 35 seconds up to when it was noticed. A moment waits up to 90 seconds for its segments to be copied; if the stream ends first, the clip ends there. A win or a loud fight that goes on is one moment: at most one of a kind every 35 seconds. A win or an endgame isn't dropped for a loud, room or MAGNet clip just before it, unless that clip already shows it.

**Why a moment made no clip.** Every noticed moment is kept for 30 days in `auto_moments` (migration 0235) with the clip it made or the reason it made none: `TOO_CLOSE` to another suggestion, `HOURLY_CAP`, `OFF`, `REACTIONS_ONLY` (loud game sound while an app listens for the streamer), `UNBACKED` (a raised voice with nothing else going on), `HELD`, `GAPPED` (a segment never arrived), `SHORT` or `GONE`. Loud moments keep their level and the stream's usual one. Sound below the threshold isn't recorded.

Loudness baselines live in the API process: after a restart a stream relearns for about 3 minutes.

## Safety and legal

- **Take It Down** ([TAKE_IT_DOWN.md](TAKE_IT_DOWN.md)) covers VODs, Highlights and clips. A valid request removes the media and every clip and Beacon made from it, and purges the CDN, within 48 hours.
- **Reports** extend Module 2 reports with VOD, HIGHLIGHT and CLIP targets. A reported item stays playable and is kept past its expiry until the case closes (it can't be deleted, cut or made into a Beacon meanwhile); then normal retention resumes. Only staff action, a removal request, a copyright notice or S.V.E.R's own frame-match report takes it out of view, so one account's reports can't take a channel's videos offline.
- **Copyright:** the uploader sees an upheld notice's claimant name, email, location and description; the claimant's postal address, phone and signature stay with staff. this module adds a copyright removal form, a counter-notice process, and a repeat-infringer policy (approved October 6, 2026): each notice staff uphold is a strike for 12 months, and a counter-notice that restores the material removes it. The third active strike puts a SEVERE copyright strike on the account, restricting the channel indefinitely through account standing, where it can be appealed. SVER LLC's designated copyright agent is registered with the U.S. Copyright Office (DMCA-1081854, filed October 4, 2026). A designation lapses after 3 years, so it must be renewed by October 4, 2029; the admin tools show a reminder 60 days before. The agent's name, mailing address, phone and email must match the filing and appear on `/dmca`.
- Recordings of streams marked 18+ keep the 18+ gate.

## Channel page

The Videos tab placeholder from [PROFILES.md](PROFILES.md) becomes a real tab with Highlights, Past broadcasts and Clips (sorted by newest or most viewed). The home page's "Latest clips" row ([DESIGN.md](DESIGN.md)) shows public clips from live and recent channels.

## Not in this module

- Uploading pre-recorded videos: after launch. When it comes, uploads must be probed and processed like recordings, never served as uploaded.
- Linking VODs from other platforms.
- Muting copyrighted audio automatically or fingerprinting.
- Viewer downloads.
- Vertical (9:16) output: that's Beacons, Module 9.

## Legacy notes

| Legacy | Rebuild |
| --- | --- |
| Single-file FLV recording, re-encoded to one 720p MP4 in a request that could take hours | Segments copied as they're written. No re-encode, no long request. |
| Raw recordings never cleaned up, so the disk grew without limit | Nothing kept on local disk. The clip window deletes as it rolls. |
| Public bucket with guessable keys; the clean clip master could be found | Private storage and signed URLs only. |
| VOD visibility and chat-replay settings saved but never enforced | Enforced on the server for every request. |
| Deleting a clip left source, portrait and thumbnail files behind | Deletion removes every file and purges the CDN. |
| "30-minute rewind" bar over about 2 minutes of real video | Rewind is the real recording, or no longer than the live window. |
| Manual uploads labeled permanent but hard-coded to 48 hours; uploads served unchecked | Uploads deferred until they can be processed properly. |
| Recording webhook secret in the URL query string | SRS webhooks are authenticated without putting secrets in URLs. |
| `autoClipEnabled` stub; MAGNet clips saved to local disk with no retention | MAGNet suggests clips into the approval queue, stored like any clip. |
| Kept: tier retention ladder, retention worker that deletes first, clip permission levels, approval queue with audit log, chat window stored on clips, chapters from hype moments plus markers, crash-recovery processing lease | Carried over as above. |

## Done when

1. A broadcast records automatically, plays back as a VOD within a minute of ending, and expires on time for each tier, with its files and CDN cache gone.
2. Viewers can rewind a live broadcast to its start when recording is on.
3. Visibility (Public, Subscribers, Private) is enforced on every playlist and segment URL. A signed URL stops working after it expires.
4. Chapters appear from category changes, MAGNet moments and `!marker`, and the streamer can edit them.
5. A streamer saves a Highlight that still plays after its VOD expires and counts against the tier cap.
6. Viewers clip live (including with recording off) and from VODs, within permissions and rate limits. Approval works, and deleting removes every file. A clip link posted to Discord shows a playable preview.
7. Chat replay works on VODs, Highlights and clips, without deleted or moderated messages.
8. Take It Down, reports and copyright removal remove or hold media as described.
9. No media job re-encodes video, and none blocks a request.

## Implementation and activation

Module 8 runs in production and closed October 15, 2026 (see the top of this spec). The implementation uses a separate private object store, Postgres jobs, short-lived playback tickets and FFmpeg codec copy. Highlight limits are the approved 10/25/50/100 hours.

`VOD_STORAGE` defaults to `disabled`. For production, configure `VOD_STORAGE=s3`, `VOD_SEGMENT_BASE` (the trusted private SRS HTTP origin), `VOD_S3_ENDPOINT`, `VOD_S3_BUCKET`, `VOD_S3_REGION`, `VOD_S3_ACCESS_KEY_ID`, `VOD_S3_SECRET_ACCESS_KEY`, and `VOD_TUNING_FILE` outside the repository. The bucket must have public access disabled and must differ from public profile storage. Its credentials need object read, write, delete and multipart permissions. Configure automatic abortion of incomplete multipart uploads after one day; that covers a process dying between S3 initiation and saving the upload ID.

`compose.videos.yaml` is an optional override added to the existing deployment's Compose files. `SVER_VOD_ENV` points to the external recording environment file, and `SVER_VOD_TUNING_FILE` to a private tuning file mounted read-only in the API. `infra/vods.tuning.example.json` contains development examples, not production anti-abuse settings. Preserve every existing deployment override. The API image already includes FFmpeg. Enable the SRS `on_hls` hook only with the authenticated internal proxy and storage configured.

Before activating recording, run `sver-admin videos probe` with the recording environment. It requires S3 storage and no database connection. It uses fresh synthetic objects to check segment read/write, multipart assembly across a part boundary, range reads, anonymous S3 rejection, multipart abort and deletion. Cleanup is attempted on failure too, and a cleanup failure returns the probe prefix for recovery. Confirm separately that the bucket has neither a public development URL nor a public custom domain; denial at the authenticated S3 endpoint does not prove those settings. This probe does not establish CDN purge or real playback acceptance.

The media worker copies segments through a bounded Postgres spool, streams MP4 output into multipart storage, and checks a processing lease before publishing database state. Retries are idempotent. Copy jobs pin their source segments until the saved media and thumbnail finish. Deletion checkpoints bounded batches and retains short-lived object ownership records to collect delayed writes; held media cannot block cleanup of unrelated files. A queued segment upload keeps its ownership until it completes, even after leaving the clipping window. Live recording playlists publish only the uninterrupted prefix of available segments, and cuts wait for their requested final segment. Playback, byte ranges, thumbnails and downloads are authorized at each request and use `no-store`; neither the bucket nor its keys are public delivery endpoints. Changing visibility or placing a hold revokes outstanding tickets.

Run `./scripts/dev.ps1 test` with local Postgres plus FFmpeg/ffprobe installed. `tests/streams/videos.rs` exercises real encoded segments, playback permissions, retention, independent Highlights, clips, approval, short-clip views, replay redaction, library pagination, deletion retries, reports and copyright workflows. The opt-in `real_srs_ingest` test also checks real SRS recording callbacks, reconnect playback and the timeline of MP4 cuts across reconnects; run it using the prerequisites in [LIVE_STREAMS.md](LIVE_STREAMS.md).

Remaining release gates include private production storage and purge verification, real external clip-preview acceptance, provider failure/scale acceptance and production playback. The repeat-infringer policy is implemented (`copyright_cases.removed_at`, migration `0042_videos`). Production storage is a separate private R2 bucket (`sver-vods`) using the existing storage credentials; the profile media bucket stays separate. Local fault tests cover upload/delete outages, malformed storage responses, delayed segments and cleanup with held media. Module 8 is not closed by local tests alone.
