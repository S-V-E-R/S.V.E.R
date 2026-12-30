//! Mail queuing and delivery, and `tick`: the pass `main.rs` runs every 30 seconds, which calls
//! each module's maintenance and clears expired rows.
use crate::{App, Result, auth::User, security as sec};
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection};

pub async fn queue_email(app: &App, db: &mut PgConnection, user: &User, kind: &str) -> Result<()> {
    let token = sec::token();
    let hours = if kind == "verify" { 24.0 } else { 1.0 };
    let page = if kind == "verify" { "verify" } else { "reset" };
    let subject = if kind == "verify" {
        "Verify your S.V.E.R email"
    } else {
        "Reset your S.V.E.R password"
    };
    sqlx::query("DELETE FROM challenges WHERE user_id=$1 AND kind=$2")
        .bind(&user.id)
        .bind(kind)
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT INTO challenges(token_hash,user_id,kind,auth_version,expires_at) VALUES($1,$2,$3,$4,now()+make_interval(hours=>$5))")
        .bind(sec::digest(&token)).bind(&user.id).bind(kind).bind(user.auth_version).bind(hours as i32).execute(&mut *db).await?;
    let payload = json!({"to":[user.email],"subject":subject,"text":format!("{subject}\n\n{}/{page}#token={token}\n\nThis link expires in {hours} hour(s). If you did not request this, ignore this email.",app.config.origin)});
    sqlx::query("INSERT INTO mail_jobs(id,user_id,payload,expires_at) VALUES($1,$2,$3,now()+make_interval(hours=>$4))")
        .bind(uuid::Uuid::new_v4().to_string()).bind(&user.id).bind(sec::seal(app,"mail",&payload.to_string())?).bind(hours as i32).execute(db).await?;
    Ok(())
}
/// The share of a day's emails, in percent, that go-live and digest emails may use.
const BULK_SHARE: i64 = 60;
#[derive(FromRow)]
struct Mail {
    id: String,
    payload: String,
    attempts: i32,
    retry_until_expiry: bool,
}
/// Transactional mail for a contact who may not have a S.V.E.R account.
pub async fn queue_address(
    app: &App,
    db: &mut PgConnection,
    user_id: Option<&str>,
    email: &str,
    subject: &str,
    body: &str,
) -> Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    let payload = json!({"to":[email],"subject":subject,"text":body});
    sqlx::query("INSERT INTO mail_jobs(id,user_id,payload,expires_at,retry_until_expiry) VALUES($1,$2,$3,now()+interval '7 days',true)")
        .bind(&id).bind(user_id).bind(sec::seal(app,"mail",&payload.to_string())?).execute(db).await?;
    Ok(id)
}
/// Existing account notices keep their normal retry budget unless a removal case owns them.
pub async fn removal_notice(db: &mut PgConnection, id: &str) -> Result<()> {
    sqlx::query("UPDATE mail_jobs SET retry_until_expiry=true,expires_at=greatest(expires_at,created_at+interval '7 days') WHERE id=$1")
        .bind(id).execute(db).await?;
    Ok(())
}
pub async fn tick(app: &App) -> Result<()> {
    if crate::factions::tick(app).await.is_err() {
        eprintln!("faction_event=checkpoint outcome=retry");
    }
    if crate::factions::pay_rewards(app).await.is_err() {
        eprintln!("faction_event=season_valor outcome=retry");
    }
    if crate::staff_push::signups(app).await.is_err() {
        eprintln!("staff_push_event=signups outcome=retry");
    }
    // Deliver urgent notices before historical media indexing or other maintenance work.
    if crate::staff_push::tick(app).await.is_err() {
        eprintln!("staff_push_event=delivery outcome=retry");
    }
    if crate::alerts::fan_out(app).await.is_err() {
        eprintln!("alerts_event=fan_out outcome=retry");
    }
    // Like every step above: a mail problem is retried next pass and never stops the maintenance
    // that follows (hold releases, removals, erasure, cleanup).
    send_mail(app).await;
    if crate::videos::copyright::tick(app).await.is_err() {
        eprintln!("copyright_event=maintenance outcome=retry");
    }
    if crate::alerts::deliver(app).await.is_err() {
        eprintln!("alerts_event=push outcome=retry");
    }
    if crate::take_down::tick(app).await.is_err() {
        eprintln!("take_down_event=maintenance outcome=retry");
    }
    if crate::integrity::tick(app).await.is_err() {
        eprintln!("integrity_event=maintenance outcome=retry");
    }
    if crate::analytics::tick(app).await.is_err() {
        eprintln!("analytics_event=retention outcome=retry");
    }
    if crate::analytics::rollup::tick(app).await.is_err() {
        eprintln!("analytics_event=rollup outcome=retry");
    }
    // After the rollup: a month's last day is read from its daily totals.
    if crate::recaps::tick(app).await.is_err() {
        eprintln!("recaps_event=close outcome=retry");
    }
    if crate::commands::tick(app).await.is_err() {
        eprintln!("commands_event=timers outcome=retry");
    }
    if crate::seats::tick(app).await.is_err() {
        eprintln!("wall_event=maintenance outcome=retry");
    }
    if crate::adnet::tick(app).await.is_err() {
        eprintln!("adnet_event=maintenance outcome=retry");
    }
    if crate::app_store::tick(app).await.is_err() {
        eprintln!("store_event=maintenance outcome=retry");
    }
    if crate::adserve::tick(app).await.is_err() {
        eprintln!("adserve_event=maintenance outcome=retry");
    }
    if crate::open_data::tick(app).await.is_err() {
        eprintln!("open_data_event=compute outcome=retry");
    }
    if crate::subs::remind(app).await.is_err() {
        eprintln!("subs_event=reminder outcome=retry");
    }
    if crate::boards::tick(app).await.is_err() {
        eprintln!("board_event=release outcome=retry");
    }
    if crate::plays::tick(app).await.is_err() {
        eprintln!("plays_event=health outcome=retry");
    }
    // Only this rebuild database is touched. Future modules extend the user FK erasure policy.
    // Module 2 erasure steps run first so holds, report closures and counts are kept consistent.
    if crate::squads::tick(app).await.is_err() {
        eprintln!("squad maintenance failed; retrying next pass");
    }
    if crate::guilds::tick(app).await.is_err() {
        eprintln!("guild_event=maintenance outcome=retry");
    }
    let _ = sqlx::query("DELETE FROM oauth_devices WHERE expires_at<now()-interval '1 hour'")
        .execute(&app.db)
        .await;
    let _ = sqlx::query("DELETE FROM oauth_codes WHERE expires_at<now()")
        .execute(&app.db)
        .await;
    let _ = sqlx::query("DELETE FROM oauth_app_codes WHERE expires_at<now()")
        .execute(&app.db)
        .await;
    if crate::events::prune(app).await.is_err() {
        eprintln!("events_event=prune outcome=retry");
    }
    if crate::dms::tick(app).await.is_err() {
        eprintln!("dm_event=expiry outcome=retry");
    }
    // Renewals a deleted account pays for stop before anything is erased; while Stripe can't be
    // reached, erasure waits for the next pass rather than orphan a subscription that still bills.
    if renewals(app).await {
        // Accounts are only ever removed through `erase` (50 a pass), which queues their media and
        // recordings for deletion; a larger backlog waits for the next passes.
        if crate::profile_jobs::tick(app).await.is_err() {
            eprintln!("profile_event=maintenance outcome=retry");
        }
    }
    if crate::chat::expire(app).await.is_err() {
        eprintln!("chat_event=expiry outcome=retry");
    }
    if crate::linked_chat::expire(app).await.is_err() {
        eprintln!("linked_chat_event=expiry outcome=retry");
    }
    // The steps below still end the pass on failure, so they run last.
    let mut tx = app.db.begin().await?;
    let expired: Vec<String> =
        sqlx::query_scalar("DELETE FROM mail_jobs WHERE expires_at<=now() RETURNING id")
            .fetch_all(&mut *tx)
            .await?;
    for id in expired {
        crate::take_down::notice_result(&mut tx, &id, "expired", false).await?;
        crate::videos::copyright::mail_result(&mut tx, &id, "expired").await?;
    }
    tx.commit().await?;
    for table in [
        "challenges",
        "oauth_states",
        "oauth_signups",
        "sessions",
        "rate_limits",
    ] {
        // The table comes from the fixed maintenance list above.
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE expires_at<=now()"
        )))
        .execute(&app.db)
        .await?;
    }
    Ok(())
}

/// The jobs pass's card renewal steps, in order: stop those of restricted accounts, bring back those
/// of restored ones, stop those of deleted ones. False while a deleted account's still renew.
pub async fn renewals(app: &App) -> bool {
    // Card subscriptions from or to an account restricted with no end date stop, with one email.
    if crate::subs::stop_restricted(app).await.is_err() {
        eprintln!("subs_event=stop_restricted outcome=retry");
    }
    if crate::supporters::stop_restricted(app).await.is_err() {
        eprintln!("supporters_event=stop_restricted outcome=retry");
    }
    // Renewals stopped for a deletion that was since cancelled come back. This never holds up the
    // pass, and runs before the stop below so that one has the last word on a channel being erased.
    if crate::subs::resume_restored(app).await.is_err() {
        eprintln!("subs_event=resume_restored outcome=retry");
    }
    if crate::supporters::resume_restored(app).await.is_err() {
        eprintln!("supporters_event=resume_restored outcome=retry");
    }
    let stopped = crate::subs::stop_deleted(app).await.is_ok()
        && crate::supporters::stop_deleted(app).await.is_ok();
    if !stopped {
        eprintln!("subs_event=stop_deleted outcome=retry");
    }
    stopped
}

/// Sends what is due: account mail, then go-live and digest emails.
pub async fn send_mail(app: &App) {
    if deliver_mail(app).await.is_err() {
        eprintln!("mail_event=delivery outcome=retry");
    }
    if deliver_bulk(app).await.is_err() {
        eprintln!("mail_event=bulk outcome=retry");
    }
}
/// Go-live and digest emails, after everyone's account mail: up to 100 in one request (Resend's
/// batch limit) and ten requests a pass, so they never use up its requests per second. They stop
/// at `BULK_SHARE` of the day's emails; what is left is for account mail.
async fn deliver_bulk(app: &App) -> Result<()> {
    if app.config.resend_key.is_empty() {
        return Ok(());
    }
    for _ in 0..10 {
        // Emails in a group that is named but not yet sent already have their share of the day.
        let (sent, waiting): (i64, i64) = sqlx::query_as("SELECT coalesce((SELECT sent::bigint FROM mail_days WHERE day=current_date),0),(SELECT count(*) FROM mail_jobs WHERE bulk AND batch IS NOT NULL AND attempts<10 AND expires_at>now())")
            .fetch_one(&app.db)
            .await?;
        let (left, share) = match app.config.mail_daily_limit {
            0 => (i64::MAX, 100),
            limit => (limit - sent, limit * BULK_SHARE / 100 - sent - waiting),
        };
        // Groups are named and saved before anything is sent; see migration 0240. People no push
        // can reach come first, in case the day's emails run out.
        sqlx::query("UPDATE mail_jobs SET batch=$1 WHERE id IN (SELECT id FROM mail_jobs WHERE bulk AND batch IS NULL AND available_at<=now() AND expires_at>now() ORDER BY EXISTS(SELECT 1 FROM push_subscriptions p WHERE p.user_id=mail_jobs.user_id) OR EXISTS(SELECT 1 FROM expo_devices d WHERE d.user_id=mail_jobs.user_id),available_at,id LIMIT $2)")
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(share.clamp(0, 100))
            .execute(&app.db)
            .await?;
        let mut tx = app.db.begin().await?;
        let mails: Vec<(String, String, String, i32)> = sqlx::query_as("SELECT id,batch,payload,attempts FROM mail_jobs WHERE batch=(SELECT batch FROM mail_jobs WHERE bulk AND batch IS NOT NULL AND available_at<=now() AND attempts<10 AND expires_at>now() ORDER BY attempts,available_at LIMIT 1) ORDER BY id FOR UPDATE")
            .fetch_all(&mut *tx)
            .await?;
        let Some((_, batch, _, attempts)) = mails.first() else {
            return Ok(());
        };
        // Account mail sent since the group was named doesn't hold it back, unless the day is full.
        if mails.len() as i64 > left {
            return Ok(());
        }
        let (batch, attempts) = (batch.clone(), *attempts);
        let (mut messages, mut unreadable) = (Vec::new(), Vec::new());
        for (id, _, payload, _) in &mails {
            let opened = sec::unseal(app, "mail", payload)
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok());
            match opened {
                Some(mut message) => {
                    message["from"] = json!(app.config.mail_from);
                    messages.push(message);
                }
                None => unreadable.push(id),
            }
        }
        if !unreadable.is_empty() {
            sqlx::query("DELETE FROM mail_jobs WHERE id=ANY($1)")
                .bind(&unreadable)
                .execute(&mut *tx)
                .await?;
            eprintln!("mail_event=unreadable outcome=dropped");
        }
        let status = if messages.is_empty() {
            None
        } else {
            app.http
                .post(format!("{}/batch", app.config.resend_url))
                .bearer_auth(&app.config.resend_key)
                .header("Idempotency-Key", &batch)
                .json(&messages)
                .send()
                .await
                .ok()
                .map(|r| r.status())
        };
        if messages.is_empty() || status.is_some_and(|s| s.is_success()) {
            sqlx::query("DELETE FROM mail_jobs WHERE batch=$1")
                .bind(&batch)
                .execute(&mut *tx)
                .await?;
            count_sent(&mut tx, messages.len()).await?;
        } else {
            // A refused group may hold one bad address: each email then goes alone, so the rest
            // still arrive. Anything else retries as the same group, a 409 included: the provider
            // already has that key, so sending those emails alone could repeat them.
            let split =
                mails.len() > 1 && status.is_some_and(|s| matches!(s.as_u16(), 400 | 413 | 422));
            let delay = (30_i32 * 2_i32.pow(attempts.min(6) as u32)).min(1800);
            sqlx::query("UPDATE mail_jobs SET attempts=attempts+1,batch=CASE WHEN $2 THEN id ELSE batch END,available_at=now()+make_interval(secs=>CASE WHEN $2 THEN 0 ELSE $3 END) WHERE batch=$1")
                .bind(&batch)
                .bind(split)
                .bind(f64::from(delay))
                .execute(&mut *tx)
                .await?;
            eprintln!("mail_event=bulk outcome=retry");
        }
        tx.commit().await?;
        // Refused for going too fast, or unreachable: the next pass is soon enough.
        if status.is_none_or(|s| s.as_u16() == 429 || s.is_server_error()) && !messages.is_empty() {
            return Ok(());
        }
    }
    Ok(())
}

async fn count_sent(db: &mut PgConnection, emails: usize) -> Result<()> {
    sqlx::query("INSERT INTO mail_days(sent) VALUES($1) ON CONFLICT(day) DO UPDATE SET sent=mail_days.sent+EXCLUDED.sent")
        .bind(emails as i32)
        .execute(db)
        .await?;
    Ok(())
}

async fn deliver_mail(app: &App) -> Result<()> {
    if app.config.resend_key.is_empty() {
        return Ok(());
    }
    for _ in 0..20 {
        let mut tx = app.db.begin().await?;
        let mail:Option<Mail>=sqlx::query_as("SELECT * FROM mail_jobs WHERE NOT bulk AND available_at<=now() AND (attempts<10 OR retry_until_expiry) AND expires_at>now() ORDER BY attempts,retry_until_expiry DESC,available_at FOR UPDATE SKIP LOCKED LIMIT 1").fetch_optional(&mut *tx).await?;
        let Some(mail) = mail else {
            return Ok(());
        };
        // A row that can't be opened (a key change, a corrupt payload) can never be sent: it fails
        // now instead of being picked first on every pass until it expires.
        let opened = sec::unseal(app, "mail", &mail.payload)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok());
        let Some(mut payload) = opened else {
            crate::take_down::notice_result(&mut tx, &mail.id, "failed", true).await?;
            crate::videos::copyright::mail_result(&mut tx, &mail.id, "failed").await?;
            sqlx::query("DELETE FROM mail_jobs WHERE id=$1")
                .bind(&mail.id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            eprintln!("mail_event=unreadable outcome=dropped");
            continue;
        };
        payload["from"] = json!(app.config.mail_from);
        let delivered = app
            .http
            .post(&app.config.resend_url)
            .bearer_auth(&app.config.resend_key)
            .header("Idempotency-Key", &mail.id)
            .json(&payload)
            .send()
            .await
            .is_ok_and(|r| r.status().is_success());
        let state = if delivered {
            "accepted"
        } else if !mail.retry_until_expiry && mail.attempts >= 9 {
            "failed"
        } else {
            "retrying"
        };
        crate::take_down::notice_result(&mut tx, &mail.id, state, true).await?;
        crate::videos::copyright::mail_result(&mut tx, &mail.id, state).await?;
        if delivered {
            count_sent(&mut tx, 1).await?;
            sqlx::query("DELETE FROM mail_jobs WHERE id=$1")
                .bind(mail.id)
                .execute(&mut *tx)
                .await?;
        } else {
            let delay = (30_i32 * 2_i32.pow(mail.attempts.min(6) as u32)).min(1800);
            sqlx::query("UPDATE mail_jobs SET attempts=attempts+1,available_at=now()+make_interval(secs=>$2) WHERE id=$1").bind(mail.id).bind(delay as f64).execute(&mut *tx).await?;
            eprintln!(
                "Email delivery failed; queued for retry (attempt {}).",
                mail.attempts + 1
            );
        }
        tx.commit().await?;
    }
    Ok(())
}
