//! Guild leadership (docs/GUILDS.md): leaders are 18 or older, and an accepted designated
//! successor takes over before the senior officers.
use super::{
    Env,
    chat::{call, person},
};
use axum::http::StatusCode;
use serde_json::{Value, json};

/// A verified streamer with authenticator 2FA who has gone live once.
async fn streamer(e: &Env, id: &str, name: &str) -> String {
    let token = person(e, id, name, true).await;
    sqlx::query("UPDATE users SET mfa_enabled=true,mfa_secret=$2 WHERE id=$1")
        .bind(id)
        .bind(sver::security::seal(&e.app, &format!("totp:{id}"), "JBSWY3DPEHPK3PXP").unwrap())
        .execute(&e.app.db)
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET mfa_verified=true WHERE user_id=$1")
        .bind(id)
        .execute(&e.app.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,alert_state,confirmed_live_at) VALUES($1,$1,$1,1,'LIVE','s','v','c',now(),now(),now(),'skipped',now())")
        .bind(id).execute(&e.app.db).await.unwrap();
    token
}
async fn act(e: &Env, token: &str, body: Value) -> StatusCode {
    call(e, "POST", "/api/guilds/heirs/actions", Some(token), body)
        .await
        .0
}
async fn page(e: &Env, token: &str) -> Value {
    let (s, v) = call(e, "GET", "/api/guilds/heirs", Some(token), Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}
async fn can_create(e: &Env, token: &str) -> bool {
    call(e, "GET", "/api/me/guilds", Some(token), Value::Null)
        .await
        .1["can_create"]
        .as_bool()
        .unwrap()
}
/// entity_owner_history for the guild, oldest first: (owner, reason, still current).
async fn history(e: &Env) -> Vec<(Option<String>, String, bool)> {
    sqlx::query_as("SELECT h.owner_id,h.reason,h.to_at IS NULL FROM entity_owner_history h JOIN guilds g ON g.id=h.entity_id WHERE h.entity_kind='guild' AND g.slug='heirs' ORDER BY h.id")
        .fetch_all(&e.app.db).await.unwrap()
}
fn row(owner: Option<&str>, reason: &str, open: bool) -> (Option<String>, String, bool) {
    (owner.map(str::to_owned), reason.to_owned(), open)
}
async fn succeed(e: &Env, gone: &str) {
    sqlx::query("DELETE FROM users WHERE id=$1")
        .bind(gone)
        .execute(&e.app.db)
        .await
        .unwrap();
    sver::guilds::tick(&e.app).await.unwrap();
}

pub async fn exercise(e: &Env) {
    let lead = streamer(e, "heir-lead", "HeirLead").await;
    let a = streamer(e, "heir-a", "HeirA").await;
    let d = streamer(e, "heir-d", "HeirD").await;
    let b = streamer(e, "heir-b", "HeirB").await;
    let kid = streamer(e, "heir-kid", "HeirKid").await;
    e.sql("UPDATE users SET date_of_birth=current_date-interval '15 years' WHERE id='heir-kid'")
        .await;
    let branding =
        json!({"name":"Heir Guild","slug":"heirs","tag":"HEIR","about":"Succession checks"});

    // Leading a guild is for adults; a missing birth date never passes.
    assert!(!can_create(e, &kid).await);
    let (s, v) = call(e, "POST", "/api/guilds", Some(&kid), branding.clone()).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(v.to_string().contains("18 or older"), "{v}");
    e.sql("UPDATE users SET date_of_birth=NULL WHERE id='heir-kid'")
        .await;
    assert_eq!(
        call(e, "POST", "/api/guilds", Some(&kid), branding.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    e.sql("UPDATE users SET date_of_birth=current_date-interval '15 years' WHERE id='heir-kid'")
        .await;
    assert!(can_create(e, &lead).await);
    let (s, v) = call(e, "POST", "/api/guilds", Some(&lead), branding).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(history(e).await, [row(Some("heir-lead"), "created", true)]);

    // Members join in order A, D, B, then the minor; A, D and B become officers.
    for (token, name) in [
        (&a, "HeirA"),
        (&d, "HeirD"),
        (&b, "HeirB"),
        (&kid, "HeirKid"),
    ] {
        assert_eq!(
            act(e, token, json!({"action":"apply","message":"Let me in"})).await,
            StatusCode::OK
        );
        assert_eq!(
            act(e, &lead, json!({"action":"accept","username":name})).await,
            StatusCode::OK
        );
    }
    e.sql("UPDATE guild_members SET joined_at=now()-CASE user_id WHEN 'heir-lead' THEN interval '50 days' WHEN 'heir-a' THEN interval '40 days' WHEN 'heir-d' THEN interval '30 days' WHEN 'heir-b' THEN interval '20 days' ELSE interval '10 days' END").await;
    for name in ["HeirA", "HeirD", "HeirB"] {
        assert_eq!(
            act(
                e,
                &lead,
                json!({"action":"officer","username":name,"enabled":true})
            )
            .await,
            StatusCode::OK
        );
    }
    // Handing the guild to a minor is refused on every path.
    assert_eq!(
        act(e, &lead, json!({"action":"transfer","username":"HeirKid"})).await,
        StatusCode::FORBIDDEN
    );

    // The successor must be an adult officer, named by the leader.
    let name = |user: &str| json!({"action":"successor","username":user,"enabled":true});
    assert_eq!(
        act(e, &lead, name("HeirKid")).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        act(
            e,
            &lead,
            json!({"action":"officer","username":"HeirKid","enabled":true})
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(act(e, &lead, name("HeirKid")).await, StatusCode::FORBIDDEN);
    assert_eq!(act(e, &a, name("HeirB")).await, StatusCode::FORBIDDEN);
    assert_eq!(act(e, &lead, name("HeirB")).await, StatusCode::OK);
    assert_eq!(page(e, &b).await["viewer"]["successor_pending"], true);
    assert_eq!(page(e, &d).await["viewer"]["successor_pending"], false);
    assert_eq!(
        page(e, &lead).await["management"]["successor"],
        json!({"username":"HeirB","accepted":false})
    );
    let notices: i64 = sqlx::query_scalar("SELECT (SELECT count(*) FROM notifications WHERE user_id='heir-b' AND kind='guild_transfer')+(SELECT count(*) FROM mail_jobs WHERE user_id='heir-b')")
        .fetch_one(&e.app.db).await.unwrap();
    assert_eq!(notices, 2, "site notice and email to the named officer");
    assert_eq!(
        act(e, &d, json!({"action":"successor_accept"})).await,
        StatusCode::CONFLICT
    );

    // An unaccepted designation is skipped: the senior officer takes over.
    succeed(e, "heir-lead").await;
    assert_eq!(page(e, &a).await["viewer"]["role"], "leader");
    assert_eq!(
        history(e).await,
        [
            row(None, "created", false),
            row(Some("heir-a"), "succession", true)
        ]
    );

    // Accepting, demotion and declining.
    assert_eq!(act(e, &a, name("HeirB")).await, StatusCode::OK);
    assert_eq!(
        act(e, &b, json!({"action":"successor_accept"})).await,
        StatusCode::OK
    );
    assert_eq!(page(e, &b).await["viewer"]["successor_pending"], false);
    assert_eq!(
        page(e, &a).await["management"]["successor"]["accepted"],
        true
    );
    assert_eq!(
        act(
            e,
            &a,
            json!({"action":"officer","username":"HeirB","enabled":false})
        )
        .await,
        StatusCode::OK
    );
    assert!(page(e, &a).await["management"]["successor"].is_null());
    assert_eq!(
        act(
            e,
            &a,
            json!({"action":"officer","username":"HeirB","enabled":true})
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(act(e, &a, name("HeirB")).await, StatusCode::OK);
    assert_eq!(
        act(e, &b, json!({"action":"successor_decline"})).await,
        StatusCode::OK
    );
    assert!(page(e, &a).await["management"]["successor"].is_null());
    assert_eq!(act(e, &a, name("HeirB")).await, StatusCode::OK);
    assert_eq!(
        act(e, &b, json!({"action":"successor_accept"})).await,
        StatusCode::OK
    );

    // The accepted successor goes ahead of the more senior officer D, and the designation ends.
    succeed(e, "heir-a").await;
    let now = page(e, &b).await;
    assert_eq!(now["viewer"]["role"], "leader");
    assert!(now["management"]["successor"].is_null());
    assert_eq!(
        history(e).await.last(),
        Some(&row(Some("heir-b"), "succession", true))
    );

    // With no birth date on file D fails the age check even though they accepted, and the
    // minor is never chosen, so the guild is archived.
    assert_eq!(act(e, &b, name("HeirD")).await, StatusCode::OK);
    assert_eq!(
        act(e, &d, json!({"action":"successor_accept"})).await,
        StatusCode::OK
    );
    e.sql("UPDATE users SET date_of_birth=NULL WHERE id='heir-d'")
        .await;
    succeed(e, "heir-b").await;
    let (status, leader): (String, Option<String>) =
        sqlx::query_as("SELECT status,leader_id FROM guilds WHERE slug='heirs'")
            .fetch_one(&e.app.db)
            .await
            .unwrap();
    assert_eq!((status.as_str(), leader), ("ARCHIVED", None));
    assert!(history(e).await.iter().all(|(_, _, open)| !open));
}
