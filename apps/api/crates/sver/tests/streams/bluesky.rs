//! Bluesky go-live posts (docs/COMMUNITY.md "Bluesky go-live posts") against a fake Bluesky:
//! linking with an app password, off until turned on, one post per broadcast under the go-live
//! throttle, a revoked password pausing posts, and unlinking.
use super::*;
use axum::response::IntoResponse;

#[derive(Default)]
pub struct Fake {
    password: String,
    down: bool,
    /// Extra bytes in the DID document and in a new session's answer.
    padding: (usize, usize),
    /// The answer that breaks off partway: "did", "session" or "post".
    cut: &'static str,
    sessions: usize,
    posts: Vec<Value>,
}
type Shared = Arc<Mutex<Fake>>;

/// A success whose connection fails before the body ends.
fn cut_off() -> axum::response::Response {
    use futures_util::StreamExt;
    let parts = [Ok("{"), Err(std::io::Error::other("synthetic"))];
    // A pause before the failure, so the headers and the first part really go out.
    let parts = futures_util::stream::iter(parts).then(|part| async {
        if part.is_err() {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        part
    });
    axum::body::Body::from_stream(parts).into_response()
}

fn fake(state: Shared, address: SocketAddr) -> Router {
    let (a, b, c) = (state.clone(), state.clone(), state);
    Router::new()
        .route(
            "/xrpc/com.atproto.identity.resolveHandle",
            get(|uri: axum::http::Uri| async move {
                if uri.query() == Some("handle=streamer.test") {
                    (StatusCode::OK, Json(json!({"did": "did:plc:streamer"})))
                } else {
                    (StatusCode::BAD_REQUEST, Json(json!({"error": "InvalidRequest"})))
                }
            }),
        )
        .route(
            "/did:plc:streamer",
            get(move || async move {
                let s = c.lock().unwrap();
                if s.cut == "did" {
                    return cut_off();
                }
                let padding = "x".repeat(s.padding.0);
                Json(json!({"id": "did:plc:streamer", "padding": padding, "service": [
                    {"id": "#atproto_pds", "type": "AtprotoPersonalDataServer", "serviceEndpoint": format!("http://{address}/")}
                ]})).into_response()
            }),
        )
        .route(
            "/xrpc/com.atproto.server.createSession",
            post(move |Json(body): Json<Value>| async move {
                let mut s = a.lock().unwrap();
                s.sessions += 1;
                if s.cut == "session" {
                    return cut_off();
                }
                if body["identifier"] == "did:plc:streamer" && body["password"] == s.password.as_str() {
                    (StatusCode::OK, Json(json!({"did": "did:plc:streamer", "handle": "streamer.test", "accessJwt": "access-1", "refreshJwt": "refresh-1", "padding": "x".repeat(s.padding.1)}))).into_response()
                } else {
                    (StatusCode::UNAUTHORIZED, Json(json!({"error": "AuthenticationRequired"}))).into_response()
                }
            }),
        )
        .route(
            "/xrpc/com.atproto.repo.createRecord",
            post(move |headers: axum::http::HeaderMap, Json(body): Json<Value>| async move {
                let mut s = b.lock().unwrap();
                if s.down {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
                assert_eq!(headers["authorization"], "Bearer access-1");
                s.posts.push(body);
                if s.cut == "post" {
                    return cut_off();
                }
                Json(json!({"uri": "at://did:plc:streamer/app.bsky.feed.post/1", "cid": "c1"})).into_response()
            }),
        )
}

async fn live(e: &Env, id: &str, state: &str, started: &str) {
    sqlx::query("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline) VALUES($1,'stream-owner',$1,1,$2,'s','v','c',now()-$3::interval,now(),now())")
        .bind(id).bind(state).bind(started).execute(&e.app.db).await.unwrap();
}
async fn queued(e: &Env) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM bluesky_posts")
        .fetch_one(&e.app.db)
        .await
        .unwrap()
}

pub async fn exercise(e: &Env) {
    let state: Shared = Arc::default();
    state.lock().unwrap().password = "abcd-efgh-ijkl-mnop".into();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let service = fake(state.clone(), address);
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    // SAFETY: tests that set these hold OUTSIDE_APIS.
    unsafe {
        std::env::set_var("BLUESKY_APPVIEW", format!("http://{address}"));
        std::env::set_var("BLUESKY_PLC", format!("http://{address}"));
    }
    e.sql("INSERT INTO stream_settings(owner_id,title,category_id) VALUES('stream-owner','Speedrun night','minecraft') ON CONFLICT(owner_id) DO UPDATE SET title=EXCLUDED.title,category_id=EXCLUDED.category_id").await;

    assert_eq!(
        e.call("GET", "/api/me/bluesky", Value::Null).await,
        json!({"account": null})
    );
    // A handle that can't be one, something that isn't an app password, a handle Bluesky doesn't
    // know and a wrong app password all link nothing, each naming its field.
    for (body, field) in [
        (
            json!({"handle": "nodot", "app_password": "abcd-efgh-ijkl-mnop"}),
            "handle",
        ),
        (
            json!({"handle": "streamer.test", "app_password": "my-real-password"}),
            "app_password",
        ),
        (
            json!({"handle": "nobody.test", "app_password": "abcd-efgh-ijkl-mnop"}),
            "handle",
        ),
        (
            json!({"handle": "streamer.test", "app_password": "zzzz-zzzz-zzzz-zzzz"}),
            "app_password",
        ),
    ] {
        let (status, answer) = e
            .request("PUT", "/api/me/bluesky", body.clone(), true, true, false)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(answer["field"], field, "{body} {answer}");
    }
    // The account picks the server that answers, so an oversized answer links nothing.
    for padding in [(100_000, 0), (0, 100_000)] {
        state.lock().unwrap().padding = padding;
        let (status, answer) = e
            .request(
                "PUT",
                "/api/me/bluesky",
                json!({"handle": "streamer.test", "app_password": "abcd-efgh-ijkl-mnop"}),
                true,
                true,
                false,
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{padding:?} {answer}");
    }
    state.lock().unwrap().padding = (0, 0);
    e.sql("DELETE FROM rate_limits").await;
    // An answer cut off partway is a network failure: try again, nothing is wrong with the password.
    for cut in ["did", "session"] {
        state.lock().unwrap().cut = cut;
        let (status, answer) = e
            .request(
                "PUT",
                "/api/me/bluesky",
                json!({"handle": "streamer.test", "app_password": "abcd-efgh-ijkl-mnop"}),
                true,
                true,
                false,
            )
            .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{cut} {answer}");
    }
    state.lock().unwrap().cut = "";
    e.sql("DELETE FROM rate_limits").await;
    // Linked, sealed, and off until the streamer turns it on.
    let linked = e
        .call(
            "PUT",
            "/api/me/bluesky",
            json!({"handle": "@Streamer.Test", "app_password": " ABCD-efgh-ijkl-mnop "}),
        )
        .await;
    assert_eq!(
        linked,
        json!({"account": {"handle": "streamer.test", "post_live": false, "problem": null}})
    );
    let stored: String = sqlx::query_scalar("SELECT app_password FROM bluesky_accounts")
        .fetch_one(&e.app.db)
        .await
        .unwrap();
    assert!(!stored.contains("abcd"));
    assert_eq!(
        sec::unseal(&e.app, "bluesky", &stored).unwrap(),
        "abcd-efgh-ijkl-mnop"
    );
    live(e, "bs-off", "LIVE", "8 hours").await;
    sver::alerts::fan_out(&e.app).await.unwrap();
    assert_eq!(queued(e).await, 0, "off by default");
    e.sql("UPDATE broadcasts SET state='ENDED',ended_at=now(),end_reason='test' WHERE id='bs-off'")
        .await;

    // On: one post per broadcast, with the title, category and a working link.
    let on = e
        .call("PATCH", "/api/me/bluesky", json!({"post_live": true}))
        .await;
    assert_eq!(on["account"]["post_live"], true);
    live(e, "bs-live", "LIVE", "0 seconds").await;
    sver::alerts::fan_out(&e.app).await.unwrap();
    sver::alerts::fan_out(&e.app).await.unwrap();
    sver::bluesky::tick(&e.app).await.unwrap();
    sver::bluesky::tick(&e.app).await.unwrap();
    let posts = std::mem::take(&mut state.lock().unwrap().posts);
    assert_eq!(posts.len(), 1, "{posts:?}");
    let record = &posts[0]["record"];
    let link = format!("{}/Streamer", e.app.config.origin);
    assert_eq!(posts[0]["repo"], "did:plc:streamer");
    assert_eq!(posts[0]["collection"], "app.bsky.feed.post");
    assert_eq!(
        record["text"],
        format!("Streamer is live on S.V.E.R: Speedrun night (Minecraft)\n{link}")
    );
    assert_eq!(record["facets"][0]["features"][0]["uri"], link.as_str());
    let delivered: (Option<String>, Option<String>) =
        sqlx::query_as("SELECT uri,error FROM bluesky_posts WHERE broadcast_id='bs-live'")
            .fetch_one(&e.app.db)
            .await
            .unwrap();
    assert_eq!(
        delivered,
        (
            Some("at://did:plc:streamer/app.bsky.feed.post/1".into()),
            None
        )
    );

    // Bluesky down: retried later, not given up.
    e.sql(
        "UPDATE broadcasts SET state='ENDED',ended_at=now(),end_reason='test' WHERE id='bs-live'",
    )
    .await;
    state.lock().unwrap().down = true;
    live(e, "bs-down", "LIVE", "0 seconds").await;
    e.sql("INSERT INTO bluesky_posts(broadcast_id,channel_id) VALUES('bs-down','stream-owner')")
        .await;
    sver::bluesky::tick(&e.app).await.unwrap();
    let retry: (i32, bool) = sqlx::query_as("SELECT attempts,available_at>now() AND available_at<>'infinity' FROM bluesky_posts WHERE broadcast_id='bs-down'")
        .fetch_one(&e.app.db).await.unwrap();
    assert_eq!(retry, (1, true));
    state.lock().unwrap().down = false;
    // A sign-in cut off partway is retried too. Once a post is accepted it's never sent again, even
    // when that answer is cut off.
    for (cut, posts) in [("session", 0), ("post", 1), ("", 1)] {
        state.lock().unwrap().cut = cut;
        e.sql("UPDATE bluesky_posts SET available_at=now() WHERE broadcast_id='bs-down' AND delivered_at IS NULL")
            .await;
        sver::bluesky::tick(&e.app).await.unwrap();
        assert_eq!(state.lock().unwrap().posts.len(), posts, "{cut:?}");
    }
    state.lock().unwrap().posts.clear();
    assert_eq!(
        e.call("GET", "/api/me/bluesky", Value::Null).await["account"]["problem"],
        Value::Null
    );
    e.sql("UPDATE bluesky_posts SET delivered_at=NULL WHERE broadcast_id='bs-down'")
        .await;
    // A stream that ended before its post went out gets none.
    e.sql(
        "UPDATE broadcasts SET state='ENDED',ended_at=now(),end_reason='test' WHERE id='bs-down'",
    )
    .await;
    e.sql("UPDATE bluesky_posts SET available_at=now() WHERE broadcast_id='bs-down'")
        .await;
    sver::bluesky::tick(&e.app).await.unwrap();
    assert!(state.lock().unwrap().posts.is_empty());

    // A revoked app password pauses posting and shows in Studio until the streamer links again.
    state.lock().unwrap().password = "wxyz-wxyz-wxyz-wxyz".into();
    live(e, "bs-revoked", "LIVE", "0 seconds").await;
    e.sql("INSERT INTO bluesky_posts(broadcast_id,channel_id) VALUES('bs-revoked','stream-owner')")
        .await;
    sver::bluesky::tick(&e.app).await.unwrap();
    let mine = e.call("GET", "/api/me/bluesky", Value::Null).await;
    assert!(
        mine["account"]["problem"]
            .as_str()
            .unwrap()
            .contains("link your account again"),
        "{mine}"
    );
    let (status, _) = e
        .request(
            "PATCH",
            "/api/me/bluesky",
            json!({"post_live": true}),
            true,
            true,
            false,
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(state.lock().unwrap().posts.is_empty());
    let again = e
        .call(
            "PUT",
            "/api/me/bluesky",
            json!({"handle": "streamer.test", "app_password": "wxyz-wxyz-wxyz-wxyz"}),
        )
        .await;
    assert_eq!(
        again,
        json!({"account": {"handle": "streamer.test", "post_live": true, "problem": null}})
    );

    // Unlinking forgets the account and drops posts not yet sent.
    e.sql("UPDATE broadcasts SET state='ENDED',ended_at=now(),end_reason='test' WHERE id='bs-revoked'").await;
    live(e, "bs-last", "LIVE", "0 seconds").await;
    e.sql("INSERT INTO bluesky_posts(broadcast_id,channel_id) VALUES('bs-last','stream-owner')")
        .await;
    assert_eq!(
        e.call("DELETE", "/api/me/bluesky", Value::Null).await,
        json!({"account": null})
    );
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM bluesky_posts WHERE delivered_at IS NULL AND available_at<>'infinity'")
        .fetch_one(&e.app.db).await.unwrap();
    assert_eq!(left, 0);
    let (status, _) = e
        .request(
            "PATCH",
            "/api/me/bluesky",
            json!({"post_live": true}),
            true,
            true,
            false,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
