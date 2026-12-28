//! Chat over HTTP and a real WebSocket: permissions, validation, idempotency, rate limits,
//! block filtering and live fanout.
use super::Env;
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use futures_util::{SinkExt, StreamExt};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::{net::SocketAddr, time::Duration};
use sver::security as sec;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};
use tower::ServiceExt;

pub async fn person(e: &Env, id: &str, name: &str, verified: bool) -> String {
    sqlx::query("INSERT INTO users(id,email,username,email_verified,date_of_birth) VALUES($1,$2,$3,$4,'1990-01-01')")
        .bind(id).bind(format!("{id}@example.test")).bind(name).bind(verified)
        .execute(&e.app.db).await.unwrap();
    let token = sec::token();
    sqlx::query("INSERT INTO sessions(id,user_id,token_hash,auth_version,mfa_verified,user_agent) SELECT $1,id,$2,auth_version,false,'synthetic' FROM users WHERE id=$3")
        .bind(format!("{id}-session")).bind(sec::digest(&token)).bind(id).execute(&e.app.db).await.unwrap();
    token
}
pub async fn call(
    e: &Env,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .header("origin", &e.app.config.origin)
        .extension(ConnectInfo(
            "127.0.0.1:12345".parse::<SocketAddr>().unwrap(),
        ));
    if let Some(token) = token {
        request = request.header("cookie", format!("sver_dev={token}"));
    }
    // Its own task, as a server would run it: the handler's stack doesn't stack on the test's, which
    // is already deep in `exercise` (the lifecycle test overflowed a worker's stack without this).
    let response = tokio::spawn(
        sver::router(e.app.clone()).oneshot(request.body(Body::from(body.to_string())).unwrap()),
    )
    .await
    .unwrap()
    .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
pub fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
async fn say(e: &Env, token: &str, body: &str) -> (StatusCode, Value) {
    call(
        e,
        "POST",
        "/api/channels/streamer/chat",
        Some(token),
        json!({"id":id(),"body":body}),
    )
    .await
}
fn bodies(history: &Value) -> Vec<String> {
    history["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["body"].as_str().unwrap().to_string())
        .collect()
}
pub(super) async fn next_json(
    ws: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
) -> Value {
    let next = async {
        loop {
            // The server's keep-alive pings arrive between events.
            let frame = ws.next().await.unwrap().unwrap();
            if !frame.is_ping() {
                return frame;
            }
        }
    };
    let frame = tokio::time::timeout(Duration::from_secs(20), next)
        .await
        .expect("socket event");
    serde_json::from_str(frame.to_text().unwrap()).unwrap()
}

/// The next frame of this type, skipping others.
pub(super) async fn next_of(
    ws: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    kind: &str,
) -> Value {
    loop {
        let frame = next_json(ws).await;
        if frame["type"] == kind {
            return frame;
        }
    }
}

pub async fn exercise(e: &Env) {
    let chatter = person(e, "chat-user", "Chatter", true).await;
    let unverified = person(e, "chat-unverified", "Unverified", false).await;
    let watcher = person(e, "chat-watcher", "Watcher", true).await;

    let (status, history) = call(e, "GET", "/api/channels/streamer/chat", None, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(history["messages"], json!([]));
    assert_eq!(
        call(
            e,
            "GET",
            "/api/channels/nobody-here/chat",
            None,
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            e,
            "POST",
            "/api/channels/streamer/chat",
            None,
            json!({"id":id(),"body":"hi"})
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    let (status, denied) = say(e, &unverified, "hi").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(denied.to_string().contains("Verify your email"));

    // Validation: length, line breaks, control characters and the message ID.
    assert_eq!(
        say(e, &chatter, &"x".repeat(501)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(say(e, &chatter, "   ").await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        say(e, &chatter, "a\nb\nc\nd\ne\nf").await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        say(e, &chatter, "bell\u{7}").await.0,
        StatusCode::BAD_REQUEST
    );
    // Invisible characters could hide a banned word or reverse the line on screen; piled-up
    // accent marks draw over the lines around them.
    for body in [
        "bad\u{200B}word",
        "\u{202E}olleh",
        "z\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}",
    ] {
        assert_eq!(
            say(e, &chatter, body).await.0,
            StatusCode::BAD_REQUEST,
            "{body:?}"
        );
    }
    assert_eq!(
        call(
            e,
            "POST",
            "/api/channels/streamer/chat",
            Some(&chatter),
            json!({"id":"not-a-uuid","body":"hi"})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );

    // A retried send with the same ID returns the same message and stores it once.
    let message_id = id();
    let first = call(
        e,
        "POST",
        "/api/channels/streamer/chat",
        Some(&chatter),
        json!({"id":message_id,"body":"  <b>hello</b>  "}),
    )
    .await;
    assert_eq!(first.0, StatusCode::OK);
    assert_eq!(
        first.1["message"]["body"], "<b>hello</b>",
        "stored as plain text, trimmed"
    );
    assert_eq!(first.1["message"]["author"]["username"], "Chatter");
    assert!(first.1["message"]["author"].get("email").is_none());
    let retry = call(
        e,
        "POST",
        "/api/channels/streamer/chat",
        Some(&chatter),
        json!({"id":message_id,"body":"  <b>hello</b>  "}),
    )
    .await;
    assert_eq!(retry.1["message"]["seq"], first.1["message"]["seq"]);
    // Another author cannot reuse that ID.
    assert_eq!(
        call(
            e,
            "POST",
            "/api/channels/streamer/chat",
            Some(&watcher),
            json!({"id":message_id,"body":"mine"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );

    // Two sends per second per account.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(say(e, &chatter, &"y".repeat(500)).await.0, StatusCode::OK);
    // Keep this fixture's window open while real database requests run. A loaded runner
    // can take over a second for three sends; that must not masquerade as a limiter failure.
    e.sql("UPDATE rate_limits SET expires_at=now()+interval '1 minute' WHERE key='chat-second:chat-user'").await;
    assert_eq!(say(e, &chatter, "two").await.0, StatusCode::OK);
    assert_eq!(
        say(e, &chatter, "three").await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    e.sql("DELETE FROM rate_limits WHERE key='chat-second:chat-user'")
        .await;

    // Blocks: the watcher hides the chatter in their own view only; an owner block stops sending.
    e.sql("INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('chat-watcher','chat-user')")
        .await;
    let (_, watcher_view) = call(
        e,
        "GET",
        "/api/channels/streamer/chat",
        Some(&watcher),
        Value::Null,
    )
    .await;
    assert!(
        bodies(&watcher_view).is_empty(),
        "blocked author hidden for the blocker"
    );
    let (_, guest_view) = call(e, "GET", "/api/channels/streamer/chat", None, Value::Null).await;
    assert_eq!(bodies(&guest_view).len(), 3);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    e.sql("INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('stream-owner','chat-user')")
        .await;
    assert_eq!(
        say(e, &chatter, "after block").await.0,
        StatusCode::FORBIDDEN
    );
    e.sql("DELETE FROM user_blocks WHERE blocker_id='stream-owner'")
        .await;

    // The owner's messages carry the owner role.
    let (_, own) = e
        .request(
            "POST",
            "/api/channels/streamer/chat",
            json!({"id":id(),"body":"welcome"}),
            true,
            true,
            false,
        )
        .await;
    assert_eq!(own["message"]["role"], "owner");

    // WebSocket: origin check, snapshot, live fanout, sends over the socket, block filtering.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = sver::router(e.app.clone());
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    let connect = |token: Option<String>, origin: String| async move {
        let mut request = format!("ws://{address}/api/chat/ws?channel=streamer")
            .into_client_request()
            .unwrap();
        request
            .headers_mut()
            .insert("origin", origin.parse().unwrap());
        if let Some(token) = token {
            request
                .headers_mut()
                .insert("cookie", format!("sver_dev={token}").parse().unwrap());
        }
        tokio_tungstenite::connect_async(request).await
    };
    match connect(None, "https://evil.example".into()).await {
        Err(tungstenite::Error::Http(response)) => {
            assert_eq!(response.status(), StatusCode::FORBIDDEN)
        }
        other => panic!(
            "foreign origin must be refused, got {:?}",
            other.map(|_| ())
        ),
    }
    let origin = e.app.config.origin.clone();
    let (mut guest, _) = connect(None, origin.clone()).await.unwrap();
    let snapshot = next_json(&mut guest).await;
    assert_eq!(snapshot["type"], "snapshot");
    assert_eq!(snapshot["messages"].as_array().unwrap().len(), 4);
    let (mut blocker, _) = connect(Some(watcher.clone()), origin.clone())
        .await
        .unwrap();
    assert_eq!(
        next_json(&mut blocker).await["messages"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "only the owner's message"
    );
    let (mut sender, _) = connect(Some(chatter.clone()), origin).await.unwrap();
    next_json(&mut sender).await;

    let socket_id = id();
    sender
        .send(tungstenite::Message::Text(
            json!({"id":socket_id,"body":"over the socket"})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let mut acked = false;
    for _ in 0..2 {
        let event = next_json(&mut sender).await;
        if event["type"] == "ack" {
            assert_eq!(event["id"], socket_id);
            acked = true;
        }
    }
    assert!(acked, "sender receives an ack");
    let live = next_json(&mut guest).await;
    assert_eq!(
        (live["type"].as_str(), live["message"]["body"].as_str()),
        (Some("message"), Some("over the socket"))
    );
    // The blocker does not receive it; the next thing they see is the owner's next message.
    e.request(
        "POST",
        "/api/channels/streamer/chat",
        json!({"id":id(),"body":"owner again"}),
        true,
        true,
        false,
    )
    .await;
    assert_eq!(
        next_json(&mut blocker).await["message"]["body"],
        "owner again"
    );
    sender
        .send(tungstenite::Message::Text("not json".into()))
        .await
        .unwrap();
    // The owner's broadcast may arrive first; the malformed command still gets an error reply.
    let mut errored = false;
    for _ in 0..2 {
        errored |= next_json(&mut sender).await["type"] == "error";
    }
    assert!(errored, "malformed command is answered with an error");

    // A pin is read once for every socket, then filtered per viewer: the watcher blocks its author.
    let (status, pinned) = e
        .request(
            "PUT",
            "/api/channels/streamer/chat/pin",
            json!({"message_id":message_id}),
            true,
            true,
            false,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{pinned}");
    assert_eq!(pinned["pinned"]["id"], message_id.as_str());
    assert_eq!(
        next_of(&mut guest, "pin").await["pinned"]["id"],
        message_id.as_str()
    );
    assert!(next_of(&mut blocker, "pin").await["pinned"].is_null());
    e.request(
        "PUT",
        "/api/channels/streamer/chat/pin",
        json!({"message_id":null}),
        true,
        true,
        false,
    )
    .await;
    assert!(next_of(&mut guest, "pin").await["pinned"].is_null());

    // An emote change reaches every open socket from one shared catalog read.
    let reads = e.app.chat.rule_reads();
    e.app
        .chat
        .publish("stream-owner", None, 0, json!({"type":"emotes"}));
    for ws in [&mut guest, &mut blocker, &mut sender] {
        assert!(next_of(ws, "emotes").await["emotes"].is_array());
    }
    assert_eq!(
        e.app.chat.rule_reads() - reads,
        1,
        "three sockets share one read"
    );
    // A burst in another channel never wakes this channel's sockets or makes them fall behind.
    for _ in 0..5_000 {
        e.app
            .chat
            .publish("another-channel", None, 0, json!({"type":"board_input"}));
    }
    e.app.chat.publish(
        "stream-owner",
        None,
        0,
        json!({"type":"counters","counters":[]}),
    );
    assert!(next_of(&mut guest, "counters").await["counters"].is_array());

    // Blocking a moderator doesn't hide you from them: they still see the line, live and in
    // history, while an ordinary chatter you blocked doesn't.
    let troll = person(e, "chat-troll", "ChatTroll", true).await;
    let moderator = person(e, "chat-mod", "ChatMod", true).await;
    let plain = person(e, "chat-plain", "ChatPlain", true).await;
    e.sql("INSERT INTO channel_moderators(channel_id,user_id) VALUES('stream-owner','chat-mod')")
        .await;
    e.sql("INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('chat-troll','chat-mod'),('chat-troll','chat-plain')").await;
    let origin = e.app.config.origin.clone();
    let (mut moderating, _) = connect(Some(moderator.clone()), origin.clone())
        .await
        .unwrap();
    next_json(&mut moderating).await;
    let (mut ordinary, _) = connect(Some(plain.clone()), origin.clone()).await.unwrap();
    next_json(&mut ordinary).await;
    assert_eq!(say(e, &troll, "from the troll").await.0, StatusCode::OK);
    assert_eq!(
        next_json(&mut moderating).await["message"]["body"],
        "from the troll"
    );
    let read = |token: String| async move {
        bodies(
            &call(
                e,
                "GET",
                "/api/channels/streamer/chat",
                Some(&token),
                Value::Null,
            )
            .await
            .1,
        )
    };
    assert!(
        read(moderator.clone())
            .await
            .contains(&"from the troll".into())
    );
    assert!(!read(plain.clone()).await.contains(&"from the troll".into()));
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'chat-%'")
        .await;
    let posted = e
        .request(
            "POST",
            "/api/channels/streamer/chat",
            json!({"id":id(),"body":"owner once more"}),
            true,
            true,
            false,
        )
        .await;
    assert_eq!(posted.0, StatusCode::OK, "{}", posted.1);
    assert_eq!(
        next_json(&mut ordinary).await["message"]["body"],
        "owner once more",
        "the troll's line never reached the ordinary chatter"
    );

    // Lines say whether their author moderates now, not only the role they sent with.
    assert_eq!(say(e, &moderator, "mod line").await.0, StatusCode::OK);
    let line = || async {
        let (_, history) = call(e, "GET", "/api/channels/streamer/chat", None, Value::Null).await;
        let line = history["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["body"] == "mod line")
            .unwrap()
            .clone();
        (
            line["protected"].clone(),
            line["moderator"].clone(),
            line["editor"].clone(),
            line["role"].clone(),
        )
    };
    assert_eq!(
        line().await,
        (json!(true), json!(true), json!(false), json!("moderator"))
    );
    e.sql("DELETE FROM channel_moderators WHERE user_id='chat-mod'")
        .await;
    assert_eq!(
        line().await,
        (json!(false), json!(false), json!(false), json!("moderator"))
    );
    // An editor's lines carry the Editor badge, live, without making them protected.
    e.sql("INSERT INTO channel_editors(channel_id,user_id) VALUES('stream-owner','chat-mod')")
        .await;
    assert_eq!(
        line().await,
        (json!(false), json!(false), json!(true), json!("moderator"))
    );
    // A player card opened from this channel's chat shows the person's role here; only the
    // owner is the Broadcaster.
    let card = |path: &'static str| async move { call(e, "GET", path, None, Value::Null).await.1 };
    let editor_card = card("/api/users/ChatMod/card?channel=streamer").await;
    assert_eq!(
        editor_card["in_channel"],
        json!({"channel": "Streamer", "role": null, "editor": true, "vip": false, "sub": null, "loyalty": 0}),
        "{editor_card}"
    );
    // The loyalty rank they earned here shows on the card too.
    e.sql("INSERT INTO engagement(channel_id,user_id,balance,earned) VALUES('stream-owner','chat-mod',0,1000) ON CONFLICT(channel_id,user_id) DO UPDATE SET earned=1000")
        .await;
    let ranked = card("/api/users/ChatMod/card?channel=streamer").await;
    assert_eq!(ranked["in_channel"]["loyalty"], 2, "{ranked}");
    e.sql("DELETE FROM engagement WHERE user_id='chat-mod'")
        .await;
    let owner_card = card("/api/users/streamer/card?channel=streamer").await;
    assert_eq!(owner_card["in_channel"]["role"], "owner", "{owner_card}");
    assert!(card("/api/users/ChatMod/card").await["in_channel"].is_null());
    e.sql("DELETE FROM channel_editors WHERE user_id='chat-mod'")
        .await;

    // A slow-mode refusal says when to send again.
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'chat-%'")
        .await;
    e.sql("INSERT INTO chat_settings(channel_id,slow_mode_seconds) VALUES('stream-owner',30) ON CONFLICT(channel_id) DO UPDATE SET slow_mode_seconds=30").await;
    assert_eq!(say(e, &plain, "slow one").await.0, StatusCode::OK);
    let (status, slowed) = say(e, &plain, "slow two").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(slowed["retry"].as_u64().is_some_and(|s| s > 0), "{slowed}");

    // VIPs (docs/LIVE_STREAMS.md "VIPs"): a moderator makes the slowed chatter a VIP, who then
    // skips slow mode, the link block and subscribers-only chat, but not banned words. Ordinary
    // chatters can't hand it out, and it needs a verified account.
    // The general send cap still applies to VIPs, so it's cleared between bursts here; the
    // slow-mode turn from above is kept.
    let vip_path = "/api/channels/streamer/vips";
    assert_eq!(
        call(
            e,
            "POST",
            vip_path,
            Some(&plain),
            json!({"username":"ChatTroll"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    e.sql("INSERT INTO channel_moderators(channel_id,user_id) VALUES('stream-owner','chat-mod')")
        .await;
    assert_eq!(
        call(
            e,
            "POST",
            vip_path,
            Some(&moderator),
            json!({"username":"Unverified"})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let (status, added) = call(
        e,
        "POST",
        vip_path,
        Some(&moderator),
        json!({"username":"ChatPlain"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{added}");
    let (status, view) = call(
        e,
        "GET",
        "/api/channels/streamer/chat/moderation",
        Some(&moderator),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["vips"][0]["username"], "ChatPlain", "{view}");
    assert!(
        view["log"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["action"] == "add_vip")
    );
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'chat-second:%' OR key LIKE 'chat-ten:%'")
        .await;
    let (status, sent) = say(e, &plain, "vip skips slow mode").await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    e.sql("UPDATE chat_settings SET block_links=true, subs_only=true, banned_words='{zorp}' WHERE channel_id='stream-owner'").await;
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'chat-second:%' OR key LIKE 'chat-ten:%'")
        .await;
    assert_eq!(
        say(e, &plain, "vip link example.com").await.0,
        StatusCode::OK
    );
    assert_eq!(say(e, &plain, "zorp").await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        say(e, &troll, "troll in subs-only").await.0,
        StatusCode::FORBIDDEN
    );
    let (_, history) = call(e, "GET", "/api/channels/streamer/chat", None, Value::Null).await;
    let vip_line = history["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["body"] == "vip link example.com")
        .unwrap()
        .clone();
    assert_eq!(
        (vip_line["vip"].clone(), vip_line["protected"].clone()),
        (json!(true), json!(false)),
        "a VIP badge protects nobody"
    );
    let vip_card = card("/api/users/ChatPlain/card?channel=streamer").await;
    assert_eq!(vip_card["in_channel"]["vip"], true, "{vip_card}");
    // Removed, they're back under the rules.
    let removed = call(
        e,
        "DELETE",
        &format!("{vip_path}/ChatPlain"),
        Some(&moderator),
        Value::Null,
    )
    .await;
    assert_eq!(removed.0, StatusCode::OK, "{}", removed.1);
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'chat-second:%' OR key LIKE 'chat-ten:%'")
        .await;
    assert_eq!(
        say(e, &plain, "no longer a vip").await.0,
        StatusCode::FORBIDDEN
    );
    e.sql("UPDATE chat_settings SET slow_mode_seconds=0, block_links=false, subs_only=false, banned_words='{}' WHERE channel_id='stream-owner'").await;
    e.sql("DELETE FROM channel_moderators WHERE user_id='chat-mod'")
        .await;
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'chat-%'")
        .await;

    // MAGNet merged with this channel: its linked-platform lines stay in the channel's own chat.
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,ended_at,confirmed_live_at) VALUES('chat-hype-b','stream-owner','chat-hype-b',1,'ENDED','s','v','c',now(),now(),now(),now(),now())").await;
    e.sql("INSERT INTO magnet_lanes(id,current_broadcast,current_since) VALUES('chat-test','chat-hype-b',now())").await;
    let mut request = format!("ws://{address}/api/magnet/chat-test/ws")
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("origin", origin.parse().unwrap());
    let (mut hype, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    assert!(!next_json(&mut hype).await["merged_with"].is_null());
    e.app.chat.publish(
        "stream-owner",
        None,
        0,
        json!({"type":"message","message":{"id":id(),"body":"from twitch","outside":{"platform":"twitch"}}}),
    );
    e.app.chat.publish(
        "stream-owner",
        None,
        0,
        json!({"type":"message","message":{"id":id(),"body":"from here"}}),
    );
    assert_eq!(next_json(&mut hype).await["message"]["body"], "from here");
    drop(hype);
    e.sql("DELETE FROM magnet_lanes WHERE id='chat-test'").await;
    e.sql("DELETE FROM broadcasts WHERE id='chat-hype-b'").await;

    server.abort();
    e.sql("DELETE FROM user_blocks").await;
    e.sql("DELETE FROM chat_messages").await;
    // Later lifecycle checks update every user row, so leave only the stream owner behind.
    e.sql("DELETE FROM users WHERE id LIKE 'chat-%'").await;
}

/// Each stream starts with a fresh chat, for pages already open too, unless the channel keeps its
/// past chat (docs/LIVE_STREAMS.md, "Fresh chat each stream").
pub async fn fresh_each_stream(e: &Env, key: &str) {
    e.sql("DELETE FROM chat_messages WHERE channel_id='stream-owner'")
        .await;
    e.sql("DELETE FROM outside_chat_messages WHERE channel_id='stream-owner'")
        .await;
    // A new viewer for each line: one person may only send two a second.
    let line = |n: u8, body: &'static str| async move {
        let viewer = person(e, &format!("fresh-{n}"), &format!("FreshViewer{n}"), true).await;
        let (status, sent) = say(e, &viewer, body).await;
        assert_eq!(status, StatusCode::OK, "{sent}");
        sent["message"]["id"].clone()
    };
    let goes_live = |client: &'static str| async move {
        assert_eq!(e.hook(key, client, "publish").await, StatusCode::OK);
        for bytes in [1000, 2000] {
            e.publishing(key, client, bytes);
            sver::streams::tick(&e.app).await.unwrap();
        }
        assert_eq!(e.mine().await["broadcast"]["state"], "LIVE");
    };
    // The media server goes quiet, and the minute to reconnect (or to start) runs out.
    let ends = || async {
        e.fake.lock().unwrap().streams.clear();
        sver::streams::tick(&e.app).await.unwrap();
        e.sql(
            "UPDATE broadcasts SET reconnect_deadline=clock_timestamp() WHERE state='RECONNECTING'",
        )
        .await;
        e.sql("UPDATE broadcasts SET startup_deadline=clock_timestamp() WHERE state='STARTING'")
            .await;
        sver::streams::tick(&e.app).await.unwrap();
        assert_eq!(e.mine().await["broadcast"]["state"], "ENDED");
    };
    let shown = || async {
        bodies(
            &call(e, "GET", "/api/channels/streamer/chat", None, Value::Null)
                .await
                .1,
        )
    };
    let settings = |extra: Value| async move {
        let mut body = json!({"slow_mode_seconds":0,"block_links":false,"banned_words":[]});
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let (status, saved) = e
            .request(
                "PUT",
                "/api/channels/streamer/chat/settings",
                body,
                true,
                true,
                false,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        e.call("GET", "/api/channels/streamer/chat/moderation", Value::Null)
            .await["settings"]["keep_history"]
            .clone()
    };

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = sver::router(e.app.clone());
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    let mut request = format!("ws://{address}/api/chat/ws?channel=streamer")
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("origin", e.app.config.origin.parse().unwrap());

    // Chat from before the stream, with a pin and a line from a linked platform.
    let pinned = line(1, "from last time").await;
    e.sql("INSERT INTO outside_chat_messages(id,channel_id,platform,sender_id,sender_name,sender_login,body) VALUES('twitch:fresh','stream-owner','twitch','f1','Fresh','fresh','from Twitch last time')").await;
    let (status, _) = e
        .request(
            "PUT",
            "/api/channels/streamer/chat/pin",
            json!({"message_id":pinned}),
            true,
            true,
            false,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (mut open, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    let before = next_json(&mut open).await;
    assert_eq!(bodies(&before), ["from last time", "from Twitch last time"]);
    let earlier = before["starts_after"].as_i64().unwrap();

    // A new stream clears it, on pages already open too. The pin stays.
    goes_live("fresh-1").await;
    let fresh = next_of(&mut open, "snapshot").await;
    // Every later load says the same start, so a page that missed this frame clears too.
    let start = fresh["starts_after"].as_i64().unwrap();
    assert!(start > earlier, "a new stream starts later");
    let (_, read) = call(e, "GET", "/api/channels/streamer/chat", None, Value::Null).await;
    assert_eq!(read["starts_after"], start);
    assert_eq!(fresh["messages"], json!([]));
    assert_eq!(fresh["pinned"]["id"], pinned);
    assert!(fresh["emotes"].is_array());
    assert!(shown().await.is_empty());
    line(2, "hello stream").await;
    assert_eq!(
        next_of(&mut open, "message").await["message"]["body"],
        "hello stream"
    );
    assert_eq!(shown().await, ["hello stream"]);

    // A dropped connection that comes back is the same stream: its chat goes on.
    assert_eq!(e.hook(key, "fresh-1", "unpublish").await, StatusCode::OK);
    goes_live("fresh-2").await;
    line(3, "still here").await;
    loop {
        let frame = next_json(&mut open).await;
        assert_ne!(frame["type"], "snapshot", "a reconnect clears nothing");
        if frame["type"] == "message" {
            break;
        }
    }
    // Offline, and after a start that never went live, the last stream's chat is still there.
    ends().await;
    assert_eq!(shown().await, ["hello stream", "still here"]);
    assert_eq!(e.hook(key, "fresh-failed", "publish").await, StatusCode::OK);
    ends().await;
    assert_eq!(shown().await, ["hello stream", "still here"]);

    // Kept: everything from before shows again, and the next stream leaves open pages alone.
    assert_eq!(settings(json!({})).await, false, "fresh is the default");
    assert_eq!(settings(json!({"keep_history":true})).await, true);
    assert_eq!(settings(json!({})).await, true, "left out, it stays");
    let all = [
        "from last time",
        "from Twitch last time",
        "hello stream",
        "still here",
    ];
    assert_eq!(shown().await, all);
    let (_, read) = call(e, "GET", "/api/channels/streamer/chat", None, Value::Null).await;
    assert_eq!(read["starts_after"], 0, "nothing is left out");
    goes_live("fresh-3").await;
    assert_eq!(shown().await, all);
    line(4, "third stream").await;
    loop {
        let frame = next_json(&mut open).await;
        assert_ne!(frame["type"], "snapshot", "a kept chat isn't cleared");
        if frame["type"] == "message" {
            break;
        }
    }
    // Turned off again: only this stream's.
    assert_eq!(settings(json!({"keep_history":false})).await, false);
    assert_eq!(shown().await, ["third stream"]);

    ends().await;
    server.abort();
    e.sql("DELETE FROM chat_messages WHERE channel_id='stream-owner'")
        .await;
    e.sql("DELETE FROM outside_chat_messages WHERE id='twitch:fresh'")
        .await;
}
