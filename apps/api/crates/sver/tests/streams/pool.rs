//! No request may wait for a second database connection while it holds one: once enough people
//! arrive together, every connection is held by a request waiting for another, and the whole site
//! stalls. With a pool of one, such a request can never finish.
use super::{
    Env,
    chat::{call, id, person},
    live_with_an_editor,
};
use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::postgres::PgPoolOptions;
use std::time::Duration;

pub async fn exercise(e: &Env) {
    live_with_an_editor(e).await;
    let viewer = person(e, "pool-viewer", "PoolViewer", true).await;
    e.sql("INSERT INTO videos(id,owner_id,broadcast_id,kind,status,visibility,title,started_at,duration_ms) SELECT 'pool-'||kind,'stream-owner',b.id,kind,'READY',CASE kind WHEN 'VOD' THEN 'SUBSCRIBERS' ELSE 'PUBLIC' END,'Pool',now(),8000 FROM broadcasts b,(VALUES('VOD'),('HIGHLIGHT')) k(kind) WHERE b.owner_id='stream-owner' AND b.state='LIVE'").await;
    e.sql("INSERT INTO beacons(id,owner_id,clip_id,broadcast_id,source,status,title,seed,request_key) SELECT '00000000-0000-4000-8000-000000000001','stream-owner',id,broadcast_id,'CLIP','PUBLISHED','B',1,'pool-beacon' FROM videos WHERE id='pool-HIGHLIGHT'").await;
    let schema: String = sqlx::query_scalar("SELECT current_schema()::text")
        .fetch_one(&e.app.db)
        .await
        .unwrap();
    let mut app = e.app.clone();
    app.db = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(3))
        .connect_with(
            (*e.app.db.connect_options())
                .clone()
                .options([("search_path", schema)]),
        )
        .await
        .unwrap();
    let one = Env {
        app,
        fake: e.fake.clone(),
        cookie: e.cookie.clone(),
        proof: Default::default(),
    };
    let mut stalled = Vec::new();
    let mut check = |what: String, status: StatusCode, body: Value| {
        if status == StatusCode::INTERNAL_SERVER_ERROR || status == StatusCode::NOT_FOUND {
            stalled.push(format!("{what}: {status} {body}"));
        }
    };
    let reads = [
        "/api/auth/me",
        "/api/me/alerts",
        "/api/me/following",
        "/api/discovery/home",
        "/api/discovery/live",
        "/api/discovery/browse",
        "/api/search?q=streamer",
        "/api/search/channels?q=str",
        "/api/channels/streamer",
        "/api/channels/streamer/about",
        "/api/channels/streamer/live",
        "/api/channels/streamer/chat",
        "/api/channels/streamer/outside-emotes",
        "/api/channels/streamer/skills",
        "/api/channels/streamer/suggestions",
        "/api/channels/streamer/recording",
        "/api/channels/streamer/videos",
        "/api/channels/streamer/beacons",
        "/api/channels/streamer/followers",
        "/api/users/streamer/card",
        "/api/videos/pool-VOD",
        "/api/videos/pool-HIGHLIGHT",
        "/api/beacons/feed",
        "/api/beacons/shelf",
        "/api/beacons/00000000-0000-4000-8000-000000000001",
        "/api/wall",
        "/api/factions/war",
        "/api/factions/aetheron",
    ];
    for path in reads {
        for (who, token) in [
            ("signed out", None),
            ("viewer", Some(viewer.as_str())),
            ("owner", Some(e.cookie.as_str())),
        ] {
            // `me` pages answer 401 signed out, a subscribers' recording 403; neither is a stall.
            let (status, body) = call(&one, "GET", path, token, Value::Null).await;
            check(format!("GET {path} ({who})"), status, body);
        }
    }
    let message = json!({"id": id(), "body": "!marker hello"});
    e.sql("INSERT INTO video_objects(key,video_id,content_type,ready) SELECT 'pool/'||n,'pool-HIGHLIGHT','video/mp2t',true FROM generate_series(0,7) n").await;
    e.sql("INSERT INTO video_segments(id,video_id,object_key,source_identity,start_ms,duration_ms,wall_start) SELECT 'pool-'||n,'pool-HIGHLIGHT','pool/'||n,'pool-'||n,n*1000,1000,now() FROM generate_series(0,7) n").await;
    let cut = json!({"kind": "CLIP", "title": "A moment", "start_ms": 0, "end_ms": 6000, "request_id": uuid::Uuid::new_v4().to_string()});
    let report =
        |kind: &str, id: &str| json!({"target_type": kind, "target_id": id, "reason": "spam"});
    for (method, path, token, body) in [
        ("POST", "/api/channels/streamer/chat", &e.cookie, message),
        ("PUT", "/api/follows/streamer", &viewer, Value::Null),
        ("DELETE", "/api/follows/streamer", &viewer, Value::Null),
        ("PUT", "/api/blocks/streamer", &viewer, Value::Null),
        ("DELETE", "/api/blocks/streamer", &viewer, Value::Null),
        ("POST", "/api/videos/pool-HIGHLIGHT/cuts", &viewer, cut),
        (
            "POST",
            "/api/reports",
            &viewer,
            report("highlight", "pool-HIGHLIGHT"),
        ),
        (
            "POST",
            "/api/reports",
            &viewer,
            report("beacon", "00000000-0000-4000-8000-000000000001"),
        ),
    ] {
        let (status, answer) = call(&one, method, path, Some(token), body).await;
        if !status.is_success() {
            stalled.push(format!("{method} {path}: {status} {answer}"));
        }
    }
    assert!(stalled.is_empty(), "{}", stalled.join("\n"));
    returning_member(e, &viewer).await;
}

/// A page saving a returning member's visit must not hold their session while it waits for their
/// account: requests that change something lock the account first, then the session.
async fn returning_member(e: &Env, token: &str) {
    e.sql("UPDATE users SET last_seen_at=now()-interval '2 days' WHERE id='pool-viewer'")
        .await;
    e.sql("UPDATE sessions SET last_seen_at=now()-interval '2 days' WHERE user_id='pool-viewer'")
        .await;
    let mut change = e.app.db.begin().await.unwrap();
    let pid: i32 =
        sqlx::query_scalar("SELECT pg_backend_pid() FROM users WHERE id='pool-viewer' FOR UPDATE")
            .fetch_one(&mut *change)
            .await
            .unwrap();
    let page = call(
        e,
        "GET",
        "/api/channels/streamer/about",
        Some(token),
        Value::Null,
    );
    let save = async {
        // Until the page is waiting for the account.
        for _ in 0..200 {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE $1=ANY(pg_blocking_pids(pid)))",
            )
            .bind(pid)
            .fetch_one(&e.app.db)
            .await
            .unwrap();
            if waiting {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        sqlx::query("UPDATE sessions SET last_seen_at=now() WHERE user_id='pool-viewer'")
            .execute(&mut *change)
            .await?;
        change.commit().await
    };
    let ((status, body), saved) = tokio::join!(page, save);
    assert!(saved.is_ok(), "{saved:?}");
    assert_eq!(status, StatusCode::OK, "{body}");
}
