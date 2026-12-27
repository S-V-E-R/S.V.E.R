//! Automatic clip suggestions (docs/VODS_CLIPS.md "Automatic clip suggestions"). Two kinds of
//! moment, game-agnostic so they work for consoles on capture cards too:
//! - room moments: MAGNet's own signals (chat or follows well above the stream's normal), checked
//!   for every live stream rather than only when a lane features it;
//! - loud moments: a recorded segment's audio well above the stream's last 3 minutes;
//! - MW4 wins: Call of Duty: Modern Warfare 4's own VICTORY and ROUND WIN screens, recognized with
//!   the game detection model (CLIP) against labeled examples, so the clip is the fight that won it;
//! - reactions: the streamer's own voice well above how they usually talk, sent by S.V.E.R Desktop
//!   or the OBS dock, which hear the microphone apart from the game. The recording is one mix, so
//!   while either listens, loud moments in it make no clips;
//! - endgames: the last players (or squads) left in Fortnite, Warzone and Apex, one clip of how it
//!   ended.
//!
//! Each is noted in `auto_moments`, then becomes a 35-second clip that waits for the streamer's
//! approval, through the same path as MAGNet spotlights. A loud moment or a win waits for the 10
//! seconds after it, so the clip shows what happened and not only what led up to it; chat reacts
//! late, so a room moment is clipped as it stands. Streamers switch it off in Studio → Videos &
//! clips.
use super::spotlight::suggest;
use super::*;
use std::{
    collections::{HashMap, VecDeque},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

const LENGTH_MS: i64 = 35_000;
/// How much of a loud moment's or a win's clip comes after it.
pub(super) const AFTER_MS: i64 = 10_000;
/// How much longer an endgame waits after its last count: a map or menu can hide the counter.
const HIDDEN_MS: i64 = 20_000;
/// How long a moment waits for its clip's segments before it is decided with what there is.
const WAIT: &str = "90 seconds";
/// Segments in a loudness baseline: about 3 minutes of 2-second segments.
const BASELINE: usize = 90;
/// Per recording: when its last segment was measured, and its recent levels (dBFS).
type Levels = HashMap<String, (Instant, VecDeque<f32>)>;

/// Every 10 seconds with the media pass: room moments for every live stream, then clips for the
/// moments whose recording has caught up.
pub async fn tick(app: &App) -> Res<()> {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap();
        if last.is_some_and(|at| at.elapsed() < Duration::from_secs(10)) {
            return Ok(());
        }
        *last = Some(Instant::now());
    }
    let t = &app.config.magnet;
    let found = crate::magnet::candidates(&mut *app.db.acquire().await?, "global", t).await?;
    for (_, candidate, signals) in found {
        // A raid or the streamer's own flag isn't something that happened in the last 35 seconds.
        let signals = crate::magnet::Signals {
            raided_by: None,
            flagged: false,
            ..signals
        };
        let (score, reason) = signals.score(t);
        let Some(reason) = reason.filter(|_| score >= t.moment_ratio) else {
            continue;
        };
        for broadcast in &candidate.members {
            moment(app, broadcast, "room", &reason, None, None).await?;
        }
    }
    decide(app).await
}

#[derive(sqlx::FromRow)]
struct Recording {
    broadcast_id: String,
    owner_id: Option<String>,
    auto_clips: bool,
    category: Option<String>,
    detect_area: Option<Vec<f32>>,
    /// Where this segment ends in the recording.
    end_ms: Option<i64>,
}
/// Called with each recorded segment (worker SEGMENT job). Never holds up the recording: a decode
/// problem only skips the check.
pub async fn segment(app: &App, video: &str, key: &str, bytes: &[u8]) -> Res<()> {
    let row: Option<Recording> = sqlx::query_as("SELECT v.broadcast_id,v.owner_id,coalesce(s.auto_clips,true) AS auto_clips,c.name AS category,ss.detect_area,(SELECT g.start_ms+g.duration_ms FROM video_segments g WHERE g.video_id=v.id AND g.object_key=$2) AS end_ms FROM videos v LEFT JOIN video_settings s ON s.owner_id=v.owner_id LEFT JOIN stream_settings ss ON ss.owner_id=v.owner_id LEFT JOIN stream_categories c ON c.id=ss.category_id WHERE v.id=$1 AND v.kind='VOD' AND v.status='RECORDING'")
        .bind(video).bind(key).fetch_optional(&app.db).await?;
    let Some(Recording {
        broadcast_id: broadcast,
        owner_id: Some(owner),
        auto_clips,
        category,
        detect_area: area,
        end_ms,
    }) = row
    else {
        return Ok(());
    };
    // A win or an endgame is a MAGNet moment (docs/MAGNET.md "What counts as a moment") whether or
    // not clips are suggested.
    match category.as_deref() {
        Some(MW4) => {
            if let Some(title) = win_screen(bytes, area.clone()).await {
                game(app, &broadcast, title, bytes, area.as_deref()).await?;
                if auto_clips {
                    moment(app, &broadcast, "win", title, end_ms, None).await?;
                }
            }
        }
        Some(name) => {
            if let Some(counter) = super::hud::for_category(name) {
                let (left, checked) = endgame(counter, video, bytes, area.as_deref()).await;
                if let Some(left) = left {
                    let title = format!("Endgame: {left} {} left", counter.unit);
                    let moving = game(app, &broadcast, &title, bytes, area.as_deref()).await?;
                    if moving && auto_clips {
                        moment(app, &broadcast, "endgame", &title, end_ms, None).await?;
                    }
                }
                if let Some((seconds, read)) = checked
                    && counter_checked(app, counter, &owner, seconds, read)
                        .await
                        .is_err()
                {
                    eprintln!("magnet_event=counter_check outcome=skipped");
                }
            }
            // ponytail: one decode per banner position (two for League); merge the crops if
            // League streams get numerous.
            for banner in super::hud::banners_for_category(name) {
                let at = within(area.as_deref(), banner.area);
                let crop =
                    crate::probe::region(bytes.to_vec(), at, banner.width, banner.height).await;
                if let Some(title) = crop.as_deref().and_then(|c| banner.read(c)) {
                    game(app, &broadcast, title, bytes, area.as_deref()).await?;
                }
            }
            if let Some(roster) = super::hud::roster_for_category(name)
                && let Some(enemies) = clutch(roster, video, bytes, area.as_deref()).await
            {
                let title = format!("Clutch: 1 vs {enemies}");
                game(app, &broadcast, &title, bytes, area.as_deref()).await?;
            }
        }
        None => {}
    }
    if !auto_clips {
        return Ok(());
    }
    let Some(level) = loudness(bytes).await else {
        return Ok(());
    };
    let t = &app.config.videos.tuning;
    let (spike, usual) = {
        static HISTORY: LazyLock<Mutex<Levels>> = LazyLock::new(Default::default);
        let mut history = HISTORY.lock().unwrap();
        // ponytail: baselines live in this process; after a restart a stream relearns for 3 minutes.
        history.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(600));
        let (at, levels) = history
            .entry(video.to_string())
            .or_insert_with(|| (Instant::now(), VecDeque::new()));
        *at = Instant::now();
        let spike = loud(levels, level, t.auto_loud_db, t.auto_loud_floor_db);
        (spike, median(levels))
    };
    if spike {
        let levels = Some((level, usual));
        moment(app, &broadcast, "loud", "Loud moment", end_ms, levels).await?;
    }
    Ok(())
}

/// Records what a detector read as a MAGNet moment, unless the picture isn't moving: a screenshot
/// of a win or a final circle isn't one. Says whether it was moving. Public so tests can check the guard is in the way.
pub async fn game(
    app: &App,
    broadcast: &str,
    title: &str,
    bytes: &[u8],
    area: Option<&[f32]>,
) -> Res<bool> {
    let area = within(area, [0.0, 0.0, 1.0, 1.0]);
    let share = crate::probe::moving(bytes.to_vec(), area).await;
    let moving = share.is_some_and(|s| s >= app.config.magnet.moving_share);
    if moving {
        crate::magnet::game_moment(app, broadcast, title).await?;
    }
    Ok(moving)
}

const MW4: &str = "Call of Duty: Modern Warfare 4";
/// Labeled MW4 screens cut from Joe's recordings (the `mw4_screens` test writes it): per example a
/// label byte (0 anything else, 1 VICTORY, 2 ROUND WIN) and a 512-float CLIP embedding of the
/// game area. Embeddings, not pictures. Losses, mid-match scoreboards, killcams and menus are
/// labeled "other" so they outvote a near miss.
static SCREENS: &[u8] = include_bytes!("mw4_screens.bin");
const RECORD: usize = 1 + 4 * crate::streams::detect::DIM;
fn screens() -> &'static [(String, Vec<f32>)] {
    static PARSED: LazyLock<Vec<(String, Vec<f32>)>> = LazyLock::new(|| {
        SCREENS
            .as_chunks::<RECORD>()
            .0
            .iter()
            .filter_map(|r| {
                let label = ["other", "victory", "round_win"].get(usize::from(r[0]))?;
                Some((
                    label.to_string(),
                    crate::streams::detect::from_bytes(&r[1..])?,
                ))
            })
            .collect()
    });
    &PARSED
}
/// "Victory" or "Round win" when the segment's first frame is one of MW4's win screens. The frame
/// is the 640-pixel still the probe makes, cropped to the channel's learned game area if any.
async fn win_screen(bytes: &[u8], area: Option<Vec<f32>>) -> Option<&'static str> {
    use crate::streams::detect;
    if !detect::available() || screens().is_empty() {
        return None;
    }
    let still = crate::probe::snapshot(bytes.to_vec()).await?;
    let image = image::load_from_memory(&still).ok()?.to_rgb8();
    let game = detect::crop(&image, area.as_deref());
    // CLIP sees an end-of-match board but not the one word on it; losses are drawn in red.
    if red_share(&game) >= 0.05 {
        return None;
    }
    // ponytail: one embedding per 2-second segment per MW4 stream on the shared one-thread pool;
    // past a dozen MW4 streams at once, check every other segment.
    let embedding = tokio::task::spawn_blocking(move || detect::embed(&game))
        .await
        .ok()??;
    match detect::vote(screens(), &embedding)?.as_str() {
        "victory" => Some("Victory"),
        "round_win" => Some("Round win"),
        _ => None,
    }
}

/// `rect` (fractions of the game area) as fractions of the frame, inside the channel's learned game
/// area if any.
fn within(area: Option<&[f32]>, rect: [f32; 4]) -> [f32; 4] {
    let [gx0, gy0, gx1, gy1] = match area {
        Some(&[x0, y0, x1, y1]) if x1 > x0 && y1 > y0 => [x0, y0, x1, y1],
        _ => [0.0, 0.0, 1.0, 1.0],
    };
    let [x0, y0, x1, y1] = rect;
    let (w, h) = (gx1 - gx0, gy1 - gy0);
    [gx0 + x0 * w, gy0 + y0 * h, gx0 + x1 * w, gy0 + y1 * h]
}
/// Enemies alive when this segment and the one before it (within 10 seconds) both show the
/// streamer's team down to one player, so a single odd frame can't make a clutch.
async fn clutch(
    roster: &super::hud::Roster,
    video: &str,
    bytes: &[u8],
    area: Option<&[f32]>,
) -> Option<u32> {
    let at = within(area, roster.area);
    let crop = crate::probe::region(bytes.to_vec(), at, roster.width, roster.height).await;
    let enemies = crop.as_deref().and_then(|c| roster.clutch(c));
    static LAST: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);
    let mut last = LAST.lock().unwrap();
    last.retain(|_, at| at.elapsed() < Duration::from_secs(600));
    let before = match enemies {
        Some(_) => last.insert(video.to_string(), Instant::now()),
        None => last.remove(video),
    };
    enemies.filter(|_| before.is_some_and(|at| at.elapsed() < Duration::from_secs(10)))
}
/// The count when this segment shows a battle royale endgame (`hud::Endgame`), and about once a
/// minute what `counter_checked` needs. The counter is cut from the frame at full resolution, inside
/// the channel's learned game area if any.
async fn endgame(
    counter: &super::hud::Counter,
    video: &str,
    bytes: &[u8],
    area: Option<&[f32]>,
) -> (Option<u32>, Option<(f64, bool)>) {
    use super::hud::{Endgame, HEIGHT, WIDTH};
    let at = within(area, counter.area);
    // ponytail: a second decode of each 2-second segment per battle royale stream; past a few
    // dozen at once, read every other segment.
    let crop = crate::probe::region(bytes.to_vec(), at, WIDTH, HEIGHT).await;
    let count = crop.as_deref().and_then(|c| counter.read(c));
    static READS: LazyLock<Mutex<HashMap<String, (Instant, Endgame)>>> =
        LazyLock::new(Default::default);
    let mut reads = READS.lock().unwrap();
    // ponytail: in this process, like loudness baselines; after a restart one read relearns it.
    reads.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(600));
    let (at, state) = reads
        .entry(format!("{video} {}", counter.game))
        .or_insert_with(|| (Instant::now(), Endgame::default()));
    *at = Instant::now();
    let left = state.read(count, counter.endgame);
    // A segment that couldn't be decoded says nothing about the counter.
    (left, crop.and_then(|_| state.checked(Instant::now())))
}

/// How long a channel streams a game without its counter being read before it counts as evidence.
const COUNTER_LOST: f64 = 3.0 * 3600.0;
/// Keeps how long each channel has streamed a game since its counter was last read on anyone's
/// stream, and tells staff when it looks lost to a game update: 3 hours on a channel where it was
/// read before, or on two channels where it never was (one may just cover it, or play a mode without
/// it). At most once a week for each game, for as long as it goes unread. Public so tests can call it.
pub async fn counter_checked(
    app: &App,
    counter: &super::hud::Counter,
    owner: &str,
    seconds: f64,
    read: bool,
) -> Res<()> {
    let mut tx = app.db.begin().await?;
    // One stream at a time per game, so two can't both send the alert.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('game-counter:'||$1,0))")
        .bind(counter.game)
        .execute(&mut *tx)
        .await?;
    if read {
        sqlx::query("UPDATE game_counters SET seconds=0 WHERE game=$1 AND seconds>0")
            .bind(counter.game)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("INSERT INTO game_counters(game,owner_id,seconds,read_at) VALUES($1,$2,CASE WHEN $4 THEN 0 ELSE $3 END,CASE WHEN $4 THEN now() END) ON CONFLICT(game,owner_id) DO UPDATE SET seconds=game_counters.seconds+EXCLUDED.seconds,read_at=coalesce(EXCLUDED.read_at,game_counters.read_at)")
        .bind(counter.game).bind(owner).bind(seconds).bind(read).execute(&mut *tx).await?;
    let lost = sqlx::query("UPDATE game_counters SET alerted_at=now() WHERE game=$1 AND NOT EXISTS(SELECT 1 FROM game_counters WHERE game=$1 AND alerted_at>now()-interval '7 days') AND (SELECT coalesce(bool_or(owner_id=$3) AND (count(*)>=2 OR bool_or(read_at IS NOT NULL)),false) FROM game_counters WHERE game=$1 AND seconds>=$2)")
        .bind(counter.game).bind(COUNTER_LOST).bind(owner).execute(&mut *tx).await?.rows_affected() > 0;
    if lost {
        crate::staff_push::counter_lost(app, &mut tx, counter, owner).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Share of clearly red pixels in the top 40% of the game area. MW4 draws DEFEAT and ROUND LOSS
/// in red-orange and wins in teal: on Joe's recordings wins were at most 3%, losses 7% to 10%.
pub fn red_share(game: &image::RgbImage) -> f32 {
    let (w, h) = game.dimensions();
    let rows = (h * 2 / 5).max(1);
    let red = (0..rows)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let [r, g, b] = game.get_pixel(x, y).0.map(i32::from);
            r > g + 40 && r > b + 40 && r > 90
        })
        .count();
    red as f32 / (w * rows).max(1) as f32
}

/// Whether `level` (dBFS) is a spike against the levels before it, then remembers it.
pub fn loud(levels: &mut VecDeque<f32>, level: f32, above: f32, floor: f32) -> bool {
    let spike = levels.len() >= BASELINE && level >= floor && level - median(levels) >= above;
    levels.push_back(level);
    if levels.len() > BASELINE {
        levels.pop_front();
    }
    spike
}
fn median(levels: &VecDeque<f32>) -> f32 {
    let mut sorted: Vec<f32> = levels.iter().copied().collect();
    sorted.sort_by(f32::total_cmp);
    sorted[sorted.len() / 2]
}

/// The loudest 400 ms of a segment's audio, as RMS in dBFS (8 kHz mono is plenty for loudness).
async fn loudness(bytes: &[u8]) -> Option<f32> {
    use tokio::io::AsyncWriteExt;
    let mut child = tokio::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "mpegts",
            "-i",
            "pipe:0",
            "-map",
            "0:a:0",
            "-ac",
            "1",
            "-ar",
            "8000",
            "-f",
            "s16le",
            "pipe:1",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let input = bytes.to_vec();
    let feed = tokio::spawn(async move {
        let _ = stdin.write_all(&input).await;
    });
    let output = tokio::time::timeout(Duration::from_secs(10), child.wait_with_output())
        .await
        .ok()?
        .ok()?;
    let _ = feed.await;
    output
        .status
        .success()
        .then(|| loudest(&output.stdout))
        .flatten()
}
/// Loudest 400 ms window (3200 samples at 8 kHz) of signed 16-bit PCM, in dBFS.
pub fn loudest(pcm: &[u8]) -> Option<f32> {
    let samples: Vec<f32> = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
        .collect();
    samples
        .chunks(3200)
        .filter(|w| w.len() >= 800)
        .map(|w| (w.iter().map(|s| s * s).sum::<f32>() / w.len() as f32).sqrt())
        .map(|rms| 20.0 * rms.max(1e-5).log10())
        .max_by(f32::total_cmp)
}

/// Notes a moment on a recording whose streamer wants suggestions, for `decide` to clip: `at` is
/// where it is in the recording, or None for one that shows in the 35 seconds up to now (never
/// while copying is stalled: the recording's end is old then). One
/// of a kind every 35 seconds: a win stays on screen and a loud fight goes on for many segments. An
/// endgame moves along with its last count instead, so it is clipped once, when the count stops.
/// A stronger reaction takes the place of a weaker one still waiting.
/// `levels` are a loud moment's own and the stream's usual one, or a reaction's voice and game sound.
pub async fn moment(
    app: &App,
    broadcast: &str,
    kind: &str,
    title: &str,
    at: Option<i64>,
    levels: Option<(f32, f32)>,
) -> Res<()> {
    let (volume, lift) = if kind == "reaction" {
        (None, levels)
    } else {
        (levels, None)
    };
    if kind == "endgame" {
        let moved = sqlx::query("UPDATE auto_moments SET at_ms=$2,end_ms=$2+$3,title=$4,created_at=now() WHERE broadcast_id=$1 AND kind='endgame' AND outcome='PENDING' AND at_ms BETWEEN $2-$5 AND $2")
            .bind(broadcast).bind(at).bind(AFTER_MS).bind(title).bind(LENGTH_MS)
            .execute(&app.db).await?.rows_affected();
        if moved > 0 {
            return Ok(());
        }
    }
    if let (Some((voice, game)), Some(at)) = (lift, at) {
        let moved = sqlx::query("UPDATE auto_moments SET at_ms=$2,end_ms=$2+$3,voice_sd=$4,game_sd=$5,created_at=now() WHERE broadcast_id=$1 AND kind='reaction' AND outcome='PENDING' AND voice_sd<$4 AND abs(at_ms-$2)<$6")
            .bind(broadcast).bind(at).bind(AFTER_MS).bind(voice).bind(game).bind(LENGTH_MS)
            .execute(&app.db).await?.rows_affected();
        if moved > 0 {
            return Ok(());
        }
    }
    sqlx::query(
        "INSERT INTO auto_moments(broadcast_id,video_id,kind,title,at_ms,end_ms,level_db,usual_db,voice_sd,game_sd)
         SELECT v.broadcast_id,v.id,$2,$3,m.at,m.at+CASE WHEN $4::bigint IS NULL THEN 0 ELSE $5::bigint END,$6,$7,$9,$10
         FROM videos v LEFT JOIN video_settings s ON s.owner_id=v.owner_id,
         LATERAL (SELECT coalesce($4,(SELECT max(g.start_ms+g.duration_ms) FROM video_segments g JOIN video_objects o ON o.key=g.object_key WHERE g.video_id=v.id AND o.ready AND g.wall_start+make_interval(secs=>g.duration_ms/1000.0)>now()-interval '60 seconds')) AS at) m
         WHERE v.broadcast_id=$1 AND v.kind='VOD' AND v.status='RECORDING' AND coalesce(s.auto_clips,true) AND m.at IS NOT NULL
         AND NOT EXISTS(SELECT 1 FROM auto_moments a WHERE a.video_id=v.id AND a.kind=$2 AND a.outcome<>'UNBACKED' AND (a.voice_sd<$9) IS NOT TRUE AND abs(a.at_ms-m.at)<$8)",
    )
    .bind(broadcast)
    .bind(kind)
    .bind(title)
    .bind(at)
    .bind(AFTER_MS)
    .bind(volume.map(|l| l.0))
    .bind(volume.map(|l| l.1))
    .bind(LENGTH_MS)
    .bind(lift.map(|l| l.0))
    .bind(lift.map(|l| l.1))
    .execute(&app.db)
    .await?;
    Ok(())
}

/// Suggests a clip for each noted moment whose segments are all copied, or that has waited long
/// enough or whose stream ended, and records what came of it. Each is its own short transaction.
pub async fn decide(app: &App) -> Res<()> {
    sqlx::query("DELETE FROM auto_moments WHERE created_at<now()-interval '30 days'")
        .execute(&app.db)
        .await?;
    // Read without the suggestion lock: most passes find nothing to do.
    let due: Vec<i64> = sqlx::query_scalar(
        "SELECT m.id FROM auto_moments m LEFT JOIN videos v ON v.id=m.video_id
         WHERE m.outcome='PENDING' AND (m.created_at<=now()-$1::interval OR v.id IS NULL
           OR (v.ended_at IS NOT NULL AND NOT EXISTS(SELECT 1 FROM video_jobs j WHERE j.video_id=v.id AND j.kind='SEGMENT'))
           OR EXISTS(SELECT 1 FROM video_segments g JOIN video_objects o ON o.key=g.object_key WHERE g.video_id=m.video_id AND o.ready AND g.start_ms+g.duration_ms>=m.end_ms+CASE WHEN m.kind='endgame' THEN $2::bigint ELSE 0 END))
         ORDER BY m.at_ms,m.id LIMIT 100",
    )
    .bind(WAIT)
    .bind(HIDDEN_MS)
    .fetch_all(&app.db)
    .await?;
    for id in due {
        if clip(app, id).await.is_err() {
            eprintln!("auto_clip_event=decide outcome=retry");
        }
    }
    Ok(())
}

/// What else was going on around a reaction.
#[derive(sqlx::FromRow)]
struct Context {
    voice: f32,
    game: f32,
    /// The last raid, subscription, tribute or Skill from 30 seconds before to 5 after. Not follows:
    /// they come all the time.
    alert: Option<String>,
    /// People chatting from 15 seconds before to 10 after, and their usual number.
    chat: f64,
    usual_chat: f64,
}
impl Context {
    /// The clip's title when something besides the voice stood out.
    fn backing(&self) -> Option<String> {
        if let Some(alert) = &self.alert {
            let what = match alert.as_str() {
                "sub" => "subscription",
                "skill" => "Skill",
                other => other,
            };
            return Some(format!("Reaction to a {what}"));
        }
        if self.chat >= 3.0 && self.chat >= 2.0 * self.usual_chat {
            return Some("Reaction while chat goes off".into());
        }
        (self.game >= 2.5).then(|| "Reaction to a loud moment".into())
    }
}
/// None for anything but a reaction whose app said how strong it was.
async fn context(db: &mut PgConnection, moment: i64, owner: &str) -> Res<Option<Context>> {
    // shortcut: usual chat is always over 10 minutes, so it reads low early in a stream; divide by
    // the time live if early reactions make too many clips.
    Ok(sqlx::query_as(
        "SELECT m.voice_sd AS voice,coalesce(m.game_sd,0) AS game,
           (SELECT a.kind FROM stream_activity a WHERE a.channel_id=$2 AND a.kind<>'follow' AND a.created_at BETWEEN m.created_at-interval '30 seconds' AND m.created_at+interval '5 seconds' ORDER BY a.id DESC LIMIT 1) AS alert,
           (SELECT count(DISTINCT c.author_id) FROM chat_messages c WHERE c.channel_id=$2 AND c.author_id<>$2 AND c.deleted_at IS NULL AND c.created_at BETWEEN m.created_at-interval '15 seconds' AND m.created_at+interval '10 seconds')::float8 AS chat,
           (SELECT count(DISTINCT (c.author_id,floor(extract(epoch FROM m.created_at-c.created_at)/25))) FROM chat_messages c WHERE c.channel_id=$2 AND c.author_id<>$2 AND c.deleted_at IS NULL AND c.created_at>=m.created_at-interval '615 seconds' AND c.created_at<m.created_at-interval '15 seconds')::float8/24 AS usual_chat
         FROM auto_moments m WHERE m.id=$1 AND m.kind='reaction' AND m.voice_sd IS NOT NULL",
    )
    .bind(moment)
    .bind(owner)
    .fetch_optional(db)
    .await?)
}

async fn clip(app: &App, id: i64) -> Res<()> {
    let t = &app.config.videos.tuning;
    let mut tx = app.db.begin().await?;
    // Every suggestion is made under this one lock (`spotlight::live_source`).
    sqlx::query("SELECT pg_advisory_xact_lock(80742)")
        .execute(&mut *tx)
        .await?;
    let row: Option<(String, String, String, i64, i64, bool)> = sqlx::query_as(
        "SELECT video_id,kind,title,at_ms,end_ms,created_at>now()-$2::interval FROM auto_moments WHERE id=$1 AND outcome='PENDING' FOR UPDATE",
    )
    .bind(id)
    .bind(WAIT)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((video, kind, mut title, at, end, young)) = row else {
        return Ok(());
    };
    let source: Option<Video> = sqlx::query_as(
        "SELECT * FROM videos WHERE id=$1 AND status IN ('RECORDING','READY') FOR UPDATE",
    )
    .bind(&video)
    .fetch_optional(&mut *tx)
    .await?;
    let made = match source
        .as_ref()
        .and_then(|s| Some((s, s.owner_id.as_deref()?)))
    {
        None => Err("GONE"),
        Some((source, owner)) => {
            let recent: i64 = sqlx::query_scalar("SELECT count(*) FROM videos WHERE parent_id=$1 AND kind='CLIP' AND request_key LIKE 'auto:%' AND created_at>now()-interval '1 hour'")
                .bind(&source.id).fetch_one(&mut *tx).await?;
            let heard: bool = sqlx::query_scalar("SELECT coalesce(v.voice_at>m.created_at-interval '3 minutes',false) FROM videos v,auto_moments m WHERE v.id=$1 AND m.id=$2")
                .bind(&source.id).bind(id).fetch_one(&mut *tx).await?;
            let mut unbacked = false;
            if let Some(context) = context(&mut tx, id, owner).await? {
                let backing = context.backing();
                unbacked = backing.is_none() && context.voice < t.auto_reaction_alone_sd;
                if let Some(backing) = backing {
                    title = backing;
                }
            }
            if !settings(&mut tx, owner).await?.auto_clips {
                Err("OFF")
            } else if kind == "loud" && heard {
                Err("REACTIONS_ONLY")
            } else if unbacked {
                Err("UNBACKED")
            } else if recent >= t.auto_clips_per_hour {
                Err("HOURLY_CAP")
            } else {
                suggest(
                    &mut tx,
                    owner,
                    source,
                    &format!("auto:{kind}:{video}:{at}"),
                    &title,
                    end,
                    LENGTH_MS,
                    t.auto_gap_seconds * 1000,
                )
                .await?
            }
        }
    };
    // A segment still being copied can fill the gap.
    if young && made == Err("GAPPED") {
        return Ok(());
    }
    let (outcome, clip) = match &made {
        Ok(clip) => ("SUGGESTED", Some(clip)),
        Err(why) => (*why, None),
    };
    sqlx::query(
        "UPDATE auto_moments SET outcome=$2,clip_id=$3,title=$4,decided_at=now() WHERE id=$1",
    )
    .bind(id)
    .bind(outcome)
    .bind(clip)
    .bind(&title)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    eprintln!("auto_clip_event=decided kind={kind} outcome={outcome}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spike_needs_a_baseline_a_jump_and_real_volume() {
        let mut levels = VecDeque::new();
        // No baseline yet: even a jump isn't a moment.
        for _ in 0..BASELINE - 1 {
            assert!(!loud(&mut levels, -40.0, 15.0, -30.0));
        }
        assert!(!loud(&mut levels, -10.0, 15.0, -30.0), "still learning");
        // 3 minutes of -40 dBFS: +15 dB to -25 is a moment, +10 is not.
        let mut levels: VecDeque<f32> = std::iter::repeat_n(-40.0, BASELINE).collect();
        assert!(!loud(&mut levels, -30.0, 15.0, -30.0));
        assert!(loud(&mut levels, -25.0, 15.0, -30.0));
        // A quiet stream jumping 15 dB but still under the floor is not.
        let mut quiet: VecDeque<f32> = std::iter::repeat_n(-60.0, BASELINE).collect();
        assert!(!loud(&mut quiet, -40.0, 15.0, -30.0));
        // The baseline keeps only the last 90 segments.
        assert_eq!(levels.len(), BASELINE);
    }

    #[test]
    fn loudest_window_in_dbfs() {
        let pcm = |amplitude: i16, n: usize| -> Vec<u8> {
            (0..n)
                .flat_map(|i| (if i % 2 == 0 { amplitude } else { -amplitude }).to_le_bytes())
                .collect()
        };
        let mut both = pcm(328, 3200); // about -40 dBFS
        both.extend(pcm(3277, 3200)); // about -20 dBFS
        let level = loudest(&both).unwrap();
        assert!((level + 20.0).abs() < 0.1, "{level}");
        assert!(
            loudest(&pcm(0, 3200)).unwrap() <= -99.0,
            "silence floors at -100"
        );
        assert_eq!(loudest(&[]), None);
    }

    /// MW4 win screens across sessions (docs/VODS_CLIPS.md): frames named
    /// `<victory|roundwin|other>_<session>_<seconds>.png` (full 640-pixel stills) in
    /// SVER_SCREEN_FRAMES, GAME_DETECTION_MODEL set. Session A's examples judge session B's
    /// frames and the reverse; with SVER_SCREEN_WRITE set, every example is written there.
    #[test]
    #[ignore = "needs GAME_DETECTION_MODEL and SVER_SCREEN_FRAMES"]
    fn mw4_screens() {
        use crate::streams::detect;
        // The game area learned for the recordings' layout (game detection, October 22).
        const AREA: [f32; 4] = [0.302_083_34, 0.1, 0.9375, 0.975];
        let dir = std::env::var("SVER_SCREEN_FRAMES").unwrap();
        let mut rows: Vec<(String, String, Vec<f32>, String)> = Vec::new();
        let mut reds = Vec::new();
        let mut paths: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        paths.sort();
        for path in paths {
            let stem = path.file_stem().unwrap().to_str().unwrap().to_string();
            let mut parts = stem.splitn(3, '_');
            let label = match parts.next().unwrap() {
                "roundwin" => "round_win",
                l => l,
            }
            .to_string();
            let session = parts.next().unwrap().to_string();
            let image = image::open(&path).unwrap().to_rgb8();
            let game = detect::crop(&image, Some(&AREA));
            if label != "other" {
                assert!(red_share(&game) < 0.05, "{stem} is a win drawn in red");
            }
            reds.push(red_share(&game) >= 0.05);
            rows.push((label, session, detect::embed(&game).unwrap(), stem));
        }
        let mut wins_found = 0;
        let mut wins_total = 0;
        let mut false_wins = 0;
        for (examples, tested) in [("A", "B"), ("B", "A")] {
            let gallery: Vec<(String, Vec<f32>)> = rows
                .iter()
                .filter(|r| r.1 == examples)
                .map(|r| (r.0.clone(), r.2.clone()))
                .collect();
            for ((label, session, embedding, name), red) in
                rows.iter().zip(&reds).filter(|r| r.0.1 == tested)
            {
                let seen = match detect::vote(&gallery, embedding) {
                    Some(_) if *red => "other (red)".to_string(),
                    Some(seen) => seen,
                    None => "unknown".into(),
                };
                if label != "other" {
                    wins_total += 1;
                    wins_found += usize::from(&seen == label);
                    println!("{session} {label:9} -> {seen:9} {name}");
                } else if seen == "victory" || seen == "round_win" {
                    false_wins += 1;
                    println!("{session} other     -> {seen:9} {name} (false win)");
                }
            }
        }
        println!("wins found {wins_found}/{wins_total}, false wins {false_wins}");
        if let Ok(out) = std::env::var("SVER_SCREEN_WRITE") {
            let bytes: Vec<u8> = rows
                .iter()
                .flat_map(|(label, _, e, _)| {
                    let code = match label.as_str() {
                        "victory" => 1u8,
                        "round_win" => 2,
                        _ => 0,
                    };
                    std::iter::once(code).chain(detect::to_bytes(e))
                })
                .collect();
            std::fs::write(out, bytes).unwrap();
        }
        assert_eq!(false_wins, 0);
    }

    /// The live path on real segments: SVER_SCREEN_SEGMENTS holds victory.ts, roundwin.ts,
    /// defeat.ts and gameplay.ts cut from an MW4 recording with the layout below.
    #[tokio::test]
    #[ignore = "needs ffmpeg, GAME_DETECTION_MODEL and SVER_SCREEN_SEGMENTS"]
    async fn win_screens_on_real_segments() {
        let dir = std::path::PathBuf::from(std::env::var("SVER_SCREEN_SEGMENTS").unwrap());
        let area = Some(vec![0.302_083_34, 0.1, 0.9375, 0.975]);
        let seen = |name: &str| {
            let bytes = std::fs::read(dir.join(name)).unwrap();
            let area = area.clone();
            async move { win_screen(&bytes, area).await }
        };
        assert_eq!(seen("victory.ts").await, Some("Victory"));
        assert!(seen("roundwin.ts").await.is_some());
        assert_eq!(seen("defeat.ts").await, None);
        assert_eq!(seen("gameplay.ts").await, None);
    }

    #[test]
    fn the_shipped_screens_parse() {
        let all = screens();
        assert_eq!(
            all.len() * (1 + 4 * crate::streams::detect::DIM),
            SCREENS.len()
        );
        for label in ["victory", "round_win", "other"] {
            assert!(all.iter().any(|(l, _)| l == label), "{label}");
        }
    }

    #[tokio::test]
    #[ignore = "requires ffmpeg; run explicitly with --ignored"]
    async fn measures_a_real_segment() {
        // A 2-second H.264/AAC transport stream: ffmpeg's sine is 1/8 scale, halved here, so its
        // RMS is 20·log10(0.0625/√2) = -27.1 dBFS.
        let out = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=gray:s=320x180:r=30:d=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:d=2",
                "-af",
                "volume=0.5",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
                "-f",
                "mpegts",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(out.status.success());
        let level = loudness(&out.stdout).await.unwrap();
        assert!((level + 27.1).abs() < 1.0, "{level}");
        assert_eq!(loudness(b"not a segment").await, None);
    }
}
