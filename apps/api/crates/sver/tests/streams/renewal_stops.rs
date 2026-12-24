//! Card subscriptions that must be possible to stop, or stop by themselves (docs/SUPPORT.md
//! "Subscriptions"), against the synthetic Stripe: a banned member cancelling, cancelling from the
//! wallet whatever state the channel is in, and the stop when the member or the streamer is
//! restricted with no end date. Each part runs in its own database. The stop runs through
//! `jobs::renewals`, as in production: a whole `jobs::tick` would use up the once-an-hour steps that
//! other tests in this binary run.
use super::Env;
use super::bans::{ban, sign_in, staff};
use super::chat::{call, person};
use super::subs::event;
use axum::http::StatusCode;
use serde_json::{Value, json};

const FOREVER: &str = "'9999-12-31 00:00:00+00'";

/// The streamer can earn, so `subscribe` and `upgrade` reach their own checks.
async fn earning(e: &Env) {
    e.sql("INSERT INTO payout_accounts(user_id,stripe_account,details_submitted,payouts_enabled) VALUES('stream-owner','acct_test_owner',true,true)").await;
}
/// Test-only: every argument is a literal written in this file.
async fn run(e: &Env, sql: String) {
    e.sql(sqlx::AssertSqlSafe(sql)).await;
}
/// A card subscription paid through now + `left`, at Stripe as `sub_{user}`.
async fn card_sub(e: &Env, channel: &str, user: &str, left: &str) {
    run(e, format!("INSERT INTO channel_subs(channel_id,user_id,tier,paid_through,months,stripe_subscription) VALUES('{channel}','{user}',1,now()+interval '{left}',2,'sub_{channel}_{user}')")).await;
}
async fn membership(e: &Env, user: &str, left: &str) {
    run(e, format!("INSERT INTO platform_subscriptions(user_id,tier,paid_through,months,stripe_subscription) VALUES('{user}',1,now()+interval '{left}',2,'plat_{user}')")).await;
}
/// `until` is SQL: a timestamp, or NULL to lift.
async fn restrict(e: &Env, user: &str, until: &str) {
    run(e, format!("INSERT INTO profiles(user_id,display_name,restricted_until) VALUES('{user}','{user}',{until}) ON CONFLICT(user_id) DO UPDATE SET restricted_until=EXCLUDED.restricted_until")).await;
}
async fn tick(e: &Env) {
    sver::jobs::renewals(&e.app).await;
}
/// (the subscription Stripe still has, renewal off, inside the paid month).
async fn state(e: &Env, channel: &str, user: &str) -> (Option<String>, bool, bool) {
    sqlx::query_as("SELECT stripe_subscription,cancel_at_period_end,paid_through>now() FROM channel_subs WHERE channel_id=$1 AND user_id=$2")
        .bind(channel).bind(user).fetch_one(&e.app.db).await.unwrap()
}
async fn plan(e: &Env, user: &str) -> (Option<String>, bool, bool) {
    sqlx::query_as("SELECT stripe_subscription,cancel_at_period_end,paid_through>now() FROM platform_subscriptions WHERE user_id=$1")
        .bind(user).fetch_one(&e.app.db).await.unwrap()
}
/// Subscriptions ended at Stripe, in order.
fn ended(e: &Env) -> Vec<String> {
    e.fake.lock().unwrap().deleted.clone()
}
/// Calls that changed something at Stripe.
fn posts(e: &Env) -> usize {
    e.fake.lock().unwrap().stripe.len()
}
/// Queued emails about a renewal, as (subject, text).
async fn mails(e: &Env, user: &str) -> Vec<(String, String)> {
    let sealed: Vec<String> =
        sqlx::query_scalar("SELECT payload FROM mail_jobs WHERE user_id=$1 ORDER BY created_at,id")
            .bind(user)
            .fetch_all(&e.app.db)
            .await
            .unwrap();
    sealed
        .iter()
        .map(|payload| {
            let mail: Value =
                serde_json::from_str(&sver::security::unseal(&e.app, "mail", payload).unwrap())
                    .unwrap();
            let text = |key: &str| mail[key].as_str().unwrap().to_owned();
            (text("subject"), text("text"))
        })
        .filter(|(subject, _)| subject.contains("renew"))
        .collect()
}
async fn post(e: &Env, token: &str, path: &str, body: Value) -> (StatusCode, Value) {
    call(e, "POST", path, Some(token), body).await
}
async fn wallet(e: &Env, token: &str) -> Vec<Value> {
    let (status, body) = call(e, "GET", "/api/me/subscriptions", Some(token), Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["subscriptions"].as_array().unwrap().clone()
}

/// A banned account can still see and stop its own charges, and nothing near those addresses.
pub async fn banned_member(e: &Env) {
    person(e, "rn-fan", "RnFan", true).await;
    let admin = staff(e, "rn-staff", "RnStaff").await;
    card_sub(e, "stream-owner", "rn-fan", "10 days").await;
    membership(e, "rn-fan", "10 days").await;
    let (status, body) = ban(e, &admin, "RnFan", json!({"reason": "Test", "hours": 24})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let fan = sign_in(e, "rn-fan").await;

    // What the wallet page reads.
    assert_eq!(wallet(e, &fan).await[0]["auto_renew"], true);
    for path in ["/api/auth/me", "/api/me/wallet", "/api/supporters"] {
        assert_eq!(
            call(e, "GET", path, Some(&fan), Value::Null).await.0,
            StatusCode::OK,
            "{path}"
        );
    }
    for path in [
        "/api/channels/streamer/subscription",
        "/api/channels/streamer/subscription/upgrade",
        "/api/channels/streamer/gifts",
        "/api/channels/streamer/chat/subscription/cancel",
        "/api/channels//subscription/cancel",
        "/api/supporters/subscribe",
        "/api/supporters/change",
        "/api/supporters/resume",
        "/api/supporters/cancel/",
    ] {
        let (status, body) = post(e, &fan, path, json!({})).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
        assert!(body.to_string().contains("banned"), "{path}: {body}");
    }

    let (status, body) = post(
        e,
        &fan,
        "/api/channels/streamer/subscription/cancel",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = post(e, &fan, "/api/supporters/cancel", Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let calls = e.fake.lock().unwrap().stripe.clone();
    for path in [
        "/v1/subscriptions/sub_stream-owner_rn-fan",
        "/v1/subscriptions/plat_rn-fan",
    ] {
        assert!(
            calls.contains(&(path.to_owned(), "cancel_at_period_end=true".to_owned())),
            "{path}: {calls:?}"
        );
    }
    assert!(state(e, "stream-owner", "rn-fan").await.1);
    assert!(plan(e, "rn-fan").await.1);
    assert_eq!(wallet(e, &fan).await[0]["auto_renew"], false);
}

/// The wallet lists and stops every card subscription that can still charge.
pub async fn from_the_wallet(e: &Env) {
    earning(e).await;
    let fan = person(e, "rn-fan", "RnFan", true).await;
    for (channel, name) in [
        ("rn-held", "RnHeld"),
        ("rn-plain", "RnPlain"),
        ("rn-blocked", "RnBlocked"),
        ("rn-blocker", "RnBlocker"),
        ("rn-renamed", "RnBefore"),
        ("rn-leaving", "RnLeaving"),
    ] {
        person(e, channel, name, true).await;
        card_sub(e, channel, "rn-fan", "10 days").await;
    }
    restrict(e, "rn-held", "now()+interval '3 days'").await;
    e.sql("INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('rn-fan','rn-blocked'),('rn-blocker','rn-fan')").await;
    e.sql("UPDATE users SET username='RnAfter' WHERE id='rn-renamed'")
        .await;
    e.sql("UPDATE users SET deleted_at=now() WHERE id='rn-leaving'")
        .await;
    // Past its paid month: Stripe is still retrying the card.
    card_sub(e, "stream-owner", "rn-fan", "-2 days").await;

    let listed = wallet(e, &fan).await;
    assert_eq!(listed.len(), 7, "{listed:?}");
    assert_eq!(
        (&listed[0]["username"], &listed[0]["lapsed"]),
        (&json!("Streamer"), &json!(true)),
        "{listed:?}"
    );
    for sub in &listed {
        let name = sub["username"].as_str().unwrap();
        assert_eq!(
            (&sub["card"], &sub["auto_renew"]),
            (&json!(true), &json!(true)),
            "{name}"
        );
        assert_eq!(
            sub["available"],
            !matches!(name, "RnHeld" | "RnLeaving"),
            "{name}"
        );
    }
    // A lapsed subscription can't be upgraded; that would revive it.
    let (status, body) = post(
        e,
        &fan,
        "/api/channels/streamer/subscription/upgrade",
        json!({"tier": 2}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(posts(e), 0);

    for sub in &listed {
        let name = sub["username"].as_str().unwrap();
        let path = format!("/api/channels/{name}/subscription/cancel");
        let (status, body) = post(e, &fan, &path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{name}: {body}");
    }
    assert_eq!(
        ended(e),
        ["sub_stream-owner_rn-fan"],
        "only ending the lapsed one stops Stripe collecting its open invoice"
    );
    assert_eq!(posts(e), 6, "the paid ones run to the end of their month");
    assert_eq!(
        state(e, "stream-owner", "rn-fan").await,
        (None, false, false)
    );
    let left = wallet(e, &fan).await;
    assert_eq!(left.len(), 6, "{left:?}");
    assert!(left.iter().all(|s| s["auto_renew"] == false), "{left:?}");
    assert_eq!(
        post(
            e,
            &fan,
            "/api/channels/streamer/subscription/cancel",
            Value::Null
        )
        .await
        .0,
        StatusCode::CONFLICT,
        "nothing left to cancel"
    );

    // The membership the same way.
    membership(e, "rn-fan", "-2 days").await;
    let (_, page) = call(e, "GET", "/api/supporters", Some(&fan), Value::Null).await;
    assert_eq!(page["mine"]["plan"], Value::Null);
    assert_eq!(page["mine"]["lapsed"]["tier"], "wolfsworn", "{page}");
    let (status, body) = post(e, &fan, "/api/supporters/cancel", Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["lapsed"], Value::Null);
    assert_eq!(ended(e).last().unwrap(), "plat_rn-fan");
    assert_eq!(plan(e, "rn-fan").await, (None, false, false));

    // An account deleted while Stripe retries its card is never charged again either.
    person(e, "rn-gone", "RnGone", true).await;
    card_sub(e, "stream-owner", "rn-gone", "-2 days").await;
    membership(e, "rn-gone", "-2 days").await;
    e.sql("UPDATE users SET deleted_at=now() WHERE id='rn-gone'")
        .await;
    tick(e).await;
    assert_eq!(ended(e)[2..], ["sub_stream-owner_rn-gone", "plat_rn-gone"]);
    assert_eq!(state(e, "stream-owner", "rn-gone").await.0, None);
    assert_eq!(plan(e, "rn-gone").await.0, None);

    // A gift or a Valor month runs past a renewal Stripe is still retrying: the month is covered,
    // but the card can still be charged, so cancelling and deleting must end these at Stripe too.
    let owing = person(e, "rn-owing", "RnOwing", true).await;
    card_sub(e, "stream-owner", "rn-owing", "20 days").await;
    card_sub(e, "rn-plain", "rn-owing", "20 days").await;
    membership(e, "rn-owing", "10 days").await;
    let calls = posts(e);
    // An upgrade's paid invoice would hide the unpaid renewal from the cancel.
    let (status, body) = post(
        e,
        &owing,
        "/api/channels/streamer/subscription/upgrade",
        json!({"tier": 2}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    for path in [
        "/api/channels/streamer/subscription/cancel",
        "/api/supporters/cancel",
    ] {
        let (status, body) = post(e, &owing, path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }
    assert_eq!(
        ended(e)[4..],
        ["sub_stream-owner_rn-owing", "plat_rn-owing"]
    );
    e.sql("UPDATE users SET deleted_at=now() WHERE id='rn-owing'")
        .await;
    tick(e).await;
    assert_eq!(ended(e)[6..], ["sub_rn-plain_rn-owing"]);
    assert_eq!(posts(e), calls);
    for channel in ["stream-owner", "rn-plain"] {
        assert_eq!(
            state(e, channel, "rn-owing").await,
            (None, false, true),
            "{channel}: the free month stays"
        );
    }
}

/// A streamer suspended with no end date: their subscribers stop paying and are told once.
pub async fn streamer(e: &Env) {
    earning(e).await;
    let mut fans = Vec::new();
    for fan in [
        "rn-paid", "rn-late", "rn-done", "rn-valor", "rn-kept", "rn-else",
    ] {
        fans.push(person(e, fan, &fan.replace('-', "_"), true).await);
    }
    person(e, "rn-other", "RnOther", true).await;
    let admin = staff(e, "rn-staff", "RnStaff").await;
    card_sub(e, "stream-owner", "rn-paid", "10 days").await;
    card_sub(e, "stream-owner", "rn-late", "-2 days").await;
    card_sub(e, "stream-owner", "rn-done", "10 days").await;
    e.sql("UPDATE channel_subs SET cancel_at_period_end=true WHERE user_id='rn-done'")
        .await;
    e.sql("INSERT INTO channel_subs(channel_id,user_id,tier,paid_through,months) VALUES('stream-owner','rn-valor',1,now()+interval '10 days',1)").await;
    // A gifted month kept by card: still in its trial at Stripe, nothing charged yet.
    card_sub(e, "stream-owner", "rn-kept", "5 days").await;
    card_sub(e, "rn-other", "rn-else", "10 days").await;
    let paid = "sub_stream-owner_rn-paid";

    // A suspension with an end date stops nothing, however long.
    restrict(e, "stream-owner", "now()+interval '300 days'").await;
    tick(e).await;
    assert_eq!((ended(e).len(), posts(e)), (0, 0));
    assert_eq!(
        state(e, "stream-owner", "rn-paid").await,
        (Some(paid.into()), false, true)
    );

    // Lifted before the next pass: nothing stops.
    restrict(e, "stream-owner", FOREVER).await;
    restrict(e, "stream-owner", "NULL").await;
    tick(e).await;
    assert_eq!((ended(e).len(), posts(e)), (0, 0));

    // No end date. Stripe refuses one, which holds up no other and is retried.
    restrict(e, "stream-owner", FOREVER).await;
    e.fake.lock().unwrap().decline = Some(format!("/v1/subscriptions/{paid}"));
    tick(e).await;
    let mut first = ended(e);
    first.sort();
    assert_eq!(
        first,
        ["sub_stream-owner_rn-kept", "sub_stream-owner_rn-late"]
    );
    assert_eq!(
        state(e, "stream-owner", "rn-paid").await,
        (Some(paid.into()), false, true)
    );
    assert!(
        mails(e, "rn-paid").await.is_empty(),
        "not told it stopped until it has"
    );
    e.fake.lock().unwrap().decline = None;
    tick(e).await;
    tick(e).await;
    assert_eq!(ended(e).len(), 3, "each once: {:?}", ended(e));
    assert_eq!(ended(e)[2], paid);
    assert_eq!(posts(e), 0);
    for (fan, inside) in [("rn-paid", true), ("rn-late", false), ("rn-kept", true)] {
        assert_eq!(
            state(e, "stream-owner", fan).await,
            (None, false, inside),
            "{fan} keeps the month they paid for"
        );
        let sent = mails(e, fan).await;
        assert_eq!(sent.len(), 1, "{fan}: {sent:?}");
        let (subject, text) = &sent[0];
        assert_eq!(subject, "Your subscription to stream-owner won't renew");
        assert!(text.contains("The channel is unavailable."), "{text}");
        assert!(text.contains("You won't be charged again."), "{text}");
        assert!(text.contains("/wallet"), "{text}");
        assert_eq!(text.contains("benefits last until"), inside, "{text}");
        for word in ["ban", "suspen", "restrict", "standing"] {
            assert!(!text.to_lowercase().contains(word), "{word}: {text}");
        }
    }
    // The one email outlives a ban, which clears a member's ordinary mail.
    let (status, body) = ban(e, &admin, "rn_late", json!({"reason": "Test", "hours": 24})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(mails(e, "rn-late").await.len(), 1);
    for fan in ["rn-done", "rn-valor", "rn-else"] {
        assert!(mails(e, fan).await.is_empty(), "{fan} had nothing to stop");
    }
    assert_eq!(
        state(e, "rn-other", "rn-else").await,
        (Some("sub_rn-other_rn-else".into()), false, true)
    );

    // A renewal Stripe had already charged as this stopped still gives its month, and turns
    // nothing back on.
    let end = chrono::Utc::now().timestamp() + 40 * 86_400;
    let renewal = |id: &str, reason: &str, subscription: &str| {
        json!({"id": format!("evt_{id}"), "type": "invoice.paid", "data": {"object": {
            "id": id, "object": "invoice", "amount_paid": 499, "billing_reason": reason,
            "lines": {"data": [{"period": {"start": end - 30 * 86_400, "end": end}}]},
            "parent": {"type": "subscription_details", "subscription_details": {
                "subscription": subscription,
                "metadata": {"sver_channel": "stream-owner", "sver_user": "rn-paid", "sver_tier": "1"}}}}}})
    };
    assert_eq!(
        event(e, renewal("in_rn_late", "subscription_cycle", paid)).await,
        StatusCode::OK
    );
    tick(e).await;
    assert_eq!(
        state(e, "stream-owner", "rn-paid").await,
        (None, false, true)
    );
    assert_eq!((ended(e).len(), mails(e, "rn-paid").await.len()), (3, 1));

    // Lifted: nothing comes back by itself; subscribing again starts when the paid month ends.
    restrict(e, "stream-owner", "NULL").await;
    tick(e).await;
    assert_eq!(posts(e), 0);
    let (status, body) = post(
        e,
        &fans[0],
        "/api/channels/streamer/subscription",
        json!({"tier": 1, "pay": "card"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let form = e.fake.lock().unwrap().stripe.last().unwrap().1.clone();
    assert!(
        form.contains(&format!("trial_end%5D={end}")),
        "no day is paid for twice: {form}"
    );
    assert_eq!(
        event(
            e,
            renewal("in_rn_again", "subscription_create", "sub_again")
        )
        .await,
        StatusCode::OK
    );
    tick(e).await;
    assert_eq!(
        state(e, "stream-owner", "rn-paid").await,
        (Some("sub_again".into()), false, true)
    );
    // Suspended again: a new subscription, so it is stopped and told again.
    restrict(e, "stream-owner", FOREVER).await;
    tick(e).await;
    assert_eq!(ended(e).last().unwrap(), "sub_again");
    assert_eq!(mails(e, "rn-paid").await.len(), 2);
}

/// A member banned for good: their channel subscriptions and membership stop, told once each.
pub async fn member(e: &Env) {
    earning(e).await;
    let admin = staff(e, "rn-staff", "RnStaff").await;
    person(e, "rn-fan", "RnFan", true).await;
    card_sub(e, "stream-owner", "rn-fan", "10 days").await;
    membership(e, "rn-fan", "10 days").await;
    let (sub, plat) = ("sub_stream-owner_rn-fan", "plat_rn-fan");
    let updated = |id: &str| {
        json!({"id": id, "type": "customer.subscription.updated", "data": {"object": {
            "id": plat, "status": "active", "cancel_at_period_end": false}}})
    };

    // A ban with an end date stops nothing.
    let (status, body) = ban(
        e,
        &admin,
        "RnFan",
        json!({"reason": "Test", "hours": 8_760}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    tick(e).await;
    assert_eq!((ended(e).len(), posts(e)), (0, 0));
    let lift = |id: &str| format!("/api/admin/bans/{id}/lift");
    let note = json!({"staff_note": "Test"});
    let (status, _) = post(e, &admin, &lift(body["id"].as_str().unwrap()), note.clone()).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = ban(e, &admin, "RnFan", json!({"reason": "Test"})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    tick(e).await;
    tick(e).await;
    assert_eq!(ended(e), [sub]);
    assert_eq!(posts(e), 1, "the membership runs to the end of its month");
    assert_eq!(
        state(e, "stream-owner", "rn-fan").await,
        (None, false, true)
    );
    assert_eq!(plan(e, "rn-fan").await, (Some(plat.into()), true, true));
    let sent = mails(e, "rn-fan").await;
    let mut subjects: Vec<_> = sent.iter().map(|m| m.0.as_str()).collect();
    subjects.sort();
    assert_eq!(
        subjects,
        [
            "Your Wolfsworn membership won't renew",
            "Your subscription to Streamer won't renew"
        ]
    );
    for (_, text) in &sent {
        assert!(text.contains("/settings/standing"), "{text}");
        assert!(text.contains("You won't be charged again."), "{text}");
        assert!(text.contains("benefits last until"), "{text}");
        assert!(!text.contains("unavailable"), "{text}");
    }
    // A late "still renewing" event from Stripe: stopped again, not told again.
    assert_eq!(event(e, updated("evt_rn_stale")).await, StatusCode::OK);
    tick(e).await;
    tick(e).await;
    assert_eq!(posts(e), 2);
    assert!(plan(e, "rn-fan").await.1);
    assert_eq!(mails(e, "rn-fan").await.len(), 2);

    // Lifted: nothing comes back by itself; the member turns the membership back on, and it stays.
    let (status, _) = post(e, &admin, &lift(body["id"].as_str().unwrap()), note).await;
    assert_eq!(status, StatusCode::OK);
    tick(e).await;
    assert!(plan(e, "rn-fan").await.1);
    let fan = sign_in(e, "rn-fan").await;
    let (status, body) = post(e, &fan, "/api/supporters/resume", Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    tick(e).await;
    assert!(!plan(e, "rn-fan").await.1);

    // Restricted until further review without a ban: stopped and told, and nothing that renews can
    // be started or turned back on.
    restrict(e, "rn-fan", FOREVER).await;
    tick(e).await;
    assert!(plan(e, "rn-fan").await.1);
    assert_eq!(mails(e, "rn-fan").await.len(), 3);
    let before = posts(e);
    for (path, body) in [
        ("/api/supporters/resume", Value::Null),
        ("/api/supporters/change", json!({"tier": "greycloak"})),
        ("/api/supporters/subscribe", json!({"tier": "wolfsworn"})),
        (
            "/api/channels/streamer/subscription",
            json!({"tier": 1, "pay": "card"}),
        ),
    ] {
        let (status, body) = post(e, &fan, path, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
    }
    assert_eq!(posts(e), before);
    // So neither the wallet nor the three-day reminder offers it, until the restriction is lifted.
    e.sql("UPDATE channel_subs SET paid_through=now()+interval '60 hours' WHERE user_id='rn-fan'")
        .await;
    for (until, reminders) in [(FOREVER, 0), ("NULL", 1)] {
        restrict(e, "rn-fan", until).await;
        let blocked = json!(reminders == 0);
        let (_, body) = call(e, "GET", "/api/me/subscriptions", Some(&fan), Value::Null).await;
        assert_eq!(body["renewal_blocked"], blocked, "{body}");
        let (_, body) = call(e, "GET", "/api/supporters", Some(&fan), Value::Null).await;
        assert_eq!(body["mine"]["renewal_blocked"], blocked, "{body}");
        sver::subs::remind(&e.app).await.unwrap();
        let sent: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM notifications WHERE user_id='rn-fan' AND kind='sub_ending'",
        )
        .fetch_one(&e.app.db)
        .await
        .unwrap();
        assert_eq!(sent, reminders, "{until}");
    }

    // Renewals a deletion stopped don't come back with the account while it is restricted, and one
    // past its month ends at once.
    person(e, "rn-back", "RnBack", true).await;
    card_sub(e, "stream-owner", "rn-back", "10 days").await;
    membership(e, "rn-back", "10 days").await;
    e.sql("UPDATE users SET deleted_at=now() WHERE id='rn-back'")
        .await;
    tick(e).await;
    assert_eq!(posts(e), before + 2);
    e.sql("UPDATE users SET deleted_at=NULL WHERE id='rn-back'")
        .await;
    restrict(e, "rn-back", FOREVER).await;
    tick(e).await;
    let calls = e.fake.lock().unwrap().stripe[before..].to_vec();
    assert!(
        calls
            .iter()
            .all(|(_, form)| form == "cancel_at_period_end=true"),
        "{calls:?}"
    );
    assert_eq!(state(e, "stream-owner", "rn-back").await.0, None);
    assert!(plan(e, "rn-back").await.1);
    assert_eq!(mails(e, "rn-back").await.len(), 2);
    restrict(e, "rn-back", "NULL").await;
    tick(e).await;
    assert!(plan(e, "rn-back").await.1, "lifting brings nothing back");

    person(e, "rn-late", "RnLate", true).await;
    membership(e, "rn-late", "-2 days").await;
    restrict(e, "rn-late", FOREVER).await;
    tick(e).await;
    tick(e).await;
    assert_eq!(ended(e).last().unwrap(), "plat_rn-late");
    assert_eq!(ended(e).iter().filter(|s| *s == "plat_rn-late").count(), 1);
    assert_eq!(plan(e, "rn-late").await, (None, false, false));
    let sent = mails(e, "rn-late").await;
    assert_eq!(sent.len(), 1);
    assert!(sent[0].1.contains("The month you paid for has ended."));
}
