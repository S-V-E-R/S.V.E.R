//! Module 7 CrowdSync, part 2: the integration gateway. Scoped tokens (shown once, revocable)
//! connect the OBS bridge and games; both receive board presses; only a game can send board
//! state back (labels, availability, goal progress), which viewers' presses respect.
use super::Env;
use super::chat::{call, id, next_json, person};
use axum::http::StatusCode;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::net::SocketAddr;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

const CHANNEL: &str = "/api/channels/gwowner/board";
type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn next(ws: &mut Socket, kind: &str) -> Value {
    loop {
        let message = next_json(ws).await;
        if message["type"] == kind {
            return message;
        }
    }
}
async fn say(ws: &mut Socket, message: Value) -> Value {
    ws.send(Message::Text(message.to_string().into()))
        .await
        .unwrap();
    loop {
        let reply = next_json(ws).await;
        if matches!(reply["type"].as_str(), Some("ack" | "error" | "pong")) {
            return reply;
        }
    }
}
async fn press(e: &Env, token: &str, control: &str, version: i64) -> StatusCode {
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'board%'")
        .await;
    call(
        e,
        "POST",
        &format!("{CHANNEL}/press"),
        Some(token),
        json!({"id": id(), "version": version, "control": control}),
    )
    .await
    .0
}

/// A press that returns the body (for balances and held presses).
async fn e_press(e: &Env, token: &str, control: &str) -> (StatusCode, Value, String) {
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'board%'")
        .await;
    let (_, view) = call(e, "GET", CHANNEL, Some(token), Value::Null).await;
    let press = id();
    let (status, body) = call(
        e,
        "POST",
        &format!("{CHANNEL}/press"),
        Some(token),
        json!({"id": press, "version": view["version"], "control": control}),
    )
    .await;
    (status, body, press)
}
/// The next `kind` message about one press.
async fn about(ws: &mut Socket, kind: &str, press: &str) -> Value {
    loop {
        let message = next(ws, kind).await;
        if message["id"] == press {
            return message;
        }
    }
}
/// What the viewer sees live: the first screen's name, the version and their balance.
async fn live_board(e: &Env, viewer: &str) -> (Value, i64, i64) {
    let (_, viewing) = call(e, "GET", CHANNEL, Some(viewer), Value::Null).await;
    (
        viewing["board"]["screens"][0]["name"].clone(),
        viewing["version"].as_i64().unwrap(),
        viewing["balance"].as_i64().unwrap(),
    )
}
/// Switches a connection's "May set my board".
async fn allow_define(e: &Env, owner: &str, id: String, on: bool) -> (StatusCode, Value) {
    let path = format!("/api/me/integrations/{id}");
    call(e, "PUT", &path, Some(owner), json!({"may_define": on})).await
}

pub async fn exercise(e: &Env) {
    let owner = person(e, "gw-owner", "GwOwner", true).await;
    let viewer = person(e, "gw-viewer", "GwViewer", true).await;
    let board = json!({"screens": [{"name": "Game", "controls": [
        {"id": "jump", "kind": "button", "label": "Jump"},
        {"id": "g", "kind": "goal", "label": "Coins", "target": 10, "cost": 0},
        {"id": "info", "kind": "label", "label": "Help the runner"},
        {"id": "boost", "kind": "button", "label": "Boost", "cost": 5, "confirm": true}
    ]}]});
    assert_eq!(
        call(
            e,
            "PUT",
            "/api/me/board/draft",
            Some(&owner),
            json!({"board": board})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            e,
            "POST",
            "/api/me/board/publish",
            Some(&owner),
            Value::Null
        )
        .await
        .0,
        StatusCode::OK
    );
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,alert_state) VALUES('gw-b','gw-owner','gw-b',1,'LIVE','s','v','c',now()-interval '3 minutes',now(),now(),'skipped')").await;
    e.sql("INSERT INTO playback_leases(broadcast_id,viewer_key,expires_at,level) VALUES('gw-b','u:gw-viewer',now()+interval '1 minute','counted')").await;

    // ---- Tokens: shown once, listed without their value ----
    let create = |kind: &'static str, name: &'static str| {
        call(
            e,
            "POST",
            "/api/me/integrations",
            Some(&owner),
            json!({"kind": kind, "name": name}),
        )
    };
    assert_eq!(create("robot", "x").await.0, StatusCode::BAD_REQUEST);
    let (status, made) = create("game", "Runner").await;
    assert_eq!(status, StatusCode::OK, "{made}");
    let game_token = made["token"].as_str().unwrap().to_string();
    assert!(game_token.starts_with("sver_g_"));
    let (_, made) = create("bridge", "Studio PC").await;
    let bridge_token = made["token"].as_str().unwrap().to_string();
    let (_, listed) = call(e, "GET", "/api/me/integrations", Some(&owner), Value::Null).await;
    assert_eq!(listed["tokens"].as_array().unwrap().len(), 2);
    assert!(
        !listed.to_string().contains(&game_token),
        "tokens are never listed"
    );
    assert!(
        listed["gateway"]
            .as_str()
            .unwrap()
            .ends_with("/api/integrations/ws")
    );

    // ---- Connecting: bearer header (native) or ?token= (browser games) ----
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
    let connect = |bearer: Option<String>, query: Option<String>| async move {
        let url = match query {
            Some(t) => format!("ws://{address}/api/integrations/ws?token={t}"),
            None => format!("ws://{address}/api/integrations/ws"),
        };
        let mut request = url.into_client_request().unwrap();
        if let Some(t) = bearer {
            request
                .headers_mut()
                .insert("authorization", format!("Bearer {t}").parse().unwrap());
        }
        tokio_tungstenite::connect_async(request).await
    };
    assert!(connect(None, None).await.is_err(), "a token is required");
    assert!(connect(Some("sver_g_wrong".into()), None).await.is_err());
    let (mut game, _) = connect(Some(game_token.clone()), None).await.unwrap();
    let hello = next(&mut game, "hello").await;
    assert_eq!(
        (&hello["kind"], &hello["channel"], &hello["version"]),
        (&json!("game"), &json!("GwOwner"), &json!(1))
    );
    assert_eq!(hello["board"]["screens"][0]["controls"][0]["id"], "jump");
    let (mut bridge, _) = connect(None, Some(bridge_token.clone())).await.unwrap();
    assert_eq!(next(&mut bridge, "hello").await["kind"], "bridge");

    // ---- A connected game holds the board at "Starting…" until it says ready ----
    assert_eq!(hello["starting"], true);
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(viewing["starting"], true);
    assert_eq!(press(e, &viewer, "jump", 1).await, StatusCode::CONFLICT);
    let reply = say(&mut bridge, json!({"type": "ready"})).await;
    assert_eq!(reply["type"], "error", "only the game says ready");
    assert_eq!(
        say(&mut game, json!({"type": "ready", "id": "r"})).await,
        json!({"type": "ack", "id": "r"})
    );

    // ---- Presses reach both ----
    assert_eq!(press(e, &viewer, "jump", 1).await, StatusCode::OK);
    for ws in [&mut game, &mut bridge] {
        let pressed = next(ws, "board_effect").await;
        assert_eq!(
            (&pressed["control"], &pressed["user"]["username"]),
            (&json!("jump"), &json!("GwViewer"))
        );
    }

    // ---- A game sets board state; viewers' presses respect it ----
    let state = json!({"type": "state", "id": 1, "controls": {"jump": {"disabled": true, "label": "Jump (cooling)"}, "g": {"progress": 7}}});
    assert_eq!(say(&mut game, state).await, json!({"type": "ack", "id": 1}));
    let changed = next(&mut bridge, "board_state").await;
    assert_eq!(
        (
            &changed["state"]["jump"]["disabled"],
            &changed["goals"]["g"]
        ),
        (&json!(true), &json!(7))
    );
    assert_eq!(
        press(e, &viewer, "jump", 1).await,
        StatusCode::CONFLICT,
        "unavailable"
    );
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(
        (&viewing["state"]["jump"]["label"], &viewing["goals"]["g"]),
        (&json!("Jump (cooling)"), &json!(7))
    );
    for (bad, why) in [
        (json!({"nope": {"disabled": true}}), "unknown control"),
        (json!({"g": {"progress": 11}}), "beyond the target"),
        (json!({"jump": {"progress": 1}}), "progress is for goals"),
        (json!({"jump": {"label": "x".repeat(41)}}), "label too long"),
        (json!({"jump": {"colour": "red"}}), "unknown field"),
    ] {
        let reply = say(&mut game, json!({"type": "state", "controls": bad})).await;
        assert_eq!(reply["type"], "error", "{why}");
    }
    let reply = say(
        &mut bridge,
        json!({"type": "state", "controls": {"jump": {"disabled": false}}}),
    )
    .await;
    assert_eq!(reply["type"], "error", "bridges can't change the board");
    let reply = say(
        &mut game,
        json!({"type": "state", "controls": {"jump": {"disabled": false, "label": null}}}),
    )
    .await;
    assert_eq!(reply["type"], "ack");
    assert_eq!(press(e, &viewer, "jump", 1).await, StatusCode::OK);
    assert_eq!(
        say(&mut game, json!({"type": "ping", "id": "p"})).await,
        json!({"type": "pong", "id": "p"})
    );

    // ---- Publishing a new version resends the board and clears game state ----
    let mut next_board = board;
    next_board["screens"][0]["name"] = json!("Game v2");
    call(
        e,
        "PUT",
        "/api/me/board/draft",
        Some(&owner),
        json!({"board": next_board}),
    )
    .await;
    say(
        &mut game,
        json!({"type": "state", "controls": {"jump": {"disabled": true}}}),
    )
    .await;
    call(
        e,
        "POST",
        "/api/me/board/publish",
        Some(&owner),
        Value::Null,
    )
    .await;
    let republished = next(&mut game, "board").await;
    assert_eq!(
        (&republished["version"], &republished["state"]),
        (&json!(2), &json!({}))
    );

    // ---- Game confirms: a press holds Valor until captured, released or 60 seconds pass ----
    // A fresh second of the 10-messages limit.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    e.sql("INSERT INTO engagement(channel_id,user_id,balance) VALUES('gw-owner','gw-viewer',100) ON CONFLICT(channel_id,user_id) DO UPDATE SET balance=100").await;
    let (status, held, first) = e_press(e, &viewer, "boost").await;
    assert_eq!(
        (status, &held["held"], &held["balance"]),
        (StatusCode::OK, &json!(true), &json!(95)),
        "{held}"
    );
    assert_eq!(
        about(&mut game, "board_effect", &first).await["confirm"],
        true
    );
    let capture = json!({"type": "capture", "press": first});
    let reply = say(&mut game, capture.clone()).await;
    assert_eq!(reply["type"], "ack", "{reply}");
    assert_eq!(
        say(&mut game, capture).await["type"],
        "ack",
        "repeating is harmless"
    );
    let reply = say(&mut game, json!({"type": "release", "press": first})).await;
    assert_eq!(reply["type"], "error", "already captured");
    let (_, before) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    let (_, held, second) = e_press(e, &viewer, "boost").await;
    assert_eq!(held["balance"], 90);
    assert_eq!(
        say(&mut bridge, json!({"type": "release", "press": second})).await["type"],
        "ack",
        "bridges confirm too"
    );
    let (_, after) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert!(before["last_press"]["boost"].is_string(), "{before}");
    assert_eq!(
        after["last_press"]["boost"], before["last_press"]["boost"],
        "a released press starts no cooldown in the viewer's panel"
    );
    assert_eq!(
        about(&mut game, "board_result", &second).await["outcome"],
        "released"
    );
    let (_, held, third) = e_press(e, &viewer, "boost").await;
    assert_eq!(held["balance"], 90);
    e.sql("UPDATE board_presses SET held_until=now()-interval '1 second' WHERE control_id='boost' AND outcome IS NULL").await;
    sver::boards::tick(&e.app).await.unwrap();
    assert_eq!(
        about(&mut game, "board_result", &third).await["outcome"],
        "released",
        "auto-released"
    );
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(viewing["balance"], 95, "refunds return the Valor");
    let mut bad = next_board.clone();
    bad["screens"][0]["controls"][0]["confirm"] = json!(true);
    bad["screens"][0]["controls"][0]["effect"] = json!("confetti");
    let (status, _) = call(
        e,
        "PUT",
        "/api/me/board/draft",
        Some(&owner),
        json!({"board": bad}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "the game plays the effect");

    // ---- Input cap: set by the game (or the streamer); over it, "Busy, try again" ----
    for bad in [json!(0), json!(101), json!("5")] {
        let reply = say(&mut game, json!({"type": "cap", "per_second": bad})).await;
        assert_eq!(reply["type"], "error", "cap {bad}");
    }
    assert_eq!(
        say(&mut game, json!({"type": "cap", "per_second": 1})).await["type"],
        "ack"
    );
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    let version = viewing["version"].as_i64().unwrap();
    assert_eq!(press(e, &viewer, "jump", version).await, StatusCode::OK);
    let (status, busy) = call(
        e,
        "POST",
        &format!("{CHANNEL}/press"),
        Some(&viewer),
        json!({"id": id(), "version": version, "control": "jump"}),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{busy}");
    assert!(busy.to_string().contains("Busy, try again."), "{busy}");
    let (status, _) = call(
        e,
        "PUT",
        "/api/me/board/settings",
        Some(&owner),
        json!({"moderators_run": false, "input_cap": 0}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, studio) = call(
        e,
        "PUT",
        "/api/me/board/settings",
        Some(&owner),
        json!({"moderators_run": false}),
    )
    .await;
    assert_eq!(
        (status, &studio["input_cap"]),
        (StatusCode::OK, &Value::Null),
        "the streamer clears it"
    );
    assert!(studio.get("typical_balance").is_some());

    // ---- Groups: a game shows each group one screen; others are refused ----
    let teams = json!({"screens": [
        {"name": "Red", "controls": [{"id": "jump", "kind": "button", "label": "Jump"}]},
        {"name": "Blue", "controls": [{"id": "dash", "kind": "button", "label": "Dash"}]}
    ]});
    call(
        e,
        "PUT",
        "/api/me/board/draft",
        Some(&owner),
        json!({"board": teams}),
    )
    .await;
    call(
        e,
        "POST",
        "/api/me/board/publish",
        Some(&owner),
        Value::Null,
    )
    .await;
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let groups =
        |by: Value, screens: Value| json!({"type": "groups", "by": by, "screens": screens});
    for (bad, why) in [
        (
            groups(json!("random"), json!(["Red"])),
            "a random split needs 2 screens",
        ),
        (
            groups(json!("users"), json!({"GwViewer": "Green"})),
            "unknown screen",
        ),
        (
            groups(json!("users"), json!({"nobody-here": "Red"})),
            "unknown viewer",
        ),
        (
            groups(json!("faction"), json!({"pirates": "Red"})),
            "unknown faction",
        ),
    ] {
        assert_eq!(say(&mut game, bad).await["type"], "error", "{why}");
    }
    assert_eq!(
        say(
            &mut game,
            groups(json!("users"), json!({"GwViewer": "Blue"}))
        )
        .await["type"],
        "ack"
    );
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(viewing["screen"], 1);
    assert_eq!(
        e_press(e, &viewer, "jump").await.0,
        StatusCode::FORBIDDEN,
        "another group's control"
    );
    assert_eq!(e_press(e, &viewer, "dash").await.0, StatusCode::OK);
    e.sql("INSERT INTO faction_members(user_id,faction,chosen_at,joined_at) VALUES('gw-viewer','glint',now(),now()) ON CONFLICT(user_id) DO UPDATE SET faction='glint'").await;
    assert_eq!(
        say(
            &mut game,
            groups(json!("faction"), json!({"glint": "Red", "myria": "Blue"}))
        )
        .await["type"],
        "ack"
    );
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(viewing["screen"], 0, "by faction");
    assert_eq!(
        say(&mut game, groups(json!("random"), json!(["Red", "Blue"]))).await["type"],
        "ack"
    );
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert!(viewing["screen"].is_u64(), "a random half");
    assert_eq!(
        say(&mut game, groups(Value::Null, Value::Null)).await["type"],
        "ack"
    );
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(viewing["screen"], Value::Null, "cleared");
    assert_eq!(e_press(e, &viewer, "jump").await.0, StatusCode::OK);
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;

    // ---- A game that vanishes without closing (a crash, an API restart) takes its state along ----
    let stuck = json!({"type": "state", "controls": {"jump": {"disabled": true}}});
    assert_eq!(say(&mut game, stuck).await["type"], "ack");
    assert_eq!(
        say(
            &mut game,
            groups(json!("users"), json!({"GwViewer": "Blue"}))
        )
        .await["type"],
        "ack"
    );
    assert_eq!(e_press(e, &viewer, "jump").await.0, StatusCode::FORBIDDEN);
    e.sql("UPDATE boards SET game_seen_at=now()-interval '2 minutes' WHERE channel_id='gw-owner'")
        .await;
    sver::boards::tick(&e.app).await.unwrap();
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(
        (&viewing["state"], &viewing["screen"]),
        (&json!({}), &Value::Null),
        "nothing the game set outlives it: {viewing}"
    );
    assert_eq!(e_press(e, &viewer, "jump").await.0, StatusCode::OK);
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;

    // ---- At most 10 messages a second ----
    for n in 0..12 {
        game.send(Message::Text(
            json!({"type": "ping", "id": n}).to_string().into(),
        ))
        .await
        .unwrap();
    }
    let (mut limited, mut replies) = (false, 0);
    while replies < 12 {
        let reply = next_json(&mut game).await;
        replies += usize::from(matches!(reply["type"].as_str(), Some("pong" | "error")));
        // The refusal names the message, so an SDK's request fails instead of waiting.
        limited |= reply["type"] == "error" && reply["id"].is_number();
    }
    assert!(limited, "message rate limit");

    // ---- Game-defined boards: off until the streamer allows that connection ----
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let own = json!({"screens": [{"name": "Runner", "controls": [
        {"id": "hop", "kind": "button", "label": "Hop", "cost": 5, "confirm": true},
        {"id": "coins", "kind": "goal", "label": "Coins", "target": 10}
    ]}]});
    let define = |board: &Value| json!({"type": "define", "id": "d", "name": "Crowd Runner", "board": board});
    let screen = || live_board(e, &viewer);
    let (_, version, balance) = screen().await;
    let refused = say(&mut game, define(&own)).await;
    assert_eq!(refused["type"], "error");
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("May set my board"),
        "{refused}"
    );
    assert_eq!(
        say(&mut bridge, define(&own)).await["type"],
        "error",
        "bridges never set the board"
    );
    let game_id = listed["tokens"][0]["id"].as_str().unwrap().to_string();
    let bridge_id = listed["tokens"][1]["id"].as_str().unwrap().to_string();
    let allow = |id: String, on: bool| allow_define(e, &owner, id, on);
    assert_eq!(listed["tokens"][0]["may_define"], false, "off by default");
    assert_eq!(
        allow(bridge_id, true).await.0,
        StatusCode::NOT_FOUND,
        "games only"
    );
    let (status, tokens) = allow(game_id.clone(), true).await;
    assert_eq!(
        (status, &tokens["tokens"][0]["may_define"]),
        (StatusCode::OK, &json!(true))
    );
    // Checked like a draft, without the channel's own Skills, and priced for this channel's viewers.
    let mut custom = own.clone();
    custom["screens"][0]["controls"][1]["effect"] = json!(format!("custom:{}", id()));
    let refused = say(&mut game, define(&custom)).await;
    assert!(
        refused["message"].as_str().unwrap().contains("Skills"),
        "{refused}"
    );
    let mut invalid = own.clone();
    invalid["screens"][0]["controls"][1]["target"] = Value::Null;
    assert_eq!(say(&mut game, define(&invalid)).await["type"], "error");
    for n in 1..=5 {
        person(e, &format!("gw-t{n}"), &format!("GwT{n}"), true).await;
    }
    e.sql("INSERT INTO engagement(channel_id,user_id,balance,last_watch_at) SELECT 'gw-owner',id,3,now() FROM users WHERE id LIKE 'gw-t%'").await;
    e.sql("UPDATE engagement SET last_watch_at=NULL, last_chat_at=NULL WHERE channel_id='gw-owner' AND user_id='gw-viewer'").await;
    let refused = say(&mut game, define(&own)).await;
    assert!(
        refused["message"].as_str().unwrap().contains("at most 3"),
        "a typical viewer here has 3: {refused}"
    );
    e.sql("UPDATE engagement SET balance=100 WHERE channel_id='gw-owner' AND user_id LIKE 'gw-t%'")
        .await;
    // Allowed: the game's board is live as a new version; the streamer's is saved aside.
    assert_eq!(
        say(&mut game, define(&own)).await,
        json!({"type": "ack", "id": "d", "version": version + 1})
    );
    assert_eq!(screen().await, (json!("Runner"), version + 1, balance));
    loop {
        let sent = next(&mut bridge, "board").await;
        if sent["version"] == version + 1 {
            assert_eq!(sent["board"]["screens"][0]["name"], "Runner");
            break;
        }
    }
    let (_, studio) = call(e, "GET", "/api/me/board", Some(&owner), Value::Null).await;
    assert_eq!(studio["set_by"], "Runner", "the connection's name");
    assert_eq!(
        studio["draft"]["screens"][0]["name"], "Red",
        "the draft is never touched"
    );
    assert_eq!(
        (
            &studio["library"][0]["name"],
            &studio["library"][0]["from_game"]
        ),
        (&json!("Crowd Runner"), &json!(true)),
        "kept in the library too"
    );
    let limited = say(&mut game, define(&own)).await;
    assert!(
        limited["message"].as_str().unwrap().contains("10 seconds"),
        "{limited}"
    );
    assert_eq!(
        call(
            e,
            "DELETE",
            "/api/me/board/publish",
            Some(&owner),
            Value::Null
        )
        .await
        .0,
        StatusCode::CONFLICT,
        "a game's board ends with \"Take it back\""
    );
    // "Take it back" restores the streamer's board as a new version, releases presses held on
    // the game's controls and switches the permission off.
    let (status, held, _) = e_press(e, &viewer, "hop").await;
    assert_eq!(
        (status, &held["held"], held["balance"].as_i64()),
        (StatusCode::OK, &json!(true), Some(balance - 5)),
        "{held}"
    );
    let (status, studio) = call(
        e,
        "POST",
        "/api/me/board/take-back",
        Some(&owner),
        Value::Null,
    )
    .await;
    assert_eq!((status, &studio["set_by"]), (StatusCode::OK, &Value::Null));
    assert_eq!(screen().await, (json!("Red"), version + 2, balance));
    let (_, tokens) = call(e, "GET", "/api/me/integrations", Some(&owner), Value::Null).await;
    assert_eq!(tokens["tokens"][0]["may_define"], false);
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    assert_eq!(say(&mut game, define(&own)).await["type"], "error");
    // Allowed again: the board comes back when the game stops checking in, or disconnects.
    allow(game_id.clone(), true).await;
    assert_eq!(say(&mut game, define(&own)).await["type"], "ack");
    assert_eq!(screen().await.0, "Runner");
    e.sql("UPDATE boards SET set_seen_at=now()-interval '2 minutes' WHERE channel_id='gw-owner'")
        .await;
    sver::boards::tick(&e.app).await.unwrap();
    assert_eq!(screen().await, (json!("Red"), version + 4, balance));
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'board-define%'")
        .await;
    assert_eq!(say(&mut game, define(&own)).await["type"], "ack");
    assert_eq!(screen().await.0, "Runner");
    game.close(None).await.unwrap();
    let mut back = screen().await;
    for _ in 0..50 {
        if back.0 == "Red" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        back = screen().await;
    }
    assert_eq!(
        (back.0, back.1),
        (json!("Red"), version + 6),
        "disconnected"
    );
    let logged: i64 = sqlx::query_scalar("SELECT count(*) FROM channel_moderation_log WHERE channel_id='gw-owner' AND action IN ('board_define','board_restore')")
        .fetch_one(&e.app.db)
        .await
        .unwrap();
    assert_eq!(logged, 6, "three boards set and three restored");
    // Switching the permission off while a game's board is live also brings the streamer's back.
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'board-define%'")
        .await;
    let (mut again, _) = connect(Some(game_token.clone()), None).await.unwrap();
    next(&mut again, "hello").await;
    assert_eq!(say(&mut again, define(&own)).await["type"], "ack");
    allow(game_id, false).await;
    assert_eq!(screen().await.0, "Red");
    drop(again);

    // ---- Revoking stops new connections ----
    let id = listed["tokens"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(
        call(
            e,
            "DELETE",
            &format!("/api/me/integrations/{id}"),
            Some(&owner),
            Value::Null
        )
        .await
        .0,
        StatusCode::OK
    );
    assert!(connect(Some(game_token), None).await.is_err(), "revoked");

    // ---- An app token with board:control and its client ID; S.V.E.R Desktop is the bridge ----
    e.sql("INSERT INTO oauth_grants(id,app_id,user_id,scopes) VALUES('gw-board','sver-desktop','gw-owner','{board:control}'),('gw-plain','sver-desktop','gw-viewer','{user:read}')").await;
    for (token, grant) in [("gw-app-board", "gw-board"), ("gw-app-plain", "gw-plain")] {
        e.sql(sqlx::AssertSqlSafe(format!("INSERT INTO oauth_tokens(token_hash,grant_id,kind,expires_at) VALUES('{}','{grant}','access',now()+interval '1 hour')", sver::security::digest(token)))).await;
    }
    let connect_as = |app: &'static str, token: &'static str| async move {
        let mut request = format!("ws://{address}/api/integrations/ws")
            .into_client_request()
            .unwrap();
        let headers = request.headers_mut();
        headers.insert("authorization", format!("Bearer {token}").parse().unwrap());
        headers.insert("sver-client-id", app.parse().unwrap());
        tokio_tungstenite::connect_async(request).await
    };
    let connect_app = |token: &'static str| connect_as("sver-desktop", token);
    assert!(
        connect_app("gw-app-plain").await.is_err(),
        "needs board:control"
    );
    assert!(
        connect(Some("gw-app-board".into()), None).await.is_err(),
        "and the client ID"
    );
    let (mut desktop, _) = connect_app("gw-app-board").await.unwrap();
    let hello = next(&mut desktop, "hello").await;
    assert_eq!(
        (&hello["kind"], &hello["channel"]),
        (&json!("bridge"), &json!("GwOwner"))
    );
    assert_eq!(
        say(&mut desktop, json!({"type": "ping", "id": 9})).await["type"],
        "pong"
    );

    // ---- S.V.E.R Desktop says when game control is on; open boards hear it, guests included ----
    let shown =
        || async { call(e, "GET", CHANNEL, None, Value::Null).await.1["game_control"].clone() };
    let mut page = format!("ws://{address}/api/chat/ws?channel=gwowner")
        .into_client_request()
        .unwrap();
    page.headers_mut()
        .insert("origin", e.app.config.origin.parse().unwrap());
    let (mut page, _) = tokio_tungstenite::connect_async(page).await.unwrap();
    next(&mut page, "snapshot").await;
    let on = json!({"type": "game_control", "id": 10, "on": true});
    let off = json!({"type": "game_control", "id": 11, "on": false});
    assert_eq!(shown().await, false);
    let (mut other_bridge, _) = connect(Some(bridge_token.clone()), None).await.unwrap();
    next(&mut other_bridge, "hello").await;
    assert_eq!(
        say(&mut other_bridge, on.clone()).await["type"],
        "error",
        "only S.V.E.R Desktop"
    );
    e.sql("INSERT INTO dev_apps(id,owner_id,name,redirect_uris) VALUES('gw-other-app','gw-owner','Other app',ARRAY['https://app.example.test/callback'])").await;
    e.sql("INSERT INTO oauth_grants(id,app_id,user_id,scopes) VALUES('gw-other','gw-other-app','gw-owner','{board:control}')").await;
    e.sql(sqlx::AssertSqlSafe(format!("INSERT INTO oauth_tokens(token_hash,grant_id,kind,expires_at) VALUES('{}','gw-other','access',now()+interval '1 hour')", sver::security::digest("gw-app-other")))).await;
    let (mut other_app, _) = connect_as("gw-other-app", "gw-app-other").await.unwrap();
    next(&mut other_app, "hello").await;
    assert_eq!(
        say(&mut other_app, on.clone()).await["type"],
        "error",
        "nor another app"
    );
    drop(other_app);
    e.sql("DELETE FROM dev_apps WHERE id='gw-other-app'").await;
    for wrong in [json!("yes"), Value::Null] {
        let reply = say(&mut desktop, json!({"type": "game_control", "on": wrong})).await;
        assert_eq!(reply["type"], "error");
    }
    assert_eq!(shown().await, false);
    assert_eq!(say(&mut desktop, on.clone()).await["type"], "ack");
    assert_eq!(next(&mut page, "game_control").await["on"], true);
    assert_eq!(shown().await, true);
    // Saying it again tells nobody twice: the next event is the "off".
    assert_eq!(say(&mut desktop, on.clone()).await["type"], "ack");
    assert_eq!(say(&mut desktop, off.clone()).await["type"], "ack");
    assert_eq!(next(&mut page, "game_control").await["on"], false);
    assert_eq!(shown().await, false);
    // Desktop on two PCs: it is on while either says so, whatever the other one does.
    say(&mut desktop, on.clone()).await;
    assert_eq!(next(&mut page, "game_control").await["on"], true);
    let (mut again, _) = connect_app("gw-app-board").await.unwrap();
    next(&mut again, "hello").await;
    assert_eq!(
        shown().await,
        true,
        "the idle one connecting changes nothing"
    );
    assert_eq!(say(&mut again, on.clone()).await["type"], "ack");
    assert_eq!(say(&mut again, off.clone()).await["type"], "ack");
    assert_eq!(shown().await, true, "nor does turning its own off");
    assert_eq!(say(&mut again, on.clone()).await["type"], "ack");
    desktop.close(None).await.unwrap();
    while let Some(Ok(_)) = desktop.next().await {}
    assert_eq!(shown().await, true);
    // Closed, or gone without a goodbye: it goes off by itself.
    drop(again);
    assert_eq!(next(&mut page, "game_control").await["on"], false);
    assert_eq!(shown().await, false);
    drop(page);
    drop(other_bridge);

    e.sql("UPDATE oauth_grants SET revoked_at=now() WHERE id='gw-board'")
        .await;
    assert!(connect_app("gw-app-board").await.is_err(), "grant removed");
    drop(game);
    drop(bridge);
    server.abort();
    e.sql("UPDATE broadcasts SET state='ENDED',started_at=now()-interval '30 days',ended_at=now()-interval '30 days',end_reason='test',reconnect_deadline=NULL WHERE id='gw-b'").await;
}
