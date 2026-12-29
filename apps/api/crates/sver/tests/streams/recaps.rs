//! Recaps (docs/RECAPS.md): a month is worked out once, after it closes, from counted visits and the
//! daily totals; a year adds up its months; only the person sees theirs; turning recaps off deletes
//! them. Dates are fixed in 2020, so nothing here depends on today.
use super::Env;
use super::chat::{call, person};
use axum::http::StatusCode;
use serde_json::{Value, json};

async fn close(e: &Env, at: &str) {
    sver::recaps::close(&e.app, at.parse().unwrap())
        .await
        .unwrap();
}
async fn get(e: &Env, who: &str, path: &str) -> (StatusCode, Value) {
    call(e, "GET", path, Some(who), Value::Null).await
}

pub async fn exercise(e: &Env) {
    let fan = person(e, "rc-fan", "RcFan", true).await;
    let maker = person(e, "rc-maker", "RcMaker", true).await;
    person(e, "rc-other", "RcOther", true).await;
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,ended_at,confirmed_live_at,publisher_started_at,startup_deadline,alert_state) VALUES
        ('rc-oct','rc-maker','rc-oct',1,'ENDED','s','v','c','2020-10-10T20:00Z','2020-10-10T22:00Z','2020-10-10T20:00Z','2020-10-10T20:00Z','2020-10-10T20:00Z','skipped'),
        ('rc-nov','rc-maker','rc-nov',2,'ENDED','s','v','c','2020-11-30T20:00Z','2020-11-30T23:00Z','2020-11-30T20:00Z','2020-11-30T20:00Z','2020-11-30T20:00Z','skipped'),
        ('rc-dec','rc-maker','rc-dec',3,'ENDED','s','v','c','2020-12-01T20:00Z','2020-12-01T22:00Z','2020-12-01T20:00Z','2020-12-01T20:00Z','2020-12-01T20:00Z','skipped'),
        ('rc-dec2','rc-other','rc-dec2',1,'ENDED','s','v','c','2020-12-05T20:00Z','2020-12-05T22:00Z','2020-12-05T20:00Z','2020-12-05T20:00Z','2020-12-05T20:00Z','skipped')").await;
    // December's stream switched category halfway.
    e.sql("DELETE FROM broadcast_categories WHERE broadcast_id LIKE 'rc-%'")
        .await;
    e.sql(
        "INSERT INTO broadcast_categories(broadcast_id,name,started_at,ended_at) VALUES
        ('rc-nov','Chess','2020-11-30T20:00Z','2020-11-30T23:00Z'),
        ('rc-dec','Chess','2020-12-01T20:00Z','2020-12-01T21:00Z'),
        ('rc-dec','Pottery','2020-12-01T21:00Z','2020-12-01T22:00Z'),
        ('rc-dec2','Uncategorized','2020-12-05T20:00Z','2020-12-05T22:00Z')",
    )
    .await;
    e.sql("INSERT INTO watch_visits(broadcast_id,channel_id,viewer_key,source,started_at,last_at,seconds,counted) VALUES
        ('rc-oct','rc-maker','u:rc-fan','home','2020-10-10T20:00Z','2020-10-10T21:00Z',3600,true),
        ('rc-nov','rc-maker','u:rc-fan','home','2020-11-30T20:30Z','2020-11-30T21:30Z',3600,true),
        ('rc-dec','rc-maker','u:rc-fan','home','2020-12-01T20:30Z','2020-12-01T21:30Z',3600,true),
        ('rc-dec','rc-maker','b:rc-guest','home','2020-12-01T20:00Z','2020-12-01T20:30Z',1800,true),
        ('rc-dec','rc-maker','u:rc-maker','home','2020-12-01T20:00Z','2020-12-01T20:30Z',1800,true),
        ('rc-dec2','rc-other','u:rc-fan','home','2020-12-05T20:00Z','2020-12-05T20:30Z',1800,true),
        ('rc-dec2','rc-other','u:rc-fan','home','2020-12-05T21:00Z','2020-12-05T22:00Z',3600,false)").await;
    e.sql("INSERT INTO analytics_days(channel_id,day,watch_seconds,visits,viewers,live_seconds,peak_viewers,avg_viewers,new_follows,lost_follows,chat_messages) VALUES
        ('rc-maker','2020-10-10',3600,1,1,7200,1,1,0,0,0),
        ('rc-maker','2020-11-30',3600,1,1,10800,1,1,2,0,5),
        ('rc-maker','2020-12-01',7200,3,3,7200,3,2,5,1,40)").await;
    e.sql("INSERT INTO follows(follower_id,following_id,created_at) VALUES('rc-fan','rc-maker','2020-12-01T21:00Z')").await;
    e.sql("INSERT INTO xp_days(user_id,day,source,xp) VALUES('rc-fan','2020-12-01','watch',600),('rc-fan','2020-12-01','chat',20),('rc-fan','2020-12-05','chat',4)").await;

    // December isn't worked out until its last day has settled.
    close(e, "2021-01-02T01:00:00Z").await;
    assert_eq!(
        get(e, &fan, "/api/me/recaps").await.1["months"],
        json!(["2020-11"]),
        "nothing to recap in October: its visits were already partly deleted"
    );
    assert_eq!(
        get(e, &fan, "/api/me/recaps/2020").await.0,
        StatusCode::NOT_FOUND,
        "no year before December closes"
    );
    close(e, "2021-01-02T02:30:00Z").await;
    let (_, list) = get(e, &fan, "/api/me/recaps").await;
    assert_eq!(
        (&list["months"], &list["years"], &list["on"]),
        (
            &json!(["2020-12", "2020-11"]),
            &json!(["2020"]),
            &json!(true)
        )
    );

    // The viewer's December: counted visits only, split by hour and by category.
    let (status, december) = get(e, &fan, "/api/me/recaps/2020-12").await;
    assert_eq!(status, StatusCode::OK, "{december}");
    let v = &december["viewer"];
    for (key, expected) in [
        ("hours", json!(1.5)),
        ("streams", json!(2)),
        ("channels", json!(2)),
        ("days", json!(2)),
        ("longest_run", json!(1)),
        ("follows", json!(1)),
        ("chat_days", json!(2)),
        ("xp", json!(624)),
    ] {
        assert_eq!(v[key], expected, "{key}: {v}");
    }
    assert_eq!(
        v["categories"],
        json!([{"name":"Chess","hours":0.5},{"name":"Pottery","hours":0.5}])
    );
    assert_eq!(
        v["rhythm"],
        json!([{"month":"2020-12-01","hours":{"20":3600,"21":1800}}])
    );
    assert_eq!(v["top"][0]["channel"]["username"], "RcMaker");
    assert_eq!(v["top"][0]["hours"], json!(1.0));
    assert!(v["top"][0]["following_since"].is_string());
    assert_eq!(december["creator"], Value::Null, "never went live");
    assert_eq!(december["previous"]["viewer"]["hours"], json!(1.0));

    // The year adds up its months; the run of days crosses them.
    let (_, year) = get(e, &fan, "/api/me/recaps/2020").await;
    let v = &year["viewer"];
    assert_eq!(
        (&v["hours"], &v["days"], &v["longest_run"], &v["channels"]),
        (&json!(2.5), &json!(3), &json!(2), &json!(2))
    );
    assert_eq!(v["top"][0]["hours"], json!(2.0));
    assert_eq!(year["months"].as_array().unwrap().len(), 2);

    // The streamer's side: their own watching isn't theirs to recap; their channel is.
    let (_, month) = get(e, &maker, "/api/me/recaps/2020-12").await;
    assert_eq!(month["viewer"]["hours"], json!(0.0));
    let c = &month["creator"];
    for (key, expected) in [
        ("live_hours", json!(2.0)),
        ("watch_hours", json!(2.0)),
        ("streams", json!(1)),
        ("viewers", json!(3)),
        ("peak", json!(3)),
        ("avg_viewers", json!(2.0)),
        ("net_follows", json!(4)),
        ("messages", json!(40)),
    ] {
        assert_eq!(c[key], expected, "{key}: {c}");
    }
    assert_eq!(c["best"]["category"], "Chess");
    let (_, year) = get(e, &maker, "/api/me/recaps/2020").await;
    let c = &year["creator"];
    assert_eq!(
        (&c["live_hours"], &c["streams"], &c["viewers"]),
        (&json!(7.0), &json!(3), &Value::Null),
        "people aren't added up across months: {c}"
    );
    // Weighted by hours live: 2 + 3 hours at 1 viewer, 2 hours at 2.
    assert_eq!(c["avg_viewers"], json!(1.3));
    assert!(
        !year.to_string().contains("RcFan"),
        "a streamer's recap never names a viewer"
    );

    // Recaps outlive the visits they came from, and a month is worked out only once.
    e.sql("DELETE FROM watch_visits WHERE broadcast_id LIKE 'rc-%'")
        .await;
    close(e, "2021-01-20T00:00:00Z").await;
    assert_eq!(get(e, &fan, "/api/me/recaps/2020-12").await.1, december);

    // A blocked channel isn't named.
    e.sql("INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('rc-other','rc-fan')")
        .await;
    let top = get(e, &fan, "/api/me/recaps/2020-12").await.1["viewer"]["top"].clone();
    assert_eq!(top.as_array().unwrap().len(), 1);

    // Signed in only, real periods only, nothing for a month without a recap.
    let (status, _) = call(e, "GET", "/api/me/recaps/2020-12", None, Value::Null).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for bad in ["2020-13", "2019", "2020-10", "nope"] {
        assert_eq!(
            get(e, &fan, &format!("/api/me/recaps/{bad}")).await.0,
            StatusCode::NOT_FOUND,
            "{bad}"
        );
    }

    // Off deletes everything; on again works out only what the kept records allow.
    let set = async |on: bool| {
        call(e, "PUT", "/api/me/recaps", Some(&maker), json!({"on":on}))
            .await
            .0
    };
    assert_eq!(set(false).await, StatusCode::OK);
    let (_, list) = get(e, &maker, "/api/me/recaps").await;
    assert_eq!((&list["on"], &list["months"]), (&json!(false), &json!([])));
    assert_eq!(set(true).await, StatusCode::OK);
    let (_, again) = get(e, &maker, "/api/me/recaps/2020-12").await;
    assert_eq!(
        (
            &again["creator"]["live_hours"],
            &again["creator"]["viewers"]
        ),
        (&json!(2.0), &Value::Null)
    );

    // Deleting an account deletes its recaps and its place in other people's.
    e.sql("DELETE FROM users WHERE id='rc-maker'").await;
    let left: i64 = sqlx::query_scalar("SELECT (SELECT count(*) FROM recaps WHERE user_id='rc-maker')+(SELECT count(*) FROM recap_channels WHERE channel_id='rc-maker')")
        .fetch_one(&e.app.db).await.unwrap();
    assert_eq!(left, 0);
}
