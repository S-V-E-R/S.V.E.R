//! Module 6 Support, part 2 (docs/SUPPORT.md "Subscriptions"): three tiers paid monthly by card
//! (Stripe Billing, auto-renewing) or one month at a time with Purchased Valor, gift subs, badges,
//! subscriber emotes and subscriber-only chat. Every payment posts to the ledger.
use crate::{
    App, ledger,
    profiles::{self, Fail, Res},
    security as sec, stripe,
    support::{self, post_pairs, share_pairs, split_equally},
    tiers,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    routing::{get, post, put},
};
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;

/// Monthly price in cents per tier; a Valor month costs the same number of Valor.
pub const PRICES: [i64; 3] = [499, 999, 2_499];
const GIFT_COUNTS: [i64; 4] = [1, 5, 10, 20];

fn tier(value: i16) -> Res<i16> {
    if (1..=3).contains(&value) {
        Ok(value)
    } else {
        Err(Fail::field("tier", "Choose tier 1, 2 or 3."))
    }
}
fn price(tier: i16) -> i64 {
    PRICES[(tier - 1) as usize]
}

/// What an auto-renewing card subscription agrees to, shown beside every place it's started.
fn renewal_terms(cents: i64) -> String {
    format!(
        "Renews automatically every month at ${}.{:02} until you cancel. Cancel anytime from your wallet; benefits last to the end of the paid month.",
        cents / 100,
        cents % 100
    )
}

/// The acknowledgment after a new card subscription: its terms, the next charge and how to cancel.
async fn acknowledge(
    app: &App,
    tx: &mut PgConnection,
    channel: &str,
    user: &str,
    tier: i16,
    paid_through: i64,
) -> Res<()> {
    let name: Option<String> =
        sqlx::query_scalar("SELECT display_name FROM channel_users WHERE id=$1")
            .bind(channel)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(display_name) = name else {
        return Ok(());
    };
    let next = chrono::DateTime::from_timestamp(paid_through, 0)
        .map_or_else(String::new, |at| at.format("%B %-d, %Y").to_string());
    let subject = format!("Your subscription to {display_name} on S.V.E.R");
    let body = format!(
        "You subscribed to {display_name} at Tier {tier}.\n\n{}\nYour next charge is on {next}.\n\nTo cancel, open {}/wallet and choose Cancel renewal.",
        renewal_terms(price(tier)),
        app.config.origin
    );
    crate::safety::queue_notice(app, tx, user, &subject, &body).await?;
    Ok(())
}

/// The viewer's active tier in a channel, if subscribed.
pub async fn active_tier(app: &App, channel: &str, user: &str) -> Res<Option<i16>> {
    tier_in(&mut *app.db.acquire().await?, channel, user).await
}
/// `active_tier` for code that already holds a connection.
pub async fn tier_in(db: &mut PgConnection, channel: &str, user: &str) -> Res<Option<i16>> {
    Ok(sqlx::query_scalar(
        "SELECT tier FROM channel_subs WHERE channel_id=$1 AND user_id=$2 AND paid_through>now()",
    )
    .bind(channel)
    .bind(user)
    .fetch_optional(db)
    .await?)
}

/// The channel's owner id and username (same 404 as profiles for unknown or restricted channels).
async fn channel(app: &App, name: &str) -> Res<(String, String)> {
    let mut conn = app.db.acquire().await?;
    let owner = profiles::eligible_by_name(&mut conn, name)
        .await?
        .ok_or_else(Fail::channel_missing)?;
    Ok((owner.id, owner.username))
}
/// A signed-in, verified viewer who may pay this channel: not its owner, not banned or blocked,
/// and the channel can earn.
async fn payer(app: &App, jar: &CookieJar, name: &str) -> Res<(crate::auth::User, String, String)> {
    let user = profiles::signed_in(app, jar).await?;
    profiles::ensure_verified(&user, "Verify your email address to subscribe.")?;
    crate::switches::guard(&mut *app.db.acquire().await?, "purchases").await?;
    let (channel, username) = channel(app, name).await?;
    if channel == user.id {
        return Err(Fail::bad("You can't subscribe to your own channel."));
    }
    let mut db = app.db.acquire().await?;
    let refused: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_blocks WHERE (blocker_id=$1 AND blocked_id=$2) OR (blocker_id=$2 AND blocked_id=$1)) OR EXISTS(SELECT 1 FROM channel_restrictions WHERE channel_id=$1 AND user_id=$2 AND kind='ban')")
        .bind(&channel).bind(&user.id).fetch_one(&mut *db).await?;
    if refused {
        return Err(Fail::denied("You can't support this channel."));
    }
    if !support::can_earn(&mut db, &channel).await? {
        return Err(Fail::denied("This channel can't take subscriptions yet."));
    }
    Ok((user, channel, username))
}

/// The channel's private `subs` event (docs/DEVELOPER_PLATFORM.md §2).
async fn sub_event(
    tx: &mut PgConnection,
    channel: &str,
    user: &str,
    tier: i16,
    months: i32,
) -> Res<()> {
    let name: Option<String> = sqlx::query_scalar("SELECT username FROM users WHERE id=$1")
        .bind(user)
        .fetch_optional(&mut *tx)
        .await?;
    crate::events::emit(
        tx,
        channel,
        "subs",
        json!({"user": name, "tier": tier, "months": months}),
    )
    .await?;
    Ok(())
}
/// Adds one month (a Valor month or a gift). Gifts keep a higher tier the viewer already has.
async fn grant(
    tx: &mut PgConnection,
    channel: &str,
    user: &str,
    tier: i16,
    keep_higher: bool,
) -> Res<()> {
    let months: i32 = sqlx::query_scalar("INSERT INTO channel_subs(channel_id,user_id,tier,paid_through,months) VALUES($1,$2,$3,now()+interval '1 month',1)
        ON CONFLICT(channel_id,user_id) DO UPDATE SET
            tier=CASE WHEN $4 AND channel_subs.paid_through>now() THEN greatest(channel_subs.tier,EXCLUDED.tier) ELSE EXCLUDED.tier END,
            paid_through=greatest(channel_subs.paid_through,now())+interval '1 month',
            months=channel_subs.months+1, updated_at=now() RETURNING months")
        .bind(channel).bind(user).bind(tier).bind(keep_higher)
        .fetch_one(&mut *tx).await?;
    crate::bot::record(tx, channel, "sub", user, months.into()).await?;
    sub_event(tx, channel, user, tier, months).await?;
    // Subscribing counts toward Surge for a viewer who is watching (docs/CROWDSYNC.md).
    crate::surge::participated(tx, channel, user).await?;
    Ok(())
}

/// Card revenue shares (tenths of a cent): each streamer at their own tier split, the money split
/// equally among a merged co-stream's members. A restricted streamer's share is 0: it stays with
/// S.V.E.R.
async fn card_shares(
    db: &mut PgConnection,
    members: &[String],
    cents: i64,
) -> Res<Vec<(String, i64)>> {
    let mut shares = Vec::new();
    for (member, part) in split_equally(members, cents * 10) {
        let split = if support::restricted(db, &member).await? {
            0
        } else {
            tiers::split(db, &member).await?
        };
        shares.push((member, part * split / 100));
    }
    Ok(shares)
}
fn shares_json(shares: &[(String, i64)]) -> Value {
    shares.iter().map(|(m, s)| json!([m, s])).collect()
}
/// Who shares money spent on `channel`: the channel alone, or, through a merged co-stream's page,
/// its members live now (docs/SUPPORT.md "Co-streams"). Members can't pay their own squad.
async fn pool(app: &App, squad: &Option<String>, channel: &str, payer: &str) -> Res<Vec<String>> {
    let Some(squad) = squad else {
        return Ok(vec![channel.to_string()]);
    };
    let members = crate::squads::chat_context(app, squad, None).await?;
    if !members.iter().any(|m| m == channel) {
        return Err(Fail::conflict("That channel isn't in this co-stream."));
    }
    if members.iter().any(|m| m == payer) {
        return Err(Fail::bad("You can't pay a co-stream you're part of."));
    }
    Ok(members)
}

/// Spends the viewer's Purchased Valor inside `tx`: 0.8¢ per Valor, split equally among
/// `earners` (one channel, or a merged co-stream's members). Returns false when `reference` was
/// already spent, so a retried request changes nothing.
async fn spend(
    tx: &mut PgConnection,
    user: &str,
    earners: &[String],
    valor: i64,
    kind: &str,
    reference: &str,
) -> Res<bool> {
    let wallet = format!("valor:{user}");
    ledger::lock(tx, &wallet).await?;
    let balance = ledger::balance(tx, &wallet, "valor").await?;
    if balance < 0 {
        return Err(Fail::field(
            "pay",
            "Your Valor is locked until a payment problem is settled.",
        ));
    }
    if balance < valor {
        return Err(Fail::field("pay", "You don't have enough Valor."));
    }
    let earned = valor * ledger::EARN_PER_VALOR;
    let shares: Vec<(String, i64)> = split_equally(earners, earned)
        .into_iter()
        .map(|(m, s)| (format!("usd:earnings:{m}"), s))
        .collect();
    let mut entries = vec![
        (wallet.as_str(), "valor", -valor),
        ("valor:spent", "valor", valor),
        ("usd:platform", "usd", -earned),
    ];
    entries.extend(shares.iter().map(|(a, s)| (a.as_str(), "usd", *s)));
    ledger::post(
        tx,
        kind,
        reference,
        json!({"earners": earners, "from": user, "valor": valor}),
        &entries,
    )
    .await
}
fn request_id(id: &Option<String>) -> Res<&str> {
    id.as_deref()
        .filter(|id| uuid::Uuid::parse_str(id).is_ok())
        .ok_or_else(|| Fail::bad("Invalid request ID."))
}

/// Starts a Stripe Checkout; the checkout lock and the under-18 rules are the caller's.
async fn start_checkout(
    app: &App,
    tx: &mut PgConnection,
    user: &str,
    kind: &str,
    cents: i64,
    mut form: Vec<(&str, String)>,
    detail: Value,
) -> Res<String> {
    form.extend([
        ("client_reference_id", user.to_string()),
        ("metadata[sver_kind]", kind.to_string()),
        (
            "expires_at",
            (chrono::Utc::now().timestamp() + 31 * 60).to_string(),
        ),
    ]);
    let session = stripe::post(
        &app.http,
        &app.config.stripe,
        "checkout/sessions",
        &form,
        Some(&format!("sver-{kind}-checkout-{}", profiles::new_id())),
    )
    .await?;
    let (Some(id), Some(url)) = (session["id"].as_str(), session["url"].as_str()) else {
        return Err(Fail::unavailable("Stripe sent an unexpected response."));
    };
    sqlx::query(
        "INSERT INTO checkout_sessions(id,user_id,kind,amount_cents,detail) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(user)
    .bind(kind)
    .bind(cents as i32)
    .bind(detail)
    .execute(tx)
    .await?;
    Ok(url.to_string())
}

/// GET /api/channels/{username}/subscription: prices, whether the channel takes subscriptions,
/// and the viewer's own subscription.
async fn status(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
) -> Res<Json<Value>> {
    let (channel, _) = channel(&app, &name).await?;
    let viewer = profiles::viewer(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let can_earn = support::can_earn(&mut db, &channel).await?;
    let mine: Option<Value> = match &viewer {
        Some(v) => sqlx::query_scalar("SELECT jsonb_build_object('tier',tier,'paid_through',paid_through,'months',months,'auto_renew',stripe_subscription IS NOT NULL AND NOT cancel_at_period_end,'card',stripe_subscription IS NOT NULL) FROM channel_subs WHERE channel_id=$1 AND user_id=$2 AND paid_through>now()")
            .bind(&channel).bind(&v.id).fetch_optional(&mut *db).await?,
        None => None,
    };
    let own = viewer.as_ref().is_some_and(|v| v.id == channel);
    Ok(Json(json!({
        "available": app.config.stripe.available(),
        "can_subscribe": can_earn && !own,
        "own": own,
        "tiers": (1..=3).map(|t| json!({"tier": t, "cents": price(t), "valor": price(t)})).collect::<Vec<_>>(),
        "gift_counts": GIFT_COUNTS,
        "mine": mine,
    })))
}

#[derive(Deserialize)]
pub struct Subscribe {
    tier: i16,
    pay: String,
    id: Option<String>,
    #[serde(default)]
    guardian_consent: bool,
    /// Bought through a merged co-stream's page: the first month is pooled.
    squad: Option<String>,
}
/// POST /api/channels/{username}/subscription: a card subscription (Stripe Checkout, renews
/// monthly) or one Valor month.
async fn subscribe(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
    Json(input): Json<Subscribe>,
) -> Res<Json<Value>> {
    let (user, channel, username) = payer(&app, &jar, &name).await?;
    let tier = tier(input.tier)?;
    sec::reserve(&app, vec![format!("subscribe:{}", user.id)], 20, 3600).await?;
    let pool = pool(&app, &input.squad, &channel, &user.id).await?;
    let mut tx = app.db.begin().await?;
    ledger::lock(&mut tx, &format!("checkout:{}", user.id)).await?;
    // Checked under the buyer's checkout lock, so two requests can't both pass.
    let card: Option<(String, bool)> = sqlx::query_as("SELECT stripe_subscription,paid_through>now() FROM channel_subs WHERE channel_id=$1 AND user_id=$2 AND stripe_subscription IS NOT NULL")
        .bind(&channel).bind(&user.id).fetch_optional(&mut *tx).await?;
    if card.as_ref().is_some_and(|c| c.1) {
        return Err(Fail::conflict(
            "You already have an auto-renewing subscription here. Upgrade or cancel it instead.",
        ));
    }
    match input.pay.as_str() {
        "valor" => {
            let id = request_id(&input.id)?;
            let reference = format!("valor-sub:{id}");
            if spend(
                &mut tx,
                &user.id,
                &pool,
                price(tier),
                "valor_sub",
                &reference,
            )
            .await?
            {
                grant(&mut tx, &channel, &user.id, tier, false).await?;
                let watched = crate::factions::watching(&mut tx, &pool, &user.id).await?;
                crate::factions::support(&app, &mut tx, &watched, &user.id, &reference).await?;
            }
            tx.commit().await?;
            Ok(Json(json!({"subscribed": true})))
        }
        "card" => {
            let cents = price(tier);
            support::ensure_can_renew(&mut tx, &user.id).await?;
            // One renewing subscription per channel. A lapsed one Stripe is still retrying ends
            // now, so its late charge can't land beside the new subscription's.
            if let Some((lapsed, _)) = &card {
                stripe::cancel(&app.http, &app.config.stripe, lapsed).await?;
                sqlx::query("UPDATE channel_subs SET stripe_subscription=NULL,cancel_at_period_end=false,updated_at=now() WHERE stripe_subscription=$1")
                    .bind(lapsed).execute(&mut *tx).await?;
            }
            // One checkout at a time per channel: a new one first closes the last, so two tabs
            // can't start two renewing subscriptions. A session Stripe can't close was paid or is
            // finishing (as supporters.rs does).
            let previous: Vec<(String, String)> = sqlx::query_as("SELECT c.id,c.status FROM checkout_sessions c WHERE c.user_id=$1 AND c.kind='sub' AND c.detail->>'channel'=$2 AND c.created_at>now()-interval '1 hour' AND (c.status='open' OR c.status='paid' AND NOT EXISTS(SELECT 1 FROM sub_invoices i WHERE i.user_id=c.user_id AND i.channel_id=$2 AND i.created_at>c.created_at))")
                .bind(&user.id).bind(&channel).fetch_all(&mut *tx).await?;
            for (id, status) in previous {
                let closed = status == "open"
                    && stripe::post(
                        &app.http,
                        &app.config.stripe,
                        &format!("checkout/sessions/{id}/expire"),
                        &[],
                        None,
                    )
                    .await
                    .is_ok();
                let gone = closed
                    || status == "open"
                        && stripe::get(
                            &app.http,
                            &app.config.stripe,
                            &format!("checkout/sessions/{id}"),
                        )
                        .await
                        .is_ok_and(|s| s["status"] == "expired");
                if !gone {
                    return Err(Fail::conflict(
                        "A subscription payment is already being processed. Give it a minute, then check the channel.",
                    ));
                }
                sqlx::query(
                    "UPDATE checkout_sessions SET status='expired' WHERE id=$1 AND status='open'",
                )
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            }
            support::card_gate(&mut tx, &user.id, cents, input.guardian_consent).await?;
            // Faction influence counts a viewer watching as Checkout opens (docs/FACTIONS.md).
            let watched = crate::factions::watching(&mut tx, &pool, &user.id).await?;
            let origin = &app.config.origin;
            // Keep a gifted subscription (docs/CHANNEL_ADDITIONS.md): a gifted or Valor month that
            // is still running becomes a free trial, so the first card charge is when it ends.
            // ponytail: Stripe needs a trial to end 48 hours out at least, so a month ending
            // sooner gets up to two extra free days; use billing_cycle_anchor if that matters.
            let prepaid: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar("SELECT paid_through FROM channel_subs WHERE channel_id=$1 AND user_id=$2 AND stripe_subscription IS NULL AND paid_through>now()")
                .bind(&channel).bind(&user.id).fetch_optional(&mut *tx).await?;
            let trial_end = prepaid.map(|t| {
                t.max(
                    chrono::Utc::now() + chrono::Duration::hours(48) + chrono::Duration::minutes(5),
                )
            });
            let mut form = vec![
                ("mode", "subscription".into()),
                ("line_items[0][quantity]", "1".into()),
                ("line_items[0][price_data][currency]", "usd".into()),
                ("line_items[0][price_data][unit_amount]", cents.to_string()),
                (
                    "line_items[0][price_data][recurring][interval]",
                    "month".into(),
                ),
                (
                    "line_items[0][price_data][product_data][name]",
                    format!("{username} subscription, Tier {tier}"),
                ),
                ("subscription_data[metadata][sver_channel]", channel.clone()),
                ("subscription_data[metadata][sver_user]", user.id.clone()),
                ("subscription_data[metadata][sver_tier]", tier.to_string()),
                ("success_url", format!("{origin}/{username}?subscribed=1")),
                ("cancel_url", format!("{origin}/{username}")),
                // The renewal terms sit right above Checkout's pay button.
                (
                    "custom_text[submit][message]",
                    match trial_end {
                        Some(t) => format!(
                            "Nothing is charged today. Your first charge is on {}, when your current month ends. {}",
                            t.format("%B %-d, %Y"),
                            renewal_terms(cents)
                        ),
                        None => renewal_terms(cents),
                    },
                ),
            ];
            if let Some(t) = trial_end {
                form.push(("subscription_data[trial_end]", t.timestamp().to_string()));
            }
            if pool.len() > 1 {
                form.push(("subscription_data[metadata][sver_pool]", pool.join(",")));
            }
            if !watched.is_empty() {
                form.push((
                    "subscription_data[metadata][sver_watched]",
                    watched.join(","),
                ));
            }
            let url = start_checkout(
                &app,
                &mut tx,
                &user.id,
                "sub",
                cents,
                form,
                json!({"channel": channel, "tier": tier, "pool": pool}),
            )
            .await?;
            tx.commit().await?;
            Ok(Json(json!({"url": url})))
        }
        _ => Err(Fail::field("pay", "Pay by card or with Valor.")),
    }
}

/// The viewer's auto-renewing Stripe subscription in a channel, inside its paid month.
async fn renewing(db: impl sqlx::PgExecutor<'_>, channel: &str, user: &str) -> Res<(String, i16)> {
    sqlx::query_as("SELECT stripe_subscription,tier FROM channel_subs WHERE channel_id=$1 AND user_id=$2 AND stripe_subscription IS NOT NULL AND paid_through>now()")
        .bind(channel).bind(user).fetch_optional(db).await?
        .ok_or_else(|| Fail::conflict("You don't have an auto-renewing subscription here."))
}

/// Counts an upgrade once toward the under-18 cap (`support::month_cents`).
async fn upgraded(
    db: &mut PgConnection,
    subscription: &str,
    user: &str,
    tier: i16,
    cents: i64,
) -> Res<()> {
    sqlx::query("INSERT INTO checkout_sessions(id,user_id,kind,amount_cents,detail,status) VALUES($1,$2,'sub',$3,$4,'paid') ON CONFLICT(id) DO NOTHING")
        .bind(format!("sub-upgrade:{subscription}:{tier}")).bind(user).bind(cents as i32).bind(json!({"tier": tier, "upgrade": true}))
        .execute(db).await?;
    Ok(())
}

#[derive(Deserialize)]
pub struct Change {
    tier: i16,
}
/// POST /api/channels/{username}/subscription/upgrade: a higher tier now, with Stripe's prorated
/// charge for the rest of the month (credited by its invoice).
async fn upgrade(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
    Json(input): Json<Change>,
) -> Res<Json<Value>> {
    let (user, channel, _) = payer(&app, &jar, &name).await?;
    let tier = tier(input.tier)?;
    // Each try holds a database connection while Stripe answers.
    sec::reserve(&app, vec![format!("sub-upgrade:{}", user.id)], 10, 3600).await?;
    let mut tx = app.db.begin().await?;
    ledger::lock(&mut tx, &format!("checkout:{}", user.id)).await?;
    let (subscription, current) = renewing(&mut *tx, &channel, &user.id).await?;
    if tier <= current {
        return Err(Fail::field(
            "tier",
            "Choose a higher tier. To move down, cancel and subscribe again when this month ends.",
        ));
    }
    // The row's last change, in Stripe's idempotency key: a try after a decline gets a new one.
    let version: String = sqlx::query_scalar("SELECT (extract(epoch FROM updated_at)*1000000)::bigint::text FROM channel_subs WHERE channel_id=$1 AND user_id=$2")
        .bind(&channel)
        .bind(&user.id)
        .fetch_one(&mut *tx)
        .await?;
    // The new tier is set first, so a renewal still due this month counts at its new price toward
    // the under-18 cap. A refusal, or a charge Stripe declines, rolls all of this back.
    sqlx::query(
        "UPDATE channel_subs SET tier=$3,updated_at=now() WHERE channel_id=$1 AND user_id=$2",
    )
    .bind(&channel)
    .bind(&user.id)
    .bind(tier)
    .execute(&mut *tx)
    .await?;
    // The prorated charge is at most the difference for a full month.
    let cents = price(tier) - price(current);
    support::card_gate(&mut tx, &user.id, cents, false).await?;
    upgraded(&mut tx, &subscription, &user.id, tier, cents).await?;
    let sub = stripe::get(
        &app.http,
        &app.config.stripe,
        &format!("subscriptions/{subscription}"),
    )
    .await?;
    // A trial's proration charges nothing, so a kept gift month could move up for free.
    if sub["status"] == "trialing" {
        return Err(Fail::conflict(
            "Your current month is already paid for. You can upgrade after your first card charge.",
        ));
    }
    // Inside a gifted or Valor month, with the renewal still being retried: the upgrade's paid
    // invoice would hide the unpaid one from `stripe::stop_charges`.
    if sub["status"] == "past_due" {
        return Err(Fail::conflict(
            "Your last renewal payment hasn't gone through. Cancel this subscription, then subscribe again at the tier you want.",
        ));
    }
    let item = &sub["items"]["data"][0];
    let (Some(item_id), Some(product)) = (item["id"].as_str(), item["price"]["product"].as_str())
    else {
        return Err(Fail::unavailable("Stripe sent an unexpected response."));
    };
    let changed = stripe::post(
        &app.http,
        &app.config.stripe,
        &format!("subscriptions/{subscription}"),
        &[
            ("items[0][id]", item_id.to_string()),
            ("items[0][price_data][currency]", "usd".into()),
            ("items[0][price_data][product]", product.to_string()),
            ("items[0][price_data][unit_amount]", price(tier).to_string()),
            ("items[0][price_data][recurring][interval]", "month".into()),
            ("proration_behavior", "always_invoice".into()),
            // The new tier applies only if the prorated charge is paid now.
            ("payment_behavior", "error_if_incomplete".into()),
            ("metadata[sver_tier]", tier.to_string()),
        ],
        Some(&format!("sver-upgrade-{subscription}-{tier}-{version}")),
    )
    .await;
    if let Err(failed) = changed {
        // Stripe keeps a declined call's answer under its key, so the next try needs a new one.
        drop(tx);
        sqlx::query("UPDATE channel_subs SET updated_at=clock_timestamp() WHERE channel_id=$1 AND user_id=$2")
            .bind(&channel)
            .bind(&user.id)
            .execute(&app.db)
            .await?;
        return Err(failed);
    }
    tx.commit().await?;
    Ok(Json(json!({"tier": tier})))
}

/// POST /api/channels/{username}/subscription/cancel: stops auto-renewal; benefits run to the end
/// of the paid month. One past its paid month, whose card Stripe is still retrying, ends now.
async fn cancel(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    // Any channel the viewer still pays, eligible or not: a suspended or deleted channel's page is
    // gone, but its subscribers must still be able to stop the charge.
    let channel: String =
        sqlx::query_scalar("SELECT id FROM users WHERE lower(username)=lower($1)")
            .bind(&name)
            .fetch_optional(&app.db)
            .await?
            .ok_or_else(Fail::channel_missing)?;
    let (subscription, paid_through): (String, chrono::DateTime<chrono::Utc>) = sqlx::query_as("SELECT stripe_subscription,paid_through FROM channel_subs WHERE channel_id=$1 AND user_id=$2 AND stripe_subscription IS NOT NULL")
        .bind(&channel).bind(&user.id).fetch_optional(&app.db).await?
        .ok_or_else(|| Fail::conflict("You don't have an auto-renewing subscription here."))?;
    let ended =
        stripe::stop_charges(&app.http, &app.config.stripe, &subscription, paid_through).await?;
    // The viewer's own cancel is final: `resume_restored` must never turn it back on.
    mark_stopped(&mut *app.db.acquire().await?, &subscription, ended, false).await?;
    Ok(Json(json!({"auto_renew": false})))
}

/// Records that nothing more is charged for a subscription. An `ended` one is forgotten, since
/// Stripe no longer has it; the paid month stands either way.
async fn mark_stopped(
    db: &mut PgConnection,
    subscription: &str,
    ended: bool,
    by_deletion: bool,
) -> Res<()> {
    sqlx::query("UPDATE channel_subs SET stripe_subscription=CASE WHEN $2 THEN NULL ELSE stripe_subscription END,cancel_at_period_end=NOT $2,stopped_by_deletion=$3 AND NOT $2,updated_at=now() WHERE stripe_subscription=$1")
        .bind(subscription).bind(ended).bind(by_deletion).execute(db).await?;
    Ok(())
}

/// Who can receive a gift in channel $1 from gifter $2: verified, gifts allowed, not banned or
/// blocked, and without an auto-renewing subscription there already.
const RECEIVES: &str = "u.id<>$1 AND u.id<>$2 AND u.email_verified AND u.allow_gifts AND u.deleted_at IS NULL
    AND EXISTS(SELECT 1 FROM channel_users c WHERE c.id=u.id AND c.eligible)
    AND NOT EXISTS(SELECT 1 FROM channel_restrictions r WHERE r.channel_id=$1 AND r.user_id=u.id AND r.kind='ban')
    AND NOT EXISTS(SELECT 1 FROM user_blocks b WHERE (b.blocker_id IN ($1,$2) AND b.blocked_id=u.id) OR (b.blocker_id=u.id AND b.blocked_id IN ($1,$2)))
    AND NOT EXISTS(SELECT 1 FROM channel_subs s WHERE s.channel_id=$1 AND s.user_id=u.id AND s.stripe_subscription IS NOT NULL AND s.paid_through>now())";

#[derive(Deserialize)]
pub struct Gift {
    tier: i16,
    count: i64,
    recipient: Option<String>,
    pay: String,
    id: Option<String>,
    #[serde(default)]
    guardian_consent: bool,
    /// Bought through a merged co-stream's page: the money is pooled.
    squad: Option<String>,
}
/// POST /api/channels/{username}/gifts: one month to a named viewer, or 5, 10 or 20 months to
/// random signed-in chatters from the last day who allow gifts. Gifted months never renew.
async fn gift(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
    Json(input): Json<Gift>,
) -> Res<Json<Value>> {
    let (user, channel, username) = payer(&app, &jar, &name).await?;
    let tier = tier(input.tier)?;
    if !GIFT_COUNTS.contains(&input.count) {
        return Err(Fail::field("count", "Gift 1, 5, 10 or 20 subscriptions."));
    }
    sec::reserve(&app, vec![format!("gift:{}", user.id)], 20, 3600).await?;
    let pool = pool(&app, &input.squad, &channel, &user.id).await?;
    let mut tx = app.db.begin().await?;
    ledger::lock(&mut tx, &format!("checkout:{}", user.id)).await?;
    let recipients: Vec<String> = if input.count == 1 {
        let Some(recipient) = input
            .recipient
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
        else {
            return Err(Fail::field("recipient", "Enter who the gift is for."));
        };
        // RECEIVES is fixed SQL; every value is bound.
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT u.id FROM users u WHERE lower(u.username)=lower(ltrim($3,'@')) AND {RECEIVES}"
        )))
        .bind(&channel)
        .bind(&user.id)
        .bind(recipient)
        .fetch_all(&mut *tx)
        .await?
    } else {
        // RECEIVES is fixed SQL; every value is bound.
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT u.id FROM users u WHERE u.id IN (SELECT author_id FROM chat_messages WHERE channel_id=$1 AND squad_id IS NULL AND created_at>now()-interval '1 day') AND {RECEIVES} ORDER BY random() LIMIT $3"
        )))
        .bind(&channel)
        .bind(&user.id)
        .bind(input.count)
        .fetch_all(&mut *tx)
        .await?
    };
    if input.count == 1 && recipients.is_empty() {
        return Err(Fail::field(
            "recipient",
            "That viewer can't receive a gift here. They may have turned gifts off or already have an auto-renewing subscription.",
        ));
    }
    if (recipients.len() as i64) < input.count {
        return Err(Fail::field_owned(
            "count",
            format!(
                "Only {} recent chatters can receive gifts right now.",
                recipients.len()
            ),
        ));
    }
    let count = input.count;
    match input.pay.as_str() {
        "valor" => {
            let id = request_id(&input.id)?;
            let reference = format!("valor-gift:{id}");
            if spend(
                &mut tx,
                &user.id,
                &pool,
                count * price(tier),
                "valor_gift",
                &reference,
            )
            .await?
            {
                for recipient in &recipients {
                    grant(&mut tx, &channel, recipient, tier, true).await?;
                }
                let watched = crate::factions::watching(&mut tx, &pool, &user.id).await?;
                crate::factions::support(&app, &mut tx, &watched, &user.id, &reference).await?;
            }
            tx.commit().await?;
            Ok(Json(json!({"gifted": count})))
        }
        "card" => {
            let cents = count * price(tier);
            support::card_gate(&mut tx, &user.id, cents, input.guardian_consent).await?;
            let shares = card_shares(&mut tx, &pool, cents).await?;
            // Faction influence counts a viewer watching as Checkout opens (docs/FACTIONS.md).
            let watched = crate::factions::watching(&mut tx, &pool, &user.id).await?;
            let origin = &app.config.origin;
            let what = if count == 1 {
                "1 gift subscription".to_string()
            } else {
                format!("{count} gift subscriptions")
            };
            // Recipients are chosen now and granted when Stripe confirms the payment.
            let url = start_checkout(
                &app,
                &mut tx,
                &user.id,
                "gift",
                cents,
                vec![
                    ("mode", "payment".into()),
                    ("line_items[0][quantity]", "1".into()),
                    ("line_items[0][price_data][currency]", "usd".into()),
                    ("line_items[0][price_data][unit_amount]", cents.to_string()),
                    (
                        "line_items[0][price_data][product_data][name]",
                        format!("{what} to {username}, Tier {tier}"),
                    ),
                    ("payment_intent_data[metadata][sver_user]", user.id.clone()),
                    ("success_url", format!("{origin}/{username}?gifted=1")),
                    ("cancel_url", format!("{origin}/{username}")),
                ],
                json!({"channel": channel, "tier": tier, "recipients": recipients, "watched": watched,
                    "shares": shares_json(&shares), "share_tenths": shares.iter().map(|s| s.1).sum::<i64>()}),
            )
            .await?;
            tx.commit().await?;
            Ok(Json(json!({"url": url})))
        }
        _ => Err(Fail::field("pay", "Pay by card or with Valor.")),
    }
}

/// A paid gift checkout grants its reserved recipients (called once, under the checkout row lock).
pub(crate) async fn grant_gifts(tx: &mut PgConnection, detail: &Value) -> Res<()> {
    let channel = detail["channel"].as_str().unwrap_or_default();
    let tier = detail["tier"].as_i64().unwrap_or(1) as i16;
    for recipient in detail["recipients"].as_array().into_iter().flatten() {
        if let Some(recipient) = recipient.as_str() {
            grant(tx, channel, recipient, tier, true).await?;
        }
    }
    Ok(())
}

/// `invoice.paid` for a card subscription: extends it to the end of the billed period, counts a
/// new month (not for an upgrade's proration) and posts the streamer's share.
pub(crate) async fn invoice_paid(app: &App, tx: &mut PgConnection, invoice: &Value) -> Res<()> {
    let details = &invoice["parent"]["subscription_details"];
    let meta = &details["metadata"];
    let (Some(id), Some(channel), Some(user), Some(tier)) = (
        invoice["id"].as_str(),
        meta["sver_channel"].as_str(),
        meta["sver_user"].as_str(),
        meta["sver_tier"]
            .as_str()
            .and_then(|t| t.parse::<i16>().ok())
            .filter(|t| (1..=3).contains(t)),
    ) else {
        // Not one of ours.
        return Ok(());
    };
    let cents = invoice["amount_paid"].as_i64().unwrap_or(0);
    let Some(end) = invoice["lines"]["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|line| line["period"]["end"].as_i64())
        .max()
    else {
        return Err(Fail::bad("Invoice has no billing period."));
    };
    // Since API version 2025-03-31.basil the payment is linked through Invoice Payments.
    let intent = if cents > 0 {
        let payments = stripe::get(
            &app.http,
            &app.config.stripe,
            &format!("invoice_payments?invoice={id}"),
        )
        .await?;
        payments["data"][0]["payment"]["payment_intent"]
            .as_str()
            .map(str::to_owned)
    } else {
        None
    };
    let reason = invoice["billing_reason"].as_str().unwrap_or_default();
    // A merged co-stream's first month is pooled among its members then; renewals go to the
    // channel the viewer picked.
    let pooled: Vec<String> = match meta["sver_pool"].as_str() {
        Some(pool) if reason == "subscription_create" => {
            pool.split(',').map(str::to_owned).collect()
        }
        _ => vec![channel.to_string()],
    };
    let shares = card_shares(tx, &pooled, cents).await?;
    let share: i64 = shares.iter().map(|s| s.1).sum();
    let stored = (pooled.len() > 1).then(|| shares_json(&shares));
    let inserted = sqlx::query("INSERT INTO sub_invoices(id,channel_id,user_id,tier,payment_intent,amount_cents,share_tenths,shares,renewal) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT(id) DO NOTHING")
        .bind(id).bind(channel).bind(user).bind(tier).bind(&intent).bind(cents as i32).bind(share).bind(&stored).bind(reason == "subscription_cycle")
        .execute(&mut *tx).await?.rows_affected();
    if inserted == 0 {
        return Ok(());
    }
    // An upgrade whose answer from Stripe never arrived still counts toward the under-18 cap.
    if reason == "subscription_update"
        && cents > 0
        && let Some(subscription) = details["subscription"].as_str()
    {
        upgraded(tx, subscription, user, tier, cents).await?;
    }
    // A $0 invoice (a kept gifted month's trial) adds no month: the gift already counted it.
    let month =
        i32::from(matches!(reason, "subscription_create" | "subscription_cycle") && cents > 0);
    let months: i32 = sqlx::query_scalar("INSERT INTO channel_subs(channel_id,user_id,tier,paid_through,months,stripe_subscription) VALUES($1,$2,$3,to_timestamp($4),$5,$6)
        ON CONFLICT(channel_id,user_id) DO UPDATE SET tier=CASE WHEN $8 THEN EXCLUDED.tier ELSE channel_subs.tier END,
            paid_through=greatest(channel_subs.paid_through,EXCLUDED.paid_through),
            months=channel_subs.months+EXCLUDED.months,
            stripe_subscription=CASE WHEN $7 THEN EXCLUDED.stripe_subscription ELSE channel_subs.stripe_subscription END,
            cancel_at_period_end=CASE WHEN $7 THEN false ELSE channel_subs.cancel_at_period_end END,
            updated_at=now() RETURNING months")
        .bind(channel).bind(user).bind(tier).bind(end as f64).bind(month)
        .bind(details["subscription"].as_str()).bind(reason == "subscription_create")
        // A $0 trial invoice keeps the gifted month's tier; the tier chosen at checkout starts
        // with its first paid invoice.
        .bind(cents > 0)
        .fetch_one(&mut *tx).await?;
    if month > 0 {
        crate::bot::record(tx, channel, "sub", user, months.into()).await?;
        sub_event(tx, channel, user, tier, months).await?;
    }
    if reason == "subscription_create" {
        acknowledge(app, tx, channel, user, tier, end).await?;
    }
    if cents > 0 {
        post_pairs(
            tx,
            "sub_payment",
            &format!("invoice:{id}"),
            json!({"invoice": id, "payment_intent": intent, "channel": channel, "user": user, "tier": tier, "cents": cents}),
            &share_pairs(cents, &shares),
            |amount| amount,
        )
        .await?;
        // Faction influence counts a subscriber watching as they paid: a new subscription when its
        // Checkout opened, a renewal or upgrade when Stripe charges (docs/FACTIONS.md "Influence").
        let watched = if reason == "subscription_create" {
            meta["sver_watched"]
                .as_str()
                .unwrap_or_default()
                .split(',')
                .filter(|b| !b.is_empty())
                .map(str::to_owned)
                .collect()
        } else {
            crate::factions::watching(tx, &pooled, user).await?
        };
        crate::factions::support(app, tx, &watched, user, &format!("invoice:{id}")).await?;
    }
    Ok(())
}

/// Stops renewal of every card subscription a deleted account still pays for, and of those to a
/// channel that is about to be erased, so nobody is charged with no account or channel to cancel
/// from. Benefits run to the end of the paid month; one past it, whose card Stripe is still
/// retrying, ends now. Runs when an account is deleted and before
/// each erasure pass; an error leaves the rest for the next pass. A stop made only because the
/// subscriber's account is deleted is marked, so `resume_restored` can undo it; subscribers to a
/// channel about to be erased are told once instead.
pub async fn stop_deleted(app: &App) -> Res<()> {
    // `gone`: the channel is about to be erased. That outranks a deleted subscriber, so restoring
    // the subscriber's account never turns such a renewal back on.
    let due: Vec<(String, chrono::DateTime<chrono::Utc>, bool)> = sqlx::query_as("SELECT s.stripe_subscription,s.paid_through,coalesce(c.deleted_at<=now()-interval '14 days',false) FROM channel_subs s JOIN users u ON u.id=s.user_id JOIN users c ON c.id=s.channel_id WHERE (u.deleted_at IS NOT NULL OR c.deleted_at<=now()-interval '14 days') AND s.stripe_subscription IS NOT NULL AND NOT s.cancel_at_period_end")
        .fetch_all(&app.db)
        .await?;
    // One subscription Stripe refuses must not hold up the rest; any failure still fails the pass,
    // so erasure waits.
    let mut outcome = Ok(());
    for (subscription, paid_through, gone) in due {
        let stopped: Res<()> = async {
            let ended = stripe::stop_charges(
                &app.http,
                &app.config.stripe,
                &subscription,
                paid_through,
            )
            .await?;
            // The mark and the notice land together: a row marked stopped is not visited again.
            let mut tx = app.db.begin().await?;
            if gone {
                // Addressed to the subscriber themself, so it outlives the channel's row.
                sqlx::query("INSERT INTO notifications(id,user_id,kind,channel_id,event_key,payload) SELECT gen_random_uuid()::text,s.user_id,'sub_ending',s.user_id,'sub_channel_deleted:'||s.stripe_subscription,jsonb_build_object('title','Your '||coalesce(c.display_name,o.username)||' subscription won''t renew','body','The channel''s account is being deleted. '||CASE WHEN s.paid_through>now() THEN 'Your benefits last until '||to_char(s.paid_through AT TIME ZONE 'UTC','FMMonth FMDD, YYYY')||', and you' ELSE 'You' END||' won''t be charged again.','url','/wallet') FROM channel_subs s JOIN users o ON o.id=s.channel_id LEFT JOIN channel_users c ON c.id=s.channel_id WHERE s.stripe_subscription=$1 ON CONFLICT DO NOTHING")
                    .bind(&subscription).execute(&mut *tx).await?;
            }
            mark_stopped(&mut tx, &subscription, ended, !gone).await?;
            tx.commit().await?;
            Ok(())
        }
        .await;
        outcome = outcome.and(stopped);
    }
    outcome
}
/// The card subscriptions `stop_restricted` ends ($1: `safety::indefinite`). Not ones already
/// stopped, unless only a deletion since cancelled stopped them: those would come back. While the
/// subscriber's account is deleted they are `stop_deleted`'s.
const RESTRICTED: &str = "s.stripe_subscription IS NOT NULL AND (NOT s.cancel_at_period_end OR s.stopped_by_deletion)
    AND EXISTS(SELECT 1 FROM users u WHERE u.id=s.user_id AND u.deleted_at IS NULL)
    AND EXISTS(SELECT 1 FROM profiles p WHERE p.user_id IN (s.user_id,s.channel_id) AND p.restricted_until>=$1)";
/// Ends every card subscription from or to an account restricted with no end date (Joe, December
/// 23, 2026); a restriction that has an end date stops nothing. It ends at Stripe now, not with the
/// month, so no renewal, retried card or kept gift's first charge can still land. `paid_through`
/// stands, so the paid month runs on, and once the restriction is lifted the member can subscribe
/// again without waiting for it to run out. Forgetting the subscription and queueing its one email
/// commit together, so neither happens twice. Runs on every jobs pass; an error leaves the rest for
/// the next pass. A pass takes at most 10, since each waits for Stripe and outgoing mail shares the
/// loop (20 a pass, these first); picked at random, so ones Stripe refuses never hold up the rest.
pub async fn stop_restricted(app: &App) -> Res<()> {
    // RESTRICTED is fixed SQL; every value is bound.
    let due: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT s.stripe_subscription FROM channel_subs s WHERE {RESTRICTED} ORDER BY random() LIMIT 10"
    )))
    .bind(crate::safety::indefinite())
    .fetch_all(&app.db)
    .await?;
    let mut outcome = Ok(());
    for subscription in due {
        let stopped: Res<()> = async {
            let mut tx = app.db.begin().await?;
            // Checked again under the row's lock, since the restriction may have been lifted. The
            // lock also holds Stripe's webhook for this row until the email is queued.
            let row: Option<(String, String, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT s.user_id,s.channel_id,s.paid_through FROM channel_subs s WHERE s.stripe_subscription=$2 AND {RESTRICTED} FOR UPDATE OF s"
            )))
            .bind(crate::safety::indefinite())
            .bind(&subscription)
            .fetch_optional(&mut *tx)
            .await?;
            let Some((user, channel, paid_through)) = row else {
                return Ok(());
            };
            stripe::cancel(&app.http, &app.config.stripe, &subscription).await?;
            mark_stopped(&mut tx, &subscription, true, false).await?;
            let name: String =
                sqlx::query_scalar("SELECT display_name FROM channel_users WHERE id=$1")
                    .bind(&channel)
                    .fetch_one(&mut *tx)
                    .await?;
            let why = if support::restricted_for_good(&mut tx, &channel).await? {
                "The channel is unavailable.".to_owned()
            } else {
                support::standing_reason(app)
            };
            let what = format!("Your subscription to {name}");
            support::stopped_notice(app, &mut tx, &user, &what, &why, paid_through).await?;
            tx.commit().await?;
            Ok(())
        }
        .await;
        outcome = outcome.and(stopped);
    }
    outcome
}
/// Turns renewal back on where `stop_deleted` stopped it only because the subscriber's account
/// was pending deletion, once that deletion is cancelled. A channel about to be erased stays
/// stopped, and so does anything `stop_restricted` is about to end. Runs when an account is restored and on every jobs pass; an error leaves the rest for
/// the next pass.
pub async fn resume_restored(app: &App) -> Res<()> {
    let due: Vec<String> = sqlx::query_scalar("SELECT s.stripe_subscription FROM channel_subs s JOIN users u ON u.id=s.user_id JOIN users c ON c.id=s.channel_id WHERE u.deleted_at IS NULL AND s.stopped_by_deletion AND s.stripe_subscription IS NOT NULL AND s.paid_through>now() AND (c.deleted_at IS NULL OR c.deleted_at>now()-interval '14 days') AND NOT EXISTS(SELECT 1 FROM profiles p WHERE p.user_id IN (s.user_id,s.channel_id) AND p.restricted_until>=$1)")
        .bind(crate::safety::indefinite())
        .fetch_all(&app.db)
        .await?;
    // One subscription Stripe refuses must not hold up the rest; it keeps its mark for the next
    // pass.
    let mut outcome = Ok(());
    for subscription in due {
        let resumed: Res<()> = async {
            stripe::post(
                &app.http,
                &app.config.stripe,
                &format!("subscriptions/{subscription}"),
                &[("cancel_at_period_end", "false".into())],
                None,
            )
            .await?;
            sqlx::query("UPDATE channel_subs SET cancel_at_period_end=false,stopped_by_deletion=false,updated_at=now() WHERE stripe_subscription=$1")
                .bind(&subscription).execute(&app.db).await?;
            Ok(())
        }
        .await;
        outcome = outcome.and(resumed);
    }
    outcome
}
/// Three days before a gifted or Valor month ends, an in-site reminder offers to keep it
/// (docs/CHANNEL_ADDITIONS.md "Keep a gifted subscription"); once per month that ends. A member
/// `support::ensure_can_renew` would refuse isn't asked.
pub async fn remind(app: &App) -> Res<()> {
    sqlx::query("INSERT INTO notifications(id,user_id,kind,channel_id,event_key,payload) SELECT gen_random_uuid()::text,s.user_id,'sub_ending',s.channel_id,'sub_ending:'||s.channel_id||':'||extract(epoch FROM s.paid_through)::bigint,jsonb_build_object('title','Your '||c.display_name||' subscription ends in 3 days','body','Keep it by card; nothing is charged until it ends.','url','/'||c.username) FROM channel_subs s JOIN channel_users c ON c.id=s.channel_id AND c.eligible WHERE s.stripe_subscription IS NULL AND s.paid_through BETWEEN now()+interval '2 days' AND now()+interval '3 days' AND NOT EXISTS(SELECT 1 FROM profiles p WHERE p.user_id=s.user_id AND p.restricted_until>=$1) ON CONFLICT DO NOTHING")
        .bind(crate::safety::indefinite())
        .execute(&app.db)
        .await?;
    Ok(())
}
/// GET /api/me/subscriptions: the viewer's subscriptions for the wallet, whatever state the channel
/// is in: those inside a paid month, and `lapsed` ones whose card Stripe is still retrying, which
/// can still be charged. `available`: the channel has a page to open. `renewal_blocked`: the member
/// can't keep one by card (`support::ensure_can_renew`).
async fn my_subscriptions(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let items: Value = sqlx::query_scalar("SELECT coalesce(jsonb_agg(jsonb_build_object('username',c.username,'display_name',c.display_name,'tier',s.tier,'months',s.months,'paid_through',s.paid_through,'card',s.stripe_subscription IS NOT NULL,'auto_renew',s.stripe_subscription IS NOT NULL AND NOT s.cancel_at_period_end,'lapsed',s.paid_through<=now(),'available',c.eligible) ORDER BY s.paid_through),'[]') FROM channel_subs s JOIN channel_users c ON c.id=s.channel_id WHERE s.user_id=$1 AND (s.paid_through>now() OR s.stripe_subscription IS NOT NULL AND NOT s.cancel_at_period_end)")
        .bind(&user.id)
        .fetch_one(&app.db)
        .await?;
    let blocked = support::restricted_for_good(&mut *app.db.acquire().await?, &user.id).await?;
    Ok(Json(
        json!({"subscriptions": items, "renewal_blocked": blocked}),
    ))
}

/// `customer.subscription.updated` / `.deleted`: auto-renewal state; an ended subscription keeps
/// its benefits until the paid period runs out.
pub(crate) async fn subscription_changed(
    tx: &mut PgConnection,
    kind: &str,
    sub: &Value,
) -> Res<()> {
    let id = sub["id"].as_str().unwrap_or_default();
    let ended = kind == "customer.subscription.deleted"
        || matches!(
            sub["status"].as_str(),
            Some("canceled" | "incomplete_expired" | "unpaid")
        );
    if ended {
        sqlx::query("UPDATE channel_subs SET stripe_subscription=NULL,cancel_at_period_end=false,updated_at=now() WHERE stripe_subscription=$1")
            .bind(id).execute(tx).await?;
    } else {
        sqlx::query("UPDATE channel_subs SET cancel_at_period_end=$2,updated_at=now() WHERE stripe_subscription=$1")
            .bind(id).bind(sub["cancel_at_period_end"].as_bool().unwrap_or(false))
            .execute(tx).await?;
    }
    Ok(())
}

/// A fully refunded subscription payment (or one lost to a dispute) that paid for the current
/// period ends the benefits now and stops renewal; an older month's refund leaves a later paid month alone (as supporters do).
pub(crate) async fn refunded_in_full(app: &App, tx: &mut PgConnection, intent: &str) -> Res<()> {
    let Some((channel, user, latest)): Option<(String, String, bool)> = sqlx::query_as("SELECT i.channel_id,i.user_id,NOT EXISTS(SELECT 1 FROM sub_invoices l WHERE l.channel_id=i.channel_id AND l.user_id=i.user_id AND l.amount_cents>0 AND l.created_at>i.created_at) FROM sub_invoices i WHERE i.payment_intent=$1")
        .bind(intent)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(());
    };
    if !latest {
        return Ok(());
    }
    let renewing: Option<String> = sqlx::query_scalar("UPDATE channel_subs SET paid_through=least(paid_through,now()),cancel_at_period_end=true,updated_at=now() WHERE channel_id=$1 AND user_id=$2 RETURNING stripe_subscription")
        .bind(&channel)
        .bind(&user)
        .fetch_optional(&mut *tx)
        .await?
        .flatten();
    // Nothing more is charged for a payment taken back. A Stripe error fails the webhook, which
    // Stripe then retries.
    if let Some(subscription) = renewing {
        stripe::post(
            &app.http,
            &app.config.stripe,
            &format!("subscriptions/{subscription}"),
            &[("cancel_at_period_end", "true".into())],
            None,
        )
        .await?;
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct GiftSetting {
    allow: bool,
}
/// PUT /api/me/gifts: whether the viewer can receive gift subs.
async fn gift_setting(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<GiftSetting>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    sqlx::query("UPDATE users SET allow_gifts=$2 WHERE id=$1")
        .bind(&user.id)
        .bind(input.allow)
        .execute(&app.db)
        .await?;
    Ok(Json(json!({"allow_gifts": input.allow})))
}

pub fn routes() -> Router<App> {
    Router::new()
        .route(
            "/api/channels/{username}/subscription",
            get(status).post(subscribe),
        )
        .route(
            "/api/channels/{username}/subscription/upgrade",
            post(upgrade),
        )
        .route("/api/channels/{username}/subscription/cancel", post(cancel))
        .route("/api/channels/{username}/gifts", post(gift))
        .route("/api/me/gifts", put(gift_setting))
        .route("/api/me/subscriptions", get(my_subscriptions))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers_and_prices() {
        assert!(tier(0).is_err() && tier(4).is_err());
        assert_eq!((price(1), price(2), price(3)), (499, 999, 2_499));
        // A Scout's 65% of a $4.99 month, in tenths of a cent: $3.2435 → 3243.
        assert_eq!(499 * 10 * tiers::SPLITS[0] / 100, 3_243);
        // Pooled money splits exactly.
        let members = ["a".to_string(), "b".to_string(), "c".to_string()];
        let parts = split_equally(&members, 100);
        assert_eq!(
            parts.iter().map(|p| p.1).collect::<Vec<_>>(),
            vec![34, 33, 33]
        );
    }
}
