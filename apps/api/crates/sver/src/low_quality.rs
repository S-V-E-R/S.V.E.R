//! The 480p option (docs/LIVE_STREAMS.md "480p option", Joe's decision of December 12, 2026):
//! while someone watches a channel that goes live above 540p, one FFmpeg re-encodes it to 480p and
//! publishes that back to the media server as `{public_id}_480`, so viewers on slow connections
//! can choose it. The source stream itself is still only transmuxed. Off unless
//! `LOW_QUALITY_SOURCE` is set; `LOW_QUALITY_MAX` caps how many run at once, because each one
//! uses about a CPU core.
use crate::{App, Result, security as sec};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use tokio::process::{Child, Command};

/// Appended to a broadcast's public id to name its 480p rendition on the media server.
pub const SUFFIX: &str = "_480";
/// An encode that stays up this long counts as healthy, and its failure count resets.
const LIVE_AFTER: Duration = Duration::from_secs(15);
/// How long an encode runs before players are offered it, so its first segments exist.
const READY_AFTER: Duration = Duration::from_secs(8);

struct Encode {
    child: Child,
    public_id: String,
    started: Instant,
}
#[derive(Default)]
struct Supervisor {
    /// Broadcast id → its running encode.
    encodes: HashMap<String, Encode>,
    /// Broadcast id → (don't start before, failures in a row).
    waits: HashMap<String, (Instant, u32)>,
}
static SUPERVISOR: LazyLock<Mutex<Supervisor>> = LazyLock::new(Mutex::default);
/// The key encodes publish with. Made fresh each time the API starts and never stored or logged;
/// the publish hook accepts a rendition only with it (`accepts`).
static KEY: LazyLock<String> = LazyLock::new(sec::token);

/// Where encodes pull from and publish to: the media server's local RTMP app
/// (`rtmp://127.0.0.1:1936/rebuild`). Unset turns the 480p option off.
pub fn source() -> Option<String> {
    std::env::var("LOW_QUALITY_SOURCE")
        .ok()
        .map(|s| s.trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
}
/// The most encodes at once (`LOW_QUALITY_MAX`, default 2). ponytail: a count, not measured CPU;
/// set it from a CPU test on the media server, and meter load if stream sizes vary a lot.
fn capacity() -> usize {
    std::env::var("LOW_QUALITY_MAX")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2)
}

/// The rendition's stream name for a broadcast's public id.
pub fn rendition(public_id: &str) -> String {
    format!("{public_id}{SUFFIX}")
}
/// The broadcast public id a rendition's stream name belongs to; None for any other stream.
pub fn base(stream: &str) -> Option<&str> {
    stream.strip_suffix(SUFFIX).filter(|id| !id.is_empty())
}
/// Whether the media server may accept `stream` (a rendition) published with `param`: it carries
/// this process's key exactly once, and an encode for that broadcast is running here.
pub fn accepts(stream: &str, param: &str) -> bool {
    let Some(public_id) = base(stream) else {
        return false;
    };
    let keys: Vec<_> = url::form_urlencoded::parse(param.trim_start_matches('?').as_bytes())
        .filter(|(k, _)| k == "key")
        .map(|(_, v)| v.to_string())
        .collect();
    // Digests compared, so the comparison time says nothing about the key.
    keys.len() == 1
        && sec::digest(&keys[0]) == sec::digest(&KEY)
        && SUPERVISOR
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .encodes
            .values()
            .any(|e| e.public_id == public_id)
}
/// Whether players may be offered the 480p rendition of `public_id` now.
pub fn ready(public_id: &str) -> bool {
    let mut s = SUPERVISOR.lock().unwrap_or_else(|e| e.into_inner());
    s.encodes.values_mut().any(|e| {
        e.public_id == public_id
            && e.started.elapsed() >= READY_AFTER
            && matches!(e.child.try_wait(), Ok(None))
    })
}
/// Seconds to wait after an encode exits, and the failures so far.
fn after_exit(ran: Duration, failures: u32) -> (u64, u32) {
    let failures = if ran >= LIVE_AFTER { 1 } else { failures + 1 };
    (2u64.pow(failures.min(6)).min(60), failures)
}

/// Every few seconds: start encodes for live broadcasts that someone is watching, notice exits,
/// back off, and stop encodes no longer wanted. Oldest broadcast first, so a running encode keeps
/// its place; nothing about audience size or money decides who gets one.
pub async fn tick(app: &App, source: &str) -> Result<()> {
    // Above 540p only (the source height the media server reports), never the 24/7 Plays channel,
    // and only with a viewer in the last two minutes. Staff can switch it off.
    let wanted: Vec<(String, String)> = sqlx::query_as("SELECT b.id,b.public_id FROM broadcasts b
        WHERE b.state='LIVE' AND jsonb_typeof(b.health->'height')='number' AND (b.health->>'height')::numeric>540
        AND NOT EXISTS(SELECT 1 FROM plays_runtime p WHERE p.enabled AND p.channel_id=b.owner_id)
        AND EXISTS(SELECT 1 FROM playback_leases l WHERE l.broadcast_id=b.id AND l.expires_at>now()-interval '2 minutes')
        AND NOT EXISTS(SELECT 1 FROM feature_switches WHERE name='low_quality' AND off)
        ORDER BY b.started_at,b.id")
        .fetch_all(&app.db)
        .await?;
    let mut s = SUPERVISOR.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let ids: Vec<String> = s.encodes.keys().cloned().collect();
    for id in ids {
        if !wanted.iter().any(|w| w.0 == id) {
            s.encodes.remove(&id); // kill_on_drop ends the process
            continue;
        }
        let encode = s.encodes.get_mut(&id).expect("listed");
        match encode.child.try_wait() {
            Ok(None) => {
                if encode.started.elapsed() >= LIVE_AFTER {
                    s.waits.remove(&id);
                }
            }
            _ => {
                let ran = encode.started.elapsed();
                s.encodes.remove(&id);
                let failures = s.waits.get(&id).map_or(0, |w| w.1);
                let (wait, failures) = after_exit(ran, failures);
                s.waits
                    .insert(id, (now + Duration::from_secs(wait), failures));
            }
        }
    }
    s.waits.retain(|id, _| wanted.iter().any(|w| &w.0 == id));
    for (id, public_id) in &wanted {
        if s.encodes.contains_key(id) || s.waits.get(id).is_some_and(|w| w.0 > now) {
            continue;
        }
        if s.encodes.len() >= capacity() {
            break;
        }
        // 480 lines high, at most 30 frames a second, a keyframe every second (HLS segments are one
        // second, and WebRTC players join on a keyframe), no B-frames (WebRTC can't carry them).
        // Audio is copied. Output goes nowhere: the publish URL holds the key.
        let child = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "quiet", "-nostdin"])
            .args(["-rw_timeout", "15000000", "-i"])
            .arg(format!("{source}/{public_id}"))
            .args(["-map", "0:v:0", "-map", "0:a:0?"])
            .args(["-vf", "scale=-2:480", "-fpsmax", "30"])
            .args([
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-tune",
                "zerolatency",
            ])
            .args(["-profile:v", "main", "-pix_fmt", "yuv420p", "-threads", "2"])
            .args(["-b:v", "1200k", "-maxrate", "1400k", "-bufsize", "2400k"])
            .args(["-force_key_frames", "expr:gte(t,n_forced*1)", "-bf", "0"])
            .args([
                "-c:a",
                "copy",
                "-f",
                "flv",
                "-flvflags",
                "no_duration_filesize",
            ])
            .args(["-rw_timeout", "15000000"])
            .arg(format!("{source}/{}?key={}", rendition(public_id), *KEY))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn();
        match child {
            Ok(child) => {
                s.encodes.insert(
                    id.clone(),
                    Encode {
                        child,
                        public_id: public_id.clone(),
                        started: now,
                    },
                );
            }
            Err(_) => {
                let failures = s.waits.get(id).map_or(0, |w| w.1);
                let (wait, failures) = after_exit(Duration::ZERO, failures);
                s.waits
                    .insert(id.clone(), (now + Duration::from_secs(wait), failures));
                eprintln!("low_quality_event=start outcome=retry");
            }
        }
    }
    Ok(())
}
/// Running encodes (for tests and the operations check).
pub fn running() -> usize {
    SUPERVISOR
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .encodes
        .len()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renditions_name_their_broadcast() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(rendition(id), format!("{id}_480"));
        assert_eq!(base(&rendition(id)), Some(id));
        assert_eq!(base(id), None);
        assert_eq!(base("_480"), None);
    }
    #[test]
    fn a_rendition_needs_the_key_and_a_running_encode() {
        let id = "0123456789abcdef0123456789abcdef";
        let param = format!("?key={}", *KEY);
        // Nothing is encoding this broadcast, so even the right key is refused.
        assert!(!accepts(&rendition(id), &param));
        assert!(!accepts(&rendition(id), "?key=wrong"));
        assert!(!accepts(id, &param), "only renditions");
        assert!(
            !accepts(&rendition(id), &format!("{param}&key={}", *KEY)),
            "one key only"
        );
    }
    #[test]
    fn failures_back_off_and_reset() {
        let quick = Duration::from_secs(1);
        assert_eq!(after_exit(quick, 0), (2, 1));
        assert_eq!(after_exit(quick, 1), (4, 2));
        assert_eq!(after_exit(quick, 9), (60, 10));
        assert_eq!(after_exit(Duration::from_secs(600), 5), (2, 1));
    }
}
