//! Go-live email waits behind account mail, goes out in groups, and is never sent twice.
use super::Env;
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use sver::security as sec;

/// One request to the stand-in provider: its idempotency key and who it was to.
type Sent = Arc<Mutex<Vec<(String, Vec<String>)>>>;

async fn queue(e: &Env, id: &str, to: &str, bulk: bool) {
    let mail = json!({"to":[to],"subject":"S","text":"T"});
    sqlx::query("INSERT INTO mail_jobs(id,payload,expires_at,bulk,available_at) VALUES($1,$2,now()+interval '2 hours',$3,now()-CASE WHEN $3 THEN interval '1 minute' ELSE interval '0' END)")
        .bind(id)
        .bind(sec::seal(&e.app, "mail", &mail.to_string()).unwrap())
        .bind(bulk)
        .execute(&e.app.db)
        .await
        .unwrap();
}
async fn left(e: &Env) -> Vec<(String, i32)> {
    sqlx::query_as("SELECT id,attempts FROM mail_jobs ORDER BY id")
        .fetch_all(&e.app.db)
        .await
        .unwrap()
}

pub async fn exercise(e: &Env) {
    let sent = Sent::default();
    let down = Arc::new(Mutex::new(false));
    let handler = |sent: Sent, down: Arc<Mutex<bool>>| {
        post(async move |headers: HeaderMap, Json(body): Json<Value>| {
            let mails = body.as_array().cloned().unwrap_or(vec![body]);
            let to: Vec<String> = mails
                .iter()
                .map(|m| m["to"][0].as_str().unwrap().to_string())
                .collect();
            let bad = to.iter().any(|t| t == "bad");
            let key = headers["idempotency-key"].to_str().unwrap().to_string();
            sent.lock().unwrap().push((key, to));
            let status = if *down.lock().unwrap() {
                StatusCode::INTERNAL_SERVER_ERROR
            } else if bad {
                StatusCode::UNPROCESSABLE_ENTITY
            } else {
                StatusCode::OK
            };
            (status, Json(json!({})))
        })
    };
    let router = Router::new()
        .route("/emails", handler(sent.clone(), down.clone()))
        .route("/emails/batch", handler(sent.clone(), down.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut config = (*e.app.config).clone();
    config.resend_key = "synthetic".into();
    config.resend_url = format!("http://{address}/emails");
    config.mail_daily_limit = 0;
    let sender = sver::App::new(e.app.db.clone(), config.clone())
        .await
        .unwrap();
    e.sql("DELETE FROM mail_jobs").await;

    // A sign-up's email queued after a big go-live still goes first; the rest go 100 at a time.
    for i in 0..150 {
        queue(e, &format!("live-{i:03}"), &format!("fan{i}"), true).await;
    }
    queue(e, "verify", "new-member", false).await;
    sver::jobs::send_mail(&sender).await;
    let requests = std::mem::take(&mut *sent.lock().unwrap());
    assert_eq!(requests[0].1, ["new-member"]);
    let sizes: Vec<usize> = requests[1..].iter().map(|r| r.1.len()).collect();
    assert_eq!(sizes, [100, 50]);
    assert!(left(e).await.is_empty());

    // While the provider is down nothing is lost, and the retry is the same group under the same
    // key even when more mail has joined the queue since.
    *down.lock().unwrap() = true;
    for i in 0..3 {
        queue(e, &format!("retry-{i}"), &format!("fan{i}"), true).await;
    }
    sver::jobs::send_mail(&sender).await;
    *down.lock().unwrap() = false;
    queue(e, "later", "late-fan", true).await;
    e.sql("UPDATE mail_jobs SET available_at=now()").await;
    sver::jobs::send_mail(&sender).await;
    let requests = std::mem::take(&mut *sent.lock().unwrap());
    assert_eq!(requests.len(), 3, "{requests:?}");
    let same: Vec<_> = requests.iter().filter(|r| **r == requests[0]).collect();
    assert_eq!((same.len(), requests[0].1.len()), (2, 3), "{requests:?}");
    assert!(left(e).await.is_empty());

    // One address the provider refuses doesn't stop the others.
    for (id, to) in [("a", "fan1"), ("b", "bad"), ("c", "fan2")] {
        queue(e, id, to, true).await;
    }
    sver::jobs::send_mail(&sender).await;
    assert_eq!(left(e).await, [("b".to_string(), 2)]);
    e.sql("DELETE FROM mail_jobs").await;

    // On a plan with 10 emails a day, go-live email stops at 6 and account email keeps going. Of
    // those waiting, the person no push reaches is first.
    config.mail_daily_limit = 10;
    let small = sver::App::new(e.app.db.clone(), config).await.unwrap();
    e.sql("DELETE FROM mail_days").await;
    sent.lock().unwrap().clear();
    super::chat::person(e, "bm-phone", "BulkPhone", true).await;
    e.sql("INSERT INTO expo_devices(id,user_id,token) VALUES('bm-device','bm-phone','sealed')")
        .await;
    for i in 0..8 {
        queue(e, &format!("day-{i}"), &format!("fan{i}"), true).await;
    }
    e.sql("UPDATE mail_jobs SET user_id='bm-phone' WHERE id<'day-7'")
        .await;
    queue(e, "welcome", "new-member", false).await;
    sver::jobs::send_mail(&small).await;
    queue(e, "reset", "old-member", false).await;
    sver::jobs::send_mail(&small).await;
    let requests = std::mem::take(&mut *sent.lock().unwrap());
    let sizes: Vec<usize> = requests.iter().map(|r| r.1.len()).collect();
    assert_eq!(sizes, [1, 5, 1], "{requests:?}");
    assert!(requests[1].1.contains(&"fan7".to_string()), "{requests:?}");
    assert_eq!(left(e).await.len(), 3);
    // The next day there is room again.
    e.sql("UPDATE mail_days SET day=day-1").await;
    sver::jobs::send_mail(&small).await;
    assert!(left(e).await.is_empty());

    // A group that filled go-live email's share and failed once still goes out after more account
    // email, under the same key, and nothing new joins it.
    e.sql("DELETE FROM mail_days").await;
    sent.lock().unwrap().clear();
    *down.lock().unwrap() = true;
    for i in 0..8 {
        queue(e, &format!("full-{i}"), &format!("fan{i}"), true).await;
    }
    sver::jobs::send_mail(&small).await;
    *down.lock().unwrap() = false;
    queue(e, "reset", "old-member", false).await;
    e.sql("UPDATE mail_jobs SET available_at=now()").await;
    sver::jobs::send_mail(&small).await;
    let requests = std::mem::take(&mut *sent.lock().unwrap());
    let sizes: Vec<usize> = requests.iter().map(|r| r.1.len()).collect();
    assert_eq!(sizes, [6, 1, 6], "{requests:?}");
    assert_eq!(requests[0], requests[2]);
    assert_eq!(left(e).await.len(), 2);
    e.sql("DELETE FROM mail_jobs").await;
    server.abort();
}
