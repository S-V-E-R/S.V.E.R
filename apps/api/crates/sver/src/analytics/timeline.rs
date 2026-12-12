//! One stream minute by minute (docs/ANALYTICS.md "Stream timeline"): viewers, arrivals, Surge
//! participants and follows per minute, the public events that happened (markers) and the biggest
//! changes in viewers (moments). The owner's own broadcasts only; totals only, never a viewer.
use crate::{
    App,
    profiles::{self, Fail, Res},
};
use axum::{
    Json,
    extract::{Path, State},
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};

/// A marker: kind, start, end (bands only), label and an optional number.
type Marker = (
    String,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
    String,
    Option<i64>,
);
/// The broadcast: started, ended, live now, its VOD's title.
type Found = (DateTime<Utc>, Option<DateTime<Utc>>, bool, Option<String>);
/// One minute: start, viewers, arrivals, Surge participants, follows, follows lost.
type Minute = (DateTime<Utc>, Option<i64>, i64, i64, i64, i64);

/// GET /api/me/analytics/broadcasts/{id}: one of the signed-in streamer's broadcasts; anyone
/// else's is "not found".
pub(super) async fn broadcast(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let found: Option<Found> = sqlx::query_as("SELECT started_at,ended_at,state IN ('LIVE','RECONNECTING'),
          (SELECT title FROM videos v WHERE v.broadcast_id=b.id AND v.kind='VOD' AND v.status NOT IN ('DELETING','DELETED') LIMIT 1)
        FROM broadcasts b WHERE id=$1 AND owner_id=$2")
        .bind(&id).bind(&user.id).fetch_optional(&mut *db).await?;
    let (started, ended, live, title) = found.ok_or_else(Fail::missing)?;
    let end = ended.unwrap_or_else(Utc::now);
    // Chat is kept 7 days, so older streams show no chat figures.
    let summary: Value = sqlx::query_scalar("SELECT jsonb_build_object(
          'minutes',floor(extract(epoch FROM coalesce(b.ended_at,now())-b.started_at)/60)::bigint,
          'peak_viewers',coalesce((SELECT max(counted+trusted) FROM integrity_snapshots WHERE broadcast_id=b.id),0),
          'avg_viewers',(SELECT round(avg(counted+trusted)::numeric,1) FROM integrity_snapshots WHERE broadcast_id=b.id),
          'viewers',(SELECT count(DISTINCT viewer_key) FROM watch_visits WHERE broadcast_id=b.id AND counted),
          'watch_hours',round(coalesce((SELECT sum(seconds) FROM watch_visits WHERE broadcast_id=b.id AND counted),0)::numeric/3600,1),
          'avg_minutes',(SELECT round((avg(seconds)/60)::numeric,1) FROM watch_visits WHERE broadcast_id=b.id AND counted),
          'new_follows',(SELECT count(*) FROM follow_gains WHERE channel_id=b.owner_id AND at BETWEEN b.started_at AND coalesce(b.ended_at,now())),
          'lost_follows',(SELECT count(*) FROM follow_losses WHERE channel_id=b.owner_id AND at BETWEEN b.started_at AND coalesce(b.ended_at,now())),
          'chat_messages',CASE WHEN b.started_at>now()-interval '7 days' THEN (SELECT count(*) FROM chat_messages WHERE channel_id=b.owner_id AND squad_id IS NULL AND created_at BETWEEN b.started_at AND coalesce(b.ended_at,now())) END,
          'chatters',CASE WHEN b.started_at>now()-interval '7 days' THEN (SELECT count(DISTINCT author_id) FROM chat_messages WHERE channel_id=b.owner_id AND squad_id IS NULL AND created_at BETWEEN b.started_at AND coalesce(b.ended_at,now())) END,
          'raid_arrivals',coalesce((SELECT sum(arrivals) FROM raids WHERE target_broadcast_id=b.id AND status='moved'),0))
        FROM broadcasts b WHERE b.id=$1")
        .bind(&id).fetch_one(&mut *db).await?;
    let sources: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('source',source,'visits',count(*),'watch_hours',round((sum(seconds)/3600)::numeric,1))
        FROM watch_visits WHERE broadcast_id=$1 AND counted GROUP BY source ORDER BY sum(seconds) DESC")
        .bind(&id).fetch_all(&mut *db).await?;
    let minutes: Vec<Minute> = sqlx::query_as("WITH b AS (SELECT owner_id,started_at,coalesce(ended_at,now()) AS e FROM broadcasts WHERE id=$1),
          m AS (SELECT generate_series(date_trunc('minute',b.started_at),b.e,interval '1 minute') AS t FROM b),
          s AS (SELECT date_trunc('minute',taken_at) AS t,max(counted+trusted)::bigint AS n FROM integrity_snapshots WHERE broadcast_id=$1 GROUP BY 1),
          a AS (SELECT date_trunc('minute',started_at) AS t,count(*) AS n FROM watch_visits WHERE broadcast_id=$1 AND counted GROUP BY 1),
          p AS (SELECT to_timestamp(minute*60) AS t,count(DISTINCT user_id) AS n FROM surge_participation WHERE broadcast_id=$1 GROUP BY minute),
          f AS (SELECT date_trunc('minute',at) AS t,count(*) AS n FROM follow_gains,b WHERE channel_id=b.owner_id AND at>=b.started_at AND at<=b.e GROUP BY 1),
          l AS (SELECT date_trunc('minute',at) AS t,count(*) AS n FROM follow_losses,b WHERE channel_id=b.owner_id AND at>=b.started_at AND at<=b.e GROUP BY 1)
        SELECT t,s.n,coalesce(a.n,0),coalesce(p.n,0),coalesce(f.n,0),coalesce(l.n,0)
        FROM m LEFT JOIN s USING(t) LEFT JOIN a USING(t) LEFT JOIN p USING(t) LEFT JOIN f USING(t) LEFT JOIN l USING(t) ORDER BY t")
        .bind(&id).fetch_all(&mut *db).await?;
    // Only public facts: names of channels and squads, never a viewer's.
    let mut markers: Vec<Marker> = sqlx::query_as("SELECT 'category'::text,started_at,NULL::timestamptz,name,NULL::bigint FROM broadcast_categories WHERE broadcast_id=$1
        UNION ALL SELECT 'raid_in',r.execute_at,NULL,u.username,r.arrivals::bigint FROM raids r JOIN users u ON u.id=r.raider_id WHERE r.target_broadcast_id=$1 AND r.status='moved'
        UNION ALL SELECT 'raid_out',r.execute_at,NULL,u.username,NULL FROM raids r JOIN users u ON u.id=r.target_id WHERE r.broadcast_id=$1 AND r.status='moved'
        UNION ALL SELECT 'ad',starts_at,ends_at,'Ad break',NULL FROM ad_breaks WHERE broadcast_id=$1
        UNION ALL SELECT 'magnet',f.started_at,f.ended_at,CASE WHEN f.lane='global' THEN 'Global' WHEN f.lane IN ('myria','aetheron','glint') THEN initcap(f.lane) ELSE coalesce(g.name,f.lane) END||' lane: '||f.reason,NULL
            FROM magnet_features f LEFT JOIN faction_genres g ON g.id=f.lane WHERE f.broadcast_id=$1
        UNION ALL SELECT 'surge',started_at,coalesce(ended_at,ends_at),'Surge level '||level,level::bigint FROM surges WHERE broadcast_id=$1
        UNION ALL SELECT kind,created_at,coalesce(closed_at,ends_at),question,NULL FROM polls WHERE broadcast_id=$1
        UNION ALL SELECT 'reconnect',p.retired_at,NULL,'Connection dropped',NULL FROM stream_publishers p JOIN broadcasts b ON b.id=p.broadcast_id
            WHERE p.broadcast_id=$1 AND p.retired_at IS NOT NULL AND (b.ended_at IS NULL OR p.retired_at<(SELECT max(retired_at) FROM stream_publishers WHERE broadcast_id=$1))
        UNION ALL SELECT 'squad',a.joined_at,a.left_at,coalesce((SELECT string_agg(DISTINCT u.username,', ') FROM squad_appearances o JOIN users u ON u.id=o.user_id
              WHERE o.squad_id=a.squad_id AND o.user_id<>a.user_id AND o.joined_at<coalesce(a.left_at,now()) AND coalesce(o.left_at,now())>a.joined_at),'Squad'),NULL
            FROM squad_appearances a JOIN broadcasts b ON b.id=a.broadcast_id AND b.owner_id=a.user_id WHERE a.broadcast_id=$1")
        .bind(&id).fetch_all(&mut *db).await?;
    // Live Now turns come one rotation slot at a time; back-to-back slots are one band.
    let mut turns: Vec<Marker> = Vec::new();
    for (_, s, e) in crate::discovery::turn_windows(&mut db, Some(&user.id), started).await? {
        if s >= end {
            continue;
        }
        match turns.last_mut() {
            Some((_, _, Some(until), ..)) if *until >= s => *until = e,
            _ => turns.push((
                "live_now".into(),
                s,
                Some(e),
                "Top of Live Now".into(),
                None,
            )),
        }
    }
    markers.extend(turns);
    markers.sort_by_key(|m| m.1);
    let viewers: Vec<Option<i64>> = minutes.iter().map(|m| m.1).collect();
    let moments: Vec<Value> = moments(&viewers)
        .into_iter()
        .map(|(i, before, after)| {
            let at = minutes[i].0;
            let near = markers
                .iter()
                .enumerate()
                // Minute rows are truncated; a marker anywhere in the change's last minute still counts.
                .filter(|(_, m)| {
                    m.1 - at >= -Duration::minutes(5) && m.1 - at < Duration::minutes(6)
                })
                .min_by_key(|(_, m)| (m.1 - at).abs())
                .map(|(n, _)| n);
            json!({"at":at,"minutes":5,"before":before,"after":after,"marker":near})
        })
        .collect();
    Ok(Json(json!({
        "broadcast":{"id":id,"started_at":started,"ended_at":ended,"title":title,"live":live},
        "summary":summary,
        "sources":sources,
        "minutes":minutes.iter().map(|(t, v, a, p, f, l)| json!({"t":t,"viewers":v,"arrivals":a,"participants":p,"follows":f,"unfollows":l})).collect::<Vec<_>>(),
        "markers":markers.iter().map(|(kind, at, until, label, value)| json!({"kind":kind,"at":at,"until":until,"label":label,"value":value})).collect::<Vec<_>>(),
        "moments":moments,
    })))
}

/// The biggest 5-minute changes in per-minute viewers, as (minute index, before, after): a change
/// counts when it is at least 3 viewers and 15% of `before`; the largest first, up to 3 drops and
/// 3 rises, at least 10 minutes apart. In time order.
fn moments(viewers: &[Option<i64>]) -> Vec<(usize, i64, i64)> {
    let mut found: Vec<(usize, i64, i64)> = (0..viewers.len().saturating_sub(5))
        .filter_map(|i| {
            let (before, after) = (viewers[i]?, viewers[i + 5]?);
            ((after - before).abs() as f64 >= (0.15 * before as f64).max(3.0))
                .then_some((i, before, after))
        })
        .collect();
    found.sort_by_key(|&(i, before, after)| (std::cmp::Reverse((after - before).abs()), i));
    let (mut rises, mut drops, mut out) = (0, 0, Vec::new());
    for m in found {
        let n = if m.2 > m.1 { &mut rises } else { &mut drops };
        if *n < 3
            && out
                .iter()
                .all(|o: &(usize, i64, i64)| o.0.abs_diff(m.0) >= 10)
        {
            *n += 1;
            out.push(m);
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::moments;
    #[test]
    fn biggest_changes() {
        // Flat at 100, a fall to 60 at minute 20, a rise to 90 at minute 40, noise below the bar.
        let mut v: Vec<Option<i64>> = vec![Some(100); 60];
        for x in v.iter_mut().skip(25) {
            *x = Some(60);
        }
        for x in v.iter_mut().skip(45) {
            *x = Some(90);
        }
        v[10] = Some(102);
        v[50] = None;
        let m = moments(&v);
        // The fall is seen from minutes 20-24 and the rise from 40-44: one moment each (10 apart).
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].1, m[0].2), (100, 60));
        assert_eq!((m[1].1, m[1].2), (60, 90));
        assert!(moments(&[Some(2), None, None, None, None, Some(4)]).is_empty());
        // At most 3 each way.
        let saw: Vec<Option<i64>> = (0..200)
            .map(|i| Some(if (i / 20) % 2 == 0 { 10 } else { 50 }))
            .collect();
        let m = moments(&saw);
        assert_eq!(m.iter().filter(|x| x.2 > x.1).count(), 3);
        assert_eq!(m.iter().filter(|x| x.2 < x.1).count(), 3);
    }
}
