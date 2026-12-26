//! Module 7 CrowdSync, phase 1: a streamer builds a board, tests it safely and publishes it; only
//! verified viewers on a counted or trusted lease of the live broadcast can press; presses spend
//! Engagement Valor once (idempotent retries) under cooldowns, limits, audiences, goals, channel
//! rules, board blocks, the panic switch and rate limits; effects reach chat sockets and the OBS
//! overlay; webhooks leave through the outbox, signed, with retries.
use super::Env;
use super::chat::{call, id, next_json, person};
use axum::http::StatusCode;
use serde_json::{Value, json};
use std::net::SocketAddr;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const CHANNEL: &str = "/api/channels/bdowner/board";
type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// A press with fresh rate-limit budgets (the rate limits have their own check below).
async fn press(e: &Env, token: &str, body: Value) -> (StatusCode, Value) {
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'board%'")
        .await;
    raw_press(e, token, body).await
}
async fn raw_press(e: &Env, token: &str, body: Value) -> (StatusCode, Value) {
    call(e, "POST", &format!("{CHANNEL}/press"), Some(token), body).await
}
fn hit(control: &str) -> Value {
    json!({"id": id(), "version": 1, "control": control})
}
async fn balance(e: &Env, user: &str) -> i64 {
    sqlx::query_scalar("SELECT coalesce((SELECT balance FROM engagement WHERE channel_id='bd-owner' AND user_id=$1),0)")
        .bind(user).fetch_one(&e.app.db).await.unwrap()
}
async fn count(e: &Env, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(&e.app.db).await.unwrap()
}
/// The next socket message of `kind`, skipping others.
async fn until(ws: &mut Socket, kind: &str) -> Value {
    loop {
        let message = next_json(ws).await;
        if message["type"] == kind {
            return message;
        }
    }
}

pub async fn exercise(e: &Env) {
    let owner = person(e, "bd-owner", "BdOwner", true).await;
    let viewer = person(e, "bd-viewer", "BdViewer", true).await;
    let excluded = person(e, "bd-excluded", "BdExcluded", true).await;
    let unverified = person(e, "bd-unverified", "BdUnverified", false).await;
    let moderator = person(e, "bd-mod", "BdMod", true).await;

    // ---- Studio: templates, validation, drafts, checklist, publish ----
    let (status, me) = call(e, "GET", "/api/me/board", Some(&owner), Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["templates"].as_array().unwrap().len(), 5);
    assert_eq!(me["checklist"][0]["ok"], false);
    let draft = |board: Value| {
        call(
            e,
            "PUT",
            "/api/me/board/draft",
            Some(&owner),
            json!({"board": board}),
        )
    };
    let bad = json!({"screens": [{"name": "Main", "controls": [{"id": "s", "kind": "joystick", "label": "Move", "cost": 5}]}]});
    assert_eq!(
        draft(bad).await.0,
        StatusCode::BAD_REQUEST,
        "joysticks are free"
    );
    let unknown = json!({"screens": [{"name": "Main", "controls": [{"id": "x", "kind": "button", "label": "X", "sound": "airhorn"}]}]});
    assert_eq!(
        draft(unknown).await.0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "unknown fields"
    );
    // Button styles come from fixed lists.
    for (field, value) in [("color", "pink"), ("icon", "skull"), ("color", "")] {
        let mut styled = json!({"screens": [{"name": "Main", "controls": [{"id": "x", "kind": "button", "label": "X"}]}]});
        styled["screens"][0]["controls"][0][field] = json!(value);
        let (status, body) = draft(styled).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{field} {value}: {body}");
    }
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
        StatusCode::BAD_REQUEST,
        "nothing to publish"
    );
    let board = json!({"screens": [{"name": "Main", "controls": [
        {"id": "boom", "kind": "button", "label": "Boom", "cost": 50, "cooldown_seconds": 60, "effect": "confetti", "color": "ember", "icon": "heart"},
        {"id": "free", "kind": "button", "label": "Free", "per_stream_limit": 2, "effect": "hearts"},
        {"id": "goal", "kind": "goal", "label": "Goal", "cost": 10, "target": 25, "effect": "fireworks", "width": 4},
        {"id": "say", "kind": "text", "label": "Say", "effect": "spotlight"},
        {"id": "subs", "kind": "button", "label": "Subs", "audience": "subscribers"},
        {"id": "fans", "kind": "button", "label": "Fans", "audience": "followers"},
        {"id": "about", "kind": "label", "label": "Have fun"},
        {"id": "stick", "kind": "joystick", "label": "Move"}
    ]}]});
    let (status, saved) = draft(board.clone()).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["version"], 0);
    assert_eq!(me["colors"].as_array().unwrap().len(), 4);
    assert!(me["icons"].as_array().unwrap().contains(&json!("heart")));
    let boom = &saved["draft"]["screens"][0]["controls"][0];
    assert_eq!(
        (&boom["color"], &boom["icon"]),
        (&json!("ember"), &json!("heart"))
    );
    let plain = &saved["draft"]["screens"][0]["controls"][1];
    assert!(
        plain.get("color").is_none() && plain.get("icon").is_none(),
        "no style by default"
    );
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(viewing["board"], Value::Null, "drafts are never live");
    let (status, published) = call(
        e,
        "POST",
        "/api/me/board/publish",
        Some(&owner),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(published["version"], 1);
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(
        viewing["board"]["screens"][0]["controls"][0]["color"], "ember",
        "viewers get the style"
    );
    assert_eq!(
        viewing["board"]["screens"][0]["controls"][0]["icon"],
        "heart"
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
        StatusCode::BAD_REQUEST,
        "no changes since the last publish"
    );
    // Test mode plays the effect without charging or recording anything.
    let (status, tested) = call(
        e,
        "POST",
        "/api/me/board/test",
        Some(&owner),
        json!({"control": "boom"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(tested["effect"]["test"], true);
    assert_eq!(tested["effect"]["effect"], "confetti");

    // ---- Webhook settings ----
    let settings = |body: Value| call(e, "PUT", "/api/me/board/settings", Some(&owner), body);
    assert_eq!(
        settings(json!({"moderators_run": false, "webhook_url": "ftp://example.test/x"}))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let hook = format!("{}/hook", e.app.config.stripe.api_url);
    let (status, set) = settings(json!({"moderators_run": false, "webhook_url": hook})).await;
    assert_eq!(status, StatusCode::OK, "{set}");
    let secret = set["webhook_secret"].as_str().unwrap().to_string();
    assert!(secret.starts_with("whsec_"));
    let (_, again) = settings(json!({"moderators_run": false, "webhook_url": hook})).await;
    assert_eq!(
        again["webhook_secret"],
        Value::Null,
        "an unchanged webhook keeps its secret"
    );

    // ---- Who can press ----
    assert_eq!(
        press(e, &viewer, hit("boom")).await.0,
        StatusCode::CONFLICT,
        "only while live"
    );
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,alert_state) VALUES('bd-b','bd-owner','bd-b',1,'LIVE','s','v','c',now()-interval '10 minutes',now(),now(),'skipped')").await;
    assert_eq!(
        press(e, &viewer, hit("boom")).await.0,
        StatusCode::FORBIDDEN,
        "watch first"
    );
    e.sql("INSERT INTO playback_leases(broadcast_id,viewer_key,expires_at,level) VALUES('bd-b','u:bd-viewer',now()+interval '1 minute','counted'),('bd-b','u:bd-excluded',now()+interval '1 minute','excluded'),('bd-b','u:bd-unverified',now()+interval '1 minute','trusted'),('bd-b','u:bd-mod',now()+interval '1 minute','trusted')").await;
    assert_eq!(
        press(e, &excluded, hit("free")).await.0,
        StatusCode::FORBIDDEN,
        "excluded sessions"
    );
    assert_eq!(
        press(e, &unverified, hit("free")).await.0,
        StatusCode::FORBIDDEN,
        "unverified"
    );
    assert_eq!(
        press(e, &owner, hit("free")).await.0,
        StatusCode::BAD_REQUEST,
        "owners use test mode"
    );
    let (status, _) = call(e, "POST", &format!("{CHANNEL}/press"), None, hit("free")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "guests");
    assert_eq!(
        press(e, &viewer, hit("about")).await.0,
        StatusCode::NOT_FOUND,
        "labels"
    );
    let mut stale = hit("free");
    stale["version"] = json!(0);
    assert_eq!(
        press(e, &viewer, stale).await.0,
        StatusCode::CONFLICT,
        "stale version"
    );

    // Effects reach open chats, with stream time.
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
    let open = |path: String| {
        let origin = e.app.config.origin.clone();
        async move {
            let mut request = format!("ws://{address}{path}")
                .into_client_request()
                .unwrap();
            request
                .headers_mut()
                .insert("origin", origin.parse().unwrap());
            tokio_tungstenite::connect_async(request).await
        }
    };
    let (mut chat, _) = open("/api/chat/ws?channel=bdowner".into()).await.unwrap();
    until(&mut chat, "snapshot").await;

    // Engagement Valor: charged once per press, retries are free, cooldowns hold.
    assert_eq!(
        press(e, &viewer, hit("boom")).await.0,
        StatusCode::CONFLICT,
        "can't afford"
    );
    e.sql("INSERT INTO engagement(channel_id,user_id,balance,earned) VALUES('bd-owner','bd-viewer',500,500)").await;
    let first = hit("boom");
    let (status, pressed) = press(e, &viewer, first.clone()).await;
    assert_eq!(status, StatusCode::OK, "{pressed}");
    assert_eq!(pressed["balance"], 450);
    let effect = until(&mut chat, "board_effect").await;
    assert_eq!(effect["effect"], "confetti");
    assert_eq!(effect["user"]["username"], "BdViewer");
    assert!(effect["stream_ms"].as_i64().unwrap() >= 600_000, "{effect}");
    assert_eq!(effect["overlay"], false);
    let (status, repeat) = press(e, &viewer, first).await;
    assert_eq!((status, &repeat["repeat"]), (StatusCode::OK, &json!(true)));
    assert_eq!(
        balance(e, "bd-viewer").await,
        450,
        "a retry is charged once"
    );
    let (status, cooling) = press(e, &viewer, hit("boom")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{cooling}");
    // A per-stream limit counts everyone.
    assert_eq!(press(e, &viewer, hit("free")).await.0, StatusCode::OK);
    assert_eq!(press(e, &moderator, hit("free")).await.0, StatusCode::OK);
    assert_eq!(
        press(e, &viewer, hit("free")).await.0,
        StatusCode::CONFLICT,
        "stream limit"
    );
    // A goal fills (each press adds its cost) and then closes.
    for expected in [10, 20, 25] {
        let (status, goal) = press(e, &viewer, hit("goal")).await;
        assert_eq!(status, StatusCode::OK, "{goal}");
        assert_eq!(goal["goal"]["progress"], expected);
    }
    assert_eq!(
        press(e, &viewer, hit("goal")).await.0,
        StatusCode::CONFLICT,
        "goal complete"
    );
    assert_eq!(balance(e, "bd-viewer").await, 420);
    // Text inputs follow the channel's chat rules.
    let say = |text: &str| json!({"id": id(), "version": 1, "control": "say", "text": text});
    assert_eq!(press(e, &viewer, say(" ")).await.0, StatusCode::BAD_REQUEST);
    e.sql("INSERT INTO chat_settings(channel_id,banned_words) VALUES('bd-owner','{badword}')")
        .await;
    assert_eq!(
        press(e, &viewer, say("a badword here")).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        press(e, &viewer, say("hello stream")).await.0,
        StatusCode::OK
    );
    let (status, refused) = press(e, &viewer, say("hello\u{202e}stream")).await;
    assert_eq!(
        (status, &refused["field"]),
        (StatusCode::BAD_REQUEST, &json!("text"))
    );
    // Earlier presses' effects are still queued on the socket; find this one.
    let said = loop {
        let effect = until(&mut chat, "board_effect").await;
        if effect["control"] == "say" {
            break effect;
        }
    };
    assert_eq!(said["text"], "hello stream");
    // Audiences.
    assert_eq!(
        press(e, &viewer, hit("subs")).await.0,
        StatusCode::FORBIDDEN
    );
    e.sql("INSERT INTO channel_subs(channel_id,user_id,tier,paid_through,months) VALUES('bd-owner','bd-viewer',1,now()+interval '1 month',1)").await;
    assert_eq!(press(e, &viewer, hit("subs")).await.0, StatusCode::OK);
    assert_eq!(
        press(e, &viewer, hit("fans")).await.0,
        StatusCode::FORBIDDEN
    );
    e.sql("INSERT INTO follows(follower_id,following_id) VALUES('bd-viewer','bd-owner')")
        .await;
    assert_eq!(press(e, &viewer, hit("fans")).await.0, StatusCode::OK);

    // Joystick: free, bounded input, relayed (not stored), at most 10 a second.
    let stick = |x: f64| json!({"id": id(), "version": 1, "control": "stick", "x": x, "y": 0.0});
    assert_eq!(
        press(e, &viewer, stick(2.0)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(press(e, &viewer, stick(0.5)).await.0, StatusCode::OK);
    assert_eq!(until(&mut chat, "board_input").await["x"], 0.5);
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'board%'")
        .await;
    // A viewer already at 10 moves this second is refused (set directly, so a slow test machine
    // can't spread the moves past the one-second window).
    e.sql("INSERT INTO rate_limits(key,count,expires_at) VALUES('board-joy:bd-viewer',10,now()+interval '1 minute')")
        .await;
    assert_eq!(
        raw_press(e, &viewer, stick(0.1)).await.0,
        StatusCode::TOO_MANY_REQUESTS,
        "joystick rate limit"
    );
    // The press rate limit across all controls.
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'board%'")
        .await;
    let mut limited = 0;
    for _ in 0..12 {
        if raw_press(e, &viewer, hit("boom")).await.0 == StatusCode::TOO_MANY_REQUESTS {
            limited += 1;
        }
    }
    assert!(limited >= 1, "press rate limit");

    // Channel rules, board blocks and the panic switch.
    e.sql("INSERT INTO channel_restrictions(channel_id,user_id,kind,until) VALUES('bd-owner','bd-viewer','timeout',now()+interval '5 minutes')").await;
    assert_eq!(
        press(e, &viewer, hit("subs")).await.0,
        StatusCode::FORBIDDEN,
        "timed out"
    );
    e.sql("DELETE FROM channel_restrictions WHERE user_id='bd-viewer'")
        .await;
    e.sql("INSERT INTO channel_moderators(channel_id,user_id) VALUES('bd-owner','bd-mod')")
        .await;
    let blocks = format!("{CHANNEL}/blocks/BdViewer");
    assert_eq!(
        call(e, "PUT", &blocks, Some(&moderator), Value::Null)
            .await
            .0,
        StatusCode::FORBIDDEN,
        "moderators run the board only when allowed"
    );
    assert_eq!(
        call(e, "PUT", &blocks, Some(&owner), Value::Null).await.0,
        StatusCode::OK
    );
    assert_eq!(
        press(e, &viewer, hit("subs")).await.0,
        StatusCode::FORBIDDEN,
        "blocked"
    );
    let (_, run) = call(e, "GET", CHANNEL, Some(&owner), Value::Null).await;
    assert_eq!(
        (&run["can_run"], &run["blocks"]),
        (&json!(true), &json!(["BdViewer"]))
    );
    assert_eq!(
        call(e, "DELETE", &blocks, Some(&owner), Value::Null)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            e,
            "PUT",
            &format!("{CHANNEL}/blocks/BdMod"),
            Some(&owner),
            Value::Null
        )
        .await
        .0,
        StatusCode::FORBIDDEN,
        "moderators can't be blocked"
    );
    settings(json!({"moderators_run": true, "webhook_url": hook})).await;
    let disabled = format!("{CHANNEL}/disabled");
    let panic = |on: bool| {
        call(
            e,
            "PUT",
            &disabled,
            Some(&moderator),
            json!({"disabled": on}),
        )
    };
    assert_eq!(panic(true).await.0, StatusCode::OK);
    until(&mut chat, "board").await;
    assert_eq!(
        press(e, &viewer, hit("subs")).await.0,
        StatusCode::CONFLICT,
        "paused"
    );
    assert_eq!(panic(false).await.0, StatusCode::OK);
    assert_eq!(
        count(e, "SELECT count(*) FROM channel_moderation_log WHERE channel_id='bd-owner' AND action IN ('board_block','board_unblock','board_disable','board_enable')").await,
        4
    );

    // ---- Webhooks: every recorded press is in the outbox, delivered signed. ----
    let presses = count(
        e,
        "SELECT count(*) FROM board_presses WHERE channel_id='bd-owner'",
    )
    .await;
    assert_eq!(
        presses, 9,
        "joystick moves and refused presses aren't recorded"
    );
    assert_eq!(
        count(e, "SELECT count(*) FROM outbox WHERE channel_id='bd-owner'").await,
        presses
    );
    // The same presses are live events on the public board topic.
    assert_eq!(
        count(e, "SELECT count(*) FROM events WHERE topic='channel:bdowner:board' AND data->>'type'='press'").await,
        presses
    );
    // Two passes at once still send each delivery once.
    let (one, two) = tokio::join!(
        sver::boards::deliver_due(&e.app),
        sver::boards::deliver_due(&e.app)
    );
    one.and(two).unwrap();
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM outbox WHERE channel_id='bd-owner' AND delivered_at IS NULL"
        )
        .await,
        0
    );
    {
        let fake = e.fake.lock().unwrap();
        assert_eq!(fake.hooks.len() as i64, presses);
        let now = chrono::Utc::now().timestamp();
        for (signature, body) in &fake.hooks {
            assert!(sver::stripe::verify(
                &secret,
                signature,
                body.as_bytes(),
                now
            ));
            assert_eq!(
                serde_json::from_str::<Value>(body).unwrap()["type"],
                "board.press"
            );
        }
    }
    // A failing endpoint is retried later, not lost.
    e.fake.lock().unwrap().hook_fail = true;
    assert_eq!(press(e, &viewer, hit("subs")).await.0, StatusCode::OK);
    sver::boards::deliver_due(&e.app).await.unwrap();
    let (attempts, waiting): (i32, bool) = sqlx::query_as("SELECT attempts, available_at>now() FROM outbox WHERE channel_id='bd-owner' AND delivered_at IS NULL")
        .fetch_one(&e.app.db).await.unwrap();
    assert_eq!((attempts, waiting), (1, true));
    e.fake.lock().unwrap().hook_fail = false;
    e.sql(
        "UPDATE outbox SET available_at=now() WHERE channel_id='bd-owner' AND delivered_at IS NULL",
    )
    .await;
    sver::boards::deliver_due(&e.app).await.unwrap();
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM outbox WHERE channel_id='bd-owner' AND delivered_at IS NULL"
        )
        .await,
        0
    );

    // Another channel's endpoint that never answers doesn't hold up this one's deliveries, which
    // go out in order; it gets one try a pass, however long its backlog.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    sqlx::query("INSERT INTO boards(channel_id,draft,webhook_url,webhook_secret) VALUES('bd-mod','{}',$1,$2)")
        .bind(format!("http://{}/hook", silent.local_addr().unwrap()))
        .bind(sver::security::seal(&e.app, "board-webhook", "whsec_fake").ok().unwrap())
        .execute(&e.app.db).await.unwrap();
    e.sql("INSERT INTO outbox(channel_id,kind,payload) SELECT 'bd-mod','webhook','{}' FROM generate_series(1,3)")
        .await;
    e.sql("INSERT INTO outbox(channel_id,kind,payload) SELECT 'bd-owner','webhook',to_jsonb(n) FROM generate_series(1,3) n")
        .await;
    e.fake.lock().unwrap().hooks.clear();
    let (pass, early) = tokio::join!(sver::boards::deliver_due(&e.app), async {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        let fake = e.fake.lock().unwrap();
        fake.hooks.iter().map(|h| h.1.clone()).collect::<Vec<_>>()
    });
    pass.unwrap();
    assert_eq!(early, ["1", "2", "3"]);
    assert_eq!(
        count(
            e,
            "SELECT sum(attempts) FROM outbox WHERE channel_id='bd-mod'"
        )
        .await,
        1
    );
    drop(silent);
    e.sql("DELETE FROM boards WHERE channel_id='bd-mod'").await;
    e.sql("DELETE FROM outbox WHERE channel_id='bd-mod'").await;

    // ---- OBS overlay: a private token, effects only; pages then leave effects to it. ----
    assert!(
        open("/api/boards/overlay/ws?token=wrong".into())
            .await
            .is_err()
    );
    let (_, overlay) = call(
        e,
        "POST",
        "/api/me/board/overlay",
        Some(&owner),
        Value::Null,
    )
    .await;
    let token = overlay["url"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    let (mut obs, _) = open(format!("/api/boards/overlay/ws?token={token}"))
        .await
        .unwrap();
    // The overlay counts once its socket has checked in, a moment after it opens.
    let mut viewing = Value::Null;
    for _ in 0..50 {
        viewing = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await.1;
        if viewing["overlay"] == true {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(viewing["overlay"], true, "{viewing}");
    assert_eq!(viewing["goals"]["goal"], 25);
    e.sql("DELETE FROM board_presses WHERE control_id='subs'")
        .await;
    assert_eq!(press(e, &viewer, hit("subs")).await.0, StatusCode::OK);
    let shown = until(&mut obs, "board_effect").await;
    assert_eq!(
        (&shown["control"], &shown["overlay"]),
        (&json!("subs"), &json!(true))
    );
    // Test mode reaches the overlay too.
    call(
        e,
        "POST",
        "/api/me/board/test",
        Some(&owner),
        json!({"control": "goal"}),
    )
    .await;
    assert_eq!(until(&mut obs, "board_effect").await["test"], true);
    drop(obs);
    // Publishing a new version starts goals over.
    let mut next = board;
    next["screens"][0]["name"] = json!("Main v2");
    draft(next).await;
    call(
        e,
        "POST",
        "/api/me/board/publish",
        Some(&owner),
        Value::Null,
    )
    .await;
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(
        (&viewing["version"], &viewing["goals"]),
        (&json!(2), &json!({}))
    );

    // ---- Library: saved boards beside the draft; nothing in it is live ----
    let (_, me) = call(e, "GET", "/api/me/board", Some(&owner), Value::Null).await;
    let saved = me["draft"].clone();
    assert_eq!(me["library"], json!([]));
    let keep = |name: String, board: Value| {
        call(
            e,
            "POST",
            "/api/me/board/library",
            Some(&owner),
            json!({"name": name, "board": board}),
        )
    };
    let bad = json!({"screens": [{"name": "Main", "controls": [{"id": "s", "kind": "joystick", "label": "Move", "cost": 5}]}]});
    assert_eq!(
        keep("Bad".into(), bad.clone()).await.0,
        StatusCode::BAD_REQUEST,
        "checked like any save"
    );
    assert_eq!(
        keep(" ".into(), saved.clone()).await.0,
        StatusCode::BAD_REQUEST,
        "needs a name"
    );
    let (status, me) = keep("Party".into(), saved.clone()).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    let (_, me) = keep("party".into(), saved.clone()).await;
    assert_eq!(
        me["library"].as_array().unwrap().len(),
        1,
        "the same name replaces the entry"
    );
    let party = me["library"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(me["library"][0]["from_game"], false);
    for n in 2..=20 {
        assert_eq!(
            keep(format!("Board {n}"), saved.clone()).await.0,
            StatusCode::OK
        );
    }
    assert_eq!(
        keep("One too many".into(), saved.clone()).await.0,
        StatusCode::CONFLICT,
        "up to 20"
    );
    // Loading replaces the draft and leaves the live board alone.
    let other = json!({"screens": [{"name": "Other", "controls": [{"id": "x", "kind": "button", "label": "X"}]}]});
    assert_eq!(draft(other).await.0, StatusCode::OK);
    let load = format!("/api/me/board/library/{party}/load");
    assert_eq!(
        call(e, "POST", &load, Some(&viewer), Value::Null).await.0,
        StatusCode::NOT_FOUND,
        "someone else's board"
    );
    let (status, me) = call(e, "POST", &load, Some(&owner), Value::Null).await;
    assert_eq!(
        (status, &me["draft"], &me["changed"], &me["version"]),
        (StatusCode::OK, &saved, &json!([]), &json!(2))
    );
    let remove = format!("/api/me/board/library/{party}");
    let (status, me) = call(e, "DELETE", &remove, Some(&owner), Value::Null).await;
    assert_eq!(
        (status, me["library"].as_array().unwrap().len()),
        (StatusCode::OK, 19)
    );
    assert_eq!(
        call(e, "DELETE", &remove, Some(&owner), Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // ---- Import: a board file becomes the draft; another channel's Skills become "none" ----
    let import = |file: Value| call(e, "POST", "/api/me/board/import", Some(&owner), file);
    let theirs = json!({"screens": [{"name": "Shared", "controls": [
        {"id": "a", "kind": "button", "label": "Theirs", "effect": format!("custom:{}", id())},
        {"id": "b", "kind": "button", "label": "Ours", "effect": "confetti"}
    ]}]});
    let (status, me) =
        import(json!({"sver_board": 1, "name": "Shared", "board": theirs.clone()})).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["changed"], json!(["Theirs"]));
    assert_eq!(
        (
            &me["draft"]["screens"][0]["controls"][0]["effect"],
            &me["draft"]["screens"][0]["controls"][1]["effect"]
        ),
        (&json!("none"), &json!("confetti"))
    );
    for (file, why) in [
        (
            json!({"sver_board": 2, "name": "x", "board": theirs}),
            "a newer format",
        ),
        (
            json!({"sver_board": 1, "name": "x", "board": bad}),
            "checked like any save",
        ),
        (
            json!({"sver_board": 1, "name": "x", "board": {"hello": 1}}),
            "not a board",
        ),
    ] {
        assert_eq!(import(file).await.0, StatusCode::BAD_REQUEST, "{why}");
    }
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(viewing["version"], 2, "none of that touched the live board");

    // ---- Taking the board down, and the starter board ----
    let take_down = || {
        call(
            e,
            "DELETE",
            "/api/me/board/publish",
            Some(&owner),
            Value::Null,
        )
    };
    let (status, off) = take_down().await;
    assert_eq!(status, StatusCode::OK, "{off}");
    assert_eq!(off["published"], Value::Null);
    assert!(
        !off["draft"]["screens"][0]["controls"]
            .as_array()
            .unwrap()
            .is_empty(),
        "the draft stays"
    );
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(viewing["board"], Value::Null, "viewers no longer see it");
    let gone = json!({"id": id(), "version": 2, "control": "free"});
    assert_eq!(
        press(e, &viewer, gone).await.0,
        StatusCode::NOT_FOUND,
        "nothing left to press"
    );
    assert_eq!(
        take_down().await.0,
        StatusCode::CONFLICT,
        "already taken down"
    );
    // Studio's one click is a save and a publish of the first template.
    let starter = me["templates"][0]["board"].clone();
    assert_eq!(draft(starter.clone()).await.0, StatusCode::OK);
    let (status, on) = call(
        e,
        "POST",
        "/api/me/board/publish",
        Some(&owner),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{on}");
    let (_, viewing) = call(e, "GET", CHANNEL, Some(&viewer), Value::Null).await;
    assert_eq!(viewing["board"], starter, "viewers get the starter board");
    assert!(
        starter["screens"][0]["controls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["cost"] == 0),
        "a first press is free"
    );
    drop(chat);
    // End the synthetic broadcast outside discovery's 14-day "recently live" window.
    e.sql("UPDATE broadcasts SET state='ENDED',started_at=now()-interval '30 days',ended_at=now()-interval '30 days',end_reason='test',reconnect_deadline=NULL WHERE id='bd-b'").await;
    server.abort();
}
