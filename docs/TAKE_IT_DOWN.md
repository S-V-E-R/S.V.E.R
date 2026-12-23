# Take It Down: removal of intimate images

Specified October 4, 2026. Required by the federal TAKE IT DOWN Act, whose platform rules took effect May 19, 2026 and are enforced by the FTC (civil penalties per violation). sver.tv is public and accepts uploads (avatars, banners, wall posts, fan art, emotes) and live video, so S.V.E.R is a covered platform. **This is built immediately**, ahead of the remaining Live streams work. A lawyer reviews the page text and the process before or right after it goes live.

## What it covers

Nonconsensual intimate images and videos of a real, identifiable person, including **digital forgeries** (made or altered with software or AI), anywhere on S.V.E.R: live streams, profile images, banners, wall posts, fan art, emotes, chat links, and later clips, VODs, Beacons and direct messages.

Intimate content of a **minor** is child sexual abuse material: S.V.E.R removes it immediately, preserves it as the law requires, and reports it to NCMEC's CyberTipline. That path applies on top of this one.

## The public request page

- **`sver.tv/take-it-down`**, linked as **"Take It Down requests"** in the footer of every page (including the homepage) and from the Guidelines, Terms, Privacy Policy and Help.
- Plain-language explanation of what can be reported, what happens next and how long it takes, in the design system's legal-page layout.
- **Works without an account.** Protected by Turnstile.
- A "Report → Intimate image (Take It Down)" option on every live stream, profile, wall post, fan art item and chat message opens the same form with the location filled in.
- **In the mobile app** ([MOBILE.md](MOBILE.md)): "Take It Down requests" at the bottom of Home and of the Account (or Log in) screen, and "Report an intimate image" in the report sheet of every live stream, Beacon and chat message, with the location filled in. Both open the form on sver.tv.

### What the form asks for (the four parts the law requires)

1. **Who is asking:** "I am the person shown" or "I am authorized to act for them" (with how).
2. **Where the content is:** one or more S.V.E.R links, plus anything that helps find it (username, time in a stream, description). **Never** asks for a copy of the image itself.
3. **Good-faith statement:** a checkbox and short text: "I believe in good faith that this content was shared without consent of the person shown."
4. **Contact details:** email (required), name.
5. **Signature:** typing their full name as an electronic signature, with the date.

Optional: anything else that helps (other places it appears).

### After submitting

- A **request number** (for example `TID-2026-000123`) is shown and emailed.
- A **status page** (request number plus email) shows: received, under review, removed (with time), or not removed with the reason.
- The requester is emailed at each step.

## What happens inside S.V.E.R

- **Immediate:** content S.V.E.R can identify from the link is **hidden right away** while the request is reviewed, and a live stream named in the request is stopped by staff on review (live streams can't be "hidden" without stopping). Requests jump to the top of the staff queue in `/admin` with a **48-hour countdown** from receipt.
- **Alerts:** every new request emails and pushes to all staff immediately; if it is still open at 24 hours, alerts repeat hourly. The 48 hours run on weekends and holidays.
- **Review:** staff check the request has the four required parts and that the content matches. A request is valid even if the requester has no account. Staff can contact the requester for more location details; the clock keeps running, so content stays hidden meanwhile.
- **Removal:** valid requests: the content is **removed** (not just hidden) and its stored files deleted, except copies the law requires to be preserved for minors. Done within 48 hours of receipt, and in practice as soon as possible.
- **Identical copies:** S.V.E.R stores a fingerprint (hash) of removed images and video frames, searches existing uploads for matches, removes known identical copies without a new request, and blocks future uploads that match. Video frames that only closely match removed media are held for staff review instead of being removed automatically (see video-frame matching below). Later: share fingerprints with StopNCII.org (adults) and NCMEC's Take It Down service (minors).
- **Invalid or mistaken requests:** content hidden in error is restored (a Beacon that a copyright removal or a possible match with removed media also hides stays hidden until that ends too), the requester is told why, and the uploader is not penalized. Knowingly false requests break the Terms.
- **The uploader:** told the content was removed under the Take It Down process. Posting nonconsensual intimate content is a **level-three strike** that opens an account-ban review (the Profiles and Live streams moderation rules). The uploader can appeal the strike, but valid removals are never reversed.

## Records

Every request keeps: request number, received time, requester contact, the four parts, content located, actions with times and staff, outcome, and notices sent. Kept for 3 years (confirmed October 4, 2026), access limited to staff, and used for a monthly compliance check (requests received, median and longest time to removal, any over 48 hours).

## Policy text to add

- Community Guidelines: nonconsensual intimate content and sexual deepfakes of real people are banned.
- Terms: the Take It Down process, false requests, strikes.
- Privacy Policy: what a request stores and for how long.
- Help: "How do I get an intimate image removed?"

## Done when

The footer link appears on every page; a signed-out visitor submits a request with the four required parts and gets a request number and email; the content is hidden immediately and staff are alerted; staff remove it with the 48-hour countdown visible; an identical copy uploaded elsewhere is found and removed, and a re-upload is blocked; the requester and uploader are notified; the status page shows the outcome; records are complete; an invalid request restores the content.

## Implementation status — October 4, 2026

The request workflow is deployed, including migrations 0014/0015. Public forms and staff review are available; the production image-purge credential is configured and verified. A staff-request test reached provider acceptance for requester email, staff email and enrolled-browser push. This does not establish complete live removal/restoration acceptance. Migration 0014 adds encrypted request records, action and email-delivery records, reversible media holds, image fingerprints and staff push jobs. Staff access uses the existing admin role and MFA rules, with a 15-minute sliding confirmation window and an eight-hour maximum. Ordinary completed records expire three years after receipt. Valid cases involving a minor retain a legal hold and require a CyberTipline/preservation reference before closure. Reporting to CyberTipline is a staff action, not an automated submission.

Migration 0015 adds durable notification outcomes. Requester, staff and uploader emails go before other mail on their first try and retry for up to seven days; retries wait behind mail not yet tried, so a notice that keeps failing never holds up login emails, which keep their existing retry limit. Security resets retain these removal notices. Staff push attempts expire after two days, with hourly reminders for unresolved requests after the first 24 hours. The staff case record shows pending, retrying, accepted, failed and expired notices after queue cleanup. Provider acceptance does not establish receipt or reading. Missing email or push destinations are recorded, and staff follow up through an available channel. Saved preservation references and minor flags survive subsequent review actions.

The direct playback proxy now checks current stream authorization on every HLS playlist/segment and new WHEP request. Staff stopping a stream revokes its playback URLs immediately, including saved URLs for files still in SRS's rolling buffer. Responses use `no-store`. The private check requires the existing media-proxy secret and peer address, validates the media path, and refuses retired keys, ended streams and expired reconnect windows. It uses Nginx's [auth_request module](https://nginx.org/en/docs/http/ngx_http_auth_request_module.html); the API and playback proxy configuration must ship together, with the API activated first. Future CDN delivery must enforce equivalent revocation before it is enabled.

Playback authorization was deployed independently on October 4, before the complete request workflow. Public checks confirmed denial of inactive HLS playlists, segment GET/HEAD requests and new WHEP requests, `no-store` responses, and rejection of public access to the private authorization endpoint. Health, the public roadmap and other services were preserved. A disposable Linux rehearsal verified both allowed live playback and denied revoked playback with the release image. These checks do not establish successful production browser playback or full request-workflow acceptance.

The isolated SRS/FFmpeg acceptance test now covers anonymous live-stream reporting, staff review, publisher disconnect, saved HLS URL denial, WHEP denial, final requester status and rejection of republishing. Its receipt is [stream-ingest-local.json](stream-ingest-local.json). This is direct local playback verification; it does not establish browser, CDN, capacity or production acceptance.

Image matching covers original upload bytes, decoded pixels and generated variants across the current avatar, banner, song, sponsor, setup, fan-art and channel-emote pipelines, and the copies S.V.E.R keeps of 7TV, BTTV and FrankerFaceZ emotes (for an animated one, the file and its first frame). Historical uploads can only be indexed from their surviving published files. Exact image matching does not catch cropped or edited copies.

An animated emote's frames are kept apart from its own fingerprints (`media_fingerprints.frames`, migration 0221). A request for an image also hides the animations that show it in a frame. A request for an animation hides only that animation and exact copies of it, never other people's images or animations that match one of its frames. The request's page (and `matches` in its API record) lists those as possible copies still public, before and after a decision. Staff compare each one and choose "Locate and hide" for any that should go too; nothing on the list is hidden, removed or struck on its own, and a decision never waits for it. Once the request is closed, removing one takes a new request with its link. Removing an animation blocks later uploads of it and of its frames, except a frame that is also someone's published image (another animation with that frame is still refused). Flat single-color frames are ignored.

**Video-frame matching** (migration 0106) covers live streams, recordings, Highlights, clips and Beacons. Each sampled frame gets a 64-bit difference hash: the frame is shrunk to 9×8 greys and each bit records whether a pixel is brighter than its neighbour. Recompressed, resized or re-encoded copies stay within a few bits of the original; crops, overlays and edits do not. Sampling uses keyframes only: one segment every few seconds of a live recording (so a live stream is checked while it runs), up to one frame a second of a clip or Beacon file, and both the full source and the crop of a Beacon. Blank, faded and gradient frames are ignored, since they would match each other everywhere.

Removed media is compared in both directions. When staff uphold a request, the removed images' hashes (taken when they were quarantined) and the frames of every removed recording, clip or Beacon join the removed set. A background scan then compares them with every stored frame. Each new live segment, cut, Beacon and backfilled older video is also compared with the removed set as it is stored. A match never removes anything on its own, because a near match is likely but not proven. Instead S.V.E.R files a `removal_match` report in the staff Reports queue naming the request number. It holds the recording or clip, hides the Beacon from every feed, adds the live stream to the queue if it is still running, and sends the staff push alert. The Take It Down page shows how many matches are waiting and links to them. Staff remove the copy or dismiss the report, which releases the hold or returns the Beacon; restricting the account only does the same. The matching distance, live sampling interval and length of a reading turn are private runtime tuning (`frame_distance`, `frame_every_ms`, `frame_turn_seconds` in `VOD_TUNING_FILE`); `infra/vods.tuning.example.json` holds development examples. Live matching sees a sampled frame, not every frame, and anything shown for less than one sampling interval can be missed.

Reading a file's frames has a time limit (2 minutes; 10 seconds and 10 keyframes for a live segment), so one file can't hold up every channel's video work. A long recording or Highlight is read in short turns: when a turn ends, the jobs already waiting run before the next one. An uploaded clip that runs out of time isn't published. A live segment that runs out of time is skipped, and its recording is read again in full once it ends. A finished clip, or a segment of a finished recording, that runs out of time three times gets the video hidden and reported to staff, who watch it and decide. Removing one under a request reads frames that weren't compared before for a few minutes at most, then deletes the files either way; where frames are missing, the request's record says so (`frames_not_all_read`) and staff look for copies of it themselves.

Acceptance still needs a complete live removal/restoration exercise with cache invalidation and browser checks, and confirmation of delivery beyond provider acceptance. Review of the legal text and process is done (Joe, December 6, 2026). Internal service accounts keep their existing exemption from strikes; their content is removed and a staff-access review is recorded.

## Review fixes (October 16, 2026)

An outside review of the removal code led to these changes:
- **A file that won't decode never blocks removal.** Corrupt or unusual files are still indexed (by their byte hash) and still hidden; before, one such file stopped all indexing, and every removal waited on "still being fingerprinted".
- **A repeat of a dismissed request doesn't hide again.** Once staff have dismissed a request, a new request naming the same stored image, chat message or Beacon (content that never changes) goes to staff without hiding it first; the request's history shows `repeat_not_hidden`, and a removal decision still removes it. Videos, wall posts, profiles and live streams are hidden at every submission, because what sits behind the link can change.
- **A reported live stream brings its recording.** The broadcast's VOD is held at submission and removed with the stream, so it can't publish as a VOD, clips or Highlights.
- **A bare channel link holds only the avatar and banner.** Other images on the channel need a link to that item (or staff locating it), so one link can't take down a whole channel. A channel's owner is struck only for images actually removed, not for being named in a link, and content already removed under an earlier request isn't sanctioned twice.
- **Likely copies found by frame matching are removed the legal way** from the Reports queue too: files deleted, never restored by an appeal.
- **Requests are on file before anything waits.** A submission records the request, notifies the requester and alerts staff before taking the removal lock, so a slow removal elsewhere can't lose a request.
- The status page shows a reason only for "not removed"; overdue alerts stop once a request is dismissed; a stuck push can't silence match alerts for more than an hour; staff decisions, located content, evidence views and every opening of a request's details are written to the moderation audit log (without requester data); a level-3 strike opens the account-ban review and records it; two staff acting on the same reports can't issue two strikes.

