//! Go-live alerts: fan-out once per broadcast, the 6-hour throttle, who never gets alerts,
//! per-channel and per-method opt-outs, the notifications list, one-click email unsubscribe,
//! stale push cleanup and 30-day retention.
use super::Env;
use super::chat::{call, person};
use std::sync::{Arc, Mutex};

use axum::{
    Json,
    body::Body,
    http::{HeaderMap, Request, StatusCode},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sver::security as sec;
use tower::ServiceExt;

async fn count(e: &Env, query: &'static str) -> i64 {
    sqlx::query_scalar(query)
        .fetch_one(&e.app.db)
        .await
        .unwrap()
}
async fn go_live(e: &Env, id: &'static str, state: &'static str, started: &'static str) {
    start(e, "al-owner", id, state, started).await;
}
pub async fn start(e: &Env, owner: &str, id: &str, state: &str, started: &str) {
    sqlx::query("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline) VALUES($1,$4,$1,1,$2,'s','v','c',now()-$3::interval,now(),now())")
        .bind(id).bind(state).bind(started).bind(owner).execute(&e.app.db).await.unwrap();
}
pub async fn end(e: &Env, id: &str) {
    sqlx::query("UPDATE broadcasts SET state='ENDED',ended_at=now(),end_reason='test' WHERE id=$1")
        .bind(id)
        .execute(&e.app.db)
        .await
        .unwrap();
}
async fn staff_titles(e: &Env) -> Vec<String> {
    sqlx::query_scalar("SELECT payload->>'title' FROM staff_push_jobs WHERE subscription_id='al-staff-sub' ORDER BY created_at")
        .fetch_all(&e.app.db).await.unwrap()
}
async fn fan_out(e: &Env) {
    sver::alerts::fan_out(&e.app).await.unwrap();
}

/// A stand-in for Expo's push service, with an app that sends to it: the messages it was sent, the
/// app, and the server to stop.
pub async fn fake_expo(
    e: &Env,
) -> (
    Arc<Mutex<Vec<Value>>>,
    sver::App,
    tokio::task::JoinHandle<()>,
) {
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let capture = seen.clone();
    let router = axum::Router::new().route(
        "/push",
        axum::routing::post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let capture = capture.clone();
            async move {
                let authorized = headers
                    .get("authorization")
                    .and_then(|value| value.to_str().ok())
                    == Some("Bearer synthetic-expo-access-token");
                if !authorized {
                    return (StatusCode::UNAUTHORIZED, Json(json!({"error": "unauthorized"})));
                }
                let data: Vec<Value> = body.as_array().unwrap().iter().map(|message| {
                    capture.lock().unwrap().push(message.clone());
                    if message["to"].as_str().unwrap_or("").contains("DEADTOKEN") {
                        json!({"status":"error","message":"not registered","details":{"error":"DeviceNotRegistered"}})
                    } else {
                        json!({"status":"ok","id":"synthetic-ticket"})
                    }
                }).collect();
                (StatusCode::OK, Json(json!({"data": data})))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut config = (*e.app.config).clone();
    config.expo_access_token = "synthetic-expo-access-token".into();
    config.expo_push_url = format!("http://{address}/push");
    let sender = sver::App::new(e.app.db.clone(), config).await.unwrap();
    (seen, sender, server)
}

pub async fn exercise(e: &Env) {
    person(e, "al-owner", "AlertOwner", true).await;
    let fan = person(e, "al-a", "AlertFanA", true).await;
    let quiet = person(e, "al-b", "AlertFanB", true).await;
    let mailer = person(e, "al-c", "AlertFanC", true).await;
    let unverified = person(e, "al-d", "AlertFanD", false).await;
    for (id, name) in [
        ("al-e", "AlertFanE"),
        ("al-f", "AlertFanF"),
        ("al-g", "AlertFanG"),
    ] {
        person(e, id, name, true).await;
    }
    for fan in ["al-a", "al-b", "al-c", "al-d", "al-e", "al-f", "al-g"] {
        sqlx::query("INSERT INTO follows(follower_id,following_id) VALUES($1,'al-owner')")
            .bind(fan)
            .execute(&e.app.db)
            .await
            .unwrap();
    }
    // Never alerted: blocked by the owner, banned from the channel, deleted, unverified.
    e.sql("INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('al-owner','al-e')")
        .await;
    e.sql(
        "INSERT INTO channel_restrictions(channel_id,user_id,kind) VALUES('al-owner','al-f','ban')",
    )
    .await;
    e.sql("UPDATE users SET deleted_at=now() WHERE id='al-g'")
        .await;

    // Per-channel opt-out without unfollowing; only followers can toggle it.
    let (status, body) = call(
        e,
        "PATCH",
        "/api/channels/AlertOwner/follow",
        Some(&quiet),
        json!({"alerts":false}),
    )
    .await;
    assert_eq!(
        (status, body["alerts"].clone()),
        (StatusCode::OK, json!(false))
    );
    let stranger = person(e, "al-h", "AlertFanH", true).await;
    assert_eq!(
        call(
            e,
            "PATCH",
            "/api/channels/AlertOwner/follow",
            Some(&stranger),
            json!({"alerts":false})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // Defaults: in-site, push and email all on. Email needs a verified address, so it shows off
    // until then, and saving other switches before verifying keeps the default for later.
    let (status, settings) = call(
        e,
        "GET",
        "/api/me/notifications/settings",
        Some(&mailer),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (&settings["site"], &settings["push"], &settings["email"]),
        (&json!(true), &json!(true), &json!(true))
    );
    let (status, settings) = call(
        e,
        "GET",
        "/api/me/notifications/settings",
        Some(&unverified),
        Value::Null,
    )
    .await;
    assert_eq!(
        (status, &settings["email"]),
        (StatusCode::OK, &json!(false))
    );
    let (status, settings) = call(
        e,
        "PUT",
        "/api/me/notifications/settings",
        Some(&unverified),
        json!({"site":true,"push":false,"email":false}),
    )
    .await;
    assert_eq!(
        (status, &settings["push"], &settings["email"]),
        (StatusCode::OK, &json!(false), &json!(false))
    );
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM notification_settings WHERE user_id='al-d' AND email AND NOT push"
        )
        .await,
        1,
        "an unverified save keeps email on for after verification"
    );
    let (status, settings) = call(
        e,
        "PUT",
        "/api/me/notifications/settings",
        Some(&mailer),
        json!({"site":false,"push":true,"email":true}),
    )
    .await;
    assert_eq!((status, &settings["email"]), (StatusCode::OK, &json!(true)));
    assert_eq!(
        call(
            e,
            "PUT",
            "/api/me/notifications/settings",
            Some(&unverified),
            json!({"site":true,"push":true,"email":true})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // A push subscription for the default fan (never contacted: delivery has no key here).
    e.sql(
        "INSERT INTO push_subscriptions(id,user_id,subscription) VALUES('al-push','al-a','sealed')",
    )
    .await;
    // Phone tokens. al-b muted the channel, al-j turned push off, al-h does not follow.
    let held = person(e, "al-j", "AlertFanJ", true).await;
    sqlx::query("INSERT INTO follows(follower_id,following_id) VALUES('al-j','al-owner')")
        .execute(&e.app.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO notification_settings(user_id,site,push,email) VALUES('al-j',false,false,false)")
        .execute(&e.app.db)
        .await
        .unwrap();
    let token_a = "ExponentPushToken[alertfana000000000001]";
    let token_b = "ExponentPushToken[alertfanb000000000001]";
    assert_eq!(
        call(
            e,
            "POST",
            "/api/me/push/expo",
            None,
            json!({"token": token_a})
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            e,
            "POST",
            "/api/me/push/expo",
            Some(&fan),
            json!({"token": "https://evil.example/push"})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            e,
            "POST",
            "/api/me/push/expo",
            Some(&quiet),
            json!({"token": token_a})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            e,
            "POST",
            "/api/me/push/expo",
            Some(&fan),
            json!({"token": token_a})
        )
        .await
        .0,
        StatusCode::OK,
        "the same phone moves to the account that registers it"
    );
    assert_eq!(
        count(e, "SELECT count(*) FROM expo_devices WHERE user_id='al-a'").await,
        1
    );
    assert_eq!(
        count(e, "SELECT count(*) FROM expo_devices WHERE user_id='al-b'").await,
        0
    );
    assert_eq!(
        call(
            e,
            "POST",
            "/api/me/push/expo",
            Some(&quiet),
            json!({"token": token_b})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            e,
            "POST",
            "/api/me/push/expo",
            Some(&held),
            json!({"token": "ExponentPushToken[alertfanj000000000001]"})
        )
        .await
        .0,
        StatusCode::OK
    );
    for n in 0..10 {
        assert_eq!(
            call(
                e,
                "POST",
                "/api/me/push/expo",
                Some(&stranger),
                json!({"token": format!("ExponentPushToken[alertfanh{n:02}0000000001]")})
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    assert_eq!(
        call(
            e,
            "POST",
            "/api/me/push/expo",
            Some(&stranger),
            json!({"token": "ExponentPushToken[alertfanh110000000001]"})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let (_, phone) = call(
        e,
        "GET",
        "/api/me/notifications/settings",
        Some(&fan),
        Value::Null,
    )
    .await;
    assert_eq!(phone["expo_devices"], 1);

    // Staff hear by staff push and email about a channel's first stream, even with others live.
    person(e, "al-staff", "AlertStaff", true).await;
    e.sql("INSERT INTO staff_roles(user_id,role) VALUES('al-staff','admin')")
        .await;
    e.sql("INSERT INTO staff_push_subscriptions(id,user_id,subscription) VALUES('al-staff-sub','al-staff','sealed')").await;

    // STARTING sends nothing; reaching LIVE fans out once.
    go_live(e, "al-1", "STARTING", "1 hour").await;
    fan_out(e).await;
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM notifications WHERE channel_id='al-owner'"
        )
        .await,
        0
    );
    e.sql("UPDATE broadcasts SET state='LIVE' WHERE id='al-1'")
        .await;
    fan_out(e).await;
    let recipients: Vec<String> =
        sqlx::query_scalar("SELECT user_id FROM notifications WHERE broadcast_id='al-1'")
            .fetch_all(&e.app.db)
            .await
            .unwrap();
    assert_eq!(
        recipients,
        vec!["al-a".to_string()],
        "eligible followers with in-site on"
    );
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM push_jobs WHERE broadcast_id='al-1'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM expo_push_jobs WHERE broadcast_id='al-1'"
        )
        .await,
        1,
        "only the follower with push on and a phone"
    );
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM expo_push_jobs j JOIN expo_devices d ON d.id=j.device_id WHERE d.user_id IN ('al-b','al-j','al-h')"
        )
        .await,
        0
    );
    assert_eq!(
        count(e, "SELECT count(*) FROM mail_jobs WHERE user_id='al-c'").await,
        1
    );
    assert_eq!(
        count(e, "SELECT count(*) FROM mail_jobs WHERE user_id='al-a'").await,
        1,
        "email is on for a follower who never changed settings"
    );
    assert_eq!(count(e, "SELECT count(*) FROM mail_jobs WHERE user_id IN ('al-b','al-d','al-e','al-f','al-g','al-owner')").await, 0);
    assert_eq!(staff_titles(e).await, vec!["First stream: AlertOwner"]);
    assert_eq!(
        count(e, "SELECT count(*) FROM mail_jobs WHERE user_id='al-staff' AND expires_at>now()+interval '20 hours'").await,
        1,
        "a first-stream email to staff keeps for a day"
    );
    // A reconnect keeps the same broadcast, so nothing more is sent.
    e.sql("UPDATE broadcasts SET state='RECONNECTING',reconnect_deadline=now()+interval '60 seconds' WHERE id='al-1'").await;
    e.sql("UPDATE broadcasts SET state='LIVE',reconnect_deadline=NULL WHERE id='al-1'")
        .await;
    fan_out(e).await;
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM notifications WHERE channel_id='al-owner'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM expo_push_jobs WHERE broadcast_id='al-1'"
        )
        .await,
        1,
        "a reconnect does not queue the phone again"
    );
    assert_eq!(
        count(e, "SELECT count(*) FROM mail_jobs WHERE user_id='al-c'").await,
        1
    );

    // Within 6 hours of the last alert a new broadcast is throttled; after that it alerts again.
    end(e, "al-1").await;
    // Only S.V.E.R Plays is live: streams left live by earlier checks are set aside until below.
    let aside: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT id,alert_state FROM broadcasts WHERE state IN ('LIVE','RECONNECTING')",
    )
    .fetch_all(&e.app.db)
    .await
    .unwrap();
    e.sql("UPDATE broadcasts SET alert_state='skipped' WHERE state IN ('LIVE','RECONNECTING')")
        .await;
    person(e, "al-plays", "AlertPlays", true).await;
    e.sql("INSERT INTO plays_runtime(channel_id,game,bridge_hash) VALUES('al-plays','Synthetic game',repeat('0',64))").await;
    start(e, "al-plays", "al-p", "LIVE", "0 seconds").await;
    fan_out(e).await;
    assert_eq!(
        staff_titles(e).await,
        vec!["First stream: AlertOwner"],
        "Plays itself never alerts staff"
    );
    go_live(e, "al-2", "LIVE", "0 seconds").await;
    fan_out(e).await;
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM broadcasts WHERE id='al-2' AND alert_state='throttled'"
        )
        .await,
        1
    );
    assert_eq!(
        staff_titles(e).await,
        vec!["First stream: AlertOwner", "AlertOwner is live"],
        "staff hear about a channel live alone with Plays, throttled or not"
    );
    assert_eq!(
        count(e, "SELECT count(*) FROM mail_jobs WHERE user_id='al-staff'").await,
        1,
        "a repeat go-live is a push only, never another staff email"
    );
    // With another creator live, staff hear only about a first stream or a return after 30 days.
    // A dropped stream reconnects through STARTING and still counts as live.
    e.sql("UPDATE broadcasts SET state='STARTING' WHERE id='al-2'")
        .await;
    person(e, "al-other", "AlertOther", true).await;
    // Staff who follow the channel get one email each time: the staff one, or else the follower one.
    e.sql("INSERT INTO follows(follower_id,following_id) VALUES('al-staff','al-other')")
        .await;
    let mails = async || -> (i64, i64) {
        sqlx::query_as("SELECT count(*) FILTER (WHERE NOT bulk),count(*) FILTER (WHERE bulk) FROM mail_jobs WHERE user_id='al-staff'")
            .fetch_one(&e.app.db).await.unwrap()
    };
    for (id, away, expected) in [
        ("al-o1", "0 days", Some("First stream: AlertOther")),
        ("al-o2", "7 hours", None),
        ("al-o3", "31 days", Some("Back after a break: AlertOther")),
    ] {
        sqlx::query("UPDATE broadcasts SET started_at=started_at-$1::interval,ended_at=ended_at-$1::interval WHERE owner_id='al-other'")
            .bind(away).execute(&e.app.db).await.unwrap();
        let before = staff_titles(e).await.len();
        let (staff, follower) = mails().await;
        start(e, "al-other", id, "LIVE", "0 seconds").await;
        fan_out(e).await;
        let titles = staff_titles(e).await;
        assert_eq!(
            titles[before..],
            expected.into_iter().collect::<Vec<_>>(),
            "{id}"
        );
        assert_eq!(
            mails().await,
            (
                staff + i64::from(expected.is_some()),
                follower + i64::from(expected.is_none())
            ),
            "{id}: one email, staff or follower"
        );
        end(e, id).await;
    }
    end(e, "al-p").await;
    e.sql("DELETE FROM plays_runtime").await;
    for (id, state) in aside {
        sqlx::query("UPDATE broadcasts SET alert_state=$2 WHERE id=$1")
            .bind(id)
            .bind(state)
            .execute(&e.app.db)
            .await
            .unwrap();
    }
    e.sql("DELETE FROM staff_roles WHERE user_id='al-staff'")
        .await;
    end(e, "al-2").await;
    e.sql(
        "UPDATE broadcasts SET started_at=started_at-interval '7 hours' WHERE owner_id='al-owner'",
    )
    .await;
    go_live(e, "al-3", "LIVE", "0 seconds").await;
    fan_out(e).await;
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM notifications WHERE broadcast_id='al-3'"
        )
        .await,
        1
    );
    // A broadcast that ends before reaching LIVE never alerts.
    end(e, "al-3").await;
    go_live(e, "al-x", "STARTING", "0 seconds").await;
    end(e, "al-x").await;
    fan_out(e).await;
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM broadcasts WHERE id='al-x' AND alert_state='skipped'"
        )
        .await,
        1
    );
    e.sql("UPDATE broadcasts SET state='LIVE',ended_at=NULL,end_reason=NULL WHERE id='al-3'")
        .await;

    // The list, the bell count and mark-as-read.
    let (status, list) = call(e, "GET", "/api/me/notifications", Some(&fan), Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["unread"], 2);
    assert_eq!(list["items"][0]["channel"]["username"], "AlertOwner");
    assert_eq!(list["items"][0]["live"], true);
    assert_eq!(list["items"][1]["live"], false);
    let (_, alerts) = call(e, "GET", "/api/me/alerts", Some(&fan), Value::Null).await;
    assert_eq!(alerts["notifications"], 2);
    call(
        e,
        "POST",
        "/api/me/notifications/read",
        Some(&fan),
        Value::Null,
    )
    .await;
    let (_, alerts) = call(e, "GET", "/api/me/alerts", Some(&fan), Value::Null).await;
    assert_eq!(alerts["notifications"], 0);
    let (_, list) = call(e, "GET", "/api/me/notifications", Some(&quiet), Value::Null).await;
    assert_eq!(list["items"], json!([]));

    // One-click email unsubscribe works without a session or an Origin (mail providers post it).
    let sealed: String = sqlx::query_scalar(
        "SELECT payload FROM mail_jobs WHERE user_id='al-c' ORDER BY created_at LIMIT 1",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap();
    let mail: Value = serde_json::from_str(&sec::unseal(&e.app, "mail", &sealed).unwrap()).unwrap();
    assert!(
        mail["text"]
            .as_str()
            .unwrap()
            .ends_with("SVER LLC, 4030 Wake Forest Road, Suite 349, Raleigh, NC 27609"),
        "optional email ends with the postal address"
    );
    assert!(mail["text"].as_str().unwrap().contains("/AlertOwner"));
    assert_eq!(
        mail["headers"]["List-Unsubscribe-Post"],
        "List-Unsubscribe=One-Click"
    );
    let path = mail["headers"]["List-Unsubscribe"]
        .as_str()
        .unwrap()
        .trim_matches(['<', '>'])
        .trim_start_matches(e.app.config.origin.as_str())
        .to_string();
    let unsubscribe = |uri: String| {
        Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/x-www-form-urlencoded")
            .extension(axum::extract::ConnectInfo(
                "127.0.0.1:12345".parse::<std::net::SocketAddr>().unwrap(),
            ))
            .body(Body::from("List-Unsubscribe=One-Click"))
            .unwrap()
    };
    let response = sver::router(e.app.clone())
        .oneshot(unsubscribe(path))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM notification_settings WHERE user_id='al-c' AND NOT email"
        )
        .await,
        1
    );
    let forged = sver::router(e.app.clone())
        .oneshot(unsubscribe(
            "/api/notifications/unsubscribe?token=v1.forged.token".into(),
        ))
        .await
        .unwrap();
    assert_eq!(forged.status(), StatusCode::BAD_REQUEST);

    // Phone delivery: opt-out is rechecked, a dead Expo token is removed, ended streams are not sent.
    expo_delivery(e, token_a).await;
    assert_eq!(
        call(
            e,
            "DELETE",
            "/api/me/push/expo",
            Some(&fan),
            json!({"token": token_b})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        count(e, "SELECT count(*) FROM expo_devices WHERE user_id='al-b'").await,
        1,
        "one account cannot remove another's phone"
    );
    assert_eq!(
        call(
            e,
            "DELETE",
            "/api/me/push/expo",
            Some(&quiet),
            json!({"token": token_b})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        count(e, "SELECT count(*) FROM expo_devices WHERE user_id='al-b'").await,
        0
    );

    // Pushes for ended streams are dropped; in-site notifications are kept 30 days.
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM push_jobs WHERE broadcast_id IN ('al-1','al-3')"
        )
        .await,
        2
    );
    end(e, "al-3").await;
    e.sql("UPDATE notifications SET created_at=now()-interval '31 days' WHERE broadcast_id='al-1'")
        .await;
    sver::alerts::deliver(&e.app).await.unwrap();
    assert_eq!(count(e, "SELECT count(*) FROM push_jobs").await, 0);
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM notifications WHERE channel_id='al-owner'"
        )
        .await,
        1
    );

    e.sql("DELETE FROM mail_jobs WHERE user_id LIKE 'al-%'")
        .await;
    e.sql("DELETE FROM users WHERE id LIKE 'al-%'").await;
}

async fn expo_delivery(e: &Env, live_token: &str) {
    let reader = person(e, "al-i", "AlertFanI", true).await;
    let (status, saved) = call(
        e,
        "PUT",
        "/api/me/notifications/settings",
        Some(&reader),
        json!({"site":true,"push":true,"email":false,"community":[{"kind":"dm","site":true,"push":false},{"kind":"light","site":true,"push":true}]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let dm = saved["community"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "dm")
        .unwrap();
    assert_eq!(dm["push"], false);
    assert_eq!(
        call(
            e,
            "POST",
            "/api/me/push/expo",
            Some(&reader),
            json!({"token": "ExponentPushToken[alertfani000000000001]"})
        )
        .await
        .0,
        StatusCode::OK
    );
    let mut db = e.app.db.acquire().await.unwrap();
    sver::alerts::community(
        &mut db,
        "al-i",
        Some("al-h"),
        "dm",
        "expo-off",
        None,
        &json!({"title":"New message","body":"AlertFanH sent you a message.","url":"/messages?with=AlertFanH"}),
    )
    .await
    .unwrap();
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM expo_push_jobs j JOIN expo_devices d ON d.id=j.device_id WHERE d.user_id='al-i'"
        )
        .await,
        0,
        "a type with push off does not queue the phone"
    );
    call(
        e,
        "PUT",
        "/api/me/notifications/settings",
        Some(&reader),
        json!({"site":true,"push":true,"email":false,"community":[{"kind":"dm","site":true,"push":true}]}),
    )
    .await;
    sver::alerts::community(
        &mut db,
        "al-i",
        Some("al-h"),
        "dm",
        "expo-on",
        None,
        &json!({"title":"New message","body":"AlertFanH sent you a message.","url":"/messages?with=AlertFanH"}),
    )
    .await
    .unwrap();
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM expo_push_jobs j JOIN expo_devices d ON d.id=j.device_id WHERE d.user_id='al-i'"
        )
        .await,
        1
    );
    // Turn it off again before the worker runs. The worker reads the switch, not the queued flag.
    // A leadership notice is unmutable: queued and sent with its type's push off.
    call(
        e,
        "PUT",
        "/api/me/notifications/settings",
        Some(&reader),
        json!({"site":true,"push":true,"email":false,"community":[{"kind":"dm","site":true,"push":false},{"kind":"guild_decision","site":false,"push":false}]}),
    )
    .await;
    sver::alerts::unmutable(
        &mut db,
        "al-i",
        None,
        "guild_decision",
        "transfer:expo-unmutable",
        &json!({"title":"Guild leadership transferred","body":"Synthetic Guild","url":"/g/synthetic"}),
    )
    .await
    .unwrap();
    drop(db);

    let (seen, sender, server) = fake_expo(e).await;
    sver::alerts::deliver_expo(&sender).await.unwrap();
    let messages = seen.lock().unwrap().clone();
    assert_eq!(
        messages.len(),
        2,
        "the muted direct message is not sent; the leadership notice is"
    );
    assert!(
        messages[1]
            .to_string()
            .contains("Guild leadership transferred"),
        "{messages:?}"
    );
    assert_eq!(messages[0]["to"], json!(live_token));
    assert_eq!(messages[0]["title"], "AlertOwner is live");
    assert_eq!(messages[0]["body"], "Watch now on S.V.E.R.");
    assert_eq!(messages[0]["data"]["url"], "/AlertOwner");
    assert_eq!(messages[0]["channelId"], "live");
    let text = messages[0].to_string();
    assert!(!text.to_lowercase().contains("boost"));
    assert!(!text.to_lowercase().contains("pay"));
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM expo_push_jobs j JOIN expo_devices d ON d.id=j.device_id WHERE d.user_id='al-i'"
        )
        .await,
        0
    );

    let dead = "ExponentPushToken[DEADTOKEN000000000001]";
    assert_eq!(
        call(
            e,
            "POST",
            "/api/me/push/expo",
            Some(&reader),
            json!({"token": dead})
        )
        .await
        .0,
        StatusCode::OK
    );
    // reader is not the live follower. Queue a go-live job directly so the dead-token path runs
    // without depending on another broadcast. The device id is the digest of the token.
    sqlx::query(
        "INSERT INTO expo_push_jobs(id,device_id,broadcast_id) VALUES('al-dead',$1,'al-3')",
    )
    .bind(sec::digest(dead))
    .execute(&e.app.db)
    .await
    .unwrap();
    sver::alerts::deliver_expo(&sender).await.unwrap();
    let dead_left: i64 = sqlx::query_scalar("SELECT count(*) FROM expo_devices WHERE id=$1")
        .bind(sec::digest(dead))
        .fetch_one(&e.app.db)
        .await
        .unwrap();
    assert_eq!(
        dead_left, 0,
        "Expo reporting DeviceNotRegistered removes the phone"
    );
    assert_eq!(
        count(e, "SELECT count(*) FROM expo_devices WHERE user_id='al-a'").await,
        1,
        "a dead phone does not remove the other device"
    );

    // A direct-message push for a conversation read past that message is dropped, not sent; one
    // still unread goes out.
    call(
        e,
        "PUT",
        "/api/me/notifications/settings",
        Some(&reader),
        json!({"site":true,"push":true,"email":false,"community":[{"kind":"dm","site":true,"push":true}]}),
    )
    .await;
    e.sql("INSERT INTO dm_conversations(id,user_a,user_b) VALUES('al-read','al-h','al-i')")
        .await;
    e.sql("INSERT INTO dm_state(conversation_id,user_id,read_seq) VALUES('al-read','al-i',5)")
        .await;
    let mut db = e.app.db.acquire().await.unwrap();
    for (key, seq) in [("al-read", 3), ("al-unread", 9)] {
        sver::alerts::community(
            &mut db,
            "al-i",
            Some("al-h"),
            "dm",
            key,
            None,
            &json!({"title":"New message","body":"AlertFanH sent you a message.","url":"/messages?with=AlertFanH","seq":seq}),
        )
        .await
        .unwrap();
    }
    drop(db);
    seen.lock().unwrap().clear();
    sver::alerts::deliver_expo(&sender).await.unwrap();
    let messages = seen.lock().unwrap().clone();
    assert_eq!(
        messages.len(),
        1,
        "the read message's push is dropped: {messages:?}"
    );
    assert_eq!(messages[0]["title"], "New message");
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM expo_push_jobs j JOIN expo_devices d ON d.id=j.device_id WHERE d.user_id='al-i'"
        )
        .await,
        0
    );
    server.abort();
    signed_out_devices(e).await;
}

/// Ending a sign-in ends push to the device it was used on, and only there.
async fn signed_out_devices(e: &Env) {
    let phone = person(e, "al-p", "AlertPhone", true).await;
    let mut tokens = vec![phone];
    for id in ["al-p-laptop", "al-p-lost"] {
        let token = sver::security::token();
        sqlx::query("INSERT INTO sessions(id,user_id,token_hash,auth_version,mfa_verified,user_agent) SELECT $1,id,$2,auth_version,false,'synthetic' FROM users WHERE id='al-p'")
            .bind(id).bind(sver::security::digest(&token)).execute(&e.app.db).await.unwrap();
        tokens.push(token);
    }
    let register = |session: &str, n: u8| {
        let session = session.to_string();
        async move {
            let token = json!({"token": format!("ExponentPushToken[alertphone{n:02}00000001]")});
            let (status, _) = call(
                e,
                "POST",
                "/api/me/push/expo",
                Some(&session),
                token.clone(),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
        }
    };
    // Phones, browsers and staff browsers that still get alerts.
    let left = || async {
        sqlx::query_as::<_, (i64, i64, i64)>("SELECT (SELECT count(*) FROM expo_devices WHERE user_id='al-p'),(SELECT count(*) FROM push_subscriptions WHERE user_id='al-p'),(SELECT count(*) FROM staff_push_subscriptions WHERE user_id='al-p')")
            .fetch_one(&e.app.db)
            .await
            .unwrap()
    };
    register(&tokens[0], 1).await;
    register(&tokens[2], 3).await;
    // The laptop has go-live and staff alerts from before sessions were recorded. Its next visit
    // ties both to its sign-in, and says go-live alerts are on; an unknown browser gets nothing.
    let endpoint = "https://fcm.googleapis.com/synthetic-laptop";
    for table in ["push_subscriptions", "staff_push_subscriptions"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO {table}(id,user_id,subscription) VALUES($1,'al-p','sealed')"
        )))
        .bind(sver::security::digest(endpoint))
        .execute(&e.app.db)
        .await
        .unwrap();
    }
    for (address, saved) in [(endpoint, true), ("https://example.test/other", false)] {
        let (_, linked) = call(
            e,
            "PATCH",
            "/api/me/push",
            Some(&tokens[1]),
            json!({"endpoint": address}),
        )
        .await;
        assert_eq!(linked["saved"], saved, "{address}");
    }

    // Revoking the lost phone's session stops only that phone.
    let (status, _) = call(
        e,
        "DELETE",
        "/api/auth/sessions/al-p-lost",
        Some(&tokens[0]),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(left().await, (1, 1, 1));
    // Signing out on the laptop stops the laptop, staff alerts included.
    call(e, "POST", "/api/auth/logout", Some(&tokens[1]), json!({})).await;
    assert_eq!(left().await, (1, 0, 0));
    // A password change keeps the device it was made on. One with no recorded sign-in goes.
    e.sql("INSERT INTO push_subscriptions(id,user_id,subscription) VALUES('al-p-old','al-p','sealed')")
        .await;
    let mut db = e.app.db.acquire().await.unwrap();
    sver::auth::invalidate(&mut db, "al-p", Some("al-p-session"))
        .await
        .unwrap();
    assert_eq!(left().await, (1, 0, 0));
    // A reset or "sign out everywhere" leaves none.
    e.sql("INSERT INTO push_subscriptions(id,user_id,subscription) VALUES('al-p-old','al-p','sealed')")
        .await;
    sver::auth::invalidate(&mut db, "al-p", None).await.unwrap();
    assert_eq!(left().await, (0, 0, 0));
    // An 11th sign-in signs the oldest device out and stops only that device's alerts: the second
    // oldest and one with no recorded sign-in keep theirs.
    for (n, id) in ["al-p-first", "al-p-second"].iter().enumerate() {
        sqlx::query("INSERT INTO sessions(id,user_id,token_hash,auth_version,mfa_verified,user_agent,created_at) SELECT $1,id,$1,auth_version,false,'synthetic',now()-make_interval(days=>9-$2) FROM users WHERE id='al-p'")
            .bind(id).bind(n as i32).execute(&mut *db).await.unwrap();
    }
    for statement in [
        "INSERT INTO push_subscriptions(id,user_id,subscription,session_id) VALUES('al-p-1','al-p','sealed','al-p-first'),('al-p-2','al-p','sealed','al-p-second'),('al-p-old','al-p','sealed',NULL)",
        "INSERT INTO staff_push_subscriptions(id,user_id,subscription,session_id) VALUES('al-p-1','al-p','sealed','al-p-first')",
        "INSERT INTO expo_devices(id,user_id,token,session_id) VALUES('al-p-1','al-p','sealed','al-p-first')",
    ] {
        e.sql(statement).await;
    }
    let user: sver::auth::User = sqlx::query_as("SELECT * FROM users WHERE id='al-p'")
        .fetch_one(&mut *db)
        .await
        .unwrap();
    for _ in 0..9 {
        assert_eq!(left().await, (1, 3, 1));
        let _ = sver::auth::new_session(
            &e.app,
            &mut db,
            &user,
            Default::default(),
            &Default::default(),
            false,
        )
        .await
        .ok()
        .unwrap();
    }
    assert_eq!(left().await, (0, 2, 0));
}

/// Guild go-live alerts (docs/GUILDS.md): followers of the broadcaster's active guilds who don't
/// follow the channel, once per broadcast, minus guild mutes, blocks, bans and the mature-age rule.
pub async fn guild_live(e: &Env) {
    person(e, "gl-owner", "GuildLiveOwner", true).await;
    let mut tokens = std::collections::HashMap::new();
    for id in [
        "gl-a", "gl-b", "gl-c", "gl-d", "gl-e", "gl-f", "gl-g", "gl-h", "gl-i", "gl-j", "gl-k",
        "gl-l", "gl-m", "gl-n", "gl-o", "gl-p", "gl-q",
    ] {
        tokens.insert(
            id,
            person(e, id, &format!("GuildLive{}", &id[3..]), true).await,
        );
    }
    e.sql("INSERT INTO guilds(id,slug,name,tag) VALUES('gl-g1','Live_One','Live One','LIV1'),('gl-g2','Live_Two','Live Two','LIV2')").await;
    e.sql("INSERT INTO guilds(id,slug,name,tag,status) VALUES('gl-g3','Live_Gone','Live Gone','LIV3','ARCHIVED')").await;
    e.sql("INSERT INTO guild_members(guild_id,user_id) VALUES('gl-g1','gl-owner'),('gl-g2','gl-owner'),('gl-g3','gl-owner')").await;
    // gl-b follows through the guild page; the rest are set up directly.
    let (status, _) = call(
        e,
        "POST",
        "/api/guilds/Live_One/actions",
        Some(&tokens["gl-b"]),
        json!({"action":"follow"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    e.sql("INSERT INTO guild_follows(guild_id,user_id) VALUES('gl-g1','gl-owner'),('gl-g1','gl-a'),('gl-g1','gl-c'),('gl-g1','gl-d'),('gl-g1','gl-e'),('gl-g2','gl-e'),('gl-g1','gl-f'),('gl-g1','gl-g'),('gl-g3','gl-h'),('gl-g1','gl-i'),('gl-g1','gl-j'),('gl-g2','gl-k')").await;
    e.sql("INSERT INTO guild_follows(guild_id,user_id) SELECT 'gl-g1',id FROM users WHERE id IN ('gl-l','gl-m','gl-n','gl-o','gl-p','gl-q')").await;
    // Blocked by the streamer, unverified, suspended; then every go-live switch off, this kind's push
    // off, and all go-live push off.
    e.sql("INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('gl-owner','gl-l')")
        .await;
    e.sql("UPDATE users SET email_verified=false WHERE id='gl-m'")
        .await;
    e.sql("INSERT INTO profiles(user_id,display_name,restricted_until) VALUES('gl-n','GuildLiven',now()+interval '1 day') ON CONFLICT(user_id) DO UPDATE SET restricted_until=EXCLUDED.restricted_until")
        .await;
    e.sql("INSERT INTO notification_settings(user_id,site,push) VALUES('gl-o',false,false),('gl-q',true,false)").await;
    e.sql("INSERT INTO notification_type_settings(user_id,kind,site,push) VALUES('gl-p','guild_live',true,false)").await;
    // gl-a follows the channel; gl-f follows it with the bell off.
    e.sql("INSERT INTO follows(follower_id,following_id) VALUES('gl-a','gl-owner')")
        .await;
    e.sql("INSERT INTO follows(follower_id,following_id,alerts) VALUES('gl-f','gl-owner',false)")
        .await;
    e.sql("INSERT INTO guild_mutes(guild_id,user_id) VALUES('gl-g1','gl-c')")
        .await;
    e.sql("INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('gl-d','gl-owner')")
        .await;
    e.sql("INSERT INTO guild_blocks(guild_id,user_id) VALUES('gl-g2','gl-k')")
        .await;
    e.sql(
        "INSERT INTO channel_restrictions(channel_id,user_id,kind) VALUES('gl-owner','gl-j','ban')",
    )
    .await;
    e.sql("UPDATE users SET date_of_birth=current_date-interval '15 years' WHERE id='gl-i'")
        .await;
    e.sql(
        "INSERT INTO stream_settings(owner_id,title,mature) VALUES('gl-owner','Guild live',true)",
    )
    .await;
    // The guild_live switch is listed with defaults on; a repeated or unknown kind is refused.
    let (status, settings) = call(
        e,
        "GET",
        "/api/me/notifications/settings",
        Some(&tokens["gl-g"]),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        settings["community"]
            .as_array()
            .unwrap()
            .contains(&json!({"kind":"guild_live","site":true,"push":true}))
    );
    for community in [
        json!([{"kind":"guild_live","site":false,"push":true},{"kind":"guild_live","site":true,"push":true}]),
        json!([{"kind":"guild_lives","site":false,"push":true}]),
    ] {
        let body = json!({"site":true,"push":true,"email":false,"community":community});
        let (status, _) = call(
            e,
            "PUT",
            "/api/me/notifications/settings",
            Some(&tokens["gl-g"]),
            body,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = call(
        e,
        "PUT",
        "/api/me/notifications/settings",
        Some(&tokens["gl-g"]),
        json!({"site":true,"push":true,"email":false,"community":[{"kind":"guild_live","site":false,"push":true}]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for (n, id) in ["gl-a", "gl-b", "gl-g", "gl-o", "gl-p", "gl-q"]
        .into_iter()
        .enumerate()
    {
        let (status, _) = call(
            e,
            "POST",
            "/api/me/push/expo",
            Some(&tokens[id]),
            json!({"token": format!("ExponentPushToken[guildlive{n:02}00000000001]")}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    start(e, "gl-owner", "gl-1", "LIVE", "1 minute").await;
    fan_out(e).await;
    fan_out(e).await;
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT user_id,kind,guild_id FROM notifications WHERE broadcast_id='gl-1' AND site_visible ORDER BY user_id",
    )
    .fetch_all(&e.app.db)
    .await
    .unwrap();
    let rows: Vec<(&str, &str, Option<&str>)> = rows
        .iter()
        .map(|(u, k, g)| (u.as_str(), k.as_str(), g.as_deref()))
        .collect();
    let users: Vec<&str> = rows.iter().map(|r| r.0).collect();
    assert_eq!(users, ["gl-a", "gl-b", "gl-e", "gl-p", "gl-q"]);
    assert_eq!(
        rows[0],
        ("gl-a", "live", None),
        "a channel follower gets one notice"
    );
    assert_eq!(rows[1], ("gl-b", "guild_live", Some("gl-g1")));
    assert_eq!(
        (rows[2].0, rows[2].1),
        ("gl-e", "guild_live"),
        "one notice across two guilds"
    );
    let phones: Vec<String> = sqlx::query_scalar("SELECT d.user_id FROM expo_push_jobs j JOIN expo_devices d ON d.id=j.device_id WHERE j.broadcast_id='gl-1' ORDER BY d.user_id")
        .fetch_all(&e.app.db).await.unwrap();
    assert_eq!(phones, ["gl-a", "gl-b", "gl-g"], "in-site off still pushes");
    // A guild follower's push says which guild it came through; a channel follower's is unchanged.
    let (seen, mut sender, server) = fake_expo(e).await;
    sver::alerts::deliver_expo(&sender).await.unwrap();
    let mut sent: Vec<(String, String, String)> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|m| {
            let text = |v: &Value| v.as_str().unwrap().to_string();
            (text(&m["to"]), text(&m["title"]), text(&m["body"]))
        })
        .collect();
    server.abort();
    sent.sort();
    let title = "GuildLiveOwner is live".to_string();
    let phone = |n: u8| format!("ExponentPushToken[guildlive{n:02}00000000001]");
    let guild = "From Live One, a guild you follow.".to_string();
    assert_eq!(
        sent,
        [
            (phone(0), title.clone(), "Watch now on S.V.E.R.".into()),
            (phone(1), title.clone(), guild.clone()),
            (phone(2), title, guild),
        ]
    );
    // The browser queue reads the same way; its unreadable subscription is forgotten, not retried.
    let mut config = (*sender.config).clone();
    config.staff_push.private_key = URL_SAFE_NO_PAD.encode([8; 32]);
    sender = sver::App::new(e.app.db.clone(), config).await.unwrap();
    e.sql(
        "INSERT INTO push_subscriptions(id,user_id,subscription) VALUES('gl-sub','gl-b','sealed')",
    )
    .await;
    e.sql(
        "INSERT INTO push_jobs(id,subscription_id,broadcast_id) VALUES('gl-job','gl-sub','gl-1')",
    )
    .await;
    sver::alerts::deliver(&sender).await.unwrap();
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM push_subscriptions WHERE id='gl-sub'"
        )
        .await,
        0
    );
    // Push only: nothing in the list or on the bell.
    let (_, list) = call(
        e,
        "GET",
        "/api/me/notifications",
        Some(&tokens["gl-g"]),
        Value::Null,
    )
    .await;
    assert_eq!(list["items"], json!([]));
    let (_, alerts) = call(
        e,
        "GET",
        "/api/me/alerts",
        Some(&tokens["gl-g"]),
        Value::Null,
    )
    .await;
    assert_eq!(alerts["notifications"], 0);
    let mailed: Vec<String> =
        sqlx::query_scalar("SELECT user_id FROM mail_jobs WHERE user_id LIKE 'gl-%'")
            .fetch_all(&e.app.db)
            .await
            .unwrap();
    assert_eq!(mailed, ["gl-a"], "only the channel follower is emailed");

    // A second broadcast within 6 hours is throttled for guild followers too.
    end(e, "gl-1").await;
    start(e, "gl-owner", "gl-2", "LIVE", "1 minute").await;
    fan_out(e).await;
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM broadcasts WHERE id='gl-2' AND alert_state='throttled'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM notifications WHERE broadcast_id='gl-2'"
        )
        .await,
        0
    );

    // The list shows it once, with its guild; muting the guild hides it and clears the bell.
    let (status, list) = call(
        e,
        "GET",
        "/api/me/notifications",
        Some(&tokens["gl-b"]),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["items"].as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list["items"][0]["kind"], "guild_live");
    assert_eq!(
        list["items"][0]["guild"],
        json!({"slug":"Live_One","name":"Live One"})
    );
    assert_eq!(list["items"][0]["channel"]["username"], "GuildLiveOwner");
    let (_, list) = call(
        e,
        "GET",
        "/api/me/notifications",
        Some(&tokens["gl-a"]),
        Value::Null,
    )
    .await;
    assert_eq!(
        (&list["items"][0]["kind"], &list["items"][0]["guild"]),
        (&json!("live"), &Value::Null)
    );
    let (_, alerts) = call(
        e,
        "GET",
        "/api/me/alerts",
        Some(&tokens["gl-b"]),
        Value::Null,
    )
    .await;
    assert_eq!(alerts["notifications"], 1);
    let (status, _) = call(
        e,
        "POST",
        "/api/guilds/Live_One/actions",
        Some(&tokens["gl-b"]),
        json!({"action":"mute"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = call(
        e,
        "GET",
        "/api/me/notifications",
        Some(&tokens["gl-b"]),
        Value::Null,
    )
    .await;
    assert_eq!(list["items"], json!([]));
    let (_, alerts) = call(
        e,
        "GET",
        "/api/me/alerts",
        Some(&tokens["gl-b"]),
        Value::Null,
    )
    .await;
    assert_eq!(alerts["notifications"], 0);

    // A muted guild's alerts, however many, don't push a followed channel's go-live off the list.
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,ended_at) SELECT 'gl-old-'||n,'gl-owner','gl-old-'||n,1,'ENDED','s','v','c',now(),now(),now(),now() FROM generate_series(0,60) n").await;
    e.sql("INSERT INTO notifications(id,user_id,kind,channel_id,broadcast_id,guild_id,created_at) SELECT 'gl-old-'||n,'gl-b',CASE n WHEN 0 THEN 'live' ELSE 'guild_live' END,'gl-owner','gl-old-'||n,CASE WHEN n>0 THEN 'gl-g1' END,CASE n WHEN 0 THEN now()-interval '2 days' ELSE now() END FROM generate_series(0,60) n").await;
    let (_, list) = call(
        e,
        "GET",
        "/api/me/notifications",
        Some(&tokens["gl-b"]),
        Value::Null,
    )
    .await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list["items"][0]["kind"], "live");
    let (_, alerts) = call(
        e,
        "GET",
        "/api/me/alerts",
        Some(&tokens["gl-b"]),
        Value::Null,
    )
    .await;
    assert_eq!(alerts["notifications"], 1);

    // A push still waiting when the guild is muted, or this kind's push turned off, isn't sent.
    end(e, "gl-2").await;
    e.sql("UPDATE broadcasts SET state='LIVE',ended_at=NULL WHERE id='gl-1'")
        .await;
    e.sql("INSERT INTO notification_type_settings(user_id,kind,site,push) VALUES('gl-g','guild_live',false,false) ON CONFLICT(user_id,kind) DO UPDATE SET push=false").await;
    e.sql("INSERT INTO expo_push_jobs(id,device_id,broadcast_id) SELECT 'gl-late-'||user_id,id,'gl-1' FROM expo_devices WHERE user_id IN ('gl-a','gl-b','gl-g')").await;
    let (seen, sender, server) = fake_expo(e).await;
    sver::alerts::deliver_expo(&sender).await.unwrap();
    server.abort();
    let sent: Vec<Value> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|m| m["to"].clone())
        .collect();
    assert_eq!(sent, [json!(phone(0))], "only the channel follower's");
    signing_out(e).await;
    signing_out_mid_send(e, &tokens).await;
}

/// Someone signing out while a group of phone alerts is with the push service neither waits for it
/// nor makes the group go out twice.
async fn signing_out(e: &Env) {
    e.sql("DELETE FROM expo_push_jobs").await;
    e.sql("DELETE FROM alert_sends").await;
    e.sql("DELETE FROM guild_mutes").await;
    e.sql("INSERT INTO expo_push_jobs(id,device_id,broadcast_id) SELECT 'gl-out-'||user_id,id,'gl-1' FROM expo_devices WHERE user_id IN ('gl-a','gl-b')").await;
    let (db, sends) = (e.app.db.clone(), Arc::new(Mutex::new(Vec::new())));
    let seen = sends.clone();
    let router = axum::Router::new().route(
        "/push",
        axum::routing::post(async move |Json(body): Json<Value>| {
            let n = body.as_array().unwrap().len();
            let first = {
                let mut seen = seen.lock().unwrap();
                seen.push(n);
                seen.len() == 1
            };
            if first {
                // What signing out does: the account, then its phones and the jobs under them.
                let mut tx = db.begin().await.unwrap();
                sqlx::query("SELECT id FROM users WHERE id='gl-a' FOR UPDATE")
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                let out = tokio::spawn(async move {
                    sqlx::query("DELETE FROM expo_devices WHERE user_id='gl-a'")
                        .execute(&mut *tx)
                        .await?;
                    tx.commit().await
                });
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                assert!(out.is_finished(), "signing out waited for the push service");
            }
            Json(json!({"data": vec![json!({"status":"ok","id":"t"}); n]}))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = (*e.app.config).clone();
    config.expo_access_token = "synthetic-expo-access-token".into();
    config.expo_push_url = format!("http://{}/push", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let sender = sver::App::new(e.app.db.clone(), config).await.unwrap();
    for _ in 0..2 {
        sver::alerts::deliver_expo(&sender).await.unwrap();
    }
    server.abort();
    assert_eq!(*sends.lock().unwrap(), [2]);
    assert_eq!(count(e, "SELECT count(*) FROM expo_push_jobs").await, 0);
    assert_eq!(count(e, "SELECT count(*) FROM alert_sends").await, 2);
}

/// The same for alerts sent to browsers, members' and staff's, and for one about to be held for
/// quiet hours.
async fn signing_out_mid_send(e: &Env, tokens: &std::collections::HashMap<&str, String>) {
    use web_push_native::p256::{SecretKey, elliptic_curve::sec1::ToSec1Point};
    let wait = std::time::Duration::from_secs(3);
    let public = SecretKey::from_slice(&[7; 32]).unwrap().public_key();
    let browser = json!({"endpoint":"https://fcm.googleapis.com/synthetic","keys":{"p256dh":URL_SAFE_NO_PAD.encode(public.to_sec1_point(false)),"auth":URL_SAFE_NO_PAD.encode([9;16])}}).to_string();
    for clear in [
        "DELETE FROM push_jobs",
        "DELETE FROM expo_push_jobs",
        "DELETE FROM staff_push_jobs",
    ] {
        e.sql(clear).await;
    }
    e.sql("INSERT INTO staff_roles(user_id,role) VALUES('gl-q','admin')")
        .await;
    for (table, user, purpose) in [
        ("push_subscriptions", "gl-a", "push"),
        ("push_subscriptions", "gl-p", "push"),
        ("staff_push_subscriptions", "gl-q", "staff-push"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!("INSERT INTO {table}(id,user_id,subscription,session_id) SELECT 'so-'||user_id,user_id,$2,id FROM sessions WHERE user_id=$1")))
            .bind(user)
            .bind(sec::seal(&e.app, purpose, &browser).unwrap())
            .execute(&e.app.db)
            .await
            .unwrap();
    }
    e.sql("INSERT INTO notifications(id,user_id,kind,channel_id,event_key,payload,site_visible) VALUES('so-n','gl-p','summary','gl-p','summary:so-n','{\"title\":\"T\",\"body\":\"B\",\"url\":\"/notifications\"}',false)").await;

    // Stands in for the push services: whoever's alert is on its way signs out before it answers.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy = format!("http://{}", listener.local_addr().unwrap());
    let mut config = (*e.app.config).clone();
    config.staff_push.private_key = URL_SAFE_NO_PAD.encode([8; 32]);
    let mut sender = sver::App::new(e.app.db.clone(), config).await.unwrap();
    sender.http = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(proxy).unwrap())
        .build()
        .unwrap();
    for (user, job) in [
        (
            "gl-p",
            "INSERT INTO push_jobs(id,subscription_id,notification_id) VALUES('so-1','so-gl-p','so-n')",
        ),
        (
            "gl-a",
            "INSERT INTO push_jobs(id,subscription_id,broadcast_id) VALUES('so-2','so-gl-a','gl-1')",
        ),
        (
            "gl-q",
            "INSERT INTO staff_push_jobs(id,subscription_id) VALUES('so-3','so-gl-q')",
        ),
    ] {
        e.sql("DELETE FROM alert_sends").await;
        e.sql(job).await;
        let send = async {
            if user == "gl-q" {
                sver::staff_push::tick(&sender).await.is_ok()
            } else {
                sver::alerts::deliver(&sender).await.is_ok()
            }
        };
        let leave = async {
            let (_held, _) = tokio::time::timeout(wait, listener.accept())
                .await
                .expect("nothing was sent")
                .unwrap();
            let out = call(
                e,
                "POST",
                "/api/auth/logout",
                Some(&tokens[user]),
                Value::Null,
            );
            tokio::time::timeout(wait, out).await.map(|r| r.0)
        };
        let (sent, left) = tokio::join!(send, leave);
        assert_eq!(left.ok(), Some(StatusCode::OK), "{user} couldn't sign out");
        assert!(sent, "{user}: the send failed");
    }
    assert_eq!(
        count(
            e,
            "SELECT (SELECT count(*) FROM push_jobs)+(SELECT count(*) FROM staff_push_jobs)"
        )
        .await,
        0
    );

    // An alert for quiet hours steps around someone signing out instead of waiting for them.
    e.sql("INSERT INTO notification_settings(user_id) VALUES('gl-b') ON CONFLICT DO NOTHING")
        .await;
    e.sql("UPDATE notification_settings SET quiet=true,timezone='UTC',quiet_start=((now() AT TIME ZONE 'UTC')-interval '2 hours')::time,quiet_end=((now() AT TIME ZONE 'UTC')+interval '2 hours')::time WHERE user_id='gl-b'").await;
    e.sql("INSERT INTO expo_push_jobs(id,device_id,broadcast_id) SELECT 'so-4',id,'gl-1' FROM expo_devices WHERE user_id='gl-b'").await;
    let (_, sender, server) = fake_expo(e).await;
    let mut out = e.app.db.begin().await.unwrap();
    sqlx::query("SELECT id FROM users WHERE id='gl-b' FOR UPDATE")
        .execute(&mut *out)
        .await
        .unwrap();
    let held = tokio::time::timeout(wait, sver::alerts::deliver_expo(&sender)).await;
    assert!(held.is_ok_and(|r| r.is_ok()), "it waited for the sign-out");
    out.rollback().await.unwrap();
    sver::alerts::deliver_expo(&sender).await.unwrap();
    server.abort();
    assert_eq!(
        count(e, "SELECT count(*) FROM held_alerts WHERE user_id='gl-b'").await,
        1
    );
    assert_eq!(count(e, "SELECT count(*) FROM expo_push_jobs").await, 0);
}
