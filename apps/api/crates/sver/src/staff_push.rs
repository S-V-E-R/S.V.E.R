//! Required staff alerts. Uses the existing HTTP client and Postgres queue; payloads carry no case details.
use crate::{
    App,
    profiles::{Fail, Res, new_id},
    safety, security as sec,
};
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use axum_extra::extract::cookie::CookieJar;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use web_push_native::{
    Auth, WebPushBuilder, jwt_simple::algorithms::ES256KeyPair, p256::PublicKey,
};

/// When the daily staff summary goes out, Eastern time.
const SUMMARY_AT: NaiveTime = NaiveTime::from_hms_opt(9, 0, 0).unwrap();

#[derive(Clone, Default)]
pub struct Config {
    pub public_key: String,
    pub private_key: String,
    pub subject: String,
}
impl Config {
    pub fn from_env() -> Self {
        Self {
            public_key: std::env::var("VAPID_PUBLIC_KEY").unwrap_or_default(),
            private_key: std::env::var("VAPID_PRIVATE_KEY").unwrap_or_default(),
            subject: std::env::var("VAPID_SUBJECT")
                .unwrap_or_else(|_| "mailto:safety@sver.tv".into()),
        }
    }
}
#[derive(Deserialize, Serialize)]
pub(crate) struct Keys {
    p256dh: String,
    auth: String,
}
#[derive(Deserialize, Serialize)]
pub(crate) struct Subscription {
    pub(crate) endpoint: String,
    keys: Keys,
}
pub(crate) enum Sent {
    Accepted,
    Gone,
    Retry,
}
/// The VAPID signing key, or None when push is not configured.
pub(crate) fn signing_key(app: &App) -> Res<Option<ES256KeyPair>> {
    let config = &app.config.staff_push;
    if config.private_key.is_empty() {
        return Ok(None);
    }
    let key = URL_SAFE_NO_PAD
        .decode(&config.private_key)
        .map_err(|_| Fail::internal())?;
    Ok(Some(
        ES256KeyPair::from_bytes(&key).map_err(|_| Fail::internal())?,
    ))
}
/// Encrypts and posts one Web Push message; shared by staff and viewer push.
pub(crate) async fn send(
    app: &App,
    key: &ES256KeyPair,
    input: &Subscription,
    topic: &str,
    payload: &Value,
) -> Res<Sent> {
    let (public, auth) = validate(input)?;
    let request = WebPushBuilder::new(
        input.endpoint.parse().map_err(|_| Fail::internal())?,
        public,
        auth,
    )
    .with_vapid(key, &app.config.staff_push.subject)
    .build(payload.to_string())
    .map_err(|_| Fail::internal())?;
    let (parts, body) = request.into_parts();
    let response = app
        .http
        .post(parts.uri.to_string())
        .headers(parts.headers)
        .header("Topic", &sec::digest(topic)[..32])
        .body(body)
        .send()
        .await;
    Ok(match response.map(|r| r.status()) {
        Ok(status) if status.is_success() => Sent::Accepted,
        Ok(axum::http::StatusCode::NOT_FOUND | axum::http::StatusCode::GONE) => Sent::Gone,
        _ => Sent::Retry,
    })
}
pub(crate) fn validate(input: &Subscription) -> Res<(PublicKey, Auth)> {
    let url =
        url::Url::parse(&input.endpoint).map_err(|_| Fail::bad("Invalid push subscription."))?;
    let host = url.host_str().unwrap_or("");
    // The API never fetches arbitrary subscriber URLs (including redirects or private networks).
    let allowed = host == "fcm.googleapis.com"
        || host == "updates.push.services.mozilla.com"
        || host == "web.push.apple.com"
        || host == "wns.windows.com"
        || host.ends_with(".notify.windows.com");
    if input.endpoint.len() > 2048
        || url.scheme() != "https"
        || url.port().is_some_and(|p| p != 443)
        || !url.username().is_empty()
        || url.password().is_some()
        || !allowed
    {
        return Err(Fail::bad("This browser's push service is not supported."));
    }
    let bytes = URL_SAFE_NO_PAD
        .decode(&input.keys.p256dh)
        .map_err(|_| Fail::bad("Invalid push key."))?;
    let public = PublicKey::from_sec1_bytes(&bytes).map_err(|_| Fail::bad("Invalid push key."))?;
    let bytes = URL_SAFE_NO_PAD
        .decode(&input.keys.auth)
        .map_err(|_| Fail::bad("Invalid push secret."))?;
    let auth = Auth::try_from(&*bytes).map_err(|_| Fail::bad("Invalid push secret."))?;
    Ok((public, auth))
}
async fn config(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let staff = safety::staff(&app, &jar).await?;
    let devices: i64 =
        sqlx::query_scalar("SELECT count(*) FROM staff_push_subscriptions WHERE user_id=$1")
            .bind(&staff.id)
            .fetch_one(&app.db)
            .await?;
    let signups: bool = sqlx::query_scalar(
        "SELECT signup_alerts_at IS NOT NULL FROM staff_roles WHERE user_id=$1 AND role='admin'",
    )
    .bind(&staff.id)
    .fetch_one(&app.db)
    .await?;
    Ok(Json(
        json!({"public_key":app.config.staff_push.public_key,"push_devices":devices,"signup_alerts":signups}),
    ))
}
#[derive(Deserialize)]
struct SignupAlerts {
    on: bool,
}
/// Turns sign-up alerts on or off for the signed-in admin only.
async fn signup_alerts(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<SignupAlerts>,
) -> Res<Json<Value>> {
    let staff = safety::staff_write(&app, &jar).await?;
    // Turning it on again while it's on keeps its place, so nobody is skipped.
    sqlx::query("UPDATE staff_roles SET signup_alerts_at=CASE WHEN $2 THEN coalesce(signup_alerts_at,now()) END WHERE user_id=$1 AND role='admin'")
        .bind(&staff.id).bind(input.on).execute(&app.db).await?;
    Ok(Json(json!({"signup_alerts":input.on})))
}
async fn subscribe(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Subscription>,
) -> Res<Json<Value>> {
    let staff = safety::staff_write(&app, &jar).await?;
    validate(&input)?;
    if app.config.staff_push.private_key.is_empty() {
        return Err(Fail::unavailable("Staff push is not configured."));
    }
    let id = sec::digest(&input.endpoint);
    let (mut tx, _, session) = crate::auth::session(&app, &jar, false).await?;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM staff_push_subscriptions WHERE user_id=$1 AND id<>$2",
    )
    .bind(&staff.id)
    .bind(&id)
    .fetch_one(&mut *tx)
    .await?;
    if count >= 10 {
        return Err(Fail::bad(
            "This account already has ten push subscriptions.",
        ));
    }
    sqlx::query("INSERT INTO staff_push_subscriptions(id,user_id,subscription,session_id) VALUES($1,$2,$3,$4) ON CONFLICT(id) DO UPDATE SET user_id=EXCLUDED.user_id,subscription=EXCLUDED.subscription,session_id=EXCLUDED.session_id")
        .bind(&id).bind(&staff.id).bind(sec::seal(&app,"staff-push",&serde_json::to_string(&input).map_err(|_|Fail::internal())?)?).bind(&session.id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO staff_push_jobs(id,subscription_id) VALUES($1,$2)")
        .bind(new_id())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"saved":true})))
}
/// A push to each browser where this staff member turned staff push on. Without a payload it is the
/// urgent-removal alert, which opens Take It Down.
pub async fn enqueue(
    db: &mut PgConnection,
    user: &str,
    payload: Option<&Value>,
) -> Res<Vec<String>> {
    // The caller's email to them needs the account too.
    crate::alerts::lock_accounts(&mut *db, &[user.to_string()]).await?;
    Ok(sqlx::query_scalar("INSERT INTO staff_push_jobs(id,subscription_id,payload) SELECT $1||id,id,$3 FROM staff_push_subscriptions WHERE user_id=$2 RETURNING id")
        .bind(new_id()).bind(user).bind(payload).fetch_all(db).await?)
}
/// What someone can report that staff hear about at once (Joe, December 23, 2026). Everything else
/// waits for `daily`.
pub(crate) fn urgent(target_type: &str) -> Option<&'static str> {
    match target_type {
        "live_stream" => Some("live stream"),
        "dm_message" => Some("private message"),
        _ => None,
    }
}
/// Staff hear at once, by push and by email (for anyone without push), that a live stream or a
/// private message was reported. Never who or what: that stays behind the staff sign-in. The person
/// reported can't act on it, so they aren't told when they are staff.
pub(crate) async fn reported(
    app: &App,
    db: &mut PgConnection,
    target_type: &str,
    thing: &str,
    owner: &str,
) -> Res<()> {
    let url = format!("/admin/reports?type={target_type}");
    let title = format!("New report: {thing}");
    let body = format!("Someone reported a {thing}. It needs a review now.");
    let payload = json!({"title": title, "body": body, "url": url});
    let text = format!(
        "{body}\n\nSign in first, then review it at {}{url}\n\nYou get this email because you're S.V.E.R staff.",
        app.config.origin
    );
    for user in safety::take_down::staff_ids(db).await? {
        if user != owner {
            enqueue(db, &user, Some(&payload)).await?;
            safety::queue_notice(app, db, &user, &title, &text).await?;
        }
    }
    Ok(())
}
/// Once a day from 9:00 Eastern, staff get one push and one email counting what is waiting: open
/// reports (urgent ones still open included), strike and ban appeals, and viewer integrity cases.
/// Nothing waiting sends nothing until the next day. The day is recorded with what it queued, so a
/// restart or a retry never sends it twice.
pub async fn daily(app: &App, now: DateTime<Utc>) -> Res<()> {
    let Some(due) = New_York
        .from_local_datetime(
            &now.with_timezone(&New_York)
                .date_naive()
                .and_time(SUMMARY_AT),
        )
        .single()
        .filter(|due| *due <= now)
    else {
        return Ok(());
    };
    let mut tx = app.db.begin().await?;
    let first = sqlx::query(
        "INSERT INTO support_runs(kind,period) VALUES('staff_summary',$1) ON CONFLICT DO NOTHING",
    )
    .bind(due)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if first == 0 {
        return Ok(());
    }
    let (reports, strikes, bans, integrity): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM reports WHERE status='OPEN'),
            (SELECT count(*) FROM appeals WHERE status='PENDING' AND strike_id IS NOT NULL),
            (SELECT count(*) FROM appeals WHERE status='PENDING' AND ban_id IS NOT NULL),
            (SELECT count(*) FROM integrity_cases WHERE status='OPEN')",
    )
    .fetch_one(&mut *tx)
    .await?;
    let waiting: Vec<(String, &str)> = [
        ("Reports", reports, "/admin/reports"),
        ("Strike appeals", strikes, "/admin/appeals"),
        ("Ban appeals", bans, "/admin/bans"),
        ("Viewer integrity cases", integrity, "/admin/integrity"),
    ]
    .into_iter()
    .filter(|(_, count, _)| *count > 0)
    .map(|(label, count, url)| (format!("{label}: {count}"), url))
    .collect();
    if !waiting.is_empty() {
        let title = "Waiting for staff review";
        let counts: Vec<&str> = waiting.iter().map(|(line, _)| line.as_str()).collect();
        let payload = json!({"title": title, "body": counts.join(", "), "url": "/admin"});
        let lines: String = waiting
            .iter()
            .map(|(line, url)| format!("{line}\n{}{url}\n\n", app.config.origin))
            .collect();
        let text = format!("{lines}You get this email because you're S.V.E.R staff.");
        for user in safety::take_down::staff_ids(&mut tx).await? {
            enqueue(&mut tx, &user, Some(&payload)).await?;
            safety::queue_notice(app, &mut tx, &user, title, &text).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}
/// Staff hear, by staff push on each browser they enabled, when a channel goes live with nobody
/// else live but S.V.E.R Plays, for the first time, or after 30 days away (Discover's "Back after a
/// while"). Only a first stream or a return also sends an email. Called once per broadcast, when it
/// first reaches LIVE.
/// Returns the staff it emailed, so `alerts::fan_out` doesn't also send them the follower email.
pub async fn went_live(
    app: &App,
    db: &mut PgConnection,
    broadcast: &str,
    owner: &str,
) -> Res<Vec<String>> {
    let plays = crate::plays::owner(&mut *db).await?;
    if plays.as_deref() == Some(owner) {
        return Ok(vec![]);
    }
    // sent/throttled: a broadcast that reached LIVE and was already handled here, so when two
    // channels start together the first one still counts as alone. Not ENDED: a dropped stream
    // passes through STARTING again as it reconnects.
    let channel: Option<(String, String, bool, bool, bool)> = sqlx::query_as("SELECT c.username,c.display_name,
          NOT EXISTS(SELECT 1 FROM broadcasts p WHERE p.owner_id=c.id AND p.id<>$1 AND p.alert_state IN ('sent','throttled')),
          coalesce((SELECT max(p.ended_at) FROM broadcasts p WHERE p.owner_id=c.id AND p.id<>$1 AND p.alert_state IN ('sent','throttled'))<now()-interval '30 days',false),
          NOT EXISTS(SELECT 1 FROM broadcasts o WHERE o.owner_id<>c.id AND o.owner_id IS DISTINCT FROM $3 AND o.state<>'ENDED' AND o.alert_state IN ('sent','throttled'))
        FROM channel_users c WHERE c.id=$2")
        .bind(broadcast).bind(owner).bind(&plays).fetch_optional(&mut *db).await?;
    let Some((username, display_name, first, returning, alone)) = channel else {
        return Ok(vec![]);
    };
    if !(first || returning || alone) {
        return Ok(vec![]);
    }
    let (title, body) = if first {
        (
            format!("First stream: {display_name}"),
            format!("{display_name} (@{username}) just went live on S.V.E.R for the first time."),
        )
    } else if returning {
        (
            format!("Back after a break: {display_name}"),
            format!(
                "{display_name} (@{username}) just went live on S.V.E.R after 30 days or more away."
            ),
        )
    } else {
        (
            format!("{display_name} is live"),
            format!("{display_name} (@{username}) just went live on S.V.E.R."),
        )
    };
    let url = format!("/{username}/live");
    let payload = json!({"title": title, "body": body, "url": url});
    let staff: Vec<(String, String)> = sqlx::query_as("SELECT s.user_id,u.email FROM staff_roles s JOIN users u ON u.id=s.user_id WHERE s.role='admin' AND u.deleted_at IS NULL AND s.user_id<>$1")
        .bind(owner).fetch_all(&mut *db).await?;
    let mut emailed = vec![];
    for (user, email) in staff {
        enqueue(&mut *db, &user, Some(&payload)).await?;
        if !(first || returning) {
            continue;
        }
        let text = format!(
            "{body}\n\nWatch: {}{url}\n\nYou get this email because you're S.V.E.R staff.",
            app.config.origin
        );
        let mail = json!({"to": [email], "subject": title, "text": text});
        sqlx::query("INSERT INTO mail_jobs(id,user_id,payload,expires_at) VALUES($1,$2,$3,now()+interval '1 day')")
            .bind(new_id()).bind(&user).bind(sec::seal(app, "mail", &mail.to_string())?).execute(&mut *db).await?;
        emailed.push(user);
    }
    Ok(emailed)
}
/// Each admin who turned sign-up alerts on (Joe, December 29, 2026) gets one push for the accounts
/// made since their last one, at most every 15 minutes, so a rush of sign-ups is one alert. Push
/// only: an email each would use up the daily limit that verification mail needs.
pub async fn signups(app: &App) -> Res<()> {
    let due: Vec<(String, DateTime<Utc>)> = sqlx::query_as("SELECT s.user_id,s.signup_alerts_at FROM staff_roles s JOIN users u ON u.id=s.user_id WHERE s.role='admin' AND u.deleted_at IS NULL AND s.signup_alerts_at<=now()-interval '15 minutes'")
        .fetch_all(&app.db).await?;
    for (user, since) in due {
        let mut tx = app.db.begin().await?;
        // Ten seconds back, so a sign-up still being saved is counted next time, not skipped.
        let (count, names, until): (i64, Vec<String>, DateTime<Utc>) = sqlx::query_as("SELECT count(*),coalesce((array_agg(username ORDER BY created_at DESC,id))[1:3],'{}'),now()-interval '10 seconds' FROM users WHERE created_at>$1 AND created_at<=now()-interval '10 seconds' AND deleted_at IS NULL")
            .bind(since).fetch_one(&mut *tx).await?;
        if count == 0 {
            continue;
        }
        let listed = names
            .iter()
            .map(|name| format!("@{name}"))
            .collect::<Vec<_>>()
            .join(", ");
        let payload = if count == 1 {
            json!({"title": "New sign-up", "body": format!("{listed} made an account."), "url": format!("/admin/users/{}", names[0])})
        } else {
            let body = match count - names.len() as i64 {
                0 => listed,
                more => format!("{listed} and {more} more"),
            };
            json!({"title": format!("{count} new sign-ups"), "body": body, "url": "/admin/ravens-eye"})
        };
        enqueue(&mut tx, &user, Some(&payload)).await?;
        // Turned off or on again meanwhile: send nothing for the old setting.
        let moved = sqlx::query("UPDATE staff_roles SET signup_alerts_at=$3 WHERE user_id=$1 AND role='admin' AND signup_alerts_at=$2")
            .bind(&user).bind(since).bind(until).execute(&mut *tx).await?;
        if moved.rows_affected() == 1 {
            tx.commit().await?;
        }
    }
    Ok(())
}
/// Staff hear, by staff push and by email, that MAGNet can't read a game's counter any more
/// (`videos::auto::counter_checked`). `owner` is the channel it was just checked on, one of those
/// with 3 hours.
pub(crate) async fn counter_lost(
    app: &App,
    db: &mut PgConnection,
    counter: &crate::videos::hud::Counter,
    owner: &str,
) -> Res<()> {
    let username: String = sqlx::query_scalar("SELECT username FROM channel_users WHERE id=$1")
        .bind(owner)
        .fetch_one(&mut *db)
        .await?;
    let (game, unit) = (counter.game, counter.unit);
    let title = format!("MAGNet can't read the {unit}-left counter in {game}");
    let body = format!(
        "It has checked 3 hours or more of {game} on @{username} without reading it. A game update may have moved or redrawn it."
    );
    let url = format!("/{username}/live");
    let payload = json!({"title": title, "body": body, "url": url});
    let text = format!(
        "{body}\n\nIt can also be this streamer's layout, or a mode without the counter, so look at one of their streams first: {}{url}\n\nIf the counter did change, MAGNet can't switch to {game}'s final moments until it's fixed. Everyone's turns carry on as usual. You'll hear again in a week if it still isn't read.\n\nYou get this email because you're S.V.E.R staff.",
        app.config.origin
    );
    for user in safety::take_down::staff_ids(db).await? {
        enqueue(&mut *db, &user, Some(&payload)).await?;
        safety::queue_notice(app, db, &user, &title, &text).await?;
    }
    Ok(())
}
pub async fn tick(app: &App) -> Res<()> {
    let mut tx = app.db.begin().await?;
    let expired: Vec<String> = sqlx::query_scalar("DELETE FROM staff_push_jobs j WHERE j.delivered_at IS NULL AND (j.created_at<=now()-interval '2 days' OR NOT EXISTS(SELECT 1 FROM staff_push_subscriptions s JOIN staff_roles r ON r.user_id=s.user_id AND r.role='admin' JOIN users u ON u.id=s.user_id AND u.deleted_at IS NULL WHERE s.id=j.subscription_id)) RETURNING j.id")
        .fetch_all(&mut *tx).await?;
    for id in expired {
        crate::take_down::notice_result(&mut tx, &id, "expired", false).await?;
    }
    tx.commit().await?;
    let Some(key) = signing_key(app)? else {
        return Ok(());
    };
    for _ in 0..20 {
        let mut tx = app.db.begin().await?;
        let row:Option<(String,String,String,i32,Option<Value>,String)> = sqlx::query_as("SELECT j.id,s.id,s.subscription,j.attempts,j.payload,s.user_id FROM staff_push_jobs j JOIN staff_push_subscriptions s ON s.id=j.subscription_id JOIN staff_roles r ON r.user_id=s.user_id AND r.role='admin' WHERE j.delivered_at IS NULL AND j.available_at<=now() AND j.created_at>now()-interval '2 days' ORDER BY j.available_at FOR UPDATE OF j SKIP LOCKED LIMIT 1")
            .fetch_optional(&mut *tx).await?;
        let Some((id, subscription, encrypted, attempts, stored, user)) = row else {
            break;
        };
        let input: Subscription =
            serde_json::from_str(&sec::unseal(app, "staff-push", &encrypted)?)
                .map_err(|_| Fail::internal())?;
        let mut payload = stored.unwrap_or_else(|| json!({"title":"S.V.E.R staff alert","body":"Check urgent removal requests in the staff console.","url":"/admin/take-it-down"}));
        payload["id"] = json!(id);
        payload["tag"] = json!(format!("sver-staff-{id}"));
        // As for members' alerts, nothing stays locked while it is sent.
        crate::alerts::claim(tx, "staff_push_jobs", vec![id.clone()]).await?;
        let sent = send(app, &key, &input, &id, &payload)
            .await
            .unwrap_or(Sent::Retry);
        let mut tx = crate::alerts::settle(app, vec![user]).await?;
        match sent {
            Sent::Accepted => {
                crate::take_down::notice_result(&mut tx, &id, "accepted", true).await?;
                sqlx::query("UPDATE staff_push_jobs SET delivered_at=now() WHERE id=$1")
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
            }
            Sent::Gone => {
                let failed: Vec<String> = sqlx::query_scalar("SELECT id FROM staff_push_jobs WHERE subscription_id=$1 AND delivered_at IS NULL")
                    .bind(&subscription).fetch_all(&mut *tx).await?;
                for job in failed {
                    crate::take_down::notice_result(&mut tx, &job, "failed", job == id).await?;
                }
                sqlx::query("DELETE FROM staff_push_subscriptions WHERE id=$1")
                    .bind(subscription)
                    .execute(&mut *tx)
                    .await?;
                eprintln!("staff_push_event=subscription outcome=removed reason=gone");
            }
            Sent::Retry => {
                // Signing out during the send removed the job and logged the alert as failed.
                let waiting = sqlx::query("UPDATE staff_push_jobs SET attempts=attempts+1,available_at=now()+make_interval(secs=>$2) WHERE id=$1")
                    .bind(&id)
                    .bind((30_i32 * 2_i32.pow(attempts.min(6) as u32)).min(1800) as f64)
                    .execute(&mut *tx)
                    .await?;
                if waiting.rows_affected() == 1 {
                    crate::take_down::notice_result(&mut tx, &id, "retrying", true).await?;
                }
            }
        }
        tx.commit().await?;
    }
    sqlx::query("DELETE FROM staff_push_jobs WHERE created_at<now()-interval '30 days'")
        .execute(&app.db)
        .await?;
    Ok(())
}
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/admin/push", get(config).post(subscribe))
        .route("/api/admin/push/signups", post(signup_alerts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use web_push_native::p256::{SecretKey, elliptic_curve::sec1::ToSec1Point};

    #[test]
    fn push_rejects_arbitrary_endpoints_and_encrypts_alerts() {
        // Deterministic keys belong only to this synthetic test; no network request is sent.
        let secret = SecretKey::from_slice(&[7; 32]).unwrap();
        let mut subscription = Subscription {
            endpoint: "https://fcm.googleapis.com/synthetic-subscription".into(),
            keys: Keys {
                p256dh: URL_SAFE_NO_PAD.encode(secret.public_key().to_sec1_point(false)),
                auth: URL_SAFE_NO_PAD.encode([9; 16]),
            },
        };
        let (public, auth) = validate(&subscription).unwrap();
        let signing = ES256KeyPair::from_bytes(&[8; 32]).unwrap();
        let request = WebPushBuilder::new(subscription.endpoint.parse().unwrap(), public, auth)
            .with_vapid(&signing, "mailto:test@example.invalid")
            .build("Synthetic private notification")
            .unwrap();
        assert_eq!(request.headers()["content-encoding"], "aes128gcm");
        assert!(request.headers().contains_key("authorization"));
        assert!(!request.body().windows(9).any(|w| w == b"Synthetic"));
        for endpoint in [
            "http://fcm.googleapis.com/x",
            "https://127.0.0.1/x",
            "https://fcm.googleapis.com.evil.invalid/x",
            "https://fcm.googleapis.com:8443/x",
            "https://user@fcm.googleapis.com/x",
        ] {
            subscription.endpoint = endpoint.into();
            assert!(validate(&subscription).is_err(), "{endpoint}");
        }
        subscription.endpoint = "https://updates.push.services.mozilla.com/wpush/test".into();
        assert!(validate(&subscription).is_ok());
        subscription.keys.auth = URL_SAFE_NO_PAD.encode([9; 15]);
        assert!(validate(&subscription).is_err());
        subscription.keys.auth = URL_SAFE_NO_PAD.encode([9; 16]);
        subscription.keys.p256dh = URL_SAFE_NO_PAD.encode([0; 65]);
        assert!(validate(&subscription).is_err());
    }
}
