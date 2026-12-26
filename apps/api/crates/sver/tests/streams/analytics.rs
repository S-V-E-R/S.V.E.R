//! Viewer analytics (docs/ANALYTICS.md): visits with their source from heartbeats, card
//! impressions, the streamer's report (sources, click-through, visit lengths, Live Now lift,
//! referring sites) and that it is the owner's only.
use super::Env;
use super::chat::{call, person};
use axum::http::StatusCode;
use serde_json::{Value, json};

async fn guest(e: &Env, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    e.request(method, path, body, false, true, false).await
}
async fn beat(e: &Env, browser: &str, extra: Value) -> StatusCode {
    let mut body =
        json!({"broadcast_id":"va-live","browser_id":browser,"visible":true,"turnstile":"pass"});
    body.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    guest(e, "POST", "/api/channels/VaOwner/live/beat", body)
        .await
        .0
}
async fn visit(e: &Env, browser_digest_like: &str) -> (String, Option<String>, i64) {
    sqlx::query_as("SELECT source,referrer_host,(SELECT count(*) FROM watch_visits w WHERE w.viewer_key=v.viewer_key AND w.broadcast_id='va-live') FROM watch_visits v WHERE v.broadcast_id='va-live' AND v.viewer_key=$1 ORDER BY v.started_at DESC LIMIT 1")
        .bind(browser_digest_like).fetch_one(&e.app.db).await.unwrap()
}
fn key(browser: &str) -> String {
    format!("b:{}", sver::security::digest(browser))
}

pub async fn exercise(e: &Env) {
    let owner = person(e, "va-owner", "VaOwner", true).await;
    let other = person(e, "va-rival", "VaRival", true).await;
    person(e, "va-fan", "VaFan", true).await;
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,alert_state) VALUES('va-live','va-owner','va-live',1,'LIVE','s','v','c',now()-interval '2 hours',now(),now(),'skipped')").await;

    // Heartbeats: the first one of a visit sets its source; later ones only extend it.
    assert_eq!(
        beat(e, "an-browser-home-0001", json!({"source":"home"})).await,
        StatusCode::OK
    );
    assert_eq!(
        beat(e, "an-browser-home-0001", json!({"source":"search"})).await,
        StatusCode::OK
    );
    assert_eq!(
        visit(e, &key("an-browser-home-0001")).await,
        ("home".into(), None, 1)
    );
    // Unknown claims are "other", server-decided sources can't be claimed, no claim is direct.
    beat(e, "an-browser-odd-00001", json!({"source":"raid"})).await;
    assert_eq!(visit(e, &key("an-browser-odd-00001")).await.0, "other");
    beat(e, "an-browser-none-0001", json!({})).await;
    assert_eq!(visit(e, &key("an-browser-none-0001")).await.0, "direct");
    // A referring site keeps its host name only, and only for outside links.
    beat(
        e,
        "an-browser-ext-00001",
        json!({"source":"external","referrer":"WWW.Discord.com"}),
    )
    .await;
    assert_eq!(
        visit(e, &key("an-browser-ext-00001")).await,
        ("external".into(), Some("discord.com".into()), 1)
    );
    beat(
        e,
        "an-browser-ref-00001",
        json!({"source":"home","referrer":"discord.com"}),
    )
    .await;
    assert_eq!(visit(e, &key("an-browser-ref-00001")).await.1, None);
    // A visit that went quiet for 30 seconds ends; the next beat starts a new one.
    e.sql(sqlx::AssertSqlSafe(format!(
        "UPDATE watch_visits SET last_at=now()-interval '1 minute' WHERE viewer_key='{}'",
        key("an-browser-home-0001")
    )))
    .await;
    e.sql(sqlx::AssertSqlSafe(format!(
        "UPDATE playback_leases SET expires_at=now()-interval '1 second' WHERE viewer_key='{}'",
        key("an-browser-home-0001")
    )))
    .await;
    beat(e, "an-browser-home-0001", json!({"source":"search"})).await;
    assert_eq!(
        visit(e, &key("an-browser-home-0001")).await,
        ("search".into(), None, 2)
    );

    // Impressions: live broadcasts only, a known surface, at most 48 cards.
    for _ in 0..2 {
        let (status, _) = guest(
            e,
            "POST",
            "/api/discovery/seen",
            json!({"surface":"home","broadcasts":["va-live","no-such-broadcast"]}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    assert_eq!(
        guest(
            e,
            "POST",
            "/api/discovery/seen",
            json!({"surface":"nowhere","broadcasts":["va-live"]})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let many: Vec<String> = (0..49).map(|n| format!("b{n}")).collect();
    assert_eq!(
        guest(
            e,
            "POST",
            "/api/discovery/seen",
            json!({"surface":"home","broadcasts":many})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // The owner seeing their own card doesn't count.
    call(
        e,
        "POST",
        "/api/discovery/seen",
        Some(&owner),
        json!({"surface":"home","broadcasts":["va-live"]}),
    )
    .await;
    let shown: i32 = sqlx::query_scalar(
        "SELECT shown FROM discovery_impressions WHERE broadcast_id='va-live' AND surface='home'",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap();
    assert_eq!(shown, 2);

    // A known history for the report: only counted visits count.
    e.sql("DELETE FROM watch_visits WHERE broadcast_id='va-live'")
        .await;
    e.sql("INSERT INTO watch_visits(broadcast_id,channel_id,viewer_key,source,referrer_host,follower,started_at,last_at,seconds,counted) VALUES
        ('va-live','va-owner','u:va-fan','home',NULL,false,now()-interval '90 minutes',now()-interval '60 minutes',1800,true),
        ('va-live','va-owner','b:g1','home',NULL,false,now()-interval '80 minutes',now()-interval '79 minutes',40,true),
        ('va-live','va-owner','b:g2','external','discord.com',false,now()-interval '70 minutes',now()-interval '60 minutes',600,true),
        ('va-live','va-owner','b:g3','search',NULL,false,now()-interval '20 minutes',now()-interval '10 minutes',600,false)").await;
    // VaFan followed during the visit: a follow that came from Home.
    e.sql("INSERT INTO follows(follower_id,following_id,created_at) VALUES('va-fan','va-owner',now()-interval '70 minutes')").await;
    // On top of Live Now for the 3-minute slot when the first visit started.
    e.sql("INSERT INTO rotation_turns(slot,broadcast_id) SELECT floor(extract(epoch FROM now()-interval '90 minutes')/180)::bigint,'va-live'").await;

    let (status, report) = call(
        e,
        "GET",
        "/api/me/analytics?days=7",
        Some(&owner),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    let t = &report["totals"];
    assert_eq!(
        (&t["visits"], &t["viewers"], &t["new_viewers"]),
        (&json!(3), &json!(3), &json!(3))
    );
    assert_eq!(t["watch_hours"], json!(0.7), "{t}");
    assert_eq!(t["new_follows"], json!(1));
    let home = report["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["source"] == "home")
        .unwrap();
    assert_eq!(
        (&home["visits"], &home["follows"], &home["stayed_5_share"]),
        (&json!(2), &json!(1), &json!(0.5))
    );
    assert!(
        report["sources"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["source"] != "search"),
        "uncounted visits are left out"
    );
    let exposure = report["exposure"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["surface"] == "home")
        .unwrap();
    assert_eq!(
        (
            &exposure["shown"],
            &exposure["visits"],
            &exposure["conversion"]
        ),
        (&json!(2), &json!(2), &json!(1.0))
    );
    // Visit lengths: one under a minute, two of 5–15 minutes or more.
    let buckets: Vec<(i64, i64)> = report["lengths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| (b["bucket"].as_i64().unwrap(), b["visits"].as_i64().unwrap()))
        .collect();
    assert_eq!(buckets, vec![(0, 1), (2, 1), (3, 1)]);
    // One arrival during the Live Now turn; the rest of the live time had two.
    assert_eq!(
        report["lift"]["live_now"]["arrivals"],
        json!(1),
        "{}",
        report["lift"]
    );
    assert_eq!(report["lift"]["otherwise"]["arrivals"], json!(2));
    assert_eq!(
        report["referrers"],
        json!([{"host":"discord.com","visits":1}])
    );
    assert_eq!(report["broadcasts"][0]["id"], "va-live");
    assert_eq!(report["broadcasts"][0]["top_source"], "home");

    // Only 7, 30 or 90 days; only the signed-in streamer's own numbers.
    assert_eq!(
        call(
            e,
            "GET",
            "/api/me/analytics?days=5",
            Some(&owner),
            Value::Null
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        guest(e, "GET", "/api/me/analytics", Value::Null).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (_, theirs) = call(e, "GET", "/api/me/analytics", Some(&other), Value::Null).await;
    assert_eq!(theirs["totals"]["visits"], json!(0));

    // The platform view: staff only, every channel, with the top channels.
    let admin = super::bans::staff(e, "va-staff", "VaStaff").await;
    assert_eq!(
        call(
            e,
            "GET",
            "/api/admin/analytics?days=7",
            Some(&owner),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (status, all) = call(
        e,
        "GET",
        "/api/admin/analytics?days=7",
        Some(&admin),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert!(all["totals"]["visits"].as_i64().unwrap() >= 3, "{all}");
    assert!(
        all["channels"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["username"] == "VaOwner"),
        "{all}"
    );
    assert!(
        all["lift"]["live_now"]["arrivals"].as_i64().unwrap() >= 1,
        "{}",
        all["lift"]
    );
    assert!(
        ["devices", "countries", "ages"]
            .iter()
            .all(|k| all.get(k).is_none()),
        "the platform report has no audience sections: {all}"
    );
    assert_eq!(
        report["channels"],
        json!([]),
        "a creator's report lists no other channels"
    );
    // Open data: the weekly viewer figures are computed and withheld under 10 channels. The visits
    // above started up to 90 minutes ago, so early on a Monday (UTC) some fall in last week: sum both.
    sver::open_data::compute(&e.app).await.unwrap();
    let hours: f64 = sqlx::query_scalar("SELECT coalesce(sum(value),0) FROM public_stats WHERE period IN (to_char(now(),'IYYY-\"W\"IW'),to_char(now()-interval '1 week','IYYY-\"W\"IW')) AND metric='watch_hours'")
        .fetch_one(&e.app.db).await.unwrap();
    assert!(hours >= 0.6, "{hours}");
    let (_, data) = guest(e, "GET", "/api/open-data", Value::Null).await;
    let this = data["weekly"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (&this["watch_hours"], &this["discovery_lift"]),
        (&Value::Null, &Value::Null),
        "{this}"
    );

    // Deleting a viewer's account removes their visits.
    let mut db = e.app.db.acquire().await.unwrap();
    sver::analytics::forget_viewer(&mut db, "va-fan")
        .await
        .unwrap();
    drop(db);
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM watch_visits WHERE viewer_key='u:va-fan'")
            .fetch_one(&e.app.db)
            .await
            .unwrap();
    assert_eq!(left, 0);
    growth(e).await;
    depth(e).await;
}

/// The growth tracker's endpoint: hidden without its token, platform totals only with it.
async fn growth(e: &Env) {
    use axum::{body::Body, extract::ConnectInfo, http::Request};
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    let token = "growth-token-for-tests-0123456789abcdef";
    let get = |path: &str, auth: Option<String>| {
        let mut r = Request::get(path)
            .header("x-real-ip", "127.0.0.1")
            .extension(ConnectInfo(
                "127.0.0.1:1".parse::<std::net::SocketAddr>().unwrap(),
            ));
        if let Some(a) = auth {
            r = r.header("authorization", a);
        }
        let app = e.app.clone();
        let req = r.body(Body::empty()).unwrap();
        async move {
            let res = sver::router(app).oneshot(req).await.unwrap();
            let status = res.status();
            let bytes = res.into_body().collect().await.unwrap().to_bytes();
            (
                status,
                serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
            )
        }
    };
    // Unset: the route looks like any unknown path, even with a token.
    assert_eq!(
        get("/api/growth", Some(format!("Bearer {token}"))).await.0,
        StatusCode::NOT_FOUND
    );
    // SAFETY: the stream tests run one after another; nothing else reads this variable.
    unsafe { std::env::set_var("GROWTH_TOKEN", token) };
    assert_eq!(get("/api/growth", None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        get("/api/growth", Some("Bearer wrong".into())).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get("/api/growth?days=91", Some(format!("Bearer {token}")))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let (status, body) = get("/api/growth?days=7", Some(format!("Bearer {token}"))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for key in [
        "accounts_total",
        "accounts_new",
        "active_users",
        "streams_live",
        "streams_started",
        "chat_messages",
        "peak_viewers",
        "viewers",
    ] {
        assert!(body[key].is_number(), "{key}: {body}");
    }
    assert!(body["accounts_total"].as_i64().unwrap() >= 3, "{body}");
    assert!(body["streams_live"].as_i64().unwrap() >= 1, "{body}");
    // Totals only: no usernames or channel lists.
    assert!(
        !body.to_string().contains("VaOwner") && body.get("channels").is_none(),
        "{body}"
    );

    // The split: staff and SVER Plays activity is in the totals but not in `community`.
    let plays: Option<String> = sqlx::query_scalar("SELECT channel_id FROM plays_runtime")
        .fetch_optional(&e.app.db)
        .await
        .unwrap();
    match plays {
        Some(_) => e.sql("UPDATE plays_runtime SET channel_id='va-rival'").await,
        None => e.sql("INSERT INTO plays_runtime(channel_id,game,bridge_hash) VALUES('va-rival','Synthetic game',repeat('0',64))").await,
    }
    let read = || get("/api/growth", Some(format!("Bearer {token}")));
    let before = read().await.1;
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,confirmed_live_at,publisher_started_at,startup_deadline,alert_state) VALUES('va-plays','va-rival','va-plays',1,'LIVE','s','v','c',now()-interval '2 hours',now()-interval '2 hours',now(),now(),'skipped')").await;
    e.sql("INSERT INTO watch_visits(broadcast_id,channel_id,viewer_key,source,follower,started_at,last_at,seconds,counted) VALUES
        ('va-live','va-owner','b:split-guest','home',false,now()-interval '60 minutes',now()-interval '30 minutes',1800,true),
        ('va-live','va-owner','u:va-staff','home',false,now()-interval '60 minutes',now()-interval '30 minutes',1800,true),
        ('va-plays','va-rival','b:split-plays','home',false,now()-interval '60 minutes',now()-interval '30 minutes',1800,true)").await;
    e.sql("INSERT INTO chat_messages(id,channel_id,author_id,body) VALUES('va-m1','va-owner','va-fan','hi'),('va-m2','va-owner','va-staff','hi'),('va-m3','va-rival','va-fan','hi')").await;
    e.sql("INSERT INTO follows(follower_id,following_id) VALUES('va-staff','va-owner'),('va-rival','va-owner')").await;
    let after = read().await.1;
    let added = |key: &str| {
        let gain = |v: &Value, w: &Value| v[key].as_i64().unwrap() - w[key].as_i64().unwrap();
        (
            gain(&after, &before),
            gain(&after["community"], &before["community"]),
        )
    };
    for (key, expected) in [
        ("viewers", (3, 1)),
        ("visits", (3, 1)),
        ("chat_messages", (3, 1)),
        ("follows_total", (2, 0)),
        ("streams_live", (1, 0)),
        ("streams_started", (1, 0)),
    ] {
        assert_eq!(added(key), expected, "{key}: {after}");
    }
    assert_eq!(
        (&after["plays"]["viewers"], &after["plays"]["live_hours"]),
        (&json!(1), &json!(2.0)),
        "{after}"
    );
    assert!(
        after["accounts_total"].as_i64().unwrap()
            >= after["community"]["accounts_total"].as_i64().unwrap() + 2,
        "{after}"
    );
    e.sql("DELETE FROM follows WHERE follower_id IN ('va-staff','va-rival') AND following_id='va-owner'").await;
    e.sql("DELETE FROM chat_messages WHERE id IN ('va-m1','va-m2','va-m3')")
        .await;
    e.sql("DELETE FROM watch_visits WHERE viewer_key IN ('b:split-guest','u:va-staff')")
        .await;
    e.sql("DELETE FROM broadcasts WHERE id='va-plays'").await;
    match plays {
        Some(id) => {
            sqlx::query("UPDATE plays_runtime SET channel_id=$1")
                .bind(id)
                .execute(&e.app.db)
                .await
                .unwrap();
        }
        None => e.sql("DELETE FROM plays_runtime").await,
    }
    unsafe { std::env::remove_var("GROWTH_TOKEN") };
}

/// A heartbeat on Va2Owner's stream with the given request headers.
async fn beat_with(e: &Env, browser: &str, headers: &[(&str, &str)]) -> StatusCode {
    use axum::{body::Body, extract::ConnectInfo, http::Request};
    use tower::ServiceExt;
    let mut r = Request::post("/api/channels/Va2Owner/live/beat")
        .header("content-type", "application/json")
        .header("origin", &e.app.config.origin)
        .extension(ConnectInfo(
            "127.0.0.1:12345".parse::<std::net::SocketAddr>().unwrap(),
        ));
    for (k, v) in headers {
        r = r.header(*k, *v);
    }
    let body =
        json!({"broadcast_id":"va2-live","browser_id":browser,"visible":true,"turnstile":"pass"});
    sver::router(e.app.clone())
        .oneshot(r.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap()
        .status()
}
async fn get(e: &Env, path: &str, token: &str) -> (StatusCode, Value) {
    call(e, "GET", path, Some(token), Value::Null).await
}
async fn count(e: &Env, query: &'static str) -> i64 {
    sqlx::query_scalar(query)
        .fetch_one(&e.app.db)
        .await
        .unwrap()
}

/// Creator analytics depth (docs/ANALYTICS.md "Audience" to "Content"): device at visit start,
/// follows lost, the 12-month report, the privacy floor, daily totals, a stream's timeline and the
/// content report.
async fn depth(e: &Env) {
    let owner = person(e, "va2-owner", "Va2Owner", true).await;
    let rival = person(e, "va2-rival", "Va2Rival", true).await;
    let fan = person(e, "va2-fan", "Va2Fan", true).await;
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,alert_state) VALUES('va2-live','va2-owner','va2-live',1,'LIVE','s','v','c',now()-interval '2 hours',now(),now(),'skipped')").await;

    // The device type is set by the first beat of a visit and never changed; the user agent and
    // IP are not stored (a loopback address has no country).
    let iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";
    assert_eq!(
        beat_with(e, "va2-browser-phone-01", &[("user-agent", iphone)]).await,
        StatusCode::OK
    );
    beat_with(e, "va2-browser-phone-01", &[("user-agent", "okhttp/4.9.2")]).await;
    beat_with(e, "va2-browser-droid-01", &[("user-agent", "okhttp/4.9.2")]).await;
    let devices: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as("SELECT viewer_key,device,country FROM watch_visits WHERE broadcast_id='va2-live' ORDER BY device")
        .fetch_all(&e.app.db).await.unwrap();
    assert_eq!(
        devices,
        vec![
            (
                key("va2-browser-droid-01"),
                Some("android_app".into()),
                None
            ),
            (key("va2-browser-phone-01"), Some("phone".into()), None),
        ]
    );
    e.sql("DELETE FROM watch_visits WHERE broadcast_id='va2-live'")
        .await;

    // Unfollowing records a follow lost (no follower kept); unfollowing again records nothing.
    let (status, body) = call(e, "PUT", "/api/follows/Va2Owner", Some(&fan), Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for _ in 0..2 {
        let (status, body) = call(
            e,
            "DELETE",
            "/api/follows/Va2Owner",
            Some(&fan),
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM follow_losses WHERE channel_id='va2-owner' AND reason='unfollow'"
        )
        .await,
        1
    );

    // Under 10 viewers, devices, countries and ages are withheld.
    e.sql("INSERT INTO watch_visits(broadcast_id,channel_id,viewer_key,source,follower,started_at,last_at,seconds,counted,device)
        SELECT 'va2-live','va2-owner','b:va2-'||n,'home',false,now()-interval '60 minutes',now()-interval '30 minutes',1800,true,CASE WHEN n=12 THEN 'tablet' ELSE 'phone' END
        FROM generate_series(1,3) n").await;
    let (status, few) = get(e, "/api/me/analytics?days=7", &owner).await;
    assert_eq!(status, StatusCode::OK, "{few}");
    assert_eq!(
        (
            &few["devices"],
            &few["countries"],
            &few["ages"],
            &few["when"]
        ),
        (&Value::Null, &Value::Null, &Value::Null, &Value::Null),
        "{few}"
    );
    assert_eq!(few["lost_follows"], json!(1));
    // A follow that ended still counts as gained, so following and unfollowing nets 0.
    let standing = count(e, "SELECT count(*) FROM follows WHERE following_id='va2-owner' AND created_at>now()-interval '7 days'").await;
    assert_eq!(
        few["kpis"]["current"]["new_follows"],
        json!(standing + 1),
        "{few}"
    );
    // From 10 viewers: a device used by fewer than 10 folds into "other"; guests have no age.
    e.sql("INSERT INTO watch_visits(broadcast_id,channel_id,viewer_key,source,follower,started_at,last_at,seconds,counted,device)
        SELECT 'va2-live','va2-owner','b:va2-'||n,'home',false,now()-interval '60 minutes',now()-interval '30 minutes',1800,true,CASE WHEN n=12 THEN 'tablet' ELSE 'phone' END
        FROM generate_series(4,12) n").await;
    let (_, many) = get(e, "/api/me/analytics?days=7", &owner).await;
    let keys: Vec<(&str, i64)> = many["devices"]
        .as_array()
        .unwrap_or_else(|| panic!("{many}"))
        .iter()
        .map(|b| (b["key"].as_str().unwrap(), b["viewers"].as_i64().unwrap()))
        .collect();
    assert_eq!(keys, vec![("phone", 11), ("other", 1)], "{many}");
    assert_eq!(many["countries"][0]["key"], "unknown", "{many}");
    assert_eq!(many["ages"], Value::Null);
    assert_eq!(many["loyalty"]["new"], json!(12), "{many}");
    // Time zones are checked against the database's list.
    assert_eq!(
        get(e, "/api/me/analytics?tz=Not/AZone", &owner).await.0,
        StatusCode::BAD_REQUEST
    );
    let (status, zoned) = get(e, "/api/me/analytics?days=7&tz=America/New_York", &owner).await;
    assert_eq!(status, StatusCode::OK, "{zoned}");
    assert_eq!(zoned["when"]["tz"], "America/New_York");
    assert!(!zoned["when"]["cells"].as_array().unwrap().is_empty());

    // Daily totals: the rollup writes yesterday from the raw tables; the series reads stored days
    // and the raw tables for days not rolled up (today).
    e.sql("INSERT INTO watch_visits(broadcast_id,channel_id,viewer_key,source,follower,started_at,last_at,seconds,counted)
        VALUES('va2-live','va2-owner','b:va2-old','search',false,date_trunc('day',now())-interval '12 hours',date_trunc('day',now())-interval '11 hours',3600,true)").await;
    sver::analytics::rollup::tick(&e.app).await.unwrap();
    let (visits, seconds): (i32, f64) = sqlx::query_as("SELECT visits,watch_seconds FROM analytics_days WHERE channel_id='va2-owner' AND day=current_date-1")
        .fetch_one(&e.app.db).await.unwrap();
    assert!(visits >= 1 && seconds >= 3600.0, "{visits} {seconds}");
    // A stored day is used as stored, and days beyond the 90 raw ones come from the daily totals.
    e.sql(
        "UPDATE analytics_days SET visits=1000 WHERE channel_id='va2-owner' AND day=current_date-1",
    )
    .await;
    e.sql("INSERT INTO analytics_days(channel_id,day,watch_seconds,visits) VALUES('va2-owner',current_date-200,7200,5)").await;
    let (status, year) = get(e, "/api/me/analytics?days=365", &owner).await;
    assert_eq!(status, StatusCode::OK, "{year}");
    assert_eq!(year["range"]["days"], json!(365));
    assert!(year["range"]["raw_from"].is_string() && year["range"]["from"].is_string());
    // With no history before the range, nobody can be called new: they count as casual.
    assert_eq!(year["loyalty"]["new"], Value::Null, "{year}");
    assert_eq!(year["loyalty"]["casual"], json!(13), "{year}");
    let series = year["series"].as_array().unwrap();
    assert_eq!(series.len(), 365);
    assert_eq!(
        series[364 - 200]["watch_hours"],
        json!(2.0),
        "{}",
        series[164]
    );
    assert_eq!(series[363]["visits"], json!(1000));
    // In the first hour after midnight UTC, the visits above belong to yesterday.
    let today: i64 = sqlx::query_scalar("SELECT count(*) FROM watch_visits WHERE channel_id='va2-owner' AND counted AND started_at>=date_trunc('day',now())")
        .fetch_one(&e.app.db).await.unwrap();
    assert_eq!(series[364]["visits"], json!(today), "{}", series[364]);
    let current = &year["kpis"]["current"];
    assert!(
        current["watch_hours"].as_f64().unwrap() >= 2.0 + 6.0,
        "{current}"
    );
    assert_eq!(current["lost_follows"], json!(1), "{current}");
    assert_eq!(year["previous_sources"], Value::Null);

    // A stream's timeline: the owner's only, with per-minute viewers and its public events.
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,alert_state,ended_at,end_reason) VALUES('va2-rb','va2-rival','va2-rb',1,'ENDED','s','v','c',now()-interval '3 hours',now()-interval '3 hours',now(),'skipped',now()-interval '40 minutes','test')").await;
    e.sql("INSERT INTO raids(id,raider_id,broadcast_id,target_id,target_broadcast_id,execute_at,status,arrivals) VALUES('va2-raid','va2-rival','va2-rb','va2-owner','va2-live',now()-interval '40 minutes','moved',4)").await;
    // Going live opened its category span; name it.
    e.sql("UPDATE broadcast_categories SET name='Va2 Game' WHERE broadcast_id='va2-live'")
        .await;
    e.sql("INSERT INTO integrity_snapshots(broadcast_id,taken_at,raw,counted,trusted,excluded,pending) VALUES('va2-live',now()-interval '30 minutes',8,6,1,2,0)").await;
    let (status, stream) = get(e, "/api/me/analytics/broadcasts/va2-live", &owner).await;
    assert_eq!(status, StatusCode::OK, "{stream}");
    let minutes = stream["minutes"].as_array().unwrap();
    assert!(minutes.len() >= 120, "{}", minutes.len());
    assert!(minutes.iter().any(|m| m["viewers"] == json!(6)));
    assert_eq!(
        minutes
            .iter()
            .map(|m| m["arrivals"].as_i64().unwrap())
            .sum::<i64>(),
        12
    );
    let markers: Vec<(&str, &str)> = stream["markers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["kind"].as_str().unwrap(), m["label"].as_str().unwrap()))
        .collect();
    assert_eq!(
        markers,
        vec![("category", "Va2 Game"), ("raid_in", "Va2Rival")],
        "{}",
        stream["markers"]
    );
    assert_eq!(stream["summary"]["raid_arrivals"], json!(4));
    assert_eq!(stream["summary"]["peak_viewers"], json!(6));
    assert_eq!(
        get(e, "/api/me/analytics/broadcasts/va2-live", &rival)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // Content: a video view counts on the day it first counted.
    e.sql("INSERT INTO videos(id,owner_id,kind,status,approval,visibility,title,started_at) VALUES('va2-clip','va2-owner','CLIP','READY','APPROVED','PUBLIC','Va2 clip',now())").await;
    e.sql("INSERT INTO video_playback(video_id,viewer_key,network,media_time,started_at,counted,counted_at) VALUES
        ('va2-clip','b:va2-v1','n1',0,now()-interval '60 days',true,now()),
        ('va2-clip','b:va2-v2','n2',0,now()-interval '1 hour',true,now()-interval '20 days')").await;
    let (status, content) = get(e, "/api/me/analytics/content?days=7", &owner).await;
    assert_eq!(status, StatusCode::OK, "{content}");
    assert_eq!(content["kinds"]["clip"]["views"], json!(1), "{content}");
    assert_eq!(content["videos"][0]["id"], "va2-clip");
    assert_eq!(content["videos"][0]["views"], json!(1));
    assert!(content["kinds"]["live"]["visits"].as_i64().unwrap() >= 12);
    assert_eq!(content["broadcasts"][0]["id"], "va2-live");
    assert_eq!(
        get(e, "/api/me/analytics/content?days=5", &owner).await.0,
        StatusCode::BAD_REQUEST
    );
}
