//! Quiet hours, push caps and the go-live email digest: what waits, what doesn't, and the one
//! summary that follows (docs/NOTIFICATIONS.md). Quiet ranges are set around the current time, so
//! the clock never decides a result.
use super::Env;
use super::alerts::{end, fake_expo, start};
use super::chat::{call, person};
use axum::http::StatusCode;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use sver::{App, security as sec};

const SETTINGS: &str = "/api/me/notifications/settings";
type Seen = Arc<Mutex<Vec<Value>>>;

async fn phone(e: &Env, session: &str, n: u8) {
    let token =
        json!({"token": format!("ExponentPushToken[holdphone{n:02}00000001]"), "timezone": "UTC"});
    let (status, _) = call(e, "POST", "/api/me/push/expo", Some(session), token).await;
    assert_eq!(status, StatusCode::OK);
}
/// Puts everyone here inside (or outside) their quiet hours.
async fn quiet(e: &Env, now: bool) {
    let (from, to) = if now { (-1, 1) } else { (2, 3) };
    sqlx::query("UPDATE notification_settings SET quiet=true,timezone='UTC',quiet_start=((now() AT TIME ZONE 'UTC')+make_interval(hours=>$1))::time,quiet_end=((now() AT TIME ZONE 'UTC')+make_interval(hours=>$2))::time")
        .bind(from).bind(to).execute(&e.app.db).await.unwrap();
}
async fn dm(e: &Env, to: &str, key: &str) {
    let mut db = e.app.db.acquire().await.unwrap();
    sver::alerts::community(
        &mut db,
        to,
        Some("ho-owner"),
        "dm",
        key,
        None,
        &json!({"title":"New message","body":key,"url":"/messages"}),
    )
    .await
    .unwrap();
}
/// One delivery pass: the bodies that reached phones.
async fn deliver(app: &App, seen: &Seen) -> Vec<String> {
    seen.lock().unwrap().clear();
    sver::alerts::deliver(app).await.unwrap();
    let sent = seen.lock().unwrap();
    sent.iter()
        .map(|m| m["body"].as_str().unwrap().to_string())
        .collect()
}
/// Queued emails to one account, oldest first, as subject and text.
async fn mail(e: &Env, user: &str) -> Vec<(String, String)> {
    let sealed: Vec<String> =
        sqlx::query_scalar("SELECT payload FROM mail_jobs WHERE user_id=$1 ORDER BY created_at")
            .bind(user)
            .fetch_all(&e.app.db)
            .await
            .unwrap();
    sealed
        .iter()
        .map(|payload| {
            let mail: Value =
                serde_json::from_str(&sec::unseal(&e.app, "mail", payload).unwrap()).unwrap();
            assert!(mail["headers"]["List-Unsubscribe"].is_string());
            (
                mail["subject"].as_str().unwrap().into(),
                mail["text"].as_str().unwrap().into(),
            )
        })
        .collect()
}

pub async fn exercise(e: &Env) {
    person(e, "ho-owner", "HoldOwner", true).await;
    person(e, "ho-other", "HoldOther", true).await;
    let fan = person(e, "ho-fan", "HoldFan", true).await;
    settings(e, &fan).await;

    let (seen, app, server) = fake_expo(e).await;
    let mut config = (*app.config).clone();
    config.alerts = serde_json::from_value(json!({"push_per_hour":3,"push_per_day":5})).unwrap();
    let app = App::new(e.app.db.clone(), config).await.unwrap();
    phone(e, &fan, 1).await;
    e.sql("INSERT INTO follows(follower_id,following_id) VALUES('ho-fan','ho-owner'),('ho-fan','ho-other')")
        .await;
    pushes_wait(e, &app, &seen).await;
    caps(e, &app, &seen, &fan).await;
    emails(e, &app, &seen).await;
    server.abort();
}

async fn settings(e: &Env, fan: &str) {
    // Off for adults, on for under-18s and for an account with no date of birth.
    let (_, saved) = call(e, "GET", SETTINGS, Some(fan), Value::Null).await;
    assert_eq!(
        saved["quiet"],
        json!({"on":false,"start":"22:00","end":"08:00"})
    );
    assert_eq!(saved["digest"], json!({"on":false,"hour":18}));
    for birth in ["current_date-interval '15 years'", "NULL"] {
        e.sql(sqlx::AssertSqlSafe(format!(
            "UPDATE users SET date_of_birth={birth} WHERE id='ho-fan'"
        )))
        .await;
        let (_, saved) = call(e, "GET", SETTINGS, Some(fan), Value::Null).await;
        assert_eq!(saved["quiet"]["on"], true, "{birth}");
    }
    let base = json!({"site":true,"push":true,"email":true});
    let with = |key: &str, value: Value| {
        let mut body = base.clone();
        body[key] = value;
        body
    };
    // A choice beats the default, and a save that leaves quiet hours out keeps it.
    let off = with("quiet", json!({"on":false,"start":"23:30","end":"06:15"}));
    let (status, _) = call(e, "PUT", SETTINGS, Some(fan), off).await;
    assert_eq!(status, StatusCode::OK);
    let (_, saved) = call(
        e,
        "PUT",
        SETTINGS,
        Some(fan),
        with("timezone", json!("Europe/Paris")),
    )
    .await;
    assert_eq!(
        saved["quiet"],
        json!({"on":false,"start":"23:30","end":"06:15"})
    );
    assert_eq!(saved["timezone"], "Europe/Paris");
    e.sql("UPDATE users SET date_of_birth='1990-01-01' WHERE id='ho-fan'")
        .await;
    for (key, value) in [
        ("quiet", json!({"on":true,"start":"22:00","end":"22:00"})),
        ("quiet", json!({"on":true,"start":"late","end":"08:00"})),
        ("digest", json!({"on":true,"hour":24})),
    ] {
        let (status, _) = call(e, "PUT", SETTINGS, Some(fan), with(key, value.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{key} {value}");
    }
    // A browser reports its zone on each visit, sometimes by its old name; one Postgres doesn't know
    // is ignored and never fails a save.
    for (zone, expected) in [
        ("Asia/Tokyo", "Asia/Tokyo"),
        ("Mars/Olympus", "Asia/Tokyo"),
        ("Asia/Calcutta", "Asia/Kolkata"),
    ] {
        let body = json!({"endpoint":"https://example.test/none","timezone":zone});
        let (status, _) = call(e, "PATCH", "/api/me/push", Some(fan), body).await;
        assert_eq!(status, StatusCode::OK);
        let (_, saved) = call(e, "GET", SETTINGS, Some(fan), Value::Null).await;
        assert_eq!(saved["timezone"], expected);
        let (status, saved) =
            call(e, "PUT", SETTINGS, Some(fan), with("timezone", json!(zone))).await;
        assert_eq!(status, StatusCode::OK, "{zone}");
        assert_eq!(saved["timezone"], expected);
    }
    // A stored zone the database no longer knows is cleared at startup.
    e.sql("UPDATE notification_settings SET timezone='Mars/Olympus' WHERE user_id='ho-fan'")
        .await;
    sver::alerts::forget_unknown_zones(&e.app.db).await.unwrap();
    let (_, saved) = call(e, "GET", SETTINGS, Some(fan), Value::Null).await;
    assert_eq!(saved["timezone"], "America/New_York");
}

async fn pushes_wait(e: &Env, app: &App, seen: &Seen) {
    quiet(e, true).await;
    start(e, "ho-owner", "ho-1", "LIVE", "0 seconds").await;
    start(e, "ho-other", "ho-2", "LIVE", "0 seconds").await;
    sver::alerts::fan_out(app).await.unwrap();
    for key in ["one", "two", "read"] {
        dm(e, "ho-fan", key).await;
    }
    let mut db = e.app.db.acquire().await.unwrap();
    sver::alerts::unmutable(
        &mut db,
        "ho-fan",
        None,
        "guild_decision",
        "hold",
        &json!({"title":"Guild leadership transferred","body":"Required","url":"/g/synthetic"}),
    )
    .await
    .unwrap();
    drop(db);
    assert_eq!(
        deliver(app, seen).await,
        ["Required"],
        "only the required notice ignores quiet hours"
    );
    assert!(deliver(app, seen).await.is_empty());
    // The rest arrives as one summary, without what was read or ended meanwhile.
    e.sql("UPDATE notifications SET read_at=now() WHERE event_key='dm:read'")
        .await;
    end(e, "ho-2").await;
    quiet(e, false).await;
    assert_eq!(
        deliver(app, seen).await,
        ["1 channel is live. New messages in 2 conversations."]
    );
    assert!(deliver(app, seen).await.is_empty(), "one summary, once");
    let (_, list) = call(e, "GET", "/api/me/notifications", None, Value::Null).await;
    assert!(list["items"].is_null());
    let listed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE kind='summary' AND site_visible",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap();
    assert_eq!(listed, 0, "the summary is a push, not a row in the list");
    // The app reads a one-part path with no query as a channel.
    let url: String =
        sqlx::query_scalar("SELECT payload->>'url' FROM notifications WHERE kind='summary'")
            .fetch_one(&e.app.db)
            .await
            .unwrap();
    assert_eq!(url, "/notifications?from=summary");
    // A single alert that waited arrives as itself.
    e.sql("DELETE FROM alert_sends").await;
    quiet(e, true).await;
    dm(e, "ho-fan", "alone").await;
    assert!(deliver(app, seen).await.is_empty());
    quiet(e, false).await;
    assert_eq!(deliver(app, seen).await, ["alone"]);
}

/// A held go-live respects what changed while it waited: the channel's bell, a follow, a ban and the
/// mature label. A guild's go-live needs no follow, and has no email.
async fn held_go_live(e: &Env, app: &App, seen: &Seen) {
    e.sql(
        "INSERT INTO guilds(id,slug,name,tag) VALUES('ho-guild','Hold_Guild','Hold Guild','HOLD')",
    )
    .await;
    e.sql("INSERT INTO stream_settings(owner_id,title) VALUES('ho-owner','Hold') ON CONFLICT DO NOTHING")
        .await;
    for (change, push, email) in [
        ("SELECT 1", true, true),
        ("UPDATE follows SET alerts=false", false, false),
        ("UPDATE follows SET alerts=true", true, true),
        (
            "INSERT INTO channel_restrictions(channel_id,user_id,kind) VALUES('ho-owner','ho-fan','ban')",
            false,
            false,
        ),
        ("DELETE FROM channel_restrictions", true, true),
        // An adult still hears about a mature stream; someone under 18 doesn't.
        ("UPDATE stream_settings SET mature=true", true, true),
        (
            "UPDATE users SET date_of_birth=current_date-interval '15 years' WHERE id='ho-fan'",
            false,
            false,
        ),
        ("UPDATE stream_settings SET mature=false", true, true),
        ("UPDATE broadcasts SET mature=true", false, false),
        ("UPDATE broadcasts SET mature=false", true, true),
        (
            "DELETE FROM follows WHERE following_id='ho-owner'",
            false,
            false,
        ),
        (
            "UPDATE notifications SET kind='guild_live',guild_id='ho-guild' WHERE user_id='ho-fan' AND broadcast_id='ho-1'",
            true,
            false,
        ),
        // They then follow the channel with its bell off.
        (
            "INSERT INTO follows(follower_id,following_id,alerts) VALUES('ho-fan','ho-owner',false)",
            false,
            false,
        ),
    ] {
        e.sql("DELETE FROM alert_sends").await;
        e.sql("DELETE FROM mail_jobs").await;
        e.sql("INSERT INTO held_alerts(user_id,medium,broadcast_id) SELECT 'ho-fan',m,'ho-1' FROM unnest(ARRAY['push','email']) m")
            .await;
        e.sql(change).await;
        assert_eq!(!deliver(app, seen).await.is_empty(), push, "push: {change}");
        assert_eq!(
            !mail(e, "ho-fan").await.is_empty(),
            email,
            "email: {change}"
        );
    }
    e.sql("UPDATE follows SET alerts=true").await;
    e.sql("UPDATE users SET date_of_birth='1990-01-01' WHERE id='ho-fan'")
        .await;
}

async fn caps(e: &Env, app: &App, seen: &Seen, fan: &str) {
    // A second phone gets every alert too, and doesn't count twice.
    phone(e, fan, 2).await;
    e.sql("DELETE FROM alert_sends").await;
    for key in ["a", "b", "c", "d", "e", "f"] {
        dm(e, "ho-fan", &format!("burst-{key}")).await;
    }
    let sent = deliver(app, seen).await;
    assert_eq!(sent.len(), 6, "three alerts on two phones: {sent:?}");
    assert!(deliver(app, seen).await.is_empty(), "over the hourly cap");
    // An hour later the rest is one summary.
    e.sql("UPDATE alert_sends SET sent_at=sent_at-interval '61 minutes'")
        .await;
    assert!(
        deliver(app, seen).await.is_empty(),
        "an hour's worth collects first"
    );
    e.sql("UPDATE held_alerts SET available_at=now()").await;
    assert_eq!(
        deliver(app, seen).await,
        ["New messages in 3 conversations."; 2]
    );
    // Four sent today: one more reaches the daily cap of five, and the next waits.
    dm(e, "ho-fan", "fifth").await;
    assert_eq!(deliver(app, seen).await, ["fifth"; 2]);
    e.sql("UPDATE alert_sends SET sent_at=now()-interval '2 hours'")
        .await;
    dm(e, "ho-fan", "sixth").await;
    assert!(deliver(app, seen).await.is_empty(), "over the daily cap");
    e.sql("UPDATE held_alerts SET available_at=now()").await;
    assert!(deliver(app, seen).await.is_empty(), "still over it");
    e.sql("UPDATE alert_sends SET sent_at=now()-interval '25 hours'")
        .await;
    assert_eq!(deliver(app, seen).await, ["sixth"; 2]);
}

async fn emails(e: &Env, app: &App, seen: &Seen) {
    // The go-live emails from the quiet hours above: one, for the stream still live at their end.
    let sent = mail(e, "ho-fan").await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "HoldOwner is live on S.V.E.R");
    assert!(
        sent[0].1.contains("HoldOwner (live now): "),
        "{}",
        sent[0].1
    );
    assert!(sent[0].1.contains("/unsubscribe?token="));
    held_go_live(e, app, seen).await;

    // With the digest on, each go-live waits for the chosen hour, ended or not.
    e.sql("DELETE FROM mail_jobs").await;
    e.sql("DELETE FROM held_alerts").await;
    end(e, "ho-1").await;
    e.sql("UPDATE broadcasts SET started_at=started_at-interval '7 hours'")
        .await;
    e.sql("UPDATE notification_settings SET quiet=false,digest=true,digest_hour=extract(hour FROM now() AT TIME ZONE 'UTC')")
        .await;
    start(e, "ho-owner", "ho-3", "LIVE", "0 seconds").await;
    start(e, "ho-other", "ho-4", "LIVE", "0 seconds").await;
    sver::alerts::fan_out(app).await.unwrap();
    deliver(app, seen).await;
    assert!(
        mail(e, "ho-fan").await.is_empty(),
        "held after today's hour, so it waits for tomorrow's"
    );
    end(e, "ho-3").await;
    e.sql("UPDATE held_alerts SET created_at=now()-interval '2 hours'")
        .await;
    // The person chose the digest's hour, so quiet hours don't move it.
    quiet(e, true).await;
    deliver(app, seen).await;
    deliver(app, seen).await;
    let sent = mail(e, "ho-fan").await;
    assert_eq!(sent.len(), 1, "one digest: {sent:?}");
    assert_eq!(sent[0].0, "2 channels you follow went live on S.V.E.R");
    let (live, ended) = (
        sent[0].1.find("HoldOther (live now): ").unwrap(),
        sent[0].1.find("HoldOwner: ").unwrap(),
    );
    assert!(live < ended, "live channels come first");
    // Turning go-live email off drops what was waiting.
    e.sql("DELETE FROM mail_jobs").await;
    e.sql("INSERT INTO held_alerts(user_id,medium,broadcast_id,created_at) VALUES('ho-fan','email','ho-4',now()-interval '2 hours')")
        .await;
    e.sql("UPDATE notification_settings SET email=false").await;
    deliver(app, seen).await;
    assert!(mail(e, "ho-fan").await.is_empty());
}
