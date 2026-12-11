//! Who watched a channel, as totals (docs/ANALYTICS.md "Audience"): device types, countries, age
//! brackets, new / casual / regular viewers and when they are on S.V.E.R. Creator report only;
//! the platform report never gets these.
use crate::profiles::Res;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgConnection;

/// The privacy floor: a bucket with fewer distinct viewers folds into `other`, and a section with
/// fewer is withheld (`null`).
const FLOOR: i64 = 10;

/// Sets `devices`, `countries`, `ages`, `loyalty` and `when` on the creator report, from the
/// channel's counted visits since `from`. `tz` is a validated IANA zone name. `when` is withheld
/// (`null`) under the floor like the buckets.
pub(super) async fn add(
    db: &mut PgConnection,
    channel: &str,
    from: DateTime<Utc>,
    tz: &str,
    out: &mut Value,
) -> Res<()> {
    const VISITS: &str =
        "FROM watch_visits w WHERE w.channel_id=$1 AND w.counted AND w.started_at>=$2";
    out["devices"] = buckets(
        db,
        channel,
        from,
        &format!("SELECT w.viewer_key,w.seconds,coalesce(w.device,'unknown') AS k {VISITS}"),
        100,
    )
    .await?;
    out["countries"] = buckets(
        db,
        channel,
        from,
        &format!("SELECT w.viewer_key,w.seconds,coalesce(w.country,'unknown') AS k {VISITS}"),
        10,
    )
    .await?;
    // Signed-in viewers with a date of birth, by their age when the visit started.
    let ages = buckets(db, channel, from, "SELECT w.viewer_key,w.seconds,CASE WHEN a<18 THEN '13-17' WHEN a<25 THEN '18-24' WHEN a<35 THEN '25-34' WHEN a<45 THEN '35-44' WHEN a<55 THEN '45-54' ELSE '55+' END AS k
        FROM watch_visits w JOIN users u ON u.id=substr(w.viewer_key,3) CROSS JOIN LATERAL (SELECT extract(year FROM age((w.started_at AT TIME ZONE 'UTC')::date,u.date_of_birth)) AS a) x
        WHERE w.channel_id=$1 AND w.counted AND w.started_at>=$2 AND w.viewer_key LIKE 'u:%' AND u.date_of_birth IS NOT NULL", 100).await?;
    out["ages"] = if ages.is_null() {
        Value::Null
    } else {
        let share: f64 = sqlx::query_scalar("SELECT coalesce(round((count(DISTINCT viewer_key) FILTER (WHERE viewer_key LIKE 'u:%'))::numeric/nullif(count(DISTINCT viewer_key),0),3),0)::float8
            FROM watch_visits WHERE channel_id=$1 AND counted AND started_at>=$2")
            .bind(channel).bind(from).fetch_one(&mut *db).await?;
        json!({"buckets":ages,"signed_in_share":share})
    };
    // New: first counted visit within the range. Regular: counted visits on 5 or more UTC days in
    // the last 90 (this wins over new). Casual: the rest.
    // Visits are kept 90 days, so who is new is only known when the range leaves history before it;
    // for 90 days and longer `new` is null and those viewers count as casual.
    out["loyalty"] = sqlx::query_scalar("WITH a AS (SELECT viewer_key,min(started_at) AS first,count(DISTINCT (started_at AT TIME ZONE 'UTC')::date) AS days,bool_or(started_at>=$2) AS seen
            FROM watch_visits WHERE channel_id=$1 AND counted AND started_at>=now()-interval '90 days' GROUP BY 1)
        SELECT jsonb_build_object('new',CASE WHEN $3 THEN count(*) FILTER (WHERE days<5 AND first>=$2) END,
          'casual',count(*) FILTER (WHERE days<5 AND (first<$2 OR NOT $3)),'regular',count(*) FILTER (WHERE days>=5)) FROM a WHERE seen")
        .bind(channel).bind(from).bind(from >= Utc::now() - chrono::Duration::days(60)).fetch_one(&mut *db).await?;
    // This channel's viewers, and when their counted visits to any channel started, in `tz`.
    // Withheld under the floor: for a few viewers it would show one person's viewing hours.
    let viewers: i64 = sqlx::query_scalar("SELECT count(DISTINCT viewer_key) FROM watch_visits WHERE channel_id=$1 AND counted AND started_at>=$2")
        .bind(channel).bind(from).fetch_one(&mut *db).await?;
    if viewers < FLOOR {
        out["when"] = Value::Null;
        return Ok(());
    }
    // ponytail: scans every visit in the range; index watch_visits(viewer_key, started_at) when it gets slow.
    let cells: Vec<Value> = sqlx::query_scalar("WITH mine AS (SELECT DISTINCT viewer_key FROM watch_visits WHERE channel_id=$1 AND counted AND started_at>=$2)
        SELECT jsonb_build_object('dow',d,'hour',h,'viewers',n) FROM (SELECT extract(dow FROM w.started_at AT TIME ZONE $3)::int AS d,extract(hour FROM w.started_at AT TIME ZONE $3)::int AS h,count(DISTINCT w.viewer_key) AS n
            FROM watch_visits w JOIN mine USING(viewer_key) WHERE w.counted AND w.started_at>=$2 GROUP BY 1,2) x ORDER BY d,h")
        .bind(channel).bind(from).bind(tz).fetch_all(&mut *db).await?;
    out["when"] = json!({"tz":tz,"cells":cells});
    Ok(())
}

/// Buckets of `visits` (a query giving `viewer_key`, `seconds` and the bucket `k`, with $1 the
/// channel and $2 the start; built from constants above, never from input), the largest `top` by
/// watch time kept when they have at least FLOOR distinct viewers and the rest folded into
/// `other`. Null when the whole section has fewer.
async fn buckets(
    db: &mut PgConnection,
    channel: &str,
    from: DateTime<Utc>,
    visits: &str,
    top: i64,
) -> Res<Value> {
    let section: Option<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("WITH v AS ({visits}),
            n AS (SELECT k,count(DISTINCT viewer_key) AS n,sum(seconds) AS s FROM v GROUP BY k),
            keep AS (SELECT k FROM n WHERE n>=$3 ORDER BY s DESC LIMIT $4),
            b AS (SELECT CASE WHEN k IN (SELECT k FROM keep) THEN k ELSE 'other' END AS key,viewer_key,seconds FROM v),
            t AS (SELECT count(DISTINCT viewer_key) AS n,sum(seconds) AS s FROM v)
        SELECT CASE WHEN (SELECT n FROM t)>=$3 THEN (SELECT jsonb_agg(jsonb_build_object('key',key,'viewers',viewers,'watch_hours',round((s/3600)::numeric,1),
              'share',coalesce(round((s/nullif((SELECT s FROM t),0))::numeric,3),0)) ORDER BY key='other',s DESC)
            FROM (SELECT key,count(DISTINCT viewer_key) AS viewers,sum(seconds) AS s FROM b GROUP BY key) x) END")))
        .bind(channel).bind(from).bind(FLOOR).bind(top).fetch_one(&mut *db).await?;
    Ok(section.unwrap_or(Value::Null))
}
