//! Measured OBS settings for Studio (docs/LIVE_STREAMS.md "Metadata, categories and OBS health"),
//! read from the stream's own HLS output without re-encoding anything:
//! - keyframe interval: SRS cuts a segment only at a keyframe once a second has passed
//!   (`hls_fragment 1`, `hls_wait_keyframe on`), so the median segment length is the keyframe
//!   interval whenever it is a second or more;
//! - B-frames: video frames are reordered exactly when a PES timestamp's DTS differs from its PTS.
use crate::{App, profiles::Res};
use chrono::{DateTime, Utc};
use serde_json::json;

/// Above this, Studio warns (the OBS baseline is a one-second keyframe interval).
const KEYFRAME_WARNING_SECONDS: f64 = 2.0;
/// Bounded downloads: a playlist and one segment of our own one-second output.
const PLAYLIST_LIMIT: usize = 64 * 1024;
const SEGMENT_LIMIT: usize = 16 * 1024 * 1024;

/// `#EXTINF` durations and segment URIs, in playlist order.
pub fn segments(playlist: &str) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    let mut duration = None;
    for line in playlist.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            duration = rest
                .split(',')
                .next()
                .and_then(|d| d.trim().parse::<f64>().ok());
        } else if !line.is_empty()
            && !line.starts_with('#')
            && let Some(d) = duration.take().filter(|d| d.is_finite() && *d > 0.0)
        {
            out.push((d, line.to_string()));
        }
    }
    out
}
/// Whether a segment was cut since this connection started: after a drop the playlist can still end
/// in the old one's. The media server names them `[stream]-[time in ms]-[seq].ts`.
fn cut_since(uri: &str, started: DateTime<Utc>) -> bool {
    uri.rsplit('-')
        .nth(1)
        .and_then(|ms| ms.parse::<i64>().ok())
        .is_none_or(|ms| ms >= started.timestamp_millis())
}
/// The median segment length, rounded to a tenth of a second.
pub fn keyframe_seconds(segments: &[(f64, String)]) -> Option<f64> {
    let mut lengths: Vec<f64> = segments.iter().map(|s| s.0).collect();
    if lengths.is_empty() {
        return None;
    }
    lengths.sort_by(f64::total_cmp);
    Some((lengths[lengths.len() / 2] * 10.0).round() / 10.0)
}

fn timestamp(b: &[u8]) -> u64 {
    ((u64::from(b[0]) >> 1) & 7) << 30
        | u64::from(b[1]) << 22
        | (u64::from(b[2]) >> 1) << 15
        | u64::from(b[3]) << 7
        | u64::from(b[4]) >> 1
}
/// Whether an MPEG-TS segment's H.264 video is reordered (B-frames); None without video PES.
/// Reordering means a PTS earlier than the one before it in decode order. A DTS that merely
/// differs from its PTS is not enough: AMD's encoder offsets DTS with B-frames off.
pub fn b_frames(ts: &[u8]) -> Option<bool> {
    let (mut pmt, mut video, mut seen, mut last) = (None, None, false, None::<u64>);
    for packet in ts.as_chunks::<188>().0 {
        if packet[0] != 0x47 {
            return None;
        }
        let start = packet[1] & 0x40 != 0;
        let pid = (u16::from(packet[1] & 0x1f) << 8) | u16::from(packet[2]);
        let mut i = 4;
        match (packet[3] >> 4) & 3 {
            1 => {}
            3 => i += 1 + usize::from(packet[4]),
            _ => continue,
        }
        if !start || i >= 188 {
            continue;
        }
        let payload = &packet[i..];
        if pid == 0 || Some(pid) == pmt {
            // PSI: skip the pointer field; the table follows.
            let Some(t) = payload.get(1 + usize::from(payload[0])..) else {
                continue;
            };
            if t.len() < 12 {
                continue;
            }
            if pid == 0 {
                pmt = Some((u16::from(t[10] & 0x1f) << 8) | u16::from(t[11]));
                continue;
            }
            let section = (usize::from(t[1] & 0x0f) << 8) | usize::from(t[2]);
            let end = (3 + section).saturating_sub(4).min(t.len());
            let mut j = 12 + ((usize::from(t[10] & 0x0f) << 8) | usize::from(t[11]));
            while j + 5 <= end {
                if t[j] == 0x1b && video.is_none() {
                    video = Some((u16::from(t[j + 1] & 0x1f) << 8) | u16::from(t[j + 2]));
                }
                j += 5 + ((usize::from(t[j + 3] & 0x0f) << 8) | usize::from(t[j + 4]));
            }
        } else if Some(pid) == video && payload.len() >= 19 && payload[..3] == [0, 0, 1] {
            seen = true;
            if payload[7] >> 6 >= 2 {
                let pts = timestamp(&payload[9..14]);
                // 33-bit clock: "earlier" is less than half the range behind, so a wrap isn't one.
                if last.is_some_and(|l| {
                    (1..1 << 32).contains(&(l.wrapping_sub(pts) & ((1 << 33) - 1)))
                }) {
                    return Some(true);
                }
                last = Some(pts);
            }
        }
    }
    seen.then_some(false)
}

async fn fetch(app: &App, url: &str, limit: usize) -> Option<Vec<u8>> {
    let mut request = app.http.get(url);
    if let Some(secret) = &app.config.playback.origin_secret {
        request = request.header("x-sver-origin", secret);
    }
    let mut response = request.send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > limit {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

/// Every 30 seconds per live broadcast, measure its HLS output and merge the result into health.
pub async fn tick(app: &App) -> Res<()> {
    let Some(base) = app.config.playback.hls_url.clone() else {
        return Ok(());
    };
    // ponytail: one playlist and one segment fetch per live stream every 30 seconds; sample
    // fewer streams per pass if hundreds broadcast at once.
    let due: Vec<(String, String, DateTime<Utc>)> = sqlx::query_as("SELECT id,public_id,publisher_started_at FROM broadcasts WHERE state='LIVE' AND coalesce((health->>'probed_at')::timestamptz<now()-interval '30 seconds',true) LIMIT 20")
        .fetch_all(&app.db)
        .await?;
    for (id, public_id, started) in due {
        let playlist_url = format!("{base}/{public_id}.m3u8");
        let playlist = fetch(app, &playlist_url, PLAYLIST_LIMIT)
            .await
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default();
        let mut list = segments(&playlist);
        list.retain(|(_, uri)| cut_since(uri, started));
        let keyframes = keyframe_seconds(&list);
        let mut reordered = None;
        let mut captioned = false;
        if let Some((_, uri)) = list.last()
            && let Ok(url) = url::Url::parse(&playlist_url).and_then(|p| p.join(uri))
            && let Some(ts) = fetch(app, url.as_str(), SEGMENT_LIMIT).await
        {
            reordered = b_frames(&ts);
            captioned = captions(&ts);
            thumbnail(app, &id, ts).await?;
        }
        let mut measured = json!({"keyframe_seconds":keyframes,"b_frames":reordered,
            "keyframe_warning":keyframes.is_some_and(|k|k>KEYFRAME_WARNING_SECONDS),"probed_at":chrono::Utc::now()});
        // Sticky for the broadcast: OBS sends caption data only while there is text to show.
        if captioned {
            measured["captions"] = json!(true);
        }
        // Sticky too: one failed fetch (null) must not flip viewers back to WebRTC (playback::live).
        // Turning B-frames off takes a reconnect, so only a connection's first measurement (or one
        // right after a failed fetch) may clear it.
        if reordered == Some(true) {
            measured["b_frames_seen"] = json!(true);
        }
        sqlx::query("UPDATE broadcasts SET health=CASE WHEN $3 AND health->>'b_frames' IS NULL THEN health-'b_frames_seen' ELSE health END||$2 WHERE id=$1 AND state='LIVE'")
            .bind(&id)
            .bind(measured)
            .bind(reordered == Some(false))
            .execute(&app.db)
            .await?;
    }
    Ok(())
}

/// Closed captions in the video (docs/COMMUNITY.md "Live captions from OBS"): OBS carries them as
/// ATSC A/53 caption data in H.264 SEI, registered user data with the whole T.35 header (US, ATSC,
/// "GA94", cc_data). "GA94" alone turns up by chance in compressed video (1 in 54 matches in a real
/// captioned stream), and the flag sticks for the broadcast, so a 24/7 stream would always show CC.
pub fn captions(ts: &[u8]) -> bool {
    ts.windows(CAPTION_SIGNATURE.len())
        .any(|w| w == CAPTION_SIGNATURE)
}
const CAPTION_SIGNATURE: &[u8] = &[0xb5, 0x00, 0x31, b'G', b'A', b'9', b'4', 0x03];

/// The most representative of a segment's first 30 frames (FFmpeg's `thumbnail` filter, after
/// scaling so it buffers small frames) as a 640-pixel-wide WebP. The first frame alone is often a
/// fade or a game's black transition, and a still stays on every card for a minute. The stream
/// itself is never altered.
pub async fn snapshot(ts: Vec<u8>) -> Option<Vec<u8>> {
    let out = frames(
        ts,
        1,
        &[
            "-vf",
            "scale=640:-2,thumbnail=30",
            "-c:v",
            "libwebp",
            "-quality",
            "70",
            "-f",
            // The WebP muxer needs seeking to finish its RIFF header; stdout cannot seek.
            "image2pipe",
            "pipe:1",
        ],
    )
    .await?;
    (out.len() > 32 && out.len() < 2_000_000).then_some(out)
}
/// One frame's area `[x0, y0, x1, y1]` (fractions of the frame), cut at the stream's own
/// resolution and scaled to `width`×`height` raw RGB: small HUD text the 640-pixel still loses.
pub async fn region(ts: Vec<u8>, area: [f32; 4], width: u32, height: u32) -> Option<Vec<u8>> {
    let [x0, y0, x1, y1] = area;
    let filter = format!(
        "crop=iw*{}:ih*{}:iw*{x0}:ih*{y0},scale={width}:{height}",
        x1 - x0,
        y1 - y0
    );
    let out = frames(
        ts,
        1,
        &[
            "-vf", &filter, "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1",
        ],
    )
    .await?;
    (out.len() == (width * height * 3) as usize).then_some(out)
}
/// How much of the picture inside `area` changes during a segment, 0 to 1, in the quarter of it
/// that changes least: a game moves everywhere, while a still picture of one with a webcam, a chat
/// box or a scrolling strip over it stays still in at least one quarter.
pub async fn moving(ts: Vec<u8>, area: [f32; 4]) -> Option<f64> {
    const W: usize = 32;
    const H: usize = 18;
    const CELLS: usize = W * H;
    let [x0, y0, x1, y1] = area;
    let filter = format!(
        "crop=iw*{}:ih*{}:iw*{x0}:ih*{y0},fps=2,scale=32:18:flags=area",
        x1 - x0,
        y1 - y0
    );
    let out = frames(
        ts,
        4,
        &[
            "-vf", &filter, "-pix_fmt", "gray", "-f", "rawvideo", "pipe:1",
        ],
    )
    .await?;
    let (first, later) = out.as_chunks::<CELLS>().0.split_first()?;
    let mut changed = [0u32; 4];
    for i in (0..CELLS).filter(|&i| later.iter().any(|f| f[i].abs_diff(first[i]) > 6)) {
        changed[i / W / (H / 2) * 2 + i % W / (W / 2)] += 1;
    }
    let least = changed.into_iter().min()?;
    Some(f64::from(least) / (CELLS / 4) as f64)
}
async fn frames(ts: Vec<u8>, count: u32, output: &[&str]) -> Option<Vec<u8>> {
    use tokio::io::AsyncWriteExt;
    let mut child = tokio::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            "pipe:0",
            "-frames:v",
            &count.to_string(),
        ])
        .args(output)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    // ffmpeg may stop reading after the last frame it needs; a broken pipe then is fine.
    let feed = tokio::spawn(async move {
        let _ = stdin.write_all(&ts).await;
    });
    let output = tokio::time::timeout(std::time::Duration::from_secs(10), child.wait_with_output())
        .await
        .ok()?
        .ok()?;
    let _ = feed.await;
    output.status.success().then_some(output.stdout)
}
/// About once a minute per live stream: a fresh still for discovery cards. Each still gets a new
/// key (immutable caching) and the previous one is deleted.
async fn thumbnail(app: &App, broadcast: &str, ts: Vec<u8>) -> Res<()> {
    let due: bool = sqlx::query_scalar("SELECT coalesce(thumbnail_at<now()-interval '55 seconds',true) FROM broadcasts WHERE id=$1 AND state='LIVE'")
        .bind(broadcast)
        .fetch_optional(&app.db)
        .await?
        .unwrap_or(false);
    if !due || !app.config.media.storage.available() {
        return Ok(());
    }
    let Some(image) = snapshot(ts).await else {
        return Ok(());
    };
    // Game detection (opted-in channels only) never fails the still itself.
    if crate::streams::detect::still(app, broadcast, &image)
        .await
        .is_err()
    {
        eprintln!("detect_event=check outcome=retry");
    }
    let key = format!("thumbs/{broadcast}/{}.webp", chrono::Utc::now().timestamp());
    if app
        .config
        .media
        .storage
        .put(&app.http, &key, image)
        .await
        .is_err()
    {
        return Ok(());
    }
    let previous: Option<Option<String>> = sqlx::query_scalar("UPDATE broadcasts b SET thumbnail_key=$2,thumbnail_at=now() FROM (SELECT thumbnail_key FROM broadcasts WHERE id=$1 FOR UPDATE) old WHERE b.id=$1 AND b.state='LIVE' RETURNING old.thumbnail_key")
        .bind(broadcast)
        .bind(&key)
        .fetch_optional(&app.db)
        .await?;
    match previous {
        // The stream ended meanwhile: don't keep a still for it.
        None => {
            let _ = app.config.media.storage.delete(&app.http, &key).await;
        }
        Some(Some(old)) => {
            let _ = app.config.media.storage.delete(&app.http, &old).await;
        }
        Some(None) => {}
    }
    Ok(())
}
/// Ended streams keep no still (also covers a stopped or removed stream).
pub async fn sweep_thumbnails(app: &App) -> Res<()> {
    let keys: Vec<(String, String)> = sqlx::query_as("SELECT id,thumbnail_key FROM broadcasts WHERE state='ENDED' AND thumbnail_key IS NOT NULL LIMIT 50")
        .fetch_all(&app.db)
        .await?;
    for (id, key) in keys {
        if app
            .config
            .media
            .storage
            .delete(&app.http, &key)
            .await
            .is_ok()
        {
            sqlx::query(
                "UPDATE broadcasts SET thumbnail_key=NULL WHERE id=$1 AND thumbnail_key=$2",
            )
            .bind(&id)
            .bind(&key)
            .execute(&app.db)
            .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_segments_the_media_server_dated_earlier_are_skipped() {
        let started = DateTime::from_timestamp_millis(1_000).unwrap();
        assert!(!cut_since("abc-999-7.ts", started));
        assert!(cut_since("abc-1000-8.ts", started));
        assert!(cut_since("now.ts", started), "a name without a time");
    }
    #[tokio::test]
    async fn a_still_picture_does_not_move() {
        let segment = |graph: &str| {
            let out = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-filter_complex", graph, "-t", "2"])
                .args(["-c:v", "libx264", "-f", "mpegts", "pipe:1"])
                .output()
                .unwrap();
            assert!(out.status.success());
            out.stdout
        };
        const ALL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
        let still = "mandelbrot=s=1280x720:r=30,trim=end_frame=1,loop=-1:1,setpts=N/30/TB";
        let needed = crate::magnet::Tuning::default().moving_share;
        assert_eq!(moving(segment(still), ALL).await, Some(0.0));
        // A large webcam and a moving strip over the still don't make it a game.
        let overlaid = format!(
            "{still}[a];testsrc2=s=512x288:r=30,hue=H=2*PI*t[b];testsrc2=s=1280x60:r=30,hue=H=2*PI*t[c];[a][b]overlay=0:432:shortest=1[d];[d][c]overlay=0:660:shortest=1"
        );
        assert!(moving(segment(&overlaid), ALL).await.unwrap() < needed);
        let game = "testsrc2=s=1280x720:r=30,hue=H=2*PI*t";
        assert!(moving(segment(game), ALL).await.unwrap() >= needed);
        assert_eq!(moving(b"not a segment".to_vec(), ALL).await, None);
    }

    #[tokio::test]
    #[ignore = "requires ffmpeg with libwebp; run explicitly with --ignored"]
    async fn snapshot_encodes_large_webp_to_pipe() {
        // A detailed frame exceeds FFmpeg's output buffer, exposing muxers that need to seek.
        let mut input = b"P6\n640 576\n255\n".to_vec();
        let mut seed = 1u32;
        for _ in 0..640 * 576 * 3 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            input.push((seed >> 24) as u8);
        }
        let webp = snapshot(input).await.expect("ffmpeg snapshot");
        assert!(webp.len() > 32 * 1024, "must exceed the output buffer");
        assert_eq!(
            u32::from_le_bytes(webp[4..8].try_into().unwrap()) as usize,
            webp.len() - 8,
            "WebP RIFF length must be complete on a non-seekable pipe"
        );
        let decoded = image::load_from_memory(&webp).expect("valid WebP");
        assert_eq!((decoded.width(), decoded.height()), (640, 576));
    }

    #[tokio::test]
    #[ignore = "requires ffmpeg with libwebp; run explicitly with --ignored"]
    async fn snapshot_skips_a_dark_opening() {
        // A segment that opens on a game's black transition (10 frames) before the scene (20).
        let frame = |shade: u8| {
            let mut f = b"P6\n64 36\n255\n".to_vec();
            f.resize(f.len() + 64 * 36 * 3, shade);
            f
        };
        let mut input = Vec::new();
        for i in 0..30 {
            input.extend(frame(if i < 10 { 0x18 } else { 0xf8 }));
        }
        let webp = snapshot(input).await.expect("ffmpeg snapshot");
        let still = image::load_from_memory(&webp)
            .expect("valid WebP")
            .to_rgb8();
        assert!(
            still.get_pixel(10, 10)[0] > 0x80,
            "the still must be the scene, not the black opening"
        );
    }

    fn packet(pid: u16, start: bool, payload: &[u8]) -> Vec<u8> {
        let mut p = vec![
            0x47,
            (if start { 0x40 } else { 0 }) | (pid >> 8) as u8,
            pid as u8,
            0x10,
        ];
        p.extend_from_slice(payload);
        p.resize(188, 0xff);
        p
    }
    fn ts_bytes(value: u64, marker: u8) -> [u8; 5] {
        [
            (marker << 4) | (((value >> 30) as u8 & 7) << 1) | 1,
            (value >> 22) as u8,
            ((value >> 14) as u8 & 0xfe) | 1,
            (value >> 7) as u8,
            ((value << 1) as u8) | 1,
        ]
    }
    /// PAT -> PMT on 0x1000 -> H.264 on 0x100, then one PES per (pts, dts) frame.
    fn segment(frames: &[(u64, Option<u64>)]) -> Vec<u8> {
        let mut out = packet(
            0,
            true,
            &[
                0, 0x00, 0xb0, 13, 0, 1, 0xc1, 0, 0, 0, 1, 0xf0, 0x00, 0, 0, 0, 0,
            ],
        );
        out.extend(packet(
            0x1000,
            true,
            &[
                0, 0x02, 0xb0, 18, 0, 1, 0xc1, 0, 0, 0xe1, 0x00, 0xf0, 0, 0x1b, 0xe1, 0x00, 0xf0,
                0, 0, 0, 0, 0,
            ],
        ));
        for (pts, dts) in frames {
            let mut pes = vec![0, 0, 1, 0xe0, 0, 0, 0x80];
            match dts {
                Some(dts) => {
                    pes.extend([0xc0, 10]);
                    pes.extend(ts_bytes(*pts, 3));
                    pes.extend(ts_bytes(*dts, 1));
                }
                None => {
                    pes.extend([0x80, 5]);
                    pes.extend(ts_bytes(*pts, 2));
                    pes.extend([0; 5]);
                }
            }
            out.extend(packet(0x100, true, &pes));
        }
        out
    }

    #[test]
    fn finds_caption_data() {
        assert!(captions(&segment_with(&[
            0, 0, 1, 6, 4, 11, 0xb5, 0, 0x31, b'G', b'A', b'9', b'4', 3
        ])));
        assert!(!captions(&segment(&[(90_000, Some(90_000))])));
        // "GA94" by chance in coded video, without the T.35 header, is not captions.
        assert!(!captions(&segment_with(&[
            0, 0, 1, 0x41, 0x9a, b'G', b'A', b'9', b'4', 3
        ])));
    }
    fn segment_with(payload: &[u8]) -> Vec<u8> {
        packet(0x100, true, payload)
    }
    #[test]
    fn measures_keyframes_and_b_frames() {
        let playlist = "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXTINF:4.004,\nrebuild/a-1.ts\n#EXTINF:3.98,\nrebuild/a-2.ts\n#EXTINF:4.0,\nrebuild/a-3.ts\n";
        let list = segments(playlist);
        assert_eq!(list.len(), 3);
        assert_eq!(list[2].1, "rebuild/a-3.ts");
        assert_eq!(keyframe_seconds(&list), Some(4.0));
        assert_eq!(keyframe_seconds(&segments("#EXTM3U\n")), None);
        // PTS rising in decode order: no reordering, even with a constant DTS offset (AMD AMF).
        assert_eq!(
            b_frames(&segment(&[(90_000, Some(90_000)), (93_000, None)])),
            Some(false)
        );
        assert_eq!(
            b_frames(&segment(&[
                (96_000, Some(90_000)),
                (99_000, Some(93_000)),
                (102_000, Some(96_000))
            ])),
            Some(false)
        );
        // I P B: the B-frame's PTS is earlier than the P before it.
        assert_eq!(
            b_frames(&segment(&[
                (93_000, Some(90_000)),
                (99_000, Some(93_000)),
                (96_000, Some(96_000))
            ])),
            Some(true)
        );
        // The 33-bit clock wrapping is not reordering.
        assert_eq!(
            b_frames(&segment(&[
                (8_589_934_000, Some(8_589_933_000)),
                (2_000, Some(1_000))
            ])),
            Some(false)
        );
        assert_eq!(b_frames(&segment(&[])), None, "no video");
        assert_eq!(b_frames(&[0u8; 188]), None, "not TS");
    }
}
