//! Co-stream lifecycle and shared-chat authorization. Media remains per broadcaster.
use crate::{
    App, auth, moderation,
    profiles::{self, Fail, Res},
    streams,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    routing::{delete, get, post},
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection};

#[derive(FromRow)]
struct Squad {
    id: String,
    host_id: Option<String>,
    mode: String,
    ended_at: Option<DateTime<Utc>>,
}
/// Membership changes (create, invite, answer, leave, repair) serialize on one site-wide lock: they
/// check rules across co-streams ("not already in one"), and they're rare. Readers never take it.
async fn lock(db: &mut PgConnection) -> Res<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('squad-membership',0))")
        .execute(db)
        .await?;
    Ok(())
}
/// One co-stream's roster lock: a change to its members holds it exclusively (after `lock`), and a
/// shared-chat send or moderation action holds it shared, so the roster it checked can't change
/// before it commits, without sends in different co-streams (or the same one) waiting on each other.
async fn hold(db: &mut PgConnection, id: &str) -> Res<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('squad:'||$1,0))")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}
/// The members readers see, host first: accounts still in good standing whose broadcast is still
/// up. The worker and membership changes repair the stored roster; reads never wait for them, and a
/// stream that ended drops out at once.
async fn live_members(db: &mut PgConnection, s: &Squad) -> Res<Vec<String>> {
    let mut members: Vec<String> = sqlx::query_scalar("SELECT m.user_id FROM squad_members m JOIN channel_users c ON c.id=m.user_id AND c.eligible
        JOIN broadcasts b ON b.id=m.broadcast_id AND b.owner_id=m.user_id AND b.state IN ('LIVE','RECONNECTING')
        WHERE m.squad_id=$1 ORDER BY m.joined_at,m.user_id")
        .bind(&s.id)
        .fetch_all(db)
        .await?;
    members.sort_by_key(|m| s.host_id.as_deref() != Some(m));
    Ok(members)
}
/// A co-stream as readers see it, without any lock: over once the host's stream is gone, even before
/// the worker records it.
async fn snapshot(db: &mut PgConnection, id: &str) -> Res<(Squad, Vec<String>, bool)> {
    let s = load(db, id).await?;
    let members = live_members(db, &s).await?;
    let ended = s.ended_at.is_some() || !s.host_id.as_ref().is_some_and(|h| members.contains(h));
    Ok((s, members, ended))
}
async fn load(db: &mut PgConnection, id: &str) -> Res<Squad> {
    sqlx::query_as("SELECT id,host_id,mode,ended_at FROM squads WHERE id=$1")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or_else(Fail::missing)
}
async fn roster(db: &mut PgConnection, id: &str) -> Res<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT user_id FROM squad_members WHERE squad_id=$1 ORDER BY joined_at,user_id",
    )
    .bind(id)
    .fetch_all(db)
    .await?)
}
async fn invited(db: &mut PgConnection, id: &str, user: &str) -> Res<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM squad_invites WHERE squad_id=$1 AND user_id=$2 AND expires_at>now())")
        .bind(id)
        .bind(user)
        .fetch_one(db)
        .await?)
}
async fn available(db: &mut PgConnection, user: &str) -> Res<String> {
    let u = profiles::channel_user_by_id(db, user)
        .await?
        .ok_or_else(Fail::missing)?;
    if !u.eligible || !u.email_verified {
        return Err(Fail::denied(
            "A verified account in good standing is required.",
        ));
    }
    streams::live_broadcast(db, user)
        .await?
        .ok_or_else(|| Fail::conflict("Start your stream before joining a co-stream."))
}
async fn pair_allowed(db: &mut PgConnection, a: &str, b: &str) -> Res<bool> {
    Ok(!profiles::blocked_between(&mut *db, a, b).await?
        && !moderation::banned_in(&mut *db, a, b).await?
        && !moderation::banned_in(&mut *db, b, a).await?)
}
/// Live events: each member's `costream` topic gets the current roster (empty for those who left).
async fn announce(db: &mut PgConnection, id: &str, gone: &[&str]) -> Res<()> {
    let members: Vec<(String, String)> = sqlx::query_as("SELECT m.user_id,u.username FROM squad_members m JOIN users u ON u.id=m.user_id WHERE m.squad_id=$1 ORDER BY m.joined_at,m.user_id")
        .bind(id).fetch_all(&mut *db).await?;
    let names: Vec<&str> = members.iter().map(|m| m.1.as_str()).collect();
    for (member, _) in &members {
        crate::events::emit(&mut *db, member, "costream", json!({"members": names})).await?;
    }
    for member in gone {
        crate::events::emit(&mut *db, member, "costream", json!({"members": []})).await?;
    }
    Ok(())
}
async fn end(db: &mut PgConnection, id: &str) -> Res<()> {
    let members: Vec<String> =
        sqlx::query_scalar("SELECT user_id FROM squad_members WHERE squad_id=$1")
            .bind(id)
            .fetch_all(&mut *db)
            .await?;
    sqlx::query("DELETE FROM squad_members WHERE squad_id=$1")
        .bind(id)
        .execute(&mut *db)
        .await?;
    let gone: Vec<&str> = members.iter().map(String::as_str).collect();
    announce(db, id, &gone).await?;
    sqlx::query("UPDATE squads SET ended_at=coalesce(ended_at,now()) WHERE id=$1")
        .bind(id)
        .execute(&mut *db)
        .await?;
    sqlx::query("DELETE FROM squad_invites WHERE squad_id=$1")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}
/// Repairs live membership on every read/mutation as well as in the worker.
async fn reconcile(db: &mut PgConnection, s: &Squad) -> Res<()> {
    if s.ended_at.is_some() {
        return Ok(());
    }
    hold(db, &s.id).await?;
    let rows:Vec<(String,String)>=sqlx::query_as("SELECT user_id,broadcast_id FROM squad_members WHERE squad_id=$1 ORDER BY joined_at,user_id").bind(&s.id).fetch_all(&mut *db).await?;
    let mut present = Vec::<String>::new();
    // The host is checked first; a reconnect retains the same broadcast identity.
    let mut rows = rows;
    rows.sort_by_key(|r| s.host_id.as_deref() != Some(&r.0));
    for (user, broadcast) in rows {
        let good = profiles::channel_user_by_id(db, &user)
            .await?
            .is_some_and(|u| u.eligible)
            && streams::broadcast_active(db, &user, &broadcast).await?;
        if !good && s.host_id.as_deref() == Some(&user) {
            return end(db, &s.id).await;
        }
        let mut compatible = good;
        for other in &present {
            if !pair_allowed(db, other, &user).await? {
                compatible = false;
                break;
            }
        }
        if compatible {
            present.push(user);
        } else {
            sqlx::query("DELETE FROM squad_members WHERE squad_id=$1 AND user_id=$2")
                .bind(&s.id)
                .bind(user)
                .execute(&mut *db)
                .await?;
        }
    }
    if !s.host_id.as_ref().is_some_and(|h| present.contains(h)) {
        end(db, &s.id).await?;
    }
    Ok(())
}
/// Repairs only the co-streams these people are in (and `squad`, if given), so a membership left
/// over from a stream that ended never blocks a create, invite or answer. Repairing every
/// co-stream is the worker's job (`tick`).
async fn settle(app: &App, users: &[&str], squad: Option<&str>) -> Res<()> {
    let users: Vec<String> = users.iter().map(|u| u.to_string()).collect();
    let mut tx = app.db.begin().await?;
    // Nothing to repair for people in no co-stream, so they don't take the site-wide lock.
    if squad.is_none()
        && !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM squad_members WHERE user_id=ANY($1))",
        )
        .bind(&users)
        .fetch_one(&mut *tx)
        .await?
    {
        return Ok(());
    }
    lock(&mut tx).await?;
    let rows: Vec<Squad> = sqlx::query_as("SELECT id,host_id,mode,ended_at FROM squads WHERE ended_at IS NULL AND (id=$2 OR id IN (SELECT squad_id FROM squad_members WHERE user_id=ANY($1)))")
        .bind(&users)
        .bind(squad)
        .fetch_all(&mut *tx)
        .await?;
    for s in rows {
        reconcile(&mut tx, &s).await?;
    }
    sqlx::query("DELETE FROM squad_invites WHERE expires_at<=now()")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
pub async fn tick(app: &App) -> Res<()> {
    let mut tx = app.db.begin().await?;
    lock(&mut tx).await?;
    let rows: Vec<Squad> =
        sqlx::query_as("SELECT id,host_id,mode,ended_at FROM squads WHERE ended_at IS NULL")
            .fetch_all(&mut *tx)
            .await?;
    for s in rows {
        reconcile(&mut tx, &s).await?;
    }
    sqlx::query("DELETE FROM squad_invites WHERE expires_at<=now()")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
#[derive(Deserialize)]
struct Create {
    mode: String,
}
async fn create(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Create>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    if !["SEPARATE", "MERGED"].contains(&input.mode.as_str()) {
        return Err(Fail::bad("Choose separate or merged chat."));
    }
    profiles::rate(&app, format!("squad-create:{}", user.id), 10, 3600).await?;
    settle(&app, &[&user.id], None).await?;
    let mut tx = app.db.begin().await?;
    lock(&mut tx).await?;
    let broadcast = available(&mut tx, &user.id).await?;
    if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM squad_members WHERE user_id=$1)")
        .bind(&user.id)
        .fetch_one(&mut *tx)
        .await?
    {
        return Err(Fail::conflict("Leave your current co-stream first."));
    }
    let id = profiles::new_id();
    sqlx::query("INSERT INTO squads(id,host_id,mode) VALUES($1,$2,$3)")
        .bind(&id)
        .bind(&user.id)
        .bind(input.mode)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO squad_members(squad_id,user_id,broadcast_id) VALUES($1,$2,$3)")
        .bind(&id)
        .bind(&user.id)
        .bind(broadcast)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id})))
}
#[derive(Deserialize)]
struct Invite {
    username: String,
}
async fn invite(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    Json(input): Json<Invite>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::rate(&app, format!("squad-invite:{}", user.id), 20, 3600).await?;
    let named = profiles::eligible_by_name(
        &mut *app.db.acquire().await?,
        input.username.trim().trim_start_matches('@'),
    )
    .await?
    .map(|u| u.id);
    let mut people = vec![user.id.as_str()];
    people.extend(named.as_deref());
    settle(&app, &people, Some(&id)).await?;
    let mut tx = app.db.begin().await?;
    lock(&mut tx).await?;
    hold(&mut tx, &id).await?;
    let s = load(&mut tx, &id).await?;
    if s.ended_at.is_some() || s.host_id.as_deref() != Some(&user.id) {
        return Err(Fail::denied("Only the live host can invite streamers."));
    }
    available(&mut tx, &user.id).await?;
    let target = profiles::eligible_by_name(&mut tx, input.username.trim().trim_start_matches('@'))
        .await?
        .ok_or_else(Fail::channel_missing)?;
    let target_broadcast = available(&mut tx, &target.id).await?;
    let busy: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM squad_members WHERE user_id=$1)")
            .bind(&target.id)
            .fetch_one(&mut *tx)
            .await?;
    if busy {
        return Err(Fail::conflict("That streamer is already in a co-stream."));
    }
    let members = roster(&mut tx, &id).await?;
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM squad_invites WHERE squad_id=$1 AND expires_at>now()",
    )
    .bind(&id)
    .fetch_one(&mut *tx)
    .await?;
    if members.len() as i64 + pending >= 4 {
        return Err(Fail::conflict(
            "A co-stream has up to four streams, including pending invitations.",
        ));
    }
    for member in members {
        if !pair_allowed(&mut tx, &member, &target.id).await? {
            return Err(Fail::denied(
                "A block or channel ban prevents this invitation.",
            ));
        }
    }
    // The Plays channel has nobody to accept for it: it joins at once, from its one host only.
    if crate::plays::accepts_costream(&mut tx, &target.id, &user.id).await? {
        sqlx::query("INSERT INTO squad_members(squad_id,user_id,broadcast_id) VALUES($1,$2,$3)")
            .bind(&id)
            .bind(&target.id)
            .bind(target_broadcast)
            .execute(&mut *tx)
            .await?;
        announce(&mut tx, &id, &[]).await?;
        tx.commit().await?;
        app.chat.squad_changed(&id);
        return Ok(Json(json!({"invited":true,"accepted":true})));
    }
    let invite = profiles::new_id();
    let added=sqlx::query("INSERT INTO squad_invites(id,squad_id,user_id) VALUES($1,$2,$3) ON CONFLICT(squad_id,user_id) DO NOTHING").bind(&invite).bind(&id).bind(&target.id).execute(&mut *tx).await?.rows_affected();
    if added == 0 {
        return Err(Fail::conflict("An invitation is already pending."));
    }
    crate::alerts::community(&mut tx,&target.id,Some(&user.id),"squad_invite",&invite,None,&json!({"title":"Co-stream invitation","body":format!("{} invited you to a co-stream.",user.username),"url":format!("/squads/{id}")})).await?;
    tx.commit().await?;
    Ok(Json(json!({"invited":true})))
}
#[derive(Deserialize)]
struct Answer {
    accept: bool,
}
async fn answer(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    Json(input): Json<Answer>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    // Checked before the site-wide lock, as in `leave`, and again under it.
    let mut db = app.db.acquire().await?;
    load(&mut db, &id).await?;
    if !invited(&mut db, &id, &user.id).await? {
        return Err(Fail::conflict("This invitation has expired."));
    }
    drop(db);
    settle(&app, &[&user.id], Some(&id)).await?;
    let mut tx = app.db.begin().await?;
    lock(&mut tx).await?;
    hold(&mut tx, &id).await?;
    let s = load(&mut tx, &id).await?;
    if !invited(&mut tx, &id, &user.id).await? || s.ended_at.is_some() {
        return Err(Fail::conflict("This invitation has expired."));
    }
    if input.accept {
        let broadcast = available(&mut tx, &user.id).await?;
        let members = roster(&mut tx, &id).await?;
        if members.len() >= 4
            || sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM squad_members WHERE user_id=$1)",
            )
            .bind(&user.id)
            .fetch_one(&mut *tx)
            .await?
        {
            return Err(Fail::conflict(
                "The co-stream is full or you already joined one.",
            ));
        }
        for member in members {
            if !pair_allowed(&mut tx, &member, &user.id).await? {
                return Err(Fail::denied("A block or channel ban prevents joining."));
            }
        }
        sqlx::query("INSERT INTO squad_members(squad_id,user_id,broadcast_id) VALUES($1,$2,$3)")
            .bind(&id)
            .bind(&user.id)
            .bind(broadcast)
            .execute(&mut *tx)
            .await?;
        announce(&mut tx, &id, &[]).await?;
    }
    sqlx::query("DELETE FROM squad_invites WHERE squad_id=$1 AND user_id=$2")
        .bind(&id)
        .bind(&user.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    app.chat.squad_changed(&id);
    Ok(Json(json!({"accepted":input.accept})))
}
async fn leave(State(app): State<App>, jar: CookieJar, Path(id): Path<String>) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    // Checked before the site-wide lock: someone who isn't in it has nothing to leave, and must not
    // hold up others or announce a change.
    load(&mut tx, &id).await?;
    if !roster(&mut tx, &id).await?.contains(&user.id) {
        return Ok(Json(json!({"left":true})));
    }
    lock(&mut tx).await?;
    hold(&mut tx, &id).await?;
    let s = load(&mut tx, &id).await?;
    if s.host_id.as_deref() == Some(&user.id) {
        end(&mut tx, &id).await?;
    } else {
        let left = sqlx::query("DELETE FROM squad_members WHERE squad_id=$1 AND user_id=$2")
            .bind(&id)
            .bind(&user.id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if left > 0 {
            announce(&mut tx, &id, &[&user.id]).await?;
        }
    }
    tx.commit().await?;
    app.chat.squad_changed(&id);
    Ok(Json(json!({"left":true})))
}
async fn cancel(
    State(app): State<App>,
    jar: CookieJar,
    Path((id, username)): Path<(String, String)>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    // A co-stream's host never changes, so this needs no lock.
    let s = load(&mut tx, &id).await?;
    if s.host_id.as_deref() != Some(&user.id) {
        return Err(Fail::denied("Only the host can cancel invitations."));
    }
    lock(&mut tx).await?;
    if let Some(target) = profiles::account_by_name(&mut tx, &username).await? {
        sqlx::query("DELETE FROM squad_invites WHERE squad_id=$1 AND user_id=$2")
            .bind(id)
            .bind(target.id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"cancelled":true})))
}
async fn page(State(app): State<App>, jar: CookieJar, Path(id): Path<String>) -> Res<Json<Value>> {
    let viewer = profiles::viewer(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    // Every viewer polls this; it reads without the membership lock (see `snapshot`).
    let (s, ids, ended) = snapshot(&mut db, &id).await?;
    let ids = if ended { Vec::new() } else { ids };
    let users = profiles::public_channels(&mut db, &ids).await?;
    let mut members = Vec::new();
    for u in users {
        if let Some(v) = &viewer
            && (profiles::blocked_between(&mut db, &v.id, &u.id).await?
                || moderation::banned_in(&mut db, &u.id, &v.id).await?)
        {
            continue;
        }
        let mut member = profiles::chip(&app, &u);
        member["host"] = json!(s.host_id.as_deref() == Some(&u.id));
        members.push(member);
    }
    members.sort_by_key(|m| !m["host"].as_bool().unwrap_or(false));
    let (joined, host, invited, pending) = if let Some(v) = &viewer {
        let host = s.host_id.as_deref() == Some(&v.id);
        let invited = invited(&mut db, &id, &v.id).await?;
        let pending: Vec<Value> = if host {
            sqlx::query_scalar("SELECT jsonb_build_object('username',c.username,'expires_at',i.expires_at) FROM squad_invites i JOIN channel_users c ON c.id=i.user_id WHERE i.squad_id=$1 AND i.expires_at>now() ORDER BY i.created_at").bind(&id).fetch_all(&mut *db).await?
        } else {
            vec![]
        };
        (ids.contains(&v.id), host, invited, pending)
    } else {
        (false, false, false, vec![])
    };
    Ok(Json(
        json!({"id":id,"mode":s.mode,"ended":ended,"members":members,"joined":joined,"host":host,"invited":invited,"pending":pending}),
    ))
}
/// GET /api/channels/{username}/squad: the live co-stream (two or more visible streams) this
/// channel is in, so its watch page can offer the shared view. `{"squad":null}` otherwise.
async fn for_channel(
    State(app): State<App>,
    jar: CookieJar,
    Path(username): Path<String>,
) -> Res<Json<Value>> {
    let mut db = app.db.acquire().await?;
    let Some(user) = profiles::eligible_by_name(&mut db, &username).await? else {
        return Ok(Json(json!({"squad":null})));
    };
    let id: Option<String> =
        sqlx::query_scalar("SELECT squad_id FROM squad_members WHERE user_id=$1")
            .bind(&user.id)
            .fetch_optional(&mut *db)
            .await?;
    drop(db);
    let Some(id) = id else {
        return Ok(Json(json!({"squad":null})));
    };
    let Json(squad) = page(State(app), jar, Path(id)).await?;
    let members = squad["members"]
        .as_array()
        .map_or(&[][..], |m| m.as_slice());
    let shown = squad["ended"] == false
        && members.len() > 1
        && members.iter().any(|m| m["username"] == user.username);
    Ok(Json(
        json!({"squad": if shown { squad } else { Value::Null }}),
    ))
}
async fn mine(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    settle(&app, &[&user.id], None).await?;
    let current: Option<String> =
        sqlx::query_scalar("SELECT squad_id FROM squad_members WHERE user_id=$1")
            .bind(&user.id)
            .fetch_optional(&app.db)
            .await?;
    let invites:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',s.id,'host',c.username,'mode',s.mode,'expires_at',i.expires_at) FROM squad_invites i JOIN squads s ON s.id=i.squad_id JOIN channel_users c ON c.id=s.host_id WHERE i.user_id=$1 AND i.expires_at>now() AND s.ended_at IS NULL ORDER BY i.created_at").bind(&user.id).fetch_all(&app.db).await?;
    let live = streams::live_broadcast(&mut *app.db.acquire().await?, &user.id)
        .await?
        .is_some();
    Ok(Json(
        json!({"current":current,"invites":invites,"live":live}),
    ))
}

/// A live co-stream: its id, mode and members (host first) with their broadcasts.
pub struct Active {
    pub id: String,
    pub mode: String,
    pub members: Vec<(String, String)>,
}
/// Every live co-stream (MAGNet, docs/MAGNET.md "Co-streams on MAGNet"). Membership is repaired
/// by the worker tick; callers still check each member's own eligibility.
pub async fn active(db: &mut PgConnection) -> Res<Vec<Active>> {
    let rows: Vec<(String, String, String, String)> = sqlx::query_as("SELECT s.id,s.mode,m.user_id,m.broadcast_id FROM squads s JOIN squad_members m ON m.squad_id=s.id WHERE s.ended_at IS NULL ORDER BY s.id,m.user_id IS DISTINCT FROM s.host_id,m.joined_at,m.user_id")
        .fetch_all(db)
        .await?;
    let mut out: Vec<Active> = Vec::new();
    for (id, mode, user, broadcast) in rows {
        match out.last_mut() {
            Some(a) if a.id == id => a.members.push((user, broadcast)),
            _ => out.push(Active {
                id,
                mode,
                members: vec![(user, broadcast)],
            }),
        }
    }
    Ok(out)
}
/// The live co-stream a channel is in, if any.
pub async fn active_of(db: &mut PgConnection, user: &str) -> Res<Option<Active>> {
    Ok(active(db)
        .await?
        .into_iter()
        .find(|a| a.members.iter().any(|m| m.0 == user)))
}

/// Inside a shared-chat send or moderation action: holds the co-stream's roster (shared) and checks
/// it is still the one `chat_context` authorized, so it can't change before the action commits.
pub async fn lock_chat(db: &mut PgConnection, id: &str, expected: &[String]) -> Res<()> {
    sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtextextended('squad:'||$1,0))")
        .bind(id)
        .execute(&mut *db)
        .await?;
    let (s, members, ended) = snapshot(db, id).await?;
    if ended
        || s.mode != "MERGED"
        || members.len() != expected.len()
        || !members.iter().all(|m| expected.contains(m))
    {
        return Err(Fail::conflict("The co-stream changed. Please try again."));
    }
    Ok(())
}
/// A shared chat's members as readers see them, host first, without any lock (see `snapshot`);
/// None once it ended or isn't merged. Open chat sockets share one read a second (`Hub::squad`).
pub async fn open_members(db: &mut PgConnection, id: &str) -> Res<Option<Vec<String>>> {
    let (s, members, ended) = snapshot(db, id).await?;
    Ok((!ended && s.mode == "MERGED").then_some(members))
}
/// Why a viewer can't read a shared chat with these members, if they can't: a restriction in it,
/// or a channel ban or personal block, which apply across all members at once. One query.
pub async fn barred<'e>(
    db: impl sqlx::PgExecutor<'e>,
    id: &str,
    viewer: &str,
    members: &[String],
) -> Res<Option<&'static str>> {
    let barred: i32 = sqlx::query_scalar("SELECT CASE
            WHEN EXISTS(SELECT 1 FROM squad_restrictions WHERE squad_id=$1 AND user_id=$2 AND (kind='ban' OR until>now())) THEN 1
            WHEN EXISTS(SELECT 1 FROM channel_restrictions WHERE channel_id=ANY($3) AND user_id=$2 AND kind='ban')
              OR EXISTS(SELECT 1 FROM user_blocks WHERE (blocker_id=ANY($3) AND blocked_id=$2) OR (blocked_id=ANY($3) AND blocker_id=$2)) THEN 2
            ELSE 0 END")
        .bind(id)
        .bind(viewer)
        .bind(members)
        .fetch_one(db)
        .await?;
    Ok(match barred {
        1 => Some("You're restricted from this shared chat."),
        2 => Some("A member's channel ban or block prevents shared chat access."),
        _ => None,
    })
}
/// Who may read and post in a shared chat, host first. Chat calls this on every read and send
/// (open sockets use `open_members` and `barred` on their own schedule), so it takes no lock (see
/// `snapshot`): three queries, however many members.
pub async fn chat_context(app: &App, id: &str, viewer: Option<&str>) -> Res<Vec<String>> {
    let mut db = app.db.acquire().await?;
    let members = open_members(&mut db, id)
        .await?
        .ok_or_else(|| Fail::conflict("This shared chat has ended or is unavailable."))?;
    if let Some(v) = viewer
        && let Some(why) = barred(&mut *db, id, v, &members).await?
    {
        return Err(Fail::denied(why));
    }
    Ok(members)
}
pub async fn chat_role(
    app: &App,
    members: &[String],
    user: &auth::User,
) -> Res<Option<moderation::Role>> {
    if profiles::channel_user_by_id(&mut *app.db.acquire().await?, &user.id)
        .await?
        .is_none_or(|u| !u.eligible || !u.email_verified)
    {
        return Ok(None);
    }
    if members.contains(&user.id) {
        return Ok(Some(moderation::Role::Owner));
    }
    for member in members {
        if let Some(role) = moderation::role_of(app, member, user).await? {
            return Ok(Some(role));
        }
    }
    Ok(None)
}
/// A current shared-chat moderator, the members and their role in the shared chat.
async fn chat_actor(
    app: &App,
    jar: &CookieJar,
    id: &str,
) -> Res<(auth::User, Vec<String>, moderation::Role)> {
    let user = profiles::signed_in(app, jar).await?;
    let members = chat_context(app, id, Some(&user.id)).await?;
    let role = chat_role(app, &members, &user)
        .await?
        .ok_or_else(|| Fail::denied("You can't moderate this shared chat."))?;
    Ok((user, members, role))
}
async fn chat_moderation(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let (user, members, role) = chat_actor(&app, &jar, &id).await?;
    // `moderates`: the member channels whose linked-platform lines this person may hide or mute
    // here (those endpoints check again). `bans`: the channels a ban here also bans from.
    let (theirs, bans) = moderated(&app, &members, &user).await?;
    let db = &app.db;
    let names = |ids: Vec<String>| {
        sqlx::query_scalar::<_, String>("SELECT username FROM users WHERE id=ANY($1)")
            .bind(ids)
            .fetch_all(db)
    };
    let moderates = names(theirs).await?;
    let bans = names(bans).await?;
    let mut restrictions:Vec<Value>=sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT jsonb_build_object('user',{},'kind',r.kind,'until',r.until) FROM squad_restrictions r JOIN channel_users c ON c.id=r.user_id WHERE r.squad_id=$1 AND (r.kind='ban' OR r.until>now())",profiles::chip_sql("c")))).bind(&id).fetch_all(&app.db).await?;
    for r in &mut restrictions {
        profiles::hydrate(&app, r);
    }
    Ok(Json(
        json!({"role":role.name(),"restrictions":restrictions,"moderates":moderates,"bans":bans}),
    ))
}
/// The member channels this person owns or moderates (staff: all), and those of them a
/// shared-chat ban also bans from (staff: only the host's, which comes first).
async fn moderated(
    app: &App,
    members: &[String],
    user: &auth::User,
) -> Res<(Vec<String>, Vec<String>)> {
    let (mut theirs, mut bans) = (Vec::new(), Vec::new());
    for (i, member) in members.iter().enumerate() {
        if let Some(role) = moderation::role_of(app, member, user).await? {
            theirs.push(member.clone());
            if role != moderation::Role::Staff || i == 0 {
                bans.push(member.clone());
            }
        }
    }
    Ok((theirs, bans))
}
#[derive(Deserialize)]
struct Restrict {
    username: String,
    kind: String,
    seconds: Option<i64>,
    #[serde(default)]
    reason: String,
}
/// A shared-chat timeout or ban works like a channel one: it acts now and, given without a
/// reason, waits for review. It is logged with evidence in every member's channel (Studio → Chat,
/// where undoing it lifts it here), and the person's lines from the last 10 minutes leave the
/// shared chat. A ban is also a channel ban, outliving the co-stream, in each member channel the
/// actor moderates (`moderated`) that hasn't banned them already; its log row there carries
/// `channel_ban`, so lifting the shared ban lifts exactly those.
async fn restrict(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    Json(input): Json<Restrict>,
) -> Res<Json<Value>> {
    let (user, members, role) = chat_actor(&app, &jar, &id).await?;
    let bans = if input.kind == "ban" {
        moderated(&app, &members, &user).await?.1
    } else {
        Vec::new()
    };
    let review = input.reason.trim().is_empty();
    let reason = moderation::optional_reason(&input.reason, moderation::NO_REASON_YET)?;
    let until = match (input.kind.as_str(), input.seconds) {
        ("ban", None) => None,
        ("timeout", Some(s)) if (60..=1_209_600).contains(&s) => {
            Some(Utc::now() + Duration::seconds(s))
        }
        _ => {
            return Err(Fail::bad(
                "Choose a ban or timeout of one minute to 14 days.",
            ));
        }
    };
    let mut tx = app.db.begin().await?;
    let target = profiles::account_by_name(&mut tx, &input.username)
        .await?
        .ok_or_else(Fail::missing)?;
    lock_chat(&mut tx, &id, &members).await?;
    // Every channel's protected roles remain protected in the shared room.
    for channel in &members {
        if moderation::protected_in(&mut tx, channel, &user.id, &target.id).await? {
            return Err(Fail::denied("You can't restrict this person here."));
        }
    }
    // The stored end (as Postgres rounds it), so undoing on review lifts only this restriction.
    let until: Option<DateTime<Utc>> = sqlx::query_scalar("INSERT INTO squad_restrictions(squad_id,user_id,kind,until) VALUES($1,$2,$3,$4) ON CONFLICT(squad_id,user_id,kind) DO UPDATE SET until=$4 RETURNING until").bind(&id).bind(&target.id).bind(&input.kind).bind(until).fetch_one(&mut *tx).await?;
    let mut channel_bans = Vec::new();
    for channel in &bans {
        // Starts with its log row (one `now()`), which is how a lift tells it from a later one.
        let added = sqlx::query("INSERT INTO channel_restrictions(channel_id,user_id,kind) VALUES($1,$2,'ban') ON CONFLICT DO NOTHING")
            .bind(channel).bind(&target.id).execute(&mut *tx).await?.rows_affected() == 1;
        if added {
            channel_bans.push(channel);
        }
    }
    for channel in &members {
        moderation::log_restriction(
            &mut tx,
            channel,
            &user.id,
            role,
            &input.kind,
            &target.id,
            json!({"squad": id, "seconds": input.seconds, "until": until, "channel_ban": channel_bans.contains(&channel)}),
            &reason,
            review,
        )
        .await?;
    }
    // After the evidence, which still shows them.
    let mut cleared: moderation::Cleared = sqlx::query_as("UPDATE chat_messages SET deleted_at=now() WHERE squad_id=$1 AND author_id=$2 AND deleted_at IS NULL AND created_at>now()-interval '10 minutes' RETURNING squad_id,origin,id")
        .bind(&id).bind(&target.id).fetch_all(&mut *tx).await?;
    for channel in &channel_bans {
        cleared.extend(moderation::clear_recent(&mut tx, channel, &target.id).await?);
    }
    crate::safety::audit(
        &mut tx,
        Some(&user.id),
        &input.kind,
        "squad",
        &id,
        &[],
        &reason,
        json!({"target":target.id,"until":until}),
        false,
    )
    .await?;
    tx.commit().await?;
    app.chat.access_changed();
    moderation::publish_cleared(&app, cleared);
    Ok(Json(json!({"saved":true,"review":review})))
}
#[derive(Deserialize)]
struct Reason {
    #[serde(default)]
    reason: String,
}
async fn lift(
    State(app): State<App>,
    jar: CookieJar,
    Path((id, name, kind)): Path<(String, String, String)>,
    Json(input): Json<Reason>,
) -> Res<Json<Value>> {
    let (user, members, role) = chat_actor(&app, &jar, &id).await?;
    let reason = moderation::optional_reason(&input.reason, "Lifted")?;
    if !matches!(kind.as_str(), "ban" | "timeout") {
        return Err(Fail::bad("Choose a ban or timeout."));
    }
    let mut tx = app.db.begin().await?;
    lock_chat(&mut tx, &id, &members).await?;
    let target = profiles::account_by_name(&mut tx, &name)
        .await?
        .ok_or_else(Fail::missing)?;
    let lifted =
        sqlx::query("DELETE FROM squad_restrictions WHERE squad_id=$1 AND user_id=$2 AND kind=$3")
            .bind(&id)
            .bind(&target.id)
            .bind(&kind)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            == 1;
    // The channel bans this ban gave go with it, also in channels that have left the co-stream
    // since (their lift is logged there too).
    let channel_bans = if lifted && kind == "ban" {
        moderation::lift_squad_channel_bans(&mut tx, &id, &target.id, None, None).await?
    } else {
        Vec::new()
    };
    if lifted {
        let gone = channel_bans.iter().filter(|c| !members.contains(c));
        for channel in members.iter().chain(gone) {
            moderation::log(
                &mut tx,
                channel,
                &user.id,
                role,
                &format!("lift_{kind}"),
                Some(&target.id),
                None,
                json!({"squad": id, "channel_ban": channel_bans.contains(channel)}),
                &reason,
            )
            .await?;
        }
    }
    // ponytail: no index on detail->>'squad'; lifts are rare and manual, index it if the log grows huge.
    sqlx::query("UPDATE channel_moderation_log SET needs_review=false WHERE detail->>'squad'=$1 AND target_id=$2 AND action=$3 AND needs_review")
        .bind(&id).bind(&target.id).bind(&kind).execute(&mut *tx).await?;
    crate::safety::audit(
        &mut tx,
        Some(&user.id),
        "lift",
        "squad",
        &id,
        &[],
        &reason,
        json!({"target":target.id,"kind":kind}),
        false,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"saved":true})))
}
async fn delete_message(
    State(app): State<App>,
    jar: CookieJar,
    Path((id, message)): Path<(String, String)>,
    Json(input): Json<Reason>,
) -> Res<Json<Value>> {
    let (user, members, role) = chat_actor(&app, &jar, &id).await?;
    crate::chat::remove_shared(&app, &id, &message, &user, role, &members, &input.reason).await?;
    Ok(Json(json!({"deleted":true})))
}
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/me/squads", get(mine).post(create))
        .route("/api/squads/{id}", get(page))
        .route("/api/channels/{username}/squad", get(for_channel))
        .route("/api/squads/{id}/invites", post(invite))
        .route("/api/squads/{id}/invites/{username}", delete(cancel))
        .route("/api/squads/{id}/answer", post(answer))
        .route("/api/squads/{id}/leave", post(leave))
        .route(
            "/api/squads/{id}/chat",
            get(crate::chat::squad_read).post(crate::chat::squad_post),
        )
        .route("/api/squads/{id}/chat/moderation", get(chat_moderation))
        .route(
            "/api/squads/{id}/chat/messages/{message}",
            delete(delete_message),
        )
        .route("/api/squads/{id}/chat/restrictions", post(restrict))
        .route(
            "/api/squads/{id}/chat/restrictions/{username}/{kind}",
            delete(lift),
        )
}
