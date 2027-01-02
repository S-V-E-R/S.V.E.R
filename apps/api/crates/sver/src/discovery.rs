//! Module 5 discovery (docs/MAGNET.md "Discovery" and "Spotlights"): fair rotation for the home
//! page and browse, search, watch-page suggestions and spotlights. Never ordered by viewer count,
//! followers or money; viewer counts are labels only.
use crate::{
    App,
    profiles::{self, Fail, Res},
    safety,
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::HashSet;

/// The rotation advances one place this often, so each stream spends time in the top row.
pub const ROTATE_SECONDS: i64 = 180;
/// A stream started this recently is "just went live".
const FRESH_MINUTES: i64 = 30;

/// One public live stream, as discovery sees it.
#[derive(sqlx::FromRow, Clone, Debug)]
pub struct Stream {
    pub broadcast_id: String,
    pub owner_id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_key: Option<String>,
    pub faction: Option<String>,
    pub title: String,
    pub category_id: Option<String>,
    pub category: Option<String>,
    pub genre: Option<String>,
    pub started_at: DateTime<Utc>,
    pub viewers: i64,
    /// The owner's first broadcast ever.
    pub first_stream: bool,
    /// Back after 30 or more days away.
    pub returning: bool,
    /// A charity stream's charity (Shine).
    pub charity: Option<String>,
    /// Labeled mature (docs/CHANNEL_ADDITIONS.md): a tag on the card.
    pub mature: bool,
    /// Labeled paid promotion at any point in this broadcast (docs/CHANNEL_ADDITIONS.md).
    pub paid_promotion: bool,
    /// ISO 639-1 code or "other"; None until the streamer picks one.
    pub language: Option<String>,
    /// The streamer's tags (docs/CHANNEL_ADDITIONS.md "Stream tags"), lowercase.
    pub tags: Vec<String>,
    /// Started within 30 minutes of the owner's previous broadcast ending: a restart, not a new
    /// stream, so it doesn't count as "just went live".
    pub restarted: bool,
    /// Who it is co-streaming with, host first: display names this viewer can see. Only
    /// `rotation_for` fills it; it changes the card, never the order.
    #[sqlx(default)]
    pub costream: Vec<String>,
}

/// Every public live stream: LIVE, or RECONNECTING inside its grace window, on an eligible channel.
pub async fn live_streams(db: &mut PgConnection) -> Res<Vec<Stream>> {
    Ok(sqlx::query_as(
        "SELECT b.id AS broadcast_id,b.owner_id,cu.username,cu.display_name,cu.avatar_key,
          (SELECT fm.faction FROM faction_members fm WHERE fm.user_id=b.owner_id) AS faction,
          coalesce(s.title,cu.username||'''s stream') AS title,c.id AS category_id,c.name AS category,c.genre,b.started_at,
          (SELECT count(*) FROM playback_leases l WHERE l.broadcast_id=b.id AND l.expires_at>now() AND l.level IN ('counted','trusted')) AS viewers,
          NOT EXISTS(SELECT 1 FROM broadcasts p WHERE p.owner_id=b.owner_id AND p.id<>b.id AND p.started_at<b.started_at) AS first_stream,
          coalesce((SELECT max(p.ended_at) FROM broadcasts p WHERE p.owner_id=b.owner_id AND p.id<>b.id AND p.started_at<b.started_at)<b.started_at-interval '30 days',false) AS returning,
          (SELECT k.charity_name FROM charity_streams cs JOIN charity_links k ON k.url=cs.donate_url AND k.status='approved' WHERE cs.broadcast_id=b.id) AS charity,
          coalesce(s.mature,false) AS mature, b.paid_promotion, s.language, coalesce(s.tags,'{}') AS tags,
          EXISTS(SELECT 1 FROM broadcasts p WHERE p.owner_id=b.owner_id AND p.id<>b.id AND p.ended_at>b.started_at-interval '30 minutes' AND p.started_at<b.started_at) AS restarted
         FROM broadcasts b JOIN channel_users cu ON cu.id=b.owner_id AND cu.eligible
         LEFT JOIN stream_settings s ON s.owner_id=b.owner_id LEFT JOIN stream_categories c ON c.id=s.category_id
         WHERE b.state='LIVE' OR (b.state='RECONNECTING' AND b.reconnect_deadline>now())",
    )
    .fetch_all(db)
    .await?)
}

/// What every discovery request works out alike, so a burst of them asks Postgres once.
#[derive(Default)]
pub struct Shared {
    /// The last live list, and when its read began.
    live: tokio::sync::Mutex<Option<(std::time::Instant, Vec<Stream>)>>,
    /// The last rotation turn, and the slot and streams it was for.
    turn: std::sync::Mutex<Option<Turn>>,
}
type Turn = ((i64, Vec<Place>), Option<Place>);

/// `live_streams` for a page. Requests that wait while one reads share the next read, which began
/// after they asked: the list is never older than the request. Call it before taking a connection,
/// so those waiting hold none.
async fn live_now(app: &App) -> Res<Vec<Stream>> {
    let asked = std::time::Instant::now();
    let mut last = app.live.live.lock().await;
    if let Some((began, streams)) = &*last
        && *began >= asked
    {
        return Ok(streams.clone());
    }
    let began = std::time::Instant::now();
    let streams = live_streams(&mut *app.db.acquire().await?).await?;
    *last = Some((began, streams.clone()));
    Ok(streams)
}

/// The rotation slot for a moment in time.
pub fn slot(at: DateTime<Utc>) -> i64 {
    at.timestamp().div_euclid(ROTATE_SECONDS)
}

/// A stream's place in the rotation cycle. Streams sit in start order, so a stream starting or
/// ending never moves the others.
pub type Place = (DateTime<Utc>, String);
fn place(s: &Stream) -> Place {
    (s.started_at, s.broadcast_id.clone())
}

/// The next place after `from` in the cycle, wrapping round; the first place when there is none.
pub fn next_place(places: &[Place], from: Option<&Place>) -> Option<Place> {
    let first = places.first()?;
    Some(
        from.and_then(|f| places.iter().find(|p| *p > f))
            .unwrap_or(first)
            .clone(),
    )
}

/// Fair rotation. The shared pointer (`leader`, moved one place per slot by `leader`) is first, or
/// the next stream after it if it has ended; the rest follow in cycle order. A stream starting or
/// ending doesn't reorder the cycle, so every stream reaches the first position within one cycle.
/// After the first position, the viewer's home-genre streams come first (the home-turf boost).
/// Nothing about size, followers or money is an input.
pub fn rotate(
    mut streams: Vec<Stream>,
    home_genres: &[String],
    leader: Option<&Place>,
) -> Vec<Stream> {
    streams.sort_by_key(place);
    let start = leader
        .and_then(|l| streams.iter().position(|s| place(s) >= *l))
        .unwrap_or(0);
    streams.rotate_left(start);
    if streams.len() > 1 {
        let home = |s: &Stream| s.genre.as_ref().is_some_and(|g| home_genres.contains(g));
        streams[1..].sort_by_key(|s| !home(s));
    }
    streams
}

/// Channels the viewer has blocked or that blocked them (empty when signed out).
pub async fn hidden(db: &mut PgConnection, viewer: Option<&str>) -> Res<Vec<String>> {
    let Some(viewer) = viewer else {
        return Ok(Vec::new());
    };
    Ok(sqlx::query_scalar("SELECT blocked_id FROM user_blocks WHERE blocker_id=$1 UNION SELECT blocker_id FROM user_blocks WHERE blocked_id=$1")
        .bind(viewer)
        .fetch_all(db)
        .await?)
}

/// Moves the shared rotation pointer one place for every slot that has passed (at most once round)
/// and returns it. It covers every live stream, not one viewer's view of them.
/// It runs on the caller's connection, so a request never holds one connection while waiting for
/// a second.
/// Within a slot the answer changes only with the streams, so it is kept until either does.
async fn leader(
    app: &App,
    db: &mut PgConnection,
    streams: &[Stream],
    slot: i64,
) -> Res<Option<Place>> {
    let mut places: Vec<Place> = streams.iter().map(place).collect();
    places.sort();
    let turn = (slot, places);
    if let Some((last, current)) = &*app.live.turn.lock().unwrap()
        && *last == turn
    {
        return Ok(current.clone());
    }
    let current = advance(db, &turn.1, slot).await?;
    *app.live.turn.lock().unwrap() = Some((turn, current.clone()));
    Ok(current)
}
async fn advance(db: &mut PgConnection, places: &[Place], slot: i64) -> Res<Option<Place>> {
    let mut tx = sqlx::Connection::begin(&mut *db).await?;
    let row: Option<(i64, Option<DateTime<Utc>>, Option<String>)> = sqlx::query_as(
        "SELECT slot,leader_started_at,leader_id FROM discovery_rotation FOR UPDATE",
    )
    .fetch_optional(&mut *tx)
    .await?;
    let (at, mut current) = match row {
        Some((at, Some(t), Some(id))) => (at, Some((t, id))),
        Some((at, ..)) => (at, None),
        None => (slot, None),
    };
    let steps = (slot - at).clamp(0, places.len() as i64);
    if current.is_none() {
        current = next_place(places, None);
    }
    // Every broadcast the pointer passes through had first place (Open data's fairness figure).
    let mut reached: Vec<String> = current.iter().map(|c| c.1.clone()).collect();
    for _ in 0..steps {
        current = next_place(places, current.as_ref());
        reached.extend(current.iter().map(|c| c.1.clone()));
    }
    sqlx::query("INSERT INTO rotation_firsts(broadcast_id) SELECT unnest($1::text[]) ON CONFLICT DO NOTHING")
        .bind(&reached).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO discovery_rotation(singleton,slot,leader_started_at,leader_id) VALUES(true,$1,$2,$3) ON CONFLICT(singleton) DO UPDATE SET slot=greatest(discovery_rotation.slot,EXCLUDED.slot),leader_started_at=EXCLUDED.leader_started_at,leader_id=EXCLUDED.leader_id")
        .bind(slot.max(at)).bind(current.as_ref().map(|c| c.0)).bind(current.as_ref().map(|c| &c.1)).execute(&mut *tx).await?;
    // The turn someone is seeing now, for the streamer's own stats and viewer analytics; 90 days are kept.
    if let Some((_, broadcast)) = &current {
        let new = sqlx::query(
            "INSERT INTO rotation_turns(slot,broadcast_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
        )
        .bind(slot.max(at))
        .bind(broadcast)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            > 0;
        if new {
            sqlx::query("DELETE FROM rotation_turns WHERE slot<$1")
                .bind(slot.max(at) - 90 * 86_400 / ROTATE_SECONDS)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(current)
}

/// A streamer's turns at the top of Live Now in the last 30 days (Creator Studio → MAGNet): how
/// many someone saw, and new follows during a turn or the 10 minutes after it.
pub async fn turns(db: &mut PgConnection, owner: &str) -> Res<Value> {
    Ok(sqlx::query_scalar("WITH t AS (SELECT to_timestamp(r.slot*$2) AS s, to_timestamp((r.slot+1)*$2) AS e FROM rotation_turns r JOIN broadcasts b ON b.id=r.broadcast_id WHERE b.owner_id=$1 AND r.slot>=floor(extract(epoch FROM now()-interval '30 days')/$2))
        SELECT jsonb_build_object('turns',(SELECT count(*) FROM t),'last',(SELECT max(s) FROM t),
          'followed',(SELECT count(*) FROM follows w WHERE w.following_id=$1 AND EXISTS(SELECT 1 FROM t WHERE w.created_at BETWEEN t.s AND t.e+interval '10 minutes')))")
        .bind(owner).bind(ROTATE_SECONDS as f64).fetch_one(db).await?)
}

/// When streams were on top of Live Now since `from` (turns someone saw), as (owner, start, end):
/// one channel's, or every channel's with `owner` None.
pub async fn turn_windows(
    db: &mut PgConnection,
    owner: Option<&str>,
    from: DateTime<Utc>,
) -> Res<Vec<(String, DateTime<Utc>, DateTime<Utc>)>> {
    Ok(sqlx::query_as("SELECT b.owner_id,to_timestamp(r.slot*$3),to_timestamp((r.slot+1)*$3) FROM rotation_turns r JOIN broadcasts b ON b.id=r.broadcast_id WHERE ($1::text IS NULL OR b.owner_id=$1) AND to_timestamp((r.slot+1)*$3)>$2 ORDER BY r.slot")
        .bind(owner).bind(from).bind(ROTATE_SECONDS as f64).fetch_all(db).await?)
}

/// The home genres of a faction (Module 4's territories at season start).
async fn home_genres(db: &mut PgConnection, faction: Option<&str>) -> Res<Vec<String>> {
    let Some(faction) = faction else {
        return Ok(Vec::new());
    };
    Ok(
        sqlx::query_scalar("SELECT id FROM faction_genres WHERE home=$1")
            .bind(faction)
            .fetch_all(db)
            .await?,
    )
}

/// The card shape used everywhere in discovery.
pub fn card(app: &App, s: &Stream, now: DateTime<Utc>) -> Value {
    let label = if s.charity.is_some() {
        Some("Charity stream")
    } else if s.first_stream {
        Some("New creator")
    } else if s.returning {
        Some("Returning creator")
    } else {
        None
    };
    json!({"broadcast_id":s.broadcast_id,"username":s.username,"display_name":s.display_name,
        "avatar":profiles::avatar_json(app,s.avatar_key.as_deref()),"faction":s.faction,"title":s.title,
        "category":s.category,"category_id":s.category_id,"genre":s.genre,"started_at":s.started_at,"viewers":s.viewers,
        "thumbnail":format!("/api/discovery/thumbnails/{}",s.broadcast_id),"label":label,"charity":s.charity,
        "fresh":!s.restarted && now-s.started_at<Duration::minutes(FRESH_MINUTES),"mature":s.mature,"paid_promotion":s.paid_promotion,"language":s.language,"tags":s.tags,"costream":s.costream})
}

/// Resolve at image-load time: a lazy card must not point at a still already replaced by capture.
/// The shared row lock keeps rotation/sweeping from deleting the object during this short read.
async fn thumbnail(State(app): State<App>, Path(id): Path<String>) -> Res<Response> {
    if id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }
    let mut tx = app.db.begin().await?;
    let key: Option<String> = sqlx::query_scalar("SELECT b.thumbnail_key FROM broadcasts b JOIN channel_users c ON c.id=b.owner_id AND c.eligible WHERE b.id=$1 AND (b.state='LIVE' OR (b.state='RECONNECTING' AND b.reconnect_deadline>now())) AND b.thumbnail_key IS NOT NULL AND b.thumbnail_at>now()-interval '3 minutes' FOR SHARE OF b")
        .bind(&id).fetch_optional(&mut *tx).await?;
    let Some(key) = key else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    if crate::media::removal::held(&mut tx, &key).await? {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }
    // The lock and the connection are released before the storage read, so slow storage never
    // pins database connections; a still swapped out meanwhile just reads as missing.
    tx.commit().await?;
    let bytes = app.config.media.storage.get(&app.http, &key).await?;
    Ok(match bytes {
        Some(bytes) => ([(header::CONTENT_TYPE, "image/webp")], bytes).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    })
}

/// The signed-in viewer's id and faction, if any.
async fn viewer(app: &App, jar: &CookieJar) -> Res<(Option<String>, Option<String>)> {
    let Some(user) = profiles::viewer(app, jar).await? else {
        return Ok((None, None));
    };
    let mut db = app.db.acquire().await?;
    let faction = crate::factions::membership(&mut db, &user.id).await?;
    Ok((Some(user.id), faction))
}

/// The viewer's rotation of every public live stream, excluding channels they've blocked or that
/// blocked them.
pub(crate) async fn rotation_for(
    app: &App,
    viewer: Option<&str>,
    faction: Option<&str>,
    at: DateTime<Utc>,
) -> Res<Vec<Stream>> {
    let mut streams = live_now(app).await?;
    let mut db = app.db.acquire().await?;
    // Creators take priority over the 24/7 channel: the shared pointer moves through creators
    // only while one is live, so S.V.E.R Plays never takes a turn at the top from them.
    let plays = crate::plays::owner(&mut db).await?;
    let creators: Vec<Stream> = streams
        .iter()
        .filter(|s| Some(&s.owner_id) != plays.as_ref())
        .cloned()
        .collect();
    let turns = if creators.is_empty() {
        &streams
    } else {
        &creators
    };
    let lead = leader(app, &mut db, turns, slot(at)).await?;
    // A co-stream is over once its host's stream is, even before the worker records it.
    let mut squads = crate::squads::active(&mut db).await?;
    squads.retain(|q| {
        q.members
            .first()
            .is_some_and(|host| streams.iter().any(|s| s.broadcast_id == host.1))
    });
    let blocked = hidden(&mut db, viewer).await?;
    streams.retain(|s| !blocked.contains(&s.owner_id));
    let home = home_genres(&mut db, faction).await?;
    let mut ordered = rotate(streams, &home, lead.as_ref());
    // Under-18 viewers: labeled streams leave the list after ordering, like blocks.
    let mature = crate::streams::mature_hidden(&mut db, viewer).await?;
    ordered.retain(|s| !mature.contains(&s.owner_id));
    plays_last(&mut ordered, plays.as_deref());
    name_costreams(&mut ordered, &squads);
    Ok(ordered)
}
/// Puts each co-streaming stream's partners on it, from the streams left in this viewer's list, so
/// a blocked or hidden partner is never named.
fn name_costreams(streams: &mut [Stream], squads: &[crate::squads::Active]) {
    for squad in squads {
        let shown: Vec<(String, String)> = squad
            .members
            .iter()
            .filter_map(|m| streams.iter().find(|s| s.broadcast_id == m.1))
            .map(|s| (s.broadcast_id.clone(), s.display_name.clone()))
            .collect();
        for s in streams.iter_mut() {
            if shown.iter().any(|(id, _)| *id == s.broadcast_id) {
                s.costream = shown
                    .iter()
                    .filter(|(id, _)| *id != s.broadcast_id)
                    .map(|(_, name)| name.clone())
                    .collect();
            }
        }
    }
}

/// S.V.E.R Plays stays in every list, so viewers can find it and play along, but after every
/// creator (Joe's decision, November 16, 2026). The creators keep their order.
fn plays_last(streams: &mut [Stream], plays: Option<&str>) {
    streams.sort_by_key(|s| Some(s.owner_id.as_str()) == plays);
}

/// Channels that were live in the last 14 days (newest first), for empty states.
pub(crate) async fn recently_live(
    app: &App,
    db: &mut PgConnection,
    blocked: &[String],
) -> Res<Vec<Value>> {
    let rows: Vec<(String, DateTime<Utc>)> = sqlx::query_as("SELECT owner_id,max(ended_at) FROM broadcasts b WHERE state='ENDED' AND end_reason IS DISTINCT FROM 'revoked' AND ended_at>now()-interval '14 days' GROUP BY owner_id ORDER BY max(ended_at) DESC LIMIT 12")
        .fetch_all(&mut *db)
        .await?;
    let ids: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    let users = profiles::public_channels(db, &ids).await?;
    Ok(rows
        .into_iter()
        .filter(|(id, _)| !blocked.contains(id))
        .filter_map(|(id, ended)| {
            let u = users.iter().find(|u| u.id == id)?;
            Some(json!({"user":profiles::chip(app,u),"ended_at":ended}))
        })
        .collect())
}

/// Staff spotlights in force, whether or not the channel is live.
async fn staff_spotlights(app: &App, db: &mut PgConnection) -> Res<Vec<(String, Value)>> {
    let rows: Vec<(String, String, DateTime<Utc>)> = sqlx::query_as("SELECT channel_id,reason,ends_at FROM spotlights WHERE ended_early_at IS NULL AND starts_at<=now() AND ends_at>now() ORDER BY starts_at")
        .fetch_all(&mut *db)
        .await?;
    let ids: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    let users = profiles::public_channels(db, &ids).await?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, reason, ends)| {
            let u = users.iter().find(|u| u.id == id)?;
            Some((
                id,
                json!({"user":profiles::chip(app,u),"reason":reason,"ends_at":ends}),
            ))
        })
        .collect())
}

/// GET /api/discovery/home: the home shelves (docs/MAGNET.md "Homepage").
async fn home(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let now = Utc::now();
    let (viewer, faction) = viewer(&app, &jar).await?;
    let mut rotation = rotation_for(&app, viewer.as_deref(), faction.as_deref(), now).await?;
    let mut db = app.db.acquire().await?;
    // "Only show streams in my languages" narrows home (still in rotation order).
    let (languages, only) = viewer_languages(&mut db, viewer.as_deref()).await?;
    if only && !languages.is_empty() {
        rotation.retain(|s| s.language.as_ref().is_some_and(|l| languages.contains(l)));
    }
    let followed: HashSet<String> = match &viewer {
        Some(v) => sqlx::query_scalar("SELECT following_id FROM follows WHERE follower_id=$1")
            .bind(v)
            .fetch_all(&mut *db)
            .await?
            .into_iter()
            .collect(),
        None => HashSet::new(),
    };
    let cards = |keep: &dyn Fn(&Stream) -> bool| -> Vec<Value> {
        rotation
            .iter()
            .filter(|s| keep(s))
            .map(|s| card(&app, s, now))
            .collect()
    };
    let mut fresh: Vec<&Stream> = rotation
        .iter()
        .filter(|s| !s.restarted && now - s.started_at < Duration::minutes(FRESH_MINUTES))
        .collect();
    fresh.sort_by_key(|s| std::cmp::Reverse(s.started_at));
    // Spotlights: staff picks, then automatic first streams and returns (live ones only).
    let blocked = hidden(&mut db, viewer.as_deref()).await?;
    let mut staff = staff_spotlights(&app, &mut db).await?;
    staff.retain(|(id, _)| !blocked.contains(id));
    // Staff picks come first and rotate like everything else, so with more than six each gets its
    // turn at the front.
    if !staff.is_empty() {
        let len = staff.len() as i64;
        staff.rotate_left(slot(now).rem_euclid(len) as usize);
    }
    let mut spotlights: Vec<Value> = staff
        .iter()
        .map(|(id, v)| {
            let mut v = v.clone();
            v["kind"] = json!("staff");
            v["stream"] = rotation
                .iter()
                .find(|s| &s.owner_id == id)
                .map_or(Value::Null, |s| card(&app, s, now));
            v
        })
        .collect();
    for s in rotation.iter().filter(|s| s.first_stream || s.returning) {
        if !staff.iter().any(|(id, _)| id == &s.owner_id) {
            spotlights.push(json!({"kind":if s.first_stream {"first_stream"} else {"returning"},"reason":if s.first_stream {"First stream on S.V.E.R"} else {"Back after a while"},"stream":card(&app, s, now)}));
        }
    }
    spotlights.truncate(6);
    let recent = if rotation.is_empty() {
        recently_live(&app, &mut db, &blocked).await?
    } else {
        Vec::new()
    };
    Ok(Json(json!({
        "as_of": now,
        "rotates_at": DateTime::<Utc>::from_timestamp((slot(now) + 1) * ROTATE_SECONDS, 0),
        "following": cards(&|s| followed.contains(&s.owner_id)),
        "live": cards(&|_| true),
        "faction": if faction.is_some() { json!(cards(&|s| s.faction == faction)) } else { Value::Null },
        "fresh": fresh.into_iter().take(10).map(|s| card(&app, s, now)).collect::<Vec<_>>(),
        "spotlights": spotlights,
        "recent": recent,
    })))
}

#[derive(Deserialize, Default)]
struct LiveFilter {
    genre: Option<String>,
    category: Option<String>,
    faction: Option<String>,
    /// A language code, a comma-separated list, or "mine" (the viewer's languages, else `fallback`).
    language: Option<String>,
    /// The browser's languages, for "mine" when the viewer hasn't chosen any.
    fallback: Option<String>,
    /// One stream tag; only streams carrying it.
    tag: Option<String>,
}
/// The viewer's chosen languages ("Languages I watch in") and whether home shows only those.
async fn viewer_languages(db: &mut PgConnection, viewer: Option<&str>) -> Res<(Vec<String>, bool)> {
    let Some(viewer) = viewer else {
        return Ok((Vec::new(), false));
    };
    Ok(
        sqlx::query_as("SELECT languages,only_my_languages FROM users WHERE id=$1")
            .bind(viewer)
            .fetch_one(db)
            .await?,
    )
}
fn codes(list: &str) -> Vec<String> {
    list.split(',')
        .map(str::trim)
        .filter(|c| crate::streams::LANGUAGES.contains(c))
        .take(10)
        .map(str::to_owned)
        .collect()
}
/// GET /api/discovery/live?genre=&category=&faction=&language=&tag=: one browse list, in fair
/// rotation.
async fn live(
    State(app): State<App>,
    jar: CookieJar,
    Query(filter): Query<LiveFilter>,
) -> Res<Json<Value>> {
    let now = Utc::now();
    let (viewer, faction) = viewer(&app, &jar).await?;
    if filter
        .faction
        .as_deref()
        .is_some_and(|f| !crate::factions::valid(f))
    {
        return Err(Fail::bad("Unknown faction."));
    }
    let rotation = rotation_for(&app, viewer.as_deref(), faction.as_deref(), now).await?;
    // Language filters only narrow the list; the order stays MAGNet's rotation.
    let languages = match filter.language.as_deref() {
        None | Some("") => None,
        Some("mine") => {
            let mine = viewer_languages(&mut *app.db.acquire().await?, viewer.as_deref())
                .await?
                .0;
            Some(if mine.is_empty() {
                codes(filter.fallback.as_deref().unwrap_or(""))
            } else {
                mine
            })
        }
        Some(list) => Some(codes(list)),
    }
    // Nothing to filter by (no languages saved and none sent) means no filter, not an empty list.
    .filter(|l| !l.is_empty());
    // A tag that can't exist matches nothing rather than being ignored.
    let tag = filter
        .tag
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .map(|t| crate::streams::tag(t).unwrap_or_default());
    let items: Vec<Value> = rotation
        .iter()
        .filter(|s| {
            languages
                .as_ref()
                .is_none_or(|l| s.language.as_ref().is_some_and(|code| l.contains(code)))
        })
        .filter(|s| filter.genre.is_none() || s.genre == filter.genre)
        .filter(|s| filter.category.is_none() || s.category_id == filter.category)
        .filter(|s| filter.faction.is_none() || s.faction == filter.faction)
        .filter(|s| tag.as_ref().is_none_or(|t| s.tags.contains(t)))
        .map(|s| card(&app, s, now))
        .collect();
    let mut db = app.db.acquire().await?;
    let recent = if items.is_empty() {
        let blocked = hidden(&mut db, viewer.as_deref()).await?;
        recently_live(&app, &mut db, &blocked).await?
    } else {
        Vec::new()
    };
    Ok(Json(json!({"as_of":now,"items":items,"recent":recent})))
}

/// GET /api/discovery/browse: genres with their categories and how many are live in each.
async fn browse(State(app): State<App>) -> Res<Json<Value>> {
    let live = live_now(&app).await?;
    let mut db = app.db.acquire().await?;
    let genres: Vec<(String, String, Option<String>)> =
        sqlx::query_as("SELECT id,name,home FROM faction_genres ORDER BY position,name")
            .fetch_all(&mut *db)
            .await?;
    let categories: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id,name,genre,image_key FROM stream_categories WHERE active ORDER BY lower(name)",
    )
    .fetch_all(&mut *db)
    .await?;
    let count = |f: &dyn Fn(&Stream) -> bool| live.iter().filter(|s| f(s)).count();
    let items: Vec<Value> = genres.into_iter().filter_map(|(id, name, home)| {
        let cats: Vec<Value> = categories.iter().filter(|c| c.2 == id)
            .map(|c| json!({"id":c.0,"name":c.1,"live":count(&|s| s.category_id.as_deref() == Some(c.0.as_str())),"image":crate::streams::catalog::art::art_json(&app, c.3.as_deref())})).collect();
        (!cats.is_empty()).then(|| json!({"id":id,"name":name,"home":home,"live":count(&|s| s.genre.as_deref() == Some(id.as_str())),"categories":cats}))
    }).collect();
    Ok(Json(json!({"genres":items,"live":live.len()})))
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
}
/// Escapes LIKE wildcards so a search is always a plain substring match.
fn like(text: &str) -> String {
    let mut out = String::from("%");
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}
/// A search's trimmed text, if it has `min` to 50 characters.
fn search_text(q: &str, min: usize) -> Option<&str> {
    let q = q.trim();
    ((min..=50).contains(&q.chars().count()) && !q.chars().any(char::is_control)).then_some(q)
}
/// Channels whose username or display name contains `q`, or with `starts` begins with it (then A to
/// Z, for the search box's list). Live channels come first; leaves out blocks both ways and mature
/// streams for viewers who can't see them.
async fn search_channels(
    app: &App,
    db: &mut PgConnection,
    viewer: Option<&str>,
    q: &str,
    starts: bool,
) -> Res<Vec<Value>> {
    let contains = like(q);
    let pattern = if starts { &contains[1..] } else { &contains };
    // ponytail: scans every channel; add a trigram index once the user table is large.
    let ids: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT c.id FROM channel_users c WHERE c.eligible AND (c.username ILIKE $1 OR fold_accents(c.display_name) ILIKE fold_accents($1))
         AND NOT EXISTS(SELECT 1 FROM user_blocks k WHERE (k.blocker_id=$2 AND k.blocked_id=c.id) OR (k.blocker_id=c.id AND k.blocked_id=$2))
         ORDER BY {} DESC, lower(c.username)=lower($3) DESC, CASE WHEN $4 THEN 0 ELSE length(c.username) END, lower(c.username) LIMIT $5",
        crate::playback::live_sql("c.id")
    )))
    .bind(pattern)
    .bind(viewer.unwrap_or(""))
    .bind(q)
    .bind(starts)
    .bind(if starts { 50_i64 } else { 20 })
    .fetch_all(&mut *db)
    .await?;
    let users = profiles::public_channels(&mut *db, &ids).await?;
    let mature = crate::streams::mature_hidden(&mut *db, viewer).await?;
    let mut channels = Vec::new();
    for id in ids.iter().filter(|id| !mature.contains(*id)) {
        if let Some(u) = users.iter().find(|u| &u.id == id) {
            let mut chip = profiles::chip(app, u);
            chip["faction"] = json!(u.faction);
            channels.push(chip);
        }
    }
    Ok(channels)
}
/// GET /api/search/channels?q=: channels whose name starts with the query, from the first letter,
/// for the list under the site's search box.
async fn search_starts(
    State(app): State<App>,
    jar: CookieJar,
    Query(input): Query<SearchQuery>,
) -> Res<Json<Value>> {
    let q = search_text(&input.q, 1).ok_or_else(|| Fail::bad("Search for 1–50 characters."))?;
    let viewer = profiles::viewer(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let id = viewer.as_ref().map(|v| v.id.as_str());
    let channels = search_channels(&app, &mut db, id, q, true).await?;
    Ok(Json(json!({"query":q,"channels":channels})))
}
/// GET /api/search?q=: channels (live first), categories and guilds (someone live first) by name,
/// guilds by tag too, and the tags on live streams that contain the query (each with how many streams carry it, for the Browse tag filter).
async fn search(
    State(app): State<App>,
    jar: CookieJar,
    Query(input): Query<SearchQuery>,
) -> Res<Json<Value>> {
    let q = search_text(&input.q, 2).ok_or_else(|| Fail::bad("Search for 2–50 characters."))?;
    let viewer = profiles::viewer(&app, &jar).await?;
    let live = live_now(&app).await?;
    let mut db = app.db.acquire().await?;
    let viewer_id = viewer.as_ref().map(|v| v.id.as_str());
    let channels = search_channels(&app, &mut db, viewer_id, q, false).await?;
    let pattern = like(q);
    let categories: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',id,'name',name,'genre',genre) FROM stream_categories WHERE active AND fold_accents(name) ILIKE fold_accents($1) ORDER BY lower(name)=lower($2) DESC, lower(name) LIMIT 10")
        .bind(&pattern)
        .bind(q)
        .fetch_all(&mut *db)
        .await?;
    let guilds = crate::guilds::search(&app, &mut db, q, 0, 10).await?;
    let beacons = crate::beacons::search(&app, &mut db, viewer.as_ref(), &pattern).await?;
    let mut unseen = crate::streams::mature_hidden(&mut db, viewer_id).await?;
    unseen.extend(hidden(&mut db, viewer_id).await?);
    let tags = live_tags(&live, &unseen, q);
    Ok(Json(
        json!({"query":q,"channels":channels,"categories":categories,"guilds":guilds,"tags":tags,"beacons":beacons}),
    ))
}

/// Tags on live streams (streams in `hidden` left out) that contain `query` once folded the way
/// tags are stored: an exact match first, then by how many streams carry it, then by name; at most 10.
fn live_tags(live: &[Stream], hidden: &HashSet<String>, query: &str) -> Vec<Value> {
    let folded = crate::text::unmasked(query).to_lowercase();
    let query = folded.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for s in live.iter().filter(|s| !hidden.contains(&s.owner_id)) {
        for t in s.tags.iter().filter(|t| t.contains(&query)) {
            match counts.iter_mut().find(|(name, _)| *name == t.as_str()) {
                Some((_, n)) => *n += 1,
                None => counts.push((t.as_str(), 1)),
            }
        }
    }
    counts.sort_by(|a, b| {
        (b.0 == query)
            .cmp(&(a.0 == query))
            .then(b.1.cmp(&a.1))
            .then(a.0.cmp(b.0))
    });
    counts.truncate(10);
    counts
        .into_iter()
        .map(|(tag, live)| json!({"tag":tag,"live":live}))
        .collect()
}

/// Ordered suggestions while watching `current`: same genre, then same faction, then anything
/// live; each group keeps the viewer's rotation order.
pub fn suggest(rotation: &[Stream], current: &Stream, limit: usize) -> Vec<Stream> {
    let others: Vec<&Stream> = rotation
        .iter()
        .filter(|s| s.owner_id != current.owner_id)
        .collect();
    let mut out: Vec<Stream> = Vec::new();
    let mut take = |keep: &dyn Fn(&Stream) -> bool| {
        for s in others.iter().filter(|s| keep(s)) {
            if !out.iter().any(|o| o.owner_id == s.owner_id) {
                out.push((*s).clone());
            }
        }
    };
    take(&|s| current.genre.is_some() && s.genre == current.genre);
    take(&|s| current.faction.is_some() && s.faction == current.faction);
    take(&|_| true);
    out.truncate(limit);
    out
}
/// GET /api/channels/{username}/suggestions: other live streams for the watch page and stream end.
async fn suggestions(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
) -> Res<Json<Value>> {
    let now = Utc::now();
    let mut db = app.db.acquire().await?;
    let owner = profiles::eligible_by_name(&mut db, &name)
        .await?
        .ok_or_else(Fail::channel_missing)?;
    // The channel's own context, even when it has just gone offline (the stream-end case).
    let (genre, owner_faction): (Option<String>, Option<String>) = sqlx::query_as("SELECT (SELECT c.genre FROM stream_settings s JOIN stream_categories c ON c.id=s.category_id WHERE s.owner_id=$1),(SELECT faction FROM faction_members WHERE user_id=$1)")
        .bind(&owner.id).fetch_one(&mut *db).await?;
    drop(db);
    let (viewer, faction) = viewer(&app, &jar).await?;
    let rotation = rotation_for(&app, viewer.as_deref(), faction.as_deref(), now).await?;
    let current = Stream {
        broadcast_id: String::new(),
        owner_id: owner.id.clone(),
        username: owner.username.clone(),
        display_name: owner.display_name.clone(),
        avatar_key: None,
        faction: owner_faction,
        title: String::new(),
        category_id: None,
        category: None,
        genre,
        started_at: now,
        viewers: 0,
        first_stream: false,
        returning: false,
        charity: None,
        mature: false,
        paid_promotion: false,
        language: None,
        tags: Vec::new(),
        restarted: false,
        costream: Vec::new(),
    };
    // Plays is offered only after every live creator, whatever its genre.
    let plays = crate::plays::owner(&mut *app.db.acquire().await?).await?;
    let mut next = suggest(&rotation, &current, rotation.len());
    plays_last(&mut next, plays.as_deref());
    let items: Vec<Value> = next.iter().take(8).map(|s| card(&app, s, now)).collect();
    Ok(Json(json!({"items":items})))
}

/// GET /api/admin/spotlights: staff spotlights, newest first.
async fn admin_list(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    safety::staff(&app, &jar).await?;
    let items: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',s.id,'username',c.username,'reason',s.reason,'starts_at',s.starts_at,'ends_at',s.ends_at,'ended_early_at',s.ended_early_at,'active',s.ended_early_at IS NULL AND s.ends_at>now()) FROM spotlights s JOIN channel_users c ON c.id=s.channel_id ORDER BY s.starts_at DESC LIMIT 100")
        .fetch_all(&app.db)
        .await?;
    Ok(Json(json!({"items":items})))
}
#[derive(Deserialize)]
struct NewSpotlight {
    username: String,
    reason: String,
    days: i64,
}
/// POST /api/admin/spotlights: at most 14 days, one active per channel, then a 7-day cooldown.
async fn admin_create(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<NewSpotlight>,
) -> Res<Json<Value>> {
    let staff = safety::staff_write(&app, &jar).await?;
    let reason = input.reason.trim();
    if reason.is_empty() || reason.chars().count() > 120 || reason.chars().any(char::is_control) {
        return Err(Fail::field(
            "reason",
            "Give a public reason of 1–120 characters.",
        ));
    }
    if !(1..=14).contains(&input.days) {
        return Err(Fail::field("days", "Spotlights last 1–14 days."));
    }
    let mut tx = app.db.begin().await?;
    let channel =
        profiles::eligible_by_name(&mut tx, input.username.trim().trim_start_matches('@'))
            .await?
            .ok_or_else(Fail::channel_missing)?;
    // Serialize spotlights for one channel so the one-active and cooldown rules hold under races.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('spotlight:'||$1))")
        .bind(&channel.id)
        .execute(&mut *tx)
        .await?;
    let blocked: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM spotlights WHERE channel_id=$1 AND coalesce(ended_early_at,ends_at)>now()-interval '7 days')")
        .bind(&channel.id)
        .fetch_one(&mut *tx)
        .await?;
    if blocked {
        return Err(Fail::conflict(
            "This channel has an active spotlight or one that ended in the last 7 days.",
        ));
    }
    let id = profiles::new_id();
    sqlx::query("INSERT INTO spotlights(id,channel_id,reason,ends_at,created_by) VALUES($1,$2,$3,now()+make_interval(days=>$4),$5)")
        .bind(&id).bind(&channel.id).bind(reason).bind(input.days as i32).bind(&staff.id).execute(&mut *tx).await?;
    safety::audit(
        &mut tx,
        Some(&staff.id),
        "create_spotlight",
        "profile",
        &channel.id,
        &[],
        reason,
        json!({"spotlight": id, "days": input.days}),
        false,
    )
    .await?;
    tx.commit().await?;
    admin_list(State(app), jar).await
}
/// POST /api/admin/spotlights/{id}/end
async fn admin_end(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let staff = safety::staff_write(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    let channel: Option<String> = sqlx::query_scalar("UPDATE spotlights SET ended_early_at=now() WHERE id=$1 AND ended_early_at IS NULL AND ends_at>now() RETURNING channel_id")
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?;
    let channel = channel.ok_or_else(|| Fail::conflict("That spotlight isn't active."))?;
    safety::audit(
        &mut tx,
        Some(&staff.id),
        "end_spotlight",
        "profile",
        &channel,
        &[],
        "Ended early",
        json!({"spotlight": id}),
        false,
    )
    .await?;
    tx.commit().await?;
    admin_list(State(app), jar).await
}

/// Usernames, public videos, Beacons, guilds and categories for the sitemap. Empty profiles stay out,
/// and so do categories nobody has streamed in the last 90 days: those pages have nothing of their own.
/// ponytail: 10,000 of each; a sitemap index if the directory outgrows that.
async fn sitemap(State(app): State<App>) -> Res<Json<Value>> {
    let channels: Vec<String> = sqlx::query_scalar("SELECT c.username FROM channel_users c WHERE c.eligible AND (c.bio<>'' OR c.avatar_key IS NOT NULL OR c.banner_key IS NOT NULL OR EXISTS(SELECT 1 FROM broadcasts b WHERE b.owner_id=c.id) OR EXISTS(SELECT 1 FROM videos v WHERE v.owner_id=c.id AND v.visibility='PUBLIC' AND v.status='READY' AND v.approval='APPROVED' AND NOT v.mature AND (v.expires_at IS NULL OR v.expires_at>now()))) ORDER BY lower(c.username) LIMIT 10000")
        .fetch_all(&app.db).await?;
    let videos: Vec<(String, String)> = sqlx::query_as("SELECT id, kind FROM videos WHERE visibility='PUBLIC' AND status='READY' AND approval='APPROVED' AND NOT mature AND (expires_at IS NULL OR expires_at>now()) AND owner_id IS NOT NULL ORDER BY created_at DESC LIMIT 10000")
        .fetch_all(&app.db).await?;
    let guilds: Vec<String> = sqlx::query_scalar(
        "SELECT slug FROM guilds WHERE status='ACTIVE' ORDER BY lower(slug) LIMIT 2000",
    )
    .fetch_all(&app.db)
    .await?;
    let categories: Vec<(String, String)> = sqlx::query_as("SELECT c.id, c.genre FROM stream_categories c WHERE c.active AND EXISTS(SELECT 1 FROM broadcast_categories b WHERE b.category_id=c.id AND coalesce(b.ended_at,now())>now()-interval '90 days') ORDER BY c.id LIMIT 5000")
        .fetch_all(&app.db).await?;
    let beacons = crate::beacons::listed(&mut *app.db.acquire().await?).await?;
    Ok(Json(json!({
        "channels": channels,
        "beacons": beacons,
        "categories": categories.into_iter().map(|(id, genre)| json!({"id": id, "genre": genre})).collect::<Vec<_>>(),
        "videos": videos.into_iter().map(|(id, kind)| json!({"id": id, "kind": kind})).collect::<Vec<_>>(),
        "guilds": guilds,
    })))
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/discovery/home", get(home))
        .route("/api/discovery/live", get(live))
        .route("/api/discovery/browse", get(browse))
        .route("/api/discovery/sitemap", get(sitemap))
        .route("/api/discovery/thumbnails/{id}", get(thumbnail))
        .route("/api/search", get(search))
        .route("/api/search/channels", get(search_starts))
        .route("/api/channels/{username}/suggestions", get(suggestions))
        .route("/api/admin/spotlights", get(admin_list).post(admin_create))
        .route("/api/admin/spotlights/{id}/end", post(admin_end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: &str, minutes_ago: i64, genre: &str, faction: &str) -> Stream {
        Stream {
            broadcast_id: id.into(),
            owner_id: format!("o-{id}"),
            username: id.into(),
            display_name: id.into(),
            avatar_key: None,
            faction: Some(faction.into()),
            title: id.into(),
            category_id: None,
            category: None,
            genre: Some(genre.into()),
            started_at: Utc::now() - Duration::minutes(minutes_ago),
            viewers: 0,
            first_stream: false,
            returning: false,
            charity: None,
            mature: false,
            paid_promotion: false,
            language: None,
            tags: Vec::new(),
            restarted: false,
            costream: Vec::new(),
        }
    }
    fn ids(v: &[Stream]) -> Vec<String> {
        v.iter().map(|s| s.broadcast_id.clone()).collect()
    }

    /// Runs the pointer the way `leader` does, slot by slot, returning who was first each slot.
    fn simulate(live_at: impl Fn(i64) -> Vec<Stream>, slots: i64) -> Vec<String> {
        let mut current: Option<Place> = None;
        (0..slots)
            .map(|slot| {
                let streams = live_at(slot);
                let mut places: Vec<Place> = streams.iter().map(place).collect();
                places.sort();
                current = if slot == 0 || current.is_none() {
                    next_place(&places, None)
                } else {
                    next_place(&places, current.as_ref())
                };
                rotate(streams, &[], current.as_ref())[0]
                    .broadcast_id
                    .clone()
            })
            .collect()
    }

    #[test]
    fn every_stream_reaches_the_top_within_a_cycle() {
        let streams: Vec<Stream> = (0..7)
            .map(|i| s(&format!("s{i}"), 100 - i, "art", "glint"))
            .collect();
        let firsts = simulate(|_| streams.clone(), 7);
        assert_eq!(
            firsts.into_iter().collect::<HashSet<_>>().len(),
            7,
            "every stream is first within one cycle"
        );
        let order = rotate(streams, &[], None);
        assert_eq!(order.len(), 7);
        assert_eq!(ids(&order).into_iter().collect::<HashSet<_>>().len(), 7);
    }

    #[test]
    fn streams_starting_and_ending_never_skip_anyone() {
        // Six streams live throughout; others start and end every slot, which used to shift the
        // cycle's offset and skip streams.
        let steady: Vec<Stream> = (0..6)
            .map(|i| s(&format!("steady{i}"), 500 - i, "art", "glint"))
            .collect();
        let live_at = |slot: i64| {
            let mut v = steady.clone();
            for k in 0..(slot % 4) {
                v.push(s(
                    &format!("churn{slot}-{k}"),
                    100 - slot - k,
                    "art",
                    "myria",
                ));
            }
            v
        };
        // Within one cycle (all streams live at most 6 + 3 at once) each steady stream leads.
        let firsts: HashSet<String> = simulate(live_at, 9).into_iter().collect();
        for i in 0..6 {
            assert!(
                firsts.contains(&format!("steady{i}")),
                "steady{i} reached the top"
            );
        }
        // An ended leader hands over to the next stream after it, not back to the start.
        let mut places: Vec<Place> = steady.iter().map(place).collect();
        places.sort();
        let gone = places[2].clone();
        let without: Vec<Stream> = steady
            .iter()
            .filter(|x| place(x) != gone)
            .cloned()
            .collect();
        assert_eq!(
            rotate(without, &[], Some(&gone))[0].broadcast_id,
            places[3].1
        );
    }

    #[test]
    fn home_turf_comes_round_more_often_and_size_never_matters() {
        let mut streams = vec![
            s("art", 50, "art", "aetheron"),
            s("fps1", 40, "fps_battle_royale", "myria"),
            s("fps2", 30, "fps_battle_royale", "myria"),
        ];
        let home = vec!["art".to_string()];
        // The pointer's stream stays first; after it, home-turf streams come first.
        let mut places: Vec<Place> = streams.iter().map(place).collect();
        places.sort();
        let fps_first = places.iter().find(|p| p.1 != "art").cloned().unwrap();
        assert_eq!(
            ids(&rotate(streams.clone(), &home, Some(&fps_first)))[..2],
            [fps_first.1.clone(), "art".to_string()],
            "the boosted stream comes right after the leader"
        );
        let orders = |streams: &[Stream]| -> Vec<Vec<String>> {
            places
                .iter()
                .map(|p| ids(&rotate(streams.to_vec(), &home, Some(p))))
                .collect()
        };
        let before = orders(&streams);
        streams[1].viewers = 100_000;
        assert_eq!(before, orders(&streams), "viewer counts change nothing");
    }

    #[test]
    fn plays_is_listed_after_every_creator() {
        // The 24/7 channel started long ago, so start order alone would put it first.
        let mut live = rotate(
            vec![
                s("plays", 9000, "art", "glint"),
                s("a", 5, "art", "myria"),
                s("b", 3, "music", "myria"),
            ],
            &[],
            None,
        );
        plays_last(&mut live, Some("o-plays"));
        assert_eq!(ids(&live), ["a", "b", "plays"], "creators keep their order");
        // Alone, Plays is what's live; with Plays switched off nothing moves.
        let mut alone = vec![s("plays", 9000, "art", "glint")];
        plays_last(&mut alone, Some("o-plays"));
        assert_eq!(ids(&alone), ["plays"]);
        plays_last(&mut live, None);
        assert_eq!(ids(&live), ["a", "b", "plays"]);
    }

    #[test]
    fn suggestions_prefer_genre_then_faction() {
        let current = s("me", 10, "art", "glint");
        let rotation = vec![
            s("other", 1, "music", "myria"),
            s("ally", 2, "music", "glint"),
            s("same", 3, "art", "myria"),
            current.clone(),
        ];
        assert_eq!(
            ids(&suggest(&rotation, &current, 8)),
            ["same", "ally", "other"]
        );
        assert_eq!(suggest(&rotation, &current, 1).len(), 1);
    }

    #[test]
    fn search_patterns_are_literal() {
        assert_eq!(like("a_b%c"), "%a\\_b\\%c%");
        assert_eq!(like("x\\y"), "%x\\\\y%");
    }
}
