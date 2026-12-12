//! Daily totals per channel and per Beacon (docs/ANALYTICS.md "Daily totals"). The raw tables are
//! kept 90 days or less; `analytics_days` and `beacon_days` keep one row per UTC day indefinitely
//! (deleted with the account) so the Studio can show a year. Totals only, never a viewer.
use crate::{App, profiles::Res};
use chrono::{Duration, NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, AtomicI64, Ordering},
};

/// Per-Beacon daily views, watch time and completions in [$2, $3], owners filtered by $1 (inside
/// `bp` and `bc` too: both are read twice, so Postgres builds them before `bd` filters).
macro_rules! beacon_cte {
    () => {
        "bp AS (SELECT beacon_id,day,count(*)::int AS views,sum(watched_seconds)::float8 AS seconds FROM beacon_playback WHERE counted AND day BETWEEN $2 AND $3
            AND ($1::text IS NULL OR beacon_id IN (SELECT id FROM beacons WHERE owner_id=$1)) GROUP BY 1,2),
        bc AS (SELECT beacon_id,day,count(*)::int AS completions FROM beacon_events WHERE kind='COMPLETION' AND day BETWEEN $2 AND $3 AND ($1::text IS NULL OR owner_id=$1) GROUP BY 1,2),
        bd AS (SELECT x.beacon_id,x.day,be.owner_id,coalesce(bp.views,0) AS views,coalesce(bp.seconds,0) AS seconds,coalesce(bc.completions,0) AS completions
            FROM (SELECT beacon_id,day FROM bp UNION SELECT beacon_id,day FROM bc) x JOIN beacons be ON be.id=x.beacon_id
            LEFT JOIN bp ON bp.beacon_id=x.beacon_id AND bp.day=x.day LEFT JOIN bc ON bc.beacon_id=x.beacon_id AND bc.day=x.day
            WHERE ($1::text IS NULL OR be.owner_id=$1))"
    };
}

/// `raw`: one row per channel ($1, or all with NULL) and UTC day in [$2, $3] with any activity,
/// in `analytics_days` column order, computed from the raw tables.
macro_rules! raw_days {
    () => {
        concat!(
            "b AS (SELECT ($2::date)::timestamp AT TIME ZONE 'UTC' AS lo,($3::date+1)::timestamp AT TIME ZONE 'UTC' AS hi),
        w AS (SELECT channel_id,(started_at AT TIME ZONE 'UTC')::date AS day,sum(seconds)::float8 AS watch,
            coalesce(sum(seconds) FILTER (WHERE source IN ('home','magnet','magnet_channel','browse','search','suggestion','faction')),0)::float8 AS discovery,
            count(*)::int AS visits,count(DISTINCT viewer_key)::int AS viewers
            FROM b,watch_visits WHERE counted AND started_at>=b.lo AND started_at<b.hi AND ($1::text IS NULL OR channel_id=$1) GROUP BY 1,2),
        l AS (SELECT br.owner_id AS channel_id,d::date AS day,
            sum(extract(epoch FROM least(coalesce(br.ended_at,now()),(d+interval '1 day') AT TIME ZONE 'UTC')-greatest(br.started_at,d AT TIME ZONE 'UTC')))::float8 AS seconds
            FROM b,broadcasts br,generate_series((greatest(br.started_at,b.lo) AT TIME ZONE 'UTC')::date::timestamp,
                ((least(coalesce(br.ended_at,now()),b.hi)-interval '1 microsecond') AT TIME ZONE 'UTC')::date::timestamp,interval '1 day') d
            WHERE br.started_at<b.hi AND coalesce(br.ended_at,now())>b.lo AND ($1::text IS NULL OR br.owner_id=$1) GROUP BY 1,2),
        m AS (SELECT br.owner_id AS channel_id,date_trunc('minute',s.taken_at) AS minute,max(s.counted+s.trusted) AS n
            FROM b,integrity_snapshots s JOIN broadcasts br ON br.id=s.broadcast_id
            WHERE s.taken_at>=b.lo AND s.taken_at<b.hi AND ($1::text IS NULL OR br.owner_id=$1) GROUP BY 1,2),
        p AS (SELECT channel_id,(minute AT TIME ZONE 'UTC')::date AS day,max(n)::int AS peak,avg(n)::float8 AS avg FROM m GROUP BY 1,2),
        f AS (SELECT channel_id,(at AT TIME ZONE 'UTC')::date AS day,count(*)::int AS n
            FROM b,follow_gains WHERE at>=b.lo AND at<b.hi AND ($1::text IS NULL OR channel_id=$1) GROUP BY 1,2),
        fl AS (SELECT channel_id,(at AT TIME ZONE 'UTC')::date AS day,count(*)::int AS n
            FROM b,follow_losses WHERE at>=b.lo AND at<b.hi AND ($1::text IS NULL OR channel_id=$1) GROUP BY 1,2),
        c AS (SELECT channel_id,(created_at AT TIME ZONE 'UTC')::date AS day,count(*)::int AS messages,count(DISTINCT author_id)::int AS chatters
            FROM b,chat_messages WHERE squad_id IS NULL AND channel_id IS NOT NULL AND created_at>=b.lo AND created_at<b.hi AND ($1::text IS NULL OR channel_id=$1) GROUP BY 1,2),
        vv AS (SELECT v.owner_id AS channel_id,(coalesce(vp.counted_at,vp.started_at) AT TIME ZONE 'UTC')::date AS day,
            (count(*) FILTER (WHERE v.kind='VOD'))::int AS vod,(count(*) FILTER (WHERE v.kind='HIGHLIGHT'))::int AS highlight,(count(*) FILTER (WHERE v.kind='CLIP'))::int AS clip
            FROM b,video_playback vp JOIN videos v ON v.id=vp.video_id
            WHERE vp.counted AND coalesce(vp.counted_at,vp.started_at)>=b.lo AND coalesce(vp.counted_at,vp.started_at)<b.hi AND v.owner_id IS NOT NULL AND ($1::text IS NULL OR v.owner_id=$1) GROUP BY 1,2),
        ",
            beacon_cte!(),
            ",
        bo AS (SELECT owner_id AS channel_id,day,sum(views)::int AS views,sum(seconds)::float8 AS seconds,sum(completions)::int AS completions FROM bd WHERE owner_id IS NOT NULL GROUP BY 1,2),
        k AS (SELECT channel_id,day FROM w UNION SELECT channel_id,day FROM l UNION SELECT channel_id,day FROM p UNION SELECT channel_id,day FROM f
            UNION SELECT channel_id,day FROM fl UNION SELECT channel_id,day FROM c UNION SELECT channel_id,day FROM vv UNION SELECT channel_id,day FROM bo),
        raw AS (SELECT * FROM (SELECT k.channel_id,k.day,coalesce(w.watch,0) AS watch_seconds,coalesce(w.discovery,0) AS discovery_seconds,
              coalesce(w.visits,0) AS visits,coalesce(w.viewers,0) AS viewers,coalesce(l.seconds,0) AS live_seconds,coalesce(p.peak,0) AS peak_viewers,p.avg AS avg_viewers,
              coalesce(f.n,0) AS new_follows,coalesce(fl.n,0) AS lost_follows,coalesce(c.messages,0) AS chat_messages,coalesce(c.chatters,0) AS chatters,
              coalesce(vv.vod,0) AS vod_views,coalesce(vv.highlight,0) AS highlight_views,coalesce(vv.clip,0) AS clip_views,
              coalesce(bo.views,0) AS beacon_views,coalesce(bo.seconds,0) AS beacon_seconds,coalesce(bo.completions,0) AS beacon_completions
            FROM k LEFT JOIN w ON w.channel_id=k.channel_id AND w.day=k.day LEFT JOIN l ON l.channel_id=k.channel_id AND l.day=k.day
            LEFT JOIN p ON p.channel_id=k.channel_id AND p.day=k.day LEFT JOIN f ON f.channel_id=k.channel_id AND f.day=k.day
            LEFT JOIN fl ON fl.channel_id=k.channel_id AND fl.day=k.day LEFT JOIN c ON c.channel_id=k.channel_id AND c.day=k.day
            LEFT JOIN vv ON vv.channel_id=k.channel_id AND vv.day=k.day LEFT JOIN bo ON bo.channel_id=k.channel_id AND bo.day=k.day) r
          WHERE watch_seconds>0 OR visits>0 OR live_seconds>0 OR peak_viewers>0 OR new_follows>0 OR lost_follows>0 OR chat_messages>0
            OR vod_views>0 OR highlight_views>0 OR clip_views>0 OR beacon_views>0 OR beacon_completions>0)"
        )
    };
}

/// The `analytics_days` columns, in the order `raw` selects them.
macro_rules! columns {
    () => {
        "channel_id,day,watch_seconds,discovery_seconds,visits,viewers,live_seconds,peak_viewers,avg_viewers,new_follows,lost_follows,chat_messages,chatters,vod_views,highlight_views,clip_views,beacon_views,beacon_seconds,beacon_completions"
    };
}

/// A DayRow (docs/ANALYTICS.md) from a row shaped like `analytics_days`, hours and average viewers
/// unrounded so sums stay exact (`rounded` before showing).
macro_rules! day_json {
    () => {
        "jsonb_build_object('day',to_char(day,'YYYY-MM-DD'),'watch_hours',watch_seconds/3600,'discovery_hours',discovery_seconds/3600,
          'visits',visits,'viewers',viewers,'live_hours',live_seconds/3600,'peak_viewers',peak_viewers,'avg_viewers',avg_viewers,
          'new_follows',new_follows,'lost_follows',lost_follows,'chat_messages',chat_messages,'chatters',chatters,'vod_views',vod_views,'highlight_views',highlight_views,
          'clip_views',clip_views,'beacon_views',beacon_views,'beacon_watch_hours',beacon_seconds/3600,'beacon_completions',beacon_completions)"
    };
}

/// DayRows (each with `channel_id`) for every channel, or just `channel`, and UTC day in
/// [from, to] with any activity, computed from the raw tables.
pub async fn day_rows(
    db: &mut PgConnection,
    channel: Option<&str>,
    from: NaiveDate,
    to: NaiveDate,
) -> Res<Vec<Value>> {
    Ok(sqlx::query_scalar(concat!(
        "WITH ",
        raw_days!(),
        " SELECT ",
        day_json!(),
        "||jsonb_build_object('channel_id',channel_id) FROM raw ORDER BY day,channel_id"
    ))
    .bind(channel)
    .bind(from)
    .bind(to)
    .fetch_all(db)
    .await?)
}

/// Inserts the days in [from, to] that have no row yet.
async fn roll(db: &mut PgConnection, from: NaiveDate, to: NaiveDate) -> Res<()> {
    sqlx::query(concat!(
        "WITH ",
        raw_days!(),
        " INSERT INTO analytics_days(",
        columns!(),
        ") SELECT ",
        columns!(),
        " FROM raw ON CONFLICT DO NOTHING"
    ))
    .bind(None::<&str>)
    .bind(from)
    .bind(to)
    .execute(&mut *db)
    .await?;
    sqlx::query(concat!(
        "WITH ",
        beacon_cte!(),
        " INSERT INTO beacon_days(beacon_id,day,views,watched_seconds,completions) SELECT beacon_id,day,views,seconds,completions FROM bd ON CONFLICT DO NOTHING"
    ))
    .bind(None::<&str>)
    .bind(from)
    .bind(to)
    .execute(db)
    .await?;
    Ok(())
}

static LAST_RUN: AtomicI64 = AtomicI64::new(0);
static BACKFILLED: AtomicBool = AtomicBool::new(false);
/// With the jobs loop, at most once an hour: rewrites yesterday and the day before (late heartbeats
/// settle; the Beacon prune keeps both), then once per process fills days in the 90 raw days that
/// have no row (chat and Beacon views are gone there, so those hold 0). The backfill starts at
/// today-89: today-90 is already partly pruned from the raw visits.
pub async fn tick(app: &App) -> Res<()> {
    let now = Utc::now().timestamp();
    if now - LAST_RUN.load(Ordering::Relaxed) < 3600 {
        return Ok(());
    }
    LAST_RUN.store(now, Ordering::Relaxed);
    let today = Utc::now().date_naive();
    let (from, to) = (today - Duration::days(2), today - Duration::days(1));
    let mut tx = app.db.begin().await?;
    for sql in [
        "DELETE FROM analytics_days WHERE day BETWEEN $1 AND $2",
        "DELETE FROM beacon_days WHERE day BETWEEN $1 AND $2",
    ] {
        sqlx::query(sql)
            .bind(from)
            .bind(to)
            .execute(&mut *tx)
            .await?;
    }
    roll(&mut tx, from, to).await?;
    tx.commit().await?;
    // ponytail: the backfill runs once per process (deploys restart it); a gap from a longer
    // outage without a restart waits for the next one.
    if !BACKFILLED.load(Ordering::Relaxed) {
        let mut db = app.db.acquire().await?;
        roll(
            &mut db,
            today - Duration::days(89),
            today - Duration::days(3),
        )
        .await?;
        BACKFILLED.store(true, Ordering::Relaxed);
    }
    Ok(())
}

/// One DayRow per UTC day from `from` to `to`, ascending and zero-filled: rolled-up days from
/// `analytics_days`, the rest (today, anything not rolled up yet) from the raw tables, which only
/// fully cover the days from today-89. Hours unrounded: see `rounded`.
pub async fn series(
    db: &mut PgConnection,
    channel: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Res<Vec<Value>> {
    let stored: Vec<Value> = sqlx::query_scalar(concat!(
        "SELECT ",
        day_json!(),
        " FROM analytics_days WHERE channel_id=$1 AND day BETWEEN $2 AND $3"
    ))
    .bind(channel)
    .bind(from)
    .bind(to)
    .fetch_all(&mut *db)
    .await?;
    let mut rows: HashMap<String, Value> = stored
        .into_iter()
        .map(|v| (v["day"].as_str().unwrap_or_default().to_string(), v))
        .collect();
    let days: Vec<NaiveDate> = from.iter_days().take_while(|d| *d <= to).collect();
    let raw_from = Utc::now().date_naive() - Duration::days(89);
    let missing: Vec<NaiveDate> = days
        .iter()
        .copied()
        .filter(|d| *d >= raw_from && !rows.contains_key(&day_key(*d)))
        .collect();
    if let (Some(first), Some(last)) = (missing.first(), missing.last()) {
        for mut v in day_rows(db, Some(channel), *first, *last).await? {
            let day = v["day"].as_str().unwrap_or_default().to_string();
            if let Some(o) = v.as_object_mut() {
                o.remove("channel_id");
            }
            rows.entry(day).or_insert(v);
        }
    }
    Ok(days
        .into_iter()
        .map(|d| rows.remove(&day_key(d)).unwrap_or_else(|| zero(d)))
        .collect())
}

/// A series ready to show: hours and average viewers rounded to 1 decimal.
pub fn rounded(mut rows: Vec<Value>) -> Vec<Value> {
    for r in &mut rows {
        for k in [
            "watch_hours",
            "discovery_hours",
            "live_hours",
            "beacon_watch_hours",
            "avg_viewers",
        ] {
            if let Some(x) = r[k].as_f64() {
                r[k] = json!(super::round(x, 1));
            }
        }
    }
    rows
}

fn day_key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn zero(d: NaiveDate) -> Value {
    json!({"day":day_key(d),"watch_hours":0,"discovery_hours":0,"visits":0,"viewers":0,"live_hours":0,
        "peak_viewers":0,"avg_viewers":null,"new_follows":0,"lost_follows":0,"chat_messages":0,"chatters":0,
        "vod_views":0,"highlight_views":0,"clip_views":0,"beacon_views":0,"beacon_watch_hours":0,"beacon_completions":0})
}
