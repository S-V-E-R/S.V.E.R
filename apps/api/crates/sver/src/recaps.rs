//! Monthly and yearly recaps (docs/RECAPS.md): what a person watched and did, and how their channel
//! grew. `tick` works out each closed month once, before the raw visits are deleted; a year adds up
//! its months. Private to the account, and never used for discovery, factions or money.
use crate::{
    App,
    analytics::{KEEP_DAYS, round},
    profiles::{self, Fail, Res},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    routing::get,
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Datelike, Duration, Months, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::PgConnection;
use std::{
    collections::HashMap,
    sync::atomic::{AtomicI64, Ordering},
};

/// Hours after a month ends (UTC) before it is worked out: the last day's totals have settled by then
/// (`analytics::rollup` rewrites the two days before today).
const SETTLE_HOURS: i64 = 26;

fn first_of_month(day: NaiveDate) -> NaiveDate {
    day.with_day(1).unwrap_or(day)
}

/// Works out one month for everyone who has recaps on, or only `user`. Rows already there stay.
// ponytail: one pass over the month's visits for everyone; batch by user past a few million visits.
async fn work_out(
    db: &mut PgConnection,
    month: NaiveDate,
    today: NaiveDate,
    user: Option<&str>,
) -> Res<()> {
    // A month whose visits are already partly deleted gets no viewing figures rather than wrong ones.
    let visits_kept = month > today - Duration::days(KEEP_DAYS);
    sqlx::query("INSERT INTO recap_channels(user_id,month,channel_id,seconds,streams)
        SELECT u.id,$1,w.channel_id,sum(w.seconds),count(DISTINCT w.broadcast_id)::int
        FROM watch_visits w JOIN users u ON u.id=substr(w.viewer_key,3)
        WHERE $3 AND w.counted AND w.seconds>0 AND w.viewer_key LIKE 'u:%' AND w.channel_id<>u.id AND u.recaps AND ($2::text IS NULL OR u.id=$2)
          AND w.started_at>=($1::date)::timestamp AT TIME ZONE 'UTC' AND w.started_at<($1::date+interval '1 month') AT TIME ZONE 'UTC'
        GROUP BY 1,3 ON CONFLICT DO NOTHING")
        .bind(month).bind(user).bind(visits_kept).execute(&mut *db).await?;
    sqlx::query("WITH p AS (SELECT ($1::date)::timestamp AT TIME ZONE 'UTC' AS lo,($1::date+interval '1 month') AT TIME ZONE 'UTC' AS hi),
        v AS MATERIALIZED (SELECT substr(w.viewer_key,3) AS user_id,w.broadcast_id,w.started_at AS s,w.last_at AS e,w.seconds,
              w.seconds/greatest(extract(epoch FROM w.last_at-w.started_at),1)::float8 AS rate
            FROM p,watch_visits w WHERE $3 AND w.counted AND w.seconds>0 AND w.viewer_key LIKE 'u:%' AND w.channel_id<>substr(w.viewer_key,3)
              AND ($2::text IS NULL OR w.viewer_key='u:'||$2) AND w.started_at>=p.lo AND w.started_at<p.hi),
        vt AS (SELECT user_id,sum(seconds) AS seconds,count(DISTINCT broadcast_id) AS streams,
              jsonb_agg(DISTINCT extract(day FROM s AT TIME ZONE 'UTC')::int) AS days FROM v GROUP BY 1),
        vh AS (SELECT user_id,jsonb_object_agg(hour,round(seconds)) AS hours FROM (
              SELECT v.user_id,extract(hour FROM h AT TIME ZONE 'UTC')::int AS hour,
                sum(v.rate*extract(epoch FROM least(v.e,h+interval '1 hour')-greatest(v.s,h))) AS seconds
              FROM v,generate_series(date_trunc('hour',v.s),v.e,interval '1 hour') h GROUP BY 1,2) x GROUP BY 1),
        vc AS (SELECT user_id,jsonb_agg(jsonb_build_object('name',name,'seconds',round(seconds)) ORDER BY seconds DESC,name) AS categories FROM (
              SELECT v.user_id,c.name,sum(v.rate*extract(epoch FROM least(v.e,coalesce(c.ended_at,v.e))-greatest(v.s,c.started_at))) AS seconds
              FROM v JOIN broadcast_categories c ON c.broadcast_id=v.broadcast_id AND c.started_at<v.e AND coalesce(c.ended_at,v.e)>v.s
              WHERE c.name<>'Uncategorized' GROUP BY 1,2) x GROUP BY 1),
        x AS (SELECT user_id,sum(xp)::bigint AS xp,(count(*) FILTER (WHERE source='chat' AND xp>0)) AS chat_days FROM xp_days
            WHERE day>=$1 AND day<$1::date+interval '1 month' AND ($2::text IS NULL OR user_id=$2) GROUP BY 1),
        l AS (SELECT channel_id AS user_id,sum(live_seconds) AS live,sum(watch_seconds) AS watch,sum(visits) AS visits,max(peak_viewers) AS peak,
              coalesce(sum(avg_viewers*live_seconds),0) AS weighted,coalesce(sum(live_seconds) FILTER (WHERE avg_viewers IS NOT NULL),0) AS measured,
              sum(new_follows) AS gained,sum(lost_follows) AS lost,sum(chat_messages) AS messages,
              jsonb_agg(extract(day FROM day)::int ORDER BY day) FILTER (WHERE live_seconds>0) AS days
            FROM analytics_days WHERE day>=$1 AND day<$1::date+interval '1 month' AND ($2::text IS NULL OR channel_id=$2) GROUP BY 1 HAVING sum(live_seconds)>0)
        INSERT INTO recaps(user_id,month,viewer,creator)
        SELECT u.id,$1,jsonb_build_object('seconds',coalesce(vt.seconds,0),'streams',coalesce(vt.streams,0),'days',coalesce(vt.days,'[]'),
            'hours',coalesce(vh.hours,'{}'),'categories',coalesce(vc.categories,'[]'),'xp',coalesce(x.xp,0),'chat_days',coalesce(x.chat_days,0),
            'follows',(SELECT count(*) FROM follows f WHERE f.follower_id=u.id AND f.created_at>=p.lo AND f.created_at<p.hi),
            'clips',(SELECT count(*) FROM videos c WHERE c.clipper_id=u.id AND c.kind='CLIP' AND c.created_at>=p.lo AND c.created_at<p.hi),
            'achievements',(SELECT count(*) FROM user_achievements a WHERE a.user_id=u.id AND a.earned_at>=p.lo AND a.earned_at<p.hi),
            'influence',(SELECT coalesce(sum(i.points),0)::bigint FROM faction_influence i WHERE i.user_id=u.id AND i.happened_at>=p.lo AND i.happened_at<p.hi)),
          CASE WHEN l.user_id IS NOT NULL THEN jsonb_build_object('live_seconds',l.live,'watch_seconds',l.watch,'visits',l.visits,'peak',l.peak,
            'weighted',l.weighted,'measured',l.measured,'gained',l.gained,'lost',l.lost,'messages',l.messages,'days',l.days,
            'streams',(SELECT count(*) FROM broadcasts b WHERE b.owner_id=u.id AND b.confirmed_live_at IS NOT NULL AND b.started_at>=p.lo AND b.started_at<p.hi),
            'viewers',(SELECT CASE WHEN $3 THEN count(DISTINCT w.viewer_key) END FROM watch_visits w WHERE w.channel_id=u.id AND w.counted AND w.started_at>=p.lo AND w.started_at<p.hi),
            'categories',(SELECT coalesce(jsonb_agg(jsonb_build_object('name',name,'seconds',round(seconds)) ORDER BY seconds DESC,name),'[]') FROM (
                SELECT c.name,sum(extract(epoch FROM least(coalesce(c.ended_at,b.ended_at,p.hi),p.hi)-greatest(c.started_at,p.lo))) AS seconds
                FROM broadcast_categories c JOIN broadcasts b ON b.id=c.broadcast_id WHERE b.owner_id=u.id AND c.name<>'Uncategorized'
                  AND c.started_at<p.hi AND coalesce(c.ended_at,b.ended_at,p.hi)>p.lo GROUP BY 1) k),
            'best',(SELECT jsonb_build_object('started_at',b.started_at,'watch_seconds',w.seconds,'viewers',w.viewers,
                  'category',(SELECT name FROM broadcast_categories c WHERE c.broadcast_id=b.id ORDER BY c.started_at LIMIT 1),
                  'peak',(SELECT coalesce(max(counted),0) FROM integrity_snapshots s WHERE s.broadcast_id=b.id))
                FROM (SELECT broadcast_id,sum(seconds) AS seconds,count(DISTINCT viewer_key) AS viewers FROM watch_visits
                    WHERE $3 AND channel_id=u.id AND counted AND started_at>=p.lo AND started_at<p.hi GROUP BY 1 ORDER BY 2 DESC,1 LIMIT 1) w
                JOIN broadcasts b ON b.id=w.broadcast_id WHERE w.seconds>0)) END
        FROM p CROSS JOIN users u LEFT JOIN vt ON vt.user_id=u.id LEFT JOIN vh ON vh.user_id=u.id LEFT JOIN vc ON vc.user_id=u.id
          LEFT JOIN x ON x.user_id=u.id LEFT JOIN l ON l.user_id=u.id
        WHERE u.recaps AND ($2::text IS NULL OR u.id=$2) AND (vt.user_id IS NOT NULL OR x.xp>0 OR l.user_id IS NOT NULL)
        ON CONFLICT DO NOTHING")
        .bind(month).bind(user).bind(visits_kept).execute(db).await?;
    Ok(())
}

/// Closing a month and changing the setting take turns, so a month being worked out can't write rows
/// for someone who has just turned recaps off.
async fn take_turn(db: &mut PgConnection) -> Res<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('recaps'))")
        .execute(db)
        .await?;
    Ok(())
}

/// Works out every month that has closed by `now` and hasn't been, from the first day on record.
pub async fn close(app: &App, now: DateTime<Utc>) -> Res<()> {
    let open = first_of_month((now - Duration::hours(SETTLE_HOURS)).date_naive());
    let months: Vec<NaiveDate> = sqlx::query_scalar("SELECT m::date FROM generate_series((SELECT date_trunc('month',min(day)::timestamp) FROM analytics_days),$1::date::timestamp-interval '1 month',interval '1 month') m
        WHERE m::date NOT IN (SELECT month FROM recap_runs) ORDER BY 1")
        .bind(open).fetch_all(&app.db).await?;
    for month in months {
        let mut tx = app.db.begin().await?;
        take_turn(&mut tx).await?;
        work_out(&mut tx, month, now.date_naive(), None).await?;
        sqlx::query("INSERT INTO recap_runs(month) VALUES($1)")
            .bind(month)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    Ok(())
}

static LAST_RUN: AtomicI64 = AtomicI64::new(0);
/// With the jobs loop, at most once an hour.
pub async fn tick(app: &App) -> Res<()> {
    let now = Utc::now();
    if now.timestamp() - LAST_RUN.load(Ordering::Relaxed) < 3600 {
        return Ok(());
    }
    LAST_RUN.store(now.timestamp(), Ordering::Relaxed);
    close(app, now).await
}

/// The first and last month of "2026" or "2026-12", or None.
fn period(raw: &str) -> Option<(NaiveDate, NaiveDate)> {
    let digits = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse().ok())?
    };
    match raw.len() {
        4 => {
            let year: u32 = digits(raw)?;
            Some((
                NaiveDate::from_ymd_opt(year as i32, 1, 1)?,
                NaiveDate::from_ymd_opt(year as i32, 12, 1)?,
            ))
        }
        7 => {
            let (year, month) = raw.split_once('-')?;
            let month = NaiveDate::from_ymd_opt(digits(year)? as i32, digits(month)?, 1)?;
            Some((month, month))
        }
        _ => None,
    }
}

type Row = (NaiveDate, Value, Option<Value>);
fn sum<'a>(parts: impl Iterator<Item = &'a Value>, key: &str) -> f64 {
    parts.filter_map(|p| p[key].as_f64()).sum()
}
/// The days in `days` (day-of-month lists) and the longest run of days in a row.
fn active<'a>(parts: impl Iterator<Item = (NaiveDate, &'a Value)>) -> (usize, usize) {
    let mut days: Vec<NaiveDate> = parts
        .flat_map(|(month, p)| {
            p["days"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(move |d| month.with_day(d.as_u64()? as u32))
        })
        .collect();
    days.sort();
    days.dedup();
    let (mut best, mut run) = (0, 0);
    for (i, d) in days.iter().enumerate() {
        run = if i > 0 && days[i - 1].succ_opt() == Some(*d) {
            run + 1
        } else {
            1
        };
        best = best.max(run);
    }
    (days.len(), best)
}
/// The five categories with the most time, across the months.
fn categories<'a>(parts: impl Iterator<Item = &'a Value>) -> Vec<Value> {
    let mut by: HashMap<&str, f64> = HashMap::new();
    for c in parts.flat_map(|p| p["categories"].as_array().into_iter().flatten()) {
        if let (Some(name), Some(seconds)) = (c["name"].as_str(), c["seconds"].as_f64()) {
            *by.entry(name).or_default() += seconds;
        }
    }
    let mut all: Vec<_> = by.into_iter().collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    all.iter()
        .take(5)
        .map(|(name, seconds)| json!({"name":name,"hours":hours(*seconds)}))
        .collect()
}
/// Precise enough for the page to say minutes when there's less than an hour.
fn hours(seconds: f64) -> Value {
    json!(round(seconds / 3600.0, 3))
}
/// Viewer figures over some months.
fn viewer_totals(rows: &[Row]) -> Value {
    let parts = || rows.iter().map(|r| &r.1);
    let (days, run) = active(rows.iter().map(|r| (r.0, &r.1)));
    let mut out = Map::from_iter([
        ("hours".to_string(), hours(sum(parts(), "seconds"))),
        ("days".into(), json!(days)),
        ("longest_run".into(), json!(run)),
        ("categories".into(), json!(categories(parts()))),
    ]);
    for key in [
        "streams",
        "xp",
        "chat_days",
        "follows",
        "clips",
        "achievements",
        "influence",
    ] {
        out.insert(key.into(), json!(sum(parts(), key) as i64));
    }
    out.into()
}
/// Channel figures over some months; None if the channel was never live in them.
fn creator_totals(rows: &[Row]) -> Option<Value> {
    let live: Vec<(NaiveDate, &Value)> = rows
        .iter()
        .filter_map(|r| Some((r.0, r.2.as_ref()?)))
        .collect();
    if live.is_empty() {
        return None;
    }
    let parts = || live.iter().map(|r| r.1);
    let (days, run) = active(live.iter().copied());
    let measured = sum(parts(), "measured");
    let (gained, lost) = (sum(parts(), "gained"), sum(parts(), "lost"));
    let best = parts()
        .map(|p| &p["best"])
        .filter(|b| b.is_object())
        .max_by(|a, b| {
            let watched = |v: &Value| v["watch_seconds"].as_f64().unwrap_or(0.0);
            watched(a).total_cmp(&watched(b))
        })
        .map(|b| {
            let mut b = b.clone();
            b["watch_hours"] = hours(b["watch_seconds"].as_f64().unwrap_or(0.0));
            if let Some(o) = b.as_object_mut() {
                o.remove("watch_seconds");
            }
            b
        });
    Some(json!({
        "live_hours":hours(sum(parts(), "live_seconds")),"watch_hours":hours(sum(parts(), "watch_seconds")),
        "streams":sum(parts(), "streams") as i64,"days":days,"longest_run":run,
        "visits":sum(parts(), "visits") as i64,"messages":sum(parts(), "messages") as i64,
        "gained":gained as i64,"lost":lost as i64,"net_follows":(gained - lost) as i64,
        "peak":parts().filter_map(|p| p["peak"].as_i64()).max().unwrap_or(0),
        "avg_viewers":(measured > 0.0).then(|| round(sum(parts(), "weighted") / measured, 1)),
        // Different people can't be added up across months.
        "viewers":(live.len() == 1 && rows.len() == 1).then(|| live[0].1["viewers"].clone()),
        "categories":categories(parts()),"best":best,
    }))
}
async fn rows(db: &mut PgConnection, user: &str, from: NaiveDate, to: NaiveDate) -> Res<Vec<Row>> {
    Ok(sqlx::query_as("SELECT month,viewer,creator FROM recaps WHERE user_id=$1 AND month BETWEEN $2 AND $3 ORDER BY month")
        .bind(user).bind(from).bind(to).fetch_all(db).await?)
}
/// Whether the month (a year's December, for a year) has been worked out.
async fn closed(db: &mut PgConnection, month: NaiveDate) -> Res<bool> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM recap_runs WHERE month=$1)")
            .bind(month)
            .fetch_one(db)
            .await?,
    )
}

/// The recap to point at on the homepage: last year's all January, otherwise last month's for the
/// first week of the month.
fn fresh(today: NaiveDate, years: &[String], months: &[String]) -> Option<String> {
    let last = first_of_month(today) - Months::new(1);
    let year = last.format("%Y").to_string();
    let month = last.format("%Y-%m").to_string();
    if today.month() == 1 && years.contains(&year) {
        Some(year)
    } else {
        (today.day() <= 8 && months.contains(&month)).then_some(month)
    }
}

/// GET /api/me/recaps: the signed-in person's recaps, newest first.
async fn list(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let (on, months, years): (bool, Vec<String>, Vec<String>) = sqlx::query_as("SELECT u.recaps,
          ARRAY(SELECT to_char(month,'YYYY-MM') FROM recaps WHERE user_id=u.id ORDER BY month DESC),
          ARRAY(SELECT DISTINCT to_char(r.month,'YYYY') FROM recaps r WHERE r.user_id=u.id
            AND EXISTS(SELECT 1 FROM recap_runs d WHERE d.month=(date_trunc('year',r.month::timestamp)+interval '11 months')::date) ORDER BY 1 DESC)
        FROM users u WHERE u.id=$1")
        .bind(&user.id).fetch_one(&app.db).await?;
    let fresh = fresh(Utc::now().date_naive(), &years, &months);
    Ok(Json(
        json!({"on":on,"years":years,"months":months,"fresh":fresh}),
    ))
}

/// GET /api/me/recaps/{2026|2026-12}: one recap, the signed-in person's own only.
async fn show(State(app): State<App>, jar: CookieJar, Path(raw): Path<String>) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let (from, to) = period(&raw).ok_or_else(Fail::missing)?;
    let mut db = app.db.acquire().await?;
    let mine = rows(&mut db, &user.id, from, to).await?;
    if mine.is_empty() || !closed(&mut db, to).await? {
        return Err(Fail::missing());
    }
    let mut viewer = viewer_totals(&mine);
    // Someone they blocked, or who blocked them, stays out of the list.
    let (channels, mut top): (i64, Value) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH t AS (SELECT channel_id,sum(seconds) AS seconds,sum(streams) AS streams FROM recap_channels WHERE user_id=$1 AND month BETWEEN $2 AND $3 GROUP BY 1)
        SELECT (SELECT count(*) FROM t),(SELECT coalesce(jsonb_agg(jsonb_build_object('channel',chip,'hours',round((seconds/3600)::numeric,3),'streams',streams,'following_since',since) ORDER BY seconds DESC,id),'[]')
          FROM (SELECT c.id,t.seconds,t.streams,{chip} AS chip,(SELECT created_at FROM follows f WHERE f.follower_id=$1 AND f.following_id=c.id) AS since
            FROM t JOIN channel_users c ON c.id=t.channel_id
            WHERE c.deleted_at IS NULL AND NOT EXISTS(SELECT 1 FROM user_blocks b WHERE (b.blocker_id=$1 AND b.blocked_id=c.id) OR (b.blocker_id=c.id AND b.blocked_id=$1))
            ORDER BY t.seconds DESC,c.id LIMIT 5) x)",
        // Fixed SQL built from a constant alias, nothing from the request.
        chip = profiles::chip_sql("c")
    )))
    .bind(&user.id).bind(from).bind(to).fetch_one(&mut *db).await?;
    profiles::hydrate(&app, &mut top);
    viewer["channels"] = json!(channels);
    viewer["top"] = top;
    // Hours are UTC; the page moves each month to the reader's own time.
    viewer["rhythm"] = mine
        .iter()
        .map(|r| json!({"month":r.0,"hours":r.1["hours"]}))
        .collect();
    let back = Months::new(if from == to { 1 } else { 12 });
    let before = rows(&mut db, &user.id, from - back, to - back).await?;
    let previous = (!before.is_empty())
        .then(|| json!({"viewer":viewer_totals(&before),"creator":creator_totals(&before)}));
    let months: Vec<Value> = mine
        .iter()
        .map(|r| {
            let row = std::slice::from_ref(r);
            json!({"month":r.0,"viewer":viewer_totals(row),"creator":creator_totals(row)})
        })
        .collect();
    Ok(Json(
        json!({"period":raw,"viewer":viewer,"creator":creator_totals(&mine),"previous":previous,"months":months}),
    ))
}

#[derive(Deserialize)]
struct Setting {
    on: bool,
}
/// PUT /api/me/recaps {on}: off deletes every recap and stops new ones; on works out again what the
/// records still kept allow.
async fn set(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Setting>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::rate(&app, format!("recaps:{}", user.id), 10, 3600).await?;
    let mut tx = app.db.begin().await?;
    take_turn(&mut tx).await?;
    sqlx::query("UPDATE users SET recaps=$2 WHERE id=$1")
        .bind(&user.id)
        .bind(input.on)
        .execute(&mut *tx)
        .await?;
    if input.on {
        let months: Vec<NaiveDate> = sqlx::query_scalar("SELECT month FROM recap_runs ORDER BY 1")
            .fetch_all(&mut *tx)
            .await?;
        for month in months {
            work_out(&mut tx, month, Utc::now().date_naive(), Some(&user.id)).await?;
        }
    } else {
        for sql in [
            "DELETE FROM recaps WHERE user_id=$1",
            "DELETE FROM recap_channels WHERE user_id=$1",
        ] {
            sqlx::query(sql).bind(&user.id).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(Json(json!({"on":input.on})))
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/me/recaps", get(list).put(set))
        .route("/api/me/recaps/{period}", get(show))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    #[test]
    fn periods() {
        assert_eq!(period("2026"), Some((day("2026-01-01"), day("2026-12-01"))));
        assert_eq!(
            period("2026-02"),
            Some((day("2026-02-01"), day("2026-02-01")))
        );
        for bad in [
            "", "26", "2026-13", "2026-00", "2026-1", "+026", "2026-+1", "2026/02",
        ] {
            assert_eq!(period(bad), None, "{bad}");
        }
    }
    #[test]
    fn home_points_at_a_fresh_recap() {
        let (years, months) = (vec!["2026".to_string()], vec!["2026-12".to_string()]);
        let at = |d: &str| fresh(day(d), &years, &months);
        assert_eq!(at("2027-01-31").as_deref(), Some("2026"));
        assert_eq!(at("2027-02-01"), None);
        assert_eq!(
            fresh(day("2027-01-08"), &[], &months).as_deref(),
            Some("2026-12")
        );
        assert_eq!(fresh(day("2027-01-09"), &[], &months), None);
    }
    #[test]
    fn runs_cross_months() {
        let rows = [
            (day("2026-11-01"), json!({"days":[3,29,30]})),
            (day("2026-12-01"), json!({"days":[1,2,9]})),
        ];
        assert_eq!(active(rows.iter().map(|r| (r.0, &r.1))), (6, 4));
    }
}
