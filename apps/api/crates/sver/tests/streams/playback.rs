//! Playback state and heartbeat viewer counting, against a synthetic LIVE broadcast.
use super::Env;
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use std::net::SocketAddr;
use tower::ServiceExt;

async fn guest(e: &Env, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    e.request(method, path, body, false, true, false).await
}
async fn beat(e: &Env, browser: &str) -> (StatusCode, Value) {
    // Guests pass the (synthetic) security check; integrity.rs covers failing it.
    guest(
        e,
        "POST",
        "/api/channels/streamer/live/beat",
        json!({"broadcast_id":"play-1","browser_id":browser,"visible":true,"turnstile":"pass"}),
    )
    .await
}

pub async fn exercise(e: &Env) {
    let mut tx = e.app.db.begin().await.unwrap();
    sver::profiles::ensure_profile(&mut tx, "stream-owner")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (status, _) = guest(e, "GET", "/api/channels/nobody-here/live", Value::Null).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, offline) = guest(e, "GET", "/api/channels/Streamer/live", Value::Null).await;
    assert_eq!(offline, json!({"live":false}));
    // The OBS overlay feed: public, readable from a local file, nothing but page-level numbers.
    let overlay = || async {
        let response = sver::router(e.app.clone())
            .oneshot(
                Request::get("/api/channels/streamer/overlay")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["access-control-allow-origin"], "*");
        let bytes = http_body_util::BodyExt::collect(response.into_body())
            .await
            .unwrap()
            .to_bytes();
        serde_json::from_slice::<Value>(&bytes).unwrap()
    };
    assert_eq!(
        overlay().await,
        json!({"isLive":false,"stream":null,"stats":{"followerCount":0}})
    );

    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline) VALUES('play-1','stream-owner','pub-play',1,'STARTING','s','v','c',now(),now(),now()+interval '15 seconds')").await;
    let (_, starting) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(starting["live"], false, "STARTING is not public");
    assert!(
        guest(e, "GET", "/api/discovery/home", Value::Null).await.1["live"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(beat(e, "browser-aaaaaaaaaaaa").await.1["recorded"], false);

    e.sql("UPDATE broadcasts SET state='LIVE' WHERE id='play-1'")
        .await;
    let (_, live) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(live["live"], true);
    let on_air = overlay().await;
    assert_eq!(
        (&on_air["isLive"], &on_air["stream"]["title"]),
        (&json!(true), &live["title"])
    );
    assert_eq!(live["title"], "Streamer's stream");
    assert_eq!(live["viewers"], 0);
    let (status, directory) = guest(e, "GET", "/api/discovery/home", Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(directory["live"][0]["username"], "Streamer");
    assert_eq!(directory["live"][0]["viewers"], 0);
    assert!(
        !directory.to_string().contains("pub-play"),
        "Directory exposes no playback identifiers"
    );
    e.sql(
        "UPDATE profiles SET restricted_until=now()+interval '1 day' WHERE user_id='stream-owner'",
    )
    .await;
    assert!(
        guest(e, "GET", "/api/discovery/home", Value::Null).await.1["live"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    e.sql("UPDATE profiles SET restricted_until=NULL WHERE user_id='stream-owner'")
        .await;
    assert_eq!(live["is_owner"], false);
    assert_eq!(
        live["playback"],
        json!({"webrtc":"https://media.example/rtc/v1/whep/?app=rebuild&stream=pub-play","hls":"https://media.example/rebuild/pub-play.m3u8","preferred":"webrtc","low":null})
    );
    assert!(!live.to_string().contains("key="), "no secret in playback");
    let (_, hls_only) = guest(
        e,
        "GET",
        "/api/channels/streamer/live?transport=hls",
        Value::Null,
    )
    .await;
    assert_eq!(
        hls_only["playback"]["preferred"], "hls",
        "a viewer may ask for HLS"
    );
    // Captions: offered once the probe has found caption data in the video.
    assert_eq!(live["captions"], false);
    e.sql("UPDATE broadcasts SET health=health||'{\"captions\":true}' WHERE public_id='pub-play'")
        .await;
    let (_, captioned) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(captioned["captions"], true);
    // B-frames: SRS drops them on WebRTC, so the player is pointed at HLS (WebRTC stays a fallback).
    e.sql("UPDATE broadcasts SET health=health||'{\"b_frames_seen\":true}' WHERE public_id='pub-play'")
        .await;
    let (_, reordered) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(reordered["playback"]["preferred"], "hls");
    assert!(reordered["playback"]["webrtc"].is_string());
    e.sql("UPDATE broadcasts SET health=health-'b_frames_seen' WHERE public_id='pub-play'")
        .await;
    // The channel's default caption style: medium, centered near the bottom, until the owner saves one.
    assert_eq!(
        captioned["caption_style"],
        json!({"size":"m","x":0.5,"y":0.85})
    );
    for bad in [
        json!({"size":"xl","x":0.5,"y":0.5}),
        json!({"size":"s","x":1.5,"y":0.5}),
        json!({"size":"s","x":0.5,"y":-0.25}),
    ] {
        let (status, _) = e
            .request("PUT", "/api/me/stream/captions", bad, true, true, false)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = guest(
        e,
        "PUT",
        "/api/me/stream/captions",
        json!({"size":"l","x":0.25,"y":0.5}),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "only the owner sets the default"
    );
    e.call(
        "PUT",
        "/api/me/stream/captions",
        json!({"size":"l","x":0.25,"y":0.5}),
    )
    .await;
    let (_, styled) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(
        styled["caption_style"],
        json!({"size":"l","x":0.25,"y":0.5})
    );
    // Over the WebRTC limit the broadcast is on the CDN: no WHEP URL is offered.
    e.sql("UPDATE broadcasts SET delivery='cdn' WHERE public_id='pub-play'")
        .await;
    let (_, scaled) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(
        scaled["playback"],
        json!({"webrtc":null,"hls":"https://media.example/rebuild/pub-play.m3u8","preferred":"hls","low":null})
    );
    e.sql("UPDATE broadcasts SET delivery='webrtc' WHERE public_id='pub-play'")
        .await;
    // Paid promotion: the player reads the broadcast's own label.
    assert_eq!(scaled["paid_promotion"], false);
    e.sql("UPDATE broadcasts SET paid_promotion=true WHERE public_id='pub-play'")
        .await;
    let (_, promoted) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(promoted["paid_promotion"], true, "{promoted}");
    // So do the cards on the streamer's faction page.
    e.sql("INSERT INTO faction_members(user_id,faction,chosen_at,joined_at) VALUES('stream-owner','myria',now(),now())")
        .await;
    let (_, hub) = guest(e, "GET", "/api/factions/myria", Value::Null).await;
    assert_eq!(hub["live"][0]["paid_promotion"], true, "{}", hub["live"]);
    e.sql("DELETE FROM faction_members WHERE user_id='stream-owner'")
        .await;
    e.sql("UPDATE broadcasts SET paid_promotion=false WHERE public_id='pub-play'")
        .await;
    // Mature label: guests and adults get playback behind a warning; an under-18 account gets
    // neither playback nor chat.
    e.sql("INSERT INTO stream_settings(owner_id,title,mature) VALUES('stream-owner','Streamer''s stream',true) ON CONFLICT(owner_id) DO UPDATE SET mature=true")
        .await;
    let minor = super::chat::person(e, "minor-viewer", "MinorViewer", true).await;
    e.sql(
        "UPDATE users SET date_of_birth=current_date-interval '15 years' WHERE id='minor-viewer'",
    )
    .await;
    let adult = super::chat::person(e, "adult-viewer", "AdultViewer", true).await;
    let (_, labeled) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(
        (&labeled["mature"], labeled["playback"].is_object()),
        (&json!(true), true)
    );
    let call = |token| {
        super::chat::call(
            e,
            "GET",
            "/api/channels/streamer/live",
            Some(token),
            Value::Null,
        )
    };
    let (_, young) = call(&minor).await;
    assert_eq!(
        (&young["mature_blocked"], &young["playback"]),
        (&json!(true), &Value::Null)
    );
    assert!(call(&adult).await.1["playback"].is_object());
    assert_eq!(call(&adult).await.1["mature_warn"], true);
    let prefer = |token, skip| {
        super::chat::call(
            e,
            "PUT",
            "/api/me/preferences",
            Some(token),
            json!({"skip_mature_warning": skip}),
        )
    };
    assert_eq!(
        prefer(&minor, true).await.0,
        StatusCode::BAD_REQUEST,
        "adults only"
    );
    assert_eq!(prefer(&adult, true).await.0, StatusCode::OK);
    assert_eq!(call(&adult).await.1["mature_warn"], false, "Don't warn me");
    // An account with no date of birth on file (some imported accounts) counts as under 18 until
    // it adds one, once; nobody can change one already on file.
    let unknown = super::chat::person(e, "dob-unknown", "DobUnknown", true).await;
    e.sql("UPDATE users SET date_of_birth=NULL WHERE id='dob-unknown'")
        .await;
    assert_eq!(call(&unknown).await.1["mature_blocked"], true);
    let birth = |token, dob: &str| {
        super::chat::call(
            e,
            "PUT",
            "/api/me/preferences",
            Some(token),
            json!({"date_of_birth": dob}),
        )
    };
    assert_eq!(
        birth(&unknown, "1990-05-01").await.1["date_of_birth_on_file"],
        true
    );
    assert!(call(&unknown).await.1["playback"].is_object());
    assert_eq!(
        birth(&unknown, "2015-05-01").await.0,
        StatusCode::BAD_REQUEST,
        "set once"
    );
    assert_eq!(
        birth(&minor, "1990-05-01").await.0,
        StatusCode::BAD_REQUEST,
        "a minor can't age up"
    );
    let chat = |token| {
        super::chat::call(
            e,
            "GET",
            "/api/channels/streamer/chat",
            Some(token),
            Value::Null,
        )
    };
    assert_eq!(
        chat(&minor).await.0,
        StatusCode::FORBIDDEN,
        "chat is closed to under-18"
    );
    assert_eq!(chat(&adult).await.0, StatusCode::OK);
    let post = super::chat::call(
        e,
        "POST",
        "/api/channels/streamer/chat",
        Some(&minor),
        json!({"id": super::chat::id(), "body": "hi"}),
    )
    .await;
    assert_eq!(post.0, StatusCode::FORBIDDEN);
    e.sql("UPDATE stream_settings SET mature=false WHERE owner_id='stream-owner'")
        .await;
    let (_, channel) = guest(e, "GET", "/api/channels/streamer", Value::Null).await;
    assert_eq!(channel["channel"]["live"], true, "channel page shows live");
    let (_, card) = guest(e, "GET", "/api/users/streamer/card", Value::Null).await;
    assert_eq!(card["live"], true, "user card shows live");

    // Guests count once per browser; repeats renew rather than add.
    assert_eq!(beat(e, "browser-aaaaaaaaaaaa").await.1["recorded"], true);
    assert_eq!(beat(e, "browser-aaaaaaaaaaaa").await.1["recorded"], true);
    assert_eq!(beat(e, "browser-bbbbbbbbbbbb").await.1["recorded"], true);
    assert_eq!(beat(e, "short").await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        beat(e, "browser-<script>-xxxxxx").await.0,
        StatusCode::BAD_REQUEST
    );
    // A beat for another broadcast ID does not count.
    let (_, other) = guest(
        e,
        "POST",
        "/api/channels/streamer/live/beat",
        json!({"broadcast_id":"someone-else","browser_id":"browser-cccccccccccc"}),
    )
    .await;
    assert_eq!(other["recorded"], false);
    // The owner's own preview never counts.
    let owner = e
        .call(
            "POST",
            "/api/channels/streamer/live/beat",
            json!({"broadcast_id":"play-1","browser_id":"browser-dddddddddddd"}),
        )
        .await;
    assert_eq!(owner["recorded"], false);
    assert_eq!(
        e.call("GET", "/api/channels/streamer/live", Value::Null)
            .await["is_owner"],
        true
    );
    // New sessions are pending for their first minute, then count.
    let (_, pending) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(pending["viewers"], 0);
    e.sql("UPDATE playback_leases SET created_at=created_at-interval '61 seconds'")
        .await;
    sver::integrity::tick(&e.app).await.unwrap();
    let (_, counted) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(counted["viewers"], 2);
    assert_eq!(
        guest(e, "GET", "/api/discovery/home", Value::Null).await.1["live"][0]["viewers"],
        2
    );

    // A lease without a heartbeat in the last 30 seconds stops counting; reconnect grace stays public.
    e.sql("UPDATE playback_leases SET expires_at=now()-interval '1 second' WHERE viewer_key=(SELECT viewer_key FROM playback_leases ORDER BY created_at LIMIT 1)").await;
    e.sql("UPDATE broadcasts SET state='RECONNECTING',reconnect_deadline=now()+interval '60 seconds' WHERE id='play-1'").await;
    let (_, reconnecting) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(reconnecting["state"], "RECONNECTING");
    assert_eq!(reconnecting["viewers"], 1);
    // The publisher is back and its media isn't confirmed yet: still reconnecting, not ended,
    // so open players don't send their viewers on to the next stream.
    e.sql("UPDATE broadcasts SET state='STARTING',reconnect_deadline=NULL,confirmed_live_at=coalesce(confirmed_live_at,now()) WHERE id='play-1'").await;
    let (_, resumed) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(
        (resumed["live"].as_bool(), resumed["state"].as_str()),
        (Some(true), Some("RECONNECTING"))
    );
    e.sql("UPDATE broadcasts SET state='RECONNECTING',reconnect_deadline=now()+interval '60 seconds' WHERE id='play-1'")
        .await;
    e.sql("UPDATE broadcasts SET reconnect_deadline=now()-interval '1 second' WHERE id='play-1'")
        .await;
    assert!(
        guest(e, "GET", "/api/discovery/home", Value::Null).await.1["live"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    e.sql("UPDATE broadcasts SET state='ENDED',reconnect_deadline=NULL,ended_at=now(),end_reason='test' WHERE id='play-1'").await;
    assert_eq!(beat(e, "browser-aaaaaaaaaaaa").await.1["recorded"], false);
    let (_, ended) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
    assert_eq!(ended, json!({"live":false}));
    let (_, recent) = guest(e, "GET", "/api/discovery/home", Value::Null).await;
    assert_eq!(recent["recent"][0]["user"]["username"], "Streamer");
    e.sql("UPDATE broadcasts SET end_reason='revoked' WHERE id='play-1'")
        .await;
    assert!(
        guest(e, "GET", "/api/discovery/home", Value::Null).await.1["recent"]
            .as_array()
            .unwrap()
            .is_empty(),
        "Revoked streams stay off public shelves"
    );
    let (_, card) = guest(e, "GET", "/api/users/streamer/card", Value::Null).await;
    assert_eq!(card["live"], false);
    media_gate(e).await;
    delivery_audience(e).await;
}

/// Only checked viewers count toward the WebRTC limit: scripted guest beats can't push a stream to
/// the CDN.
async fn delivery_audience(e: &Env) {
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline) VALUES('play-crowd','stream-owner','pub-crowd',1,'LIVE','s','v','c',now(),now(),now())").await;
    e.sql("INSERT INTO playback_leases(broadcast_id,viewer_key,expires_at,net_hash,turnstile_ok) SELECT 'play-crowd','b:bot'||g,now()+interval '30 seconds','net-a',false FROM generate_series(1,20) g UNION ALL SELECT 'play-crowd','b:ok'||g,now()+interval '30 seconds','net-b',true FROM generate_series(1,12) g").await;
    let mut config = (*e.app.config).clone();
    config.playback.webrtc_per_broadcast = Some(12);
    let mut app = e.app.clone();
    app.config = std::sync::Arc::new(config);
    let over = || async {
        sqlx::query_scalar::<_, bool>(
            "SELECT delivery_over_since IS NOT NULL FROM broadcasts WHERE id='play-crowd'",
        )
        .fetch_one(&e.app.db)
        .await
        .unwrap()
    };
    sver::playback::tick(&app).await.unwrap();
    assert!(
        !over().await,
        "unchecked guest leases can't push a stream toward the CDN"
    );
    e.sql("INSERT INTO playback_leases(broadcast_id,viewer_key,expires_at,net_hash,turnstile_ok) VALUES('play-crowd','b:ok13',now()+interval '30 seconds','net-b',true)").await;
    sver::playback::tick(&app).await.unwrap();
    assert!(
        over().await,
        "thirteen checked viewers are over a limit of twelve"
    );
    e.sql("DELETE FROM broadcasts WHERE id='play-crowd'").await;
}

async fn authorize(e: &Env, uri: &str, peer: &str, secret: &str) -> StatusCode {
    let response = sver::router(e.app.clone())
        .oneshot(
            Request::builder()
                .uri("/api/internal/streams/playback")
                .header("x-original-uri", uri)
                .header("x-srs-secret", secret)
                .header("x-real-ip", "127.0.0.1")
                .extension(ConnectInfo(peer.parse::<SocketAddr>().unwrap()))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    if response.status() == StatusCode::NO_CONTENT {
        assert_eq!(response.headers()["cache-control"], "no-store");
    }
    response.status()
}
/// A one-second H.264 segment as OBS would send it, with or without B-frames.
fn segment(b_frames: &str) -> Vec<u8> {
    let out = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi"])
        .args(["-i", "testsrc=size=160x90:rate=30", "-t", "1"])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .args(["-bf", b_frames, "-b_strategy", "0", "-f", "mpegts", "-"])
        .output()
        .expect("FFmpeg unavailable");
    assert!(out.status.success());
    out.stdout
}
/// OBS drops and comes back in one broadcast: the real publish hooks, five-second worker, probe
/// and playback gate. What viewers were on (HLS for B-frames, captions) outlives the worker's
/// rebuild of `health` and the drop, and the gate stays open while the publisher is confirmed.
pub async fn drops(e: &Env, key: &str) {
    let video = std::sync::Arc::new(std::sync::Mutex::new(segment("2")));
    let served = video.clone();
    // When the playlist's newest segment was cut, which the media server puts in its name.
    let cut = std::sync::Arc::new(std::sync::Mutex::new(i64::MAX));
    let named = cut.clone();
    let media = axum::Router::new().route(
        "/{file}",
        axum::routing::get(
            |axum::extract::Path(file): axum::extract::Path<String>| async move {
                if file.ends_with(".m3u8") {
                    let at = *named.lock().unwrap();
                    format!("#EXTM3U\n#EXTINF:1.0,\nid-{at}-1.ts\n").into_bytes()
                } else {
                    served.lock().unwrap().clone()
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut app = e.app.clone();
    let mut config = (*app.config).clone();
    config.playback.hls_url = Some(format!("http://{}", listener.local_addr().unwrap()));
    app.config = std::sync::Arc::new(config);
    let server = tokio::spawn(async move { axum::serve(listener, media).await.unwrap() });
    let tick = || async { sver::streams::tick(&e.app).await.unwrap() };
    let goes_live = |client: &'static str| async move {
        for bytes in [1000, 2000] {
            e.publishing(key, client, bytes);
            sver::streams::tick(&e.app).await.unwrap();
        }
        assert_eq!(e.mine().await["broadcast"]["state"], "LIVE");
    };
    // What a player is told, and whether the media server may serve it.
    let id = key.split('?').next().unwrap();
    let secret = &e.app.config.streaming.as_ref().unwrap().hook_secret;
    let told = || async {
        let (_, live) = guest(e, "GET", "/api/channels/streamer/live", Value::Null).await;
        (
            live["state"].clone(),
            live["playback"]["preferred"].clone(),
            live["captions"].clone(),
        )
    };
    let gate = || async {
        let mut open = vec![];
        for uri in [
            format!("/rebuild/{id}.m3u8"),
            format!("/rebuild/{id}-1728000000000-1.ts"),
            format!("/rebuild/{id}_480.m3u8"),
            format!("/rebuild/whep/?app=rebuild&stream={id}"),
        ] {
            open.push(authorize(e, &uri, "127.0.0.1:1234", secret).await == StatusCode::NO_CONTENT);
        }
        assert!(open.iter().all(|o| *o == open[0]), "one rule: {open:?}");
        open[0]
    };

    assert_eq!(e.hook(key, "drop-1", "publish").await, StatusCode::OK);
    assert_eq!(told().await.0, Value::Null, "a first start isn't public");
    assert!(!gate().await, "a first start is refused");
    goes_live("drop-1").await;
    assert_eq!(told().await, (json!("LIVE"), json!("webrtc"), json!(false)));
    sver::probe::tick(&app).await.unwrap();
    e.sql("UPDATE broadcasts SET health=health||'{\"captions\":true}' WHERE state='LIVE'")
        .await;
    let on_hls = |state: &str| (json!(state), json!("hls"), json!(true));
    assert_eq!(told().await, on_hls("LIVE"));
    for bytes in [3000, 4000] {
        e.publishing(key, "drop-1", bytes);
        tick().await;
        assert_eq!(told().await, on_hls("LIVE"), "the worker keeps the flags");
    }

    e.fake.lock().unwrap().streams.clear();
    assert_eq!(e.hook(key, "drop-1", "unpublish").await, StatusCode::OK);
    assert_eq!(told().await, on_hls("RECONNECTING"), "a drop keeps them");
    assert!(gate().await);
    assert_eq!(e.hook(key, "drop-2", "publish").await, StatusCode::OK);
    assert_eq!(e.mine().await["broadcast"]["state"], "STARTING");
    assert_eq!(told().await, on_hls("RECONNECTING"));
    assert!(gate().await, "a resumed broadcast plays while it starts");
    // The gate's other rules hold meanwhile: a rotated key, a restricted owner, the CDN switch.
    for (stop, undo) in [
        (
            "UPDATE broadcasts SET generation=generation-1 WHERE state='STARTING'",
            "UPDATE broadcasts SET generation=generation+1 WHERE state='STARTING'",
        ),
        (
            "UPDATE profiles SET restricted_until=now()+interval '1 day' WHERE user_id='stream-owner'",
            "UPDATE profiles SET restricted_until=NULL WHERE user_id='stream-owner'",
        ),
    ] {
        e.sql(stop).await;
        assert!(!gate().await, "{stop}");
        e.sql(undo).await;
        assert!(gate().await, "{undo}");
    }
    e.sql("UPDATE broadcasts SET delivery='cdn' WHERE state='STARTING'")
        .await;
    for (uri, status) in [
        (format!("/rebuild/{id}.m3u8"), StatusCode::NO_CONTENT),
        (
            format!("/rebuild/whep/?app=rebuild&stream={id}"),
            StatusCode::FORBIDDEN,
        ),
    ] {
        let got = authorize(e, &uri, "127.0.0.1:1234", secret).await;
        assert_eq!(got, status, "{uri}");
    }
    e.sql("UPDATE broadcasts SET delivery='webrtc' WHERE state='STARTING'")
        .await;
    goes_live("drop-2").await;
    assert_eq!(told().await, on_hls("LIVE"), "no switch after the drop");

    // The streamer turned B-frames off, which restarts OBS's output: the new connection's first
    // measurement moves viewers back. A failed measurement (no video) decides nothing.
    *video.lock().unwrap() = vec![];
    sver::probe::tick(&app).await.unwrap();
    assert_eq!(told().await.1, "hls");
    // The playlist can still end in the dropped connection's segments: they aren't this one's.
    *video.lock().unwrap() = segment("2");
    *cut.lock().unwrap() = 1;
    e.sql("UPDATE broadcasts SET health=health-'probed_at' WHERE state='LIVE'")
        .await;
    sver::probe::tick(&app).await.unwrap();
    *cut.lock().unwrap() = i64::MAX;
    *video.lock().unwrap() = segment("0");
    e.sql("UPDATE broadcasts SET health=health-'probed_at' WHERE state='LIVE'")
        .await;
    sver::probe::tick(&app).await.unwrap();
    assert_eq!(told().await.1, "webrtc");
    e.publishing(key, "drop-2", 5000);
    tick().await;
    assert_eq!(told().await.1, "webrtc");

    // Resumed, but no media in time: the broadcast is over, even before the worker ends it.
    e.fake.lock().unwrap().streams.clear();
    assert_eq!(e.hook(key, "drop-2", "unpublish").await, StatusCode::OK);
    assert_eq!(e.hook(key, "drop-3", "publish").await, StatusCode::OK);
    assert!(gate().await);
    e.sql("UPDATE broadcasts SET startup_deadline=clock_timestamp() WHERE state='STARTING'")
        .await;
    assert!(!gate().await);
    tick().await;
    assert_eq!(told().await.0, Value::Null, "ended");
    assert_eq!(e.hook(key, "drop-3", "unpublish").await, StatusCode::OK);
    server.abort();
}
async fn media_gate(e: &Env) {
    let id = "0123456789abcdef0123456789abcdef";
    let path = format!("/rebuild/{id}.m3u8");
    let secret = &e.app.config.streaming.as_ref().unwrap().hook_secret;
    e.sql("INSERT INTO stream_credentials(owner_id,public_id,generation,secret_hash,secret_cipher) VALUES('stream-owner','0123456789abcdef0123456789abcdef',1,'synthetic','synthetic')").await;
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline) VALUES('play-gate','stream-owner','0123456789abcdef0123456789abcdef',1,'STARTING','s','v','c',now(),now(),now()+interval '15 seconds')").await;
    assert_eq!(
        authorize(e, &path, "127.0.0.1:1234", secret).await,
        StatusCode::FORBIDDEN
    );
    e.sql("UPDATE broadcasts SET state='LIVE' WHERE id='play-gate'")
        .await;
    for uri in [
        &path,
        &format!("/rebuild/{id}-1728000000000-1.ts"),
        &format!("/rebuild/whep/?app=rebuild&stream={id}"),
    ] {
        assert_eq!(
            authorize(e, uri, "127.0.0.1:1234", secret).await,
            StatusCode::NO_CONTENT,
            "{uri}"
        );
    }
    e.sql("UPDATE broadcasts SET delivery='cdn' WHERE id='play-gate'")
        .await;
    assert_eq!(
        authorize(
            e,
            &format!("/rebuild/whep/?app=rebuild&stream={id}"),
            "127.0.0.1:1234",
            secret
        )
        .await,
        StatusCode::FORBIDDEN,
        "on the CDN, a kept WHEP URL is refused"
    );
    assert_eq!(
        authorize(e, &path, "127.0.0.1:1234", secret).await,
        StatusCode::NO_CONTENT
    );
    e.sql("UPDATE broadcasts SET delivery='webrtc' WHERE id='play-gate'")
        .await;
    assert_eq!(
        authorize(e, &path, "127.0.0.1:1234", "wrong").await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        authorize(e, &path, "127.0.0.2:1234", secret).await,
        StatusCode::FORBIDDEN,
        "A forwarded header cannot impersonate the media proxy"
    );
    for uri in [
        format!("/live/{id}.m3u8"),
        format!("/rebuild/../{id}.m3u8"),
        format!("/rebuild/{id}-x-1.ts"),
        format!("/rebuild/{id}-1-2-3.ts"),
        format!("/rebuild/%30{id}.m3u8"),
        format!("/rebuild/whep/?app=live&stream={id}"),
        format!("/rebuild/whep/?app=rebuild&stream={id}&stream={id}"),
        format!("/rebuild/whep/?app=rebuild&stream={id}&vhost=other"),
        format!("https://elsewhere.invalid/rebuild/{id}.m3u8"),
    ] {
        assert_eq!(
            authorize(e, &uri, "127.0.0.1:1234", secret).await,
            StatusCode::FORBIDDEN,
            "{uri}"
        );
    }
    e.sql("UPDATE broadcasts SET state='RECONNECTING',reconnect_deadline=now()+interval '1 minute' WHERE id='play-gate'").await;
    assert_eq!(
        authorize(e, &path, "127.0.0.1:1234", secret).await,
        StatusCode::NO_CONTENT
    );
    e.sql(
        "UPDATE broadcasts SET reconnect_deadline=now()-interval '1 second' WHERE id='play-gate'",
    )
    .await;
    assert_eq!(
        authorize(e, &path, "127.0.0.1:1234", secret).await,
        StatusCode::FORBIDDEN
    );
    e.sql("UPDATE broadcasts SET state='LIVE',reconnect_deadline=NULL WHERE id='play-gate'")
        .await;
    e.sql("UPDATE stream_credentials SET revoked_at=now(),secret_hash=NULL,secret_cipher=NULL WHERE owner_id='stream-owner'").await;
    assert_eq!(
        authorize(e, &path, "127.0.0.1:1234", secret).await,
        StatusCode::FORBIDDEN
    );
    e.sql("UPDATE stream_credentials SET revoked_at=NULL,generation=2,secret_hash='synthetic',secret_cipher='synthetic' WHERE owner_id='stream-owner'").await;
    assert_eq!(
        authorize(e, &path, "127.0.0.1:1234", secret).await,
        StatusCode::FORBIDDEN,
        "Retired generations cannot replay media"
    );
    e.sql("UPDATE stream_credentials SET generation=1 WHERE owner_id='stream-owner'")
        .await;
    e.sql("UPDATE broadcasts SET state='ENDED',ended_at=now() WHERE id='play-gate'")
        .await;
    assert_eq!(
        authorize(e, &path, "127.0.0.1:1234", secret).await,
        StatusCode::FORBIDDEN
    );
    e.sql("DELETE FROM broadcasts WHERE id='play-gate'").await;
    e.sql("DELETE FROM stream_credentials WHERE owner_id='stream-owner'")
        .await;
}
