//! MAGNet Hype (docs/MAGNET.md "MAGNet Hype"): a Global lane and one lane per genre, each moving
//! viewers between live streams. A lane goes to a stream having a moment (relative to its own
//! normal, or in its game), stays through a game moment and leaves when it ends, with a fair turn
//! (the stream that has waited longest) after every few moments. Viewer count, follower totals and
//! money are never inputs: `Candidate` has no field for them.
use crate::{
    App,
    discovery::{self, Stream},
    profiles::{self, Fail, Res},
    safety,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    routing::{get, post, put},
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;

/// Timing and scoring. Safe example values live here; production reads `MAGNET_TUNING_FILE`.
#[derive(Clone, Deserialize)]
#[serde(default)]
pub struct Tuning {
    pub tick_seconds: i64,
    pub hold_seconds: i64,
    pub max_seconds: i64,
    /// A turn runs past `max_seconds` only through a game moment, and never past this.
    pub moment_max_seconds: i64,
    /// A turn without a game moment lasts at least this long before a moment may end it.
    pub quiet_seconds: i64,
    /// A fair turn is owed after this many moment switches in a row, or once they add up to this
    /// long: without the time limit, a few busy streams could double everyone else's wait.
    pub moments_in_a_row: i64,
    pub moments_run_seconds: i64,
    /// A stream gets a moment only this long after it was last on the lane, and while its moments
    /// there in the past hour add up to less than this.
    pub moment_rest_seconds: i64,
    pub moment_hour_seconds: i64,
    /// Fair turns skip a stream featured this recently.
    pub cooldown_seconds: i64,
    pub countdown_seconds: i64,
    pub min_live_seconds: i64,
    /// A moment is a signal at least this many times the stream's own normal rate.
    pub moment_ratio: f64,
    /// ... and it must beat the current stream's score by this factor.
    pub beat_factor: f64,
    /// Smallest burst that counts, so one or two people can't create a moment.
    pub min_chatters: f64,
    pub min_follows: f64,
    pub raid_score: f64,
    /// A win, an endgame or a clutch the game detector sees on screen.
    pub win_score: f64,
    /// A game signal on for longer than this is no longer a moment until it has gone off.
    pub game_max_seconds: i64,
    /// Smallest share of every quarter of the picture that must change within a segment for its
    /// game moment to count (`probe::moving`), so a still picture of a win isn't one.
    pub moving_share: f64,
    /// Fewest viewers pressing board controls or voting in polls that counts.
    pub min_crowd: f64,
    /// The streamer's flag adds this, only alongside another signal at least `flag_elevated`.
    pub flag_bonus: f64,
    pub flag_elevated: f64,
    pub flag_cooldown_seconds: i64,
    /// Weight of a chatter whose account is under 7 days old.
    pub new_account_weight: f64,
    /// Weight of a chatter who only sent emote-only or copy-pasted messages in the minute.
    pub low_effort_weight: f64,
    /// A raid between two channels counts as a moment once in this many hours, either direction.
    pub raid_repeat_hours: i64,
    /// Chat and follow moments wait until the broadcast (or merged co-stream) has this much history
    /// to compare with: before that its "normal" is near zero, so the score would be a raw count.
    pub baseline_min_seconds: i64,
    /// A genre lane takes a stream once its category has been unchanged this long.
    pub category_settle_seconds: i64,
}
impl Default for Tuning {
    fn default() -> Self {
        Self {
            tick_seconds: 10,
            hold_seconds: 45,
            max_seconds: 480,
            moment_max_seconds: 720,
            quiet_seconds: 120,
            moments_in_a_row: 3,
            moments_run_seconds: 240,
            moment_rest_seconds: 300,
            moment_hour_seconds: 600,
            cooldown_seconds: 1800,
            countdown_seconds: 5,
            min_live_seconds: 60,
            moment_ratio: 3.0,
            beat_factor: 1.5,
            min_chatters: 3.0,
            min_follows: 2.0,
            raid_score: 10.0,
            win_score: 6.0,
            game_max_seconds: 600,
            moving_share: 0.03,
            min_crowd: 3.0,
            flag_bonus: 1.0,
            flag_elevated: 1.5,
            flag_cooldown_seconds: 600,
            new_account_weight: 0.5,
            low_effort_weight: 0.5,
            raid_repeat_hours: 24,
            baseline_min_seconds: 600,
            category_settle_seconds: 600,
        }
    }
}
impl Tuning {
    pub fn from_env() -> std::result::Result<Self, String> {
        match std::env::var("MAGNET_TUNING_FILE") {
            Ok(path) if !path.is_empty() => {
                let text = std::fs::read_to_string(path)
                    .map_err(|_| "MAGNET_TUNING_FILE is not readable")?;
                serde_json::from_str(&text).map_err(|_| "MAGNET_TUNING_FILE is not valid".into())
            }
            _ => Ok(Self::default()),
        }
    }
}

/// How a raid's reason starts.
const RAIDED: &str = "Just raided by ";
/// Room signals for one stream, each against its own recent baseline.
#[derive(Clone, Debug, Default)]
pub struct Signals {
    pub chatters: f64,
    pub chat_base: f64,
    pub follows: f64,
    pub follow_base: f64,
    pub raided_by: Option<String>,
    pub flagged: bool,
    /// Too little history for a baseline yet: chat, follows and the crowd can't make a moment (a
    /// raid or a win can).
    pub unsettled: bool,
    /// CrowdSync: viewers pressing free board controls or voting in polls this minute, and the
    /// stream's normal per minute. Paid presses and predictions never count.
    pub crowd: f64,
    pub crowd_base: f64,
    /// What the game detector sees: a win ("Victory", "Round win") or an endgame ("Endgame: 5
    /// players left").
    pub game: Option<String>,
}
impl Signals {
    /// The moment score and its one-line reason (None when nothing is elevated).
    pub fn score(&self, t: &Tuning) -> (f64, Option<String>) {
        let chat = if self.chatters >= t.min_chatters && !self.unsettled {
            self.chatters / self.chat_base.max(1.0)
        } else {
            0.0
        };
        let follow = if self.follows >= t.min_follows && !self.unsettled {
            self.follows / self.follow_base.max(1.0)
        } else {
            0.0
        };
        let mut best = (0.0, None);
        if chat > best.0 {
            best = (chat, Some("Chat is going off".to_string()));
        }
        if follow > best.0 {
            best = (follow, Some("New follows are pouring in".to_string()));
        }
        let crowd = if self.crowd >= t.min_crowd && !self.unsettled {
            self.crowd / self.crowd_base.max(1.0)
        } else {
            0.0
        };
        if crowd > best.0 {
            best = (crowd, Some("Chat is playing along".to_string()));
        }
        if let Some(game) = &self.game
            && t.win_score > best.0
        {
            let reason = match game.as_str() {
                "Victory" => "Just won the match",
                "Round win" => "Just won a round",
                other => other,
            };
            best = (t.win_score, Some(reason.to_string()));
        }
        if let Some(raider) = &self.raided_by
            && t.raid_score > best.0
        {
            best = (t.raid_score, Some(format!("{RAIDED}{raider}")));
        }
        // A flag only ever adds to another elevated signal.
        if self.flagged && best.0 >= t.flag_elevated {
            best.0 += t.flag_bonus;
        }
        best
    }
}

/// One eligible stream in a lane, or a merged co-stream as one unit.
#[derive(Clone, Debug)]
pub struct Candidate {
    /// The stream shown when the unit is featured (a merged co-stream's host when eligible).
    pub broadcast: String,
    /// Every broadcast in the unit, `broadcast` included.
    pub members: Vec<String>,
    pub score: f64,
    pub moment: Option<String>,
    /// In a game moment right now (an endgame, a clutch, a win).
    pub in_game: bool,
    /// Seconds its moments had on this lane in the past hour.
    pub moment_seconds: i64,
    /// When it was last featured on this lane (still running counts as now). For a merged
    /// co-stream, the longest wait among its members. Orders fair turns.
    pub last_featured: Option<DateTime<Utc>>,
    /// Its most recent feature on this lane, for the cooldown and the rest between moments. For a
    /// merged co-stream, any member's latest, so a squad can't take repeated turns through a member
    /// who hasn't been featured.
    pub recent: Option<DateTime<Utc>>,
}
impl Candidate {
    fn has(&self, broadcast: &str) -> bool {
        self.members.iter().any(|m| m == broadcast)
    }
}

#[derive(Clone, Debug, Default)]
pub struct LaneState {
    pub current: Option<String>,
    pub since: Option<DateTime<Utc>>,
    /// The current turn is a moment switch to a game moment, so it ends when that moment does.
    pub game_turn: bool,
    /// Moment switches since the last fair turn, and seconds since the first of them.
    pub moments: i64,
    pub moments_seconds: i64,
    /// The current stream had the lane to itself during this turn.
    pub alone: bool,
    pub forced: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Decision {
    Hold,
    /// Nothing eligible is live: the lane shows "nothing live".
    Clear,
    Switch {
        broadcast: String,
        kind: &'static str,
        reason: String,
    },
}

/// The stream that has waited longest on this lane; never-featured streams first. Streams in
/// their cooldown are skipped unless nothing else can be shown.
fn fair_pick<'a>(
    cands: &'a [Candidate],
    current: Option<&str>,
    now: DateTime<Utc>,
    t: &Tuning,
) -> Option<&'a Candidate> {
    let others: Vec<&Candidate> = cands
        .iter()
        .filter(|c| current.is_none_or(|id| !c.has(id)))
        .collect();
    let cooled = |c: &&Candidate| {
        c.recent
            .is_none_or(|at| now - at >= Duration::seconds(t.cooldown_seconds))
    };
    let pool: Vec<&Candidate> = if others.iter().any(cooled) {
        others.into_iter().filter(cooled).collect()
    } else {
        others
    };
    pool.into_iter()
        .min_by(|a, b| (a.last_featured, &a.broadcast).cmp(&(b.last_featured, &b.broadcast)))
}
fn fair_reason(c: &Candidate, now: DateTime<Utc>) -> String {
    match c.last_featured {
        None => "Fair turn: first time on MAGNet".into(),
        Some(at) if at.date_naive() < now.date_naive() => {
            "Fair turn: hasn't been featured today".into()
        }
        Some(_) => "Fair turn: waited longest".into(),
    }
}

/// One engine tick for one lane. Pure: the same inputs always give the same decision.
pub fn decide(lane: &LaneState, cands: &[Candidate], now: DateTime<Utc>, t: &Tuning) -> Decision {
    if cands.is_empty() {
        return if lane.current.is_some() {
            Decision::Clear
        } else {
            Decision::Hold
        };
    }
    let current = lane
        .current
        .as_deref()
        .and_then(|id| cands.iter().find(|c| c.has(id)));
    // Staff force: show it as soon as it's eligible, and hold it until released.
    if let Some(forced) = lane.forced.as_deref()
        && let Some(unit) = cands.iter().find(|c| c.has(forced))
    {
        return if lane.current.as_deref().is_some_and(|id| unit.has(id)) {
            Decision::Hold
        } else {
            Decision::Switch {
                broadcast: forced.into(),
                kind: "forced",
                reason: "Staff pick".into(),
            }
        };
    }
    let Some(current) = current else {
        // Nothing featured yet, or the featured stream ended or became ineligible.
        let Some(pick) = fair_pick(cands, None, now, t) else {
            return Decision::Hold;
        };
        let (kind, reason) = if cands.len() == 1 {
            ("only", "The only stream live in this lane".to_string())
        } else if lane.current.is_some() {
            ("fallback", "The previous stream ended".to_string())
        } else {
            ("fair", fair_reason(pick, now))
        };
        return Decision::Switch {
            broadcast: pick.broadcast.clone(),
            kind,
            reason,
        };
    };
    let held = lane.since.map_or(Duration::zero(), |s| now - s);
    if cands.len() == 1 || held < Duration::seconds(t.hold_seconds) {
        return Decision::Hold;
    }
    // Stay through a final circle or a clutch: nothing pulls the lane away before it ends. A
    // stream that was alone here may be hours into its turn when another goes live, so only the
    // signal's own limit (`game_max_seconds`) applies to it.
    if current.in_game && (lane.alone || held < Duration::seconds(t.moment_max_seconds)) {
        return Decision::Hold;
    }
    // The game moment the lane came for is over, or has had all the time it gets.
    let over = lane.game_turn || current.in_game;
    let owed = lane.moments >= t.moments_in_a_row || lane.moments_seconds >= t.moments_run_seconds;
    let mut leave = over || held >= Duration::seconds(t.max_seconds);
    if over || held >= Duration::seconds(t.quiet_seconds) {
        let rested = |c: &&Candidate| {
            c.moment_seconds < t.moment_hour_seconds
                && c.recent
                    .is_none_or(|at| now - at >= Duration::seconds(t.moment_rest_seconds))
        };
        let best = cands
            .iter()
            .filter(|c| !c.has(&current.broadcast) && c.moment.is_some())
            .filter(rested)
            // Only a turn still running has to be clearly beaten.
            .filter(|c| {
                c.score >= t.moment_ratio && (over || c.score >= current.score * t.beat_factor)
            })
            // Game moments all score the same: the stream that has waited longest goes first.
            .max_by(|a, b| {
                a.score.total_cmp(&b.score).then_with(|| {
                    (b.last_featured, &b.broadcast).cmp(&(a.last_featured, &a.broadcast))
                })
            });
        if let Some(best) = best {
            if !owed {
                return Decision::Switch {
                    broadcast: best.broadcast.clone(),
                    kind: "moment",
                    reason: best.moment.clone().unwrap_or_default(),
                };
            }
            // The moment ends this turn all the same, for the fair turn that is due.
            leave = true;
        }
    }
    if leave && let Some(pick) = fair_pick(cands, Some(&current.broadcast), now, t) {
        return Decision::Switch {
            broadcast: pick.broadcast.clone(),
            kind: "fair",
            reason: fair_reason(pick, now),
        };
    }
    Decision::Hold
}

type SignalRow = (
    String,
    bool,
    f64,
    f64,
    f64,
    f64,
    Option<String>,
    bool,
    Option<DateTime<Utc>>,
    bool,
    bool,
    f64,
    f64,
    Option<String>,
    i64,
);
/// Eligible streams for a lane, with their signals. Eligible: live 60+ seconds and not
/// reconnecting, an active category (the lane's genre for genre lanes), not opted out, an eligible
/// channel and no payout hold from staff: an open integrity case alone never counts, because anyone
/// can send bots at a channel. Public so tests can read the signals.
pub async fn candidates(
    db: &mut PgConnection,
    lane: &str,
    t: &Tuning,
) -> Res<Vec<(Stream, Candidate, Signals)>> {
    let streams = discovery::live_streams(&mut *db).await?;
    // Chat and follows count only from real viewers of the stream (viewer integrity counted them),
    // never from people MAGNet brought, never through paid messages; low-effort chat and new
    // accounts count for less. A raid counts when it brought real viewers, once a day per pair.
    // An endgame or a clutch is read every segment while it lasts, so it ends 30 seconds after the
    // last read; a win or a banner shows once and counts for 90. A signal that never goes off (a
    // faked counter) stops counting `game_max_seconds` after its run began.
    let rows: Vec<SignalRow> = sqlx::query_as(
        "SELECT b.id,
          b.state='LIVE' AND b.started_at<=now()-make_interval(secs=>$2)
            AND NOT coalesce((SELECT opt_out FROM magnet_settings WHERE user_id=b.owner_id),false)
            AND NOT EXISTS(SELECT 1 FROM integrity_cases ic WHERE ic.owner_id=b.owner_id AND ic.hold_payouts)
            AND ($1='global'
              OR ($1 IN ('myria','aetheron','glint') AND EXISTS(SELECT 1 FROM faction_members fm WHERE fm.user_id=b.owner_id AND fm.faction=$1))
              OR EXISTS(SELECT 1 FROM stream_settings s JOIN stream_categories c ON c.id=s.category_id WHERE s.owner_id=b.owner_id AND c.active AND c.genre=$1 AND coalesce(s.category_changed_at,'-infinity'::timestamptz)<=now()-make_interval(secs=>$7)))
            AND NOT EXISTS(SELECT 1 FROM stream_settings s JOIN stream_categories c ON c.id=s.category_id WHERE s.owner_id=b.owner_id AND NOT c.active),
          (SELECT coalesce(sum(a.w),0) FROM (SELECT CASE WHEN u.created_at>now()-interval '7 days' THEN $4::float8 ELSE 1.0::float8 END * CASE WHEN bool_and(magnet_low_effort(m.channel_id,m.squad_id,m.author_id,m.body,m.created_at)) THEN $5::float8 ELSE 1.0::float8 END AS w FROM chat_messages m JOIN users u ON u.id=m.author_id AND u.email_verified WHERE m.channel_id=b.owner_id AND m.squad_id IS NULL AND m.author_id<>b.owner_id AND m.deleted_at IS NULL AND m.origin IS NULL AND m.tribute IS NULL AND m.skill IS NULL AND m.created_at>now()-interval '60 seconds' AND magnet_room_viewer(ARRAY[b.id],m.author_id) GROUP BY m.author_id,u.created_at) a)::float8,
          (SELECT count(DISTINCT (m.author_id, date_trunc('minute', m.created_at))) FROM chat_messages m JOIN users u ON u.id=m.author_id AND u.email_verified WHERE m.channel_id=b.owner_id AND m.squad_id IS NULL AND m.author_id<>b.owner_id AND m.origin IS NULL AND m.tribute IS NULL AND m.skill IS NULL AND m.created_at<=now()-interval '60 seconds' AND m.created_at>greatest(b.started_at,now()-interval '31 minutes') AND magnet_room_viewer(ARRAY[b.id],m.author_id))::float8
            / greatest(1.0, extract(epoch FROM (now()-interval '60 seconds')-greatest(b.started_at,now()-interval '31 minutes'))::float8/60.0),
          (SELECT count(*) FROM follow_firsts f JOIN follows w ON w.follower_id=f.follower_id AND w.following_id=f.following_id JOIN users u ON u.id=f.follower_id AND u.email_verified WHERE f.following_id=b.owner_id AND f.first_at>now()-interval '60 seconds' AND magnet_room_viewer(ARRAY[b.id],f.follower_id))::float8,
          (SELECT count(*) FROM follow_firsts f JOIN follows w ON w.follower_id=f.follower_id AND w.following_id=f.following_id JOIN users u ON u.id=f.follower_id AND u.email_verified WHERE f.following_id=b.owner_id AND f.first_at<=now()-interval '60 seconds' AND f.first_at>greatest(b.started_at,now()-interval '31 minutes') AND magnet_room_viewer(ARRAY[b.id],f.follower_id))::float8
            / greatest(1.0, extract(epoch FROM (now()-interval '60 seconds')-greatest(b.started_at,now()-interval '31 minutes'))::float8/60.0),
          (SELECT c.display_name FROM raids r JOIN channel_users c ON c.id=r.raider_id WHERE r.target_broadcast_id=b.id AND r.status='moved' AND r.execute_at>now()-interval '2 minutes'
            AND EXISTS(SELECT 1 FROM playback_leases l WHERE l.raid_id=r.id AND l.broadcast_id=b.id AND l.level<>'excluded')
            AND NOT EXISTS(SELECT 1 FROM raids p WHERE p.id<>r.id AND p.status='moved' AND p.execute_at<r.execute_at AND p.execute_at>r.execute_at-make_interval(hours=>$6::int) AND ((p.raider_id=r.raider_id AND p.target_id=r.target_id) OR (p.raider_id=r.target_id AND p.target_id=r.raider_id)))
            ORDER BY r.execute_at DESC LIMIT 1),
          EXISTS(SELECT 1 FROM magnet_flags g WHERE g.broadcast_id=b.id AND g.at>now()-interval '2 minutes'),
          (SELECT max(coalesce(f.ended_at,now())) FROM magnet_features f WHERE f.lane=$1 AND f.owner_id=b.owner_id),
          EXISTS(SELECT 1 FROM plays_runtime pr WHERE pr.enabled AND pr.channel_id=b.owner_id),
          b.started_at>now()-make_interval(secs=>$8),
          (SELECT count(DISTINCT x.u) FROM magnet_crowd(b.owner_id,now()-interval '60 seconds') x JOIN users u ON u.id=x.u AND u.email_verified WHERE x.u<>b.owner_id AND magnet_room_viewer(ARRAY[b.id],x.u))::float8,
          (SELECT count(DISTINCT (x.u, date_trunc('minute', x.at))) FROM magnet_crowd(b.owner_id,greatest(b.started_at,now()-interval '31 minutes')) x JOIN users u ON u.id=x.u AND u.email_verified WHERE x.u<>b.owner_id AND x.at<=now()-interval '60 seconds' AND magnet_room_viewer(ARRAY[b.id],x.u))::float8
            / greatest(1.0, extract(epoch FROM (now()-interval '60 seconds')-greatest(b.started_at,now()-interval '31 minutes'))::float8/60.0),
          (SELECT g.title FROM game_moments g WHERE g.broadcast_id=b.id AND g.at>now()-CASE WHEN g.title LIKE 'Endgame: %' OR g.title LIKE 'Clutch: 1 vs %' THEN interval '30 seconds' ELSE interval '90 seconds' END
            AND (SELECT max(r.at) FROM (SELECT p.at,lag(p.at) OVER (ORDER BY p.at) AS before FROM game_moments p WHERE p.broadcast_id=b.id AND p.at>now()-interval '1 hour') r WHERE r.before IS NULL OR r.at-r.before>interval '90 seconds')>now()-make_interval(secs=>$9)
            ORDER BY g.at DESC LIMIT 1),
          (SELECT coalesce(extract(epoch FROM sum(coalesce(f.ended_at,now())-greatest(f.started_at,now()-interval '1 hour'))),0)::bigint FROM magnet_features f WHERE f.lane=$1 AND f.owner_id=b.owner_id AND f.kind='moment' AND coalesce(f.ended_at,now())>now()-interval '1 hour')
         FROM broadcasts b WHERE b.id=ANY($3)",
    )
    .bind(lane)
    .bind(t.min_live_seconds as f64)
    .bind(streams.iter().map(|s| s.broadcast_id.clone()).collect::<Vec<_>>())
    .bind(t.new_account_weight)
    .bind(t.low_effort_weight)
    .bind(t.raid_repeat_hours)
    .bind(t.category_settle_seconds as f64)
    .bind(t.baseline_min_seconds as f64)
    .bind(t.game_max_seconds as f64)
    .fetch_all(&mut *db)
    .await?;
    // S.V.E.R Plays and other system channels are featured only when nothing else is live.
    let others = rows.iter().any(|r| r.1 && !r.9);
    let mut out = Vec::new();
    for (
        id,
        eligible,
        chatters,
        chat_base,
        follows,
        follow_base,
        raided_by,
        flagged,
        last,
        system,
        unsettled,
        crowd,
        crowd_base,
        game,
        moment_seconds,
    ) in rows
    {
        if !eligible || (system && others) {
            continue;
        }
        let Some(stream) = streams.iter().find(|s| s.broadcast_id == id) else {
            continue;
        };
        let signals = Signals {
            chatters,
            chat_base,
            follows,
            follow_base,
            raided_by,
            flagged,
            unsettled,
            crowd,
            crowd_base,
            game,
        };
        let (score, moment) = signals.score(t);
        out.push((
            stream.clone(),
            Candidate {
                members: vec![id.clone()],
                broadcast: id,
                score,
                moment,
                in_game: signals.game.is_some(),
                moment_seconds,
                last_featured: last,
                recent: last,
            },
            signals,
        ));
    }
    // A merged co-stream is one candidate (docs/MAGNET.md "Co-streams on MAGNet"): its eligible
    // members only, moments from the shared chat and all members' follows, the longest wait.
    for squad in crate::squads::active(&mut *db).await? {
        if squad.mode != "MERGED" {
            continue;
        }
        let (unit, rest): (Vec<_>, Vec<_>) = out
            .into_iter()
            .partition(|o| squad.members.iter().any(|m| m.1 == o.1.broadcast));
        out = rest;
        // Members are host first, so the first eligible one is shown, unless another is in a game
        // moment: then viewers go to that screen.
        let mut unit = unit;
        unit.sort_by_key(|o| {
            let place = squad.members.iter().position(|m| m.1 == o.1.broadcast);
            (o.2.game.is_none(), place)
        });
        if unit.len() < 2 {
            out.extend(unit);
            continue;
        }
        let ids: Vec<String> = squad.members.iter().map(|m| m.0.clone()).collect();
        let watched: Vec<String> = squad.members.iter().map(|m| m.1.clone()).collect();
        // Real viewers of any member count, under the same rules as a single stream.
        let (chatters, chat_base, follows, follow_base, unsettled): (f64, f64, f64, f64, bool) =
            sqlx::query_as(
            "SELECT
              (SELECT coalesce(sum(a.w),0) FROM (SELECT CASE WHEN u.created_at>now()-interval '7 days' THEN $4::float8 ELSE 1.0::float8 END * CASE WHEN bool_and(magnet_low_effort(m.channel_id,m.squad_id,m.author_id,m.body,m.created_at)) THEN $5::float8 ELSE 1.0::float8 END AS w FROM chat_messages m JOIN users u ON u.id=m.author_id AND u.email_verified WHERE m.squad_id=s.id AND m.author_id<>ALL($2) AND m.deleted_at IS NULL AND m.origin IS NULL AND m.tribute IS NULL AND m.skill IS NULL AND m.created_at>now()-interval '60 seconds' AND magnet_room_viewer($3,m.author_id) GROUP BY m.author_id,u.created_at) a)::float8,
              (SELECT count(DISTINCT (m.author_id, date_trunc('minute', m.created_at))) FROM chat_messages m JOIN users u ON u.id=m.author_id AND u.email_verified WHERE m.squad_id=s.id AND m.author_id<>ALL($2) AND m.origin IS NULL AND m.tribute IS NULL AND m.skill IS NULL AND m.created_at<=now()-interval '60 seconds' AND m.created_at>greatest(s.created_at,now()-interval '31 minutes') AND magnet_room_viewer($3,m.author_id))::float8
                / greatest(1.0, extract(epoch FROM (now()-interval '60 seconds')-greatest(s.created_at,now()-interval '31 minutes'))::float8/60.0),
              (SELECT count(*) FROM follow_firsts f JOIN follows w ON w.follower_id=f.follower_id AND w.following_id=f.following_id JOIN users u ON u.id=f.follower_id AND u.email_verified WHERE f.following_id=ANY($2) AND f.first_at>now()-interval '60 seconds' AND magnet_room_viewer($3,f.follower_id))::float8,
              (SELECT count(*) FROM follow_firsts f JOIN follows w ON w.follower_id=f.follower_id AND w.following_id=f.following_id JOIN users u ON u.id=f.follower_id AND u.email_verified WHERE f.following_id=ANY($2) AND f.first_at<=now()-interval '60 seconds' AND f.first_at>greatest(s.created_at,now()-interval '31 minutes') AND magnet_room_viewer($3,f.follower_id))::float8
                / greatest(1.0, extract(epoch FROM (now()-interval '60 seconds')-greatest(s.created_at,now()-interval '31 minutes'))::float8/60.0),
              s.created_at>now()-make_interval(secs=>$6)
             FROM squads s WHERE s.id=$1",
        )
        .bind(&squad.id)
        .bind(&ids)
        .bind(&watched)
        .bind(t.new_account_weight)
        .bind(t.low_effort_weight)
        .bind(t.baseline_min_seconds as f64)
        .fetch_one(&mut *db)
        .await?;
        let signals = Signals {
            chatters,
            chat_base,
            follows,
            follow_base,
            raided_by: unit.iter().find_map(|o| o.2.raided_by.clone()),
            flagged: unit.iter().any(|o| o.2.flagged),
            unsettled,
            // ponytail: members' crowds add up, so someone playing on two members' boards counts twice.
            crowd: unit.iter().map(|o| o.2.crowd).sum(),
            crowd_base: unit.iter().map(|o| o.2.crowd_base).sum(),
            game: unit.iter().find_map(|o| o.2.game.clone()),
        };
        let (score, moment) = signals.score(t);
        let last_featured = if unit.iter().any(|o| o.1.last_featured.is_none()) {
            None
        } else {
            unit.iter().filter_map(|o| o.1.last_featured).min()
        };
        let candidate = Candidate {
            broadcast: unit[0].1.broadcast.clone(),
            members: unit.iter().map(|o| o.1.broadcast.clone()).collect(),
            score,
            moment,
            in_game: signals.game.is_some(),
            moment_seconds: unit.iter().map(|o| o.1.moment_seconds).max().unwrap_or(0),
            last_featured,
            recent: unit.iter().filter_map(|o| o.1.recent).max(),
        };
        out.push((unit[0].0.clone(), candidate, signals));
    }
    Ok(out)
}

/// Runs with the 5-second media pass; each lane ticks every `tick_seconds`.
pub async fn tick(app: &App) -> Res<()> {
    let t = &app.config.magnet;
    // Lanes: Global, one per faction (its members' streams; Joe's decision October 10, 2026) and
    // one per genre.
    sqlx::query("INSERT INTO magnet_lanes(id) SELECT 'global' UNION ALL SELECT unnest(ARRAY['myria','aetheron','glint']) UNION ALL SELECT id FROM faction_genres ON CONFLICT DO NOTHING")
        .execute(&app.db)
        .await?;
    // A lane counting down is due when its countdown ends, not a whole tick later: otherwise the
    // 5-second countdown sits at 0 for another 5 to 10 seconds.
    // ponytail: this pass runs every 5 seconds, so a switch may land up to a second early (see
    // `tick_lane`) or a pass late; a per-lane timer would make it exact.
    let lanes: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM magnet_lanes WHERE coalesce(ticked_at<now()-make_interval(secs=>$1),true) OR switch_at<=now()+interval '1 second'",
    )
    .bind(t.tick_seconds as f64)
    .fetch_all(&app.db)
    .await?;
    for lane in lanes {
        // If the engine fails, the lane holds its current stream; staff see since when.
        if tick_lane(app, &lane).await.is_err() {
            eprintln!("magnet_event=tick lane={lane} outcome=hold");
            sqlx::query("UPDATE magnet_lanes SET failing_since=coalesce(failing_since,now()),failures=failures+1 WHERE id=$1")
                .bind(&lane).execute(&app.db).await?;
        }
    }
    sqlx::query("DELETE FROM magnet_decisions WHERE at<now()-interval '7 days'")
        .execute(&app.db)
        .await?;
    sqlx::query("DELETE FROM magnet_flags WHERE at<now()-interval '1 day'")
        .execute(&app.db)
        .await?;
    Ok(())
}

type LaneRow = (
    bool,
    Option<String>,
    Option<DateTime<Utc>>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<DateTime<Utc>>,
    bool,
    i64,
    i64,
    bool,
);
/// SQL: lane `l`'s current turn came for a game moment, so it ends when that does. Its reason is
/// then one the detector read (as `Signals::score` words it): a chat burst or a raid right after a
/// match is an ordinary turn.
macro_rules! game_turn {
    () => {
        "EXISTS(SELECT 1 FROM magnet_features f JOIN game_moments g ON g.broadcast_id=f.broadcast_id AND g.at>f.started_at-interval '2 minutes' WHERE f.lane=l.id AND f.ended_at IS NULL AND f.kind='moment'
            AND f.reason=CASE g.title WHEN 'Victory' THEN 'Just won the match' WHEN 'Round win' THEN 'Just won a round' ELSE g.title END)"
    };
}
/// One lane's tick. Public so tests can drive the engine without waiting for the timer.
pub async fn tick_lane(app: &App, lane: &str) -> Res<()> {
    let t = &app.config.magnet;
    let mut tx = app.db.begin().await?;
    let row: Option<LaneRow> = sqlx::query_as(concat!("SELECT enabled,current_broadcast,current_since,forced_broadcast,pending_broadcast,pending_kind,pending_reason,switch_at,
          ",game_turn!(),",
          r.moments,r.seconds,current_kind IS NOT DISTINCT FROM 'only'
         FROM magnet_lanes l CROSS JOIN LATERAL (SELECT count(DISTINCT f.started_at) AS moments,coalesce(extract(epoch FROM now()-min(f.started_at)),0)::bigint AS seconds FROM magnet_features f WHERE f.lane=l.id AND f.kind='moment' AND f.started_at>coalesce((SELECT max(p.started_at) FROM magnet_features p WHERE p.lane=l.id AND p.kind IN ('fair','only','fallback')),'-infinity')) r
         WHERE l.id=$1 FOR UPDATE OF l SKIP LOCKED"))
        .bind(lane)
        .fetch_optional(&mut *tx)
        .await?;
    let Some((
        enabled,
        current,
        since,
        forced,
        pending,
        pending_kind,
        pending_reason,
        switch_at,
        game_turn,
        moments,
        moments_seconds,
        alone,
    )) = row
    else {
        return Ok(());
    };
    sqlx::query(
        "UPDATE magnet_lanes SET ticked_at=now(),failing_since=NULL,failures=0 WHERE id=$1",
    )
    .bind(lane)
    .execute(&mut *tx)
    .await?;
    if !enabled {
        if current.is_some() || pending.is_some() {
            end_feature(&mut tx, lane).await?;
            sqlx::query("UPDATE magnet_lanes SET current_broadcast=NULL,current_kind=NULL,current_reason=NULL,current_since=NULL,pending_broadcast=NULL,pending_kind=NULL,pending_reason=NULL,switch_at=NULL WHERE id=$1")
                .bind(lane).execute(&mut *tx).await?;
            tx.commit().await?;
            follow(app, lane, true).await;
        } else {
            tx.commit().await?;
        }
        return Ok(());
    }
    // A staff pick whose broadcast ended is released, so the lane never waits on it.
    let forced = match forced {
        Some(id) => {
            let ended: bool = sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM broadcasts WHERE id=$1 AND state IN ('LIVE','RECONNECTING'))")
                .bind(&id).fetch_one(&mut *tx).await?;
            if ended {
                sqlx::query("UPDATE magnet_lanes SET forced_broadcast=NULL WHERE id=$1")
                    .bind(lane)
                    .execute(&mut *tx)
                    .await?;
                record(&mut tx, lane, &json!({"kind":"released","chosen":id,"reason":"The staff pick ended","candidates":[]})).await?;
                None
            } else {
                Some(id)
            }
        }
        None => None,
    };
    let found = candidates(&mut tx, lane, t).await?;
    let cands: Vec<Candidate> = found.iter().map(|f| f.1.clone()).collect();
    let now = Utc::now();
    // A countdown in progress: switch when it ends, if the next stream is still eligible.
    if let (Some(next), Some(at)) = (&pending, switch_at) {
        if at > now + Duration::seconds(1) {
            tx.commit().await?;
            follow(app, lane, false).await;
            return Ok(());
        }
        if let Some(unit) = cands.iter().find(|c| c.has(next)) {
            commit(
                &mut tx,
                lane,
                next,
                &unit.members,
                pending_kind.as_deref().unwrap_or("fair"),
                pending_reason.as_deref().unwrap_or(""),
            )
            .await?;
            tx.commit().await?;
            follow(app, lane, true).await;
            return Ok(());
        }
        // The next stream ended or became ineligible during the countdown: decide again now
        // rather than a tick later, so viewers aren't left on a stream that may have ended too.
        sqlx::query("UPDATE magnet_lanes SET pending_broadcast=NULL,pending_kind=NULL,pending_reason=NULL,switch_at=NULL WHERE id=$1")
            .bind(lane).execute(&mut *tx).await?;
        record(&mut tx, lane, &json!({"kind":"cancelled","chosen":next,"reason":"The next stream left before the switch","candidates":[]})).await?;
    }
    let state = LaneState {
        current: current.clone(),
        since,
        game_turn,
        moments,
        moments_seconds,
        alone,
        forced,
    };
    let decision = decide(&state, &cands, now, t);
    let log = |kind: &str, chosen: Option<&str>, reason: &str| {
        json!({"kind":kind,"chosen":chosen,"reason":reason,"candidates":found.iter().map(|(s,c,g)| json!({
            "broadcast":c.broadcast,"members":c.members,"username":s.username,"score":c.score,"moment":c.moment,"last_featured":c.last_featured,
            "signals":{"chatters":g.chatters,"chat_base":g.chat_base,"follows":g.follows,"follow_base":g.follow_base,"raided_by":g.raided_by,"flagged":g.flagged,"unsettled":g.unsettled,"crowd":g.crowd,"crowd_base":g.crowd_base,"game":g.game}})).collect::<Vec<_>>()})
    };
    // A countdown changes nothing in the room yet.
    let mut switched = true;
    match &decision {
        Decision::Hold => {
            // Whatever the turn began as, it no longer has an end to show (`moves_on_by`), and its
            // time isn't time taken from others (`moment_seconds`).
            let held = if state
                .forced
                .as_deref()
                .is_some_and(|id| cands.iter().any(|c| c.has(id)))
            {
                Some("forced")
            } else if cands.len() == 1 {
                Some("only")
            } else {
                None
            };
            if let Some(held) = held {
                sqlx::query("UPDATE magnet_features SET kind=$2 WHERE lane=$1 AND ended_at IS NULL AND kind<>$2")
                    .bind(lane)
                    .bind(held)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(
                    "UPDATE magnet_lanes SET current_kind=$2 WHERE id=$1 AND current_kind<>$2",
                )
                .bind(lane)
                .bind(held)
                .execute(&mut *tx)
                .await?;
            }
            tx.commit().await?;
            follow(app, lane, false).await;
            return Ok(());
        }
        Decision::Clear => {
            end_feature(&mut tx, lane).await?;
            sqlx::query("UPDATE magnet_lanes SET current_broadcast=NULL,current_kind=NULL,current_reason=NULL,current_since=NULL WHERE id=$1")
                .bind(lane).execute(&mut *tx).await?;
            record(
                &mut tx,
                lane,
                &log("clear", None, "Nothing eligible is live"),
            )
            .await?;
        }
        Decision::Switch {
            broadcast,
            kind,
            reason,
        } => {
            let showing = current
                .as_deref()
                .is_some_and(|c| cands.iter().any(|x| x.has(c)));
            if showing {
                switched = false;
                // Viewers get a countdown with a still of the next stream and a Stay button.
                sqlx::query("UPDATE magnet_lanes SET pending_broadcast=$2,pending_kind=$3,pending_reason=$4,switch_at=now()+make_interval(secs=>$5) WHERE id=$1")
                    .bind(lane).bind(broadcast).bind(kind).bind(reason).bind(t.countdown_seconds as f64).execute(&mut *tx).await?;
            } else {
                let members = cands
                    .iter()
                    .find(|c| c.has(broadcast))
                    .map_or_else(|| vec![broadcast.clone()], |c| c.members.clone());
                commit(&mut tx, lane, broadcast, &members, kind, reason).await?;
            }
            record(&mut tx, lane, &log(kind, Some(broadcast), reason)).await?;
        }
    }
    tx.commit().await?;
    follow(app, lane, switched).await;
    Ok(())
}
async fn record(db: &mut PgConnection, lane: &str, entry: &Value) -> Res<()> {
    sqlx::query(
        "INSERT INTO magnet_decisions(lane,kind,chosen,reason,candidates) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(lane)
    .bind(entry["kind"].as_str().unwrap_or(""))
    .bind(entry["chosen"].as_str())
    .bind(entry["reason"].as_str().unwrap_or(""))
    .bind(&entry["candidates"])
    .execute(db)
    .await?;
    Ok(())
}
/// A committed handoff explains arrivals for two minutes, including every featured co-stream
/// member. Pending switches and client-supplied lane labels are not evidence of a handoff.
pub async fn explains_burst(db: &mut PgConnection, broadcast: &str) -> Res<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM magnet_features
        WHERE owner_id=(SELECT owner_id FROM broadcasts WHERE id=$1) AND broadcast_id=$1
        AND started_at>now()-interval '2 minutes' AND started_at<=now())",
    )
    .bind(broadcast)
    .fetch_one(db)
    .await?)
}

async fn end_feature(db: &mut PgConnection, lane: &str) -> Res<()> {
    sqlx::query("UPDATE magnet_features SET ended_at=now() WHERE lane=$1 AND ended_at IS NULL")
        .bind(lane)
        .execute(db)
        .await?;
    Ok(())
}
async fn commit(
    db: &mut PgConnection,
    lane: &str,
    broadcast: &str,
    members: &[String],
    kind: &str,
    reason: &str,
) -> Res<()> {
    end_feature(&mut *db, lane).await?;
    // Only a moment has something to clip: nothing just happened on a fair, only, fallback or forced
    // turn, and a raid is the room arriving.
    let clip = kind == "moment" && !reason.starts_with(RAIDED);
    // One row per member of a merged co-stream: all share the cooldown and see it in history,
    // and each gets its own spotlight chapter and clip suggestion.
    for member in members {
        let feature = profiles::new_id();
        let owner:Option<String>=sqlx::query_scalar("INSERT INTO magnet_features(id,lane,broadcast_id,owner_id,kind,reason) SELECT $1,$2,id,owner_id,$3,$4 FROM broadcasts WHERE id=$5 RETURNING owner_id")
            .bind(&feature).bind(lane).bind(kind).bind(reason).bind(member).fetch_optional(&mut *db).await?;
        // Best effort: the spotlight chapter is a side feature and must never stop a lane from
        // switching, so its failure rolls back only its own savepoint.
        if let Some(owner) = owner {
            let mut savepoint = sqlx::Connection::begin(&mut *db).await?;
            match crate::videos::spotlight(&mut savepoint, &owner, &feature, clip).await {
                Ok(()) => savepoint.commit().await?,
                Err(_) => {
                    savepoint.rollback().await?;
                    eprintln!("magnet_event=spotlight outcome=skipped");
                }
            }
        }
    }
    sqlx::query("UPDATE magnet_lanes SET current_broadcast=$2,current_kind=$3,current_reason=$4,current_since=now(),pending_broadcast=NULL,pending_kind=NULL,pending_reason=NULL,switch_at=NULL WHERE id=$1")
        .bind(lane).bind(broadcast).bind(kind).bind(reason).execute(&mut *db).await?;
    Ok(())
}
/// Open Hype rooms follow the lane: they read the room again when the featured stream `switched`
/// or where its chat merges changed (a co-stream forming or ending, chat merging turned off).
/// The page itself polls for the countdown.
async fn follow(app: &App, lane: &str, switched: bool) {
    if crate::chat::follow_lane(app, lane, switched).await.is_err() {
        eprintln!("magnet_event=follow lane={lane} outcome=failed");
    }
}

/// The lane's display name.
async fn lane_name(db: &mut PgConnection, lane: &str) -> Res<Option<String>> {
    if lane == "global" {
        return Ok(Some("Global".into()));
    }
    if crate::factions::valid(lane) {
        let mut name = lane.to_string();
        name[..1].make_ascii_uppercase();
        return Ok(Some(name));
    }
    Ok(sqlx::query_scalar(
        "SELECT g.name FROM faction_genres g JOIN magnet_lanes l ON l.id=g.id WHERE g.id=$1",
    )
    .bind(lane)
    .fetch_optional(db)
    .await?)
}

/// GET /api/magnet: every lane and what it's showing.
async fn lanes(State(app): State<App>) -> Res<Json<Value>> {
    let items: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',l.id,'name',CASE WHEN l.id='global' THEN 'Global' WHEN l.id IN ('myria','aetheron','glint') THEN initcap(l.id) ELSE g.name END,'enabled',l.enabled,'featuring',c.display_name) FROM magnet_lanes l LEFT JOIN faction_genres g ON g.id=l.id LEFT JOIN broadcasts b ON b.id=l.current_broadcast LEFT JOIN channel_users c ON c.id=b.owner_id ORDER BY l.id<>'global', g.position NULLS FIRST, l.id")
        .fetch_all(&app.db)
        .await?;
    Ok(Json(json!({"lanes":items})))
}

type LaneView = (
    bool,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<DateTime<Utc>>,
    Option<String>,
    Option<String>,
    Option<DateTime<Utc>>,
    bool,
);
/// GET /api/magnet/{lane}: the featured stream, any countdown, and for a viewer who can't watch
/// the featured channel (banned, timed out or blocked), a holding card instead.
async fn lane(
    State(app): State<App>,
    jar: CookieJar,
    Path(lane): Path<String>,
) -> Res<Json<Value>> {
    let now = Utc::now();
    let mut db = app.db.acquire().await?;
    let name = lane_name(&mut db, &lane).await?.ok_or_else(Fail::missing)?;
    let (enabled, current, kind, reason, since, pending, pending_reason, switch_at, game_turn): LaneView = sqlx::query_as(concat!(
        "SELECT enabled,current_broadcast,current_kind,current_reason,current_since,pending_broadcast,pending_reason,switch_at,",game_turn!()," FROM magnet_lanes l WHERE id=$1"))
        .bind(&lane).fetch_one(&mut *db).await?;
    let streams = discovery::live_streams(&mut db).await?;
    let find = |id: &Option<String>| {
        id.as_ref()
            .and_then(|id| streams.iter().find(|s| &s.broadcast_id == id))
    };
    let viewer = profiles::viewer(&app, &jar).await?;
    // Rotation is unchanged; an under-18 viewer just isn't shown a labeled stream.
    let mature =
        crate::streams::mature_hidden(&mut db, viewer.as_ref().map(|v| v.id.as_str())).await?;
    // The countdown preview, a co-stream's other members and the holding card's suggestions leave
    // out what this viewer can't watch here: labeled streams for under-18 viewers, and channels
    // either side has blocked.
    let blocked = discovery::hidden(&mut db, viewer.as_ref().map(|v| v.id.as_str())).await?;
    let visible =
        |s: &&discovery::Stream| !mature.contains(&s.owner_id) && !blocked.contains(&s.owner_id);
    let mut featured = Value::Null;
    if let Some(s) = find(&current).filter(|s| !mature.contains(&s.owner_id)) {
        let mut card = discovery::card(&app, s, now);
        // No feature of theirs has finished yet. Counting rows instead dropped the label whenever
        // two lanes (Global and their faction's, say) picked a new stream in the same tick.
        let first: bool = sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM magnet_features WHERE owner_id=$1 AND ended_at IS NOT NULL)")
            .bind(&s.owner_id)
            .fetch_one(&mut *db)
            .await?;
        if first {
            card["label"] = json!("First feature");
        }
        // Co-streams: a merged one is featured as a unit with tabs for its featured members; a
        // separate one links to the other members ("Co-streaming with …").
        let squad = crate::squads::active_of(&mut db, &s.owner_id).await?;
        let unit: Vec<String> = sqlx::query_scalar(
            "SELECT broadcast_id FROM magnet_features WHERE lane=$1 AND ended_at IS NULL",
        )
        .bind(&lane)
        .fetch_all(&mut *db)
        .await?;
        let merged = squad.as_ref().is_some_and(|q| q.mode == "MERGED");
        let owners: Vec<String> = match &squad {
            Some(q) if merged => q.members.iter().map(|m| m.0.clone()).collect(),
            _ => vec![s.owner_id.clone()],
        };
        let squad_id = squad.as_ref().filter(|_| merged).map(|q| q.id.clone());
        let squad = squad.map(|q| {
            let members: Vec<Value> = q
                .members
                .iter()
                .filter(|m| {
                    if merged {
                        unit.contains(&m.1)
                    } else {
                        m.1 != s.broadcast_id
                    }
                })
                .filter_map(|m| streams.iter().find(|x| x.broadcast_id == m.1))
                .filter(visible)
                .map(|x| discovery::card(&app, x, now))
                .collect();
            json!({"mode":q.mode,"members":members})
        });
        // A channel ban, a timeout or a block hides the stream (no playback session) and pauses
        // sending in MAGNet chat until MAGNet moves on. In a merged co-stream any member's counts,
        // as in its shared chat. Signed-out viewing can't be blocked.
        let holding = match &viewer {
            Some(v) => sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM channel_restrictions WHERE channel_id=ANY($1) AND user_id=$2 AND (kind='ban' OR until>now())) OR EXISTS(SELECT 1 FROM user_blocks WHERE (blocker_id=$2 AND blocked_id=ANY($1)) OR (blocker_id=ANY($1) AND blocked_id=$2)) OR EXISTS(SELECT 1 FROM squad_restrictions WHERE squad_id=$3 AND user_id=$2 AND (kind='ban' OR until>now()))")
                .bind(&owners).bind(&v.id).bind(squad_id.as_deref()).fetch_one(&mut *db).await?,
            None => false,
        };
        // No time for the only stream live, a staff pick, a turn that ends when its game moment
        // does, or a turn running on through one: the page then says so rather than a wrong time.
        let stays = matches!(kind.as_deref(), Some("only" | "forced"));
        let until_moment_ends = game_turn && !stays;
        let moves_on_by = since
            .map(|at| at + Duration::seconds(app.config.magnet.max_seconds))
            .filter(|at| *at > now && !stays && !game_turn);
        // Charity streams say so in MAGNet's reason (Shine); it never changes scoring.
        let reason = match (&s.charity, reason.clone()) {
            (Some(_), Some(r)) => Some(format!("{r} · Charity stream")),
            (Some(_), None) => Some("Charity stream".to_string()),
            (None, r) => r,
        };
        featured = json!({"stream":card,"kind":kind,"reason":reason,"since":since,
            "moves_on_by":moves_on_by,"until_moment_ends":until_moment_ends,"holding":holding,"squad":squad});
    }
    let next = find(&pending).filter(visible).map(|s| {
        json!({"stream":discovery::card(&app, s, now),"reason":pending_reason,"switch_at":switch_at})
    });
    // "You just watched" (docs/MAGNET.md "After a switch"): the last feature on this lane that ended
    // in the past 10 minutes, so a viewer can follow who they saw after MAGNet moved on. A merged
    // co-stream lists its members. The page shows it only to viewers who watched that feature.
    let viewer_id = viewer.as_ref().map(|v| v.id.clone());
    type PreviousRow = (
        String,
        DateTime<Utc>,
        String,
        String,
        Option<String>,
        bool,
        bool,
        bool,
    );
    let rows: Vec<PreviousRow> = sqlx::query_as(
        "SELECT f.reason,f.ended_at,c.username,c.display_name,c.avatar_key,
          EXISTS(SELECT 1 FROM broadcasts b WHERE b.owner_id=c.id AND b.state IN ('LIVE','RECONNECTING')),
          EXISTS(SELECT 1 FROM follows w WHERE w.follower_id=$2 AND w.following_id=c.id),
          coalesce(c.id=$2,false)
         FROM magnet_features f JOIN channel_users c ON c.id=f.owner_id AND c.eligible
         WHERE f.lane=$1 AND f.ended_at=(SELECT max(ended_at) FROM magnet_features WHERE lane=$1 AND ended_at>now()-interval '10 minutes')
           AND NOT EXISTS(SELECT 1 FROM user_blocks k WHERE (k.blocker_id=$2 AND k.blocked_id=c.id) OR (k.blocker_id=c.id AND k.blocked_id=$2))
         ORDER BY f.started_at,f.id",
    )
    .bind(&lane)
    .bind(viewer_id.as_deref())
    .fetch_all(&mut *db)
    .await?;
    let previous = rows.first().map(|(reason, ended_at, ..)| {
        let members: Vec<Value> = rows
            .iter()
            .map(
                |(_, _, username, display_name, avatar, live, following, own)| {
                    json!({"username":username,"display_name":display_name,
                    "avatar":profiles::avatar_json(&app, avatar.as_deref()),"live":live,
                    "following":viewer_id.as_ref().map(|_| *following),"own":own})
                },
            )
            .collect();
        json!({"reason":reason,"ended_at":ended_at,"members":members})
    });
    // Other streams in this lane, for the holding card.
    let others: Vec<Value> = streams
        .iter()
        .filter(|s| Some(&s.broadcast_id) != current.as_ref())
        .filter(visible)
        .filter(|s| {
            lane == "global"
                || s.genre.as_deref() == Some(lane.as_str())
                || s.faction.as_deref() == Some(lane.as_str())
        })
        .take(6)
        .map(|s| discovery::card(&app, s, now))
        .collect();
    Ok(Json(
        json!({"id":lane,"name":name,"enabled":enabled,"featured":featured,"next":next,"previous":previous,"others":others,"as_of":now}),
    ))
}

/// GET /api/me/magnet: Studio's MAGNet panel: settings, featured now, history.
async fn mine(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let (opt_out, chat_merge): (bool, bool) = sqlx::query_as("SELECT coalesce(s.opt_out,false),coalesce(s.chat_merge,true) FROM (SELECT 1) one LEFT JOIN magnet_settings s ON s.user_id=$1")
        .bind(&user.id).fetch_one(&mut *db).await?;
    let now: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('lane',l.id,'name',CASE WHEN l.id='global' THEN 'Global' WHEN l.id IN ('myria','aetheron','glint') THEN initcap(l.id) ELSE g.name END,'reason',l.current_reason,'since',l.current_since) FROM magnet_features f JOIN magnet_lanes l ON l.id=f.lane LEFT JOIN faction_genres g ON g.id=l.id WHERE f.owner_id=$1 AND f.ended_at IS NULL")
        .bind(&user.id).fetch_all(&mut *db).await?;
    // What happened during each feature is shown to the streamer only, never used for scoring.
    let history: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('lane',f.lane,'name',CASE WHEN f.lane='global' THEN 'Global' WHEN f.lane IN ('myria','aetheron','glint') THEN initcap(f.lane) ELSE g.name END,'kind',f.kind,'reason',f.reason,'started_at',f.started_at,'ended_at',f.ended_at,
        'seconds',extract(epoch FROM coalesce(f.ended_at,now())-f.started_at)::int,
        'hype_viewers',(SELECT count(*) FROM playback_leases l WHERE l.broadcast_id=f.broadcast_id AND l.magnet_lane=f.lane AND l.created_at BETWEEN f.started_at AND coalesce(f.ended_at,now())),
        'followed',(SELECT count(*) FROM follows w JOIN playback_leases l ON l.broadcast_id=f.broadcast_id AND l.magnet_lane=f.lane AND l.viewer_key='u:'||w.follower_id WHERE w.following_id=f.owner_id AND w.created_at BETWEEN f.started_at AND coalesce(f.ended_at,now())+interval '10 minutes'),
        'chatted',(SELECT count(DISTINCT m.author_id) FROM chat_messages m JOIN playback_leases l ON l.broadcast_id=f.broadcast_id AND l.magnet_lane=f.lane AND l.viewer_key='u:'||m.author_id WHERE m.channel_id=f.owner_id AND m.squad_id IS NULL AND m.created_at BETWEEN f.started_at AND coalesce(f.ended_at,now())+interval '10 minutes'))
        FROM magnet_features f LEFT JOIN faction_genres g ON g.id=f.lane WHERE f.owner_id=$1 AND f.started_at>now()-interval '30 days' ORDER BY f.started_at DESC LIMIT 50")
        .bind(&user.id).fetch_all(&mut *db).await?;
    let live_now = crate::discovery::turns(&mut db, &user.id).await?;
    Ok(Json(
        json!({"opt_out":opt_out,"chat_merge":chat_merge,"featured_now":now,"history":history,"live_now":live_now}),
    ))
}
#[derive(Deserialize)]
struct Settings {
    opt_out: bool,
    chat_merge: bool,
}
/// PUT /api/me/magnet: opt out of MAGNet Hype (effective at the next tick) and chat merging.
async fn save(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Settings>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    sqlx::query("INSERT INTO magnet_settings(user_id,opt_out,chat_merge) VALUES($1,$2,$3) ON CONFLICT(user_id) DO UPDATE SET opt_out=$2,chat_merge=$3")
        .bind(&user.id).bind(input.opt_out).bind(input.chat_merge).execute(&app.db).await?;
    // Chat merging turned on or off reaches open Hype rooms showing this channel or its co-stream.
    let lanes: Vec<String> = sqlx::query_scalar("SELECT l.id FROM magnet_lanes l JOIN broadcasts b ON b.id=l.current_broadcast WHERE b.owner_id=$1 OR b.owner_id IN (SELECT o.user_id FROM squad_members o JOIN squad_members s ON s.squad_id=o.squad_id WHERE s.user_id=$1)")
        .bind(&user.id).fetch_all(&app.db).await?;
    for lane in lanes {
        crate::chat::follow_lane(&app, &lane, false).await?;
    }
    mine(State(app), jar).await
}
/// When streams were featured on any MAGNet channel since `from`, as (owner, start, end): one
/// channel's, or every channel's with `owner` None.
pub async fn feature_windows(
    db: &mut PgConnection,
    owner: Option<&str>,
    from: DateTime<Utc>,
) -> Res<Vec<(String, DateTime<Utc>, DateTime<Utc>)>> {
    Ok(sqlx::query_as("SELECT owner_id,started_at,coalesce(ended_at,now()) FROM magnet_features WHERE ($1::text IS NULL OR owner_id=$1) AND coalesce(ended_at,now())>$2 ORDER BY started_at")
        .bind(owner).bind(from).fetch_all(db).await?)
}
/// A win the game detector saw on a live stream (docs/MAGNET.md "What counts as a moment"); a day's are kept.
pub async fn game_moment(app: &App, broadcast: &str, title: &str) -> Res<()> {
    sqlx::query("WITH old AS (DELETE FROM game_moments WHERE at<now()-interval '1 day') INSERT INTO game_moments(broadcast_id,title) VALUES($1,$2)")
        .bind(broadcast)
        .bind(title)
        .execute(&app.db)
        .await?;
    Ok(())
}

/// POST /api/me/magnet/flag: "Flag this moment" (also `/flag` in chat). Counts only together with
/// another elevated signal; once every 10 minutes.
async fn flag(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    let broadcast: Option<String> = sqlx::query_scalar(
        "SELECT id FROM broadcasts WHERE owner_id=$1 AND state='LIVE' FOR UPDATE",
    )
    .bind(&user.id)
    .fetch_optional(&mut *tx)
    .await?;
    let broadcast = broadcast.ok_or_else(|| Fail::bad("Go live before flagging a moment."))?;
    let recent: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM magnet_flags WHERE owner_id=$1 AND at>now()-make_interval(secs=>$2))")
        .bind(&user.id).bind(app.config.magnet.flag_cooldown_seconds as f64).fetch_one(&mut *tx).await?;
    if recent {
        return Err(Fail::conflict(
            "You can flag a moment once every 10 minutes.",
        ));
    }
    sqlx::query("INSERT INTO magnet_flags(owner_id,broadcast_id) VALUES($1,$2)")
        .bind(&user.id)
        .bind(&broadcast)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"flagged":true})))
}

/// GET /api/admin/magnet: lanes and the decision log (7 days).
async fn admin(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    safety::staff(&app, &jar).await?;
    let lanes: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',l.id,'name',CASE WHEN l.id='global' THEN 'Global' WHEN l.id IN ('myria','aetheron','glint') THEN initcap(l.id) ELSE g.name END,'enabled',l.enabled,'featuring',c.username,'reason',l.current_reason,'since',l.current_since,'forced',fc.username,'next',pc.username,'switch_at',l.switch_at,'failing_since',l.failing_since,'stalled',l.enabled AND (l.failing_since IS NOT NULL OR l.ticked_at<now()-make_interval(secs=>$1))) FROM magnet_lanes l LEFT JOIN faction_genres g ON g.id=l.id LEFT JOIN broadcasts b ON b.id=l.current_broadcast LEFT JOIN channel_users c ON c.id=b.owner_id LEFT JOIN broadcasts fb ON fb.id=l.forced_broadcast LEFT JOIN channel_users fc ON fc.id=fb.owner_id LEFT JOIN broadcasts pb ON pb.id=l.pending_broadcast LEFT JOIN channel_users pc ON pc.id=pb.owner_id ORDER BY l.id<>'global', g.position NULLS FIRST, l.id")
        // A lane that hasn't ticked for six ticks, or whose ticks keep failing, is stalled.
        .bind((app.config.magnet.tick_seconds * 6) as f64)
        .fetch_all(&app.db).await?;
    let decisions: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('lane',d.lane,'at',d.at,'kind',d.kind,'chosen',c.username,'reason',d.reason,'candidates',d.candidates) FROM magnet_decisions d LEFT JOIN broadcasts b ON b.id=d.chosen LEFT JOIN channel_users c ON c.id=b.owner_id ORDER BY d.at DESC LIMIT 100")
        .fetch_all(&app.db).await?;
    Ok(Json(json!({"lanes":lanes,"decisions":decisions})))
}
async fn audit(
    db: &mut PgConnection,
    staff: &str,
    action: &str,
    lane: &str,
    detail: Value,
) -> Res<()> {
    safety::audit(
        db,
        Some(staff),
        action,
        "magnet_lane",
        lane,
        &[],
        "",
        detail,
        false,
    )
    .await
}
#[derive(Deserialize)]
struct Enable {
    enabled: bool,
}
/// PUT /api/admin/magnet/{lane}: enable or disable one lane.
async fn set_enabled(
    State(app): State<App>,
    jar: CookieJar,
    Path(lane): Path<String>,
    Json(input): Json<Enable>,
) -> Res<Json<Value>> {
    let staff = safety::staff_write(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    let found = sqlx::query("UPDATE magnet_lanes SET enabled=$2,ticked_at=NULL WHERE id=$1")
        .bind(&lane)
        .bind(input.enabled)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if found == 0 {
        return Err(Fail::missing());
    }
    let action = if input.enabled {
        "magnet_enable"
    } else {
        "magnet_disable"
    };
    audit(&mut tx, &staff.id, action, &lane, json!({})).await?;
    tx.commit().await?;
    admin(State(app), jar).await
}
#[derive(Deserialize)]
struct Force {
    username: Option<String>,
}
/// PUT /api/admin/magnet/{lane}/force: put a live stream on a lane (null releases it).
async fn force(
    State(app): State<App>,
    jar: CookieJar,
    Path(lane): Path<String>,
    Json(input): Json<Force>,
) -> Res<Json<Value>> {
    let staff = safety::staff_write(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    let broadcast = match input
        .username
        .as_deref()
        .map(|n| n.trim().trim_start_matches('@'))
    {
        None | Some("") => None,
        Some(name) => {
            let channel = profiles::eligible_by_name(&mut tx, name)
                .await?
                .ok_or_else(Fail::channel_missing)?;
            let live: Option<String> =
                sqlx::query_scalar("SELECT id FROM broadcasts WHERE owner_id=$1 AND state='LIVE'")
                    .bind(&channel.id)
                    .fetch_optional(&mut *tx)
                    .await?;
            Some(live.ok_or_else(|| Fail::bad("That channel isn't live."))?)
        }
    };
    let found =
        sqlx::query("UPDATE magnet_lanes SET forced_broadcast=$2,ticked_at=NULL WHERE id=$1")
            .bind(&lane)
            .bind(&broadcast)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    if found == 0 {
        return Err(Fail::missing());
    }
    // Only a stream this lane could show: otherwise the pick would sit "in effect" and never air.
    if let Some(id) = &broadcast {
        let eligible = candidates(&mut tx, &lane, &app.config.magnet)
            .await?
            .iter()
            .any(|c| c.1.has(id));
        if !eligible {
            return Err(Fail::bad(
                "That stream isn't eligible on this lane right now (opted out, payouts held by staff, or not in this lane's genre or faction).",
            ));
        }
    }
    let action = if broadcast.is_some() {
        "magnet_force"
    } else {
        "magnet_release"
    };
    audit(
        &mut tx,
        &staff.id,
        action,
        &lane,
        json!({"broadcast": broadcast}),
    )
    .await?;
    tx.commit().await?;
    admin(State(app), jar).await
}
/// POST /api/admin/magnet/stop: emergency stop; every lane is disabled at once.
async fn stop(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let staff = safety::staff_write(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE magnet_lanes SET enabled=false,ticked_at=NULL")
        .execute(&mut *tx)
        .await?;
    audit(
        &mut tx,
        &staff.id,
        "magnet_emergency_stop",
        "all",
        json!({}),
    )
    .await?;
    tx.commit().await?;
    admin(State(app), jar).await
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/magnet", get(lanes))
        .route("/api/magnet/{lane}", get(lane))
        .route("/api/me/magnet", get(mine).put(save))
        .route("/api/me/magnet/flag", post(flag))
        .route("/api/admin/magnet", get(admin))
        .route("/api/admin/magnet/stop", post(stop))
        .route("/api/admin/magnet/{lane}", put(set_enabled))
        .route("/api/admin/magnet/{lane}/force", put(force))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn t() -> Tuning {
        Tuning::default()
    }
    fn c(id: &str, score: f64, last: Option<i64>, now: DateTime<Utc>) -> Candidate {
        Candidate {
            broadcast: id.into(),
            members: vec![id.into()],
            score,
            moment: (score >= 3.0).then(|| "Chat is going off".to_string()),
            in_game: false,
            moment_seconds: 0,
            last_featured: last.map(|m| now - Duration::minutes(m)),
            recent: last.map(|m| now - Duration::minutes(m)),
        }
    }
    /// In a game moment.
    fn g(id: &str, last: Option<i64>, now: DateTime<Utc>) -> Candidate {
        Candidate {
            moment: Some("Endgame: 4 players left".into()),
            in_game: true,
            ..c(id, 6.0, last, now)
        }
    }
    fn lane(current: &str, held: i64, now: DateTime<Utc>) -> LaneState {
        LaneState {
            current: Some(current.into()),
            since: Some(now - Duration::seconds(held)),
            ..LaneState::default()
        }
    }
    fn switched(d: &Decision) -> Option<(&str, &str)> {
        match d {
            Decision::Switch {
                broadcast, kind, ..
            } => Some((broadcast.as_str(), *kind)),
            _ => None,
        }
    }

    #[test]
    fn game_wins_and_the_crowd_make_moments() {
        let t = t();
        // A win on screen is a moment on its own, above a chat burst and below a raid.
        let won = Signals {
            game: Some("Victory".into()),
            ..Signals::default()
        };
        assert_eq!(won.score(&t), (6.0, Some("Just won the match".into())));
        let round = Signals {
            game: Some("Round win".into()),
            unsettled: true,
            ..Signals::default()
        };
        assert_eq!(round.score(&t).1.as_deref(), Some("Just won a round"));
        // A Fortnite endgame scores like a win, with the count as its reason.
        let endgame = Signals {
            game: Some("Endgame: 4 players left".into()),
            ..Signals::default()
        };
        assert_eq!(
            endgame.score(&t),
            (6.0, Some("Endgame: 4 players left".into()))
        );
        let raid = Signals {
            game: Some("Victory".into()),
            raided_by: Some("Raider".into()),
            ..Signals::default()
        };
        assert_eq!(raid.score(&t).0, 10.0);
        // Board presses and poll votes count like chat: against the stream's own normal, with a
        // floor, and not before there is a normal.
        let playing = Signals {
            crowd: 8.0,
            crowd_base: 2.0,
            ..Signals::default()
        };
        assert_eq!(
            playing.score(&t),
            (4.0, Some("Chat is playing along".into()))
        );
        let few = Signals {
            crowd: 2.0,
            ..Signals::default()
        };
        assert_eq!(few.score(&t).0, 0.0);
        let fresh = Signals {
            crowd: 8.0,
            unsettled: true,
            ..Signals::default()
        };
        assert_eq!(fresh.score(&t).0, 0.0);
    }

    #[test]
    fn signals_compare_with_the_streams_own_normal() {
        let t = t();
        // A 3-viewer stream: 3 chatters against a normal of under 1 a minute is a moment.
        let small = Signals {
            chatters: 3.0,
            chat_base: 0.3,
            ..Signals::default()
        };
        assert_eq!(small.score(&t), (3.0, Some("Chat is going off".into())));
        // A big stream with 60 chatters against its normal of 50 is not.
        let big = Signals {
            chatters: 60.0,
            chat_base: 50.0,
            ..Signals::default()
        };
        assert!(big.score(&t).0 < t.moment_ratio);
        // Two people can't make a moment; a flag alone adds nothing.
        let two = Signals {
            chatters: 2.0,
            ..Signals::default()
        };
        assert_eq!(two.score(&t).0, 0.0);
        let alone = Signals {
            flagged: true,
            ..Signals::default()
        };
        assert_eq!(alone.score(&t).0, 0.0);
        let flagged = Signals {
            chatters: 3.0,
            chat_base: 1.5,
            flagged: true,
            ..Signals::default()
        };
        assert_eq!(flagged.score(&t).0, 3.0);
        let raid = Signals {
            raided_by: Some("Raider".into()),
            ..Signals::default()
        };
        assert_eq!(raid.score(&t), (10.0, Some("Just raided by Raider".into())));
        // A fresh or restarted broadcast has no normal yet, so a loud room isn't a moment until it
        // does; a raid still is.
        let restarted = Signals {
            chatters: 60.0,
            chat_base: 0.0,
            follows: 5.0,
            unsettled: true,
            ..Signals::default()
        };
        assert_eq!(restarted.score(&t).0, 0.0);
        let raided = Signals {
            raided_by: Some("Raider".into()),
            unsettled: true,
            ..Signals::default()
        };
        assert_eq!(raided.score(&t).0, t.raid_score);
        // Same ratio, different size, same score.
        let tiny = Signals {
            chatters: 3.0,
            chat_base: 1.0,
            ..Signals::default()
        };
        let huge = Signals {
            chatters: 300.0,
            chat_base: 100.0,
            ..Signals::default()
        };
        assert_eq!(tiny.score(&t).0, huge.score(&t).0);
    }

    #[test]
    fn a_quiet_turn_lasts_two_to_eight_minutes() {
        let now = Utc::now();
        let t = t();
        let burst = [
            c("a", 0.0, Some(0), now),
            c("b", 0.0, Some(40), now),
            c("x", 5.0, None, now),
        ];
        // No moment ends it before 2 minutes, a clear one may after that.
        assert_eq!(
            decide(&lane("a", 110, now), &burst, now, &t),
            Decision::Hold
        );
        assert_eq!(
            switched(&decide(&lane("a", 120, now), &burst, now, &t)),
            Some(("x", "moment"))
        );
        // A moment must clearly beat the current stream.
        let busy = [c("a", 4.0, Some(0), now), c("x", 5.0, None, now)];
        assert_eq!(decide(&lane("a", 120, now), &busy, now, &t), Decision::Hold);
        // At most 8 minutes, then a fair turn to the stream that waited longest.
        let waited = [
            c("a", 0.0, Some(0), now),
            c("b", 0.0, Some(40), now),
            c("d", 0.0, Some(90), now),
        ];
        assert_eq!(
            decide(&lane("a", 470, now), &waited, now, &t),
            Decision::Hold
        );
        assert_eq!(
            switched(&decide(&lane("a", 480, now), &waited, now, &t)),
            Some(("d", "fair"))
        );
    }

    #[test]
    fn a_game_moment_is_shown_to_its_end() {
        let now = Utc::now();
        let t = t();
        // Nothing pulls the lane out of a final circle: not the 8 minutes, not a raid elsewhere.
        let mut raided = c("x", 10.0, None, now);
        raided.moment = Some("Just raided by Raider".into());
        let on = [g("a", Some(0), now), raided, c("b", 0.0, Some(90), now)];
        let mut turn = lane("a", 500, now);
        assert_eq!(decide(&turn, &on, now, &t), Decision::Hold);
        turn.game_turn = true;
        assert_eq!(decide(&turn, &on, now, &t), Decision::Hold);
        // ...for 12 minutes at most.
        turn.since = Some(now - Duration::seconds(720));
        assert!(switched(&decide(&turn, &on, now, &t)).is_some());
        // Once it's over the lane goes straight to another moment, else to a fair turn.
        let mut over = lane("a", 50, now);
        over.game_turn = true;
        let next = [c("a", 0.0, Some(0), now), g("x", Some(20), now)];
        assert_eq!(
            switched(&decide(&over, &next, now, &t)),
            Some(("x", "moment"))
        );
        let quiet = [
            c("a", 0.0, Some(0), now),
            c("b", 0.0, Some(40), now),
            c("d", 0.0, Some(90), now),
        ];
        assert_eq!(
            switched(&decide(&over, &quiet, now, &t)),
            Some(("d", "fair"))
        );
        // The finished stream's own chat going off doesn't stand in the way of either, and at the
        // 12 minutes neither does its circle.
        let lively = [c("a", 4.5, Some(0), now), g("x", Some(20), now)];
        assert_eq!(
            switched(&decide(&over, &lively, now, &t)),
            Some(("x", "moment"))
        );
        let both = [g("a", Some(0), now), g("x", Some(20), now)];
        assert_eq!(
            switched(&decide(&turn, &both, now, &t)),
            Some(("x", "moment"))
        );
        // The same for a fair turn that ran into a circle of its own.
        turn.game_turn = false;
        assert_eq!(
            switched(&decide(&turn, &both, now, &t)),
            Some(("x", "moment"))
        );
        // Not before 45 seconds, so a glimpse is never all a stream gets.
        over.since = Some(now - Duration::seconds(40));
        assert_eq!(decide(&over, &next, now, &t), Decision::Hold);
        // Live alone for an hour, then a second stream starts during its final circle: the lane
        // stays to the end, then moves on.
        let mut alone = lane("a", 3600, now);
        alone.alone = true;
        let joined = [g("a", Some(0), now), c("new", 0.0, None, now)];
        assert_eq!(decide(&alone, &joined, now, &t), Decision::Hold);
        let ended = [c("a", 0.0, Some(0), now), c("new", 0.0, None, now)];
        assert_eq!(
            switched(&decide(&alone, &ended, now, &t)),
            Some(("new", "fair"))
        );
    }

    #[test]
    fn moments_are_limited_and_shared() {
        let now = Utc::now();
        let t = t();
        let mut over = lane("a", 50, now);
        over.game_turn = true;
        let a = c("a", 0.0, Some(0), now);
        // Of two final circles, the stream that has waited longest goes first.
        let two = [a.clone(), g("b", Some(20), now), g("z", Some(60), now)];
        assert_eq!(
            switched(&decide(&over, &two, now, &t)),
            Some(("z", "moment"))
        );
        // A stream's moments are 5 minutes apart and 10 minutes an hour, on top of its fair turns.
        let mut often = g("often", Some(6), now);
        let rested = |x: &Candidate| [a.clone(), x.clone(), c("d", 0.0, Some(90), now)];
        assert_eq!(
            switched(&decide(&over, &rested(&often), now, &t)),
            Some(("often", "moment"))
        );
        often.moment_seconds = 600;
        assert_eq!(
            switched(&decide(&over, &rested(&often), now, &t)),
            Some(("d", "fair"))
        );
        assert_eq!(
            switched(&decide(&over, &rested(&g("just", Some(4), now)), now, &t)),
            Some(("d", "fair"))
        );
        // After three moments in a row, or four minutes of them, a fair turn comes first, whatever
        // else is on.
        (over.moments, over.moments_seconds) = (2, 230);
        assert_eq!(
            switched(&decide(&over, &two, now, &t)),
            Some(("z", "moment"))
        );
        over.moments_seconds = 240;
        assert_eq!(switched(&decide(&over, &two, now, &t)), Some(("z", "fair")));
        (over.moments, over.moments_seconds) = (3, 150);
        assert_eq!(switched(&decide(&over, &two, now, &t)), Some(("z", "fair")));
        // So a chat burst or a raid still ends for a moment elsewhere, but stays when there is none.
        let mut burst = lane("a", 300, now);
        (burst.moments, burst.moments_seconds) = (1, 300);
        assert_eq!(
            switched(&decide(&burst, &two, now, &t)),
            Some(("z", "fair"))
        );
        let calm = [a.clone(), c("b", 0.0, Some(20), now)];
        assert_eq!(decide(&burst, &calm, now, &t), Decision::Hold);
    }

    #[test]
    fn cooldown_dead_air_and_fallbacks() {
        let now = Utc::now();
        let t = t();
        let three = [
            c("a", 0.0, Some(0), now),
            c("cool", 0.0, Some(10), now),
            c("b", 0.0, Some(20), now),
        ];
        // Featured 10 minutes ago: cooling down, so the fair turn goes to the other stream...
        assert_eq!(
            switched(&decide(&lane("a", 480, now), &three, now, &t)),
            Some(("b", "fair"))
        );
        // ...unless it's the only other stream (no dead air).
        let alone = [c("a", 0.0, Some(0), now), c("cool", 0.0, Some(10), now)];
        assert_eq!(
            switched(&decide(&lane("a", 480, now), &alone, now, &t)),
            Some(("cool", "fair"))
        );
        // The only eligible stream holds indefinitely.
        assert_eq!(
            decide(&lane("a", 9000, now), &[c("a", 0.0, Some(0), now)], now, &t),
            Decision::Hold
        );
        // The featured stream ended: fall back to an eligible one at once.
        assert_eq!(
            switched(&decide(&lane("gone", 100, now), &three, now, &t)),
            Some(("b", "fallback"))
        );
        // Nothing live: clear.
        assert_eq!(
            decide(&lane("gone", 100, now), &[], now, &t),
            Decision::Clear
        );
        // Staff force wins and holds.
        let mut forced = lane("a", 10, now);
        forced.forced = Some("cool".into());
        assert_eq!(
            switched(&decide(&forced, &three, now, &t)),
            Some(("cool", "forced"))
        );
        forced.current = Some("cool".into());
        assert_eq!(decide(&forced, &three, now, &t), Decision::Hold);
    }

    #[test]
    fn a_merged_co_stream_is_one_unit() {
        let now = Utc::now();
        let t = t();
        let mut squad = c("host", 0.0, Some(0), now);
        squad.members = vec!["host".into(), "guest".into()];
        let cands = [squad, c("solo", 0.0, Some(60), now)];
        // Showing any member is showing the unit: it holds, and a fair turn skips the whole unit.
        assert_eq!(
            decide(&lane("guest", 100, now), &cands, now, &t),
            Decision::Hold
        );
        assert_eq!(
            switched(&decide(&lane("guest", 480, now), &cands, now, &t)),
            Some(("solo", "fair"))
        );
        // Staff forcing one member shows that member and holds while any member is showing.
        let mut forced = lane("solo", 10, now);
        forced.forced = Some("guest".into());
        assert_eq!(
            switched(&decide(&forced, &cands, now, &t)),
            Some(("guest", "forced"))
        );
        forced.current = Some("host".into());
        assert_eq!(decide(&forced, &cands, now, &t), Decision::Hold);
        // A squad with a never-featured member still waits out its cooldown if another member was
        // just featured: the wait orders turns, the latest feature sets the cooldown.
        let mut fresh = c("again", 0.0, None, now);
        fresh.members = vec!["again".into(), "newbie".into()];
        fresh.recent = Some(now - Duration::minutes(5));
        let cands = [
            fresh,
            c("waiting", 0.0, Some(60), now),
            c("showing", 0.0, Some(0), now),
        ];
        assert_eq!(
            switched(&decide(&lane("showing", 480, now), &cands, now, &t)),
            Some(("waiting", "fair"))
        );
    }

    /// A day on one lane. `game(stream, minute)` says who is in a game moment. Returns the share of
    /// game moments whose end was on screen and the longest any stream waited, in minutes.
    fn day(streams: usize, game: impl Fn(usize, f64) -> bool) -> (f64, f64) {
        let t = t();
        let start = Utc::now();
        let ids: Vec<String> = (0..streams).map(|i| format!("s{i:02}")).collect();
        let mut last: HashMap<String, DateTime<Utc>> = HashMap::new();
        // When each stream was on screen for a moment, a tick at a time.
        let mut moments: HashMap<String, Vec<DateTime<Utc>>> = HashMap::new();
        let mut state = LaneState::default();
        let mut run = start;
        let (mut ends, mut shown, mut longest) = (0, 0, 0.0f64);
        for tick in 0..24 * 360 {
            let now = start + Duration::seconds(tick * 10);
            let minute = |at: i64| at as f64 / 6.0;
            // The signal lingers 30 seconds after the last read.
            let seen = |i: usize| (0..=3).any(|back| game(i, minute(tick - back)));
            let cands: Vec<Candidate> = (0..streams)
                .map(|i| {
                    let last = last.get(&ids[i]).map(|at| (now - *at).num_minutes());
                    let mut one = if seen(i) {
                        g(&ids[i], last, now)
                    } else {
                        c(&ids[i], 0.0, last, now)
                    };
                    one.moment_seconds = moments.get(&ids[i]).map_or(0, |all| {
                        10 * all
                            .iter()
                            .filter(|at| now - **at < Duration::hours(1))
                            .count() as i64
                    });
                    one
                })
                .collect();
            state.moments_seconds = if state.moments > 0 {
                (now - run).num_seconds()
            } else {
                0
            };
            if let Decision::Switch {
                broadcast, kind, ..
            } = decide(&state, &cands, now, &t)
            {
                state.game_turn = kind == "moment";
                if kind == "moment" {
                    if state.moments == 0 {
                        run = now;
                    }
                    state.moments += 1;
                } else {
                    state.moments = 0;
                }
                state.current = Some(broadcast);
                state.since = Some(now);
            }
            let current = state.current.clone().unwrap();
            last.insert(current.clone(), now);
            if state.moments > 0 {
                moments.entry(current.clone()).or_default().push(now);
            }
            for (i, id) in ids.iter().enumerate() {
                let waited = now - last.get(id).copied().unwrap_or(start);
                longest = longest.max(waited.num_seconds() as f64 / 60.0);
                if game(i, minute(tick)) && !game(i, minute(tick + 1)) {
                    ends += 1;
                    shown += usize::from(*id == current);
                }
            }
        }
        (
            100.0 * f64::from(shown as u32) / f64::from(ends.max(1)),
            longest,
        )
    }
    /// 22-minute matches starting at different times, the last 3 minutes an endgame.
    fn matches(playing: usize) -> impl Fn(usize, f64) -> bool {
        move |i, minute| {
            let offset = i as f64 * 22.0 / playing as f64 * 1.37;
            i < playing && minute >= 0.0 && (minute + offset) % 22.0 >= 19.0
        }
    }

    #[test]
    fn finishes_are_shown_and_every_turn_comes() {
        for n in [2usize, 4, 8] {
            // Everyone in matches, and half in something MAGNet can't read. (Strict alternation
            // showed about a third of these finishes.)
            for playing in [n, n / 2] {
                let (finishes, wait) = day(n, matches(playing));
                assert!(finishes >= 70.0, "{n} live, {playing} playing: {finishes}%");
                assert!(
                    wait <= 8.0 * n as f64,
                    "{n} live, {playing} playing: {wait} min"
                );
            }
        }
        // The worst days: some streams in 10-minute moments with a break between them, the rest
        // quiet. Without `moments_run_seconds` 5 of 20 breaks this.
        for (n, busy, every) in [
            (4usize, 1usize, 16.5),
            (4, 3, 11.7),
            (8, 4, 11.7),
            (8, 8, 11.7),
            (20, 1, 11.7),
            (20, 5, 11.7),
        ] {
            let long = |i: usize, minute: f64| {
                i < busy && (minute + i as f64 * 4.3).rem_euclid(every) < 10.0
            };
            let (_, wait) = day(n, long);
            assert!(wait <= 11.0 * n as f64, "{n} live, {busy} busy: {wait} min");
        }
        // One stream faking moments, 10 minutes on and 2 off all day: seven quiet ones still get
        // their turns.
        let (_, wait) = day(8, |i, minute| i == 0 && minute.rem_euclid(12.0) < 10.0);
        assert!(wait <= 11.0 * 8.0, "{wait} min");
    }
}
