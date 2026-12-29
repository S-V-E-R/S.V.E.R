//! Signing out while alerts for that person are being queued or sent: it never waits for a push
//! service, and neither it nor the alerts fail (docs/NOTIFICATIONS.md "Sending order and speed").
use super::Env;
use super::alerts::{fake_expo, start};
use super::chat::{call, person};
use axum::http::StatusCode;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use std::time::Duration;
use sver::{App, security as sec};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::timeout,
};
use web_push_native::p256::{SecretKey, elliptic_curve::sec1::ToSec1Point};

async fn count(e: &Env, query: &'static str) -> i64 {
    sqlx::query_scalar(query)
        .fetch_one(&e.app.db)
        .await
        .unwrap()
}
/// A browser with viewer or staff push on (`table` and `purpose`), tied to the person's sign-in.
async fn browser(e: &Env, table: &str, purpose: &str, user: &str) {
    let key = SecretKey::from_slice(&[7; 32]).unwrap().public_key();
    let subscription = json!({"endpoint":format!("https://fcm.googleapis.com/synthetic-{user}"),
        "keys":{"p256dh":URL_SAFE_NO_PAD.encode(key.to_sec1_point(false)),"auth":URL_SAFE_NO_PAD.encode([9;16])}});
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO {table}(id,user_id,subscription,session_id) VALUES($1||'-browser',$1,$2,$1||'-session')"
    )))
    .bind(user)
    .bind(sec::seal(&e.app, purpose, &subscription.to_string()).unwrap())
    .execute(&e.app.db)
    .await
    .unwrap();
}
async fn notify(e: &Env, user: &str) {
    let mut db = e.app.db.acquire().await.unwrap();
    let payload = json!({"title":"Synthetic","body":"Synthetic","url":"/messages"});
    sver::alerts::community(&mut db, user, Some("so-owner"), "dm", user, None, &payload)
        .await
        .unwrap();
}
/// What signing out locks first: the account.
async fn leaving(e: &Env, user: &str) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = e.app.db.begin().await.unwrap();
    sqlx::query("SELECT id FROM users WHERE id=$1 FOR UPDATE")
        .bind(user)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}
/// The rest of signing out, once something else waits for the account.
async fn left(e: &Env, mut tx: sqlx::Transaction<'static, sqlx::Postgres>, user: &str) {
    assert!(super::until_waited_on(e, &mut tx).await, "no overlap");
    sver::auth::end_pushes(&mut tx, user, Some(&format!("{user}-session")))
        .await
        .unwrap_or_else(|_| panic!("signing out failed"));
    tx.commit().await.unwrap();
}

pub async fn exercise(e: &Env) {
    person(e, "so-owner", "LeavingOwner", true).await;
    while_a_browser_push_is_sent(e).await;
    while_a_staff_push_is_sent(e).await;
    while_alerts_are_held(e).await;
    while_a_group_is_recorded(e).await;
    while_a_go_live_is_queued(e).await;
}

/// An app whose web pushes reach the listener and get no answer there.
async fn pushing(e: &Env) -> (App, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = (*e.app.config).clone();
    config.staff_push.private_key = URL_SAFE_NO_PAD.encode([8; 32]);
    let mut app = App::new(e.app.db.clone(), config).await.unwrap();
    app.http = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://{}", listener.local_addr().unwrap())).unwrap())
        .build()
        .unwrap();
    (app, listener)
}
/// Signs out for real while the first push is out, then lets that push fail and refuses the rest.
async fn sign_out_during(e: &Env, push: TcpListener, session: &str) {
    let _request = push.accept().await.unwrap();
    let out = call(e, "POST", "/api/auth/logout", Some(session), Value::Null);
    let (status, _) = timeout(Duration::from_secs(5), out)
        .await
        .expect("signing out waited for the push service");
    assert_eq!(status, StatusCode::OK);
}

async fn while_a_browser_push_is_sent(e: &Env) {
    let session = person(e, "so-a", "LeavingA", true).await;
    person(e, "so-b", "StayingB", true).await;
    for user in ["so-a", "so-b"] {
        browser(e, "push_subscriptions", "push", user).await;
        notify(e, user).await;
    }
    e.sql("UPDATE push_jobs SET available_at=now()-interval '1 minute' WHERE subscription_id='so-a-browser'").await;
    let (app, push) = pushing(e).await;
    let (sent, ()) = tokio::join!(
        sver::alerts::deliver(&app),
        sign_out_during(e, push, &session)
    );
    sent.unwrap();
    // The person who left has nothing queued; the other push is retried later, as usual.
    assert_eq!(count(e, "SELECT count(*) FROM push_jobs").await, 1);
    assert_eq!(count(e, "SELECT count(*) FROM push_jobs WHERE subscription_id='so-b-browser' AND attempts=1 AND available_at>now()").await, 1);
    e.sql("DELETE FROM push_subscriptions").await;
}

async fn while_a_staff_push_is_sent(e: &Env) {
    let session = person(e, "so-staff", "LeavingStaff", true).await;
    e.sql("INSERT INTO staff_roles(user_id,role) VALUES('so-staff','admin')")
        .await;
    browser(e, "staff_push_subscriptions", "staff-push", "so-staff").await;
    let mut db = e.app.db.acquire().await.unwrap();
    sver::staff_push::enqueue(&mut db, "so-staff", None)
        .await
        .unwrap();
    drop(db);
    let (app, push) = pushing(e).await;
    let (sent, ()) = tokio::join!(
        sver::staff_push::tick(&app),
        sign_out_during(e, push, &session)
    );
    sent.unwrap();
    assert_eq!(count(e, "SELECT count(*) FROM staff_push_jobs").await, 0);
}

/// In quiet hours every alert is held, which needs the account someone signing out has locked.
/// Theirs is left for the next pass; it never waits while holding the alerts the sign-out removes.
async fn while_alerts_are_held(e: &Env) {
    let fan = person(e, "so-q", "QuietFan", true).await;
    let token = json!({"token":"ExponentPushToken[signingout00000001]"});
    let (status, _) = call(e, "POST", "/api/me/push/expo", Some(&fan), token).await;
    assert_eq!(status, StatusCode::OK);
    browser(e, "push_subscriptions", "push", "so-q").await;
    e.sql("INSERT INTO notification_settings(user_id,quiet,timezone,quiet_start,quiet_end) VALUES('so-q',true,'UTC',((now() AT TIME ZONE 'UTC')-interval '1 hour')::time,((now() AT TIME ZONE 'UTC')+interval '1 hour')::time)").await;
    start(e, "so-owner", "so-1", "LIVE", "0 seconds").await;
    e.sql("UPDATE broadcasts SET alert_state='sent' WHERE id='so-1'")
        .await;
    let (_, sender, server) = fake_expo(e).await;
    let mut config = (*sender.config).clone();
    config.staff_push.private_key = URL_SAFE_NO_PAD.encode([8; 32]);
    let sender = App::new(e.app.db.clone(), config).await.unwrap();
    for (jobs, device, devices) in [
        ("push_jobs", "subscription_id", "push_subscriptions"),
        ("expo_push_jobs", "device_id", "expo_devices"),
    ] {
        for live in [true, false] {
            e.sql("DELETE FROM notifications").await;
            e.sql("DELETE FROM held_alerts").await;
            if live {
                e.sql(sqlx::AssertSqlSafe(format!("INSERT INTO {jobs}(id,{device},broadcast_id) SELECT 'so-'||id,id,'so-1' FROM {devices}"))).await;
            } else {
                notify(e, "so-q").await;
                // Only this queue's copy.
                let other = if jobs == "push_jobs" {
                    "expo_push_jobs"
                } else {
                    "push_jobs"
                };
                e.sql(sqlx::AssertSqlSafe(format!("DELETE FROM {other}")))
                    .await;
            }
            let tx = leaving(e, "so-q").await;
            timeout(Duration::from_secs(5), sver::alerts::deliver(&sender))
                .await
                .unwrap_or_else(|_| panic!("{jobs} live={live}: waited for someone signing out"))
                .unwrap();
            tx.rollback().await.unwrap();
            assert_eq!(count(e, "SELECT count(*) FROM held_alerts").await, 0);
            sver::alerts::deliver(&sender).await.unwrap();
            assert_eq!(
                count(e, "SELECT count(*) FROM held_alerts").await,
                1,
                "{jobs} live={live}: held on the next pass"
            );
        }
    }
    server.abort();
    e.sql("DELETE FROM users WHERE id='so-q'").await;
}

/// A group is recorded with its accounts locked first: one phone of the person is gone, which
/// removes it, and the other got the alert, which needs the account.
async fn while_a_group_is_recorded(e: &Env) {
    let fan = person(e, "so-p", "TwoPhones", true).await;
    for n in 1..=2 {
        let token = json!({"token":format!("ExponentPushToken[signingout0000001{n}]")});
        let (status, _) = call(e, "POST", "/api/me/push/expo", Some(&fan), token).await;
        assert_eq!(status, StatusCode::OK);
    }
    notify(e, "so-p").await;
    let expo = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = (*e.app.config).clone();
    config.expo_access_token = "synthetic-expo-access-token".into();
    config.expo_push_url = format!("http://{}/push", expo.local_addr().unwrap());
    let app = App::new(e.app.db.clone(), config).await.unwrap();
    let out = async {
        let (mut request, _) = expo.accept().await.unwrap();
        let mut body = Vec::new();
        while !body.ends_with(b"}]") {
            assert_ne!(request.read_buf(&mut body).await.unwrap(), 0);
        }
        let tx = leaving(e, "so-p").await;
        let answer = r#"{"data":[{"status":"error","details":{"error":"DeviceNotRegistered"}},{"status":"ok","id":"t"}]}"#;
        let answer = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{answer}",
            answer.len()
        );
        request.write_all(answer.as_bytes()).await.unwrap();
        left(e, tx, "so-p").await;
    };
    let (sent, ()) = tokio::join!(sver::alerts::deliver_expo(&app), out);
    sent.unwrap();
    assert_eq!(count(e, "SELECT count(*) FROM expo_push_jobs").await, 0);
    assert_eq!(count(e, "SELECT count(*) FROM alert_sends").await, 1);
}

/// Someone with in-site alerts off gets a push and an email: the email needs the account, so the
/// account comes before their browser. The same goes for staff, who get both for a first go-live.
async fn while_a_go_live_is_queued(e: &Env) {
    e.sql("UPDATE broadcasts SET state='ENDED',ended_at=now(),end_reason='test'")
        .await;
    person(e, "so-f", "LeavingFan", true).await;
    browser(e, "push_subscriptions", "push", "so-f").await;
    e.sql("INSERT INTO sessions(id,user_id,token_hash,auth_version,mfa_verified,user_agent) SELECT 'so-staff-session',id,'so-staff',auth_version,false,'synthetic' FROM users WHERE id='so-staff'").await;
    browser(e, "staff_push_subscriptions", "staff-push", "so-staff").await;
    e.sql(
        "INSERT INTO notification_settings(user_id,site,push,email) VALUES('so-f',false,true,true)",
    )
    .await;
    for (user, channel, id) in [("so-f", "so-one", "so-2"), ("so-staff", "so-two", "so-3")] {
        person(e, channel, &channel.replace('-', ""), true).await;
        sqlx::query("INSERT INTO follows(follower_id,following_id) VALUES('so-f',$1)")
            .bind(channel)
            .execute(&e.app.db)
            .await
            .unwrap();
        start(e, channel, id, "LIVE", "0 seconds").await;
        let tx = leaving(e, user).await;
        let (queued, ()) = tokio::join!(sver::alerts::fan_out(&e.app), left(e, tx, user));
        queued.unwrap_or_else(|_| panic!("{user}: the go-live alerts failed"));
    }
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM broadcasts WHERE id IN ('so-2','so-3') AND alert_state='sent'"
        )
        .await,
        2
    );
}
