//! Real Postgres transactions and HTTP permissions; synthetic accounts only, isolated schema.
use super::*;
use axum::{
    body::Body,
    http::{HeaderMap, Request, StatusCode},
};
use http_body_util::BodyExt;
use sqlx::{PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;

async fn call_full(
    app: &App,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Value,
) -> (StatusCode, HeaderMap, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("origin", &app.config.origin)
        .header("content-type", "application/json");
    if let Some(token) = token {
        request = request.header("cookie", format!("sver_dev={token}"));
    }
    let response = crate::router(app.clone())
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&body).unwrap_or(Value::Null),
    )
}
async fn call(
    app: &App,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let (status, _, body) = call_full(app, method, path, token, body).await;
    (status, body)
}
async fn sql(db: &PgPool, query: impl sqlx::SqlSafeStr) {
    sqlx::query(query).execute(db).await.unwrap();
}
async fn advance(app: &App, at: DateTime<Utc>) {
    let mut tx = app.db.begin().await.unwrap();
    engine::lock(&mut tx).await.unwrap();
    engine::advance(&mut tx, &app.config.factions, at)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}
async fn fixture(app: &App, n: usize, faction: Option<&str>) -> String {
    let id = format!("faction-user-{n}");
    let token = crate::security::token();
    let mut tx = app.db.begin().await.unwrap();
    sqlx::query("INSERT INTO users(id,username,email,date_of_birth,email_verified) VALUES($1,$2,$3,'1990-01-01',true)")
        .bind(&id).bind(format!("Faction{n}")).bind(format!("faction{n}@example.test")).execute(&mut *tx).await.unwrap();
    profiles::ensure_profile(&mut tx, &id).await.unwrap();
    sqlx::query("INSERT INTO sessions(id,user_id,token_hash,auth_version,mfa_verified,user_agent) SELECT $1,id,$2,auth_version,true,'synthetic' FROM users WHERE id=$1")
        .bind(&id).bind(crate::security::digest(&token)).execute(&mut *tx).await.unwrap();
    if let Some(f) = faction {
        sqlx::query(
            "INSERT INTO faction_members(user_id,faction,chosen_at,joined_at) VALUES($1,$2,$3,$3)",
        )
        .bind(&id)
        .bind(f)
        .bind(Utc::now() - Duration::days(1))
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    token
}
async fn exercise(app: App) {
    // Territory Spotlight picks a genre per day; pin today's to one no award uses, so the
    // influence numbers below don't depend on the date.
    sql(&app.db, "INSERT INTO faction_spotlights(day,genre) VALUES((now() AT TIME ZONE 'UTC')::date,'unused') ON CONFLICT(day) DO UPDATE SET genre='unused'").await;
    advance(&app, Utc::now()).await;
    // King of the Hill likewise: no award below falls in the Hill.
    sql(&app.db, "UPDATE faction_seasons SET hill='unused'").await;
    let mut tokens = Vec::new();
    for n in 0..10 {
        tokens.push(
            fixture(
                &app,
                n,
                if n == 9 {
                    None
                } else {
                    Some(if n == 2 {
                        "glint"
                    } else if n == 0 {
                        "myria"
                    } else {
                        "aetheron"
                    })
                },
            )
            .await,
        );
    }
    let now = Utc::now();
    let mut db = app.db.acquire().await.unwrap();
    let week = engine::current(&mut db, now).await.unwrap().unwrap();
    drop(db);
    // The war map: fixed spots, one capital per faction, and neighbors that touch on the map.
    let war = call(&app, "GET", "/api/factions/war", None, Value::Null).await;
    assert_eq!(war.0, StatusCode::OK, "{}", war.1);
    let genre = |id: &str| {
        war.1["genres"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(genre("art")["map"], json!({"q":1,"r":0}));
    assert_eq!(genre("strategy_4x")["capital"], true);
    assert_eq!(genre("art")["capital"], false);
    assert_eq!(
        genre("art")["neighbors"],
        json!(["strategy_4x", "puzzle_simulation", "education_coding"])
    );
    assert_eq!(
        genre("coop_party")["neighbors"],
        json!([
            "fps_battle_royale",
            "fighting",
            "rts_moba",
            "community_events"
        ])
    );
    for g in war.1["genres"].as_array().unwrap() {
        if g["map"].is_null() {
            continue;
        }
        for n in g["neighbors"].as_array().unwrap() {
            assert!(
                genre(n.as_str().unwrap())["neighbors"]
                    .as_array()
                    .unwrap()
                    .contains(&g["id"]),
                "{} and {n} must border each other",
                g["id"]
            );
        }
    }
    let capitals: Vec<_> = war.1["genres"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["capital"] == true)
        .map(|g| g["home"].as_str().unwrap())
        .collect();
    assert_eq!(capitals.len(), 3);
    for f in FACTIONS {
        assert!(capitals.contains(&f));
    }
    // Enrollment, original choice clock, one free change and no second free switch.
    let chosen = call(
        &app,
        "PUT",
        "/api/me/faction",
        Some(&tokens[9]),
        json!({"faction":"glint"}),
    )
    .await;
    assert_eq!(chosen.0, StatusCode::OK, "{}", chosen.1);
    assert_eq!(
        call(
            &app,
            "PUT",
            "/api/me/faction",
            None,
            json!({"faction":"myria"})
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &app,
            "PUT",
            "/api/me/faction",
            Some(&tokens[9]),
            json!({"faction":"invented"})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let first = call(
        &app,
        "PUT",
        "/api/me/faction",
        Some(&tokens[9]),
        json!({"faction":"myria"}),
    )
    .await;
    assert_eq!(first.0, StatusCode::OK);
    assert_eq!(first.1["chosen_at"], chosen.1["chosen_at"]);
    assert_eq!(
        call(
            &app,
            "PUT",
            "/api/me/faction",
            Some(&tokens[9]),
            json!({"faction":"aetheron"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    sql(&app.db,"UPDATE faction_members SET chosen_at=now()-interval '8 days' WHERE user_id='faction-user-2'").await;
    assert_eq!(
        call(
            &app,
            "PUT",
            "/api/me/faction",
            Some(&tokens[2]),
            json!({"faction":"myria"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );

    // Private votes, no voter identifiers, and post/report visibility confined to members.
    for path in [
        "/api/factions/aetheron/council",
        "/api/factions/aetheron/board",
        "/api/factions/aetheron/election",
    ] {
        assert_eq!(
            call(&app, "GET", path, Some(&tokens[2]), Value::Null)
                .await
                .0,
            StatusCode::FORBIDDEN,
            "{path}"
        );
        assert_eq!(
            call(&app, "GET", path, None, Value::Null).await.0,
            StatusCode::UNAUTHORIZED,
            "{path}"
        );
    }
    assert_eq!(
        call(&app, "GET", "/api/factions/aetheron", None, Value::Null)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            "PUT",
            "/api/factions/aetheron/council",
            Some(&tokens[1]),
            json!({"genre":"art"})
        )
        .await
        .0,
        StatusCode::OK
    );
    let council = call(
        &app,
        "GET",
        "/api/factions/aetheron/council",
        Some(&tokens[1]),
        Value::Null,
    )
    .await
    .1;
    assert_eq!(council["my_vote"], "art");
    assert!(!council.to_string().contains("faction-user"));
    // In the season's last battle no week follows, so a vote is refused rather than thrown away.
    let ends: DateTime<Utc> = sqlx::query_scalar("SELECT ends_at FROM faction_seasons")
        .fetch_one(&app.db)
        .await
        .unwrap();
    sql(
        &app.db,
        "UPDATE faction_seasons SET ends_at=(SELECT max(ends_at) FROM faction_weeks)",
    )
    .await;
    for (path, vote) in [
        ("council", json!({"genre":"music"})),
        ("election", json!({"username":"Faction3"})),
    ] {
        let (code, body) = call(
            &app,
            "PUT",
            &format!("/api/factions/aetheron/{path}"),
            Some(&tokens[1]),
            vote,
        )
        .await;
        assert_eq!(code, StatusCode::CONFLICT, "{path}: {body}");
        assert!(body.to_string().contains("last battle"), "{path}: {body}");
    }
    sqlx::query("UPDATE faction_seasons SET ends_at=$1")
        .bind(ends)
        .execute(&app.db)
        .await
        .unwrap();
    let post_id = profiles::new_id();
    let body = json!({"id":post_id,"body":"Let us build something together."});
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/factions/aetheron/board",
            Some(&tokens[1]),
            body.clone()
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/factions/aetheron/board",
            Some(&tokens[1]),
            body
        )
        .await
        .0,
        StatusCode::OK,
        "Replay is harmless"
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/factions/aetheron/board",
            Some(&tokens[1]),
            json!({"id":profiles::new_id(),"body":"Second post"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let report = json!({"target_type":"faction_post","target_id":post_id,"reason":"spam"});
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/reports",
            Some(&tokens[2]),
            report.clone()
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&app, "POST", "/api/reports", Some(&tokens[3]), report)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/admin/factions",
            Some(&tokens[1]),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/admin/factions/retry",
            Some(&tokens[1]),
            json!({"note":"retry"})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &app,
            "PUT",
            "/api/factions/aetheron/candidate",
            Some(&tokens[3]),
            json!({"enabled":true})
        )
        .await
        .0,
        StatusCode::OK
    );
    for n in [1, 4, 5] {
        assert_eq!(
            call(
                &app,
                "PUT",
                "/api/factions/aetheron/election",
                Some(&tokens[n]),
                json!({"username":"Faction3"})
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    sql(
        &app.db,
        "UPDATE users SET email_verified=false WHERE id='faction-user-8'",
    )
    .await;
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/factions/aetheron/board",
            Some(&tokens[8]),
            json!({"id":profiles::new_id(),"body":"Unverified"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // Catalog writes need staff step-up, and a running season freezes genre assignments.
    sql(
        &app.db,
        "UPDATE users SET mfa_enabled=true,mfa_secret='synthetic' WHERE id='faction-user-7'",
    )
    .await;
    sql(
        &app.db,
        "INSERT INTO staff_roles(user_id,role) VALUES('faction-user-7','admin')",
    )
    .await;
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/admin/factions",
            Some(&tokens[7]),
            Value::Null
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/admin/categories",
            Some(&tokens[7]),
            json!({"name":"Synthetic strategy","genre":"strategy_4x","note":"Test catalog"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            "PATCH",
            "/api/admin/categories/synthetic-strategy",
            Some(&tokens[7]),
            json!({"genre":"art","note":"Test move"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/admin/categories/synthetic-strategy/merge",
            Some(&tokens[7]),
            json!({"into":"art","note":"Test merge"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/admin/genres",
            Some(&tokens[7]),
            json!({"name":"Synthetic genre","note":"Test genre"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/admin/genres",
            Some(&tokens[7]),
            json!({"name":"Synthetic genre","note":"Test duplicate"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/admin/factions/retry",
            Some(&tokens[7]),
            json!({"note":"Nothing due yet"})
        )
        .await
        .0,
        StatusCode::OK
    );
    // The existing staff report workflow sees the private snapshot and removes the post.
    let queue = call(
        &app,
        "GET",
        "/api/admin/reports?type=faction_post",
        Some(&tokens[7]),
        Value::Null,
    )
    .await;
    assert_eq!(queue.0, StatusCode::OK);
    assert_eq!(
        queue.1["groups"][0]["current"]["body"],
        "Let us build something together."
    );
    let removed = call(
        &app,
        "POST",
        &format!("/api/admin/reports/faction_post/{post_id}/actions"),
        Some(&tokens[7]),
        json!({"action":"remove_content","note":"Synthetic moderation test"}),
    )
    .await;
    assert_eq!(removed.0, StatusCode::OK, "{}", removed.1);
    assert!(
        call(
            &app,
            "GET",
            "/api/factions/aetheron/board",
            Some(&tokens[1]),
            Value::Null
        )
        .await
        .1["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let mut tx = app.db.begin().await.unwrap();
    restore(&mut tx, &post_id, "VISIBLE").await.unwrap();
    tx.commit().await.unwrap();
    // A post leaves the board when its author leaves the faction, and returns if they come back.
    for (faction, shown) in [("aetheron", 1), ("myria", 0), ("aetheron", 1)] {
        sqlx::query("UPDATE faction_members SET faction=$1 WHERE user_id='faction-user-1'")
            .bind(faction)
            .execute(&app.db)
            .await
            .unwrap();
        let board = call(
            &app,
            "GET",
            "/api/factions/aetheron/board",
            Some(&tokens[3]),
            Value::Null,
        )
        .await;
        assert_eq!(
            board.1["items"].as_array().unwrap().len(),
            shown,
            "{faction}"
        );
    }
    // Elected authority is scoped to one faction and term; a normal member cannot remove it.
    sqlx::query("INSERT INTO faction_moderators(week_id,user_id,faction) VALUES($1,'faction-user-3','aetheron')").bind(week.id).execute(&app.db).await.unwrap();
    assert_eq!(
        call(
            &app,
            "DELETE",
            &format!("/api/factions/aetheron/board/{post_id}"),
            Some(&tokens[4]),
            json!({"note":"No authority"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &app,
            "DELETE",
            &format!("/api/factions/aetheron/board/{post_id}"),
            Some(&tokens[3]),
            json!({"note":"Elected moderator removal"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/factions/aetheron/board",
            Some(&tokens[8]),
            json!({"id":profiles::new_id(),"body":"x".repeat(501)})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // Verified source and audience facts, actual categories, bonuses, caps and time overlap.
    sql(&app.db,"INSERT INTO stream_settings(owner_id,title,category_id) VALUES('faction-user-0','Making art','art')").await;
    sql(&app.db,"INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,observed_at) VALUES('faction-live','faction-user-0','faction-live',1,'LIVE','s','v','c',now(),now(),now(),now())").await;
    sql(&app.db,"INSERT INTO playback_leases(broadcast_id,viewer_key,expires_at,level,signed_in,verified) VALUES('faction-live','u:faction-user-2',now()+interval '10 minutes','trusted',true,true),('faction-live','u:faction-user-1',now()+interval '10 minutes','counted',true,true)").await;
    // The broadcaster's own trusted lease is not an audience. A signed-out response stays personal.
    sql(
        &app.db,
        "DELETE FROM playback_leases WHERE broadcast_id='faction-live'",
    )
    .await;
    sql(&app.db, "INSERT INTO playback_leases(broadcast_id,viewer_key,expires_at,level,signed_in,verified) VALUES('faction-live','u:faction-user-0',now()+interval '10 minutes','trusted',true,true)").await;
    let (http_status, headers, own) = call_full(
        &app,
        "GET",
        "/api/channels/Faction0/live",
        Some(&tokens[0]),
        Value::Null,
    )
    .await;
    assert_eq!(http_status, StatusCode::OK);
    assert_eq!(own["war"]["code"], "no_audience");
    assert_eq!(own["war"]["counts"], false);
    assert!(own["war"].get("points").is_none());
    assert!(
        headers["cache-control"]
            .to_str()
            .unwrap()
            .contains("no-store")
    );
    let (_, _, guest) = call_full(
        &app,
        "GET",
        "/api/channels/Faction0/live",
        None,
        Value::Null,
    )
    .await;
    assert_eq!(guest["war"]["code"], "signed_out");
    assert_eq!(guest["war"]["counts"], false);
    sql(
        &app.db,
        "DELETE FROM playback_leases WHERE broadcast_id='faction-live'",
    )
    .await;
    sql(&app.db,"INSERT INTO playback_leases(broadcast_id,viewer_key,expires_at,level,signed_in,verified) VALUES('faction-live','u:faction-user-2',now()+interval '10 minutes','trusted',true,true),('faction-live','u:faction-user-1',now()+interval '10 minutes','counted',true,true)").await;
    let mut tx = app.db.begin().await.unwrap();
    sqlx::query("INSERT INTO faction_targets(week_id,faction,genre) VALUES($1,'glint','art')")
        .bind(week.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    let at = Utc::now();
    assert_eq!(
        watch(&app, &mut tx, "faction-live", "faction-user-1", 10_000, at)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        watch(&app, &mut tx, "faction-live", "faction-user-2", 10_000, at)
            .await
            .unwrap(),
        825,
        "Enemy turf and council bonus stack"
    );
    assert_eq!(
        watch(&app, &mut tx, "faction-live", "faction-user-2", 10_000, at)
            .await
            .unwrap(),
        0,
        "Duplicate heartbeat"
    );
    assert_eq!(
        stream(&app, &mut tx, "faction-live", 10_000, at)
            .await
            .unwrap(),
        1500
    );
    // Skirmish Hour doubles influence; the per-person hourly cap still binds afterwards.
    sql(&app.db, "INSERT INTO faction_skirmishes(id,starts_at) VALUES('skirmish-test',now()-interval '1 minute')").await;
    assert_eq!(
        chat(
            &app,
            &mut tx,
            "faction-user-0",
            "faction-user-2",
            "message-one"
        )
        .await
        .unwrap(),
        4,
        "Skirmish Hour doubles chat influence"
    );
    assert_eq!(
        chat(
            &app,
            &mut tx,
            "faction-user-0",
            "faction-user-2",
            "message-two"
        )
        .await
        .unwrap(),
        0,
        "Hourly cap is applied after bonuses, Skirmish Hour included"
    );
    sql(
        &app.db,
        "UPDATE faction_skirmishes SET cancelled_at=now() WHERE id='skirmish-test'",
    )
    .await;
    // Territory Spotlight and Raid Night apply 2x to their own awards only, and never stack.
    {
        let mut db = app.db.acquire().await.unwrap();
        let now = Utc::now();
        sql(
            &app.db,
            "UPDATE faction_spotlights SET genre='art' WHERE day=(now() AT TIME ZONE 'UTC')::date",
        )
        .await;
        assert_eq!(
            skirmish::multiplier(&mut db, now, "art", false)
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            skirmish::multiplier(&mut db, now, "music", true)
                .await
                .unwrap(),
            1,
            "no Raid Night yet"
        );
        sql(&app.db, "INSERT INTO faction_skirmishes(id,kind,starts_at) VALUES('raid-night-test','raid_night',now()-interval '2 hours')").await;
        assert_eq!(
            skirmish::multiplier(&mut db, now, "music", true)
                .await
                .unwrap(),
            2,
            "raided viewers in Raid Night"
        );
        assert_eq!(
            skirmish::multiplier(&mut db, now, "music", false)
                .await
                .unwrap(),
            1,
            "only raided viewers"
        );
        assert_eq!(
            skirmish::multiplier(&mut db, now, "art", true)
                .await
                .unwrap(),
            2,
            "events never stack"
        );
        sql(
            &app.db,
            "UPDATE faction_skirmishes SET cancelled_at=now() WHERE id='raid-night-test'",
        )
        .await;
        // King of the Hill: the season's Hill genre counts double too, and still never stacks.
        sql(
            &app.db,
            "UPDATE faction_seasons SET hill='music' WHERE finished_at IS NULL",
        )
        .await;
        assert_eq!(
            skirmish::multiplier(&mut db, now, "music", false)
                .await
                .unwrap(),
            2,
            "the Hill"
        );
        sql(
            &app.db,
            "UPDATE faction_seasons SET hill='art' WHERE finished_at IS NULL",
        )
        .await;
        assert_eq!(
            skirmish::multiplier(&mut db, now, "art", false)
                .await
                .unwrap(),
            2,
            "never stacks with the spotlight"
        );
        sql(&app.db, "UPDATE faction_seasons SET hill='unused'").await;
        sql(&app.db, "UPDATE faction_spotlights SET genre='unused' WHERE day=(now() AT TIME ZONE 'UTC')::date").await;
    }
    assert_eq!(
        chat(
            &app,
            &mut tx,
            "faction-user-0",
            "faction-user-2",
            "message-three"
        )
        .await
        .unwrap(),
        0
    );
    // Support counts where the supporter watches as a Trusted viewer, never a Counted one.
    let channel = ["faction-user-0".to_string()];
    let watched = watching(&mut tx, &channel, "faction-user-2").await.unwrap();
    assert_eq!(watched, ["faction-live"]);
    assert!(
        watching(&mut tx, &channel, "faction-user-1")
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        support(&app, &mut tx, &watched, "faction-user-2", "settled-one")
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        support(&app, &mut tx, &watched, "faction-user-2", "settled-two")
            .await
            .unwrap(),
        0,
        "One distinct supporter per UTC day"
    );
    assert_eq!(
        support(&app, &mut tx, &watched, "faction-user-2", "settled-one")
            .await
            .unwrap(),
        0,
        "Payment replay"
    );
    tx.commit().await.unwrap();
    // Raids into a member's channel: nothing for an empty raid; a cross-faction raid in a Raid
    // Night counts double (5, +10% council target, x2) and the raider's daily raid cap binds.
    sql(
        &app.db,
        "UPDATE broadcasts SET observed_at=now() WHERE id='faction-live'",
    )
    .await;
    let (_, _, owner_live) = call_full(
        &app,
        "GET",
        "/api/channels/Faction0/live",
        Some(&tokens[0]),
        Value::Null,
    )
    .await;
    assert_eq!(owner_live["war"]["counts"], true);
    assert!(
        !owner_live["war"]["detail"]
            .as_str()
            .unwrap()
            .contains("chose this category")
    );
    let (_, _, viewer_live) = call_full(
        &app,
        "GET",
        "/api/channels/Faction0/live",
        Some(&tokens[2]),
        Value::Null,
    )
    .await;
    assert_eq!(viewer_live["war"]["code"], "ready");
    assert!(
        viewer_live["war"]["detail"]
            .as_str()
            .unwrap()
            .contains("target")
    );
    assert!(
        viewer_live["war"]["detail"]
            .as_str()
            .unwrap()
            .contains("not a record of points awarded")
    );
    assert!(viewer_live["war"]["checkpoint_at"].is_string());
    assert!(!viewer_live.to_string().to_lowercase().contains("threshold"));
    let (_, _, counted) = call_full(
        &app,
        "GET",
        "/api/channels/Faction0/live",
        Some(&tokens[1]),
        Value::Null,
    )
    .await;
    assert_eq!(counted["war"]["code"], "waiting");
    assert_eq!(counted["war"]["counts"], false);
    sql(&app.db, "INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,ended_at) VALUES('raider-live','faction-user-2','raider-live',1,'ENDED','s','v','c',now(),now(),now(),now())").await;
    for (id, arrivals) in [("raid-empty", 0), ("raid-one", 3), ("raid-two", 2)] {
        sqlx::query("INSERT INTO raids(id,raider_id,broadcast_id,target_id,target_broadcast_id,execute_at,status,arrivals,counted_at) VALUES($1,'faction-user-2','raider-live','faction-user-0','faction-live',now(),'moved',$2,now())")
            .bind(id).bind(arrivals).execute(&app.db).await.unwrap();
    }
    sql(&app.db, "INSERT INTO faction_skirmishes(id,kind,starts_at) VALUES('raid-night-two','raid_night',now()-interval '1 minute')").await;
    assert_eq!(super::raid(&app, "raid-empty").await.unwrap(), 0);
    assert_eq!(super::raid(&app, "raid-one").await.unwrap(), 10);
    assert_eq!(
        super::raid(&app, "raid-one").await.unwrap(),
        0,
        "Raid replay"
    );
    assert_eq!(
        super::raid(&app, "raid-two").await.unwrap(),
        0,
        "Daily raid cap"
    );
    sql(
        &app.db,
        "UPDATE faction_skirmishes SET cancelled_at=now() WHERE id='raid-night-two'",
    )
    .await;
    assert!(
        sqlx::query("UPDATE faction_influence SET points=points+1")
            .execute(&app.db)
            .await
            .is_err()
    );
    // Concurrent attempts on different event IDs still share the same person/day cap.
    let mut tasks = Vec::new();
    for i in 0..5 {
        let app = app.clone();
        tasks.push(tokio::spawn(async move {
            let mut tx = app.db.begin().await.unwrap();
            let at = Utc::now() + Duration::seconds(15 * (i + 1));
            watch(&app, &mut tx, "faction-live", "faction-user-2", 15_000, at)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    // The cap is per UTC day of `at`, and a run just before midnight spreads these events over two days.
    let earned:i64=sqlx::query_scalar("SELECT max(points)::bigint FROM (SELECT sum(points) AS points FROM faction_influence WHERE user_id='faction-user-2' AND source='watch' GROUP BY date_trunc('day',happened_at AT TIME ZONE 'UTC')) days").fetch_one(&app.db).await.unwrap();
    assert!(earned <= app.config.factions.daily_caps[1]);
    // No Trusted viewer, no streaming points; unverified supporter and expired playback also fail.
    sql(
        &app.db,
        "UPDATE playback_leases SET expires_at=now()-interval '1 second'",
    )
    .await;
    let mut tx = app.db.begin().await.unwrap();
    assert_eq!(
        stream(&app, &mut tx, "faction-live", 10_000, Utc::now())
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        watch(
            &app,
            &mut tx,
            "faction-live",
            "faction-user-2",
            10_000,
            Utc::now()
        )
        .await
        .unwrap(),
        0
    );
    tx.commit().await.unwrap();

    // Synthetic ledger facts drive a future checkpoint without weakening production clocks.
    sql(
        &app.db,
        "INSERT INTO faction_genres(id,name,position) VALUES('neutral_test','Neutral test',999)",
    )
    .await;
    sqlx::query("INSERT INTO faction_territories(season_id,genre) VALUES($1,'neutral_test')")
        .bind(week.season_id)
        .execute(&app.db)
        .await
        .unwrap();
    for (event, genre, side, points) in [
        ("held-a", "music", "glint", 100),
        ("held-b", "music", "myria", 105),
        ("neutral-a", "neutral_test", "myria", 5000),
        ("art-a", "art", "myria", 5000),
    ] {
        sqlx::query("INSERT INTO faction_influence(event_key,user_id,faction,week_id,genre,source,points,happened_at) VALUES($1,'faction-user-0',$2,$3,$4,'stream',$5,$6)")
            .bind(event).bind(side).bind(week.id).bind(genre).bind(points as i64).bind(now).execute(&app.db).await.unwrap();
    }
    // Mid-week the map says who would take each genre, by the checkpoint's own rule, and nothing
    // has changed hands. A lead inside the margin is not a pending flip.
    let standing = |war: &Value, id: &str| {
        let genres = war["genres"].as_array().unwrap();
        let g = genres.iter().find(|g| g["id"] == id).unwrap();
        (g["holder"].clone(), g["pending"].clone())
    };
    let (_, war) = call(&app, "GET", "/api/factions/war", None, Value::Null).await;
    assert_eq!(standing(&war, "music"), (json!("glint"), Value::Null));
    assert_eq!(standing(&war, "art"), (json!("aetheron"), json!("myria")));
    assert_eq!(
        standing(&war, "neutral_test"),
        (Value::Null, json!("myria"))
    );
    advance(&app, week.ends_at).await;
    let (_, war) = call(&app, "GET", "/api/factions/war", None, Value::Null).await;
    assert_eq!(
        standing(&war, "art"),
        (json!("myria"), Value::Null),
        "the checkpoint makes the flip, and the new week starts with none pending"
    );
    let recorded = war["history"][0]["genres"].as_array().unwrap();
    let art = recorded.iter().find(|g| g["id"] == "art").unwrap();
    assert_eq!(art["previous_holder"], "aetheron");
    assert_eq!(art["holder"], "myria");
    assert!(
        art.get("pending").is_none(),
        "a finished week has nothing pending"
    );
    let mut db = app.db.acquire().await.unwrap();
    let next = engine::current(&mut db, week.ends_at)
        .await
        .unwrap()
        .unwrap();
    let holder: Option<String> = sqlx::query_scalar(
        "SELECT holder FROM faction_territories WHERE season_id=$1 AND genre='music'",
    )
    .bind(week.season_id)
    .fetch_one(&mut *db)
    .await
    .unwrap();
    assert_eq!(
        holder.as_deref(),
        Some("glint"),
        "An exact 5% lead keeps the holder"
    );
    let claimed: String = sqlx::query_scalar(
        "SELECT holder FROM faction_territories WHERE season_id=$1 AND genre='neutral_test'",
    )
    .bind(week.season_id)
    .fetch_one(&mut *db)
    .await
    .unwrap();
    assert_eq!(claimed, "myria");
    let elected:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM faction_moderators WHERE week_id=$1 AND user_id='faction-user-3')").bind(next.id).fetch_one(&mut *db).await.unwrap();
    assert!(elected);
    let target: String = sqlx::query_scalar(
        "SELECT genre FROM faction_targets WHERE week_id=$1 AND faction='aetheron'",
    )
    .bind(next.id)
    .fetch_one(&mut *db)
    .await
    .unwrap();
    assert_eq!(target, "art");
    let season = engine::latest(&mut db).await.unwrap().unwrap();
    drop(db);
    advance(&app, week.ends_at).await;
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM faction_weeks WHERE starts_at=$1")
        .bind(week.ends_at)
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(n, 1);
    // Someone who joins the winning side at the very end, without fighting, gets no reward.
    sqlx::query("INSERT INTO users(id,email,username,email_verified,date_of_birth) VALUES('faction-late','faction-late@example.test','FactionLate',true,'1990-01-01')")
        .execute(&app.db).await.unwrap();
    sqlx::query("INSERT INTO faction_members(user_id,faction,chosen_at,joined_at) VALUES('faction-late','myria',$1,$1)")
        .bind(season.ends_at - chrono::Duration::hours(1)).execute(&app.db).await.unwrap();
    // A suspended member isn't told.
    sqlx::query("INSERT INTO users(id,email,username,email_verified,date_of_birth) VALUES('faction-gone','faction-gone@example.test','FactionGone',true,'1990-01-01')")
        .execute(&app.db).await.unwrap();
    let mut db = app.db.acquire().await.unwrap();
    profiles::ensure_profile(&mut db, "faction-gone")
        .await
        .unwrap();
    drop(db);
    sql(&app.db, "INSERT INTO faction_members(user_id,faction,chosen_at,joined_at) VALUES('faction-gone','myria',now(),now())").await;
    sql(
        &app.db,
        "UPDATE profiles SET restricted_until=now()+interval '1 day' WHERE user_id='faction-gone'",
    )
    .await;
    // The last battle: 30 Aetheron members score 300 on ground their side already holds.
    let last_day = season.ends_at - Duration::hours(1);
    advance(&app, last_day).await;
    sql(&app.db, "INSERT INTO users(id,email,username,email_verified,date_of_birth) SELECT 'crowd-'||n,'crowd'||n||'@example.test','Crowd'||n,true,'1990-01-01' FROM generate_series(1,30) n").await;
    sql(&app.db, "INSERT INTO faction_members(user_id,faction,chosen_at,joined_at) SELECT 'crowd-'||n,'aetheron',now(),now() FROM generate_series(1,30) n").await;
    let held: String = sqlx::query_scalar("SELECT genre FROM faction_territories WHERE season_id=$1 AND holder='aetheron' ORDER BY genre LIMIT 1")
        .bind(season.id).fetch_one(&app.db).await.unwrap();
    sqlx::query("INSERT INTO faction_influence(event_key,user_id,faction,week_id,genre,source,points,happened_at) SELECT 'crowd-'||n,'crowd-'||n,'aetheron',(SELECT id FROM faction_weeks WHERE completed_at IS NULL),$1,'stream',10,$2 FROM generate_series(1,30) n")
        .bind(&held).bind(last_day).execute(&app.db).await.unwrap();
    advance(&app, season.ends_at).await;
    // Switching sides in the break doesn't rewrite how that battle ended.
    sql(&app.db, "UPDATE faction_members SET faction='glint' WHERE user_id LIKE 'crowd-%' AND user_id>'crowd-2'").await;
    let mut db = app.db.acquire().await.unwrap();
    let war = read::war_data(&mut db, &app, season.ends_at + Duration::days(1))
        .await
        .unwrap();
    let ground = war["genres"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == held.as_str())
        .unwrap();
    assert_eq!(ground["holder"], "aetheron");
    assert_eq!(ground["scores"][1]["faction"], "aetheron");
    assert_eq!(
        ground["scores"][1]["score"],
        json!(10.0),
        "300 points over 30 members"
    );
    // Nor does the hub forget who earned influence in it.
    let hub = call(&app, "GET", "/api/factions/aetheron", None, Value::Null)
        .await
        .1;
    let leaders = hub["weekly_leaders"].as_array().unwrap();
    assert_eq!(leaders.len(), 30, "everyone from the last battle");
    assert!(leaders.iter().all(|l| l["influence"] == 10));
    let ended = engine::latest(&mut db).await.unwrap().unwrap();
    assert!(ended.finished_at.is_some());
    assert_eq!(
        ended.winners,
        vec!["myria"],
        "The captured neutral genre and art give Myria the final majority"
    );
    assert_eq!(
        status(&mut db, "faction-user-2", season.ends_at)
            .await
            .unwrap()["can_choose"],
        true
    );
    // Every member hears the result once: the badge only for those who earned it.
    let notices: Vec<(String, String, String, bool, bool)> = sqlx::query_as("SELECT m.faction,n.payload->>'title',n.payload->>'body',r.user_id IS NOT NULL,n.user_id='faction-late' FROM notifications n JOIN faction_members m ON m.user_id=n.user_id LEFT JOIN faction_rewards r ON r.user_id=n.user_id WHERE n.kind='season'")
        .fetch_all(&mut *db).await.unwrap();
    let gone: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notifications WHERE user_id='faction-gone'")
            .fetch_one(&mut *db)
            .await
            .unwrap();
    assert_eq!(gone, 0, "a suspended member isn't told");
    let told: i64 = sqlx::query_scalar("SELECT count(*) FROM faction_members m JOIN channel_users c ON c.id=m.user_id AND c.eligible")
        .fetch_one(&mut *db).await.unwrap();
    assert_eq!(notices.len() as i64, told);
    for (faction, title, body, badge, _) in &notices {
        assert_eq!(title, "Season 1 is over: Myria won");
        let result = match (faction.as_str(), badge) {
            (_, true) => "Your side won, and the Season 1 badge is on your profile.",
            ("myria", false) => "Your side won.",
            _ => "Next season, the map is redrawn.",
        };
        assert_eq!(
            *body,
            format!("{result} You can switch factions until Season 2 starts.")
        );
    }
    assert!(notices.iter().any(|n| n.3), "a winner with the badge");
    assert!(notices.iter().any(|n| n.4 && !n.3), "a winner without it");
    assert!(notices.iter().any(|n| n.0 != "myria"), "the other sides");
    // Between seasons the switching text gets the date switching closes, never a past one.
    let switching = status(
        &mut db,
        "faction-user-2",
        season.ends_at + Duration::days(1),
    )
    .await
    .unwrap();
    assert_eq!(switching["free_switch_until"], Value::Null);
    assert_eq!(switching["switch_closes_at"], json!(season.next_starts_at));
    // The Hill still shows in the break, because the final scoreboard counts it.
    let hill: String = sqlx::query_scalar("UPDATE faction_seasons SET hill='art' RETURNING hill")
        .fetch_one(&mut *db)
        .await
        .unwrap();
    let summary = skirmish::summary(&mut db, season.ends_at).await.unwrap();
    assert_eq!(summary["hill"]["genre"], json!(hill));
    assert_eq!(summary["hill"]["holder"], "myria");
    let reward_count: i64 = sqlx::query_scalar("SELECT count(*) FROM faction_rewards")
        .fetch_one(&mut *db)
        .await
        .unwrap();
    assert!(reward_count > 0);
    let late: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM faction_rewards WHERE user_id='faction-late')",
    )
    .fetch_one(&mut *db)
    .await
    .unwrap();
    assert!(
        !late,
        "rewards go to members who earned influence this season"
    );
    drop(db);
    advance(&app, season.ends_at).await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM faction_rewards")
            .fetch_one(&app.db)
            .await
            .unwrap(),
        reward_count
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM notifications WHERE kind='season'")
            .fetch_one(&app.db)
            .await
            .unwrap(),
        told,
        "a replay tells nobody twice"
    );
    advance(&app, season.next_starts_at).await;
    let mut db = app.db.acquire().await.unwrap();
    let new = engine::latest(&mut db).await.unwrap().unwrap();
    assert_eq!(new.number, 2);
    let reset:bool=sqlx::query_scalar("SELECT bool_and(t.holder IS NOT DISTINCT FROM g.home) FROM faction_territories t JOIN faction_genres g ON g.id=t.genre WHERE t.season_id=$1").bind(new.id).fetch_one(&mut *db).await.unwrap();
    assert!(reset);
    // Home features last season's winners from this for the whole season.
    let war = read::war_data(&mut db, &app, new.ends_at - Duration::hours(1))
        .await
        .unwrap();
    assert_eq!(war["season"]["finished"], false);
    assert_eq!(war["previous_winners"], json!(["myria"]));
    drop(db);
    // Down for longer than the next break: season 3 has already started, so nobody is told that
    // switching is open.
    advance(&app, new.next_starts_at).await;
    let late: Vec<String> = sqlx::query_scalar("SELECT payload->>'body' FROM notifications WHERE kind='season' AND payload->>'title' LIKE 'Season 2 is over%'")
        .fetch_all(&app.db).await.unwrap();
    assert!(!late.is_empty());
    assert!(late.iter().all(|b| !b.contains("switch")), "{late:?}");
    // Erasure removes attribution without rewriting season totals.
    sql(&app.db, "DELETE FROM users WHERE id='faction-user-2'").await;
    assert!(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM faction_influence WHERE user_id IS NULL AND faction='glint')").fetch_one(&app.db).await.unwrap());
}

/// The path production takes at a season's end, on the real clock: the background job, a failed
/// checkpoint, its retry, and the bonus Valor.
async fn season_end(app: App) {
    let start = app.config.factions.starts_at.unwrap();
    advance(&app, start + Duration::hours(1)).await;
    sql(&app.db, "UPDATE faction_seasons SET hill='unused'").await;
    let mut db = app.db.acquire().await.unwrap();
    let season = engine::latest(&mut db).await.unwrap().unwrap();
    drop(db);
    for (n, faction) in ["glint", "glint", "aetheron", "glint", "glint"]
        .iter()
        .enumerate()
    {
        fixture(&app, n, Some(faction)).await;
    }
    // Every weekly checkpoint, then the last battle: Glint takes one Aetheron genre, so it holds
    // six and wins. Member 3 is on the winning side but earned nothing; member 4 is one point short
    // of the bonus Valor, and member 1 reaches it over two weeks and two sources.
    let enough = app.config.factions.season_valor_minimum();
    assert_eq!(enough, 25_000, "ten days at the daily cap");
    sqlx::query("INSERT INTO faction_influence(event_key,user_id,faction,week_id,genre,source,points,happened_at) SELECT 'first-week','faction-user-1','glint',id,'music','stream',$1,starts_at FROM faction_weeks WHERE completed_at IS NULL")
        .bind(enough - 500).execute(&app.db).await.unwrap();
    let last_day = season.ends_at - Duration::minutes(1);
    advance(&app, last_day).await;
    sqlx::query("INSERT INTO faction_influence(event_key,user_id,faction,week_id,genre,source,points,happened_at) SELECT 'end-'||n,'faction-user-'||n,CASE WHEN n=2 THEN 'aetheron' ELSE 'glint' END,(SELECT id FROM faction_weeks WHERE completed_at IS NULL),'art','watch',CASE n WHEN 0 THEN $2 WHEN 1 THEN 500 WHEN 2 THEN 10 ELSE $2-1 END,$1 FROM unnest(ARRAY[0,1,2,4]) n")
        .bind(last_day).bind(enough).execute(&app.db).await.unwrap();

    // The checkpoint can't finish. Pages, chat and playback carry on, and earn nothing meanwhile.
    sql(&app.db, "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'refused'; END $$").await;
    sql(&app.db, "CREATE TRIGGER refuse BEFORE INSERT ON faction_rewards FOR EACH ROW EXECUTE FUNCTION refuse()").await;
    assert!(engine::tick(&app).await.is_err());
    let failed: (i32, bool) = sqlx::query_as(
        "SELECT attempts,last_error IS NOT NULL FROM faction_weeks WHERE completed_at IS NULL",
    )
    .fetch_one(&app.db)
    .await
    .unwrap();
    assert_eq!(failed, (1, true), "staff see the failure");
    let mut tx = app.db.begin().await.unwrap();
    let points = influence::discord(&app, &mut tx, "faction-user-0", "art", "during-failure")
        .await
        .unwrap();
    assert_eq!(points, 0);
    tx.commit()
        .await
        .expect("the caller's own work still commits");
    let (code, war) = call(&app, "GET", "/api/factions/war", None, Value::Null).await;
    assert_eq!(code, StatusCode::OK, "{war}");
    assert_eq!(war["season"]["finished"], false, "nothing half-done shows");

    // The next pass finishes it, whole and once.
    sql(&app.db, "DROP TRIGGER refuse ON faction_rewards").await;
    engine::tick(&app).await.unwrap();
    engine::tick(&app).await.unwrap();
    let mut db = app.db.acquire().await.unwrap();
    let ended = engine::latest(&mut db).await.unwrap().unwrap();
    assert_eq!((ended.number, ended.winners), (1, vec!["glint".into()]));
    assert!(ended.finished_at.is_some());
    let rewarded: Vec<(String, bool)> =
        sqlx::query_as("SELECT user_id,valor_pending FROM faction_rewards ORDER BY user_id")
            .fetch_all(&mut *db)
            .await
            .unwrap();
    assert_eq!(
        rewarded,
        [
            ("faction-user-0".to_string(), true),
            ("faction-user-1".to_string(), true),
            ("faction-user-4".to_string(), false)
        ],
        "all who fought get the badge, but member 4 no Valor"
    );
    let told: Vec<bool> = sqlx::query_scalar("SELECT payload->>'body' LIKE '%badge%100 bonus Valor%' FROM notifications WHERE kind='season' AND user_id IN ('faction-user-0','faction-user-1','faction-user-4') ORDER BY user_id")
        .fetch_all(&mut *db).await.unwrap();
    assert_eq!(told, [true, true, false]);

    // With no amount set, rewards stay owed.
    let mut unset = app.config.as_ref().clone();
    unset.factions.season_valor = 0;
    let unset = App::new(app.db.clone(), unset).await.unwrap();
    engine::pay_rewards(&unset).await.unwrap();
    let balance = async |n: usize| {
        let mut db = app.db.acquire().await.unwrap();
        crate::ledger::balance(&mut db, &format!("valor:faction-user-{n}"), "valor")
            .await
            .unwrap()
    };
    assert_eq!(balance(0).await, 0);
    // Set, each winner is paid once, however often it runs; a restricted one once that lifts.
    sql(&app.db, "UPDATE profiles SET restricted_until=now()+interval '1 day' WHERE user_id='faction-user-1'").await;
    let (a, b) = tokio::join!(engine::pay_rewards(&app), engine::pay_rewards(&app));
    a.unwrap();
    b.unwrap();
    assert_eq!((balance(0).await, balance(1).await), (100, 0));
    sql(
        &app.db,
        "UPDATE profiles SET restricted_until=NULL WHERE user_id='faction-user-1'",
    )
    .await;
    engine::pay_rewards(&app).await.unwrap();
    engine::pay_rewards(&app).await.unwrap();
    assert_eq!((balance(0).await, balance(1).await), (100, 100));
    assert_eq!(
        (balance(2).await, balance(3).await, balance(4).await),
        (0, 0, 0),
        "not the losing side, nor a winner short of the minimum"
    );
    assert_eq!(
        crate::ledger::balance(&mut db, "valor:rewards", "valor")
            .await
            .unwrap(),
        -200
    );
    let owed: i64 = sqlx::query_scalar("SELECT count(*) FROM faction_rewards WHERE valor_pending")
        .fetch_one(&mut *db)
        .await
        .unwrap();
    assert_eq!(owed, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn faction_lifecycle_permissions_and_replay() {
    isolated(Utc::now() - Duration::hours(1), exercise).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn season_end_job_recovers_and_pays_once() {
    // Three months and a day ago: the season ended one to four days ago, inside its break.
    let start = Utc::now() - chrono::Months::new(3) - Duration::days(1);
    isolated(start, season_end).await;
}
/// Runs `body` in its own schema, with a season that starts at `starts_at`.
async fn isolated<F: Future<Output = ()> + Send + 'static>(
    starts_at: DateTime<Utc>,
    body: fn(App) -> F,
) {
    let url = std::env::var("DATABASE_URL").expect("Use scripts/dev.ps1 test");
    let parsed = url::Url::parse(&url).unwrap();
    assert_eq!(parsed.path(), "/sver_rebuild");
    assert!(matches!(parsed.host_str(), Some("localhost" | "127.0.0.1")));
    let admin = PgPoolOptions::new()
        .max_connections(2)
        .connect(&url)
        .await
        .unwrap();
    let schema = format!("factions_test_{}", uuid::Uuid::new_v4().simple());
    sql(
        &admin,
        sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")),
    )
    .await;
    let search = format!("SET search_path TO {schema}");
    let db = PgPoolOptions::new()
        .max_connections(12)
        .after_connect(move |db, _| {
            let search = search.clone();
            Box::pin(async move {
                sqlx::query(sqlx::AssertSqlSafe(search)).execute(db).await?;
                Ok(())
            })
        })
        .connect(&url)
        .await
        .unwrap();
    sqlx::migrate!("../../../../migrations")
        .run(&db)
        .await
        .unwrap();
    let mut config = crate::Config::from_env().unwrap();
    config.factions = Tuning {
        starts_at: Some(starts_at),
        points_per_second: [100, 50],
        chat_points: 2,
        supporter_points: 2,
        daily_caps: [10_000, 2500, 10, 100],
        chat_hourly_cap: 4,
        minimum_divisor: 25,
        flip_margin_bps: 500,
        neutral_minimum: 100,
        ..Tuning::default()
    };
    let app = App::new(db.clone(), config).await.unwrap();
    let result = tokio::spawn(body(app)).await;
    db.close().await;
    sql(
        &admin,
        sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")),
    )
    .await;
    admin.close().await;
    result.unwrap();
}
