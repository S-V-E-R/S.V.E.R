//! Module 6 Support, part 2 against a synthetic Stripe: Valor months, card subscriptions through
//! invoice webhooks (renewal, upgrade proration, cancel, end), badges, subscriber-only chat,
//! subscriber emotes, gifts (random chatters by Valor, a named viewer by card), refunds and a
//! balanced ledger. Runs after the support test, so the streamer can already earn.
use super::Env;
use super::chat::{call, id, person};
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use std::net::SocketAddr;
use tower::ServiceExt;

const CHANNEL: &str = "/api/channels/streamer";

pub async fn event(e: &Env, event: Value) -> StatusCode {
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
/// A paid subscription invoice in the API version 2025-03-31.basil shape.
fn invoice(id: &str, user: &str, tier: u8, cents: i64, reason: &str, days: i64) -> Value {
    let end = chrono::Utc::now().timestamp() + days * 86_400;
    json!({"id": format!("evt_{id}"), "type": "invoice.paid", "data": {"object": {
        "id": id, "object": "invoice", "amount_paid": cents, "billing_reason": reason,
        "lines": {"data": [{"period": {"start": end - 30 * 86_400, "end": end}}]},
        "parent": {"type": "subscription_details", "subscription_details": {
            "subscription": "sub_sb_1",
            "metadata": {"sver_channel": "stream-owner", "sver_user": user, "sver_tier": tier.to_string()}}}}}})
}
/// Synthetic Purchased Valor, posted as a balanced ledger transaction.
async fn fund(e: &Env, user: &str, valor: i64) {
    let mut tx = e.app.db.begin().await.unwrap();
    sqlx::query("INSERT INTO ledger_transactions(id,kind,reference) VALUES($1,'test',$1)")
        .bind(format!("fund-{user}"))
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO ledger_entries(transaction_id,account,unit,amount) VALUES($1,$2,'valor',$3),($1,'valor:issued','valor',-$3)")
        .bind(format!("fund-{user}")).bind(format!("valor:{user}")).bind(valor)
        .execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}
async fn balance(e: &Env, account: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COALESCE(sum(amount),0)::bigint FROM ledger_entries WHERE account=$1",
    )
    .bind(account)
    .fetch_one(&e.app.db)
    .await
    .unwrap()
}
async fn mine(e: &Env, token: &str) -> Value {
    let (status, body) = call(
        e,
        "GET",
        &format!("{CHANNEL}/subscription"),
        Some(token),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    body
}
async fn post(e: &Env, token: &str, path: &str, body: Value) -> (StatusCode, Value) {
    call(e, "POST", &format!("{CHANNEL}{path}"), Some(token), body).await
}
async fn say(e: &Env, token: &str, body: &str) -> (StatusCode, Value) {
    post(e, token, "/chat", json!({"id": id(), "body": body})).await
}
async fn months(e: &Env, user: &str) -> i32 {
    sqlx::query_scalar("SELECT coalesce((SELECT months FROM channel_subs WHERE channel_id='stream-owner' AND user_id=$1),0)")
        .bind(user).fetch_one(&e.app.db).await.unwrap()
}
/// Support influence so far: (rows, points).
async fn supporters(e: &Env) -> (i64, i64) {
    sqlx::query_as(
        "SELECT count(*),coalesce(sum(points),0)::bigint FROM faction_influence WHERE source='support'",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap()
}

/// Paid support counts toward the streamer's faction influence (docs/FACTIONS.md "Influence"):
/// each supporter once a day, never by amount, while watching live as a Trusted viewer. A card
/// gift or subscription counts if they were watching as Checkout opened; a refund adds nothing.
/// Runs in its own database (`support_influence`), so its war season and append-only influence
/// never reach the other tests.
pub async fn influence(e: &Env) {
    for statement in [
        // The streamer can earn and is live in Art for Aetheron while a war week runs.
        "INSERT INTO payout_accounts(user_id,stripe_account,details_submitted,payouts_enabled) VALUES('stream-owner','acct_test_owner',true,true)",
        "INSERT INTO faction_members(user_id,faction,chosen_at,joined_at) VALUES('stream-owner','aetheron',now(),now())",
        "INSERT INTO stream_settings(owner_id,title,category_id) VALUES('stream-owner','Painting','art')",
        "INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,alert_state,observed_at) VALUES('sb-live','stream-owner','sb-live',1,'LIVE','s','v','c',now(),now(),now(),'skipped',now()+interval '1 hour')",
        "INSERT INTO faction_seasons(number,starts_at,ends_at,next_starts_at) VALUES(1,now()-interval '1 hour',now()+interval '30 days',now()+interval '37 days')",
        "INSERT INTO faction_weeks(season_id,starts_at,ends_at) SELECT id,now()-interval '1 hour',now()+interval '6 days' FROM faction_seasons",
        "INSERT INTO faction_territories(season_id,genre,holder) SELECT s.id,g.id,g.home FROM faction_seasons s,faction_genres g",
        // The day's Territory Spotlight doubles its genre; keep it off Art.
        "INSERT INTO faction_spotlights(day,genre) SELECT d::date,'music' FROM generate_series((now() AT TIME ZONE 'utc')::date,(now() AT TIME ZONE 'utc')::date+1,interval '1 day') d",
    ] {
        e.sql(statement).await;
    }
    let ally = person(e, "sb-ally", "SbAlly", true).await;
    let away = person(e, "sb-away", "SbAway", true).await;
    let card = person(e, "sb-card", "SbCard", true).await;
    let subber = person(e, "sb-subber", "SbSubber", true).await;
    fund(e, "sb-ally", 1_000).await;
    fund(e, "sb-away", 1_000).await;
    e.sql("INSERT INTO playback_leases(broadcast_id,viewer_key,expires_at,level,signed_in,verified) SELECT 'sb-live','u:'||id,now()+interval '10 minutes','trusted',true,true FROM users WHERE id IN ('sb-ally','sb-card','sb-subber')").await;

    // A Valor month while watching counts the subscriber once (the demo tuning's 2 points).
    let month = || json!({"tier": 1, "pay": "valor", "id": id()});
    let (status, body) = post(e, &ally, "/subscription", month()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(supporters(e).await, (1, 2));
    // Their tribute the same day adds nothing; nor does paying without watching.
    let (status, body) = post(
        e,
        &ally,
        "/chat",
        json!({"id": id(), "body": "For the stream!", "tribute": 50}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = post(e, &away, "/subscription", month()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(supporters(e).await, (1, 2), "once a day, and only watching");

    // A card gift counts a gifter watching as Checkout opened, though their playback has lapsed by
    // the time Stripe confirms. A replayed or refunded payment adds nothing.
    let (status, body) = post(
        e,
        &card,
        "/gifts",
        json!({"tier": 1, "count": 1, "recipient": "SbAway", "pay": "card"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let session = format!("cs_test_{}", e.fake.lock().unwrap().stripe.len());
    e.sql("UPDATE playback_leases SET expires_at=now()-interval '1 second' WHERE broadcast_id='sb-live'").await;
    let paid = json!({"id": "evt_sb_watch_gift", "type": "checkout.session.completed", "data": {"object": {
        "id": session, "payment_status": "paid", "amount_total": 499, "payment_intent": "pi_sb_watch_gift"}}});
    assert_eq!(event(e, paid.clone()).await, StatusCode::OK);
    let again = json!({"id": "evt_sb_watch_gift_again", "type": "checkout.session.completed", "data": paid["data"]});
    assert_eq!(event(e, again).await, StatusCode::OK);
    assert_eq!(supporters(e).await, (2, 4));
    let refund = json!({"id": "evt_sb_watch_refund", "type": "charge.refunded", "data": {"object": {
        "payment_intent": "pi_sb_watch_gift", "amount": 499, "amount_refunded": 499}}});
    assert_eq!(event(e, refund).await, StatusCode::OK);
    assert_eq!(
        supporters(e).await,
        (2, 4),
        "a refund neither adds nor takes back"
    );

    // A card subscription's first invoice carries what Checkout saw; a renewal counts only a
    // subscriber watching when Stripe charges.
    e.sql("UPDATE playback_leases SET expires_at=now()+interval '10 minutes' WHERE viewer_key='u:sb-subber'").await;
    let (status, body) = post(
        e,
        &subber,
        "/subscription",
        json!({"tier": 1, "pay": "card"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let form = e.fake.lock().unwrap().stripe.last().unwrap().1.clone();
    assert!(form.contains("sver_watched%5D=sb-live"), "{form}");
    e.sql("UPDATE playback_leases SET expires_at=now()-interval '1 second' WHERE broadcast_id='sb-live'").await;
    let mut first = invoice(
        "in_sb_watch",
        "sb-subber",
        1,
        499,
        "subscription_create",
        30,
    );
    let details = &mut first["data"]["object"]["parent"]["subscription_details"];
    details["subscription"] = json!("sub_sb_watch");
    details["metadata"]["sver_watched"] = json!("sb-live");
    assert_eq!(event(e, first).await, StatusCode::OK);
    assert_eq!(supporters(e).await, (3, 6));
    let mut renewal = invoice("in_sb_away", "sb-away", 1, 499, "subscription_cycle", 30);
    renewal["data"]["object"]["parent"]["subscription_details"]["subscription"] =
        json!("sub_sb_away");
    assert_eq!(event(e, renewal).await, StatusCode::OK);
    assert_eq!(supporters(e).await, (3, 6), "nobody watched the renewal");
    let elsewhere: i64 = sqlx::query_scalar("SELECT count(*) FROM faction_influence WHERE source='support' AND (user_id<>'stream-owner' OR faction<>'aetheron' OR genre<>'art')")
        .fetch_one(&e.app.db).await.unwrap();
    assert_eq!(
        elsewhere, 0,
        "the streamer's side, in the genre they stream"
    );
    let unbalanced: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (SELECT unit FROM ledger_entries GROUP BY unit HAVING sum(amount)<>0) u",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap();
    assert_eq!(unbalanced, 0);
}

pub async fn exercise(e: &Env) {
    let fan = person(e, "sb-fan", "SbFan", true).await;
    let gifter = person(e, "sb-gifter", "SbGifter", true).await;
    let outsider = person(e, "sb-out", "SbOutsider", true).await;
    for n in 1..=5 {
        person(e, &format!("sb-c{n}"), &format!("SbChatter{n}"), true).await;
    }
    person(e, "sb-picky", "SbPicky", true).await;
    e.sql("UPDATE users SET allow_gifts=false WHERE id='sb-picky'")
        .await;
    e.sql("INSERT INTO chat_messages(id,channel_id,author_id,body) SELECT 'sb-msg-'||id,'stream-owner',id,'hello' FROM users WHERE id LIKE 'sb-c_' OR id='sb-picky'").await;
    fund(e, "sb-fan", 5_000).await;
    fund(e, "sb-gifter", 20_000).await;
    let share = |cents: i64| cents * 10 * 65 / 100;
    let start = balance(e, "usd:earnings:stream-owner").await;

    // An invoice from a creator's connected account grants nothing, whatever its metadata names.
    let mut forged = invoice("in_connect", "sb-out", 3, 0, "subscription_create", 300);
    forged["account"] = json!("acct_creator");
    assert_eq!(event(e, forged).await, StatusCode::OK);
    // A $0 invoice adds no month, so check for any subscription row, not the month count.
    let granted: i64 =
        sqlx::query_scalar("SELECT count(*) FROM channel_subs WHERE user_id='sb-out'")
            .fetch_one(&e.app.db)
            .await
            .unwrap();
    assert_eq!(granted, 0);

    // Prices and status; the owner can't subscribe to themself.
    let status = mine(e, &fan).await;
    assert_eq!(status["can_subscribe"], true);
    assert_eq!(status["mine"], Value::Null);
    assert_eq!(status["tiers"][2]["cents"], 2_499);
    let own = e
        .call("GET", &format!("{CHANNEL}/subscription"), Value::Null)
        .await;
    assert_eq!(own["can_subscribe"], false);

    // One Valor month: 499 Valor at 0.8¢ each to the streamer; a retry changes nothing.
    let body = json!({"tier": 1, "pay": "valor", "id": id()});
    assert_eq!(
        post(e, &fan, "/subscription", body.clone()).await.0,
        StatusCode::OK
    );
    assert_eq!(post(e, &fan, "/subscription", body).await.0, StatusCode::OK);
    assert_eq!(balance(e, "valor:sb-fan").await, 5_000 - 499);
    assert_eq!(
        balance(e, "usd:earnings:stream-owner").await - start,
        499 * 8
    );
    let status = mine(e, &fan).await;
    assert_eq!(status["mine"]["tier"], 1);
    assert_eq!(status["mine"]["months"], 1);
    assert_eq!(status["mine"]["card"], false);
    let (status, said) = say(e, &fan, "Badge check").await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(said["message"]["sub"], json!({"tier": 1, "months": 1}));

    // Subscriber-only chat: subscribers and channel roles only.
    e.call(
        "PUT",
        &format!("{CHANNEL}/chat/subs-only"),
        json!({"on": true}),
    )
    .await;
    assert_eq!(
        say(e, &outsider, "Let me in").await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(say(e, &fan, "Subscribers only").await.0, StatusCode::OK);
    e.call(
        "PUT",
        &format!("{CHANNEL}/chat/subs-only"),
        json!({"on": false}),
    )
    .await;
    assert_eq!(say(e, &outsider, "Open again").await.0, StatusCode::OK);
    // The chat rank gate (docs/PROGRESSION.md section 5): Regular needs 200 earned here.
    let rules = |rank: i16| json!({"slow_mode_seconds":0,"block_links":false,"banned_words":[],"reason":"x","min_loyalty":rank});
    e.call("PUT", &format!("{CHANNEL}/chat/settings"), rules(1))
        .await;
    let (status, refused) = say(e, &outsider, "Rank?").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(refused["error"].as_str().unwrap().contains("Regular"));
    e.sql("INSERT INTO engagement(channel_id,user_id,earned) VALUES('stream-owner','sb-out',200) ON CONFLICT(channel_id,user_id) DO UPDATE SET earned=200")
        .await;
    let (status, sent) = say(e, &outsider, "Regular now").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(sent["message"]["loyalty"], 1);
    e.call("PUT", &format!("{CHANNEL}/chat/settings"), rules(0))
        .await;
    // A Tier 2 emote needs Tier 2.
    e.sql("INSERT INTO channel_emotes(id,channel_id,code,image_key,tier) VALUES('sb-emote','stream-owner','SbHype','emotes/sb-hype',2)").await;
    let (status, refused) = say(e, &fan, "SbHype").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(refused["error"].as_str().unwrap().contains("Tier 2"));
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'chat-%:sb-fan'")
        .await;
    assert_eq!(say(e, &fan, "SbHypeless is fine").await.0, StatusCode::OK);

    // A card subscription starts at Stripe Checkout and is credited by its invoices.
    let (status, started) = post(
        e,
        &gifter,
        "/subscription",
        json!({"tier": 2, "pay": "card"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let form = e.fake.lock().unwrap().stripe.last().unwrap().1.clone();
    assert!(
        form.contains("mode=subscription")
            && form.contains("unit_amount%5D=999")
            && form.contains("sver_tier%5D=2")
            && form.contains("custom_text%5Bsubmit%5D%5Bmessage%5D=Renews"),
        "the renewal terms sit above Checkout's pay button: {form}"
    );
    // A second tab: the new checkout first closes the open one, so only one can be paid.
    let (status, again) = post(
        e,
        &gifter,
        "/subscription",
        json!({"tier": 2, "pay": "card"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{again}");
    let open: Vec<String> = sqlx::query_scalar("SELECT status FROM checkout_sessions WHERE user_id='sb-gifter' AND kind='sub' ORDER BY created_at")
        .fetch_all(&e.app.db).await.unwrap();
    assert_eq!(open, ["expired", "open"]);
    assert!(
        e.fake
            .lock()
            .unwrap()
            .stripe
            .iter()
            .any(|(p, _)| p.ends_with("/expire")),
        "the earlier Checkout was expired at Stripe"
    );
    // Keep a gifted subscription: a reminder 3 days before it ends; card checkout starts as a trial
    // ending with the gift; the $0 trial invoice turns on renewal without adding a month.
    let keeper = person(e, "sb-keeper", "SbKeeper", true).await;
    e.sql("INSERT INTO channel_subs(channel_id,user_id,tier,paid_through,months) VALUES('stream-owner','sb-keeper',1,now()+interval '60 hours',1)").await;
    sver::subs::remind(&e.app).await.unwrap();
    sver::subs::remind(&e.app).await.unwrap();
    let reminders: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id='sb-keeper' AND kind='sub_ending'",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap();
    assert_eq!(reminders, 1, "once per ending month");
    let (status, kept) = post(
        e,
        &keeper,
        "/subscription",
        json!({"tier": 1, "pay": "card"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    let form = e.fake.lock().unwrap().stripe.last().unwrap().1.clone();
    let paid_through: i64 = sqlx::query_scalar("SELECT floor(extract(epoch FROM paid_through))::bigint FROM channel_subs WHERE user_id='sb-keeper'")
        .fetch_one(&e.app.db).await.unwrap();
    assert!(
        form.contains(&format!("trial_end%5D={paid_through}"))
            && form.contains("Nothing+is+charged+today"),
        "{form}"
    );
    let mut trial = invoice("in_sb_keep", "sb-keeper", 3, 0, "subscription_create", 3);
    trial["data"]["object"]["parent"]["subscription_details"]["subscription"] =
        json!("sub_sb_keep");
    assert_eq!(event(e, trial).await, StatusCode::OK);
    let kept = mine(e, &keeper).await;
    assert_eq!(
        (&kept["mine"]["months"], &kept["mine"]["card"]),
        (&json!(1), &json!(true)),
        "{kept}"
    );
    assert_eq!(
        kept["mine"]["tier"], 1,
        "a $0 trial for a higher tier doesn't raise the gifted month's tier"
    );
    let posts = || e.fake.lock().unwrap().keys.len();
    let before = posts();
    let (status, refused) = post(e, &keeper, "/subscription/upgrade", json!({"tier": 3})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(posts(), before, "Stripe isn't asked to change the plan");
    assert_eq!(
        mine(e, &keeper).await["mine"]["tier"],
        1,
        "no upgrade before the first card charge"
    );
    let mails = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM mail_jobs WHERE user_id='sb-gifter'")
            .fetch_one(&e.app.db)
            .await
            .unwrap()
    };
    let mails_before = mails().await;
    let before = balance(e, "usd:earnings:stream-owner").await;
    let first = invoice("in_sb_1", "sb-gifter", 2, 999, "subscription_create", 30);
    assert_eq!(event(e, first.clone()).await, StatusCode::OK);
    assert_eq!(event(e, first).await, StatusCode::OK);
    assert_eq!(
        mails().await - mails_before,
        1,
        "one acknowledgment with the renewal terms and how to cancel"
    );
    assert_eq!(
        balance(e, "usd:earnings:stream-owner").await - before,
        share(999)
    );
    let status = mine(e, &gifter).await;
    assert_eq!(status["mine"]["tier"], 2);
    assert_eq!(status["mine"]["auto_renew"], true);
    assert_eq!(status["mine"]["months"], 1);
    assert_eq!(
        post(
            e,
            &gifter,
            "/subscription",
            json!({"tier": 1, "pay": "valor", "id": id()})
        )
        .await
        .0,
        StatusCode::CONFLICT,
        "no second subscription alongside a renewing one"
    );
    // Renewal adds a month; an upgrade's proration doesn't, but its share is credited.
    let renewal = invoice("in_sb_2", "sb-gifter", 2, 999, "subscription_cycle", 60);
    assert_eq!(event(e, renewal).await, StatusCode::OK);
    assert_eq!(
        mails().await - mails_before,
        1,
        "renewals aren't acknowledged again"
    );
    assert_eq!(months(e, "sb-gifter").await, 2);
    assert_eq!(
        post(e, &gifter, "/subscription/upgrade", json!({"tier": 1}))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let (status, upgraded) = post(e, &gifter, "/subscription/upgrade", json!({"tier": 3})).await;
    assert_eq!(status, StatusCode::OK, "{upgraded}");
    let form = e.fake.lock().unwrap().stripe.last().unwrap().1.clone();
    assert!(
        form.contains("proration_behavior=always_invoice")
            && form.contains("unit_amount%5D=2499")
            && form.contains("product%5D=prod_test"),
        "{form}"
    );
    let before = balance(e, "usd:earnings:stream-owner").await;
    let proration = invoice("in_sb_3", "sb-gifter", 3, 1_500, "subscription_update", 60);
    assert_eq!(event(e, proration).await, StatusCode::OK);
    assert_eq!(
        balance(e, "usd:earnings:stream-owner").await - before,
        share(1_500)
    );
    assert_eq!(months(e, "sb-gifter").await, 2);
    assert_eq!(mine(e, &gifter).await["mine"]["tier"], 3);
    // Cancel stops renewal; Stripe's updates and the end of the subscription follow.
    assert_eq!(
        post(e, &gifter, "/subscription/cancel", Value::Null)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(mine(e, &gifter).await["mine"]["auto_renew"], false);
    let updated = |kind: &str| {
        json!({"id": format!("evt_sb_{kind}"), "type": kind, "data": {"object": {
            "id": "sub_sb_1", "status": "active", "cancel_at_period_end": false}}})
    };
    assert_eq!(
        event(e, updated("customer.subscription.updated")).await,
        StatusCode::OK
    );
    assert_eq!(mine(e, &gifter).await["mine"]["auto_renew"], true);
    // A deleted account's card subscription stops renewing; a Stripe failure leaves it to retry.
    e.sql("UPDATE users SET deleted_at=now() WHERE id='sb-gifter'")
        .await;
    let renews = || async {
        sqlx::query_scalar::<_, bool>(
            "SELECT NOT cancel_at_period_end FROM channel_subs WHERE stripe_subscription='sub_sb_1'",
        )
        .fetch_one(&e.app.db)
        .await
        .unwrap()
    };
    e.fake.lock().unwrap().decline = Some("/v1/subscriptions/sub_sb_1".into());
    assert!(sver::subs::stop_deleted(&e.app).await.is_err());
    assert!(renews().await, "not marked stopped until Stripe agrees");
    e.fake.lock().unwrap().decline = None;
    sver::subs::stop_deleted(&e.app).await.unwrap();
    let (path, form) = e.fake.lock().unwrap().stripe.last().unwrap().clone();
    assert_eq!(
        (path.as_str(), form.as_str()),
        ("/v1/subscriptions/sub_sb_1", "cancel_at_period_end=true")
    );
    assert!(!renews().await);
    let flagged = || async {
        sqlx::query_scalar::<_, bool>(
            "SELECT stopped_by_deletion FROM channel_subs WHERE stripe_subscription='sub_sb_1'",
        )
        .fetch_one(&e.app.db)
        .await
        .unwrap()
    };
    assert!(flagged().await);
    // Cancelling the deletion turns renewal back on; a Stripe failure leaves it to retry.
    e.sql("UPDATE users SET deleted_at=NULL WHERE id='sb-gifter'")
        .await;
    e.fake.lock().unwrap().decline = Some("/v1/subscriptions/sub_sb_1".into());
    assert!(sver::subs::resume_restored(&e.app).await.is_err());
    assert!(!renews().await, "not marked renewing until Stripe agrees");
    assert!(flagged().await);
    e.fake.lock().unwrap().decline = None;
    sver::subs::resume_restored(&e.app).await.unwrap();
    let (path, form) = e.fake.lock().unwrap().stripe.last().unwrap().clone();
    assert_eq!(
        (path.as_str(), form.as_str()),
        ("/v1/subscriptions/sub_sb_1", "cancel_at_period_end=false")
    );
    assert!(renews().await);
    assert!(!flagged().await);
    // A channel about to be erased: the renewal stops for good and the subscriber is told once.
    let notices = || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM notifications WHERE user_id='sb-gifter' AND channel_id='sb-gifter' AND kind='sub_ending' AND event_key LIKE 'sub_channel_deleted:%'",
        )
        .fetch_one(&e.app.db)
        .await
        .unwrap()
    };
    e.sql(
        "UPDATE users SET deleted_at=now()-interval '15 days' WHERE id=(SELECT channel_id FROM channel_subs WHERE stripe_subscription='sub_sb_1')",
    )
    .await;
    sver::subs::stop_deleted(&e.app).await.unwrap();
    assert!(!renews().await);
    assert!(!flagged().await);
    assert_eq!(notices().await, 1);
    // The channel's erasure outranks a deleted subscriber: still one notice, nothing to restore.
    e.sql("UPDATE users SET deleted_at=now() WHERE id='sb-gifter'")
        .await;
    e.sql(
        "UPDATE channel_subs SET cancel_at_period_end=false WHERE stripe_subscription='sub_sb_1'",
    )
    .await;
    sver::subs::stop_deleted(&e.app).await.unwrap();
    e.sql("UPDATE users SET deleted_at=NULL WHERE id='sb-gifter'")
        .await;
    sver::subs::resume_restored(&e.app).await.unwrap();
    assert!(!renews().await);
    assert!(!flagged().await);
    assert_eq!(notices().await, 1);
    // Back to a live channel and renewing subscriptions for what follows.
    e.sql(
        "UPDATE users SET deleted_at=NULL WHERE id=(SELECT channel_id FROM channel_subs WHERE stripe_subscription='sub_sb_1')",
    )
    .await;
    e.sql(
        "UPDATE channel_subs SET cancel_at_period_end=false WHERE 'sub_channel_deleted:'||stripe_subscription IN (SELECT event_key FROM notifications)",
    )
    .await;
    e.sql("DELETE FROM notifications WHERE event_key LIKE 'sub_channel_deleted:%'")
        .await;
    assert_eq!(
        event(e, updated("customer.subscription.deleted")).await,
        StatusCode::OK
    );
    let status = mine(e, &gifter).await;
    assert_eq!(status["mine"]["card"], false);
    assert_eq!(
        status["mine"]["tier"], 3,
        "benefits run to the end of the paid period"
    );

    // Gifts to random recent chatters who allow gifts (never the gifter or the owner).
    e.sql("UPDATE users SET allow_gifts=false WHERE id IN ('sb-fan','sb-out')")
        .await;
    let (status, short) = post(
        e,
        &gifter,
        "/gifts",
        json!({"tier": 1, "count": 20, "pay": "valor", "id": id()}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(short["field"], "count");
    let subscribed = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM channel_subs WHERE channel_id='stream-owner' AND paid_through>now()")
            .fetch_one(&e.app.db)
            .await
            .unwrap()
    };
    let before = subscribed().await;
    let body = json!({"tier": 1, "count": 5, "pay": "valor", "id": id()});
    let (status, gifted) = post(e, &gifter, "/gifts", body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{gifted}");
    assert_eq!(post(e, &gifter, "/gifts", body).await.0, StatusCode::OK);
    assert_eq!(balance(e, "valor:sb-gifter").await, 20_000 - 5 * 499);
    assert_eq!(subscribed().await - before, 5, "five new subscribers, once");
    assert_eq!(months(e, "sb-picky").await, 0);
    e.sql("UPDATE users SET allow_gifts=true WHERE id IN ('sb-fan','sb-out')")
        .await;
    // A named gift respects the setting; by card, the recipient is granted when Stripe confirms.
    let (status, refused) = post(
        e,
        &gifter,
        "/gifts",
        json!({"tier": 2, "count": 1, "recipient": "SbPicky", "pay": "card"}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refused["field"], "recipient");
    let (status, started) = post(
        e,
        &gifter,
        "/gifts",
        json!({"tier": 2, "count": 1, "recipient": "@SbOutsider", "pay": "card"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let session = format!("cs_test_{}", e.fake.lock().unwrap().stripe.len());
    let before = balance(e, "usd:earnings:stream-owner").await;
    let paid = json!({"id": "evt_sb_gift", "type": "checkout.session.completed", "data": {"object": {
        "id": session, "payment_status": "paid", "amount_total": 999, "payment_intent": "pi_sb_gift"}}});
    assert_eq!(event(e, paid.clone()).await, StatusCode::OK);
    let again = json!({"id": "evt_sb_gift_again", "type": "checkout.session.completed", "data": paid["data"]});
    assert_eq!(event(e, again).await, StatusCode::OK);
    assert_eq!(months(e, "sb-out").await, 1, "granted once");
    assert_eq!(
        balance(e, "usd:earnings:stream-owner").await - before,
        share(999)
    );
    assert_eq!(mine(e, &outsider).await["mine"]["tier"], 2);

    // While the channel is restricted, a renewal and a gift already at checkout still count for the
    // viewer, but the streamer earns nothing, and a refund takes nothing from them.
    let (status, started) = post(
        e,
        &gifter,
        "/gifts",
        json!({"tier": 2, "count": 1, "recipient": "@SbOutsider", "pay": "card"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let session = format!("cs_test_{}", e.fake.lock().unwrap().stripe.len());
    e.sql("INSERT INTO profiles(user_id,display_name,restricted_until) VALUES('stream-owner','Streamer',now()+interval '1 day') ON CONFLICT(user_id) DO UPDATE SET restricted_until=EXCLUDED.restricted_until").await;
    let before = balance(e, "usd:earnings:stream-owner").await;
    let renewal = invoice("in_sb_held", "sb-keeper", 1, 499, "subscription_cycle", 30);
    assert_eq!(event(e, renewal).await, StatusCode::OK);
    let gift = json!({"id": "evt_sb_held", "type": "checkout.session.completed", "data": {"object": {
        "id": session, "payment_status": "paid", "amount_total": 999, "payment_intent": "pi_sb_held"}}});
    assert_eq!(event(e, gift).await, StatusCode::OK);
    assert_eq!(months(e, "sb-keeper").await, 2);
    assert_eq!(months(e, "sb-out").await, 2);
    e.sql("UPDATE profiles SET restricted_until=NULL WHERE user_id='stream-owner'")
        .await;
    for (intent, amount) in [("pi_in_sb_held", 499), ("pi_sb_held", 999)] {
        let refund = json!({"id": format!("evt_{intent}"), "type": "charge.refunded", "data": {"object": {
            "payment_intent": intent, "amount": amount, "amount_refunded": 200}}});
        assert_eq!(event(e, refund).await, StatusCode::OK);
    }
    assert_eq!(balance(e, "usd:earnings:stream-owner").await, before);

    // A full refund of a subscription payment reverses the streamer's share. Refunding an older
    // month leaves the later paid month; refunding the latest payment ends benefits and renewal.
    let before = balance(e, "usd:earnings:stream-owner").await;
    let refund = json!({"id": "evt_sb_refund", "type": "charge.refunded", "data": {"object": {
        "payment_intent": "pi_in_sb_1", "amount": 999, "amount_refunded": 999}}});
    assert_eq!(event(e, refund).await, StatusCode::OK);
    assert_eq!(
        balance(e, "usd:earnings:stream-owner").await - before,
        -share(999)
    );
    assert_eq!(
        mine(e, &gifter).await["mine"]["tier"],
        3,
        "the later month stays"
    );
    let latest = json!({"id": "evt_sb_refund_3", "type": "charge.refunded", "data": {"object": {
        "payment_intent": "pi_in_sb_3", "amount": 1_500, "amount_refunded": 1_500}}});
    assert_eq!(event(e, latest).await, StatusCode::OK);
    assert_eq!(mine(e, &gifter).await["mine"], Value::Null);

    // Under 18, an upgrade counts toward the $50 a month: the price difference now, and a renewal
    // still due this month at its new price.
    let teen = person(e, "sb-teen", "SbTeen", true).await;
    for statement in [
        "UPDATE users SET date_of_birth=current_date - interval '15 years' WHERE id='sb-teen'",
        "INSERT INTO guardian_consents(user_id) VALUES('sb-teen')",
        "INSERT INTO channel_subs(channel_id,user_id,tier,paid_through,months,stripe_subscription) VALUES('stream-owner','sb-teen',1,(date_trunc('month',now() AT TIME ZONE 'UTC')+interval '1 month') AT TIME ZONE 'UTC'-interval '1 millisecond',1,'sub_sb_teen')",
        "INSERT INTO checkout_sessions(id,user_id,kind,amount_cents,status) VALUES('cs_sb_teen','sb-teen','valor',3502,'paid')",
    ] {
        e.sql(statement).await;
    }
    let upgrade = || post(e, &teen, "/subscription/upgrade", json!({"tier": 2}));
    let upgrades = || async {
        sqlx::query_as::<_, (i16, i64)>(
            "SELECT tier,(SELECT count(*) FROM checkout_sessions WHERE user_id='sb-teen' AND kind='sub') FROM channel_subs WHERE user_id='sb-teen'",
        )
        .fetch_one(&e.app.db)
        .await
        .unwrap()
    };
    let calls = || e.fake.lock().unwrap().stripe.len();
    let before = calls();
    let (status, refused) = upgrade().await;
    assert_eq!(
        (status, refused["field"].as_str()),
        (StatusCode::BAD_REQUEST, Some("cents")),
        "one cent over: {refused}"
    );
    assert_eq!((calls(), upgrades().await), (before, (1, 0)), "not charged");
    e.sql("UPDATE checkout_sessions SET amount_cents=3501 WHERE id='cs_sb_teen'")
        .await;
    // A declined charge changes nothing, and trying again gets a fresh idempotency key.
    let key = || e.fake.lock().unwrap().keys.last().unwrap().clone();
    e.fake.lock().unwrap().decline = Some("/v1/subscriptions/sub_sb_teen".into());
    assert_ne!(upgrade().await.0, StatusCode::OK);
    assert_eq!(upgrades().await, (1, 0));
    let declined = key();
    e.fake.lock().unwrap().decline = None;
    let (status, upgraded) = upgrade().await;
    assert_eq!(status, StatusCode::OK, "{upgraded}");
    assert_ne!(key(), declined, "a new key for the retry");
    assert_eq!(upgrades().await, (2, 1));
    // Its invoice counts nothing twice, and counts it alone if Stripe's answer never arrived.
    let paid = |id: &str| {
        let mut paid = invoice(id, "sb-teen", 2, 300, "subscription_update", 60);
        paid["data"]["object"]["parent"]["subscription_details"]["subscription"] =
            json!("sub_sb_teen");
        paid
    };
    assert_eq!(event(e, paid("in_sb_teen_1")).await, StatusCode::OK);
    assert_eq!(upgrades().await, (2, 1));
    e.sql("DELETE FROM checkout_sessions WHERE user_id='sb-teen' AND kind='sub'")
        .await;
    assert_eq!(event(e, paid("in_sb_teen_2")).await, StatusCode::OK);
    assert_eq!(upgrades().await, (2, 1));

    let unbalanced: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (SELECT unit FROM ledger_entries GROUP BY unit HAVING sum(amount)<>0) u",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap();
    assert_eq!(unbalanced, 0);
    e.sql("DELETE FROM channel_emotes WHERE id='sb-emote'")
        .await;
}
