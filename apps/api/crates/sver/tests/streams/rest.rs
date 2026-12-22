//! The rest of Module 6 against a synthetic Stripe: creator tiers (every requirement, never down,
//! held by an open integrity case, the split they set, the chat badge), Early Pay (75% cap, once a
//! day, standard and instant with its 1% fee), payday, pooled money in a merged co-stream
//! (tributes, a Valor month, a card first month and its refund), and Shine (charity streams, the
//! label, submission after the stream, staff verify and revoke with audit).
use super::Env;
use super::bans::staff;
use super::chat::{call, id, person};
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use chrono::{TimeZone, Utc};
use serde_json::{Value, json};
use std::net::SocketAddr;
use tower::ServiceExt;

async fn event(e: &Env, event: Value) -> StatusCode {
    let body = event.to_string();
    let signature = sver::stripe::sign(
        "whsec_synthetic",
        body.as_bytes(),
        chrono::Utc::now().timestamp(),
    );
    let request = Request::builder()
        .method("POST")
        .uri("/api/stripe/webhook")
        .header("content-type", "application/json")
        .header("stripe-signature", signature)
        .extension(ConnectInfo("127.0.0.1:1".parse::<SocketAddr>().unwrap()))
        .body(Body::from(body))
        .unwrap();
    sver::router(e.app.clone())
        .oneshot(request)
        .await
        .unwrap()
        .status()
}
/// A paid subscription invoice (API version 2025-03-31.basil shape).
fn invoice(id: &str, channel: &str, pool: Option<&str>, cents: i64) -> Value {
    let end = Utc::now().timestamp() + 30 * 86_400;
    let mut meta = json!({"sver_channel": channel, "sver_user": "rt-fan", "sver_tier": "2"});
    if let Some(pool) = pool {
        meta["sver_pool"] = json!(pool);
    }
    json!({"id": format!("evt_{id}"), "type": "invoice.paid", "data": {"object": {
        "id": id, "amount_paid": cents, "billing_reason": "subscription_create",
        "lines": {"data": [{"period": {"end": end}}]},
        "parent": {"subscription_details": {"subscription": format!("sub_{id}"), "metadata": meta}}}}})
}
async fn earnings(e: &Env, user: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT coalesce(sum(amount),0)::bigint FROM ledger_entries WHERE account=$1",
    )
    .bind(format!("usd:earnings:{user}"))
    .fetch_one(&e.app.db)
    .await
    .unwrap()
}
/// A creator who can earn: verified, authenticator 2FA, Stripe onboarding done.
async fn creator(e: &Env, id: &str, name: &str) -> String {
    let token = person(e, id, name, true).await;
    sqlx::query("UPDATE users SET mfa_enabled=true,mfa_secret='synthetic' WHERE id=$1")
        .bind(id)
        .execute(&e.app.db)
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET mfa_verified=true WHERE user_id=$1")
        .bind(id)
        .execute(&e.app.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO payout_accounts(user_id,stripe_account,details_submitted,payouts_enabled) VALUES($1,$2,true,true)")
        .bind(id).bind(format!("acct_{id}")).execute(&e.app.db).await.unwrap();
    token
}
/// `amount` tenths of a cent earned (or, negative, paid out) by `user`, `ago`.
async fn fund(e: &Env, user: &str, kind: &str, ago: &str, amount: i64, detail: Value) {
    let id = id();
    let mut tx = e.app.db.begin().await.unwrap();
    sqlx::query("INSERT INTO ledger_transactions(id,kind,reference,detail,created_at) VALUES($1,$2,$1,$3,now()-$4::text::interval)")
        .bind(&id).bind(kind).bind(detail).bind(ago).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO ledger_entries(transaction_id,account,unit,amount) VALUES($1,'usd:earnings:'||$2,'usd',$3),($1,'usd:platform','usd',-$3)")
        .bind(&id).bind(user).bind(amount).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}
async fn check(e: &Env) -> i16 {
    let mut db = e.app.db.acquire().await.unwrap();
    sver::tiers::check(&mut db, "rt-owner").await.unwrap()
}
fn last_call(e: &Env) -> (String, String) {
    e.fake.lock().unwrap().stripe.last().unwrap().clone()
}
async fn mail_jobs_for(e: &Env, user: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM mail_jobs WHERE user_id=$1")
        .bind(user)
        .fetch_one(&e.app.db)
        .await
        .unwrap()
}

pub async fn exercise(e: &Env) {
    let owner = creator(e, "rt-owner", "RtOwner").await;
    let mate = creator(e, "rt-mate", "RtMate").await;
    let fan = person(e, "rt-fan", "RtFan", true).await;

    // ---- Creator tiers ----
    // Ten 2-hour streams on ten days, 6 trusted viewers on average, 149 followers.
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,alert_state,ended_at,end_reason)
        SELECT 'rt-b'||g,'rt-owner','rt-b'||g,1,'ENDED','s','v','c',now()-make_interval(days=>g),now(),now(),'skipped',now()-make_interval(days=>g)+interval '2 hours','test' FROM generate_series(1,10) g").await;
    e.sql("INSERT INTO integrity_snapshots(broadcast_id,taken_at,raw,counted,trusted,excluded,pending) SELECT 'rt-b'||g,now()-make_interval(days=>g),6,6,6,0,0 FROM generate_series(1,10) g").await;
    e.sql("INSERT INTO users(id,email,username,email_verified,date_of_birth) SELECT 'rt-f'||g,'rt-f'||g||'@example.test','RtFollower'||g,true,'1990-01-01' FROM generate_series(1,150) g").await;
    e.sql("INSERT INTO follows(follower_id,following_id) SELECT 'rt-f'||g,'rt-owner' FROM generate_series(1,149) g").await;
    assert_eq!(check(e).await, 0, "149 followers is one short");
    e.sql("INSERT INTO follows(follower_id,following_id) VALUES('rt-f150','rt-owner')")
        .await;
    // Staff can pause promotion on an integrity case, and lift the pause after deciding it. The
    // open case left afterwards holds nothing back: anyone can send bots at a channel.
    let decider = staff(e, "rt-decider", "RtDecider").await;
    let pause = |on: bool| {
        call(
            e,
            "POST",
            "/api/admin/integrity/rt-case/hold",
            Some(&decider),
            json!({"pause_tier": on, "note": "Reviewing paid traffic"}),
        )
    };
    e.sql("INSERT INTO integrity_cases(id,broadcast_id,owner_id,evidence,hold_payouts) VALUES('rt-case','rt-b1','rt-owner','{}',true)").await;
    // Another staff member's payout hold stays: only what was asked for changes.
    let (status, paused) = pause(true).await;
    assert_eq!(status, StatusCode::OK, "{paused}");
    assert_eq!(paused["payouts_held"], true, "the payout hold stays");
    e.sql("UPDATE integrity_cases SET hold_payouts=false WHERE id='rt-case'")
        .await;
    assert_eq!(check(e).await, 0, "paused by staff");
    e.sql("UPDATE integrity_cases SET status='ACTIONED',decided_at=now() WHERE id='rt-case'")
        .await;
    assert_eq!(check(e).await, 0, "still paused once actioned");
    assert_eq!(pause(false).await.0, StatusCode::OK);
    e.sql("UPDATE integrity_cases SET status='OPEN',decided_at=NULL WHERE id='rt-case'")
        .await;
    assert_eq!(check(e).await, 1, "an open case alone never counts");
    e.sql("UPDATE integrity_cases SET status='DISMISSED',decided_at=now() WHERE id='rt-case'")
        .await;
    e.sql("DELETE FROM staff_roles WHERE user_id='rt-decider'")
        .await;
    let (_, tier) = call(e, "GET", "/api/me/tier", Some(&owner), Value::Null).await;
    assert_eq!(tier["name"], "Trailblazer");
    assert_eq!(tier["split"], 70);
    assert_eq!(tier["next"]["name"], "Pioneer");
    e.sql("DELETE FROM follows WHERE following_id='rt-owner'")
        .await;
    assert_eq!(check(e).await, 1, "tiers never go down");
    let (status, said) = call(
        e,
        "POST",
        "/api/channels/rtowner/chat",
        Some(&owner),
        json!({"id": id(), "body": "Trailblazer here"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(said["message"]["creator_tier"], 1);
    // The tier sets the subscription split: 70% of $9.99.
    assert_eq!(
        event(e, invoice("in_rt_1", "rt-owner", None, 999)).await,
        StatusCode::OK
    );
    assert_eq!(earnings(e, "rt-owner").await, 6_993);

    // ---- Early Pay and payday ----
    let summary = || async {
        call(
            e,
            "GET",
            "/api/me/payouts/summary",
            Some(&owner),
            Value::Null,
        )
        .await
        .1
    };
    // A card payment settles for 5 days first: it shows in the balance, but nothing pays it yet.
    let s = summary().await;
    assert_eq!(s["available_cents"], 699);
    assert_eq!(s["settling_cents"], 699);
    assert_eq!(s["early"]["limit_cents"], 0);
    let (status, refused) = call(
        e,
        "POST",
        "/api/me/payouts/early",
        Some(&owner),
        json!({"method": "standard"}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    let before = Utc.with_ymd_and_hms(2026, 1, 2, 17, 0, 0).unwrap();
    sver::payouts::payday(&e.app, before).await.unwrap();
    assert_eq!(earnings(e, "rt-owner").await, 6_993, "payday leaves it");
    // Moved to just past 5 days old, so the answer is the same wherever the last payday falls.
    e.sql("UPDATE ledger_transactions SET created_at=created_at-interval '5 days 1 minute' WHERE reference='invoice:in_rt_1'")
        .await;
    let s = summary().await;
    assert_eq!(s["available_cents"], 699);
    assert_eq!(s["settling_cents"], 0);
    assert_eq!(s["early"]["limit_cents"], 524, "75% of what was earned");
    let (status, paid) = call(
        e,
        "POST",
        "/api/me/payouts/early",
        Some(&owner),
        json!({"method": "standard"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{paid}");
    let (path, form) = last_call(e);
    assert_eq!(path, "/v1/transfers");
    assert!(
        form.contains("amount=524") && form.contains("destination=acct_rt-owner"),
        "{form}"
    );
    assert_eq!(
        call(
            e,
            "POST",
            "/api/me/payouts/early",
            Some(&owner),
            json!({"method": "standard"})
        )
        .await
        .0,
        StatusCode::CONFLICT,
        "once a day"
    );
    // Move the earnings and the Early Pay back a day together, so the answer is the same whether
    // or not a payday (every 14 days from October 9, 2026) falls inside that day.
    e.sql("UPDATE payout_runs SET created_at=now()-interval '1 day' WHERE user_id='rt-owner'")
        .await;
    e.sql("UPDATE ledger_transactions SET created_at=created_at-interval '1 day' WHERE id IN (SELECT transaction_id FROM ledger_entries WHERE account='usd:earnings:rt-owner')")
        .await;
    assert_eq!(
        event(e, invoice("in_rt_2", "rt-owner", None, 999)).await,
        StatusCode::OK
    );
    e.sql("UPDATE ledger_transactions SET created_at=created_at-interval '5 days 1 minute' WHERE reference='invoice:in_rt_2'")
        .await;
    // 75% of what was earned, less the 524 already taken early (524 either side of a payday); instant costs 1%.
    let (status, paid) = call(
        e,
        "POST",
        "/api/me/payouts/early",
        Some(&owner),
        json!({"method": "instant"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{paid}");
    let (path, form) = last_call(e);
    assert_eq!(path, "/v1/payouts");
    assert!(
        form.contains("method=instant")
            && form.contains("amount=518")
            && form.contains("|account=acct_rt-owner"),
        "{form}"
    );
    assert_eq!(paid["history"][0]["kind"], "early_instant");
    assert_eq!(paid["history"][0]["fee_cents"], 6);
    assert_eq!(earnings(e, "rt-owner").await, 13_986 - 5_240 - 5_240);
    // Payday pays the whole available balance, once per period.
    let period = Utc.with_ymd_and_hms(2026, 10, 9, 16, 0, 0).unwrap();
    sver::payouts::payday(&e.app, period).await.unwrap();
    sver::payouts::payday(&e.app, period).await.unwrap();
    let (_, s) = call(
        e,
        "GET",
        "/api/me/payouts/summary",
        Some(&owner),
        Value::Null,
    )
    .await;
    assert_eq!(s["history"][0]["kind"], "payday");
    assert_eq!(s["history"][0]["amount_cents"], 350);
    assert_eq!(s["history"].as_array().unwrap().len(), 3);
    assert_eq!(s["available_cents"], 0);

    // ---- A transfer whose answer is lost is never paid twice ----
    // $10.00 earned; Early Pay standard is 75% = $7.50.
    let transfers_for = |run: &str| {
        e.fake
            .lock()
            .unwrap()
            .transfers
            .iter()
            .filter(|t| t["metadata"]["sver_payout"].as_str() == Some(run))
            .count()
    };
    // rt-lost: Stripe makes the transfer but its answer is lost. rt-down: Stripe is down and makes none.
    for (who, name, made) in [("rt-lost", "RtLost", true), ("rt-down", "RtDown", false)] {
        let token = creator(e, who, name).await;
        sqlx::query("INSERT INTO ledger_transactions(id,kind,reference) VALUES('fund-'||$1,'test','fund-'||$1)")
            .bind(who)
            .execute(&e.app.db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO ledger_entries(transaction_id,account,unit,amount) VALUES('fund-'||$1,'usd:earnings:'||$1,'usd',10000),('fund-'||$1,'usd:stripe','usd',-10000)")
            .bind(who)
            .execute(&e.app.db)
            .await
            .unwrap();
        {
            let mut fake = e.fake.lock().unwrap();
            if made {
                fake.lost_transfers = 1;
            } else {
                fake.down_transfers = 1;
            }
        }
        let (status, paid) = call(
            e,
            "POST",
            "/api/me/payouts/early",
            Some(&token),
            json!({"method": "standard"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{paid}");
        let run = paid["history"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(
            paid["history"][0]["status"], "pending",
            "unknown result stays pending"
        );
        assert_eq!(earnings(e, who).await, 10_000, "nothing posted yet");
        assert_eq!(transfers_for(&run), usize::from(made));
        // The pending run still counts: no second Early Pay today, and payday leaves it alone.
        assert_eq!(
            call(
                e,
                "POST",
                "/api/me/payouts/early",
                Some(&token),
                json!({"method": "standard"})
            )
            .await
            .0,
            StatusCode::CONFLICT
        );
        // Five minutes on, the jobs loop finishes it: the made transfer is found, the missing one sent.
        sqlx::query("UPDATE payout_runs SET created_at=now()-interval '10 minutes' WHERE id=$1")
            .bind(&run)
            .execute(&e.app.db)
            .await
            .unwrap();
        sver::payouts::resume(&e.app).await.unwrap();
        sver::payouts::resume(&e.app).await.unwrap();
        let status: String = sqlx::query_scalar("SELECT status FROM payout_runs WHERE id=$1")
            .bind(&run)
            .fetch_one(&e.app.db)
            .await
            .unwrap();
        assert_eq!(status, "paid");
        assert_eq!(transfers_for(&run), 1, "exactly one transfer for the run");
        assert_eq!(earnings(e, who).await, 10_000 - 7_500, "posted once");
    }

    // ---- A merged co-stream pools money among its live members ----
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,alert_state)
        VALUES('rt-l1','rt-owner','rt-l1',1,'LIVE','s','v','c',now()-interval '5 minutes',now(),now(),'skipped'),('rt-l2','rt-mate','rt-l2',1,'LIVE','s','v','c',now()-interval '5 minutes',now(),now(),'skipped')").await;
    e.sql("INSERT INTO squads(id,host_id,mode) VALUES('sq-rt','rt-owner','MERGED')")
        .await;
    e.sql("INSERT INTO squad_members(squad_id,user_id,broadcast_id,joined_at) VALUES('sq-rt','rt-owner','rt-l1',now()-interval '2 minutes'),('sq-rt','rt-mate','rt-l2',now()-interval '1 minute')").await;
    let mut tx = e.app.db.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO ledger_transactions(id,kind,reference) VALUES('fund-rt','test','fund-rt')",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO ledger_entries(transaction_id,account,unit,amount) VALUES('fund-rt','valor:rt-fan','valor',2000),('fund-rt','valor:issued','valor',-2000)").execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let (owner_before, mate_before) = (earnings(e, "rt-owner").await, earnings(e, "rt-mate").await);
    let (status, sent) = call(
        e,
        "POST",
        "/api/squads/sq-rt/chat",
        Some(&fan),
        json!({"id": id(), "body": "For the squad!", "tribute": 100}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(earnings(e, "rt-owner").await - owner_before, 400);
    assert_eq!(earnings(e, "rt-mate").await - mate_before, 400);
    let (status, subbed) = call(
        e,
        "POST",
        "/api/channels/rtmate/subscription",
        Some(&fan),
        json!({"tier": 1, "pay": "valor", "id": id(), "squad": "sq-rt"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{subbed}");
    assert_eq!(earnings(e, "rt-owner").await - owner_before, 400 + 1_996);
    assert_eq!(earnings(e, "rt-mate").await - mate_before, 400 + 1_996);
    assert_eq!(
        call(
            e,
            "POST",
            "/api/channels/rtowner/subscription",
            Some(&mate),
            json!({"tier": 1, "pay": "valor", "id": id(), "squad": "sq-rt"})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST,
        "members can't pay their own squad"
    );
    // Valor bought days ago pays out at once; Valor its spender bought just now settles first.
    let spent = summary().await;
    assert_eq!(spent["settling_cents"], 0, "{spent}");
    e.sql("INSERT INTO ledger_transactions(id,kind,reference,detail,created_at) VALUES('rt-bought','valor_purchase','rt-bought','{\"user\":\"rt-fan\"}',now()-interval '1 hour')").await;
    let spent = summary().await;
    assert_eq!(
        spent["settling_cents"], 240,
        "40¢ and $1.996, rounded up: {spent}"
    );
    e.sql("UPDATE ledger_transactions SET created_at=now()-interval '6 days' WHERE id='rt-bought'")
        .await;
    // A card first month: half each, at each member's own split (70% and 65%); a refund reverses
    // exactly that.
    let (owner_now, mate_now) = (earnings(e, "rt-owner").await, earnings(e, "rt-mate").await);
    let pooled = invoice("in_rt_pool", "rt-mate", Some("rt-owner,rt-mate"), 999);
    assert_eq!(event(e, pooled).await, StatusCode::OK);
    assert_eq!(earnings(e, "rt-owner").await - owner_now, 3_496);
    assert_eq!(earnings(e, "rt-mate").await - mate_now, 3_246);
    let refund = json!({"id": "evt_rt_refund", "type": "charge.refunded", "data": {"object": {
        "payment_intent": "pi_in_rt_pool", "amount": 999, "amount_refunded": 999}}});
    assert_eq!(event(e, refund).await, StatusCode::OK);
    assert_eq!(earnings(e, "rt-owner").await, owner_now);
    assert_eq!(earnings(e, "rt-mate").await, mate_now);

    // ---- Shine ----
    let (status, bad) = call(
        e,
        "PUT",
        "/api/me/shine",
        Some(&owner),
        json!({"charity_name": "Red Cross", "charity_url": "http://redcross.example"}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(bad["field"], "charity_url");
    let (status, set) = call(
        e,
        "PUT",
        "/api/me/shine",
        Some(&owner),
        json!({"charity_name": "Red Cross", "charity_url": "https://redcross.example/give"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    // A new link waits for staff: until it's approved, viewers see no banner, label or button.
    assert_eq!(set["link"]["status"], "pending", "{set}");
    assert_eq!(set["streams"], json!([]));
    {
        let mut db = e.app.db.acquire().await.unwrap();
        let channel = sver::shine::channel(&mut db, "rt-owner").await.unwrap();
        assert!(channel["live"].is_null(), "{channel}");
    }
    let admin = staff(e, "rt-staff", "RtStaff").await;
    let link = |action: &str, note: &str| {
        let body = json!({"url": "https://redcross.example/give", "action": action, "note": note});
        let token = admin.clone();
        async move {
            call(e, "POST", "/api/admin/shine/links", Some(&token), body)
                .await
                .0
        }
    };
    assert_eq!(
        link("reject", "").await,
        StatusCode::BAD_REQUEST,
        "a reason is required"
    );
    assert_eq!(link("approve", "").await, StatusCode::OK);
    let (_, set) = call(e, "GET", "/api/me/shine", Some(&owner), Value::Null).await;
    assert_eq!(set["link"]["status"], "approved");
    assert_eq!(
        set["streams"][0]["live"], true,
        "approval makes the live stream a charity stream at once"
    );
    let charity = set["streams"][0]["id"].as_str().unwrap().to_string();
    {
        let mut db = e.app.db.acquire().await.unwrap();
        let live = sver::discovery::live_streams(&mut db).await.unwrap();
        let card = live.iter().find(|s| s.broadcast_id == "rt-l1").unwrap();
        assert_eq!(card.charity.as_deref(), Some("Red Cross"));
        let channel = sver::shine::channel(&mut db, "rt-owner").await.unwrap();
        assert_eq!(channel["live"]["url"], "https://redcross.example/give");
    }
    let submit_path = format!("/api/me/shine/{charity}/submit");
    let raised = json!({"raised_cents": 12_345, "proof_url": "https://redcross.example/receipt/1"});
    assert_eq!(
        call(e, "POST", &submit_path, Some(&owner), raised.clone())
            .await
            .0,
        StatusCode::CONFLICT,
        "after the stream ends"
    );
    e.sql("UPDATE broadcasts SET state='ENDED',ended_at=now(),end_reason='test',reconnect_deadline=NULL WHERE id IN ('rt-l1','rt-l2')").await;
    let (status, submitted) = call(e, "POST", &submit_path, Some(&owner), raised).await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    assert_eq!(submitted["streams"][0]["status"], "submitted");
    let (_, queue) = call(e, "GET", "/api/admin/shine", Some(&admin), Value::Null).await;
    assert!(
        queue["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["id"] == charity)
    );
    let review_path = format!("/api/admin/shine/{charity}");
    assert_eq!(
        call(
            e,
            "POST",
            &review_path,
            Some(&admin),
            json!({"action": "verify"})
        )
        .await
        .0,
        StatusCode::OK
    );
    let told: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM notifications WHERE user_id='rt-owner' AND kind='good_works')",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap();
    assert!(told, "the streamer hears the staff decision");
    {
        let mut db = e.app.db.acquire().await.unwrap();
        let channel = sver::shine::channel(&mut db, "rt-owner").await.unwrap();
        assert_eq!(channel["badges"][0]["charity"], "Red Cross");
        assert_eq!(channel["badges"][0]["raised_cents"], 12_345);
    }
    assert_eq!(
        call(
            e,
            "POST",
            &review_path,
            Some(&admin),
            json!({"action": "revoke"})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST,
        "a reason is required"
    );
    assert_eq!(
        call(
            e,
            "POST",
            &review_path,
            Some(&admin),
            json!({"action": "revoke", "note": "Proof was for another fundraiser"})
        )
        .await
        .0,
        StatusCode::OK
    );
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM moderation_actions WHERE target_type='charity_stream' AND target_id=$1")
        .bind(&charity).fetch_one(&e.app.db).await.unwrap();
    assert_eq!(audited, 2);
    // The streamer hears each decision.
    let notices: Vec<String> = sqlx::query_scalar("SELECT payload->>'title' FROM notifications WHERE user_id='rt-owner' AND kind='good_works' ORDER BY created_at")
        .fetch_all(&e.app.db).await.unwrap();
    assert_eq!(
        notices,
        [
            "Charity link approved",
            "Good Works badge added",
            "Good Works badge removed"
        ]
    );
    // An approved link works at once for anyone; a rejected one shows the streamer why.
    let (_, mate_set) = call(
        e,
        "PUT",
        "/api/me/shine",
        Some(&mate),
        json!({"charity_name": "Red Cross", "charity_url": "https://redcross.example/give"}),
    )
    .await;
    assert_eq!(mate_set["link"]["status"], "approved", "{mate_set}");
    call(
        e,
        "PUT",
        "/api/me/shine",
        Some(&mate),
        json!({"charity_name": "Totally Real Fund", "charity_url": "https://fund.example/pay"}),
    )
    .await;
    let (status, _) = call(
        e,
        "POST",
        "/api/admin/shine/links",
        Some(&admin),
        json!({"url": "https://fund.example/pay", "action": "reject", "note": "Not a registered charity's page"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, mate_set) = call(e, "GET", "/api/me/shine", Some(&mate), Value::Null).await;
    assert_eq!(
        (&mate_set["link"]["status"], &mate_set["link"]["note"]),
        (
            &json!("rejected"),
            &json!("Not a registered charity's page")
        )
    );

    // ---- An integrity hold stops payday and Early Pay until staff lift it ----
    let held = creator(e, "rt-held", "RtHeld").await;
    e.sql("INSERT INTO ledger_transactions(id,kind,reference) VALUES('fund-rt-held','test','fund-rt-held')").await;
    e.sql("INSERT INTO ledger_entries(transaction_id,account,unit,amount) VALUES('fund-rt-held','usd:earnings:rt-held','usd',10000),('fund-rt-held','usd:stripe','usd',-10000)").await;
    e.sql("INSERT INTO integrity_cases(id,broadcast_id,owner_id,evidence) VALUES('rt-held-case','rt-held-b','rt-held','{}')").await;
    let hold = |on: bool| {
        call(
            e,
            "POST",
            "/api/admin/integrity/rt-held-case/hold",
            Some(&admin),
            json!({"hold": on, "note": "Reviewing paid traffic"}),
        )
    };
    let early = || {
        call(
            e,
            "POST",
            "/api/me/payouts/early",
            Some(&held),
            json!({"method": "standard"}),
        )
    };
    let runs = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM payout_runs WHERE user_id='rt-held'")
            .fetch_one(&e.app.db)
            .await
            .unwrap()
    };
    // Held while the case is open.
    assert_eq!(hold(true).await.0, StatusCode::OK);
    assert_eq!(early().await.0, StatusCode::FORBIDDEN);
    let (_, s) = call(
        e,
        "GET",
        "/api/me/payouts/summary",
        Some(&held),
        Value::Null,
    )
    .await;
    assert_eq!(s["held"], true);
    // Still held once the case is closed as actioned: payday skips them. A decision that doesn't
    // mention the hold leaves it alone.
    let (status, decided) = call(
        e,
        "POST",
        "/api/admin/integrity/rt-held-case/decision",
        Some(&admin),
        json!({"outcome": "action", "note": "Paid bot traffic"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    assert_eq!(decided["payouts_held"], true, "{decided}");
    let second = Utc.with_ymd_and_hms(2026, 10, 23, 16, 0, 0).unwrap();
    sver::payouts::payday(&e.app, second).await.unwrap();
    assert_eq!(early().await.0, StatusCode::FORBIDDEN);
    assert_eq!(runs().await, 0, "a held creator is never paid");
    // A run reserved before the hold whose transfer was never sent stays pending while held.
    e.sql("INSERT INTO payout_runs(id,user_id,kind,amount_cents,fee_cents,created_at) VALUES('rt-held-run','rt-held','payday',100,0,now()-interval '10 minutes')").await;
    let run_status = || async {
        sqlx::query_scalar::<_, String>("SELECT status FROM payout_runs WHERE id='rt-held-run'")
            .fetch_one(&e.app.db)
            .await
            .unwrap()
    };
    sver::payouts::resume(&e.app).await.unwrap();
    assert_eq!(
        transfers_for("rt-held-run"),
        0,
        "resume sends nothing while held"
    );
    assert_eq!(run_status().await, "pending");
    // Staff can't act on their own case while another admin can.
    staff(e, "rt-staff2", "RtStaff2").await;
    e.sql("INSERT INTO integrity_cases(id,broadcast_id,owner_id,evidence) VALUES('rt-own-case','rt-own-b','rt-staff','{}')").await;
    let (status, _) = call(
        e,
        "POST",
        "/api/admin/integrity/rt-own-case/hold",
        Some(&admin),
        json!({"hold": false, "note": "Mine"}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // With a second case holding, lifting one still leaves them held.
    e.sql("INSERT INTO integrity_cases(id,broadcast_id,owner_id,evidence,hold_payouts) VALUES('rt-held-case2','rt-held-b2','rt-held','{}',true)").await;
    let (status, lifted) = hold(false).await;
    assert_eq!(status, StatusCode::OK, "{lifted}");
    assert_eq!(lifted["payouts_held"], true, "another case still holds");
    assert_eq!(early().await.0, StatusCode::FORBIDDEN);
    // Lifting the last hold (audited) pays them again, the resumed run included.
    e.sql("UPDATE integrity_cases SET hold_payouts=false WHERE id='rt-held-case2'")
        .await;
    let (status, paid) = early().await;
    assert_eq!(status, StatusCode::OK, "{paid}");
    assert_eq!(paid["held"], false);
    e.sql("UPDATE payout_runs SET attempted_at=NULL WHERE id='rt-held-run'")
        .await;
    sver::payouts::resume(&e.app).await.unwrap();
    assert_eq!(run_status().await, "paid");
    let third = Utc.with_ymd_and_hms(2026, 11, 6, 16, 0, 0).unwrap();
    sver::payouts::payday(&e.app, third).await.unwrap();
    assert_eq!(runs().await, 3, "the resumed run, Early Pay and payday");
    assert_eq!(earnings(e, "rt-held").await, 0, "paid in full");
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM moderation_actions WHERE action IN ('integrity_payouts_held','integrity_payouts_released') AND target_id='rt-held'")
        .fetch_one(&e.app.db)
        .await
        .unwrap();
    assert_eq!(audited, 2);

    let unbalanced: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (SELECT unit FROM ledger_entries GROUP BY unit HAVING sum(amount)<>0) u",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap();
    assert_eq!(unbalanced, 0);
    // ---- Earnings are paid in full before a deleted account is erased ----
    // $100.00 earned each. rt-gone has taken its whole 75% as Early Pay today, so Early Pay has
    // nothing more for it; the final payout still sends the other $25.00.
    for (who, name) in [
        ("rt-gone", "RtGone"),
        ("rt-stuck", "RtStuck"),
        ("rt-hold", "RtHold"),
    ] {
        creator(e, who, name).await;
        sqlx::query("INSERT INTO ledger_transactions(id,kind,reference) VALUES('fund-'||$1,'test','fund-'||$1)")
            .bind(who)
            .execute(&e.app.db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO ledger_entries(transaction_id,account,unit,amount) VALUES('fund-'||$1,'usd:earnings:'||$1,'usd',100000),('fund-'||$1,'usd:stripe','usd',-100000)")
            .bind(who)
            .execute(&e.app.db)
            .await
            .unwrap();
    }
    e.sql("INSERT INTO payout_runs(id,user_id,kind,amount_cents,status,completed_at) VALUES('rt-gone-early','rt-gone','early_standard',7500,'paid',now())")
        .await;
    e.sql("INSERT INTO ledger_transactions(id,kind,reference) VALUES('early-rt-gone','payout','early-rt-gone')")
        .await;
    e.sql("INSERT INTO ledger_entries(transaction_id,account,unit,amount) VALUES('early-rt-gone','usd:earnings:rt-gone','usd',-75000),('early-rt-gone','usd:paid_out','usd',75000)")
        .await;
    e.sql("UPDATE users SET deleted_at=now()-interval '15 days' WHERE id='rt-gone'")
        .await;
    let settle = |who: &'static str| sver::payouts::settle_before_erasure(&e.app, who);
    let sent = || e.fake.lock().unwrap().transfers.len();
    let before = sent();
    assert!(settle("rt-gone").await.unwrap(), "nothing more is owed");
    let (run, cents, status): (String, i64, String) = sqlx::query_as(
        "SELECT id,amount_cents,status FROM payout_runs WHERE user_id='rt-gone' AND kind='final'",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap();
    assert_eq!((cents, status.as_str()), (2500, "paid"));
    assert_eq!(transfers_for(run.as_str()), 1, "one final transfer");
    for pair in ["amount=2500", "destination=acct_rt-gone"] {
        assert!(last_call(e).1.split('&').any(|p| p == pair), "{pair}");
    }
    assert_eq!(earnings(e, "rt-gone").await, 0, "every cent is paid");
    assert!(settle("rt-gone").await.unwrap(), "still nothing owed");
    assert_eq!(sent(), before + 1, "and nothing more is sent");
    // Payouts are off on rt-stuck's Express account: nothing is sent, and one notice is queued,
    // not one per pass. Once payouts work again, the creator is paid.
    e.sql("UPDATE payout_accounts SET payouts_enabled=false WHERE user_id='rt-stuck'")
        .await;
    let mails = mail_jobs_for(e, "rt-stuck").await;
    assert!(!settle("rt-stuck").await.unwrap(), "still owed");
    assert_eq!(mail_jobs_for(e, "rt-stuck").await, mails + 1);
    assert!(!settle("rt-stuck").await.unwrap(), "still owed");
    assert_eq!(mail_jobs_for(e, "rt-stuck").await, mails + 1);
    assert_eq!(sent(), before + 1, "no transfer while payouts are off");
    e.sql("UPDATE payout_accounts SET payouts_enabled=true WHERE user_id='rt-stuck'")
        .await;
    assert!(settle("rt-stuck").await.unwrap(), "paid in full");
    assert_eq!(sent(), before + 2);
    for pair in ["amount=10000", "destination=acct_rt-stuck"] {
        assert!(last_call(e).1.split('&').any(|p| p == pair), "{pair}");
    }
    assert_eq!(earnings(e, "rt-stuck").await, 0);
    // An integrity hold: nothing is sent and nobody is mailed, until staff lift it. The case is
    // rt-held's from the hold section above, held again in rt-hold's name and then given back.
    let cases = sqlx::query(
        "UPDATE integrity_cases SET owner_id='rt-hold',hold_payouts=true WHERE owner_id='rt-held'",
    )
    .execute(&e.app.db)
    .await
    .unwrap()
    .rows_affected();
    assert!(cases > 0, "rt-held's case from the hold section");
    let mails = mail_jobs_for(e, "rt-hold").await;
    assert!(!settle("rt-hold").await.unwrap(), "held");
    assert_eq!(sent(), before + 2, "no transfer under a hold");
    assert_eq!(mail_jobs_for(e, "rt-hold").await, mails, "no notice");
    e.sql(
        "UPDATE integrity_cases SET owner_id='rt-held',hold_payouts=false WHERE owner_id='rt-hold'",
    )
    .await;
    assert!(settle("rt-hold").await.unwrap(), "the hold is lifted");
    assert_eq!(sent(), before + 3);
    assert_eq!(earnings(e, "rt-hold").await, 0);
    // Nothing owed: the erasure can go ahead.
    creator(e, "rt-zero", "RtZero").await;
    assert!(settle("rt-zero").await.unwrap(), "nothing owed");
    assert_eq!(sent(), before + 3, "three final payouts in all");
    // ---- Early Pay after a payday counts only what that payday really left ----
    // A card payment, $10 of other earnings, a payday a minute ago, then $40 more. A payday that
    // paid everything leaves nothing to add, whether or not the card payment has settled since; one
    // that left the settling $40 adds it once it has settled.
    for (who, name, age, run, limit) in [
        ("rt-all", "RtAll", "5 days 30 seconds", 5_000, 3_000),
        ("rt-recent", "RtRecent", "1 day", 5_000, 3_000),
        ("rt-left", "RtLeft", "5 days 30 seconds", 1_000, 6_000),
    ] {
        let token = creator(e, who, name).await;
        for (kind, ago, amount) in [
            ("sub_payment", age, 40_000),
            ("test", "2 minutes", 10_000),
            ("payout", "1 minute", -run * 10),
            ("test", "0 seconds", 40_000),
        ] {
            fund(e, who, kind, ago, amount, json!({})).await;
        }
        sqlx::query("INSERT INTO payout_runs(id,user_id,kind,amount_cents,status,created_at,completed_at) VALUES($1,$1,'payday',$2,'paid',now()-interval '1 minute',now())")
            .bind(who).bind(run).execute(&e.app.db).await.unwrap();
        let path = "/api/me/payouts/summary";
        let (_, s) = call(e, "GET", path, Some(&token), Value::Null).await;
        assert_eq!(s["early"]["limit_cents"], limit, "{who}: {s}");
    }
    // Ads settle with their campaign's payment, not with each showing.
    let token = creator(e, "rt-ads", "RtAds").await;
    e.sql("INSERT INTO ad_campaigns(id,name,placement,impressions,cpm_cents,amount_cents,starts_on,ends_on,status,paid_at) VALUES('rt-ad','Ad','break',1000,500,500,current_date,current_date,'delivered',now()-interval '10 days')").await;
    fund(
        e,
        "rt-ads",
        "ad_impression",
        "0 seconds",
        1_000,
        json!({"campaign": "rt-ad"}),
    )
    .await;
    for (paid, settling) in [("10 days", 0), ("1 day", 100)] {
        sqlx::query("UPDATE ad_campaigns SET paid_at=now()-$1::text::interval WHERE id='rt-ad'")
            .bind(paid)
            .execute(&e.app.db)
            .await
            .unwrap();
        let path = "/api/me/payouts/summary";
        let (_, s) = call(e, "GET", path, Some(&token), Value::Null).await;
        assert_eq!(s["settling_cents"], settling, "paid {paid} ago: {s}");
    }
    e.sql("DELETE FROM ad_campaigns WHERE id='rt-ad'").await;
    // Later suites see no deleted creator, no queued notice and no payout runs from
    // here: open data counts the creators paid each month. The ledger rows stay; they balance.
    e.sql("UPDATE users SET deleted_at=NULL WHERE id='rt-gone'")
        .await;
    sqlx::query("DELETE FROM payout_runs WHERE user_id IN ('rt-gone','rt-stuck','rt-hold','rt-all','rt-recent','rt-left')")
        .execute(&e.app.db)
        .await
        .unwrap();
    e.sql("UPDATE ledger_transactions SET kind='test' WHERE id IN (SELECT transaction_id FROM ledger_entries WHERE account IN ('usd:earnings:rt-all','usd:earnings:rt-recent','usd:earnings:rt-left','usd:earnings:rt-ads'))")
        .await;
    sqlx::query("DELETE FROM mail_jobs WHERE user_id='rt-stuck'")
        .execute(&e.app.db)
        .await
        .unwrap();
}
