//! Live events (docs/DEVELOPER_PLATFORM.md §2, Mixer's "Constellation"): one WebSocket,
//! `/api/events`, where apps subscribe to topics. Events are written to the `events` outbox in the
//! same transaction as the change, drained every second onto the in-process hub, and replayed
//! after a client's last event ID for 5 minutes. Events never carry email, IP addresses or
//! internal IDs; follower names and subscriptions are private topics. Webhooks (`/api/hooks`)
//! receive the same events, queued in the statement that writes the event and signed like board
//! webhooks.
use crate::{
    App, boards,
    profiles::{self, Fail, Res},
    security as sec,
};
use axum::{
    Json, Router,
    extract::{
        Path, Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{delete, get},
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicI64, Ordering},
    },
};

/// Public channel topics (client ID only) and private ones (owner or moderator, `events:private`).
const PUBLIC: [&str; 9] = [
    "live",
    "update",
    "follows",
    "raids",
    "costream",
    "board",
    "poll",
    "prediction",
    "surge",
];
const PRIVATE: [&str; 6] = [
    "follows:detail",
    "subs",
    "tributes",
    "skills",
    "moderation",
    "raid:incoming",
];
const MAX_TOPICS: usize = 200;
const MAX_CONNECTIONS: usize = 10;
/// The hub channel the drain publishes on.
pub(crate) const HUB: &str = "events";
type Row = (i64, String, Value, DateTime<Utc>);
type Person = (String, Vec<String>);

fn event((id, topic, data, at): Row) -> Value {
    json!({"type": "event", "id": id, "topic": topic, "data": data, "at": at})
}
/// Writes a channel event (`channel:{username}:{kind}`) in the caller's transaction, and queues it
/// for every enabled webhook on that topic in the same statement.
pub async fn emit(
    db: &mut PgConnection,
    channel: &str,
    kind: &str,
    data: Value,
) -> Result<(), sqlx::Error> {
    let topic: Option<String> =
        sqlx::query_scalar("SELECT 'channel:'||lower(username)||':'||$2 FROM users WHERE id=$1")
            .bind(channel)
            .bind(kind)
            .fetch_optional(&mut *db)
            .await?;
    // A new or renewed subscription syncs the channel's Discord roles on the bot's next tick
    // (seconds) instead of waiting for the 15-minute sweep (docs/COMMUNITY.md "Discord bot").
    if kind == "subs" {
        sqlx::query(
            "UPDATE discord_servers SET synced_at=NULL WHERE channel_id=$1 AND problem IS NULL",
        )
        .bind(channel)
        .execute(&mut *db)
        .await?;
    }
    // A channel's private events never show someone its owner has blocked.
    if matches!(kind, "follows:detail" | "subs" | "tributes" | "skills")
        && let Some(name) = data["user"].as_str()
        && sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM user_blocks k JOIN users u ON u.id=k.blocked_id WHERE k.blocker_id=$1 AND lower(u.username)=lower($2))")
            .bind(channel)
            .bind(name)
            .fetch_one(&mut *db)
            .await?
    {
        return Ok(());
    }
    // Alerts also go in the streamer's Activity (the OBS dock), which lasts past this table's 10 minutes.
    if let Some(alert) = crate::overlays::alert_of(kind) {
        sqlx::query("INSERT INTO stream_activity(channel_id,kind,data) VALUES($1,$2,$3)")
            .bind(channel)
            .bind(alert)
            .bind(&data)
            .execute(&mut *db)
            .await?;
    }
    match topic {
        Some(topic) => emit_topic(db, &topic, data).await,
        None => Ok(()),
    }
}
/// Writes an event on any topic (`faction:{slug}:war`) and queues its webhooks.
pub async fn emit_topic(
    db: &mut PgConnection,
    topic: &str,
    data: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query("WITH e AS (INSERT INTO events(topic,data) VALUES($1,$2) RETURNING id,topic,data,at)
        INSERT INTO hook_deliveries(hook_id,payload) SELECT h.id,jsonb_build_object('type','event','id',e.id,'topic',e.topic,'data',e.data,'at',e.at)
        FROM e JOIN event_hooks h ON h.topics @> ARRAY[e.topic] AND h.disabled_at IS NULL")
        .bind(topic)
        .bind(data)
        .execute(db)
        .await?;
    Ok(())
}

/// Emits right after a change commits, beside the page's own live update (board presses, poll
/// tallies, Surge). Like that update, a crash between the commit and this can lose one display
/// event, never a record.
pub async fn emit_after(app: &App, channel: &str, kind: &str, data: Value) -> Res<()> {
    emit(&mut *app.db.acquire().await?, channel, kind, data).await?;
    Ok(())
}

static CURSOR: AtomicI64 = AtomicI64::new(-1);
/// IDs the cursor passed without a row (an insert not yet committed, or rolled back), with when:
/// rechecked every tick for 2 minutes, so an event that commits late still goes out, once.
static GAPS: LazyLock<Mutex<HashMap<i64, std::time::Instant>>> = LazyLock::new(Mutex::default);
/// Every second: new outbox rows go out on the hub (one API instance, as for chat).
pub async fn drain(app: &App) -> Res<()> {
    if CURSOR.load(Ordering::Relaxed) < 0 {
        let start: i64 = sqlx::query_scalar("SELECT coalesce(max(id),0) FROM events")
            .fetch_one(&app.db)
            .await?;
        CURSOR.store(start, Ordering::Relaxed);
    }
    let gaps: Vec<i64> = {
        let mut gaps = GAPS.lock().unwrap_or_else(|e| e.into_inner());
        gaps.retain(|_, at| at.elapsed() < std::time::Duration::from_secs(120));
        gaps.keys().copied().collect()
    };
    if !gaps.is_empty() {
        let late: Vec<Row> =
            sqlx::query_as("SELECT id,topic,data,at FROM events WHERE id=ANY($1) ORDER BY id")
                .bind(&gaps)
                .fetch_all(&app.db)
                .await?;
        for row in late {
            GAPS.lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&row.0);
            app.chat.publish(HUB, None, row.0, event(row));
        }
    }
    let rows: Vec<Row> =
        sqlx::query_as("SELECT id,topic,data,at FROM events WHERE id>$1 ORDER BY id LIMIT 1000")
            .bind(CURSOR.load(Ordering::Relaxed))
            .fetch_all(&app.db)
            .await?;
    if let Some(last) = rows.last() {
        let mut gaps = GAPS.lock().unwrap_or_else(|e| e.into_inner());
        let seen: HashSet<i64> = rows.iter().map(|r| r.0).collect();
        // ponytail: tracks at most 10,000 skipped IDs per tick; a bigger jump (setval) is not chased.
        for id in (CURSOR.load(Ordering::Relaxed) + 1..last.0).take(10_000) {
            if !seen.contains(&id) {
                gaps.insert(id, std::time::Instant::now());
            }
        }
        CURSOR.store(last.0, Ordering::Relaxed);
    }
    for row in rows {
        app.chat.publish(HUB, None, row.0, event(row));
    }
    Ok(())
}
/// Retention: events older than 10 minutes go; Activity after 30 days, a tribute's message after 7
/// (as its chat message does).
pub async fn prune(app: &App) -> Res<()> {
    sqlx::query("DELETE FROM events WHERE at<now()-interval '10 minutes'")
        .execute(&app.db)
        .await?;
    sqlx::query("DELETE FROM stream_activity WHERE created_at<now()-interval '30 days'")
        .execute(&app.db)
        .await?;
    sqlx::query("UPDATE stream_activity SET data=data-'message' WHERE kind='tribute' AND data ? 'message' AND created_at<now()-interval '7 days'")
        .execute(&app.db)
        .await?;
    Ok(())
}

/// A person's own topic (`user:{name}:notifications` with `user:read`, `user:{name}:whispers` with
/// `whispers:read`): only with their own token. Returns (person ID, kind).
async fn own_topic(app: &App, topic: &str, user: Option<&Person>) -> Res<Option<(String, String)>> {
    let Some((name, kind)) = topic
        .strip_prefix("user:")
        .and_then(|rest| rest.split_once(':'))
    else {
        return Ok(None);
    };
    let scope = match kind {
        "notifications" => "user:read",
        "whispers" => "whispers:read",
        _ => return Ok(None),
    };
    let Some((id, _)) = user.filter(|(_, s)| s.iter().any(|g| g == scope)) else {
        return Ok(None);
    };
    let mine: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id=$1 AND lower(username)=$2)")
            .bind(id)
            .bind(name)
            .fetch_one(&app.db)
            .await?;
    Ok(mine.then(|| (id.clone(), kind.to_string())))
}
type Notice = (Value, DateTime<Utc>);
/// New in-site notifications for a person since a time, as the notifications list shows them.
async fn notifications_since(app: &App, user: &str, since: DateTime<Utc>) -> Res<Vec<Notice>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT jsonb_build_object('kind',n.kind,'channel',c.username,'payload',n.payload,'created_at',n.created_at),n.created_at
        FROM notifications n JOIN channel_users c ON c.id=n.channel_id AND c.eligible
        WHERE n.user_id=$1 AND n.site_visible AND n.created_at>$2
        AND NOT EXISTS(SELECT 1 FROM user_blocks k WHERE (k.blocker_id=$1 AND k.blocked_id=n.channel_id) OR (k.blocker_id=n.channel_id AND k.blocked_id=$1))
        AND {}
        ORDER BY n.created_at LIMIT 50", crate::guilds::NOTIFY_ALLOWED)))
        .bind(user).bind(since).fetch_all(&app.db).await?)
}
/// The channel behind a `chat:{name}` topic this connection may read: an eligible channel, and
/// not a mature one for an under-18 person.
async fn chat_channel(app: &App, topic: &str, user: Option<&Person>) -> Res<Option<String>> {
    let Some(name) = topic.strip_prefix("chat:") else {
        return Ok(None);
    };
    let mut db = app.db.acquire().await?;
    let Some(channel) = profiles::eligible_by_name(&mut db, name).await? else {
        return Ok(None);
    };
    if crate::streams::mature_blocked(&mut db, &channel.id, user.map(|u| u.0.as_str())).await? {
        return Ok(None);
    }
    Ok(Some(channel.id))
}
/// A chat topic: while its channel is in a merged co-stream, chat happens in the shared room, so
/// the topic follows it there (docs/LINKED_CHAT.md).
struct Chat {
    topic: String,
    shared: Option<Shared>,
    /// While not in a shared chat: when it was last surely not in one, so that lines sent before
    /// a merge was noticed are caught up on.
    since: DateTime<Utc>,
    /// The lines caught up on, which may still arrive live.
    caught: HashSet<String>,
}
/// A merged co-stream's room and its members (ID, username), host first.
struct Shared {
    id: String,
    members: Vec<(String, String)>,
}
/// How old a "not merged" answer can be: `Hub::merged` keeps one for 5 seconds.
const UNSURE: chrono::TimeDelta = chrono::TimeDelta::seconds(6);
/// The shared chat a channel's chat has moved into, if this person may read it. `after` asks for
/// the co-stream as of then instead of a copy up to 5 seconds old.
async fn shared_chat(
    app: &App,
    channel: &str,
    user: Option<&Person>,
    after: Option<std::time::Instant>,
) -> Res<Option<Shared>> {
    let Some(id) = app.chat.merged(app, channel, after).await? else {
        return Ok(None);
    };
    let user = user.map(|u| u.0.as_str());
    let members = match crate::chat::squad_members(app, &id, user).await {
        Ok(members) => crate::chat::member_names(app, &members).await?,
        // Ended meanwhile, or closed to this person (barred, or under 18 where it's mature).
        Err(fail) if fail.status.is_client_error() => return Ok(None),
        Err(fail) => return Err(fail),
    };
    Ok(members
        .iter()
        .any(|(m, _)| m == channel)
        .then_some(Shared { id, members }))
}
impl Chat {
    /// Moves the topic into or out of a shared chat, and returns the lines sent there before this
    /// was noticed. A failed read changes nothing; the next one, within 5 seconds, tries again.
    async fn follow(
        &mut self,
        app: &App,
        client: &str,
        channel: &str,
        user: Option<&Person>,
        after: Option<std::time::Instant>,
    ) -> Vec<Value> {
        let asked = Utc::now();
        let Ok(next) = shared_chat(app, channel, user, after).await else {
            return Vec::new();
        };
        let Some(next) = next else {
            // Lines up to now were delivered if it was in a shared chat.
            self.since = match self.shared.take() {
                Some(_) => asked,
                None => self.since.max(asked - UNSURE),
            };
            return Vec::new();
        };
        let missed = match &self.shared {
            Some(now) if now.id == next.id => {
                // Another member joined: their linked lines from before this was noticed.
                let joined: Vec<_> = next
                    .members
                    .iter()
                    .filter(|(id, _)| !now.members.iter().any(|m| m.0 == *id))
                    .cloned()
                    .collect();
                if joined.is_empty() {
                    Vec::new()
                } else {
                    let since = DateTime::<Utc>::MIN_UTC;
                    match missed(app, client, user, &next, &joined, since).await {
                        Ok(mut missed) => {
                            missed.retain(|m| {
                                let from = &m["outside"]["channel"];
                                joined.iter().any(|(_, name)| from == name.as_str())
                            });
                            missed
                        }
                        Err(_) => return Vec::new(),
                    }
                }
            }
            now => {
                // Straight from one co-stream to another: the last check was up to 5 seconds ago.
                let since = match now {
                    Some(_) => asked - UNSURE * 2,
                    None => self.since,
                };
                // Without the channel's own linked lines, which its own room delivers.
                let own: Vec<_> = next
                    .members
                    .iter()
                    .filter(|(id, _)| id == channel)
                    .cloned()
                    .collect();
                match missed(app, client, user, &next, &own, since).await {
                    Ok(mut missed) => {
                        missed.retain(|m| {
                            let from = &m["outside"]["channel"];
                            own.iter().all(|(_, name)| from != name.as_str())
                        });
                        self.caught.clear();
                        missed
                    }
                    Err(_) => return Vec::new(),
                }
            }
        };
        self.caught.extend(
            missed
                .iter()
                .filter_map(|m| m["id"].as_str().map(String::from)),
        );
        self.shared = Some(next);
        missed
            .into_iter()
            .map(|m| json!({"type": "event", "topic": self.topic, "data": {"type": "message", "message": m}}))
            .collect()
    }
}
/// A shared chat's lines since a time, and since these members joined it.
async fn missed(
    app: &App,
    client: &str,
    user: Option<&Person>,
    shared: &Shared,
    joined: &[(String, String)],
    since: DateTime<Utc>,
) -> Res<Vec<Value>> {
    let ids: Vec<&str> = joined.iter().map(|(id, _)| id.as_str()).collect();
    let joined: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT min(joined_at) FROM squad_members WHERE squad_id=$1 AND user_id=ANY($2)",
    )
    .bind(&shared.id)
    .bind(ids)
    .fetch_one(&app.db)
    .await?;
    // Left again meanwhile: the next check settles it.
    let Some(joined) = joined else {
        return Ok(Vec::new());
    };
    let since = joined.max(since);
    let mut messages = shared_history(app, client, user, shared).await?;
    messages.retain(|m| {
        m["created_at"]
            .as_str()
            .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
            .is_some_and(|at| at >= since)
    });
    Ok(messages)
}
/// What a shared chat holds, as this person sees it, with each author's ID for this app.
async fn shared_history(
    app: &App,
    client: &str,
    user: Option<&Person>,
    shared: &Shared,
) -> Res<Vec<Value>> {
    let members: Vec<String> = shared.members.iter().map(|(id, _)| id.clone()).collect();
    let user = user.map(|u| u.0.as_str());
    let (hidden, _) = crate::chat::hidden_for(app, user, &members).await?;
    // Stored under its host.
    let (_, mut messages) =
        crate::chat::history(app, &members[0], &hidden, Some(&shared.id)).await?;
    identify_authors(app, client, &mut messages).await?;
    Ok(messages)
}
/// Adds each author's permanent ID for this app to stored messages. Deleted accounts have no
/// username, so they get none.
async fn identify_authors(app: &App, client: &str, messages: &mut [Value]) -> Res<()> {
    let names: Vec<String> = messages
        .iter()
        .filter_map(|m| m["author"]["username"].as_str().map(String::from))
        .collect();
    let ids: HashMap<String, String> =
        sqlx::query_as("SELECT username,id FROM users WHERE username=ANY($1)")
            .bind(&names)
            .fetch_all(&app.db)
            .await?
            .into_iter()
            .collect();
    for message in messages {
        if let Some(id) = message["author"]["username"]
            .as_str()
            .and_then(|name| ids.get(name))
        {
            message["author"]["id"] = json!(crate::devapps::person_id(app, client, id));
        }
    }
    Ok(())
}
/// Whether a topic exists and this connection may subscribe to it.
async fn allowed(app: &App, topic: &str, user: Option<&Person>) -> Res<bool> {
    if let Some(faction) = topic
        .strip_prefix("faction:")
        .and_then(|t| t.strip_suffix(":war"))
    {
        return Ok(crate::factions::FACTIONS.contains(&faction));
    }
    let Some((name, kind)) = topic
        .strip_prefix("channel:")
        .and_then(|rest| rest.split_once(':'))
    else {
        return Ok(false);
    };
    if PUBLIC.contains(&kind) {
        return Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM channel_users WHERE lower(username)=$1 AND eligible)",
        )
        .bind(name)
        .fetch_one(&app.db)
        .await?);
    }
    let Some((user, _)) = user.filter(|(_, s)| s.iter().any(|g| g == "events:private")) else {
        return Ok(false);
    };
    if !PRIVATE.contains(&kind) {
        return Ok(false);
    }
    // Moderators count only while verified and in good standing, as in moderation::role_of: a
    // ban or deletion ends their private feeds at the next recheck.
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM channel_users c WHERE lower(c.username)=$1 AND c.eligible AND (c.id=$2 OR EXISTS(SELECT 1 FROM channel_moderators m JOIN channel_users u ON u.id=m.user_id WHERE m.channel_id=c.id AND m.user_id=$2 AND u.eligible AND u.email_verified)))")
        .bind(name).bind(user).fetch_one(&app.db).await?)
}

static CONNECTIONS: LazyLock<Mutex<HashMap<String, usize>>> = LazyLock::new(Mutex::default);
struct Slot(String);
impl Drop for Slot {
    fn drop(&mut self) {
        let mut open = CONNECTIONS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = open.get_mut(&self.0) {
            *n -= 1;
            if *n == 0 {
                open.remove(&self.0);
            }
        }
    }
}
fn slot(key: String) -> Res<Slot> {
    let mut open = CONNECTIONS.lock().unwrap_or_else(|e| e.into_inner());
    let n = open.entry(key.clone()).or_default();
    if *n >= MAX_CONNECTIONS {
        return Err(Fail::new(
            StatusCode::TOO_MANY_REQUESTS,
            "Up to 10 connections per app and person (per address without a token).",
        ));
    }
    *n += 1;
    Ok(Slot(key))
}

#[derive(Deserialize)]
pub struct Connect {
    client_id: String,
    #[serde(default)]
    access_token: Option<String>,
}
/// GET /api/events?client_id=…[&access_token=…]: query parameters, because browsers can't set
/// headers on a WebSocket.
async fn socket(
    State(app): State<App>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Query(input): Query<Connect>,
    upgrade: WebSocketUpgrade,
) -> Res<Response> {
    let user =
        crate::devapps::identify(&app, &input.client_id, input.access_token.as_deref()).await?;
    // Per app and person; without a token, per app and address (the client ID is public, so one
    // visitor mustn't be able to hold every anonymous slot of an app). Client IDs are free, so an
    // address also has the chat sockets' limits across every app; people behind one app's server
    // share its address, so sockets with a token don't.
    let slots = match &user {
        Some((id, _)) => (slot(format!("{}:{id}", input.client_id))?, None),
        None => {
            let ip = sec::network(sec::client_ip(&app, peer, &headers));
            sec::reserve(&app, vec![format!("events-connect:{ip}")], 30, 60).await?;
            let address = app.chat.open(ip)?;
            (slot(format!("{}:-:{ip}", input.client_id))?, Some(address))
        }
    };
    Ok(upgrade
        .max_message_size(16 * 1024)
        .on_upgrade(move |ws| session(app, input.client_id, user, slots, ws)))
}
/// Whether a subscribed topic needs the person's token (a private channel topic).
fn private(topic: &str) -> bool {
    topic
        .strip_prefix("channel:")
        .and_then(|rest| rest.split_once(':'))
        .is_some_and(|(_, kind)| PRIVATE.contains(&kind))
}
async fn reply(ws: &mut WebSocket, value: Value) -> bool {
    ws.send(Message::Text(value.to_string().into()))
        .await
        .is_ok()
}
async fn session(
    app: App,
    client: String,
    user: Option<Person>,
    _slots: (Slot, Option<crate::chat::SocketSlot>),
    mut ws: WebSocket,
) {
    // Chat topics come and go, so this socket reads every event and keeps its own.
    let mut events = app.chat.subscribe();
    // The person's own DM room, only while they follow their whispers topic.
    let mut dms = crate::chat::Rooms::default();
    let mut topics: HashSet<String> = HashSet::new();
    // Chat topics by channel ID. Messages come straight from the chat hub, not the outbox.
    let mut chats: HashMap<String, Chat> = HashMap::new();
    // The person's own topics: DM hub channel `dm:{id}` -> whispers topic; notifications are polled.
    let mut own = Own::default();
    // Per chat room (a channel or a shared chat): its owners, moderators and staff still see who
    // blocks them.
    let mut blocks: HashMap<String, crate::chat::Hidden> = HashMap::new();
    // ponytail: one indexed query per socket every 5 s (two with notifications, plus two per chat
    // topic), so a removed grant stops events within 5 s; publish revocations and notifications on
    // the hub (or batch the chat recheck by channel) if many sockets connect.
    let mut poll = tokio::time::interval(std::time::Duration::from_secs(5));
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // As in chat: a connection that died without closing gives its slots back.
    let mut alive = std::time::Instant::now();
    let mut ping = crate::chat::pings();
    // At most 10 method calls a second, as on the integration gateway.
    let (mut window, mut calls) = (std::time::Instant::now(), 0u32);
    loop {
        tokio::select! {
            _ = poll.tick() => {
                // Access is checked again while the socket is open, not only at connect: a removed
                // grant or a suspended app ends the connection, and a private
                // topic the person lost (no longer the channel's moderator) is dropped.
                if !matches!(crate::devapps::connected(&app, &client, user.as_ref().map(|u| u.0.as_str())).await, Ok(true)) {
                    let _ = reply(&mut ws, json!({"type": "revoked"})).await;
                    return;
                }
                blocks.values_mut().for_each(crate::chat::Hidden::recheck);
                let mut lost = Vec::new();
                let mut missed = Vec::new();
                for topic in topics.iter().filter(|t| private(t)) {
                    match allowed(&app, topic, user.as_ref()).await {
                        Ok(true) => {}
                        Ok(false) => lost.push(topic.clone()),
                        Err(_) => return,
                    }
                }
                // Chat topics pass the subscribe gate again, as the browser chat rechecks: a chat
                // labeled mature (for an under-18 person), a restricted or deleted channel, or a
                // name that now leads elsewhere is dropped.
                for (channel, chat) in &mut chats {
                    match chat_channel(&app, &chat.topic, user.as_ref()).await {
                        Ok(Some(id)) if id == *channel => {
                            missed.extend(chat.follow(&app, &client, channel, user.as_ref(), None).await);
                        }
                        Ok(_) => lost.push(chat.topic.clone()),
                        Err(_) => return,
                    }
                }
                if !lost.is_empty() {
                    topics.retain(|t| !lost.contains(t));
                    chats.retain(|_, c| !lost.contains(&c.topic));
                    if !reply(&mut ws, json!({"type": "revoked", "topics": lost})).await { return; }
                }
                for line in missed {
                    if !reply(&mut ws, line).await { return; }
                }
                blocks.retain(|room, _| chats.iter().any(|(channel, chat)| channel == room || chat.shared.as_ref().is_some_and(|s| s.id == *room)));
                let Some((user, topic, since)) = own.notifications.clone() else { continue; };
                let Ok(rows) = notifications_since(&app, &user, since).await else { return; };
                for (data, at) in rows {
                    own.notifications = Some((user.clone(), topic.clone(), at));
                    if !reply(&mut ws, json!({"type": "event", "topic": topic, "data": data, "at": at})).await { return; }
                }
            }
            _ = ping.tick() => {
                if alive.elapsed() > crate::chat::SILENT || ws.send(Message::Ping(Default::default())).await.is_err() { return; }
            }
            incoming = events.recv() => match incoming {
                Ok(e) if e.channel == HUB => {
                    // A co-stream formed, changed or ended: its chat moves at once.
                    if let Some(name) = e.payload["topic"].as_str().and_then(|t| t.strip_prefix("channel:")).and_then(|t| t.strip_suffix(":costream")) {
                        for (channel, chat) in &mut chats {
                            if chat.topic.strip_prefix("chat:") == Some(name) {
                                for line in chat.follow(&app, &client, channel, user.as_ref(), Some(e.at)).await {
                                    if !reply(&mut ws, line).await { return; }
                                }
                            }
                        }
                    }
                    if e.payload["topic"].as_str().is_some_and(|t| topics.contains(t)) && !reply(&mut ws, e.payload.clone()).await {
                        return;
                    }
                }
                Ok(e) => {
                    let id = e.payload["message"]["id"].as_str();
                    // As in the browser's shared chat: a member's linked-platform lines (not its
                    // bot's) and their hides join it. Outside IDs are `platform:id`.
                    let linked = match e.payload["type"].as_str() {
                        Some("message") => !e.payload["message"]["outside"].is_null() && e.payload["message"]["outside"]["platform"] != "bot",
                        Some("delete") => e.payload["id"].as_str().is_some_and(|id| id.contains(':')),
                        _ => false,
                    };
                    // Every topic this room feeds (a shared chat is each member's chat), with the
                    // member a linked line comes from.
                    let mut scope = None;
                    let mut fed = Vec::new();
                    for (channel, chat) in &mut chats {
                        let mut source = None;
                        if *channel == e.channel {
                            scope = Some(vec![channel.clone()]);
                        } else if let Some(shared) = &chat.shared {
                            if shared.id == e.channel {
                                scope = Some(shared.members.iter().map(|m| m.0.clone()).collect());
                            } else if let Some((_, name)) = shared.members.iter().find(|m| linked && m.0 == e.channel) {
                                source = Some(name.clone());
                            } else {
                                continue;
                            }
                        } else {
                            continue;
                        }
                        // Hidden: if a moderator brings it back, it arrives again.
                        if e.payload["type"] == "delete" && let Some(id) = e.payload["id"].as_str() {
                            chat.caught.remove(id);
                        }
                        if id.is_none_or(|id| !chat.caught.contains(id)) {
                            fed.push((chat.topic.clone(), source));
                        }
                    }
                    if fed.is_empty() { continue; }
                    // Linked lines have no S.V.E.R author to block.
                    let scope = scope.unwrap_or_default();
                    let blocks = blocks.entry(e.channel.clone()).or_insert_with(|| crate::chat::Hidden::new(scope.clone()));
                    blocks.rescope(scope);
                    let Ok(hidden) = blocks.current(&app, user.as_ref().map(|u| u.0.as_str())).await else { return; };
                    if e.author.as_ref().is_some_and(|a| hidden.contains(a)) { continue; }
                    let mut data = e.payload.clone();
                    match data["type"].as_str() {
                        // Linked chat (docs/LINKED_CHAT.md): an outside message arrives whole and has
                        // no S.V.E.R author to block; hiding it later sends a delete.
                        Some("message") if !data["message"]["outside"].is_null() => {}
                        Some("message") => {
                            let Some(mut message) = crate::chat::fresh(&app.chat, &data, hidden) else { continue; };
                            if let Some(author) = &e.author {
                                message["author"]["id"] = json!(crate::devapps::person_id(&app, &client, author));
                            }
                            data["message"] = message;
                        }
                        Some("delete") => {}
                        _ => continue,
                    }
                    for (topic, source) in fed {
                        let mut data = data.clone();
                        if let Some(source) = source && data["type"] == "message" {
                            data["message"]["outside"]["channel"] = json!(source);
                        }
                        if !reply(&mut ws, json!({"type": "event", "topic": topic, "data": data})).await {
                            return;
                        }
                    }
                }
                // Missed events: the client resubscribes with `since` to replay them.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    if !reply(&mut ws, json!({"type": "resync"})).await { return; }
                }
                Err(_) => return,
            },
            dm = dms.recv() => match dm {
                Ok(e) if own.whispers.as_ref().is_some_and(|(hub, _)| *hub == e.channel) => {
                    let topic = own.whispers.as_ref().map(|w| w.1.clone()).unwrap_or_default();
                    if !reply(&mut ws, json!({"type": "event", "topic": topic, "data": e.payload})).await {
                        return;
                    }
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    if !reply(&mut ws, json!({"type": "resync"})).await { return; }
                }
                Err(_) => return,
            },
            incoming = ws.recv() => match incoming {
                Some(Ok(Message::Text(text))) => {
                    alive = std::time::Instant::now();
                    if window.elapsed() >= std::time::Duration::from_secs(1) {
                        (window, calls) = (std::time::Instant::now(), 0);
                    }
                    calls += 1;
                    if calls > 10 {
                        if !reply(&mut ws, json!({"type": "reply", "error": "Too many messages. At most 10 a second."})).await { return; }
                        continue;
                    }
                    let Ok(call) = serde_json::from_str::<Value>(&text) else {
                        if !reply(&mut ws, json!({"type": "reply", "error": "Send JSON."})).await { return; }
                        continue;
                    };
                    let mut out = json!({"type": "reply", "id": call["id"]});
                    let handled = handle(&app, &client, user.as_ref(), &mut topics, &mut chats, &mut own, &call).await;
                    dms.set(&app.dms, own.whispers.as_ref().map(|w| w.0.clone()).as_slice());
                    match handled {
                        Ok((result, replay)) => {
                            out["result"] = result;
                            if !reply(&mut ws, out).await { return; }
                            for event in replay {
                                if !reply(&mut ws, event).await { return; }
                            }
                        }
                        Err(why) => {
                            out["error"] = json!(why);
                            if !reply(&mut ws, out).await { return; }
                        }
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                Some(Ok(_)) => alive = std::time::Instant::now(),
            },
        }
    }
}
/// A connection's own-topic subscriptions.
#[derive(Default)]
struct Own {
    /// (hub channel, topic)
    whispers: Option<(String, String)>,
    /// (person, topic, newest notification sent)
    notifications: Option<(String, String, DateTime<Utc>)>,
}
impl Own {
    fn forget(&mut self, topic: &str) {
        if self.whispers.as_ref().is_some_and(|w| w.1 == topic) {
            self.whispers = None;
        }
        if self.notifications.as_ref().is_some_and(|n| n.1 == topic) {
            self.notifications = None;
        }
    }
}
/// One method call: subscribe (with an optional `since` to replay), unsubscribe, ping, and for
/// chat `history` (the last 50 messages) and `send` (`chat:write`).
async fn handle(
    app: &App,
    client: &str,
    user: Option<&Person>,
    topics: &mut HashSet<String>,
    chats: &mut HashMap<String, Chat>,
    own: &mut Own,
    call: &Value,
) -> Result<(Value, Vec<Value>), String> {
    let retry = |_| "Try again.".to_string();
    if call["type"] != "method" {
        return Err("Send {\"type\":\"method\",…}.".into());
    }
    let asked: Vec<String> = call["params"]["topics"]
        .as_array()
        .map(|t| {
            t.iter()
                .filter_map(|x| x.as_str())
                .map(str::to_lowercase)
                .collect()
        })
        .unwrap_or_default();
    match call["method"].as_str() {
        Some("ping") => Ok((json!("pong"), Vec::new())),
        Some("history") => {
            let topic = call["params"]["topic"]
                .as_str()
                .unwrap_or_default()
                .to_lowercase();
            let channel = chat_channel(app, &topic, user)
                .await
                .map_err(retry)?
                .ok_or("Use a chat:{name} topic you can read.")?;
            let now = Some(std::time::Instant::now());
            let mut messages = match shared_chat(app, &channel, user, now).await.map_err(retry)? {
                Some(shared) => shared_history(app, client, user, &shared)
                    .await
                    .map_err(retry)?,
                None => {
                    let (hidden, _) = crate::chat::hidden_for(
                        app,
                        user.map(|u| u.0.as_str()),
                        std::slice::from_ref(&channel),
                    )
                    .await
                    .map_err(retry)?;
                    let (_, mut messages) = crate::chat::history(app, &channel, &hidden, None)
                        .await
                        .map_err(retry)?;
                    identify_authors(app, client, &mut messages)
                        .await
                        .map_err(retry)?;
                    messages
                }
            };
            let extra = messages.len().saturating_sub(50);
            messages.drain(..extra);
            Ok((json!({"topic": topic, "messages": messages}), Vec::new()))
        }
        Some("send") => {
            let (person, scopes) = user.ok_or("Sending chat needs an access token.")?;
            if !scopes.iter().any(|s| s == "chat:write") {
                return Err("This token doesn't have chat:write.".into());
            }
            let name = call["params"]["channel"].as_str().unwrap_or_default();
            let channel = chat_channel(app, &format!("chat:{}", name.to_lowercase()), user)
                .await
                .map_err(retry)?
                .ok_or("That channel's chat isn't available.")?;
            let now = Some(std::time::Instant::now());
            let shared = shared_chat(app, &channel, user, now).await.map_err(retry)?;
            let (squad, room) = match &shared {
                Some(shared) => (Some(shared.id.as_str()), &shared.members[0].0),
                None => (None, &channel),
            };
            let mut message = crate::chat::send_as_app(app, person, room, squad, &call["params"])
                .await
                .map_err(|f| f.message.to_string())?;
            message["author"]["id"] = json!(crate::devapps::person_id(app, client, person));
            Ok((json!({"message": message}), Vec::new()))
        }
        Some("unsubscribe") => {
            for topic in &asked {
                topics.remove(topic);
                chats.retain(|_, c| c.topic != *topic);
                own.forget(topic);
            }
            Ok((
                json!({"topics": topics.iter().collect::<Vec<_>>()}),
                Vec::new(),
            ))
        }
        Some("subscribe") => {
            // Every name costs a lookup, refused ones too.
            if asked.len() > MAX_TOPICS {
                return Err(format!("Up to {MAX_TOPICS} topics per call."));
            }
            let (mut added, mut refused) = (Vec::new(), Vec::new());
            for topic in asked {
                if topics.len() + chats.len() + 2 >= MAX_TOPICS {
                    refused.push(topic);
                    continue;
                }
                if topic.starts_with("user:") {
                    match own_topic(app, &topic, user).await.map_err(retry)? {
                        Some((id, kind)) if kind == "whispers" => {
                            own.whispers = Some((format!("dm:{id}"), topic.clone()));
                            added.push(topic);
                        }
                        Some((id, _)) => {
                            own.notifications = Some((id, topic.clone(), Utc::now()));
                            added.push(topic);
                        }
                        None => refused.push(topic),
                    }
                    continue;
                }
                if topic.starts_with("chat:") {
                    match chat_channel(app, &topic, user).await.map_err(retry)? {
                        Some(channel) => {
                            let now = Some(std::time::Instant::now());
                            let since = Utc::now();
                            let shared =
                                shared_chat(app, &channel, user, now).await.map_err(retry)?;
                            let chat = Chat {
                                topic: topic.clone(),
                                shared,
                                since,
                                caught: HashSet::new(),
                            };
                            chats.insert(channel, chat);
                            added.push(topic);
                        }
                        None => refused.push(topic),
                    }
                    continue;
                }
                if allowed(app, &topic, user).await.map_err(retry)? {
                    topics.insert(topic.clone());
                    added.push(topic);
                } else {
                    refused.push(topic);
                }
            }
            let mut replay = Vec::new();
            if let Some(since) = call["params"]["since"].as_i64() {
                let rows: Vec<Row> = sqlx::query_as("SELECT id,topic,data,at FROM events WHERE id>$1 AND topic=ANY($2) AND at>now()-interval '5 minutes' ORDER BY id LIMIT 1000")
                    .bind(since).bind(&added).fetch_all(&app.db).await.map_err(|_| "Try again.".to_string())?;
                replay = rows.into_iter().map(event).collect();
            }
            Ok((json!({"subscribed": added, "refused": refused}), replay))
        }
        _ => Err("Use subscribe, unsubscribe, ping, history or send.".into()),
    }
}

// ---- Webhooks for the same events ----

const MAX_HOOKS: i64 = 20;
const HOOK_TOPICS: usize = 50;
const HOOK_ATTEMPTS: i32 = 8;
/// Failed deliveries in a row before a hook turns itself off.
const HOOK_FAILURES: i32 = 50;

/// Who manages hooks: an app with the person's bearer token (and `SVER-Client-Id`), or the
/// signed-in person with a verified email and two-factor sign-in. Returns (person, app, scopes).
/// A request with a bearer token never falls back to the cookie (lib.rs skips the origin check
/// for it).
async fn hook_owner(
    app: &App,
    headers: &HeaderMap,
    jar: &CookieJar,
) -> Res<(String, Option<String>, Vec<String>)> {
    let bearer = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let Some(token) = bearer else {
        let user = crate::devapps::developer(app, jar).await?;
        return Ok((user.id, None, vec!["events:private".into()]));
    };
    let client = headers
        .get("sver-client-id")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| {
            Fail::new(
                StatusCode::UNAUTHORIZED,
                "Send your app's SVER-Client-Id header.",
            )
        })?;
    let (user, scopes) = crate::devapps::identify(app, client, Some(token))
        .await?
        .ok_or_else(Fail::missing)?;
    profiles::rate(app, format!("api:{client}:{user}"), 600, 60).await?;
    Ok((user, Some(client.to_string()), scopes))
}
async fn hooks_of(app: &App, user: &str, client: Option<&str>) -> Res<Json<Value>> {
    let hooks: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',h.id,'app',a.name,'topics',h.topics,'url',h.url,'failures',h.failures,'disabled',h.disabled_at IS NOT NULL,'created_at',h.created_at)
        FROM event_hooks h LEFT JOIN dev_apps a ON a.id=h.app_id WHERE h.user_id=$1 AND ($2::text IS NULL OR h.app_id=$2) ORDER BY h.created_at")
        .bind(user).bind(client).fetch_all(&app.db).await?;
    Ok(Json(json!({"hooks": hooks, "max": MAX_HOOKS})))
}
/// GET /api/hooks: the caller's webhooks (through an app, only that app's).
async fn list_hooks(
    State(app): State<App>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Res<Json<Value>> {
    let (user, client, _) = hook_owner(&app, &headers, &jar).await?;
    hooks_of(&app, &user, client.as_deref()).await
}
#[derive(Deserialize)]
pub struct NewHook {
    topics: Vec<String>,
    url: String,
}
/// POST /api/hooks: registers an HTTPS URL for topics the caller may subscribe to. The signing
/// secret is returned once.
async fn create_hook(
    State(app): State<App>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(input): Json<NewHook>,
) -> Res<Json<Value>> {
    let (user, client, scopes) = hook_owner(&app, &headers, &jar).await?;
    let url = boards::webhook_target(&app, input.url.trim())
        .map_err(|m| Fail::field("url", m))?
        .to_string();
    let mut topics: Vec<String> = input
        .topics
        .iter()
        .map(|t| t.trim().to_lowercase())
        .collect();
    topics.sort();
    topics.dedup();
    if topics.is_empty() || topics.len() > HOOK_TOPICS {
        return Err(Fail::field("topics", "Choose 1 to 50 topics."));
    }
    let person = (user.clone(), scopes);
    for topic in &topics {
        if !allowed(&app, topic, Some(&person)).await? {
            return Err(Fail::field_owned(
                "topics",
                format!("You can't receive {topic}."),
            ));
        }
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM event_hooks WHERE user_id=$1")
        .bind(&user)
        .fetch_one(&app.db)
        .await?;
    if count >= MAX_HOOKS {
        return Err(Fail::denied("You can have up to 20 webhooks."));
    }
    let secret = format!("whsec_{}", sec::token());
    let id = profiles::new_id();
    sqlx::query(
        "INSERT INTO event_hooks(id,user_id,app_id,topics,url,secret) VALUES($1,$2,$3,$4,$5,$6)",
    )
    .bind(&id)
    .bind(&user)
    .bind(&client)
    .bind(&topics)
    .bind(&url)
    .bind(sec::seal(&app, "event-hook", &secret)?)
    .execute(&app.db)
    .await?;
    let Json(mut body) = hooks_of(&app, &user, client.as_deref()).await?;
    body["created"] = json!({"id": id, "secret": secret});
    Ok(Json(body))
}
/// DELETE /api/hooks/{id}
async fn delete_hook(
    State(app): State<App>,
    headers: HeaderMap,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let (user, client, _) = hook_owner(&app, &headers, &jar).await?;
    sqlx::query(
        "DELETE FROM event_hooks WHERE id=$1 AND user_id=$2 AND ($3::text IS NULL OR app_id=$3)",
    )
    .bind(&id)
    .bind(&user)
    .bind(&client)
    .execute(&app.db)
    .await?;
    hooks_of(&app, &user, client.as_deref()).await
}

type Due = (
    i64,
    String,
    Value,
    i32,
    String,
    String,
    String,
    Option<String>,
);
/// Removes webhooks registered while signed in (no app): they carry the account's private events
/// with no grant to revoke, so a password reset ends them here. App webhooks end with their grant.
pub(crate) async fn drop_own_hooks(db: &mut sqlx::PgConnection, user: &str) -> Res<()> {
    sqlx::query("DELETE FROM event_hooks WHERE user_id=$1 AND app_id IS NULL")
        .bind(user)
        .execute(db)
        .await?;
    Ok(())
}
/// Each hook's next due rows, then every person's first before anyone's second, so a backlog neither
/// fills a pass nor gets read whole.
pub const DUE: &str = "SELECT d.id,d.hook_id,d.payload,d.attempts,h.url,h.secret,h.user_id,h.app_id FROM (SELECT id,n FROM
            (SELECT q.id,row_number() OVER (PARTITION BY k.user_id ORDER BY q.id) n FROM event_hooks k CROSS JOIN LATERAL
                (SELECT id FROM hook_deliveries WHERE hook_id=k.id AND delivered_at IS NULL AND available_at<=now() ORDER BY available_at,id LIMIT 100) q WHERE k.disabled_at IS NULL) ranked
            WHERE n<=100 ORDER BY n,id LIMIT 500) r
        JOIN hook_deliveries d ON d.id=r.id JOIN event_hooks h ON h.id=d.hook_id ORDER BY r.n,d.id";
/// Deletes week-old deliveries, looking only at the oldest rows.
pub const EXPIRE: &str = "DELETE FROM hook_deliveries WHERE id=ANY(ARRAY(SELECT id FROM hook_deliveries ORDER BY id LIMIT 5000)) AND created_at<now()-interval '7 days'";
/// Sends due webhook deliveries (its own loop, beside board webhooks). Access is checked again at
/// send time: a revoked or suspended app removes its hooks, and a topic the person may no longer
/// receive (a moderator removed, a channel gone) is dropped. 50 failures in a row turn the hook
/// off and tell its owner.
pub async fn deliver_hooks(app: &App) -> Res<()> {
    let due: Vec<Due> = sqlx::query_as(DUE).fetch_all(&app.db).await?;
    let due = due.into_iter().map(|row| (row.6.clone(), row)).collect();
    boards::fan_out(due, |row| deliver_hook(app, row)).await;
    sqlx::query(EXPIRE).execute(&app.db).await?;
    Ok(())
}
async fn deliver_hook(
    app: &App,
    (id, hook, payload, attempts, url, sealed, user, client): Due,
) -> Res<()> {
    // Claimed just before sending, as board webhooks are; a hook turned off mid-pass sends no more.
    let claimed = sqlx::query("UPDATE hook_deliveries d SET available_at=now()+interval '30 seconds' FROM event_hooks h WHERE d.id=$1 AND h.id=d.hook_id AND h.disabled_at IS NULL AND d.delivered_at IS NULL AND d.available_at<=now()")
        .bind(id)
        .execute(&app.db)
        .await?
        .rows_affected();
    if claimed == 0 {
        return Ok(());
    }
    let scopes: Option<Vec<String>> = match &client {
        None => Some(vec!["events:private".into()]),
        Some(client) => sqlx::query_scalar("SELECT g.scopes FROM oauth_grants g JOIN dev_apps a ON a.id=g.app_id AND a.suspended_at IS NULL WHERE g.app_id=$1 AND g.user_id=$2 AND g.revoked_at IS NULL")
            .bind(client).bind(&user).fetch_optional(&app.db).await?,
    };
    let Some(scopes) = scopes else {
        sqlx::query("DELETE FROM event_hooks WHERE id=$1")
            .bind(&hook)
            .execute(&app.db)
            .await?;
        return Ok(());
    };
    let topic = payload["topic"].as_str().unwrap_or_default();
    if !allowed(app, topic, Some(&(user.clone(), scopes))).await? {
        sqlx::query("DELETE FROM hook_deliveries WHERE id=$1")
            .bind(id)
            .execute(&app.db)
            .await?;
        return Ok(());
    }
    let secret = sec::unseal(app, "event-hook", &sealed)?;
    let body = serde_json::to_vec(&payload).map_err(|_| Fail::internal())?;
    match boards::deliver(app, &url, &secret, &body).await {
        Ok(()) => {
            sqlx::query("UPDATE hook_deliveries SET delivered_at=now(), attempts=attempts+1, error=NULL WHERE id=$1")
                .bind(id).execute(&app.db).await?;
            sqlx::query("UPDATE event_hooks SET failures=0 WHERE id=$1 AND failures>0")
                .bind(&hook)
                .execute(&app.db)
                .await?;
        }
        Err(error) => {
            sqlx::query("UPDATE hook_deliveries SET attempts=$2, error=$3, available_at=CASE WHEN $2>=$4 THEN 'infinity' ELSE now()+make_interval(secs=>10*power(2,$2-1)) END WHERE id=$1")
                .bind(id).bind(attempts + 1).bind(&error).bind(HOOK_ATTEMPTS)
                .execute(&app.db).await?;
            let off: Option<bool> = sqlx::query_scalar("UPDATE event_hooks SET failures=failures+1, disabled_at=CASE WHEN failures+1>=$2 THEN now() END WHERE id=$1 AND disabled_at IS NULL RETURNING disabled_at IS NOT NULL")
                .bind(&hook).bind(HOOK_FAILURES).fetch_optional(&app.db).await?;
            if off == Some(true) {
                sqlx::query("INSERT INTO notifications(id,user_id,kind,channel_id,event_key,payload) VALUES(gen_random_uuid()::text,$1,'hook_disabled',$1,'hook_disabled:'||$2,
                    jsonb_build_object('title','A webhook was turned off','body','It failed 50 times in a row ('||$3||'). Fix the endpoint, then add it again.','url','/settings/developer')) ON CONFLICT DO NOTHING")
                    .bind(&user).bind(&hook).bind(&error).execute(&app.db).await?;
            }
        }
    }
    Ok(())
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/events", get(socket))
        .route("/api/hooks", get(list_hooks).post(create_hook))
        .route("/api/hooks/{id}", delete(delete_hook))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_closed_connection_frees_its_slot_and_its_entry() {
        let key = || "sv_test:-:192.0.2.1".to_string();
        let held: Vec<_> = (0..super::MAX_CONNECTIONS)
            .map(|_| super::slot(key()).ok().unwrap())
            .collect();
        assert!(super::slot(key()).is_err());
        drop(held);
        assert!(!super::CONNECTIONS.lock().unwrap().contains_key(&key()));
    }
}
