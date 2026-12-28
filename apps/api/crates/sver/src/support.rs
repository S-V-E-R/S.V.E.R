//! Module 6 Support, part 1 (docs/SUPPORT.md): payout setup on Stripe Connect Express, Purchased
//! Valor by Stripe Checkout, and the Stripe webhook that turns payments, refunds and disputes into
//! ledger entries. Tributes are chat messages (chat::send_from) that spend Valor.
use crate::{
    App, auth, ledger,
    profiles::{self, Fail, Res},
    security as sec, stripe,
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::HeaderMap,
    routing::{get, post},
};
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;

/// (price in cents, Valor): docs/SUPPORT.md "Purchased Valor".
pub const PACKS: [(i64, i64); 7] = [
    (99, 100),
    (199, 200),
    (499, 525),
    (999, 1_075),
    (1_999, 2_200),
    (4_999, 5_600),
    (9_999, 11_500),
];
/// Purchases by an account aged 13 to 17 are capped at $50 a calendar month.
pub(crate) const MINOR_CAP_CENTS: i64 = 5_000;

/// Age in whole years from the date of birth; None when it isn't on file.
pub(crate) async fn age(db: &mut PgConnection, user: &str) -> Res<Option<i32>> {
    Ok(sqlx::query_scalar(
        "SELECT date_part('year', age(date_of_birth))::int FROM users WHERE id=$1",
    )
    .bind(user)
    .fetch_one(db)
    .await?)
}

/// Whether a suspension or restriction is running: nothing new is earned until it ends.
pub(crate) async fn restricted(db: &mut PgConnection, user: &str) -> Res<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM profiles WHERE user_id=$1 AND restricted_until>now())",
    )
    .bind(user)
    .fetch_one(db)
    .await?)
}
/// Whether a restriction with no end date is running (a ban for good, or a restriction until
/// further review): no card subscription renews from or to the account while it does.
pub(crate) async fn restricted_for_good(db: &mut PgConnection, user: &str) -> Res<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM profiles WHERE user_id=$1 AND restricted_until>=$2)",
    )
    .bind(user)
    .bind(crate::safety::indefinite())
    .fetch_one(db)
    .await?)
}
/// Refuses a renewal that `stop_restricted` (subs.rs, supporters.rs) would stop straight away.
pub(crate) async fn ensure_can_renew(db: &mut PgConnection, user: &str) -> Res<()> {
    if restricted_for_good(db, user).await? {
        return Err(Fail::denied(
            "A card subscription can't renew while your account is restricted. See Settings, Account standing.",
        ));
    }
    Ok(())
}
/// Why a restricted member's own subscriptions stop, without saying what the restriction is for.
pub(crate) fn standing_reason(app: &App) -> String {
    format!(
        "This follows a change to your account standing: see {}/settings/standing.",
        app.config.origin
    )
}
/// The one email about a card subscription that `stop_restricted` stopped. Nothing queues it again,
/// so it is mail that a ban or a password change doesn't clear and that is retried for a week.
pub(crate) async fn stopped_notice(
    app: &App,
    tx: &mut PgConnection,
    user: &str,
    what: &str,
    why: &str,
    paid_through: chrono::DateTime<chrono::Utc>,
) -> Res<()> {
    let last = if paid_through > chrono::Utc::now() {
        format!(
            "Your benefits last until {}.",
            paid_through.format("%B %-d, %Y")
        )
    } else {
        "The month you paid for has ended.".to_owned()
    };
    let subject = format!("{what} won't renew");
    let body = format!(
        "{subject}. {why}\n\nYou won't be charged again. {last}\n\nYour subscriptions are listed at {}/wallet.",
        app.config.origin
    );
    let email: Option<String> = sqlx::query_scalar(
        "SELECT email FROM users WHERE id=$1 AND email_verified AND deleted_at IS NULL",
    )
    .bind(user)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(email) = email {
        crate::jobs::queue_address(app, tx, Some(user), &email, &subject, &body).await?;
    }
    Ok(())
}
/// Who can earn: verified, authenticator 2FA, Stripe onboarding finished, and
/// not restricted.
pub async fn can_earn(db: &mut PgConnection, owner: &str) -> Res<bool> {
    if restricted(db, owner).await? {
        return Ok(false);
    }
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM payout_accounts p JOIN users u ON u.id=p.user_id WHERE p.user_id=$1 AND p.details_submitted AND u.email_verified AND u.mfa_enabled AND u.deleted_at IS NULL)")
        .bind(owner).fetch_one(db).await?)
}

// ---- Wallet and Valor packs ----

/// What an account spends this calendar month (UTC), for the under-18 cap: checkouts (open ones
/// too, since they expire after 30 minutes, so two tabs can't pass the cap), renewals already
/// charged, renewals of card subscriptions still due before the month ends, so a purchase can't
/// leave a later renewal over the cap, and App Store and Google Play packs (with purchases the
/// pre-check let through in the last 30 minutes, like open checkouts).
pub(crate) async fn month_cents(db: &mut PgConnection, user: &str) -> Res<i64> {
    Ok(sqlx::query_scalar("WITH m AS (SELECT date_trunc('month', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC' AS start) SELECT ( \
        (SELECT COALESCE(sum(amount_cents),0) FROM checkout_sessions, m WHERE user_id=$1 AND status IN ('open','paid') AND created_at>=m.start) \
        + (SELECT COALESCE(sum(amount_cents),0) FROM sub_invoices, m WHERE user_id=$1 AND renewal AND created_at>=m.start) \
        + (SELECT COALESCE(sum(amount_cents),0) FROM platform_invoices, m WHERE user_id=$1 AND renewal AND created_at>=m.start) \
        + (SELECT COALESCE(sum(($2::bigint[])[tier]),0) FROM channel_subs, m WHERE user_id=$1 AND stripe_subscription IS NOT NULL AND NOT cancel_at_period_end AND paid_through>=now() AND paid_through<m.start+interval '1 month') \
        + (SELECT COALESCE(sum(($3::bigint[])[coalesce(pending_tier,tier)]),0) FROM platform_subscriptions, m WHERE user_id=$1 AND stripe_subscription IS NOT NULL AND NOT cancel_at_period_end AND paid_through>=now() AND paid_through<m.start+interval '1 month')         + (SELECT COALESCE(sum(cents),0) FROM store_purchases, m WHERE user_id=$1 AND created_at>=m.start)         + (SELECT COALESCE(sum(cents),0) FROM store_intents, m WHERE user_id=$1 AND created_at>=m.start AND created_at>now()-interval '30 minutes') \
        )::bigint")
        .bind(user).bind(&crate::subs::PRICES[..]).bind(&crate::supporters::PRICES[..]).fetch_one(db).await?)
}

/// Credits the buyer's paid checkouts by asking Stripe directly, so a late or failed webhook
/// never leaves a buyer waiting. Posting is idempotent by session, so this and the webhook can't
/// both credit. Stripe errors are ignored here; the webhook remains the other path.
async fn reconcile(app: &App, user: &str) -> Res<()> {
    let open: Vec<String> = sqlx::query_scalar("SELECT id FROM checkout_sessions WHERE user_id=$1 AND status='open' AND created_at>now()-interval '1 day' ORDER BY created_at DESC LIMIT 5")
        .bind(user).fetch_all(&app.db).await?;
    for id in open {
        let Ok(session) = stripe::get(
            &app.http,
            &app.config.stripe,
            &format!("checkout/sessions/{id}"),
        )
        .await
        else {
            continue;
        };
        let mut tx = app.db.begin().await?;
        match (
            session["status"].as_str(),
            session["payment_status"].as_str(),
        ) {
            (_, Some("paid" | "no_payment_required")) => paid(app, &mut tx, &session).await?,
            (Some("expired"), _) => {
                process(app, &mut tx, "checkout.session.expired", &session).await?
            }
            _ => continue,
        }
        tx.commit().await?;
    }
    Ok(())
}

pub async fn wallet(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    reconcile(&app, &user.id).await?;
    let mut db = app.db.acquire().await?;
    let valor = ledger::balance(&mut db, &format!("valor:{}", user.id), "valor").await?;
    let minor = age(&mut db, &user.id).await?.is_none_or(|a| a < 18);
    let guardian: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM guardian_consents WHERE user_id=$1)")
            .bind(&user.id)
            .fetch_one(&mut *db)
            .await?;
    let spent = month_cents(&mut db, &user.id).await?;
    let allow_gifts: bool = sqlx::query_scalar("SELECT allow_gifts FROM users WHERE id=$1")
        .bind(&user.id)
        .fetch_one(&mut *db)
        .await?;
    Ok(Json(json!({
        "valor": valor,
        "locked": valor < 0,
        "available": app.config.stripe.available(),
        "packs": PACKS.iter().map(|(cents, valor)| json!({"cents":cents,"valor":valor})).collect::<Vec<_>>(),
        "minor": minor,
        "guardian_confirmed": guardian,
        "allow_gifts": allow_gifts,
        "month_cents": if minor { Some(spent) } else { None },
        "cap_cents": if minor { Some(MINOR_CAP_CENTS) } else { None },
        "store": crate::app_store::catalog(&app.config.app_store),
    })))
}

/// Card purchases by an account aged 13 to 17 need a guardian's one-time confirmation and stay
/// under the monthly cap. An account with no date of birth on file (some imported accounts) is
/// treated the same way, as everywhere else on the site where age matters. The caller holds the
/// buyer's checkout lock.
pub(crate) async fn card_gate(
    tx: &mut PgConnection,
    user: &str,
    cents: i64,
    consent: bool,
) -> Res<()> {
    match age(tx, user).await? {
        Some(a) if a >= 18 => return Ok(()),
        Some(a) if a < 13 => {
            return Err(Fail::denied("You can't make purchases on this account."));
        }
        // 13 to 17, or not on file.
        _ => {}
    }
    let confirmed: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM guardian_consents WHERE user_id=$1)")
            .bind(user)
            .fetch_one(&mut *tx)
            .await?;
    if !confirmed && !consent {
        return Err(Fail::field(
            "guardian_consent",
            "A parent or guardian must confirm they are the cardholder and consent to this purchase.",
        ));
    }
    if month_cents(tx, user).await? + cents > MINOR_CAP_CENTS {
        return Err(Fail::field(
            "cents",
            "Accounts under 18 can spend up to $50 a month. Choose a smaller purchase or wait until next month.",
        ));
    }
    sqlx::query("INSERT INTO guardian_consents(user_id) VALUES($1) ON CONFLICT DO NOTHING")
        .bind(user)
        .execute(tx)
        .await?;
    Ok(())
}

#[derive(Deserialize)]
pub struct Buy {
    cents: i64,
    #[serde(default)]
    guardian_consent: bool,
}
/// Starts a Stripe Checkout for one Valor pack. Valor is credited only by the webhook.
pub async fn checkout(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Buy>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::ensure_verified(&user, "Verify your email address to buy Valor.")?;
    crate::switches::guard(&mut *app.db.acquire().await?, "purchases").await?;
    let Some(&(cents, valor)) = PACKS.iter().find(|p| p.0 == input.cents) else {
        return Err(Fail::field("cents", "Choose one of the Valor packs."));
    };
    sec::reserve(&app, vec![format!("valor-checkout:{}", user.id)], 10, 3600).await?;
    let mut tx = app.db.begin().await?;
    // One checkout at a time per buyer, so concurrent tabs can't slip past the monthly cap.
    ledger::lock(&mut tx, &format!("checkout:{}", user.id)).await?;
    card_gate(&mut tx, &user.id, cents, input.guardian_consent).await?;
    let origin = &app.config.origin;
    let expires = chrono::Utc::now().timestamp() + 31 * 60;
    let session = stripe::post(
        &app.http,
        &app.config.stripe,
        "checkout/sessions",
        &[
            ("mode", "payment".into()),
            ("line_items[0][quantity]", "1".into()),
            ("line_items[0][price_data][currency]", "usd".into()),
            ("line_items[0][price_data][unit_amount]", cents.to_string()),
            (
                "line_items[0][price_data][product_data][name]",
                format!("{valor} Valor"),
            ),
            ("client_reference_id", user.id.clone()),
            ("metadata[sver_kind]", "valor".into()),
            ("payment_intent_data[metadata][sver_user]", user.id.clone()),
            ("expires_at", expires.to_string()),
            ("success_url", format!("{origin}/wallet?checkout=done")),
            ("cancel_url", format!("{origin}/wallet")),
        ],
        Some(&format!("valor-checkout-{}", profiles::new_id())),
    )
    .await?;
    let (Some(id), Some(url)) = (session["id"].as_str(), session["url"].as_str()) else {
        return Err(Fail::unavailable("Stripe sent an unexpected response."));
    };
    sqlx::query("INSERT INTO checkout_sessions(id,user_id,kind,amount_cents,valor) VALUES($1,$2,'valor',$3,$4)")
        .bind(id).bind(&user.id).bind(cents as i32).bind(valor as i32)
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"url": url})))
}

// ---- Payout setup (Stripe Connect Express) ----

#[derive(sqlx::FromRow)]
struct Account {
    stripe_account: String,
    guardian: bool,
    details_submitted: bool,
    payouts_enabled: bool,
    requirements: Value,
}
async fn account(db: &mut PgConnection, user: &str) -> Res<Option<Account>> {
    Ok(sqlx::query_as("SELECT stripe_account,guardian,details_submitted,payouts_enabled,requirements FROM payout_accounts WHERE user_id=$1")
        .bind(user).fetch_optional(db).await?)
}
/// Copies a Stripe Account object's onboarding state (from a webhook or a direct read).
async fn sync_account(db: &mut PgConnection, object: &Value) -> Res<()> {
    sqlx::query("UPDATE payout_accounts SET details_submitted=$2,payouts_enabled=$3,requirements=$4,updated_at=now() WHERE stripe_account=$1")
        .bind(object["id"].as_str().unwrap_or_default())
        .bind(object["details_submitted"].as_bool().unwrap_or(false))
        .bind(object["payouts_enabled"].as_bool().unwrap_or(false))
        .bind(match &object["requirements"]["currently_due"] {
            Value::Array(due) => Value::Array(due.clone()),
            _ => json!([]),
        })
        .execute(db).await?;
    Ok(())
}

pub async fn payouts(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let mut current = account(&mut db, &user.id).await?;
    // Returning from onboarding: read the account now instead of waiting for the webhook.
    if let Some(a) = current.as_ref().filter(|a| !a.payouts_enabled)
        && let Ok(object) = stripe::get(
            &app.http,
            &app.config.stripe,
            &format!("accounts/{}", a.stripe_account),
        )
        .await
    {
        sync_account(&mut db, &object).await?;
        current = account(&mut db, &user.id).await?;
    }
    let age = age(&mut db, &user.id).await?;
    let earnings = ledger::balance(&mut db, &format!("usd:earnings:{}", user.id), "usd").await?;
    Ok(Json(json!({
        "available": app.config.stripe.available(),
        "requirements": {
            "email_verified": user.email_verified,
            "mfa_enabled": user.mfa_enabled,
            "age_ok": age.is_some_and(|a| a >= 13),
        },
        "guardian": age.is_some_and(|a| a < 18),
        "account": current.map(|a| json!({
            "guardian": a.guardian,
            "details_submitted": a.details_submitted,
            "payouts_enabled": a.payouts_enabled,
            "requirements": a.requirements,
        })),
        "can_earn": can_earn(&mut db, &user.id).await?,
        // Tenths of a cent; rounded down only at payout.
        "earnings_tenths": earnings,
    })))
}

#[derive(Deserialize)]
pub struct Proof {
    code: String,
}
/// Creates the Express account on first use, then returns a Stripe-hosted link: onboarding until
/// it's finished, the Express dashboard after. A guardian onboards for a creator aged 13 to 17.
/// Both links can change where the money goes, so this needs a recent sign-in and a fresh code.
pub async fn payout_setup(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Proof>,
) -> Res<Json<Value>> {
    if input.code.len() > 64 {
        return Err(Fail::bad("Invalid authenticator/recovery code."));
    }
    let (tx, user, _) = auth::sensitive(&app, &jar, &input.code).await?;
    // The code is spent, and nothing stays locked while Stripe answers.
    tx.commit().await?;
    profiles::ensure_verified(&user, "Verify your email address to set up payouts.")?;
    if !user.mfa_enabled {
        return Err(Fail::denied(
            "Turn on authenticator two-factor authentication to set up payouts.",
        ));
    }
    sec::reserve(&app, vec![format!("payout-setup:{}", user.id)], 20, 3600).await?;
    let mut db = app.db.acquire().await?;
    let guardian = match age(&mut db, &user.id).await? {
        Some(a) if a >= 18 => false,
        Some(a) if a >= 13 => true,
        _ => {
            return Err(Fail::denied(
                "Payouts need a date of birth showing you're 13 or older.",
            ));
        }
    };
    let existing = account(&mut db, &user.id).await?;
    if let Some(a) = existing.as_ref().filter(|a| a.details_submitted) {
        let link = stripe::post(
            &app.http,
            &app.config.stripe,
            &format!("accounts/{}/login_links", a.stripe_account),
            &[],
            None,
        )
        .await?;
        return Ok(Json(json!({"url": link["url"]})));
    }
    let stripe_account = match existing {
        Some(a) => a.stripe_account,
        None => {
            // The idempotency key makes a double click create one account, not two.
            let created = stripe::post(
                &app.http,
                &app.config.stripe,
                "accounts",
                &[
                    ("type", "express".into()),
                    ("capabilities[transfers][requested]", "true".into()),
                    ("business_type", "individual".into()),
                    ("metadata[sver_user]", user.id.clone()),
                    ("metadata[guardian]", guardian.to_string()),
                    (
                        "business_profile[url]",
                        format!("{}/{}", app.config.origin, user.username),
                    ),
                ],
                Some(&format!("sver-payout-account-{}", user.id)),
            )
            .await?;
            let Some(id) = created["id"].as_str() else {
                return Err(Fail::unavailable("Stripe sent an unexpected response."));
            };
            sqlx::query("INSERT INTO payout_accounts(user_id,stripe_account,guardian) VALUES($1,$2,$3) ON CONFLICT(user_id) DO NOTHING")
                .bind(&user.id).bind(id).bind(guardian).execute(&mut *db).await?;
            account(&mut db, &user.id)
                .await?
                .ok_or_else(Fail::internal)?
                .stripe_account
        }
    };
    let origin = &app.config.origin;
    let link = stripe::post(
        &app.http,
        &app.config.stripe,
        "account_links",
        &[
            ("account", stripe_account),
            ("type", "account_onboarding".into()),
            ("refresh_url", format!("{origin}/studio/payouts")),
            ("return_url", format!("{origin}/studio/payouts?returned=1")),
        ],
        None,
    )
    .await?;
    Ok(Json(json!({"url": link["url"]})))
}

// ---- Webhook ----

/// Stripe's webhook endpoint (exempt from the Origin check; the signature is the authority).
/// An event's ID is recorded first, then it is processed once, in the same transaction that marks it
/// done. Its body is never stored: it can hold the payer's name, email and billing address.
/// A failure returns 503 so Stripe retries, which also covers out-of-order events.
pub async fn webhook(State(app): State<App>, headers: HeaderMap, body: Bytes) -> Res<Json<Value>> {
    let signature = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let now = chrono::Utc::now().timestamp();
    // Comma-separated: the platform endpoint and the Connect endpoint have separate secrets.
    if !app
        .config
        .stripe
        .webhook_secret
        .split(',')
        .any(|secret| stripe::verify(secret.trim(), signature, &body, now))
    {
        return Err(Fail::bad("Invalid signature."));
    }
    let event: Value = serde_json::from_slice(&body).map_err(|_| Fail::bad("Invalid event."))?;
    let (Some(id), Some(kind)) = (event["id"].as_str(), event["type"].as_str()) else {
        return Err(Fail::bad("Invalid event."));
    };
    sqlx::query("INSERT INTO stripe_events(id,type) VALUES($1,$2) ON CONFLICT(id) DO NOTHING")
        .bind(id)
        .bind(kind)
        .execute(&app.db)
        .await?;
    let mut tx = app.db.begin().await?;
    let done: Option<bool> = sqlx::query_scalar(
        "SELECT processed_at IS NOT NULL FROM stripe_events WHERE id=$1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if done != Some(false) {
        return Ok(Json(json!({"received": true})));
    }
    // An event from a creator's connected account may only report that account's status: its
    // invoices, charges and subscriptions are not the platform's, whatever their metadata says.
    let outcome = if event["account"].is_string() && kind != "account.updated" {
        Ok(())
    } else {
        process(&app, &mut tx, kind, &event["data"]["object"]).await
    };
    match outcome {
        Ok(()) => {
            sqlx::query("UPDATE stripe_events SET processed_at=now(),error=NULL WHERE id=$1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            Ok(Json(json!({"received": true})))
        }
        Err(error) => {
            drop(tx);
            sqlx::query("UPDATE stripe_events SET error=$2 WHERE id=$1")
                .bind(id)
                .bind(error.message.as_ref())
                .execute(&app.db)
                .await?;
            eprintln!("stripe_event=failed type={kind}");
            Err(Fail::unavailable("Event not processed yet."))
        }
    }
}

async fn process(app: &App, tx: &mut PgConnection, kind: &str, object: &Value) -> Res<()> {
    match kind {
        // A subscription that starts with a free trial (keeping a gifted month) needs no payment.
        "checkout.session.completed" | "checkout.session.async_payment_succeeded"
            if matches!(
                object["payment_status"].as_str(),
                Some("paid" | "no_payment_required")
            ) =>
        {
            paid(app, tx, object).await
        }
        "checkout.session.expired" => {
            sqlx::query(
                "UPDATE checkout_sessions SET status='expired' WHERE id=$1 AND status='open'",
            )
            .bind(object["id"].as_str().unwrap_or_default())
            .execute(tx)
            .await?;
            Ok(())
        }
        "charge.refunded" => refunded(app, tx, object).await,
        // An inquiry (`warning_*`) takes no money, so it reverses nothing; if it becomes a
        // chargeback, Stripe withdraws the funds and says so. Posting is once per dispute.
        "charge.dispute.created" | "charge.dispute.updated" | "charge.dispute.funds_withdrawn"
            if object["status"]
                .as_str()
                .is_some_and(|s| !s.starts_with("warning_") && !matches!(s, "won" | "lost")) =>
        {
            disputed(app, tx, object, false).await
        }
        // `warning_closed` posts back a reversal made for an inquiry before inquiries were skipped.
        "charge.dispute.closed"
            if matches!(object["status"].as_str(), Some("won" | "warning_closed")) =>
        {
            disputed(app, tx, object, true).await
        }
        "account.updated" => sync_account(tx, object).await,
        "invoice.paid" => {
            crate::subs::invoice_paid(app, tx, object).await?;
            crate::supporters::invoice_paid(app, tx, object).await
        }
        "customer.subscription.updated" | "customer.subscription.deleted" => {
            crate::subs::subscription_changed(tx, kind, object).await?;
            crate::supporters::subscription_changed(tx, kind, object).await
        }
        // A lost dispute takes back what the payment bought: a subscription month, a Wall tile, an
        // ad campaign, a Founder spot.
        "charge.dispute.closed" if object["status"] == "lost" => {
            match object["payment_intent"].as_str() {
                Some(intent) => {
                    crate::seats::taken_back(tx, intent).await?;
                    crate::adnet::taken_back(tx, intent).await?;
                    crate::subs::refunded_in_full(app, tx, intent).await?;
                    crate::supporters::reversed(app, tx, intent, "Payment lost to a dispute").await
                }
                None => Ok(()),
            }
        }
        _ => Ok(()),
    }
}

/// One balanced ledger movement: `debit` gains `amount`, `credit` loses it, in `unit`.
pub(crate) type Pair = (String, String, &'static str, i64);

/// A card payment: cash in, and each streamer's share (tenths of a cent) owed by the platform.
pub(crate) fn share_pairs(cents: i64, shares: &[(String, i64)]) -> Vec<Pair> {
    let mut pairs = vec![("usd:stripe".into(), "usd:sales".into(), "usd", cents * 10)];
    for (member, share) in shares {
        pairs.push((
            format!("usd:earnings:{member}"),
            "usd:platform".into(),
            "usd",
            *share,
        ));
    }
    pairs
}
pub(crate) fn card_pairs(channel: &str, cents: i64, share: i64) -> Vec<Pair> {
    share_pairs(cents, &[(channel.to_string(), share)])
}
/// `total` split equally among `members` (merged co-streams); the remainder goes to the first, so
/// the split is exact.
pub(crate) fn split_equally(members: &[String], total: i64) -> Vec<(String, i64)> {
    let each = total / members.len().max(1) as i64;
    let rest = total - each * members.len() as i64;
    members
        .iter()
        .enumerate()
        .map(|(i, m)| (m.clone(), if i == 0 { each + rest } else { each }))
        .collect()
}
/// Stored shares: [[member, tenths], ...].
pub(crate) fn shares_from(value: &Value) -> Option<Vec<(String, i64)>> {
    value.as_array().map(|items| {
        items
            .iter()
            .filter_map(|i| Some((i[0].as_str()?.to_string(), i[1].as_i64()?)))
            .collect()
    })
}
/// What a paid checkout posted at full value.
fn checkout_pairs(
    kind: &str,
    user: Option<&str>,
    cents: i64,
    valor: i64,
    detail: &Value,
) -> Vec<Pair> {
    match kind {
        "gift" => match shares_from(&detail["shares"]) {
            Some(shares) => share_pairs(cents, &shares),
            None => card_pairs(
                detail["channel"].as_str().unwrap_or_default(),
                cents,
                detail["share_tenths"].as_i64().unwrap_or(0),
            ),
        },
        // A Wall seat is S.V.E.R's own sale; no creator share (docs/WALL.md).
        "wall" => vec![("usd:stripe".into(), "usd:wall".into(), "usd", cents * 10)],
        // An ad campaign is prepaid; verified impressions move it on (docs/ADVERTISERS.md).
        "ad" => vec![(
            "usd:stripe".into(),
            format!(
                "usd:ads:prepaid:{}",
                detail["campaign"].as_str().unwrap_or_default()
            ),
            "usd",
            cents * 10,
        )],
        _ => vec![
            (
                format!("valor:{}", user.unwrap_or("unclaimed")),
                "valor:issued".into(),
                "valor",
                valor,
            ),
            ("usd:stripe".into(), "usd:sales".into(), "usd", cents * 10),
        ],
    }
}
/// Posts `pairs` with each amount passed through `scale` (a refund or dispute share, negated to
/// reverse). Returns false when `reference` was already posted.
pub(crate) async fn post_pairs(
    tx: &mut PgConnection,
    kind: &str,
    reference: &str,
    detail: Value,
    pairs: &[Pair],
    scale: impl Fn(i64) -> i64,
) -> Res<bool> {
    let mut entries = Vec::new();
    for (debit, credit, unit, amount) in pairs {
        let amount = scale(*amount);
        entries.push((debit.as_str(), *unit, amount));
        entries.push((credit.as_str(), *unit, -amount));
    }
    ledger::post(tx, kind, reference, detail, &entries).await
}

/// A checkout row: buyer, cents, Valor, kind, detail and status.
type CheckoutRow = (Option<String>, i32, Option<i32>, String, Value, String);

/// A paid checkout: a Valor pack credits the buyer and a gift grants its recipients. A card
/// subscription is credited by its invoices instead (subs::invoice_paid).
async fn paid(app: &App, tx: &mut PgConnection, object: &Value) -> Res<()> {
    let id = object["id"].as_str().unwrap_or_default();
    let row: Option<CheckoutRow> = sqlx::query_as(
        "SELECT user_id,amount_cents,valor,kind,detail,status FROM checkout_sessions WHERE id=$1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    // Not one of ours (another integration on the same Stripe account), or already handled.
    let Some((user, cents, valor, kind, mut detail, status)) = row else {
        return Ok(());
    };
    if status == "paid" {
        return Ok(());
    }
    let subscription = matches!(kind.as_str(), "sub" | "platform");
    if !subscription && object["payment_status"] != "paid" {
        return Ok(());
    }
    if !subscription && object["amount_total"].as_i64() != Some(cents.into()) {
        return Err(Fail::bad("Checkout amount doesn't match."));
    }
    let intent = object["payment_intent"].as_str();
    sqlx::query("UPDATE checkout_sessions SET status='paid',payment_intent=$2 WHERE id=$1")
        .bind(id)
        .bind(intent)
        .execute(&mut *tx)
        .await?;
    // A card subscription is credited by its invoices instead.
    if subscription {
        return Ok(());
    }
    if kind == "gift" {
        crate::subs::grant_gifts(tx, &detail).await?;
        // Shares were set as Checkout opened. A streamer restricted since then earns nothing from
        // the gift, and the stored share says so, so a refund takes nothing from them.
        if let Some(mut shares) = shares_from(&detail["shares"]) {
            for (member, share) in &mut shares {
                if restricted(tx, member).await? {
                    *share = 0;
                }
            }
            detail["share_tenths"] = json!(shares.iter().map(|s| s.1).sum::<i64>());
            detail["shares"] = shares.iter().map(|(m, s)| json!([m, s])).collect();
            sqlx::query("UPDATE checkout_sessions SET detail=$2 WHERE id=$1")
                .bind(id)
                .bind(&detail)
                .execute(&mut *tx)
                .await?;
        }
        // Faction influence counts a gifter watching as Checkout opened (docs/FACTIONS.md).
        if let Some(gifter) = &user {
            let watched: Vec<String> =
                serde_json::from_value(detail["watched"].clone()).unwrap_or_default();
            let settled = format!("checkout:{id}");
            crate::factions::support(app, tx, &watched, gifter, &settled).await?;
        }
    }
    if kind == "wall" {
        crate::seats::paid(tx, id, &detail, intent).await?;
    }
    if kind == "ad" {
        crate::adnet::paid(tx, id, &detail, intent).await?;
    }
    let cents = i64::from(cents);
    let pairs = checkout_pairs(
        &kind,
        user.as_deref(),
        cents,
        valor.unwrap_or(0).into(),
        &detail,
    );
    post_pairs(
        tx,
        match kind.as_str() {
            "gift" => "gift_purchase",
            "wall" => "wall_purchase",
            "ad" => "ad_purchase",
            _ => "valor_purchase",
        },
        &format!("checkout:{id}"),
        json!({"session": id, "payment_intent": intent, "user": user, "cents": cents}),
        &pairs,
        |amount| amount,
    )
    .await?;
    Ok(())
}

/// The credited payment behind a charge: its intent, cents and the pairs it posted. An unknown
/// payment of ours (by its metadata) waits for the checkout event; anything else isn't ours.
async fn payment_of(
    app: &App,
    tx: &mut PgConnection,
    object: &Value,
) -> Res<Option<(String, i64, Vec<Pair>)>> {
    let Some(intent) = object["payment_intent"].as_str() else {
        return Ok(None);
    };
    // The Valor wallet comes from the ledger: the checkout forgets its buyer once they are erased.
    let checkout: Option<CheckoutRow> = sqlx::query_as(
        "SELECT coalesce((SELECT substr(e.account,7) FROM ledger_transactions t JOIN ledger_entries e ON e.transaction_id=t.id WHERE t.reference='checkout:'||s.id AND e.unit='valor' AND e.amount>0),s.user_id),s.amount_cents,s.valor,s.kind,s.detail,s.status FROM checkout_sessions s WHERE s.payment_intent=$1",
    )
    .bind(intent)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((user, cents, valor, kind, detail, _)) = checkout {
        let cents = i64::from(cents);
        let pairs = checkout_pairs(
            &kind,
            user.as_deref(),
            cents,
            valor.unwrap_or(0).into(),
            &detail,
        );
        return Ok(Some((intent.to_string(), cents, pairs)));
    }
    let invoice: Option<(String, i32, i64, Option<Value>)> = sqlx::query_as(
        "SELECT channel_id,amount_cents,share_tenths,shares FROM sub_invoices WHERE payment_intent=$1",
    )
    .bind(intent)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((channel, cents, share, shares)) = invoice {
        let cents = i64::from(cents);
        let pairs = match shares.as_ref().and_then(shares_from) {
            Some(shares) => share_pairs(cents, &shares),
            None => card_pairs(&channel, cents, share),
        };
        return Ok(Some((intent.to_string(), cents, pairs)));
    }
    if let Some(cents) = crate::supporters::payment(tx, intent).await? {
        return Ok(Some((
            intent.to_string(),
            cents,
            crate::supporters::pairs(cents),
        )));
    }
    if object["metadata"]["sver_user"].is_string() {
        return Err(Fail::conflict("Purchase not credited yet."));
    }
    // A subscription charge carries no metadata of its own; ask Stripe which invoice it paid, and
    // if that's one of ours whose invoice.paid hasn't been processed yet, wait for it (the webhook
    // fails and Stripe retries) rather than dropping the refund or dispute.
    let paid_invoice = stripe::get(
        &app.http,
        &app.config.stripe,
        &format!("invoice_payments?payment[type]=payment_intent&payment[payment_intent]={intent}&expand[]=data.invoice"),
    )
    .await?;
    let meta = &paid_invoice["data"][0]["invoice"]["parent"]["subscription_details"]["metadata"];
    if meta["sver_user"].is_string() {
        return Err(Fail::conflict("Subscription payment not credited yet."));
    }
    Ok(None)
}

/// Refunds reverse a payment in proportion: Valor, cash and the streamer's share. `amount_refunded`
/// is cumulative, so each event posts only the increase over earlier refund events. A full refund
/// of a subscription payment also ends its benefits.
async fn refunded(app: &App, tx: &mut PgConnection, object: &Value) -> Res<()> {
    let Some((intent, cents, pairs)) = payment_of(app, tx, object).await? else {
        return Ok(());
    };
    if cents <= 0 {
        return Ok(());
    }
    let refunded = object["amount_refunded"].as_i64().unwrap_or(0).min(cents);
    ledger::lock(tx, &format!("refund:{intent}")).await?;
    let before: i64 = sqlx::query_scalar("SELECT COALESCE(max((detail->>'refunded_cents')::bigint),0) FROM ledger_transactions WHERE kind IN ('valor_refund','refund') AND detail->>'payment_intent'=$1")
        .bind(&intent).fetch_one(&mut *tx).await?;
    if refunded <= before {
        return Ok(());
    }
    // A refund reverses only what an open or lost dispute hasn't already reversed, so nothing is
    // reversed twice (`disputed` does the same the other way round).
    let room = cents - disputed_cents(tx, &intent).await?;
    let (now, was) = (refunded.min(room).max(0), before.min(room).max(0));
    // A Valor pack: its wallet stays locked against spending while the refund is posted.
    let wallet = pairs
        .iter()
        .find(|p| p.2 == "valor")
        .map(|p| (p.0.clone(), p.3 * now / cents - p.3 * was / cents));
    if let Some((wallet, _)) = &wallet {
        ledger::lock(tx, wallet).await?;
    }
    let step = format!("refund:{intent}:{refunded}");
    let posted = post_pairs(
        tx,
        "refund",
        &step,
        json!({"payment_intent": intent, "refunded_cents": refunded}),
        &pairs,
        |amount| -(amount * now / cents - amount * was / cents).max(0),
    )
    .await?;
    if let (true, Some((wallet, valor))) = (posted, wallet) {
        claw_back_spent(tx, &step, &intent, &wallet, valor, false).await?;
    }
    // An ad campaign reacts to partial refunds too (adnet.rs tells its own refunds apart).
    crate::adnet::refunded(tx, &intent, refunded).await?;
    if refunded == cents {
        crate::subs::refunded_in_full(app, tx, &intent).await?;
        crate::supporters::reversed(app, tx, &intent, "Payment refunded in full").await?;
        crate::seats::taken_back(tx, &intent).await?;
    }
    Ok(())
}

/// Cents of a payment that disputes have reversed and not posted back (open or lost).
async fn disputed_cents(tx: &mut PgConnection, intent: &str) -> Res<i64> {
    Ok(sqlx::query_scalar("SELECT COALESCE(sum((d.detail->>'cents')::bigint),0)::bigint FROM ledger_transactions d WHERE d.kind='dispute' AND d.detail->>'payment_intent'=$1 AND NOT EXISTS(SELECT 1 FROM ledger_transactions w WHERE w.reference='dispute-won:'||(d.detail->>'dispute'))")
        .bind(intent).fetch_one(tx).await?)
}

/// Disputed or refunded Valor that was already spent: what it paid creators (tributes, Valor months
/// and gifts) is taken back, newest spend first, for as much Valor as that left the wallet short. The
/// buyer's balance stays negative, so spending stays locked; a creator's earnings may go negative
/// and are recovered from later earnings. Winning the dispute posts the same amounts back. The
/// caller holds the wallet's lock. Store refunds (app_store.rs) use it too.
pub(crate) async fn claw_back_spent(
    tx: &mut PgConnection,
    dispute: &str,
    intent: &str,
    wallet: &str,
    valor: i64,
    won: bool,
) -> Res<()> {
    let reference = format!("dispute-clawback:{dispute}");
    if won {
        let taken: Vec<(String, i64)> = sqlx::query_as("SELECT e.account,e.amount::bigint FROM ledger_entries e JOIN ledger_transactions t ON t.id=e.transaction_id WHERE t.reference=$1")
            .bind(&reference).fetch_all(&mut *tx).await?;
        if taken.is_empty() {
            return Ok(());
        }
        let entries: Vec<_> = taken.iter().map(|(a, n)| (a.as_str(), "usd", -n)).collect();
        ledger::post(
            tx,
            "dispute_clawback_won",
            &format!("dispute-clawback-won:{dispute}"),
            json!({"payment_intent": intent, "dispute": dispute, "wallet": wallet}),
            &entries,
        )
        .await?;
        return Ok(());
    }
    let mut left = (-ledger::balance(tx, wallet, "valor").await?).min(valor);
    if left <= 0 {
        return Ok(());
    }
    // Each spend from this wallet that paid a creator: (transaction, reference, Valor, Valor
    // already taken back by earlier disputes that weren't won).
    let spends: Vec<(String, String, i64, i64)> = sqlx::query_as("SELECT t.id,t.reference,(-e.amount)::bigint,
        coalesce((SELECT sum((s->>'valor')::bigint) FROM ledger_transactions c, jsonb_array_elements(c.detail->'spends') s
            WHERE c.kind='dispute_clawback' AND c.detail->>'wallet'=$1 AND s->>'reference'=t.reference
            AND NOT EXISTS(SELECT 1 FROM ledger_transactions w WHERE w.reference='dispute-clawback-won:'||(c.detail->>'dispute'))),0)::bigint
        FROM ledger_transactions t JOIN ledger_entries e ON e.transaction_id=t.id AND e.account=$1 AND e.unit='valor' AND e.amount<0
        WHERE EXISTS(SELECT 1 FROM ledger_entries x WHERE x.transaction_id=t.id AND x.account LIKE 'usd:earnings:%')
        ORDER BY t.created_at DESC,t.id DESC")
        .bind(wallet).fetch_all(&mut *tx).await?;
    let mut owed = std::collections::BTreeMap::<String, i64>::new();
    let mut from = Vec::new();
    for (id, spend, spent, taken) in spends {
        let take = (spent - taken).min(left);
        if take <= 0 {
            continue;
        }
        let earned: Vec<(String, i64)> = sqlx::query_as("SELECT account,amount::bigint FROM ledger_entries WHERE transaction_id=$1 AND unit='usd' AND account LIKE 'usd:earnings:%'")
            .bind(&id).fetch_all(&mut *tx).await?;
        for (account, amount) in earned {
            *owed.entry(account).or_default() += amount * take / spent;
        }
        from.push(json!({"reference": spend, "valor": take}));
        left -= take;
        if left == 0 {
            break;
        }
    }
    if from.is_empty() {
        return Ok(());
    }
    let mut entries = vec![("usd:platform", "usd", owed.values().sum::<i64>())];
    entries.extend(owed.iter().map(|(a, n)| (a.as_str(), "usd", -n)));
    ledger::post(
        tx,
        "dispute_clawback",
        &reference,
        json!({"payment_intent": intent, "dispute": dispute, "wallet": wallet, "spends": from}),
        &entries,
    )
    .await?;
    Ok(())
}

/// A chargeback reverses the disputed share of a payment (a Valor balance may go negative, which
/// locks spending; a streamer's earnings may too, recovered from later earnings); winning it posts
/// it back. Disputed Valor that was already spent is taken back from the creators it paid.
// ponytail: Stripe's dispute fee isn't posted; handle it when payouts reconcile against Stripe
// balance transactions.
async fn disputed(app: &App, tx: &mut PgConnection, object: &Value, won: bool) -> Res<()> {
    let Some(id) = object["id"].as_str() else {
        return Ok(());
    };
    let Some((intent, cents, pairs)) = payment_of(app, tx, object).await? else {
        return Ok(());
    };
    if cents <= 0 {
        return Ok(());
    }
    // A dispute takes only what refunds haven't already reversed, so nothing is reversed twice.
    // Winning posts back exactly what the dispute took; if its reversal was never posted, neither
    // is this.
    ledger::lock(tx, &format!("refund:{intent}")).await?;
    let refunded: i64 = sqlx::query_scalar("SELECT COALESCE(max((detail->>'refunded_cents')::bigint),0) FROM ledger_transactions WHERE kind IN ('valor_refund','refund') AND detail->>'payment_intent'=$1")
        .bind(&intent).fetch_one(&mut *tx).await?;
    let amount = if won {
        let took: Option<i64> = sqlx::query_scalar(
            "SELECT (detail->>'cents')::bigint FROM ledger_transactions WHERE reference=$1",
        )
        .bind(format!("dispute:{id}"))
        .fetch_optional(&mut *tx)
        .await?;
        match took {
            // Money refunded while the dispute was open stays reversed.
            Some(took) => took.min(cents - refunded),
            None => return Ok(()),
        }
    } else {
        object["amount"]
            .as_i64()
            .unwrap_or(cents)
            .min(cents - refunded)
    };
    if amount <= 0 {
        return Ok(());
    }
    let sign = if won { 1 } else { -1 };
    // A Valor pack: its wallet stays locked against spending while the dispute is posted.
    let wallet = pairs
        .iter()
        .find(|p| p.2 == "valor")
        .map(|p| (p.0.clone(), p.3 * amount / cents));
    if let Some((wallet, _)) = &wallet {
        ledger::lock(tx, wallet).await?;
    }
    let posted = post_pairs(
        tx,
        if won { "dispute_won" } else { "dispute" },
        &format!("{}:{id}", if won { "dispute-won" } else { "dispute" }),
        json!({"payment_intent": intent, "dispute": id, "cents": amount}),
        &pairs,
        |value| sign * (value * amount / cents),
    )
    .await?;
    if let (true, Some((wallet, valor))) = (posted, wallet) {
        claw_back_spent(tx, id, &intent, &wallet, valor, won).await?;
    }
    crate::adnet::disputed(tx, &intent, won).await?;
    Ok(())
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/me/wallet", get(wallet))
        .route("/api/me/wallet/checkout", post(checkout))
        .route("/api/me/payouts", get(payouts))
        .route("/api/me/payouts/setup", post(payout_setup))
        // Stripe events (an account.updated can be large) get more room than the 16 KiB default.
        .route(
            "/api/stripe/webhook",
            post(webhook).layer(DefaultBodyLimit::max(512 * 1024)),
        )
}
