//! Follows, public follower lists, War Council, blocks and the user card (docs/PROFILES.md).
use crate::{
    App,
    profiles::{
        ChannelUser, CursorQuery, Fail, Res, avatar_json, blocked_between, bump_section,
        channel_user_by_id, chip_sql, eligible_by_name, ensure_profile, ensure_unrestricted,
        follower_counts, hydrate, make_cursor, parse_cursor, rate, rate_in, section_revision,
        signed_in, viewer,
    },
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;

const PAGE: i64 = 50;
/// A follow counts (public numbers, alerts, milestones, the follow bonus) once the follower has
/// watched the channel live this long (docs/PROFILES.md "Verified followers").
pub const COUNTED_WATCH_MINUTES: i32 = 15;

/// What a follow does once it counts, inside its transaction: the follow bonus, the bot's line,
/// a milestone and the live events (the count is public, who followed is the channel's private
/// topic).
async fn announce_follow(app: &App, tx: &mut PgConnection, channel: &str, user: &str) -> Res<()> {
    crate::engagement::followed(&mut *tx, &app.config.engagement, channel, user).await?;
    crate::bot::record(&mut *tx, channel, "follow", user, 0).await?;
    crate::bot::follower_milestone(&mut *tx, channel).await?;
    let (followers, _) = follower_counts(&mut *tx, channel).await?;
    crate::events::emit(
        &mut *tx,
        channel,
        "follows",
        json!({"followers": followers}),
    )
    .await?;
    let (username, words): (String, Vec<String>) = sqlx::query_as("SELECT u.username,coalesce((SELECT banned_words FROM chat_settings WHERE channel_id=$2),'{}') FROM users u WHERE u.id=$1")
        .bind(user)
        .bind(channel)
        .fetch_one(&mut *tx)
        .await?;
    // A name with one of the channel's banned words never goes on stream (the bot's line is
    // refused the same way); the follow still counts.
    if !crate::moderation::code_allowed(&words, false, &username) {
        return Ok(());
    }
    crate::events::emit(
        &mut *tx,
        channel,
        "follows:detail",
        json!({"user": username}),
    )
    .await?;
    Ok(())
}

/// After each watch award: follows whose follower now has enough live watch time start counting.
/// One short transaction each, holding only the channel's profile lock (the lock `follow` takes,
/// so milestones stay exact).
pub async fn count_watched(app: &App) -> Res<()> {
    let ready: Vec<(String, String)> = sqlx::query_as(
        "SELECT f.following_id,f.follower_id FROM follows f JOIN engagement e ON e.channel_id=f.following_id AND e.user_id=f.follower_id
         WHERE f.counted_at IS NULL AND e.watch_minutes>=$1",
    )
    .bind(COUNTED_WATCH_MINUTES)
    .fetch_all(&app.db)
    .await?;
    for (channel, user) in ready {
        let mut tx = app.db.begin().await?;
        ensure_profile(&mut tx, &channel).await?;
        sqlx::query("SELECT 1 FROM profiles WHERE user_id=$1 FOR UPDATE")
            .bind(&channel)
            .execute(&mut *tx)
            .await?;
        let counted = sqlx::query("UPDATE follows SET counted_at=now() WHERE following_id=$1 AND follower_id=$2 AND counted_at IS NULL")
            .bind(&channel)
            .bind(&user)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if counted == 1 {
            announce_follow(app, &mut tx, &channel, &user).await?;
        }
        tx.commit().await?;
    }
    Ok(())
}

/// GET /api/me/followers: the owner's counted followers and the follows still waiting on watch
/// time (Studio only; the public count is the counted one).
pub async fn my_followers(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let (counted, _) = follower_counts(&mut db, &user.id).await?;
    let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM follows f JOIN channel_users c ON c.id=f.follower_id WHERE f.following_id=$1 AND f.counted_at IS NULL AND NOT c.internal AND c.deleted_at IS NULL")
        .bind(&user.id)
        .fetch_one(&mut *db)
        .await?;
    Ok(Json(
        json!({"counted": counted, "pending": pending, "watch_minutes": COUNTED_WATCH_MINUTES}),
    ))
}

/// Recomputes the cached raw follow counters for both users (the displayed counts are computed
/// exactly at read time with the visibility rules).
pub async fn refresh_counts(db: &mut PgConnection, ids: &[&str]) -> Res<()> {
    for id in ids {
        ensure_profile(db, id).await?;
        sqlx::query("UPDATE profiles SET follower_count=(SELECT count(*) FROM follows WHERE following_id=$1),following_count=(SELECT count(*) FROM follows WHERE follower_id=$1) WHERE user_id=$1")
            .bind(id)
            .execute(&mut *db)
            .await?;
    }
    Ok(())
}

/// PUT /api/follows/{username}
pub async fn follow(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    let target = eligible_by_name(&mut tx, &name)
        .await?
        .ok_or_else(Fail::channel_missing)?;
    if target.id == user.id {
        return Err(Fail::bad("You can't follow yourself."));
    }
    if blocked_between(&mut tx, &user.id, &target.id).await? {
        return Err(Fail::denied("You can't follow this channel."));
    }
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM follows WHERE follower_id=$1 AND following_id=$2)",
    )
    .bind(&user.id)
    .bind(&target.id)
    .fetch_one(&mut *tx)
    .await?;
    if !exists {
        rate_in(&mut tx, format!("follow:hour:{}", user.id), 30, 3600).await?;
        rate_in(&mut tx, format!("follow:day:{}", user.id), 100, 86400).await?;
        // Lock both profiles in a fixed order so concurrent follows keep exact counters.
        ensure_profile(&mut tx, &user.id).await?;
        ensure_profile(&mut tx, &target.id).await?;
        sqlx::query("SELECT 1 FROM profiles WHERE user_id IN ($1,$2) ORDER BY user_id FOR UPDATE")
            .bind(&user.id)
            .bind(&target.id)
            .execute(&mut *tx)
            .await?;
        // Checked again under the profile locks apply_block takes, so a block committed while
        // this follow waited is seen.
        if blocked_between(&mut tx, &user.id, &target.id).await? {
            return Err(Fail::denied("You can't follow this channel."));
        }
        // Counted at once when they've already watched enough; otherwise count_watched does it.
        let counted: Option<bool> = sqlx::query_scalar(
            "INSERT INTO follows(follower_id,following_id,counted_at) VALUES($1,$2,
                CASE WHEN EXISTS(SELECT 1 FROM engagement WHERE channel_id=$2 AND user_id=$1 AND watch_minutes>=$3) THEN now() END)
             ON CONFLICT DO NOTHING RETURNING counted_at IS NOT NULL",
        )
        .bind(&user.id)
        .bind(&target.id)
        .bind(COUNTED_WATCH_MINUTES)
        .fetch_optional(&mut *tx)
        .await?;
        refresh_counts(&mut tx, &[&user.id, &target.id]).await?;
        if counted == Some(true) {
            announce_follow(&app, &mut tx, &target.id, &user.id).await?;
        }
        crate::activity::record(
            &mut tx,
            &user.id,
            "follow",
            Some(&target.id),
            None,
            json!({}),
        )
        .await?;
    }
    let (followers, _) = follower_counts(&mut tx, &target.id).await?;
    tx.commit().await?;
    Ok(Json(
        json!({"following": true, "follower_count": followers}),
    ))
}
/// DELETE /api/follows/{username}
pub async fn unfollow(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    // Hidden channels get the same 404 as unknown names (docs/PROFILES.md).
    let target = eligible_by_name(&mut tx, &name)
        .await?
        .ok_or_else(Fail::channel_missing)?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM follows WHERE follower_id=$1 AND following_id=$2)",
    )
    .bind(&user.id)
    .bind(&target.id)
    .fetch_one(&mut *tx)
    .await?;
    if exists {
        rate_in(&mut tx, format!("follow:hour:{}", user.id), 30, 3600).await?;
        ensure_profile(&mut tx, &user.id).await?;
        ensure_profile(&mut tx, &target.id).await?;
        sqlx::query("SELECT 1 FROM profiles WHERE user_id IN ($1,$2) ORDER BY user_id FOR UPDATE")
            .bind(&user.id)
            .bind(&target.id)
            .execute(&mut *tx)
            .await?;
        // Follows lost are kept as totals only, never the follower (docs/ANALYTICS.md).
        sqlx::query("WITH gone AS (DELETE FROM follows WHERE follower_id=$1 AND following_id=$2 RETURNING following_id,created_at)
            INSERT INTO follow_losses(channel_id,followed_at,reason) SELECT following_id,created_at,'unfollow' FROM gone")
            .bind(&user.id)
            .bind(&target.id)
            .execute(&mut *tx)
            .await?;
        refresh_counts(&mut tx, &[&user.id, &target.id]).await?;
    }
    let (followers, _) = follower_counts(&mut tx, &target.id).await?;
    tx.commit().await?;
    Ok(Json(
        json!({"following": false, "follower_count": followers}),
    ))
}

async fn follow_list(
    app: &App,
    jar: &CookieJar,
    name: &str,
    cursor: &Option<String>,
    followers: bool,
) -> Res<Json<Value>> {
    let viewer = viewer(app, jar).await?;
    let mut db = app.db.acquire().await?;
    let owner = eligible_by_name(&mut db, name)
        .await?
        .ok_or_else(Fail::channel_missing)?;
    let after = parse_cursor(cursor)?;
    // A channel's public follower list shows counted follows, like its count.
    let (join_col, filter_col, counted) = if followers {
        (
            "follower_id",
            "following_id",
            "AND f.counted_at IS NOT NULL",
        )
    } else {
        ("following_id", "follower_id", "")
    };
    // Only literal column choices and chip SQL are interpolated; request values are bound.
    let rows: Vec<(Value, DateTime<Utc>, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {chip}, f.created_at, c.id FROM follows f JOIN channel_users c ON c.id=f.{join_col} \
         WHERE f.{filter_col}=$1 {counted} AND c.eligible \
         AND ($2::text IS NULL OR NOT EXISTS(SELECT 1 FROM user_blocks b WHERE (b.blocker_id=$2 AND b.blocked_id=c.id) OR (b.blocker_id=c.id AND b.blocked_id=$2))) \
         AND ($3::timestamptz IS NULL OR (f.created_at <= $3 AND (f.created_at,f.{join_col}) < ($3,$4))) \
         ORDER BY f.created_at DESC, f.{join_col} DESC LIMIT $5",
        chip = chip_sql("c")
    )))
    .bind(&owner.id)
    .bind(viewer.as_ref().map(|v| v.id.clone()))
    .bind(after.as_ref().map(|a| a.0))
    .bind(after.as_ref().map(|a| a.1.clone()).unwrap_or_default())
    .bind(PAGE + 1)
    .fetch_all(&mut *db)
    .await?;
    let more = rows.len() as i64 > PAGE;
    let rows = &rows[..rows.len().min(PAGE as usize)];
    let mut items: Vec<Value> = rows
        .iter()
        .map(|(chip, at, _)| json!({"user": chip, "followed_at": at}))
        .collect();
    items.iter_mut().for_each(|v| hydrate(app, v));
    let next = if more {
        rows.last().map(|(_, at, id)| make_cursor(*at, id))
    } else {
        None
    };
    Ok(Json(
        json!({"owner": {"username": owner.username, "display_name": owner.display_name}, "items": items, "next_cursor": next}),
    ))
}
pub async fn followers(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
    Query(q): CursorQuery,
) -> Res<Json<Value>> {
    follow_list(&app, &jar, &name, &q.cursor, true).await
}
pub async fn following(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
    Query(q): CursorQuery,
) -> Res<Json<Value>> {
    follow_list(&app, &jar, &name, &q.cursor, false).await
}
#[derive(Deserialize)]
pub struct FollowingQuery {
    cursor: Option<String>,
    #[serde(default)]
    live: bool,
}
/// Followed channels plus live members of followed guilds, without duplicate channels.
pub async fn my_following(
    State(app): State<App>,
    jar: CookieJar,
    Query(q): Query<FollowingQuery>,
) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let after = parse_cursor(&q.cursor)?;
    let mut db = app.db.acquire().await?;
    let guilds = crate::guilds::followed_members(&mut db, &user.id).await?;
    let guild_ids: Vec<_> = guilds.iter().map(|r| r.0.clone()).collect();
    let guild_dates: Vec<_> = guilds.iter().map(|r| r.1).collect();
    // Only literal column choices and chip SQL are interpolated; request values are bound.
    let rows: Vec<(Value, DateTime<Utc>, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH sources AS (SELECT following_id AS id,created_at FROM follows WHERE follower_id=$1 UNION ALL SELECT gs.id,gs.at FROM unnest($5::text[],$6::timestamptz[]) gs(id,at) WHERE {guild_live}), \
         f AS (SELECT id,max(created_at) AS created_at FROM sources GROUP BY id) \
         SELECT {chip} || jsonb_build_object('direct_follow',EXISTS(SELECT 1 FROM follows WHERE follower_id=$1 AND following_id=c.id)), f.created_at, c.id FROM f JOIN channel_users c ON c.id=f.id WHERE c.eligible \
         AND (NOT $7 OR {live}) AND NOT EXISTS(SELECT 1 FROM user_blocks b WHERE (b.blocker_id=$1 AND b.blocked_id=c.id) OR (b.blocker_id=c.id AND b.blocked_id=$1)) \
         AND ($2::timestamptz IS NULL OR (f.created_at,c.id) < ($2,$3)) ORDER BY f.created_at DESC, c.id DESC LIMIT $4",
        chip = chip_sql("c"), live = crate::playback::live_sql("c.id"), guild_live = crate::playback::live_sql("gs.id")
    )))
    .bind(&user.id)
    .bind(after.as_ref().map(|a| a.0))
    .bind(after.as_ref().map(|a| a.1.clone()).unwrap_or_default())
    .bind(PAGE + 1)
    .bind(guild_ids)
    .bind(guild_dates)
    .bind(q.live)
    .fetch_all(&mut *db)
    .await?;
    let more = rows.len() as i64 > PAGE;
    let rows = &rows[..rows.len().min(PAGE as usize)];
    let mature = crate::streams::mature_hidden(&mut db, Some(&user.id)).await?;
    let mut items: Vec<Value> = rows
        .iter()
        .filter(|(_, _, id)| !mature.contains(id))
        .map(|(chip, at, id)| json!({"user": chip, "followed_at": at,"guilds":guilds.iter().find(|g|g.0==*id).map(|g|&g.2)}))
        .collect();
    items.iter_mut().for_each(|v| hydrate(&app, v));
    Ok(Json(
        json!({"items": items, "next_cursor": if more { rows.last().map(|(_, at, id)| make_cursor(*at, id)) } else { None }}),
    ))
}

/// GET /api/me/suggestions: up to 8 channels to follow during onboarding. Live channels first,
/// then the viewer's own faction, then whoever streamed most recently. Never ranked by follower
/// or viewer counts. Excludes the viewer, channels already followed, and blocks either way.
pub async fn suggestions(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let faction = crate::factions::membership(&mut db, &user.id).await?;
    // Mature-labeled live channels are left out for under-18 accounts, like every other list.
    let hidden: Vec<String> = crate::streams::mature_hidden(&mut db, Some(&user.id))
        .await?
        .into_iter()
        .collect();
    // Only chip SQL and the live expression are interpolated; request values are bound.
    let rows: Vec<(Value,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {chip} FROM channel_users c \
         WHERE c.eligible AND c.id<>$1 AND NOT (c.id = ANY($3)) \
         AND NOT EXISTS(SELECT 1 FROM follows f WHERE f.follower_id=$1 AND f.following_id=c.id) \
         AND NOT EXISTS(SELECT 1 FROM user_blocks b WHERE (b.blocker_id=$1 AND b.blocked_id=c.id) OR (b.blocker_id=c.id AND b.blocked_id=$1)) \
         AND EXISTS(SELECT 1 FROM broadcasts s WHERE s.owner_id=c.id) \
         ORDER BY {live} DESC, ((SELECT m.faction FROM faction_members m WHERE m.user_id=c.id) IS NOT DISTINCT FROM $2) DESC, \
         (SELECT max(s.started_at) FROM broadcasts s WHERE s.owner_id=c.id) DESC NULLS LAST, c.id LIMIT 8",
        chip = chip_sql("c"),
        live = crate::playback::live_sql("c.id")
    )))
    .bind(&user.id)
    .bind(&faction)
    .bind(&hidden)
    .fetch_all(&mut *db)
    .await?;
    let mut items: Vec<Value> = rows.into_iter().map(|(chip,)| chip).collect();
    items.iter_mut().for_each(|v| hydrate(&app, v));
    Ok(Json(json!({ "items": items })))
}

/// One War Council seat as SQL: `(position, user chip or null, guild or null, available, blocked)`.
/// A seat holds a channel or a guild (an org); `$1` is the owner, `$2` the viewer (or null).
fn seats_sql() -> String {
    format!(
        "SELECT w.position, CASE WHEN w.member_id IS NOT NULL THEN {chip} END, \
         CASE WHEN w.guild_id IS NOT NULL THEN {guild} END, \
         coalesce(c.eligible, g.status='ACTIVE', false), \
         (c.id IS NOT NULL AND $2::text IS NOT NULL AND EXISTS(SELECT 1 FROM user_blocks b WHERE (b.blocker_id=$2 AND b.blocked_id=c.id) OR (b.blocker_id=c.id AND b.blocked_id=$2))) \
         FROM war_council w LEFT JOIN channel_users c ON c.id=w.member_id LEFT JOIN guilds g ON g.id=w.guild_id \
         WHERE w.user_id=$1 ORDER BY w.position",
        chip = chip_sql("c"),
        guild = GUILD_SEAT
    )
}
/// A guild seat's JSON; `guild_image` becomes `image` in `guild_images`.
const GUILD_SEAT: &str = "jsonb_build_object('slug',g.slug,'name',g.name,'tag',g.tag,'verified',g.verified,'guild_image',CASE WHEN g.emblem_visible THEN g.avatar_key END)";
type Seat = (i32, Option<Value>, Option<Value>, bool, bool);
async fn seats(
    app: &App,
    db: &mut PgConnection,
    owner_id: &str,
    viewer_id: Option<&str>,
) -> Res<Vec<Seat>> {
    // Only literal column choices and chip SQL are interpolated; request values are bound.
    let mut rows: Vec<Seat> = sqlx::query_as(sqlx::AssertSqlSafe(seats_sql()))
        .bind(owner_id)
        .bind(viewer_id)
        .fetch_all(&mut *db)
        .await?;
    let mut guilds: Vec<&mut Value> = rows.iter_mut().filter_map(|r| r.2.as_mut()).collect();
    guild_images(app, db, &mut guilds).await?;
    for r in &mut rows {
        if let Some(user) = r.1.as_mut() {
            hydrate(app, user);
        }
    }
    Ok(rows)
}
/// Guild emblems as image URLs, unless held by a removal request.
async fn guild_images(app: &App, db: &mut PgConnection, guilds: &mut [&mut Value]) -> Res<()> {
    let roots: Vec<String> = guilds
        .iter()
        .filter_map(|g| g["guild_image"].as_str().map(str::to_owned))
        .collect();
    let held = if roots.is_empty() {
        Default::default()
    } else {
        crate::media::removal::held_roots(db, &roots).await?
    };
    for g in guilds.iter_mut() {
        let key = g.as_object_mut().and_then(|o| o.remove("guild_image"));
        let image = key
            .as_ref()
            .and_then(Value::as_str)
            .filter(|k| !held.contains(*k))
            .map(|k| crate::profiles::media_url(app, &format!("{k}/112.webp")));
        g["image"] = json!(image);
    }
    Ok(())
}

/// War Council for display: available seats in stored order (gaps filled), plus the owner notice.
pub async fn war_council_read(
    app: &App,
    db: &mut PgConnection,
    owner_id: &str,
    viewer_id: Option<&str>,
    is_owner: bool,
) -> Res<Value> {
    let rows = seats(app, db, owner_id, viewer_id).await?;
    let mut members: Vec<Value> = rows
        .iter()
        .filter(|r| r.3 && !r.4)
        .map(|r| json!({"position": r.0, "user": r.1, "guild": r.2, "crown": false}))
        .collect();
    if let Some(first) = members.first_mut() {
        first["crown"] = json!(true);
    }
    let unavailable = rows.iter().filter(|r| !r.3).count();
    Ok(json!({"members": members, "unavailable_count": if is_owner { unavailable } else { 0 }}))
}
/// GET /api/me/war-council: the owner's stored list including unavailable seats.
pub async fn my_war_council(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let rows: Vec<Value> = seats(&app, &mut db, &user.id, None)
        .await?
        .into_iter()
        .map(|r| json!({"position": r.0, "user": r.1, "guild": r.2, "available": r.3}))
        .collect();
    Ok(Json(
        json!({"members": rows, "revision": section_revision(&mut db, &user.id, "war_council").await?}),
    ))
}
#[derive(Deserialize)]
pub struct Search {
    q: String,
}
/// GET /api/me/war-council/search?q=: eligible users by username or display name, and active
/// guilds by name, tag or address that haven't blocked the searcher (10 each).
pub async fn war_council_search(
    State(app): State<App>,
    jar: CookieJar,
    Query(input): Query<Search>,
) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let q = input.q.trim();
    if q.is_empty() || q.chars().count() > 32 {
        return Ok(Json(json!({"results": [], "guilds": []})));
    }
    rate(&app, format!("search:{}", user.id), 60, 60).await?;
    let pattern = format!(
        "{}%",
        q.to_lowercase()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let mut db = app.db.acquire().await?;
    // Only literal column choices and chip SQL are interpolated; request values are bound.
    let mut rows: Vec<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {chip} FROM channel_users c WHERE c.eligible AND c.id<>$1 \
         AND NOT EXISTS(SELECT 1 FROM user_blocks b WHERE (b.blocker_id=$1 AND b.blocked_id=c.id) OR (b.blocker_id=c.id AND b.blocked_id=$1)) \
         AND (lower(c.username) LIKE $2 OR lower(c.display_name) LIKE $2) ORDER BY (lower(c.username)=lower($3)) DESC, lower(c.username) LIMIT 10",
        chip = chip_sql("c")
    )))
    .bind(&user.id)
    .bind(&pattern)
    .bind(q)
    .fetch_all(&mut *db)
    .await?;
    rows.iter_mut().for_each(|v| hydrate(&app, v));
    let mut guilds: Vec<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {GUILD_SEAT} FROM guilds g WHERE g.status='ACTIVE' \
         AND NOT EXISTS(SELECT 1 FROM guild_blocks b WHERE b.guild_id=g.id AND b.user_id=$1) \
         AND (lower(g.name) LIKE $2 OR lower(g.tag) LIKE $2 OR lower(g.slug) LIKE $2) ORDER BY g.verified DESC, lower(g.name) LIMIT 10"
    )))
    .bind(&user.id)
    .bind(&pattern)
    .fetch_all(&mut *db)
    .await?;
    guild_images(&app, &mut db, &mut guilds.iter_mut().collect::<Vec<_>>()).await?;
    Ok(Json(json!({"results": rows, "guilds": guilds})))
}
#[derive(Deserialize)]
pub struct CouncilInput {
    /// Usernames, or `g/{slug}` for a guild (its page address; usernames can't contain `/`).
    members: Vec<String>,
    revision: Option<i64>,
}
/// PUT /api/me/war-council: replaces the ordered list in one transaction.
pub async fn save_war_council(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<CouncilInput>,
) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    if input.members.len() > 8 {
        return Err(Fail::conflict("Your War Council is full."));
    }
    let mut tx = app.db.begin().await?;
    ensure_unrestricted(&mut tx, &user.id).await?;
    ensure_profile(&mut tx, &user.id).await?;
    let revision = bump_section(&mut tx, &user.id, "war_council", input.revision).await?;
    let existing: Vec<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT member_id,guild_id FROM war_council WHERE user_id=$1")
            .bind(&user.id)
            .fetch_all(&mut *tx)
            .await?;
    // Seats that became unavailable may stay where they were; new ones must be eligible.
    let mut seats: Vec<(Option<String>, Option<String>)> = Vec::new();
    for name in &input.members {
        let seat = if let Some(slug) = name.strip_prefix("g/") {
            let guild: Option<(String, bool)> = sqlx::query_as(
                "SELECT g.id, g.status='ACTIVE' AND NOT EXISTS(SELECT 1 FROM guild_blocks b WHERE b.guild_id=g.id AND b.user_id=$2) FROM guilds g WHERE lower(g.slug)=lower($1)",
            )
            .bind(slug)
            .bind(&user.id)
            .fetch_optional(&mut *tx)
            .await?;
            let (id, ok) = guild
                .ok_or_else(|| Fail::new(StatusCode::NOT_FOUND, "That guild can't be added."))?;
            if !ok && !existing.iter().any(|e| e.1.as_deref() == Some(id.as_str())) {
                return Err(Fail::new(
                    StatusCode::NOT_FOUND,
                    "That guild can't be added.",
                ));
            }
            (None, Some(id))
        } else {
            let member: Option<ChannelUser> =
                sqlx::query_as("SELECT * FROM channel_users WHERE lower(username)=lower($1)")
                    .bind(name)
                    .fetch_optional(&mut *tx)
                    .await?;
            let member = member
                .ok_or_else(|| Fail::new(StatusCode::NOT_FOUND, "That user can't be added."))?;
            if member.id == user.id {
                return Err(Fail::bad("You can't add yourself."));
            }
            if !member.eligible
                && !existing
                    .iter()
                    .any(|e| e.0.as_deref() == Some(member.id.as_str()))
            {
                return Err(Fail::new(
                    StatusCode::NOT_FOUND,
                    "That user can't be added.",
                ));
            }
            if blocked_between(&mut tx, &user.id, &member.id).await? {
                return Err(Fail::denied("That user can't be added."));
            }
            (Some(member.id), None)
        };
        if seats.contains(&seat) {
            return Err(Fail::bad("Each member can appear once."));
        }
        seats.push(seat);
    }
    sqlx::query("DELETE FROM war_council WHERE user_id=$1")
        .bind(&user.id)
        .execute(&mut *tx)
        .await?;
    for (i, (member, guild)) in seats.iter().enumerate() {
        sqlx::query(
            "INSERT INTO war_council(user_id,position,member_id,guild_id) VALUES($1,$2,$3,$4)",
        )
        .bind(&user.id)
        .bind(i as i32 + 1)
        .bind(member)
        .bind(guild)
        .execute(&mut *tx)
        .await?;
    }
    if !seats.is_empty() {
        crate::activity::record(
            &mut tx,
            &user.id,
            "war_council",
            None,
            None,
            json!({"count": seats.len()}),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"saved": true, "revision": revision})))
}

/// Applies block side effects in the caller's transaction.
pub async fn apply_block(db: &mut PgConnection, blocker: &str, blocked: &str) -> Res<()> {
    sqlx::query(
        "INSERT INTO user_blocks(blocker_id,blocked_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
    )
    .bind(blocker)
    .bind(blocked)
    .execute(&mut *db)
    .await?;
    ensure_profile(db, blocker).await?;
    ensure_profile(db, blocked).await?;
    sqlx::query("SELECT 1 FROM profiles WHERE user_id IN ($1,$2) ORDER BY user_id FOR UPDATE")
        .bind(blocker)
        .bind(blocked)
        .execute(&mut *db)
        .await?;
    sqlx::query("WITH gone AS (DELETE FROM follows WHERE (follower_id=$1 AND following_id=$2) OR (follower_id=$2 AND following_id=$1) RETURNING following_id,created_at)
        INSERT INTO follow_losses(channel_id,followed_at,reason) SELECT following_id,created_at,'block' FROM gone").bind(blocker).bind(blocked).execute(&mut *db).await?;
    refresh_counts(db, &[blocker, blocked]).await?;
    for (owner, member) in [(blocker, blocked), (blocked, blocker)] {
        let removed = sqlx::query("DELETE FROM war_council WHERE user_id=$1 AND member_id=$2")
            .bind(owner)
            .bind(member)
            .execute(&mut *db)
            .await?;
        if removed.rows_affected() > 0 {
            // Compact positions so the remaining seats keep their order.
            crate::profile_jobs::compact_council(db, owner).await?;
        }
    }
    // The blocked user's pending content on the blocker's channel is rejected.
    sqlx::query("UPDATE wall_posts SET status='REJECTED',moderated_at=now() WHERE wall_owner_id=$1 AND author_id=$2 AND status='PENDING'").bind(blocker).bind(blocked).execute(&mut *db).await?;
    sqlx::query("UPDATE wall_replies r SET status='REJECTED',moderated_at=now() FROM wall_posts p WHERE r.post_id=p.id AND p.wall_owner_id=$1 AND r.author_id=$2 AND r.status='PENDING'").bind(blocker).bind(blocked).execute(&mut *db).await?;
    sqlx::query("UPDATE fan_art SET status='REJECTED',reviewed_at=now() WHERE channel_id=$1 AND submitter_id=$2 AND status='PENDING'").bind(blocker).bind(blocked).execute(&mut *db).await?;
    Ok(())
}
/// PUT /api/blocks/{username}: silent, immediate, capped at 1,000.
pub async fn block(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    let target: Option<ChannelUser> = sqlx::query_as(
        "SELECT * FROM channel_users WHERE lower(username)=lower($1) AND deleted_at IS NULL",
    )
    .bind(&name)
    .fetch_optional(&mut *tx)
    .await?;
    // Unknown, deleted and internal names answer like a block so nothing reveals which accounts
    // exist or are restricted (docs/PROFILES.md).
    let Some(target) = target.filter(|t| !t.internal) else {
        return Ok(Json(json!({"blocked": true})));
    };
    if target.id == user.id {
        return Err(Fail::bad("You can't block yourself."));
    }
    block_with_limits(&mut tx, &user.id, &target.id).await?;
    tx.commit().await?;
    app.chat.blocks_changed();
    crate::dms::blocked(&app, &user.id, &target.id).await;
    Ok(Json(json!({"blocked": true})))
}
/// A new block spends the 30-per-hour block/unblock budget and respects the 1,000 cap; an
/// existing one is free. Used by PUT /api/blocks and the wall queue.
pub async fn block_with_limits(tx: &mut PgConnection, blocker: &str, blocked: &str) -> Res<()> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM user_blocks WHERE blocker_id=$1 AND blocked_id=$2)",
    )
    .bind(blocker)
    .bind(blocked)
    .fetch_one(&mut *tx)
    .await?;
    if !exists {
        rate_in(&mut *tx, format!("block:{blocker}"), 30, 3600).await?;
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM user_blocks WHERE blocker_id=$1")
            .bind(blocker)
            .fetch_one(&mut *tx)
            .await?;
        if count >= 1000 {
            return Err(Fail::conflict(
                "You've reached the limit of 1,000 blocked users.",
            ));
        }
    }
    // Idempotent, so an existing block still rejects anything the author left pending.
    apply_block(tx, blocker, blocked).await
}
/// DELETE /api/blocks/{username}: restores nothing that was removed.
pub async fn unblock(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    let removed = sqlx::query("DELETE FROM user_blocks WHERE blocker_id=$1 AND blocked_id=(SELECT id FROM users WHERE lower(username)=lower($2))").bind(&user.id).bind(&name).execute(&mut *tx).await?;
    if removed.rows_affected() > 0 {
        // Over the limit, the transaction is dropped and the block stays.
        rate_in(&mut tx, format!("block:{}", user.id), 30, 3600).await?;
        tx.commit().await?;
        app.chat.blocks_changed();
    }
    Ok(Json(json!({"blocked": false})))
}
/// GET /api/me/blocks
pub async fn my_blocks(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let rows: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('username',u.username,'blocked_at',b.created_at) FROM user_blocks b JOIN users u ON u.id=b.blocked_id WHERE b.blocker_id=$1 ORDER BY b.created_at DESC")
        .bind(&user.id)
        .fetch_all(&mut *db)
        .await?;
    Ok(Json(json!({"items": rows})))
}

/// Linked Twitch and Discord handles, only when the owner opted in (decision P6).
pub async fn also_known_as(db: &mut PgConnection, user_id: &str) -> Res<Vec<Value>> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT i.provider,i.handle FROM identities i JOIN profiles p ON p.user_id=i.user_id WHERE i.user_id=$1 AND p.show_linked_accounts AND i.handle IS NOT NULL AND i.provider IN ('twitch','discord') ORDER BY i.provider DESC")
        .bind(user_id)
        .fetch_all(&mut *db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(provider, handle)| {
            let url = (provider == "twitch").then(|| format!("https://twitch.tv/{handle}"));
            json!({"platform": provider, "handle": handle, "url": url})
        })
        .collect())
}
#[derive(Deserialize)]
pub struct CardQuery {
    /// The channel whose chat the card was opened from: the card then shows the person's role
    /// there (Broadcaster, Moderator, Editor, VIP, subscriber) and loyalty rank.
    channel: Option<String>,
}
/// The person's marks in one channel, the same ones its chat shows beside their name. The
/// Broadcaster role belongs only to the channel's owner.
async fn in_channel(db: &mut PgConnection, channel: &str, user: &str) -> Res<Option<Value>> {
    let Some(owner) = eligible_by_name(db, channel).await? else {
        return Ok(None);
    };
    let (moderator, editor, vip, sub, earned): (bool, bool, bool, Option<Value>, i64) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM channel_moderators WHERE channel_id=$1 AND user_id=$2),
            EXISTS(SELECT 1 FROM channel_editors WHERE channel_id=$1 AND user_id=$2),
            EXISTS(SELECT 1 FROM channel_vips WHERE channel_id=$1 AND user_id=$2),
            (SELECT jsonb_build_object('tier',tier,'months',months) FROM channel_subs WHERE channel_id=$1 AND user_id=$2 AND paid_through>now()),
            coalesce((SELECT earned FROM engagement WHERE channel_id=$1 AND user_id=$2),0)",
    )
    .bind(&owner.id)
    .bind(user)
    .fetch_one(&mut *db)
    .await?;
    let role = if owner.id == user {
        Some("owner")
    } else if moderator {
        Some("moderator")
    } else {
        None
    };
    Ok(Some(
        json!({"channel": owner.username, "role": role, "editor": editor, "vip": vip, "sub": sub, "loyalty": crate::progression::loyalty(earned)}),
    ))
}
/// GET /api/users/{username}/card
pub async fn card(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
    Query(query): Query<CardQuery>,
) -> Res<Json<Value>> {
    let viewer = viewer(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let user = eligible_by_name(&mut db, &name)
        .await?
        .ok_or_else(Fail::missing)?;
    let (followers, _) = follower_counts(&mut db, &user.id).await?;
    let (following, blocked, is_self, can_message) = match &viewer {
        Some(v) if v.id != user.id => {
            let (f, b): (bool, bool) = sqlx::query_as("SELECT EXISTS(SELECT 1 FROM follows WHERE follower_id=$1 AND following_id=$2),EXISTS(SELECT 1 FROM user_blocks WHERE blocker_id=$1 AND blocked_id=$2)").bind(&v.id).bind(&user.id).fetch_one(&mut *db).await?;
            let can_message = crate::dms::refusal(&mut db, &v.id, &user.id)
                .await?
                .is_none();
            (f, b, false, can_message)
        }
        Some(_) => (false, false, true, false),
        None => (false, false, false, false),
    };
    let me = channel_user_by_id(&mut db, &user.id)
        .await?
        .ok_or_else(Fail::missing)?;
    let also_known_as = match &viewer {
        Some(v) if v.id != user.id && blocked_between(&mut db, &v.id, &user.id).await? => {
            Vec::new()
        }
        _ => also_known_as(&mut db, &user.id).await?,
    };
    let faction = crate::factions::membership(&mut db, &me.id).await?;
    let level = crate::progression::level(crate::progression::total(&mut db, &me.id).await?);
    // The same marks chat shows beside a name: creator tier (1-3, none below) and Staff.
    let creator_tier = crate::tiers::tier_of(&mut db, &me.id).await?;
    let staff = crate::safety::is_staff(&mut db, &me.id).await?;
    let in_channel = match query.channel.as_deref() {
        Some(channel) => in_channel(&mut db, channel, &me.id).await?,
        None => None,
    };
    Ok(Json(json!({
        "username": me.username,
        "also_known_as": also_known_as,
        "display_name": me.display_name,
        "avatar": avatar_json(&app, me.avatar_key.as_deref()),
        "bio": me.bio.chars().take(160).collect::<String>(),
        "follower_count": followers,
        "joined_at": me.created_at,
        "viewer": {"signed_in": viewer.is_some(), "is_self": is_self, "following": following, "blocked": blocked, "can_message": can_message},
        "faction": faction,
        "live": crate::playback::is_live(&mut db, &me.id).await?,
        "level": level,
        "title": crate::progression::title(level, faction.as_deref()),
        "frame": crate::achievements::frame(&mut db, &me.id, level).await?,
        "showcase": crate::achievements::showcase(&mut db, &me.id).await?,
        "supporter": crate::supporters::marks(&mut db, &me.id).await?,
        "creator_tier": (creator_tier > 0).then_some(creator_tier),
        "staff": staff,
        "in_channel": in_channel,
    })))
}
