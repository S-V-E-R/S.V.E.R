use super::*;
use axum::extract::Query;
use chrono::{DateTime, Utc};

pub(super) async fn card(app: &App, db: &mut PgConnection, g: &Guild) -> Res<Value> {
    let avatar = if g.emblem_visible {
        g.avatar_key.as_deref()
    } else {
        None
    };
    let image = match avatar {
        Some(k) if !media::removal::held(db, k).await? => {
            json!(profiles::media_url(app, &format!("{k}/112.webp")))
        }
        _ => Value::Null,
    };
    let banner = match g.banner_key.as_deref() {
        Some(k) if !media::removal::held(db, k).await? => profiles::banner_json(app, Some(k)),
        _ => Value::Null,
    };
    Ok(
        json!({"id":g.id,"slug":g.slug,"name":g.name,"tag":g.tag,"tagline":g.tagline,"about":g.about,"status":g.status,"recruiting":g.recruiting&&g.status=="ACTIVE","verified":g.verified,"avatar":image,"banner":banner,"revision":g.revision}),
    )
}
#[derive(Deserialize)]
pub(super) struct ListQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    offset: i64,
}
pub(super) async fn list(State(app): State<App>, Query(q): Query<ListQuery>) -> Res<Json<Value>> {
    if q.q.len() > 100 || !(0..=10000).contains(&q.offset) {
        return Err(Fail::bad("Invalid guild search."));
    }
    let mut db = app.db.acquire().await?;
    let mut items = search(&app, &mut db, q.q.trim(), q.offset, 31).await?;
    let more = items.len() > 30;
    items.truncate(30);
    Ok(Json(
        json!({"items":items,"next_offset":more.then_some(q.offset+30)}),
    ))
}
#[derive(FromRow)]
struct Hit {
    #[sqlx(flatten)]
    guild: Guild,
    live: bool,
}
/// Active guilds whose name or tag contains `q` (all of them when empty), those with a member live
/// first (`live`), then A to Z. Never by size: how many members or viewers they have is no input.
pub async fn search(
    app: &App,
    db: &mut PgConnection,
    q: &str,
    offset: i64,
    limit: i64,
) -> Res<Vec<Value>> {
    // Only the fixed live-state fragment is interpolated; the text and page are bound.
    let rows: Vec<Hit> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT g.*,EXISTS(SELECT 1 FROM guild_members m JOIN channel_users c ON c.id=m.user_id AND c.eligible WHERE m.guild_id=g.id AND {}) AS live
         FROM guilds g WHERE g.status='ACTIVE' AND (strpos(lower(fold_accents(g.name)),lower(fold_accents($1)))>0 OR strpos(lower(g.tag),lower($1))>0)
         ORDER BY live DESC,lower(g.name),g.id LIMIT $3 OFFSET $2",
        crate::playback::live_sql("m.user_id")
    )))
    .bind(q)
    .bind(offset)
    .bind(limit)
    .fetch_all(&mut *db)
    .await?;
    let mut items = Vec::new();
    for hit in rows {
        let mut item = card(app, db, &hit.guild).await?;
        item["live"] = json!(hit.live);
        items.push(item);
    }
    Ok(items)
}
pub(super) async fn page(
    State(app): State<App>,
    jar: CookieJar,
    Path(slug): Path<String>,
) -> Res<Json<Value>> {
    let viewer = profiles::viewer(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let g = load(&mut db, &slug).await?;
    // An orphaned archive has no account left for content review; retain it only for staff.
    if g.leader_id.is_none() && super::owner(&mut db, &g.id).await?.is_none() {
        return Err(Fail::missing());
    }
    let me = match &viewer {
        Some(u) => role(&mut db, &g, &u.id).await?,
        None => None,
    };
    let manage = matches!(me, Some("leader" | "officer"))
        && g.status == "ACTIVE"
        && match &viewer {
            Some(u) => profiles::channel_user_by_id(&mut db, &u.id)
                .await?
                .is_some_and(|p| p.eligible),
            None => false,
        };
    let rows:Vec<(String,bool,String,DateTime<Utc>)>=sqlx::query_as("SELECT user_id,officer,title,joined_at FROM guild_members WHERE guild_id=$1 ORDER BY joined_at,user_id")
        .bind(&g.id).fetch_all(&mut *db).await?;
    let ids: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    let users = profiles::public_channels(&mut db, &ids).await?;
    // One query each for blocks, live state and schedules, however large the guild.
    let blocked = match &viewer {
        Some(v) if !manage => profiles::blocked_among(&mut db, &v.id, &ids).await?,
        _ => Default::default(),
    };
    let live = crate::playback::live_among(&mut db, &ids).await?;
    let mut upcoming = crate::studio::next_occurrences_for(&mut db, &ids, 20).await?;
    let mut members = Vec::new();
    let mut schedule = Vec::new();
    for (id, officer, title, at) in rows {
        let user = match users.iter().find(|u| u.id == id) {
            Some(u) => Some(u.clone()),
            None if manage => profiles::channel_user_by_id(&mut db, &id).await?,
            None => None,
        };
        let Some(user) = user else {
            continue;
        };
        if blocked.contains(&id) {
            continue;
        }
        let live = user.eligible && live.contains(&id);
        let chip = profiles::chip(&app, &user);
        members.push(json!({"user":chip,"live":live,"role":if g.leader_id.as_deref()==Some(&id){"leader"}else if officer{"officer"}else{"member"},"title":title,"joined_at":at}));
        if !user.eligible {
            continue;
        }
        for occurrence in upcoming.remove(&id).unwrap_or_default() {
            schedule.push(json!({"user":chip,"occurrence":occurrence}));
        }
    }
    // Existing schedule expansion owns DST. Team lists never sort by audience size.
    members.sort_by_key(|m| !m["live"].as_bool().unwrap_or(false));
    schedule.sort_by(|a, b| {
        a["occurrence"]["start_at"]
            .as_str()
            .cmp(&b["occurrence"]["start_at"].as_str())
    });
    schedule.truncate(100);
    let (follow, muted, application, badge, invite) = if let Some(u) = &viewer {
        let follow: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM guild_follows WHERE guild_id=$1 AND user_id=$2)",
        )
        .bind(&g.id)
        .bind(&u.id)
        .fetch_one(&mut *db)
        .await?;
        let muted = !notify_allowed(&mut db, &g.id, &u.id).await?;
        let application:Option<Value>=sqlx::query_scalar("SELECT jsonb_build_object('status',status,'message',message,'note',note,'created_at',created_at,'reapply_at',declined_at+interval '7 days') FROM guild_applications WHERE guild_id=$1 AND user_id=$2").bind(&g.id).bind(&u.id).fetch_optional(&mut *db).await?;
        let badge: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM guild_badges WHERE guild_id=$1 AND user_id=$2)",
        )
        .bind(&g.id)
        .bind(&u.id)
        .fetch_one(&mut *db)
        .await?;
        let invite:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM guild_invitations WHERE guild_id=$1 AND user_id=$2 AND created_at>now()-interval '30 days')").bind(&g.id).bind(&u.id).fetch_one(&mut *db).await?;
        (follow, muted, application, badge, invite)
    } else {
        (false, false, None, false, false)
    };
    // A pending leadership transfer, shown to the leader and the member it was offered to.
    let transfer: Option<Value> = match &viewer {
        Some(u) => sqlx::query_scalar("SELECT jsonb_build_object('to',c.username,'mine',t.to_user_id=$2,'proposed_at',t.proposed_at,'expires_at',t.proposed_at+interval '7 days','accepted_at',t.accepted_at,'completes_at',t.completes_at) FROM guild_transfers t JOIN channel_users c ON c.id=t.to_user_id WHERE t.guild_id=$1 AND (t.to_user_id=$2 OR t.proposed_by=$2)")
            .bind(&g.id).bind(&u.id).fetch_optional(&mut *db).await?,
        None => None,
    };
    let management = if manage {
        let applications:Vec<Value>=sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT jsonb_build_object('id',a.id,'user',{},'message',a.message,'created_at',a.created_at) FROM guild_applications a JOIN channel_users c ON c.id=a.user_id WHERE a.guild_id=$1 AND a.status='OPEN' ORDER BY a.created_at,a.id",profiles::chip_sql("c"))))
            .bind(&g.id).fetch_all(&mut *db).await?;
        // Staff actions (from /admin/guilds, and an offer cancelled by a staff reassignment in the
        // same transaction) show "Staff", not who acted.
        let events:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',e.id,'action',e.action,'actor',CASE WHEN e.actor_id IS NOT NULL AND (e.action IN ('verify','decline_verification','unverify','approve_emblem','remove_emblem','disband','reset','rename','reassign_owner') OR e.action='transfer_cancelled' AND EXISTS(SELECT 1 FROM guild_events r WHERE r.guild_id=e.guild_id AND r.actor_id=e.actor_id AND r.action='reassign_owner' AND r.created_at=e.created_at)) THEN 'Staff' ELSE (SELECT username FROM channel_users WHERE id=e.actor_id AND deleted_at IS NULL) END,'subject',(SELECT username FROM channel_users WHERE id=e.subject_id AND deleted_at IS NULL),'created_at',e.created_at) FROM guild_events e WHERE e.guild_id=$1 ORDER BY e.id DESC LIMIT 100").bind(&g.id).fetch_all(&mut *db).await?;
        let blocks:Vec<String>=sqlx::query_scalar("SELECT c.username FROM guild_blocks b JOIN channel_users c ON c.id=b.user_id WHERE b.guild_id=$1 AND c.deleted_at IS NULL ORDER BY lower(c.username)").bind(&g.id).fetch_all(&mut *db).await?;
        let verification:Option<Value>=sqlx::query_scalar("SELECT jsonb_build_object('status',status,'note',note) FROM guild_verification WHERE guild_id=$1").bind(&g.id).fetch_optional(&mut *db).await?;
        let mut value = json!({"applications":applications,"events":events,"blocks":blocks,"verification":verification});
        profiles::hydrate(&app, &mut value);
        value
    } else {
        Value::Null
    };
    Ok(Json(
        json!({"guild":card(&app,&mut db,&g).await?,"members":members,"schedule":schedule,"viewer":{"signed_in":viewer.is_some(),"role":me,"can_manage":manage,"following":follow,"muted":muted,"application":application,"badge":badge,"invited":invite,"transfer":transfer},"management":management}),
    ))
}
pub(super) async fn mine(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let rows:Vec<Guild>=sqlx::query_as("SELECT g.* FROM guilds g WHERE g.status<>'REMOVED' AND (EXISTS(SELECT 1 FROM guild_members m WHERE m.guild_id=g.id AND m.user_id=$1) OR EXISTS(SELECT 1 FROM guild_invitations i WHERE i.guild_id=g.id AND i.user_id=$1) OR EXISTS(SELECT 1 FROM guild_applications a WHERE a.guild_id=g.id AND a.user_id=$1)) ORDER BY lower(g.name)")
        .bind(&user.id).fetch_all(&mut *db).await?;
    let mut items = Vec::new();
    for g in rows {
        let mut c = card(&app, &mut db, &g).await?;
        c["role"] = json!(role(&mut db, &g, &user.id).await?);
        items.push(c);
    }
    let can_create = streams::eligible(&mut db, &user).await?
        && streams::has_streamed(&mut db, &user.id).await?
        && !items
            .iter()
            .any(|g| g["role"] == "leader" && g["status"] == "ACTIVE")
        && items
            .iter()
            .filter(|g| !g["role"].is_null() && g["status"] == "ACTIVE")
            .count()
            < 3;
    let badge: Option<String> =
        sqlx::query_scalar("SELECT guild_id FROM guild_badges WHERE user_id=$1")
            .bind(&user.id)
            .fetch_optional(&mut *db)
            .await?;
    Ok(Json(
        json!({"items":items,"can_create":can_create,"badge":badge}),
    ))
}
/// GET /api/me/guilds/live: guildmates live now across the viewer's active guilds, for Studio.
pub(super) async fn live_mates(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    // Only fixed SQL fragments are interpolated; the user is bound.
    let rows: Vec<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM channel_users c WHERE c.eligible AND c.id<>$1 AND {}
            AND c.id IN (SELECT m.user_id FROM guild_members me JOIN guilds g ON g.id=me.guild_id AND g.status='ACTIVE' JOIN guild_members m ON m.guild_id=g.id WHERE me.user_id=$1)
            AND NOT EXISTS(SELECT 1 FROM user_blocks b WHERE (b.blocker_id=$1 AND b.blocked_id=c.id) OR (b.blocker_id=c.id AND b.blocked_id=$1))
        ORDER BY lower(c.username)",
        profiles::chip_sql("c"),
        crate::playback::live_sql("c.id")
    )))
    .bind(&user.id)
    .fetch_all(&app.db)
    .await?;
    let mut members = json!(rows);
    profiles::hydrate(&app, &mut members);
    Ok(Json(json!({ "members": members })))
}
pub async fn followed_members(
    db: &mut PgConnection,
    user: &str,
) -> Res<Vec<(String, DateTime<Utc>, Value)>> {
    Ok(sqlx::query_as("SELECT m.user_id,max(f.created_at),jsonb_agg(jsonb_build_object('slug',g.slug,'name',g.name)) FROM guild_follows f JOIN guilds g ON g.id=f.guild_id AND g.status='ACTIVE' JOIN guild_members m ON m.guild_id=g.id WHERE f.user_id=$1 AND m.user_id<>$1 GROUP BY m.user_id")
        .bind(user).fetch_all(db).await?)
}
/// `notify_allowed` as a condition on a `notifications n` row, for queries over many rows: true when
/// it has no guild. Keep the two in step.
pub const NOTIFY_ALLOWED: &str = "(n.guild_id IS NULL OR (EXISTS(SELECT 1 FROM guilds g WHERE g.id=n.guild_id AND g.status='ACTIVE') AND NOT EXISTS(SELECT 1 FROM guild_mutes m WHERE m.guild_id=n.guild_id AND m.user_id=n.user_id)))";
pub async fn notify_allowed(db: &mut PgConnection, guild: &str, user: &str) -> Res<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM guilds WHERE id=$1 AND status='ACTIVE') AND NOT EXISTS(SELECT 1 FROM guild_mutes WHERE guild_id=$1 AND user_id=$2)")
        .bind(guild).bind(user).fetch_one(db).await?)
}
pub async fn id_by_slug(db: &mut PgConnection, slug: &str) -> Res<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT id FROM guilds WHERE lower(slug)=lower($1)")
            .bind(slug)
            .fetch_optional(db)
            .await?,
    )
}
pub fn badge_sql(user: &'static str) -> String {
    format!(
        "(SELECT jsonb_build_object('slug',g.slug,'name',g.name,'tag',g.tag,'guild_image',CASE WHEN g.emblem_visible THEN g.avatar_key END) FROM guild_badges b JOIN guilds g ON g.id=b.guild_id AND g.status='ACTIVE' WHERE b.user_id={user} AND EXISTS(SELECT 1 FROM guild_members m WHERE m.guild_id=b.guild_id AND m.user_id=b.user_id))"
    )
}
/// The guild a streamer chose to show beside their name, for their channel header (null when they
/// hide it): the same choice and shape as their chat badge.
pub async fn shown(app: &App, db: &mut PgConnection, user: &str) -> Res<Value> {
    // `badge_sql` is fixed SQL around the $1 placeholder; the user is bound.
    let Some(mut guild) = sqlx::query_scalar::<_, Option<Value>>(sqlx::AssertSqlSafe(format!(
        "SELECT {}",
        badge_sql("$1")
    )))
    .bind(user)
    .fetch_one(&mut *db)
    .await?
    else {
        return Ok(Value::Null);
    };
    let key = guild
        .as_object_mut()
        .and_then(|g| g.remove("guild_image"))
        .and_then(|k| k.as_str().map(str::to_owned));
    guild["image"] = match key {
        Some(k) if !media::removal::held(db, &k).await? => {
            json!(profiles::media_url(app, &format!("{k}/28.webp")))
        }
        _ => Value::Null,
    };
    Ok(guild)
}
pub async fn hydrate_badges(app: &App, items: &mut [Value]) -> Res<()> {
    let roots: Vec<String> = items
        .iter()
        .filter_map(|m| {
            m["author"]["guild"]["guild_image"]
                .as_str()
                .map(str::to_owned)
        })
        .collect();
    // Most chatters have no emblem: skip the pool checkout then; the loop still runs to rename keys.
    let held = if roots.is_empty() {
        Default::default()
    } else {
        media::removal::held_roots(&mut *app.db.acquire().await?, &roots).await?
    };
    for item in items {
        if let Some(g) = item
            .get_mut("author")
            .and_then(|a| a.get_mut("guild"))
            .and_then(Value::as_object_mut)
        {
            let key = g.remove("guild_image");
            let image = key
                .as_ref()
                .and_then(Value::as_str)
                .filter(|k| !held.contains(*k))
                .map(|k| profiles::media_url(app, &format!("{k}/28.webp")));
            g.insert("image".into(), json!(image));
        }
    }
    Ok(())
}
