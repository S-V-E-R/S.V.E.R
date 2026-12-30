# Multistream: restreaming and Linked chat

Decided by Joe on October 3, 2026. Builds as its own step right after Module 3 (Live streams) closes and before Module 4 (Factions). Merged chat was a goal of the first S.V.E.R and was parked for Phase 3; it moved up, together with restreaming, so streaming on S.V.E.R never costs a multistreamer extra work.


## Why this exists

Feedback from an original S.V.E.R streamer (October 3, 2026): they stopped streaming on S.V.E.R because multistreaming with Twitch was a hassle (two OBS outputs, double upload, two chats). This step removes that hassle so streaming on S.V.E.R costs nothing extra, while S.V.E.R stays the home: S.V.E.R is always the origin of the stream, S.V.E.R chat is where everything comes together, and S.V.E.R-only features (factions, MAGNet, Valor, CrowdSync) live only here.

It has two parts, built together right after Live streams closes: **restreaming** and **Linked chat**.

## Restreaming

- The streamer sends **one** stream from OBS to S.V.E.R, as usual. In Creator Studio they add up to **3 destinations** (Twitch, YouTube, Kick, or any custom RTMP address) with each platform's stream key, and switch each on or off.
- When they go live on S.V.E.R, S.V.E.R forwards the stream to each enabled destination. **Nothing is re-encoded**: the media server relays the same video, so the other platforms get the quality the streamer sent.
- Only verified accounts with 2FA can restream, like streaming itself. Destination keys are encrypted at rest, shown only after a fresh 2FA check, and deleted with the destination or the account.
- If a destination rejects the stream or drops, S.V.E.R retries with backoff and shows the status per destination in Creator Studio ("Twitch: live", "YouTube: reconnecting", "Kick: key rejected"). The S.V.E.R stream is never affected.
- **Capacity guardrail:** a total restream budget, set from the bandwidth load test ([LOAD_TEST.md](LOAD_TEST.md), the same test that sets the WebRTC threshold). Viewers are always served first; if restreaming nears the budget, new restreams wait with a clear notice. Restreaming uses outgoing bandwidth only (one stream's bitrate per destination) and almost no CPU.
- S.V.E.R never adds anything to the video sent to other platforms (no S.V.E.R overlays or "watch on S.V.E.R" messages), so streamers stay within those platforms' rules.
- **Studio insight:** after a stream, Creator Studio shows how S.V.E.R chat and viewers compared with the linked platforms' chat activity, so streamers can see their S.V.E.R community grow.
- **Done when:** a streamer sends one OBS stream and it appears live on S.V.E.R and on two other platforms without re-encoding; a rejected key and a dropped destination show the right status and recover; keys are never exposed in responses or logs; the budget holds and never degrades S.V.E.R viewers.

### Restreaming as built (October 9, 2026)

- Creator Studio → Restream (`/studio/restream`); API `GET|POST /api/me/restream`, `PATCH|DELETE /api/me/restream/{id}` (`restream.rs`, migration 0067). Adding or changing a destination needs a verified account with 2FA, like streaming.
- Twitch and YouTube use their default ingest servers unless the streamer gives one; Kick and custom destinations need the server from the platform (Kick's differs per account). Servers must be `rtmp://` or `rtmps://`, with no credentials or query in the address, and in production must resolve only to public addresses.
- Keys are sealed with the site key and are **write-only**: no response ever returns them, and the streamer replaces a key instead of viewing it (simpler and stricter than "shown after 2FA").
- The relay supervisor runs every 3 seconds inside the API when `RESTREAM_SOURCE` is set (in production, the media server's local RTMP app). For each enabled destination of a LIVE broadcast it runs `ffmpeg -c copy` from the source to `{server}/{key}`, with ffmpeg's output discarded because it can contain the key. Statuses: Off air, Connecting, Live (up 15 s), Reconnecting (backoff 2, 4… up to 60 s), Key rejected (3 fast failures in a row; retried every 5 minutes, cleared when the key or server is saved) and Waiting for capacity.
- Capacity: `RESTREAM_MAX` relays at once (default 100; at about 8 Mbps each that is under a tenth of the guaranteed 10 Gbps). Over it, destinations wait with a notice and the S.V.E.R stream is unaffected.
- An API restart (a deploy) drops relays for a few seconds; the platforms keep the stream session through short reconnects.
- Tests: `tests/streams/restream.rs` (validation, the 3-destination limit, keys never returned and sealed at rest, and the supervisor going Connecting → Reconnecting → Key rejected against a closed port); unit test `restream::tests`.
- **Studio insight (October 11, 2026):** Creator Studio → Linked chat shows each stream from the last 7 days (chat is kept that long): S.V.E.R chat messages and chatters and peak viewers, beside each linked platform's chat messages and chatters. The streamer's own messages and the bot's lines don't count.

## Linked chat

### What it does

A streamer links their accounts on other streaming platforms in Creator Studio. While they're live on S.V.E.R, chat messages from those platforms appear in their S.V.E.R chat, marked with the platform's icon. The streamer can reply to an outside message from S.V.E.R, and the reply is posted back on that platform from the streamer's own account. Viewers on S.V.E.R see outside messages but can't reply to the other platforms.

Launch platforms: Twitch, YouTube and Kick, each through its official API. More can be added later.

### Linking accounts

- Creator Studio → Linked chat: connect each platform with its official sign-in (OAuth), asking only for the permissions to read the streamer's channel chat and post as the streamer.
- Tokens are encrypted at rest, refreshed automatically, and deleted when the streamer unlinks or deletes their account.
- Only verified accounts with 2FA (the same rule as streaming) can link.
- Linking is per platform and can be turned on or off without unlinking.

### How it runs

- When the streamer's S.V.E.R broadcast goes live, the API connects to each linked, enabled platform's chat for that streamer. It disconnects when the broadcast ends (after the 60-second reconnect window).
- A dropped connection reconnects with backoff. Creator Studio and the streamer's own chat view show a notice such as "YouTube chat disconnected, reconnecting" until it recovers.
- Each platform's rate limits and API quotas are respected. If a platform's quota runs out, linked chat for that platform pauses with a notice instead of failing silently. (YouTube's chat API has a daily quota; measure it during the build and request an increase if needed.)

### Outside messages on S.V.E.R

- **Every outside message carries its platform badge**, placed before the sender's name where S.V.E.R messages show the faction crest: the platform's official icon (Twitch, YouTube or Kick), used under each platform's brand guidelines, with an accessible label such as "From Twitch". The badge is always shown and can't be hidden or faked, so nobody can mistake an outside message for a S.V.E.R account or the reverse.
- If the platform reports the sender's role there (broadcaster, moderator or subscriber), a small text marker shows it next to the badge, for example "Twitch mod". These roles give no permissions on S.V.E.R.
- The sender's display name from that platform, with no S.V.E.R profile link. Hovering or tapping the name shows the platform and a link to their channel on it.
- Text up to the S.V.E.R chat length. Codes from the channel's mirrored 7TV, BTTV and FFZ set show as those emotes; nothing else does (never the channel's S.V.E.R tier or signature emotes), and the platforms' own emotes appear as their text names.
- Kept like S.V.E.R chat messages (latest 100 on join, from the current stream unless the channel keeps past chat: `docs/LIVE_STREAMS.md`, "Fresh chat each stream"; 7-day expiry). Only the platform, the outside user's ID and display name, and the text are stored.
- **They never count toward anything:** not viewer counts, Valor, faction influence, MAGNet chat bursts, viewer integrity, tiers or Plays votes. Outside users aren't S.V.E.R accounts.
- **MAGNet:** when the channel is featured, outside messages stay in the channel's chat and don't cross into Hype chat.
- **Merged co-streams (November 20, 2026):** while the channel is in a live merged co-stream, its outside messages (not its bot's lines) also show in the shared chat, live and in its history, from the channel's time in the co-stream. They are stored once, in the channel's own chat, with the same 7-day expiry. There the badge also names the channel, for example "Twitch · @member", and codes use that channel's mirrored 7TV, BTTV and FFZ set. While the co-stream is merged, every member's banned words and link rule apply to these lines, as they do to S.V.E.R lines there; one any member's rules refuse isn't stored or shown.

### Moderation

- The channel's banned words and link blocking apply to how outside messages are shown on S.V.E.R.
- S.V.E.R channel moderators can hide an outside message on S.V.E.R and mute an outside user on S.V.E.R for the rest of the broadcast or permanently. In a merged co-stream's shared chat, only the owner and moderators of the channel the message came in on (and staff) can, through that channel's own hide and mute; their hides, the platform's deletions and clears (the newest 200) and expiries leave the shared chat too. `GET /api/squads/{id}/chat/moderation` lists the member channels (`moderates`) whose outside messages the caller can moderate there.
- These actions only affect S.V.E.R. Moderation on the other platform stays with that platform's tools. A message deleted on its platform is removed from S.V.E.R when the platform reports the deletion.
- Outside messages can be reported to S.V.E.R staff like any chat message.

### Replies

- Only the streamer can reply out, using a "Reply on Twitch / YouTube / Kick" action on an outside message, or by choosing a platform when sending. The reply is posted from the streamer's linked account and also shows in S.V.E.R chat. Posting out stays in the streamer's own channel chat: shared co-stream chat offers no reply action or "Also post on" choice.
- Moderators and viewers can't post to other platforms.
- If posting fails (permission revoked, rate limit), the streamer sees why.

### Rules on other platforms

Some platforms don't allow showing other platforms' chat inside the stream video itself. Linked chat lives on the S.V.E.R site, not in the video. Creator Studio reminds streamers who simulcast not to put the merged chat on screen in the video they send elsewhere. Later chat overlays (Phase 3) will offer a S.V.E.R-only mode for this.

### Privacy and copy

- The Privacy Policy lists the platforms that linked chat connects to and what is stored.
- Platform names appear only as integrations (icons, "Reply on …", linking screens), never as comparisons.

### Storage and API outline

Tables: linked platform accounts (encrypted tokens, scopes, enabled flag), outside chat users (platform, ID, display name, S.V.E.R mute state), and outside messages stored with S.V.E.R chat using the chat origin field from the MAGNet's spec (origin: platform). Platform connectors run as workers inside the API process, one per live linked channel per platform, with bounded queues. No Redis.

### Linked chat as built (October 9, 2026): Twitch

- **Linking:** Creator Studio → Linked chat (`/studio/linked-chat`) starts the platform's OAuth with the intent `chat` (verified accounts with 2FA). Twitch asks for `user:read:chat user:write:chat user:bot channel:bot` only. Tokens are sealed in `linked_chat_accounts` (migration 0068), refreshed when a reply needs them, and revoked at Twitch and deleted on Unlink. One Twitch account links to one S.V.E.R channel.
- **Receiving:** Twitch EventSub **webhooks** (`channel.chat.message`, `channel.chat.message_delete`, and the clears Twitch moderation sends, `channel.chat.clear_user_messages` and `channel.chat.clear`) to `POST /api/integrations/twitch/eventsub`, so no connection is held open and an API restart loses nothing (Twitch retries a 5xx). Each delivery is checked with its HMAC-SHA256 signature (a secret derived from the site key) and refused if older than 10 minutes. The supervisor runs every 5 seconds on its own loop (a slow Twitch never holds up stream maintenance), subscribes when the broadcast goes LIVE and unsubscribes when it ends (not during RECONNECTING); a refused subscription shows "Needs linking again", a failed one retries every 30 seconds with "Twitch chat disconnected, reconnecting". When Twitch revokes a subscription because our endpoint kept failing (`notification_failures_exceeded`), the account goes back to reconnecting and is subscribed again; any other revocation needs linking again. Shared-chat copies of other channels' messages are ignored. Open chats receive outside messages (and the bot's lines, stored the same way) as they arrive (review fix, October 17, 2026: the socket used to drop them until a reload).
- **Storage:** outside messages are in their own table, `outside_chat_messages`, sharing `chat_messages`' sequence so they interleave in order. Nothing that counts S.V.E.R chat (viewers, Valor, influence, MAGNet, integrity, orders, tiers) reads that table, which is how they "provably don't count"; the test also checks chat rows and Engagement Valor are unchanged. Text is kept as one plain line: control characters become spaces and invisible format characters (zero-width, bidi) are dropped. Only the platform, the sender's ID, login, display name and role there, and the text are kept, for 7 days: the 30-second jobs pass deletes expired rows (and per-stream mutes once that stream has ended). History merges the newest 100 of both.
- **Showing:** a platform badge before the name ("Twitch", in the platform's color, labelled for screen readers), a role marker such as "Twitch mod", the name linking to their channel on the platform, then the text with only the channel's mirrored 7TV/BTTV/FFZ emotes rendered (November 20, 2026). The OBS overlay leaves outside messages out.
- **Moderation on S.V.E.R:** banned words and the link rule decide whether an outside message is shown; owners and moderators can hide a message and mute a sender for this stream or permanently (`outside_chat_mutes`, logged in the channel moderation log), and the channel's mutes are listed in Studio (per-stream mutes only while that stream lasts) under the name taken from the sender's newest message when muted, which the mute keeps after their messages expire. A hide or clear hides every match but sends live deletes only for the newest 200 (open chats hold 100). Messages arriving while the S.V.E.R broadcast isn't live or reconnecting are dropped, and a subscription the platform didn't confirm removing at the end of a stream stays listed and is removed again on the next pass; the account goes idle once none is left. A delete on Twitch hides the message here; a ban or timeout there hides that chatter's messages, and /clear hides them all.
- **Replies:** the owner's "Reply on Twitch" posts with Helix Send Chat Message as their own account (`POST /api/me/linked-chat/reply`, 20 per 30 seconds); Twitch's refusal reason is shown. Without a message to reply to, the composer's "Also post on" choice (default "S.V.E.R only", listing the connected platforms) posts the next message there instead (November 20, 2026). The reply comes back through EventSub like any message.
- **Connection notice (October 17, 2026):** the streamer's own chat view (channel page, pop-out and OBS dock, never the overlay) shows a notice while an enabled platform is reconnecting or needs linking again, or is connecting with a reason (such as YouTube waiting for the stream), with a link to Linked chat settings; shared co-stream chat shows it too. It reads `GET /api/me/linked-chat/status` every 30 seconds. That endpoint and Studio derive two more states as `reconnecting` without storing them (audit, November 2026): a platform S.V.E.R switched off reads "Paused by S.V.E.R for now.", and a Twitch link Twitch hasn't verified within 60 seconds reads "Twitch hasn't confirmed your chat yet." Chat still arriving never clears "Needs linking again"; only linking again does.
- **Reports (October 17, 2026):** signed-in viewers report an outside message to staff like any chat message (report target `outside_message`, migration 0122). The snapshot keeps the platform, sender and text past the 7-day expiry. The sender isn't a S.V.E.R account, so the channel stands as the owner: staff remove the message (hidden on S.V.E.R for everyone) or dismiss, and a strike or restriction is refused. The bot's lines are the channel's own and aren't reportable this way.
- **Tests:** `tests/streams/linked_chat.rs` (signature, challenge, dedupe, counts unchanged, banned words, platform delete, hide, mute and unmute, tokens never returned, unlink, status written only when it changes, the status endpoint with its derived paused and unconfirmed states, revoked staying revoked, nothing shown while offline, a mute's name outliving the messages, a clear of over 200 rows, reports and staff removal).
### Linked chat as built (October 23, 2026): Kick

- **App:** the legacy S.V.E.R Kick app (`KICK_CLIENT_ID`, `KICK_CLIENT_SECRET`, `KICK_REDIRECT_URI`), the same one Kick sign-in and the Discord bot's Kick alerts use. In Kick's developer settings it allows reading user and channel information, writing to chat and subscribing to events, with webhooks on and pointed at `https://sver.tv/api/integrations/kick/webhook` (Kick has one webhook URL per app). Its redirect URL is `https://sver.tv/api/auth/oauth/kick/callback`.
- **Linking:** asks for `user:read chat:write events:subscribe` (OAuth 2.1 with PKCE). The identity is the Kick user; their numeric user ID is the subject.
- **Receiving:** when the S.V.E.R broadcast goes LIVE, the supervisor subscribes `chat.message.sent` and `moderation.banned` for the channel with the app token, and removes the subscriptions when it ends (not during RECONNECTING). A refused subscription shows "Needs linking again"; a failed one retries every 30 seconds with "Kick chat disconnected, reconnecting". Each delivery to `POST /api/integrations/kick/webhook` is checked against Kick's RSA signature (PKCS#1 v1.5, SHA-256 over `id.timestamp.body`) with Kick's public key, fetched from Kick and refetched when a signature fails (at most once a minute), and refused if older than 10 minutes. Kick emotes (`[emote:ID:NAME]`) show as their names. Roles: the broadcaster, moderators and subscribers.
- **Moderation:** a ban or timeout on Kick hides that person's messages here. Kick doesn't report single message deletes, so those stay until a S.V.E.R moderator hides them.
- **Replies:** "Reply on Kick" posts as the streamer's account (`POST /public/v1/chat`, threaded to the message), up to S.V.E.R's 500 characters.
- **Unlinking** removes the subscriptions and revokes the token at Kick.
- **Tests:** `tests/streams/kick_chat.rs` against a fake Kick with a key made for the test (only signed, fresh deliveries get in; subscribe on live and unsubscribe on end; roles and emote names; a ban hiding messages; a threaded reply; a failed unsubscribe kept and retried, with nothing shown meanwhile; unlink revoking).

### Linked chat as built (October 23, 2026): YouTube

- **App:** its own Google Cloud project ("Youtube Chat"), not the Google sign-in one, so the YouTube scope's verification never puts Google sign-in at risk. `YOUTUBE_CLIENT_ID` and `YOUTUBE_CLIENT_SECRET` turn it on; the callback is `https://sver.tv/api/auth/oauth/youtube/callback`. The `youtube` provider accepts only the `chat` intent and is never offered for sign-in.
- **Linking:** asks for `https://www.googleapis.com/auth/youtube` (the one scope that both reads live chat and posts to it), with offline access for a refresh token. Google lets people untick a permission, so linking is refused without it. The linked identity is the YouTube channel (`channels?mine=true`): its ID is the subject, its `@handle` (or title) the handle. A Google account without a channel is told to choose the one its channel is on.
- **Verification:** until Google verifies the scope, the project stays in Testing: only its listed test users (up to 100) can link, and Google expires their access after 7 days, which shows "Needs linking again". Verification needs a demo video of linking, chat showing, a reply, a YouTube delete and ban, and unlinking.
- **Receiving:** YouTube has no chat webhooks, so the supervisor polls. While the S.V.E.R broadcast is live it finds the streamer's active YouTube broadcast (`liveBroadcasts?broadcastStatus=active`, "Waiting for your YouTube stream to go live" until there is one, checked every 30 seconds) and reads its chat (`liveChat/messages`) page by page at the interval YouTube asks for, never faster than `YOUTUBE_POLL_SECONDS` (default 10). The chat ID, page token and next read time are stored (migration 0144), so a restart resumes where it left off. Messages and Super Chats show; memberships, polls and stickers don't. Roles: chat owner = broadcaster, moderator, member (shown as "YouTube member").
- **Moderation:** a message deleted on YouTube is hidden here; a ban or timeout there hides that person's messages here. S.V.E.R hides and mutes work as for Twitch.
- **Replies:** "Reply on YouTube" posts with `liveChatMessages.insert` as the streamer's channel. YouTube has no reply threads, so a reply to someone starts with `@their name`; YouTube's 200-character limit applies.
- **Quota:** the project has YouTube's default 10,000 units a day. Every streamer shares it. Each chat read costs about 5 units, so one streamer read every 10 seconds uses about 1,800 an hour (the whole day's quota in about 5.5 hours); a reply costs about 50, so each streamer gets at most 20 YouTube replies an hour (about 1,000 units; on top of the 20-per-30-seconds reply limit), with a notice naming YouTube's daily limit past that. When the quota runs out, YouTube chat pauses with "YouTube's daily chat limit for S.V.E.R ran out" and tries again every 15 minutes (it resets at midnight Pacific). Raising it means Google's quota extension form, after verification.
- **Unlinking** deletes the tokens and revokes the grant at Google.
- **Weekly check (December 29, 2026, migration 0244):** YouTube's developer policies allow keeping a channel's details for at most 30 days without refreshing them, and want them deleted after access is taken back. Every linked YouTube channel is confirmed once a week (`channels?mine=true`, 1 unit), live or not, and its handle refreshed. Only Google's `invalid_grant` ends a link; its other refusals (rate limits, a problem with the app's keys) are retried. If Google says the access ended, or the account no longer has that channel, the link shows "Needs linking again" and is deleted 7 days later. The linking screen and the Terms carry the YouTube Terms of Service notice those policies ask for.
- **Tests:** `tests/streams/youtube_chat.rs` against a fake Google (chat-only provider, the scope check, finding the chat, paging, roles, deletes and bans, a reply, the 21st YouTube reply in an hour refused before reaching Google, the broadcast ending, the quota notice, the S.V.E.R stream ending, unlink revoking).
- **Twitch app settings (for activation):** the existing Twitch sign-in app needs no new redirect; the EventSub callback is `https://sver.tv/api/integrations/twitch/eventsub`.

### Done when (Linked chat)

A streamer links Twitch, YouTube and Kick; while they're live, messages from each appear in S.V.E.R chat within a few seconds, each with its platform badge; the streamer replies to each platform from S.V.E.R and the reply appears there; moderators hide and mute outside users on S.V.E.R; disconnects and quota limits show a notice and recover; outside messages provably don't affect viewer counts, Valor, influence, MAGNet or integrity; unlinking deletes the tokens.
