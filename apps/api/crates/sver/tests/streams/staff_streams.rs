//! Staff stream operations (live list, audited stop, categories) and spike protection
//! and shield mode (the prompt flag, followers-only chat for 10, 30 or 60 minutes, the link,
//! slow-mode and account-age floors, refused raids, who can still chat, ending early).
use super::Env;
use super::bans::staff;
use super::chat::{call, id, person};
use axum::http::StatusCode;
use serde_json::{Value, json};

async fn say(e: &Env, token: &str) -> StatusCode {
    call(
        e,
        "POST",
        "/api/channels/OpsOwner/chat",
        Some(token),
        json!({"id":id(),"body":"hello"}),
    )
    .await
    .0
}

pub async fn exercise(e: &Env) {
    let admin = staff(e, "so-staff", "OpsStaff").await;
    let owner = person(e, "so-owner", "OpsOwner", true).await;
    let newcomer = person(e, "so-new", "OpsNewcomer", true).await;
    let regular = person(e, "so-fan", "OpsRegular", true).await;
    let fresh = person(e, "so-fresh", "OpsFresh", true).await;
    let young = person(e, "so-young", "OpsYoung", true).await;
    // Shield mode's account-age floor is 7 days, so the regular is an older account.
    e.sql("UPDATE users SET created_at=now()-interval '30 days' WHERE id='so-fan'")
        .await;
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,alert_state,health) VALUES('so-b','so-owner','so-b',1,'LIVE','s','v','c',now(),now(),now(),'skipped','{\"video_codec\":\"H264\",\"b_frames\":true}')").await;

    // The live list: staff only, with counts and health.
    assert_eq!(
        call(e, "GET", "/api/admin/streams", Some(&owner), Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (status, list) = call(e, "GET", "/api/admin/streams", Some(&admin), Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    let item = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == "so-b")
        .unwrap()
        .clone();
    assert_eq!(item["channel"]["username"], "OpsOwner");
    assert_eq!(item["health"]["b_frames"], true);
    assert_eq!(item["counts"]["public"], 0);

    // Spike protection: the prompt appears for the owner while a provisional window is open.
    e.sql("INSERT INTO playback_leases(broadcast_id,viewer_key,expires_at,provisional_until) VALUES('so-b','b:spike',now()+interval '30 seconds',now()+interval '5 minutes')").await;
    let (_, view) = call(
        e,
        "GET",
        "/api/channels/OpsOwner/chat/moderation",
        Some(&owner),
        Value::Null,
    )
    .await;
    assert_eq!(
        (&view["spike"], &view["followers_only_until"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(
        call(
            e,
            "PUT",
            "/api/channels/OpsOwner/chat/protect",
            Some(&newcomer),
            json!({"on":true})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    // Shield mode runs for 10, 30 or 60 minutes only.
    assert_eq!(
        call(
            e,
            "PUT",
            "/api/channels/OpsOwner/chat/protect",
            Some(&owner),
            json!({"on":true,"minutes":15})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let (status, on) = call(
        e,
        "PUT",
        "/api/channels/OpsOwner/chat/protect",
        Some(&owner),
        json!({"on":true}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(on["followers_only_until"].is_string());
    let minutes: f64 = sqlx::query_scalar("SELECT extract(epoch FROM followers_only_until-now())::float8/60 FROM chat_settings WHERE channel_id='so-owner'")
        .fetch_one(&e.app.db)
        .await
        .unwrap();
    assert!(
        (9.0..=10.0).contains(&minutes),
        "always ends after 10 minutes: {minutes}"
    );
    // Only followers of at least 10 minutes (and the channel's roles) can chat meanwhile.
    e.sql("INSERT INTO follows(follower_id,following_id,created_at) VALUES('so-fan','so-owner',now()-interval '1 day'),('so-fresh','so-owner',now()),('so-young','so-owner',now()-interval '1 day')").await;
    assert_eq!(say(e, &newcomer).await, StatusCode::FORBIDDEN);
    assert_eq!(say(e, &fresh).await, StatusCode::FORBIDDEN);
    // A follower whose account is under 7 days old waits too.
    assert_eq!(say(e, &young).await, StatusCode::FORBIDDEN);
    // Links are blocked for everyone without a channel role, even with link blocking off.
    let link = call(
        e,
        "POST",
        "/api/channels/OpsOwner/chat",
        Some(&regular),
        json!({"id":id(),"body":"look at example.com"}),
    )
    .await
    .0;
    assert_ne!(link, StatusCode::OK);
    assert_eq!(say(e, &regular).await, StatusCode::OK);
    // Slow mode is at least 10 seconds for them; the owner is exempt.
    assert_ne!(say(e, &regular).await, StatusCode::OK);
    assert_eq!(say(e, &owner).await, StatusCode::OK);
    // Incoming raids are refused while the shield is up.
    let refusal: Option<String> =
        sqlx::query_scalar("SELECT viewer_send_refusal('so-new','so-owner',false)")
            .fetch_one(&e.app.db)
            .await
            .unwrap();
    assert_eq!(refusal.as_deref(), Some("shielded"));
    let (_, history) = call(e, "GET", "/api/channels/OpsOwner/chat", None, Value::Null).await;
    assert!(history["followers_only_until"].is_string());
    // Ending early opens chat again, and both changes are logged.
    call(
        e,
        "PUT",
        "/api/channels/OpsOwner/chat/protect",
        Some(&owner),
        json!({"on":false}),
    )
    .await;
    assert_eq!(say(e, &newcomer).await, StatusCode::OK);
    let refusal: Option<String> =
        sqlx::query_scalar("SELECT viewer_send_refusal('so-new','so-owner',false)")
            .fetch_one(&e.app.db)
            .await
            .unwrap();
    assert_ne!(refusal.as_deref(), Some("shielded"));
    // A longer shield: 60 minutes, then ended again (four log entries in all).
    let (status, _) = call(
        e,
        "PUT",
        "/api/channels/OpsOwner/chat/protect",
        Some(&owner),
        json!({"on":true,"minutes":60}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let minutes: f64 = sqlx::query_scalar("SELECT extract(epoch FROM followers_only_until-now())::float8/60 FROM chat_settings WHERE channel_id='so-owner'")
        .fetch_one(&e.app.db)
        .await
        .unwrap();
    assert!((59.0..=60.0).contains(&minutes), "{minutes}");
    call(
        e,
        "PUT",
        "/api/channels/OpsOwner/chat/protect",
        Some(&owner),
        json!({"on":false}),
    )
    .await;
    let logged: i64 = sqlx::query_scalar("SELECT count(*) FROM channel_moderation_log WHERE channel_id='so-owner' AND action LIKE 'followers_only_%'")
        .fetch_one(&e.app.db)
        .await
        .unwrap();
    assert_eq!(logged, 4);

    // Mature label: a report reason, a catalog rating that Studio uses, and the audited staff lock.
    let (status, report) = call(
        e,
        "POST",
        "/api/reports",
        Some(&regular),
        json!({"target_type":"live_stream","target_id":"so-b","reason":"mature_label"}),
    )
    .await;
    assert!(status.is_success(), "{report}");
    e.sql("INSERT INTO game_catalog(source_id,category_id,name,mature) VALUES('Q990001','fortnite','Fortnite',true)").await;
    let (_, choices) = call(e, "GET", "/api/categories?q=fortnite", None, Value::Null).await;
    assert_eq!(choices["categories"][0]["mature"], true, "{choices}");
    // A clip cut before the label goes on, and one cut after from an unlabeled copy, both inherit it.
    let clip = "INSERT INTO videos(id,owner_id,clipper_id,broadcast_id,kind,status,approval,visibility,mature,title,category,genre,started_at,duration_ms) VALUES($1,'so-owner','so-owner','so-b','CLIP','READY','APPROVED','PUBLIC',false,'Clip','Minecraft','sandbox',now(),8000)";
    sqlx::query(clip)
        .bind("so-clip-before")
        .execute(&e.app.db)
        .await
        .unwrap();
    assert_eq!(
        call(
            e,
            "POST",
            "/api/admin/streams/so-b/mature",
            Some(&owner),
            json!({"reason":"no"})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (status, _) = call(
        e,
        "POST",
        "/api/admin/streams/so-b/mature",
        Some(&admin),
        json!({"reason":"Horror game, unlabeled"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = call(e, "GET", "/api/admin/streams", Some(&admin), Value::Null).await;
    assert_eq!(
        (
            &list["items"][0]["mature"],
            &list["items"][0]["mature_locked"]
        ),
        (&json!(true), &json!(true))
    );
    let (_, mine) = call(e, "GET", "/api/me/stream", Some(&owner), Value::Null).await;
    assert_eq!(
        (
            &mine["settings"]["mature"],
            &mine["settings"]["mature_locked"]
        ),
        (&json!(true), &json!(true))
    );
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM moderation_actions WHERE action='lock_mature' AND target_id='so-b'",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    sqlx::query(clip)
        .bind("so-clip-after")
        .execute(&e.app.db)
        .await
        .unwrap();
    let unlabeled: i64 =
        sqlx::query_scalar("SELECT count(*) FROM videos WHERE broadcast_id='so-b' AND NOT mature")
            .fetch_one(&e.app.db)
            .await
            .unwrap();
    assert_eq!(unlabeled, 0);

    // Paid promotion: staff label a broadcast after a report; its clips and Beacons, earlier and
    // later, carry it (migration 0233).
    sqlx::query(clip)
        .bind("so-clip-pp-before")
        .execute(&e.app.db)
        .await
        .unwrap();
    e.sql("INSERT INTO beacons(id,owner_id,clip_id,broadcast_id,source,status,title,seed,request_key) VALUES('so-beacon','so-owner','so-clip-pp-before','so-b','CLIP','PUBLISHED','B',1,'so-beacon')").await;
    let label = |token: &str, id: &str, reason: &str| {
        let (token, path, body) = (
            token.to_string(),
            format!("/api/admin/streams/{id}/paid-promotion"),
            json!({ "reason": reason }),
        );
        async move { call(e, "POST", &path, Some(&token), body).await.0 }
    };
    assert_eq!(label(&owner, "so-b", "no").await, StatusCode::NOT_FOUND);
    assert_eq!(label(&admin, "so-b", " ").await, StatusCode::BAD_REQUEST);
    assert_eq!(
        label(&admin, "so-missing", "Sponsor read").await,
        StatusCode::NOT_FOUND
    );
    // A clip being saved at that same moment gets the label too.
    let mut clipping = e.app.db.begin().await.unwrap();
    sqlx::query("SELECT id FROM videos WHERE id='so-clip-pp-before' FOR UPDATE")
        .execute(&mut *clipping)
        .await
        .unwrap();
    sqlx::query(clip)
        .bind("so-clip-pp-during")
        .execute(&mut *clipping)
        .await
        .unwrap();
    let (labeled, ()) = tokio::join!(
        label(&admin, "so-b", "Undisclosed sponsor read"),
        super::commit_once_waited_on(e, clipping)
    );
    assert_eq!(labeled, StatusCode::OK);
    let (_, list) = call(e, "GET", "/api/admin/streams", Some(&admin), Value::Null).await;
    assert_eq!(list["items"][0]["paid_promotion"], true, "{list}");
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM moderation_actions WHERE action='label_paid_promotion' AND target_id='so-b'")
        .fetch_one(&e.app.db)
        .await
        .unwrap();
    assert_eq!(audited, 1);
    sqlx::query(clip)
        .bind("so-clip-pp-after")
        .execute(&e.app.db)
        .await
        .unwrap();
    e.sql("INSERT INTO beacons(id,owner_id,clip_id,broadcast_id,source,status,title,seed,request_key) VALUES('so-beacon-after','so-owner','so-clip-pp-after','so-b','CLIP','PUBLISHED','B',1,'so-beacon-after')").await;
    let unlabeled: (i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM videos WHERE broadcast_id='so-b' AND NOT paid_promotion),(SELECT count(*) FROM beacons WHERE broadcast_id='so-b' AND NOT paid_promotion)")
        .fetch_one(&e.app.db)
        .await
        .unwrap();
    assert_eq!(unlabeled, (0, 0));
    let (status, page) = call(
        e,
        "GET",
        "/api/videos/so-clip-pp-before?age_ack=true",
        Some(&owner),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["video"]["paid_promotion"], true);

    // Stop: a reason is required; the broadcast ends as revoked and the action is audited.
    assert_eq!(
        call(
            e,
            "POST",
            "/api/admin/streams/so-b/stop",
            Some(&admin),
            json!({"reason":" "})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            e,
            "POST",
            "/api/admin/streams/so-b/stop",
            Some(&owner),
            json!({"reason":"no"})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (status, _) = call(
        e,
        "POST",
        "/api/admin/streams/so-b/stop",
        Some(&admin),
        json!({"reason":"Operational stop for testing"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (state, reason): (String, Option<String>) =
        sqlx::query_as("SELECT state,end_reason FROM broadcasts WHERE id='so-b'")
            .fetch_one(&e.app.db)
            .await
            .unwrap();
    assert_eq!(
        (state.as_str(), reason.as_deref()),
        ("ENDED", Some("revoked"))
    );
    // Reports often come after the stream. From the queue, staff label the whole broadcast a
    // reported stream, recording, clip or Beacon came from, which closes the reports on it.
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,ended_at) VALUES('so-old','so-owner','so-old',2,'ENDED','s','v','c-old',now()-interval '2 hours',now()-interval '2 hours',now()-interval '2 hours',now()-interval '1 hour')").await;
    e.sql("INSERT INTO videos(id,owner_id,clipper_id,broadcast_id,kind,status,approval,visibility,title,started_at,duration_ms) SELECT id,'so-owner','so-owner',broadcast,'CLIP','READY','APPROVED','PUBLIC','Sponsored bit',now(),8000 FROM (VALUES('so-old-clip','so-old'),('so-upload',NULL)) v(id,broadcast)").await;
    e.sql("INSERT INTO beacons(id,owner_id,clip_id,broadcast_id,source,status,title,seed,request_key) VALUES('0e000000-0000-4000-8000-000000000001','so-owner','so-old-clip','so-old','CLIP','PUBLISHED','B',1,'0e000000-0000-4000-8000-000000000001')").await;
    e.sql("INSERT INTO videos(id,owner_id,broadcast_id,kind,status,visibility,title,started_at,duration_ms) SELECT id,'so-owner','so-old',kind,'READY','PUBLIC','Old day',now(),8000 FROM (VALUES('so-old-vod','VOD'),('so-old-highlight','HIGHLIGHT')) v(id,kind)").await;
    let answer = |kind: &str, id: &str, token: &str| {
        let (path, token) = (
            format!("/api/admin/reports/{kind}/{id}/actions"),
            token.to_string(),
        );
        async move {
            call(
                e,
                "POST",
                &path,
                Some(&token),
                json!({"action":"label_paid_promotion","note":"Undisclosed sponsor"}),
            )
            .await
        }
    };
    let unlabeled = "SELECT (SELECT count(*) FROM broadcasts WHERE id='so-old' AND NOT paid_promotion)+(SELECT count(*) FROM videos WHERE broadcast_id='so-old' AND NOT paid_promotion)+(SELECT count(*) FROM beacons WHERE broadcast_id='so-old' AND NOT paid_promotion)";
    for (kind, id) in [
        ("live_stream", "so-old"),
        ("vod", "so-old-vod"),
        ("highlight", "so-old-highlight"),
        ("clip", "so-old-clip"),
        ("beacon", "0e000000-0000-4000-8000-000000000001"),
    ] {
        for table in ["broadcasts", "videos", "beacons"] {
            // A fixed list of table names; nothing else is interpolated.
            e.sql(sqlx::AssertSqlSafe(format!(
                "UPDATE {table} SET paid_promotion=false"
            )))
            .await;
        }
        // Reported while it was on; staff get to it after it ended.
        e.sql("UPDATE broadcasts SET state='LIVE',ended_at=NULL WHERE id='so-old'")
            .await;
        let (status, filed) = call(
            e,
            "POST",
            "/api/reports",
            Some(&regular),
            json!({"target_type":kind,"target_id":id,"reason":"other","note":"Sponsored"}),
        )
        .await;
        assert!(status.is_success(), "{kind}: {filed}");
        e.sql("UPDATE broadcasts SET state='ENDED',ended_at=now() WHERE id='so-old'")
            .await;
        assert_eq!(answer(kind, id, &owner).await.0, StatusCode::NOT_FOUND);
        let (status, done) = answer(kind, id, &admin).await;
        assert_eq!(status, StatusCode::OK, "{kind}: {done}");
        assert_eq!(done["closed_reports"], 1, "{kind}: {done}");
        let missed: i64 = sqlx::query_scalar(unlabeled)
            .fetch_one(&e.app.db)
            .await
            .unwrap();
        assert_eq!(missed, 0, "{kind}");
    }
    // A likely copy of removed media is handled as that first, so its report stays open.
    e.sql("INSERT INTO reports(id,target_type,target_id,target_user_id,target_username,reason,snapshot) VALUES('so-copy','clip','so-old-clip','so-owner','StreamStaffOwner','removal_match','{}')").await;
    let (status, refused) = answer("clip", "so-old-clip", &admin).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    let open: bool = sqlx::query_scalar("SELECT status='OPEN' FROM reports WHERE id='so-copy'")
        .fetch_one(&e.app.db)
        .await
        .unwrap();
    assert!(open);
    e.sql("DELETE FROM reports WHERE id='so-copy'").await;
    // An uploaded clip has no broadcast, and a channel isn't something this label goes on.
    for (kind, id) in [("clip", "so-upload"), ("profile", "so-owner")] {
        let (status, refused) = answer(kind, id, &admin).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{kind}: {refused}");
    }
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM moderation_actions WHERE action='stop_stream' AND target_id='so-b' AND actor_id='so-staff'")
        .fetch_one(&e.app.db)
        .await
        .unwrap();
    assert_eq!(audited, 1);
    assert_eq!(
        call(
            e,
            "POST",
            "/api/admin/streams/so-b/stop",
            Some(&admin),
            json!({"reason":"again"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    // Reports often come after the stream: an ended broadcast can still be labeled.
    assert_eq!(
        label(&admin, "so-b", "Reported after it ended").await,
        StatusCode::OK
    );

    // Categories: add (genre fixed), duplicates and bad genres refused, rename, hide.
    let (status, cats) = call(
        e,
        "POST",
        "/api/admin/categories",
        Some(&admin),
        json!({"name":"Music Workshop","genre":"music","note":"Catalog test"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        cats["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["id"] == "music-workshop" && c["genre"] == "music" && c["active"] == true)
    );
    for body in [
        json!({"name":"Music  Workshop!","genre":"music","note":"Catalog test"}),
        json!({"name":"Cooking","genre":"Food Stuff","note":"Catalog test"}),
    ] {
        let status = call(e, "POST", "/api/admin/categories", Some(&admin), body)
            .await
            .0;
        assert!(
            matches!(status, StatusCode::CONFLICT | StatusCode::BAD_REQUEST),
            "{status}"
        );
    }
    assert_eq!(
        call(
            e,
            "PATCH",
            "/api/admin/categories/music-workshop",
            Some(&admin),
            json!({"name":"Minecraft","note":"Catalog test"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let (status, cats) = call(
        e,
        "PATCH",
        "/api/admin/categories/music-workshop",
        Some(&admin),
        json!({"name":"Music session","active":false,"note":"Catalog test"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        cats["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["id"] == "music-workshop"
                && c["name"] == "Music session"
                && c["active"] == false)
    );

    e.sql("INSERT INTO game_catalog(source_id,name,genres) VALUES('Q900000001','Synthetic Unmapped',ARRAY['action-adventure game']),('Q900000002','Synthetic Dismissed','{}')").await;
    assert_eq!(
        call(
            e,
            "GET",
            "/api/admin/game-catalog",
            Some(&owner),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (_, queue) = call(
        e,
        "GET",
        "/api/admin/game-catalog",
        Some(&admin),
        Value::Null,
    )
    .await;
    assert_eq!(queue["status"]["pending"], 2);
    assert_eq!(
        call(
            e,
            "POST",
            "/api/admin/game-catalog/Q900000001",
            Some(&owner),
            json!({"genre":"mmos_rpgs","note":"No access"})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            e,
            "POST",
            "/api/admin/game-catalog/Q900000001",
            Some(&admin),
            json!({"genre":"invented","note":"Invalid genre"})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(call(e,"POST","/api/admin/game-catalog/Q900000001",Some(&admin),json!({"genre":"mmos_rpgs","name":"Synthetic Unmapped (2026)","note":"Published genre reviewed"})).await.0,StatusCode::OK);
    assert_eq!(
        call(
            e,
            "POST",
            "/api/admin/game-catalog/Q900000002",
            Some(&admin),
            json!({"genre":null,"note":"Not appropriate for this catalog"})
        )
        .await
        .0,
        StatusCode::OK
    );
    let row: (String, String) =
        sqlx::query_as("SELECT name,genre FROM stream_categories WHERE id='wikidata-q900000001'")
            .fetch_one(&e.app.db)
            .await
            .unwrap();
    assert_eq!(
        row,
        ("Synthetic Unmapped (2026)".into(), "mmos_rpgs".into())
    );
    let (_, queue) = call(
        e,
        "GET",
        "/api/admin/game-catalog",
        Some(&admin),
        Value::Null,
    )
    .await;
    assert_eq!(queue["status"]["pending"], 0);
    e.sql("DELETE FROM game_catalog WHERE source_id IN ('Q900000001','Q900000002')")
        .await;
    e.sql("DELETE FROM stream_categories WHERE id='wikidata-q900000001'")
        .await;
    e.sql("DELETE FROM stream_categories WHERE id='music-workshop'")
        .await;
    e.clear_audit("WHERE actor_id='so-staff'").await;
    for statement in [
        "DELETE FROM staff_roles WHERE user_id='so-staff'",
        "DELETE FROM users WHERE id LIKE 'so-%'",
    ] {
        e.sql(statement).await;
    }
}
