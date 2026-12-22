//! Payouts (docs/SUPPORT.md "Payouts"): payday every 2 weeks pays the creator's whole available
//! balance by Stripe transfer to their Express account; between paydays Early Pay withdraws up to
//! 75% of what was earned since the last payday (minus earlier Early Pay), at most once a day,
//! standard (free) or instant (Stripe's 1% fee, paid by the creator). The remaining 25% covers
//! refunds and disputes; a negative balance is recovered from later earnings before any payout.
//! Earnings from card payments settle for `SETTLE_DAYS` before either pays them.
use crate::{
    App, ledger,
    profiles::{self, Fail, Res},
    security as sec, stripe,
};
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Duration, TimeZone, Utc};
use chrono_tz::America::New_York;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::sync::atomic::{AtomicI64, Ordering};

pub const EARLY_PERCENT: i64 = 75;
pub const INSTANT_FEE_PERCENT: i64 = 1;
const PERIOD_DAYS: i64 = 14;
/// How long a card payment takes to settle at Stripe, and a stolen card a few days to show.
const SETTLE_DAYS: i32 = 5;

/// Payday `n`: the first is Friday, October 9, 2026, then every 14 days, always at noon Eastern
/// (16:00 UTC in daylight time, 17:00 in standard time).
fn payday_at(n: i64) -> DateTime<Utc> {
    let day =
        chrono::NaiveDate::from_ymd_opt(2026, 10, 9).unwrap() + Duration::days(PERIOD_DAYS * n);
    New_York
        .from_local_datetime(&day.and_hms_opt(12, 0, 0).unwrap())
        .unwrap()
        .with_timezone(&Utc)
}
/// The number of the most recent payday at or before `now` (-1 before the first).
fn period(now: DateTime<Utc>) -> i64 {
    let n = (now - payday_at(0)).num_days().div_euclid(PERIOD_DAYS);
    (if now < payday_at(n) { n - 1 } else { n }).max(-1)
}
/// The most recent payday at or before `now` (None before the first).
pub fn last_payday(now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let n = period(now);
    (n >= 0).then(|| payday_at(n))
}
pub fn next_payday(now: DateTime<Utc>) -> DateTime<Utc> {
    payday_at(period(now) + 1)
}

fn earnings(user: &str) -> String {
    format!("usd:earnings:{user}")
}
/// The creator's Express account, when payouts are enabled on it.
async fn account(db: &mut PgConnection, user: &str) -> Res<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT stripe_account FROM payout_accounts WHERE user_id=$1 AND payouts_enabled",
    )
    .bind(user)
    .fetch_optional(db)
    .await?)
}
/// Staff can hold payouts on an open or actioned integrity case (dismissing clears the hold).
async fn held(db: &mut PgConnection, user: &str) -> Res<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM integrity_cases WHERE owner_id=$1 AND hold_payouts)",
    )
    .bind(user)
    .fetch_one(db)
    .await?)
}
/// Whole cents payable now: earnings (rounded down only here) less payouts still pending. One
/// statement, so one snapshot: finish() moves a run from pending to the ledger without the payout
/// lock, and two reads could see it in neither place and pay it again.
async fn available(db: &mut PgConnection, user: &str) -> Res<i64> {
    let (balance, pending): (i64, i64) = sqlx::query_as("SELECT (SELECT coalesce(sum(amount),0) FROM ledger_entries WHERE account=$1 AND unit='usd')::bigint, (SELECT coalesce(sum(amount_cents+fee_cents),0) FROM payout_runs WHERE user_id=$2 AND status='pending')::bigint")
        .bind(earnings(user)).bind(user).fetch_one(db).await?;
    Ok((balance.div_euclid(10) - pending).max(0))
}
/// The creator's last payday: when its run paid them (its scheduled time if nothing was sent, the
/// epoch before the first) and the earnings, in tenths of a cent, it left unpaid. Paydays before
/// settling began (December 21, 2026) paid everything, so what was left is counted, not assumed.
async fn left_by_payday(db: &mut PgConnection, user: &str) -> Res<(DateTime<Utc>, i64)> {
    Ok(sqlx::query_as("WITH p AS (SELECT coalesce(max(created_at),$2) AS at FROM payout_runs WHERE user_id=$1 AND kind='payday' AND status<>'failed' AND created_at>=$2)
        SELECT at,greatest(0,(SELECT coalesce(sum(e.amount),0) FROM ledger_entries e JOIN ledger_transactions t ON t.id=e.transaction_id WHERE e.account=$3 AND e.unit='usd' AND t.kind<>'payout' AND t.created_at<=at)
            -(SELECT coalesce(sum(amount_cents+fee_cents),0)*10 FROM payout_runs WHERE user_id=$1 AND status<>'failed' AND created_at<=at))::bigint FROM p")
        .bind(user).bind(last_payday(Utc::now()).unwrap_or_default()).bind(earnings(user)).fetch_one(db).await?)
}
/// Earnings (tenths of a cent) still settling: (what the last payday left settling, all now).
/// They come from card payments, Valor spent by someone who bought some in those days, and ads
/// whose campaign was paid for in those days. They stay in the balance and are paid later.
// ponytail: a refund of a payment that is still settling isn't netted here, so a payout can run
// short by that amount until the payment is `SETTLE_DAYS` old.
async fn settling(
    db: &mut PgConnection,
    user: &str,
    (payday, left): (DateTime<Utc>, i64),
) -> Res<(i64, i64)> {
    let (then, older, newer): (i64, i64, i64) = sqlx::query_as("WITH buys AS MATERIALIZED (SELECT detail->>'user' AS buyer,created_at FROM ledger_transactions WHERE kind IN ('valor_purchase','store_purchase') AND created_at>$2-make_interval(days=>$3)),
        earned AS (SELECT e.amount,t.created_at,CASE
                WHEN t.kind IN ('sub_payment','gift_purchase') THEN t.created_at
                WHEN t.kind='ad_impression' THEN (SELECT paid_at FROM ad_campaigns WHERE id=t.detail->>'campaign')
                WHEN t.kind IN ('tribute','valor_sub','valor_gift') THEN (SELECT max(b.created_at) FROM buys b WHERE b.buyer=t.detail->>'from' AND b.created_at<=t.created_at)
            END AS paid_at FROM ledger_entries e JOIN ledger_transactions t ON t.id=e.transaction_id
            WHERE e.account=$1 AND e.unit='usd' AND e.amount>0 AND t.created_at>$2-make_interval(days=>$3))
        SELECT coalesce(sum(amount) FILTER (WHERE created_at<=$2 AND paid_at>$2-make_interval(days=>$3)),0)::bigint,
            coalesce(sum(amount) FILTER (WHERE created_at<=$2 AND paid_at>now()-make_interval(days=>$3)),0)::bigint,
            coalesce(sum(amount) FILTER (WHERE created_at>$2 AND paid_at>now()-make_interval(days=>$3)),0)::bigint FROM earned")
        .bind(earnings(user)).bind(payday).bind(SETTLE_DAYS).fetch_one(db).await?;
    // Money a payday already sent isn't settling here any more.
    Ok((then.min(left), older.min(left) + newer))
}
/// Whole cents payday can send now: what's available less what's still settling.
async fn payable(db: &mut PgConnection, user: &str) -> Res<i64> {
    let available = available(db, user).await?;
    let payday = left_by_payday(db, user).await?;
    let (_, settling) = settling(db, user, payday).await?;
    Ok((available - (settling + 9) / 10).max(0))
}
/// (Early Pay limit in cents, whether today's Early Pay is used).
async fn early_limit(db: &mut PgConnection, user: &str) -> Res<(i64, bool)> {
    // Before the first payday, everything earned so far counts. Earned is net of the period's
    // refunds and disputes, so the 25% kept until payday is 25% of what is really owed.
    let payday = left_by_payday(db, user).await?;
    let since = payday.0;
    let earned: i64 = sqlx::query_scalar("SELECT coalesce(sum(e.amount),0)::bigint FROM ledger_entries e JOIN ledger_transactions t ON t.id=e.transaction_id WHERE e.account=$1 AND e.unit='usd' AND t.kind<>'payout' AND t.created_at>$2")
        .bind(earnings(user)).bind(since).fetch_one(&mut *db).await?;
    // What the last payday left out because it was settling counts from then on, once settled.
    let (carried, settling) = settling(db, user, payday).await?;
    let earned = earned + carried - settling;
    let used: i64 = sqlx::query_scalar("SELECT coalesce(sum(amount_cents+fee_cents),0)::bigint FROM payout_runs WHERE user_id=$1 AND kind LIKE 'early%' AND status<>'failed' AND created_at>$2")
        .bind(user).bind(since).fetch_one(&mut *db).await?;
    let today: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM payout_runs WHERE user_id=$1 AND kind LIKE 'early%' AND status<>'failed' AND created_at>=date_trunc('day', now() AT TIME ZONE 'America/New_York') AT TIME ZONE 'America/New_York')")
        .bind(user).fetch_one(&mut *db).await?;
    let cap = earned * EARLY_PERCENT / 100 / 10 - used;
    Ok((cap.min(payable(db, user).await?).max(0), today))
}

/// Records a pending run (it counts against limits at once), under the caller's payout lock.
async fn reserve(
    db: &mut PgConnection,
    user: &str,
    kind: &str,
    cents: i64,
    fee: i64,
) -> Res<String> {
    let id = profiles::new_id();
    sqlx::query(
        "INSERT INTO payout_runs(id,user_id,kind,amount_cents,fee_cents) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(&id)
    .bind(user)
    .bind(kind)
    .bind(cents)
    .bind(fee)
    .execute(db)
    .await?;
    Ok(id)
}
/// Moves the money: a transfer to the Express account (idempotent by run), then for instant
/// Early Pay an instant payout from it. Ledger entries post only after Stripe accepts. A definite
/// refusal fails the run; an unknown result (a lost response, a timeout, a Stripe error) leaves it
/// pending, still counted against the balance and the limits, and `resume` finishes it. A run is
/// never failed while Stripe might have made its transfer, so it can never be paid twice.
async fn execute(
    app: &App,
    id: &str,
    user: &str,
    account: &str,
    kind: &str,
    cents: i64,
    fee: i64,
) -> Res<()> {
    let sent = stripe::send(
        &app.http,
        &app.config.stripe,
        None,
        "transfers",
        &[
            ("amount", cents.to_string()),
            ("currency", "usd".into()),
            ("destination", account.to_string()),
            ("description", "S.V.E.R creator earnings".into()),
            ("metadata[sver_payout]", id.to_string()),
        ],
        Some(&format!("sver-payout-{id}")),
    )
    .await;
    match sent {
        stripe::Outcome::Done(transfer) => {
            finish(app, id, user, account, kind, cents, fee, &transfer).await
        }
        stripe::Outcome::Declined { fail, .. } => {
            sqlx::query(
                "UPDATE payout_runs SET status='failed',error=$2,completed_at=now() WHERE id=$1",
            )
            .bind(id)
            .bind(fail.message.as_ref())
            .execute(&app.db)
            .await?;
            eprintln!("payout_event=transfer outcome=failed kind={kind}");
            Err(fail)
        }
        stripe::Outcome::Unknown(_) => {
            sqlx::query("UPDATE payout_runs SET error=$2 WHERE id=$1 AND status='pending'")
                .bind(id)
                .bind("Waiting for Stripe to confirm. This finishes automatically.")
                .execute(&app.db)
                .await?;
            eprintln!("payout_event=transfer outcome=unknown kind={kind}");
            Ok(())
        }
    }
}
/// After the transfer exists: the instant payout for instant Early Pay, then the run and the
/// ledger in one transaction (idempotent by run, so finishing twice posts once).
#[allow(clippy::too_many_arguments)]
async fn finish(
    app: &App,
    id: &str,
    user: &str,
    account: &str,
    kind: &str,
    cents: i64,
    fee: i64,
    transfer: &Value,
) -> Res<()> {
    let (mut fee, mut payout, mut note) = (fee, None, None);
    if kind == "early_instant" {
        match stripe::post_as(
            &app.http,
            &app.config.stripe,
            Some(account),
            "payouts",
            &[
                ("amount", cents.to_string()),
                ("currency", "usd".into()),
                ("method", "instant".into()),
            ],
            Some(&format!("sver-instant-{id}")),
        )
        .await
        {
            Ok(p) => payout = p["id"].as_str().map(str::to_owned),
            // No fee for an instant payout that didn't happen; the transfer pays out as standard.
            Err(_) => {
                fee = 0;
                note = Some(
                    "Instant payout isn't available for this account, so the money arrives by standard payout and no fee was charged.",
                );
            }
        }
    }
    let mut tx = app.db.begin().await?;
    let updated = sqlx::query("UPDATE payout_runs SET status='paid',transfer_id=$2,payout_id=$3,fee_cents=$4,error=$5,completed_at=now() WHERE id=$1 AND status='pending'")
        .bind(id).bind(transfer["id"].as_str()).bind(&payout).bind(fee).bind(note)
        .execute(&mut *tx).await?.rows_affected();
    if updated == 0 {
        return Ok(());
    }
    ledger::post(
        &mut tx,
        "payout",
        &format!("payout:{id}"),
        json!({"run": id, "kind": kind, "cents": cents, "fee_cents": fee, "transfer": transfer["id"]}),
        &[
            (&earnings(user), "usd", -(cents + fee) * 10),
            ("usd:paid_out", "usd", cents * 10),
            ("usd:platform", "usd", fee * 10),
        ],
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Finishes runs left pending for over 5 minutes: a lost Stripe response, or a crash between the
/// transfer and the ledger. Stripe is asked first whether the run's transfer exists (by its
/// `sver_payout` metadata), so a retry after the idempotency key's 24 hours still can't pay
/// twice; only when it doesn't exist is the transfer sent again, with the same key.
pub async fn resume(app: &App) -> Res<()> {
    type Run = (
        String,
        String,
        String,
        i64,
        i64,
        DateTime<Utc>,
        Option<String>,
    );
    let runs: Vec<Run> = sqlx::query_as("UPDATE payout_runs r SET attempted_at=now() FROM (SELECT id FROM payout_runs WHERE status='pending' AND created_at<now()-interval '5 minutes' AND (attempted_at IS NULL OR attempted_at<now()-interval '5 minutes') ORDER BY created_at LIMIT 20 FOR UPDATE SKIP LOCKED) p WHERE r.id=p.id RETURNING r.id,r.user_id,r.kind,r.amount_cents,r.fee_cents,r.created_at,(SELECT stripe_account FROM payout_accounts a WHERE a.user_id=r.user_id)")
        .fetch_all(&app.db)
        .await?;
    for (id, user, kind, cents, fee, created, account) in runs {
        let Some(account) = account else {
            continue;
        };
        let found = stripe::get(
            &app.http,
            &app.config.stripe,
            &format!(
                "transfers?destination={account}&created[gte]={}&limit=100",
                created.timestamp() - 3600
            ),
        )
        .await;
        let Ok(list) = found else {
            eprintln!("payout_event=resume outcome=retry");
            continue;
        };
        let existing = list["data"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|t| t["metadata"]["sver_payout"].as_str() == Some(id.as_str()));
        let result = match existing {
            Some(transfer) => finish(app, &id, &user, &account, &kind, cents, fee, transfer).await,
            // Never sent yet: an integrity hold keeps it pending until staff lift the hold.
            None => {
                let mut tx = app.db.begin().await?;
                ledger::lock(&mut tx, &format!("payout:{user}")).await?;
                if held(&mut tx, &user).await? {
                    eprintln!("payout_event=resume outcome=held");
                    continue;
                }
                tx.commit().await?;
                execute(app, &id, &user, &account, &kind, cents, fee).await
            }
        };
        if result.is_err() {
            eprintln!("payout_event=resume outcome=failed kind={kind}");
        }
    }
    Ok(())
}

static LAST_MINUTE: AtomicI64 = AtomicI64::new(0);
/// From the media loop: starts the payday run once its period begins.
pub async fn tick(app: &App) -> Res<()> {
    let now = Utc::now().timestamp();
    if now - LAST_MINUTE.load(Ordering::Relaxed) < 60 {
        return Ok(());
    }
    LAST_MINUTE.store(now, Ordering::Relaxed);
    // While payouts are switched off, payday waits; its run starts once they're back on.
    if crate::switches::off(&mut *app.db.acquire().await?, "payouts").await? {
        return Ok(());
    }
    resume(app).await?;
    match last_payday(Utc::now()) {
        Some(period) => payday(app, period).await,
        None => Ok(()),
    }
}
/// Pays every enabled, unheld creator their available balance, except what's still settling, once
/// per period.
// ponytail: a crash mid-run leaves the rest of that period unpaid until the next payday (their
// balances carry over); add a resumable run if that ever matters.
pub async fn payday(app: &App, period: DateTime<Utc>) -> Res<()> {
    let started = sqlx::query(
        "INSERT INTO support_runs(kind,period) VALUES('payday',$1) ON CONFLICT DO NOTHING",
    )
    .bind(period)
    .execute(&app.db)
    .await?
    .rows_affected();
    if started == 0 {
        return Ok(());
    }
    let creators: Vec<(String, String)> =
        sqlx::query_as("SELECT user_id,stripe_account FROM payout_accounts WHERE payouts_enabled")
            .fetch_all(&app.db)
            .await?;
    let mut paid = 0;
    for (user, account) in creators {
        let mut tx = app.db.begin().await?;
        ledger::lock(&mut tx, &format!("payout:{user}")).await?;
        if held(&mut tx, &user).await? {
            continue;
        }
        let cents = payable(&mut tx, &user).await?;
        if cents < 1 {
            continue;
        }
        let id = reserve(&mut tx, &user, "payday", cents, 0).await?;
        tx.commit().await?;
        if execute(app, &id, &user, &account, "payday", cents, 0)
            .await
            .is_ok()
        {
            paid += 1;
        }
    }
    eprintln!("payout_event=payday paid={paid}");
    Ok(())
}
/// Before a deleted account is erased (profile_jobs::tick): everything it is owed is paid as one
/// `final` run, with no Early Pay limit and no fee. True only when nothing more is owed and the
/// erasure may proceed; until then the account stays, with the rows that say what it is owed.
pub async fn settle_before_erasure(app: &App, user: &str) -> Res<bool> {
    const PENDING: &str =
        "SELECT EXISTS(SELECT 1 FROM payout_runs WHERE user_id=$1 AND status='pending')";
    let mut tx = app.db.begin().await?;
    ledger::lock(&mut tx, &format!("payout:{user}")).await?;
    // Erasing would delete a run Stripe may already have paid; `resume` finishes it first.
    let pending: bool = sqlx::query_scalar(PENDING)
        .bind(user)
        .fetch_one(&mut *tx)
        .await?;
    if pending {
        return Ok(false);
    }
    let cents = available(&mut tx, user).await?;
    // ponytail: a negative balance (refunds, disputes) is a debt S.V.E.R absorbs when the
    // account is erased; recover it first if that ever matters.
    if cents < 1 {
        return Ok(true);
    }
    // Switched off or held: the money waits here, and the creator has nothing to fix.
    let off = crate::switches::off(&mut tx, "payouts").await?;
    if off || held(&mut tx, user).await? {
        eprintln!(
            "payout_event=final outcome={}",
            if off { "switched_off" } else { "held" }
        );
        return Ok(false);
    }
    let Some(account) = account(&mut tx, user).await? else {
        // Only the creator can fix this, so they are told, at most once every 7 days. The
        // statement that claims the 7 days also reads the address.
        let email: Option<String> = sqlx::query_scalar("UPDATE users SET erasure_payout_notice_at=now() WHERE id=$1 AND (erasure_payout_notice_at IS NULL OR erasure_payout_notice_at<=now()-interval '7 days') RETURNING email::text")
            .bind(user).fetch_optional(&mut *tx).await?;
        if let Some(email) = email {
            let body = format!(
                "Your S.V.E.R account is scheduled to be erased, and it still has ${}.{:02} in earnings.\n\nWe can't send them until payouts work again on your Stripe Express account. Sign in to Stripe at https://connect.stripe.com/express_login to fix it.\n\nOnce payouts work, we'll pay you and then finish erasing the account.",
                cents / 100,
                cents % 100
            );
            // jobs returns the crate-level Result, not Res, so its error isn't passed on with `?`.
            // A notice that can't be queued leaves the transaction uncommitted, and the next
            // pass tries again.
            let queued = crate::jobs::queue_address(
                app,
                &mut tx,
                Some(user),
                &email,
                "Your S.V.E.R earnings are waiting",
                &body,
            )
            .await
            .is_ok();
            if queued {
                tx.commit().await?;
                eprintln!("payout_event=final outcome=notice");
            } else {
                eprintln!("payout_event=final outcome=notice_retry");
            }
        }
        return Ok(false);
    };
    // A declined transfer isn't sent again on every pass: one try a day.
    let declined: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM payout_runs WHERE user_id=$1 AND kind='final' AND status='failed' AND completed_at>now()-interval '24 hours')")
        .bind(user).fetch_one(&mut *tx).await?;
    if declined {
        return Ok(false);
    }
    let id = reserve(&mut tx, user, "final", cents, 0).await?;
    tx.commit().await?;
    execute(app, &id, user, &account, "final", cents, 0).await?;
    // Stripe accepted: nothing is owed, and the account can be erased in this pass. An unknown
    // result left the run pending, so the account waits for `resume`.
    let mut tx = app.db.begin().await?;
    ledger::lock(&mut tx, &format!("payout:{user}")).await?;
    let pending: bool = sqlx::query_scalar(PENDING)
        .bind(user)
        .fetch_one(&mut *tx)
        .await?;
    Ok(!pending && available(&mut tx, user).await? == 0)
}

async fn summary_json(app: &App, user: &str) -> Res<Value> {
    let mut db = app.db.acquire().await?;
    let (limit, today) = early_limit(&mut db, user).await?;
    let pending: i64 = sqlx::query_scalar("SELECT coalesce(sum(amount_cents+fee_cents),0)::bigint FROM payout_runs WHERE user_id=$1 AND status='pending'")
        .bind(user).fetch_one(&mut *db).await?;
    let history: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',id,'kind',kind,'amount_cents',amount_cents,'fee_cents',fee_cents,'status',status,'error',error,'created_at',created_at) FROM payout_runs WHERE user_id=$1 ORDER BY created_at DESC LIMIT 20")
        .bind(user).fetch_all(&mut *db).await?;
    let available = available(&mut db, user).await?;
    Ok(json!({
        // The whole balance: the account-deletion message counts it too.
        "available_cents": available,
        "settling_cents": (available - payable(&mut db, user).await?).max(0),
        "pending_cents": pending,
        "next_payday": next_payday(Utc::now()),
        "early": {"limit_cents": limit, "used_today": today, "percent": EARLY_PERCENT, "instant_fee_percent": INSTANT_FEE_PERCENT},
        "enabled": account(&mut db, user).await?.is_some(),
        "held": held(&mut db, user).await?,
        "history": history,
    }))
}
/// GET /api/me/payouts/summary: balance, next payday, Early Pay and history.
async fn summary(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    Ok(Json(summary_json(&app, &user.id).await?))
}

#[derive(Deserialize)]
pub struct Early {
    method: String,
}
/// POST /api/me/payouts/early: withdraws the whole Early Pay limit now.
async fn early(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Early>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    crate::switches::guard(&mut *app.db.acquire().await?, "payouts").await?;
    let kind = match input.method.as_str() {
        "standard" => "early_standard",
        "instant" => "early_instant",
        _ => return Err(Fail::field("method", "Choose standard or instant.")),
    };
    sec::reserve(&app, vec![format!("early-pay:{}", user.id)], 5, 3600).await?;
    let mut tx = app.db.begin().await?;
    ledger::lock(&mut tx, &format!("payout:{}", user.id)).await?;
    let Some(account) = account(&mut tx, &user.id).await? else {
        return Err(Fail::conflict("Finish payout setup first."));
    };
    if held(&mut tx, &user.id).await? {
        return Err(Fail::denied(
            "Payouts are on hold for a staff review of your streams.",
        ));
    }
    let (limit, today) = early_limit(&mut tx, &user.id).await?;
    if today {
        return Err(Fail::conflict("You've already used Early Pay today."));
    }
    // The instant fee comes out of the withdrawal: 1%, rounded up to the cent.
    let fee = if kind == "early_instant" {
        (limit * INSTANT_FEE_PERCENT + 99) / 100
    } else {
        0
    };
    let cents = limit - fee;
    if cents < 1 {
        return Err(Fail::conflict(
            "Nothing is available for Early Pay right now.",
        ));
    }
    let id = reserve(&mut tx, &user.id, kind, cents, fee).await?;
    tx.commit().await?;
    execute(&app, &id, &user.id, &account, kind, cents, fee).await?;
    Ok(Json(summary_json(&app, &user.id).await?))
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/me/payouts/summary", get(summary))
        .route("/api/me/payouts/early", post(early))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paydays_every_two_weeks() {
        let first = payday_at(0);
        assert_eq!(last_payday(first - Duration::seconds(1)), None);
        assert_eq!(next_payday(first - Duration::days(3)), first);
        assert_eq!(next_payday(first - Duration::days(30)), first);
        assert_eq!(last_payday(first + Duration::days(13)), Some(first));
        let second = first + Duration::days(14);
        assert_eq!(last_payday(second), Some(second));
        assert_eq!(next_payday(second + Duration::hours(1)), payday_at(2));
    }

    #[test]
    fn paydays_stay_at_noon_eastern() {
        let at = |m, d, h| Utc.with_ymd_and_hms(2026, m, d, h, 0, 0).unwrap();
        assert_eq!(payday_at(0), at(10, 9, 16));
        assert_eq!(payday_at(3), at(11, 20, 17));
        // 16:30 UTC on November 20 is still before that day's payday.
        let early = at(11, 20, 16) + Duration::minutes(30);
        assert_eq!(last_payday(early), Some(at(11, 6, 17)));
        assert_eq!(next_payday(early), at(11, 20, 17));
    }
}
