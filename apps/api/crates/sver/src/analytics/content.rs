//! What a channel's content brought (docs/ANALYTICS.md "Content"): live, VOD, Highlight, clip and
//! Beacon views, the top videos, Beacons and streams, live visits that came from content, and
//! per-category results. Totals only.
use super::{KEEP_DAYS, Range, creator_days, rollup, round, total};
use crate::{
    App,
    profiles::{self, Res},
};
use axum::{
    Json,
    extract::{Query, State},
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use sqlx::PgConnection;

/// GET /api/me/analytics/content?days=7|30|90|365: the signed-in streamer's content report.
pub(super) async fn content(
    State(app): State<App>,
    jar: CookieJar,
    Query(range): Query<Range>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let days = creator_days(&range)?;
    let now = Utc::now();
    let (from, raw_from) = (
        now - Duration::days(days),
        now - Duration::days(days.min(KEEP_DAYS)),
    );
    let first = now.date_naive() - Duration::days(days - 1);
    let mut db = app.db.acquire().await?;
    let series = rollup::series(&mut db, &user.id, first, now.date_naive()).await?;
    let (completions, likes, follows, joins): (i64, i64, i64, i64) = sqlx::query_as("SELECT count(*) FILTER (WHERE kind='COMPLETION'),
          (SELECT count(*) FROM beacon_likes l JOIN beacons b ON b.id=l.beacon_id WHERE b.owner_id=$1 AND l.created_at>=$2),
          count(*) FILTER (WHERE kind='FOLLOW'),count(*) FILTER (WHERE kind='LIVE_JOIN')
        FROM beacon_events WHERE owner_id=$1 AND created_at>=$2")
        .bind(&user.id).bind(from).fetch_one(&mut *db).await?;
    let count = |k: &str| total(&series, k) as i64;
    let kinds = json!({"live":{"watch_hours":round(total(&series, "watch_hours"), 1),"visits":count("visits")},
        "vod":{"views":count("vod_views")},"highlight":{"views":count("highlight_views")},"clip":{"views":count("clip_views")},
        "beacon":{"views":count("beacon_views"),"watch_hours":round(total(&series, "beacon_watch_hours"), 1),
            "completions":completions,"likes":likes,"follows":follows,"live_joins":joins}});
    // A view counts on the day it first counted (older rows: the day playback started).
    let videos: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',v.id,'title',v.title,'kind',v.kind,'status',v.status,'views',p.n,'lifetime_views',v.views,
          'avg_watch_minutes',round((p.s/60)::numeric,1),'duration_ms',nullif(v.duration_ms,0),'created_at',v.created_at)
        FROM videos v CROSS JOIN LATERAL (SELECT count(*) AS n,avg(watched_seconds) AS s FROM video_playback WHERE video_id=v.id AND counted AND coalesce(counted_at,started_at)>=$2) p
        WHERE v.owner_id=$1 AND v.status NOT IN ('DELETING','DELETED') ORDER BY p.n DESC,v.created_at DESC LIMIT 20")
        .bind(&user.id).bind(from).fetch_all(&mut *db).await?;
    // Beacon views: the daily totals where a day is rolled up, its playback rows otherwise.
    let beacons: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',b.id,'title',b.title,'views',x.views,'completions',e.c,'follows',e.f,'live_joins',e.j,
          'likes',(SELECT count(*) FROM beacon_likes l WHERE l.beacon_id=b.id AND l.created_at>=$2),
          'completion_rate',round(e.c::numeric/nullif(x.views,0),3))
        FROM beacons b
        CROSS JOIN LATERAL (SELECT coalesce((SELECT sum(views) FROM beacon_days d WHERE d.beacon_id=b.id AND d.day>=$3),0)
            +(SELECT count(*) FROM beacon_playback p WHERE p.beacon_id=b.id AND p.counted AND p.day>=$3 AND NOT EXISTS(SELECT 1 FROM beacon_days d WHERE d.beacon_id=b.id AND d.day=p.day)) AS views) x
        CROSS JOIN LATERAL (SELECT count(*) FILTER (WHERE kind='COMPLETION') AS c,count(*) FILTER (WHERE kind='FOLLOW') AS f,count(*) FILTER (WHERE kind='LIVE_JOIN') AS j
            FROM beacon_events WHERE beacon_id=b.id AND created_at>=$2) e
        WHERE b.owner_id=$1 AND b.status NOT IN ('DELETING','DELETED') ORDER BY x.views DESC,b.created_at DESC LIMIT 20")
        .bind(&user.id).bind(from).bind(first).fetch_all(&mut *db).await?;
    let broadcasts: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',b.id,'started_at',b.started_at,
          'category',(SELECT name FROM broadcast_categories c WHERE c.broadcast_id=b.id ORDER BY c.started_at LIMIT 1),
          'watch_hours',round((v.s/3600)::numeric,1),'viewers',v.n,
          'peak_viewers',coalesce((SELECT max(counted+trusted) FROM integrity_snapshots s WHERE s.broadcast_id=b.id),0))
        FROM (SELECT broadcast_id,sum(seconds) AS s,count(DISTINCT viewer_key) AS n FROM watch_visits WHERE channel_id=$1 AND counted AND started_at>=$2 GROUP BY 1 ORDER BY 2 DESC LIMIT 10) v
        JOIN broadcasts b ON b.id=v.broadcast_id ORDER BY v.s DESC")
        .bind(&user.id).bind(raw_from).fetch_all(&mut *db).await?;
    let brought: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('source',source,'visits',count(*),'viewers',count(DISTINCT viewer_key),'watch_hours',round((sum(seconds)/3600)::numeric,1))
        FROM watch_visits WHERE channel_id=$1 AND counted AND started_at>=$2 AND source IN ('beacon','clip','video') GROUP BY source ORDER BY sum(seconds) DESC")
        .bind(&user.id).bind(raw_from).fetch_all(&mut *db).await?;
    Ok(Json(
        json!({"range":{"days":days,"from":from},"kinds":kinds,"videos":videos,"beacons":beacons,"broadcasts":broadcasts,"brought_live":brought}),
    ))
}

/// Per category the channel streamed since `from`, over every category span of its broadcasts:
/// hours live, mean snapshot viewers, arrivals per live hour, follows and average visit minutes,
/// each counted inside the spans. Most hours first, top 15.
pub(super) async fn categories(
    db: &mut PgConnection,
    channel: &str,
    from: DateTime<Utc>,
) -> Res<Vec<Value>> {
    Ok(sqlx::query_scalar("WITH s AS (SELECT c.name,c.broadcast_id,greatest(c.started_at,$2) AS s,coalesce(c.ended_at,b.ended_at,now()) AS e
            FROM broadcast_categories c JOIN broadcasts b ON b.id=c.broadcast_id WHERE b.owner_id=$1 AND coalesce(c.ended_at,b.ended_at,now())>$2),
        x AS (SELECT s.name,sum(extract(epoch FROM s.e-s.s))::float8/3600 AS hours,sum(m.n)::float8 AS seen,sum(m.c)::float8 AS snaps,
              sum(v.n)::float8 AS arrivals,sum(v.sec)::float8 AS seconds,sum(f.n)::bigint AS follows
            FROM s
            CROSS JOIN LATERAL (SELECT sum(counted+trusted) AS n,count(*) AS c FROM integrity_snapshots WHERE broadcast_id=s.broadcast_id AND taken_at>=s.s AND taken_at<s.e) m
            CROSS JOIN LATERAL (SELECT count(*) AS n,sum(seconds) AS sec FROM watch_visits WHERE broadcast_id=s.broadcast_id AND counted AND started_at>=s.s AND started_at<s.e) v
            CROSS JOIN LATERAL (SELECT count(*) AS n FROM follow_gains WHERE channel_id=$1 AND at>=s.s AND at<s.e) f
            GROUP BY s.name)
        SELECT jsonb_build_object('category',name,'live_hours',round(hours::numeric,1),'avg_viewers',round((seen/nullif(snaps,0))::numeric,1),
          'arrivals_per_hour',round((arrivals/nullif(hours,0))::numeric,1),'follows',follows,'avg_minutes',round((seconds/nullif(arrivals,0)/60)::numeric,1))
        FROM x ORDER BY hours DESC LIMIT 15")
        .bind(channel).bind(from).fetch_all(db).await?)
}
