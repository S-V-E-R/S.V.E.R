//! Go-live alerts (docs/LIVE_STREAMS.md "Go-live alerts"): in-site notifications, viewer browser
//! push, phone push through Expo, and opt-in email. The jobs pass fans out each broadcast once,
//! when it first reaches LIVE. Phone push uses the same switches as browser push.
use crate::{
    App, auth,
    guilds::NOTIFY_ALLOWED,
    profiles::{self, Fail, Res, signed_in},
    security as sec,
    staff_push::{self, Sent, Subscription},
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{get, patch, post},
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};

mod hold;
use hold::Alert;
pub use hold::{Tuning, forget_unknown_zones};

/// Kinds with a per-type In-site/Push switch. guild_live is sent by fan_out, never by community().
pub const COMMUNITY_TYPES: &[&str] = &[
    "guild_application",
    "guild_decision",
    "guild_invite",
    "squad_invite",
    "dm",
    "light",
    "guild_live",
    "tournament",
];
/// A durable community event. Its stable key also deduplicates push work on retries. A direct
/// message's key is its conversation: a notice the recipient already read comes back as new (and
/// pushes again); an unread one stays a single notice. No actor means a system notice (nobody
/// did it just now): it's filed under the recipient, so the read-time check that hides notices
/// from banned, deleted or internal accounts can't hide it.
#[allow(clippy::too_many_arguments)]
pub async fn community(
    db: &mut sqlx::PgConnection,
    recipient: &str,
    actor: Option<&str>,
    kind: &str,
    key: &str,
    guild: Option<&str>,
    payload: &Value,
) -> Res<()> {
    file(db, recipient, actor, kind, key, guild, payload, true)
        .await
        .map(drop)
}
/// A notice the recipient's per-type preferences can't turn off, filed with no guild so a guild
/// mute can't hide it either: guild leadership changes, where silence would help a hijacker. Its
/// key is marked (`{kind}:unmutable:…`) so the push workers skip the preference too
/// ([`PUSH_OFF`]). True when it was filed (not dropped for a block or an ineligible
/// recipient), so the caller can email it too.
pub async fn unmutable(
    db: &mut sqlx::PgConnection,
    recipient: &str,
    actor: Option<&str>,
    kind: &str,
    key: &str,
    payload: &Value,
) -> Res<bool> {
    file(db, recipient, actor, kind, key, None, payload, false).await
}
#[allow(clippy::too_many_arguments)]
async fn file(
    db: &mut sqlx::PgConnection,
    recipient: &str,
    actor: Option<&str>,
    kind: &str,
    key: &str,
    guild: Option<&str>,
    payload: &Value,
    preferences: bool,
) -> Res<bool> {
    if !COMMUNITY_TYPES.contains(&kind) {
        return Err(Fail::internal());
    }
    if let Some(actor) = actor
        && (recipient == actor || profiles::blocked_between(db, recipient, actor).await?)
    {
        return Ok(false);
    }
    let actor = actor.unwrap_or(recipient);
    if profiles::channel_user_by_id(db, recipient)
        .await?
        .is_none_or(|u| !u.eligible)
    {
        return Ok(false);
    }
    let (site, push): (bool, bool) = if preferences {
        sqlx::query_as("SELECT coalesce(t.site,true),coalesce(t.push,true) FROM (SELECT 1) one LEFT JOIN notification_type_settings t ON t.user_id=$1 AND t.kind=$2")
            .bind(recipient).bind(kind).fetch_one(&mut *db).await?
    } else {
        (true, true)
    };
    let key = if preferences {
        format!("{kind}:{key}")
    } else {
        format!("{kind}:unmutable:{key}")
    };
    if !site && !push {
        return Ok(false);
    }
    let id: Option<String> = sqlx::query_scalar("INSERT INTO notifications(id,user_id,kind,channel_id,event_key,payload,guild_id,site_visible) VALUES($1,$2,$3,$4,$5,$6,$7,$8)
        ON CONFLICT(user_id,event_key) DO UPDATE SET created_at=now(),read_at=NULL,payload=EXCLUDED.payload,site_visible=EXCLUDED.site_visible
        WHERE notifications.kind='dm' AND notifications.read_at IS NOT NULL RETURNING id")
        .bind(profiles::new_id()).bind(recipient).bind(kind).bind(actor).bind(key).bind(payload).bind(guild).bind(site).fetch_optional(&mut *db).await?;
    if let Some(id) = id.as_ref().filter(|_| push) {
        sqlx::query("INSERT INTO push_jobs(id,subscription_id,notification_id) SELECT gen_random_uuid()::text,id,$2 FROM push_subscriptions WHERE user_id=$1 ON CONFLICT DO NOTHING")
            .bind(recipient).bind(id).execute(&mut *db).await?;
        sqlx::query("INSERT INTO expo_push_jobs(id,device_id,notification_id) SELECT gen_random_uuid()::text,id,$2 FROM expo_devices WHERE user_id=$1 ON CONFLICT DO NOTHING")
            .bind(recipient).bind(id).execute(&mut *db).await?;
    }
    Ok(id.is_some())
}

/// A direct-message notice the recipient has since read, or whose conversation they've read or
/// cleared past the message (`payload.seq`): its push is dropped, not sent.
const STALE_DM: &str = "coalesce(n.kind='dm' AND (n.read_at IS NOT NULL OR EXISTS(SELECT 1 FROM dm_state s WHERE s.conversation_id=split_part(n.event_key,':',2) AND s.user_id=n.user_id AND greatest(s.read_seq,s.cleared_seq)>=(n.payload->>'seq')::bigint)),false)";
/// The recipient has since turned push off for this kind (unless the notice is unmutable): its
/// push is dropped. False when there's no notification (a live alert).
const PUSH_OFF: &str = "coalesce(split_part(n.event_key,':',2)<>'unmutable' AND EXISTS(SELECT 1 FROM notification_type_settings t WHERE t.user_id=n.user_id AND t.kind=n.kind AND NOT t.push),false)";

/// The guild a go-live push came through, for the push on broadcast `j.broadcast_id` to user `{user}`:
/// null when they follow the channel itself.
fn via_guild(user: &str) -> String {
    format!(
        "(SELECT g.name FROM notifications v JOIN guilds g ON g.id=v.guild_id WHERE v.broadcast_id=j.broadcast_id AND v.user_id={user} AND v.kind='guild_live')"
    )
}
/// Drops go-live pushes still waiting for someone who has since muted the guild or turned this kind's
/// push off. `jobs` and `devices` name the browser or phone queue; `device` is the job's column.
async fn drop_guild_pushes(app: &App, jobs: &str, devices: &str, device: &str) -> Res<()> {
    sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {jobs} j USING {devices} d,notifications n WHERE d.id=j.{device} AND n.user_id=d.user_id AND n.broadcast_id=j.broadcast_id AND n.kind='guild_live' AND (NOT {NOTIFY_ALLOWED} OR EXISTS(SELECT 1 FROM notification_type_settings t WHERE t.user_id=n.user_id AND t.kind=n.kind AND NOT t.push))")))
        .execute(&app.db)
        .await?;
    Ok(())
}
fn live_body(guild: Option<&str>) -> String {
    guild.map_or("Watch now on S.V.E.R.".into(), |name| {
        format!("From {name}, a guild you follow.")
    })
}

async fn deliver_community(app: &App) -> Res<()> {
    type PushRow = (
        String,
        String,
        String,
        i32,
        String,
        String,
        String,
        Option<String>,
        Value,
        bool,
        String,
    );
    let Some(key) = staff_push::signing_key(app)? else {
        return Ok(());
    };
    for _ in 0..50 {
        let mut tx = app.db.begin().await?;
        let row:Option<PushRow>=sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT j.id,s.id,s.subscription,j.attempts,n.user_id,n.channel_id,n.kind,n.guild_id,n.payload,({STALE_DM} OR {PUSH_OFF}),n.id FROM push_jobs j JOIN notifications n ON n.id=j.notification_id JOIN push_subscriptions s ON s.id=j.subscription_id JOIN users u ON u.id=n.user_id WHERE j.available_at<=now() ORDER BY j.available_at FOR UPDATE OF j SKIP LOCKED FOR KEY SHARE OF u SKIP LOCKED LIMIT 1")))
            .fetch_optional(&mut *tx).await?;
        let Some((
            job,
            subscription,
            sealed,
            attempts,
            user,
            actor,
            kind,
            guild,
            mut payload,
            stale,
            notification,
        )) = row
        else {
            break;
        };
        let allowed = !stale
            && !profiles::blocked_between(&mut tx, &user, &actor).await?
            && profiles::channel_user_by_id(&mut tx, &user)
                .await?
                .is_some_and(|u| u.eligible)
            && profiles::channel_user_by_id(&mut tx, &actor)
                .await?
                .is_some_and(|u| u.eligible)
            && match &guild {
                Some(g) => crate::guilds::notify_allowed(&mut tx, g, &user).await?,
                None => true,
            };
        let alert = Alert {
            user: &user,
            notification: Some(&notification),
            broadcast: None,
        };
        if !allowed || !alert.ready(app, &mut tx).await? {
            sqlx::query("DELETE FROM push_jobs WHERE id=$1")
                .bind(&job)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            continue;
        }
        let event = alert.event(&mut tx).await?.0;
        claim(tx, "push_jobs", vec![job.clone()]).await?;
        let input: Option<Subscription> = sec::unseal(app, "push", &sealed)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok());
        payload["id"] = json!(job);
        payload["tag"] = json!(format!("sver-{kind}-{job}"));
        let sent = if let Some(input) = input {
            staff_push::send(app, &key, &input, &job, &payload)
                .await
                .unwrap_or(Sent::Retry)
        } else {
            Sent::Gone
        };
        let mut tx = settle(app, vec![user.clone()]).await?;
        match sent {
            Sent::Accepted => {
                hold::record(&mut tx, &user, &event).await?;
                sqlx::query("DELETE FROM push_jobs WHERE id=$1")
                    .bind(&job)
                    .execute(&mut *tx)
                    .await?;
            }
            Sent::Gone => {
                sqlx::query("DELETE FROM push_subscriptions WHERE id=$1")
                    .bind(&subscription)
                    .execute(&mut *tx)
                    .await?;
            }
            Sent::Retry => {
                sqlx::query("UPDATE push_jobs SET attempts=attempts+1,available_at=now()+make_interval(secs=>$2) WHERE id=$1").bind(&job).bind(f64::from(30*2_i32.pow(attempts.min(4) as u32))).execute(&mut *tx).await?;
            }
        }
        tx.commit().await?;
    }
    Ok(())
}

/// Fans out broadcasts that reached LIVE and have not alerted yet. Each broadcast is handled in one
/// transaction that also marks it, so a retry never sends twice.
pub async fn fan_out(app: &App) -> Res<()> {
    sqlx::query(
        "UPDATE broadcasts SET alert_state='skipped' WHERE alert_state IS NULL AND state='ENDED'",
    )
    .execute(&app.db)
    .await?;
    loop {
        let mut tx = app.db.begin().await?;
        let row: Option<(String, String)> = sqlx::query_as("SELECT id,owner_id FROM broadcasts WHERE alert_state IS NULL AND state='LIVE' ORDER BY started_at FOR UPDATE SKIP LOCKED LIMIT 1")
            .fetch_optional(&mut *tx)
            .await?;
        let Some((broadcast, owner)) = row else {
            return Ok(());
        };
        // Live events: handled once per broadcast here, whether or not alerts are throttled.
        crate::events::emit(&mut tx, &owner, "live", json!({"live": true})).await?;
        // Throttled or not, staff hear about lone, first and returning go-lives.
        let staff_emailed = staff_push::went_live(app, &mut tx, &broadcast, &owner).await?;
        // At most one alert per channel every 6 hours; restricted channels send nothing.
        let channel: Option<(String, String)> = sqlx::query_as("SELECT c.username,c.display_name FROM channel_users c, broadcasts b WHERE c.id=$2 AND c.eligible AND b.id=$1 AND NOT EXISTS(SELECT 1 FROM broadcasts p WHERE p.owner_id=b.owner_id AND p.alert_state='sent' AND p.started_at>b.started_at-interval '6 hours')")
            .bind(&broadcast)
            .bind(&owner)
            .fetch_optional(&mut *tx)
            .await?;
        let Some((username, display_name)) = channel else {
            sqlx::query("UPDATE broadcasts SET alert_state='throttled' WHERE id=$1")
                .bind(&broadcast)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            continue;
        };
        // Followers with alerts on for this channel; never the owner, people the owner blocked or
        // banned from the channel, unverified, restricted or deleted accounts.
        let mut recipients: Vec<(String, bool, bool, bool, String, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT c.id,coalesce(s.site,true),coalesce(s.push,true),coalesce(s.email,true),u.email,coalesce(s.digest,false) OR {} FROM follows f JOIN channel_users c ON c.id=f.follower_id JOIN users u ON u.id=f.follower_id LEFT JOIN notification_settings s ON s.user_id=f.follower_id WHERE f.following_id=$1 AND f.alerts AND c.eligible AND c.email_verified AND NOT EXISTS(SELECT 1 FROM user_blocks k WHERE k.blocker_id=$1 AND k.blocked_id=f.follower_id) AND NOT EXISTS(SELECT 1 FROM channel_restrictions r WHERE r.channel_id=$1 AND r.user_id=f.follower_id AND r.kind='ban') AND NOT (coalesce((SELECT mature FROM stream_settings WHERE owner_id=$1),false) AND coalesce(u.date_of_birth>current_date-interval '18 years',true))", hold::quiet_now())))
            .bind(&owner)
            .fetch_all(&mut *tx)
            .await?;
        // Staff who got the staff email about this stream don't also get the follower one, now or held.
        for r in recipients
            .iter_mut()
            .filter(|r| staff_emailed.contains(&r.0))
        {
            r.3 = false;
        }
        let pick = |n: usize| -> Vec<String> {
            recipients
                .iter()
                .filter(|r| [r.1, r.2, r.3][n])
                .map(|r| r.0.clone())
                .collect()
        };
        sqlx::query("INSERT INTO notifications(id,user_id,kind,channel_id,broadcast_id) SELECT gen_random_uuid()::text,u,'live',$2,$3 FROM unnest($1::text[]) u ON CONFLICT DO NOTHING")
            .bind(pick(0)).bind(&owner).bind(&broadcast).execute(&mut *tx).await?;
        // Followers of the owner's active guilds (docs/GUILDS.md), one guild each. Anyone who follows
        // the channel is left out: they got 'live' above, or turned this channel's bell off. Same
        // exclusions as above, plus guild mutes and blocks, and user blocks both ways (a block
        // leaves guild follows in place). The global switches and the guild_live switch both apply.
        let guild: Vec<(String, String, bool, bool)> = sqlx::query_as("SELECT DISTINCT ON (f.user_id) f.user_id,f.guild_id,coalesce(s.site,true) AND coalesce(t.site,true),coalesce(s.push,true) AND coalesce(t.push,true) FROM guild_members m JOIN guilds g ON g.id=m.guild_id AND g.status='ACTIVE' JOIN guild_follows f ON f.guild_id=g.id AND f.user_id<>$1 JOIN channel_users c ON c.id=f.user_id AND c.eligible AND c.email_verified JOIN users u ON u.id=f.user_id LEFT JOIN notification_settings s ON s.user_id=f.user_id LEFT JOIN notification_type_settings t ON t.user_id=f.user_id AND t.kind='guild_live' WHERE m.user_id=$1 AND NOT EXISTS(SELECT 1 FROM follows x WHERE x.follower_id=f.user_id AND x.following_id=$1) AND NOT EXISTS(SELECT 1 FROM guild_mutes gm WHERE gm.guild_id=g.id AND gm.user_id=f.user_id) AND NOT EXISTS(SELECT 1 FROM guild_blocks gb WHERE gb.guild_id=g.id AND gb.user_id=f.user_id) AND NOT EXISTS(SELECT 1 FROM user_blocks k WHERE (k.blocker_id=$1 AND k.blocked_id=f.user_id) OR (k.blocker_id=f.user_id AND k.blocked_id=$1)) AND NOT EXISTS(SELECT 1 FROM channel_restrictions r WHERE r.channel_id=$1 AND r.user_id=f.user_id AND r.kind='ban') AND NOT (coalesce((SELECT mature FROM stream_settings WHERE owner_id=$1),false) AND coalesce(u.date_of_birth>current_date-interval '18 years',true)) ORDER BY f.user_id,f.created_at")
            .bind(&owner)
            .fetch_all(&mut *tx)
            .await?;
        // Push-only recipients get a hidden row, so their push can name the guild.
        let mut rows: (Vec<&str>, Vec<&str>, Vec<bool>) = Default::default();
        for (user, guild, site, _) in guild.iter().filter(|r| r.2 || r.3) {
            rows.0.push(user);
            rows.1.push(guild);
            rows.2.push(*site);
        }
        sqlx::query("INSERT INTO notifications(id,user_id,kind,channel_id,broadcast_id,guild_id,site_visible) SELECT gen_random_uuid()::text,x.u,'guild_live',$4,$5,x.g,x.s FROM unnest($1::text[],$2::text[],$3::bool[]) x(u,g,s) ON CONFLICT DO NOTHING")
            .bind(rows.0).bind(rows.1).bind(rows.2).bind(&owner).bind(&broadcast).execute(&mut *tx).await?;
        let mut push = pick(1);
        push.extend(guild.iter().filter(|r| r.3).map(|r| r.0.clone()));
        // Someone with in-site alerts off has no notice above, and their email below needs the account.
        lock_accounts(&mut tx, &push).await?;
        sqlx::query("INSERT INTO push_jobs(id,subscription_id,broadcast_id) SELECT gen_random_uuid()::text,s.id,$2 FROM push_subscriptions s WHERE s.user_id=ANY($1) ON CONFLICT DO NOTHING")
            .bind(&push).bind(&broadcast).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO expo_push_jobs(id,device_id,broadcast_id) SELECT gen_random_uuid()::text,d.id,$2 FROM expo_devices d WHERE d.user_id=ANY($1) ON CONFLICT DO NOTHING")
            .bind(&push).bind(&broadcast).execute(&mut *tx).await?;
        // Emails wait for the daily digest or the end of quiet hours when the person has either.
        let later: Vec<&str> = recipients
            .iter()
            .filter(|r| r.3 && r.5)
            .map(|r| r.0.as_str())
            .collect();
        sqlx::query("INSERT INTO held_alerts(user_id,medium,broadcast_id) SELECT u,'email',$2 FROM unnest($1::text[]) u ON CONFLICT DO NOTHING")
            .bind(later).bind(&broadcast).execute(&mut *tx).await?;
        for (id, _, _, _, email, _) in recipients.iter().filter(|r| r.3 && !r.5) {
            let subject = format!("{display_name} is live on S.V.E.R");
            let body = format!("Watch: {}/{username}?src=alert", app.config.origin);
            // A go-live email older than two hours is no longer useful.
            live_mail(app, &mut tx, id, email, &subject, &body, 2).await?;
        }
        // The channel's own Discord server, under the same throttle (docs/COMMUNITY.md "Discord bot").
        sqlx::query("INSERT INTO discord_posts(broadcast_id,channel_id) SELECT $1,channel_id FROM discord_servers WHERE channel_id=$2 AND post_channel IS NOT NULL ON CONFLICT DO NOTHING")
            .bind(&broadcast).bind(&owner).execute(&mut *tx).await?;
        // The channel's own Bluesky account, if they turned go-live posts on (docs/COMMUNITY.md).
        sqlx::query("INSERT INTO bluesky_posts(broadcast_id,channel_id) SELECT $1,channel_id FROM bluesky_accounts WHERE channel_id=$2 AND post_live AND problem IS NULL ON CONFLICT DO NOTHING")
            .bind(&broadcast).bind(&owner).execute(&mut *tx).await?;
        sqlx::query("UPDATE broadcasts SET alert_state='sent' WHERE id=$1")
            .bind(&broadcast)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
}
/// Queues an optional go-live email, with its one-click unsubscribe and S.V.E.R's postal address.
async fn live_mail(
    app: &App,
    db: &mut sqlx::PgConnection,
    user: &str,
    email: &str,
    subject: &str,
    body: &str,
    hours: i32,
) -> Res<()> {
    // The header is the RFC 8058 one-click POST; the visible link opens a confirm page.
    let token = encode(&sec::seal(app, "unsubscribe", user)?);
    let origin = &app.config.origin;
    let link = format!("{origin}/api/notifications/unsubscribe?token={token}");
    let page = format!("{origin}/unsubscribe?token={token}");
    let text = format!(
        "{subject}\n\n{body}\n\nYou get go-live emails for channels you follow. Stop these emails: {page}\nYou can also change alerts in your notification settings: {origin}/settings/notifications\n\n{}",
        app.config.mail_postal_address
    );
    let payload = json!({"to":[email],"subject":subject,"text":text,
        "headers":{"List-Unsubscribe":format!("<{link}>"),"List-Unsubscribe-Post":"List-Unsubscribe=One-Click"}});
    sqlx::query("INSERT INTO mail_jobs(id,user_id,payload,expires_at,bulk) VALUES($1,$2,$3,now()+make_interval(hours=>$4),true)")
        .bind(profiles::new_id()).bind(user).bind(sec::seal(app, "mail", &payload.to_string())?).bind(hours).execute(db).await?;
    Ok(())
}
fn encode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

/// Delivers queued go-live push messages and applies retention.
pub async fn deliver(app: &App) -> Res<()> {
    type LiveRow = (
        String,
        String,
        String,
        i32,
        String,
        String,
        Option<String>,
        String,
        String,
    );
    sqlx::query("DELETE FROM notifications WHERE created_at<now()-interval '30 days'")
        .execute(&app.db)
        .await?;
    sqlx::query("DELETE FROM push_jobs WHERE notification_id IS NOT NULL AND created_at<now()-interval '1 day'").execute(&app.db).await?;
    // A failure here (retried next pass) must not hold up the alerts that are ready to go.
    if hold::release(app).await.is_err() {
        eprintln!("alerts_event=held outcome=retry");
    }
    deliver_community(app).await?;
    // A go-live push for a stream that ended, or older than an hour, is dropped.
    sqlx::query("DELETE FROM push_jobs j USING broadcasts b WHERE b.id=j.broadcast_id AND (b.state='ENDED' OR j.created_at<now()-interval '1 hour')")
        .execute(&app.db)
        .await?;
    drop_guild_pushes(app, "push_jobs", "push_subscriptions", "subscription_id").await?;
    // Phone push does not use the browser VAPID key. An empty Expo token leaves jobs queued.
    deliver_expo(app).await?;
    let Some(key) = staff_push::signing_key(app)? else {
        return Ok(());
    };
    for _ in 0..20 {
        let mut tx = app.db.begin().await?;
        let rows: Vec<LiveRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT j.id,s.id,s.subscription,j.attempts,c.username,c.display_name,{},s.user_id,b.id FROM push_jobs j JOIN push_subscriptions s ON s.id=j.subscription_id JOIN users u ON u.id=s.user_id AND u.deleted_at IS NULL JOIN broadcasts b ON b.id=j.broadcast_id JOIN channel_users c ON c.id=b.owner_id WHERE j.available_at<=now() ORDER BY j.available_at FOR UPDATE OF j SKIP LOCKED FOR KEY SHARE OF u SKIP LOCKED LIMIT 50", via_guild("s.user_id"))))
            .fetch_all(&mut *tx)
            .await?;
        if rows.is_empty() {
            break;
        }
        let mut one = OneEach::default();
        let mut ready = Vec::new();
        for (job, subscription, sealed, attempts, username, display_name, guild, user, broadcast) in
            rows
        {
            let broadcast = Some(broadcast);
            if !one.takes(&user, &None, &broadcast) {
                continue;
            }
            let alert = Alert {
                user: &user,
                notification: None,
                broadcast: broadcast.as_deref(),
            };
            if !alert.ready(app, &mut tx).await? {
                sqlx::query("DELETE FROM push_jobs WHERE id=$1")
                    .bind(&job)
                    .execute(&mut *tx)
                    .await?;
                continue;
            }
            let input: Option<Subscription> = sec::unseal(app, "push", &sealed)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok());
            let payload = json!({"id":job,"tag":format!("sver-live-{}",username.to_lowercase()),
                "title":format!("{display_name} is live"),"body":live_body(guild.as_deref()),"url":format!("/{username}?src=alert")});
            let event = alert.event(&mut tx).await?.0;
            ready.push((job, subscription, attempts, user, event, input, payload));
        }
        claim(tx, "push_jobs", ready.iter().map(|r| r.0.clone()).collect()).await?;
        // The push services take one message a request, so a group goes out together.
        let sent = futures_util::future::join_all(ready.iter().map(async |row| {
            match &row.5 {
                // A failed send (timeout, push service down) retries; only the service saying the
                // subscription is gone removes it.
                Some(input) => staff_push::send(app, &key, input, &row.0, &row.6)
                    .await
                    .unwrap_or(Sent::Retry),
                None => Sent::Gone,
            }
        }))
        .await;
        let mut tx = settle(app, ready.iter().map(|r| r.3.clone()).collect()).await?;
        for ((job, subscription, attempts, user, event, ..), sent) in ready.iter().zip(sent) {
            match sent {
                Sent::Accepted => {
                    hold::record(&mut tx, user, event).await?;
                    sqlx::query("DELETE FROM push_jobs WHERE id=$1")
                        .bind(job)
                        .execute(&mut *tx)
                        .await?;
                }
                // The browser unsubscribed (or the stored subscription is unusable): forget it.
                Sent::Gone => {
                    sqlx::query("DELETE FROM push_subscriptions WHERE id=$1")
                        .bind(subscription)
                        .execute(&mut *tx)
                        .await?;
                }
                Sent::Retry => {
                    sqlx::query("UPDATE push_jobs SET attempts=attempts+1,available_at=now()+make_interval(secs=>$2) WHERE id=$1")
                        .bind(job).bind(f64::from(30 * 2_i32.pow((*attempts).min(4) as u32))).execute(&mut *tx).await?;
                }
            }
        }
        tx.commit().await?;
    }
    Ok(())
}
/// Puts a group's jobs aside for five minutes and lets go of them before it is sent, so nobody
/// signing out waits on the push service. If the server stops midway, they are sent again. The
/// queries that pick jobs also lock each account, and skip one that is signing out: holding an
/// alert for quiet hours needs that lock, and waiting for it with a job locked could deadlock.
pub(crate) async fn claim(
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    table: &str,
    jobs: Vec<String>,
) -> Res<()> {
    // The table name is fixed in this file.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE {table} SET available_at=now()+interval '5 minutes' WHERE id=ANY($1)"
    )))
    .bind(jobs)
    .execute(&mut *tx)
    .await?;
    Ok(tx.commit().await?)
}
/// Opens the transaction that records what a group's sends came to. It locks the accounts first,
/// as signing out does, so the two can't deadlock and lose the record of the whole group.
pub(crate) async fn settle(
    app: &App,
    users: Vec<String>,
) -> Res<sqlx::Transaction<'static, sqlx::Postgres>> {
    let mut tx = app.db.begin().await?;
    lock_accounts(&mut tx, &users).await?;
    Ok(tx)
}
/// Locks accounts before their devices and jobs, as signing out does, so the two can't deadlock.
pub(crate) async fn lock_accounts(db: &mut sqlx::PgConnection, users: &[String]) -> Res<()> {
    sqlx::query("SELECT 1 FROM users WHERE id=ANY($1) ORDER BY id FOR KEY SHARE")
        .bind(users)
        .execute(db)
        .await?;
    Ok(())
}
/// One alert per person in a group sent together: a send counts toward their caps only afterwards,
/// so a second alert waits for the next group. The same alert to their other devices goes along.
#[derive(Default)]
struct OneEach(std::collections::HashMap<String, (Option<String>, Option<String>)>);
impl OneEach {
    fn takes(&mut self, user: &str, notice: &Option<String>, broadcast: &Option<String>) -> bool {
        let event = (notice.clone(), broadcast.clone());
        *self
            .0
            .entry(user.to_string())
            .or_insert_with(|| event.clone())
            == event
    }
}

/// id, kind, created_at, read, still live, channel username, display name, avatar key, guild slug,
/// guild name.
type Row = (
    String,
    String,
    DateTime<Utc>,
    bool,
    bool,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);
/// GET /api/me/notifications: the last 30 days, newest first. Rows from a guild the viewer has
/// since muted, or that is no longer active, are left out.
async fn list(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT n.id,n.kind,n.created_at,n.read_at IS NOT NULL,b.state<>'ENDED',c.username,c.display_name,c.avatar_key,g.slug,g.name FROM notifications n JOIN channel_users c ON c.id=n.channel_id AND c.eligible JOIN broadcasts b ON b.id=n.broadcast_id LEFT JOIN guilds g ON g.id=n.guild_id WHERE n.user_id=$1 AND n.site_visible AND {NOTIFY_ALLOWED} AND NOT EXISTS(SELECT 1 FROM user_blocks k WHERE (k.blocker_id=$1 AND k.blocked_id=n.channel_id) OR (k.blocker_id=n.channel_id AND k.blocked_id=$1)) ORDER BY n.created_at DESC LIMIT 50")))
        .bind(&user.id)
        .fetch_all(&mut *db)
        .await?;
    let mut items: Vec<Value> = rows.into_iter().map(|(id,kind,at,read,live,username,display_name,avatar,slug,name)| json!({"id":id,"kind":kind,"created_at":at,"read":read,"live":live,
        "channel":{"username":username,"display_name":display_name,"avatar":profiles::avatar_json(&app,avatar.as_deref())},
        "guild":slug.zip(name).map(|(slug,name)| json!({"slug":slug,"name":name}))})).collect();
    let other: Vec<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT jsonb_build_object('id',n.id,'kind',n.kind,'created_at',n.created_at,'read',n.read_at IS NOT NULL,'payload',n.payload) FROM notifications n JOIN channel_users c ON c.id=n.channel_id AND c.eligible WHERE n.user_id=$1 AND n.site_visible AND n.broadcast_id IS NULL AND {NOTIFY_ALLOWED} AND NOT EXISTS(SELECT 1 FROM user_blocks k WHERE (k.blocker_id=$1 AND k.blocked_id=n.channel_id) OR (k.blocker_id=n.channel_id AND k.blocked_id=$1)) ORDER BY n.created_at DESC LIMIT 50")))
        .bind(&user.id).fetch_all(&mut *db).await?;
    items.extend(other);
    items.sort_by(|a, b| b["created_at"].as_str().cmp(&a["created_at"].as_str()));
    items.truncate(50);
    let unread = items.iter().filter(|i| i["read"] == false).count();
    Ok(Json(json!({"items":items,"unread":unread})))
}
/// Unread in-site notifications, for the top-bar bell.
pub async fn unread(app: &App, user: &str) -> Res<i64> {
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM notifications n JOIN channel_users c ON c.id=n.channel_id AND c.eligible WHERE n.user_id=$1 AND n.read_at IS NULL AND n.site_visible AND {NOTIFY_ALLOWED} AND NOT EXISTS(SELECT 1 FROM user_blocks b WHERE (b.blocker_id=$1 AND b.blocked_id=n.channel_id) OR (b.blocker_id=n.channel_id AND b.blocked_id=$1))")))
        .bind(user).fetch_one(&app.db).await?)
}

/// POST /api/me/notifications/read
async fn mark_read(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    sqlx::query("UPDATE notifications SET read_at=now() WHERE user_id=$1 AND read_at IS NULL")
        .bind(&user.id)
        .execute(&app.db)
        .await?;
    Ok(Json(json!({"unread":0})))
}

#[derive(Deserialize)]
struct Settings {
    site: bool,
    push: bool,
    email: bool,
    #[serde(default)]
    community: Vec<TypeSettings>,
    // Left out means unchanged, so an older app or page can't reset them.
    quiet: Option<QuietHours>,
    digest: Option<Digest>,
    timezone: Option<String>,
}
/// `start` and `end` are "HH:MM" in the person's time zone; the range may cross midnight.
#[derive(Deserialize)]
struct QuietHours {
    on: bool,
    start: String,
    end: String,
}
#[derive(Deserialize)]
struct Digest {
    on: bool,
    hour: i16,
}
#[derive(Deserialize)]
struct TypeSettings {
    kind: String,
    site: bool,
    push: bool,
}
async fn settings_json(app: &App, user: &str) -> Res<Json<Value>> {
    let (site, push, email, devices, phones): (bool, bool, bool, i64, i64) = sqlx::query_as("SELECT coalesce(s.site,true),coalesce(s.push,true),coalesce(s.email,true) AND u.email_verified,(SELECT count(*) FROM push_subscriptions WHERE user_id=$1),(SELECT count(*) FROM expo_devices WHERE user_id=$1) FROM users u LEFT JOIN notification_settings s ON s.user_id=u.id WHERE u.id=$1")
        .bind(user)
        .fetch_one(&app.db)
        .await?;
    let (quiet, digest, timezone): (Value, Value, String) = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT jsonb_build_object('on',{},'start',to_char(coalesce(s.quiet_start,'22:00'::time),'HH24:MI'),'end',to_char(coalesce(s.quiet_end,'08:00'::time),'HH24:MI')),jsonb_build_object('on',coalesce(s.digest,false),'hour',coalesce(s.digest_hour,18)),{} FROM users u LEFT JOIN notification_settings s ON s.user_id=u.id WHERE u.id=$1", hold::QUIET_ON, hold::ZONE)))
        .bind(user)
        .fetch_one(&app.db)
        .await?;
    let community:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('kind',k,'site',coalesce(t.site,true),'push',coalesce(t.push,true)) FROM unnest($2::text[]) k LEFT JOIN notification_type_settings t ON t.user_id=$1 AND t.kind=k")
        .bind(user).bind(COMMUNITY_TYPES.to_vec()).fetch_all(&app.db).await?;
    Ok(Json(
        json!({"site":site,"push":push,"email":email,"push_devices":devices,"expo_devices":phones,"push_key":app.config.staff_push.public_key,"community":community,"quiet":quiet,"digest":digest,"timezone":timezone}),
    ))
}
/// GET /api/me/notifications/settings
async fn get_settings(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    settings_json(&app, &user.id).await
}
/// PUT /api/me/notifications/settings
async fn put_settings(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Settings>,
) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    if input.email && !user.email_verified {
        return Err(Fail::bad(
            "Verify your email address before turning on email alerts.",
        ));
    }
    let mut kinds = std::collections::HashSet::new();
    if input.community.len() > COMMUNITY_TYPES.len()
        || input
            .community
            .iter()
            .any(|t| !COMMUNITY_TYPES.contains(&t.kind.as_str()) || !kinds.insert(&t.kind))
    {
        return Err(Fail::bad("Invalid or repeated notification type."));
    }
    let quiet = match &input.quiet {
        Some(quiet) => {
            let time = |value: &str| {
                chrono::NaiveTime::parse_from_str(value, "%H:%M")
                    .map_err(|_| Fail::field("quiet", "Choose a start and an end time."))
            };
            let (start, end) = (time(&quiet.start)?, time(&quiet.end)?);
            if start == end {
                return Err(Fail::field(
                    "quiet",
                    "Quiet hours need a different start and end time.",
                ));
            }
            Some((quiet.on, start, end))
        }
        None => None,
    };
    if input
        .digest
        .as_ref()
        .is_some_and(|d| !(0..=23).contains(&d.hour))
    {
        return Err(Fail::field("digest", "Choose an hour for the digest."));
    }
    let mut tx = app.db.begin().await?;
    if user.email_verified {
        sqlx::query("INSERT INTO notification_settings(user_id,site,push,email) VALUES($1,$2,$3,$4) ON CONFLICT(user_id) DO UPDATE SET site=$2,push=$3,email=$4")
            .bind(&user.id).bind(input.site).bind(input.push).bind(input.email).execute(&mut *tx).await?;
    } else {
        // Email shows as off until the address is verified; saving other switches keeps the
        // stored email choice (on by default), so it starts once the address is confirmed.
        sqlx::query("INSERT INTO notification_settings(user_id,site,push) VALUES($1,$2,$3) ON CONFLICT(user_id) DO UPDATE SET site=$2,push=$3")
            .bind(&user.id).bind(input.site).bind(input.push).execute(&mut *tx).await?;
    }
    if let Some(zone) = &input.timezone {
        hold::save_zone(&mut tx, &user.id, zone).await?;
    }
    if let Some((on, start, end)) = quiet {
        sqlx::query("UPDATE notification_settings SET quiet=$2,quiet_start=$3,quiet_end=$4 WHERE user_id=$1")
            .bind(&user.id).bind(on).bind(start).bind(end).execute(&mut *tx).await?;
    }
    if let Some(digest) = &input.digest {
        sqlx::query("UPDATE notification_settings SET digest=$2,digest_hour=$3 WHERE user_id=$1")
            .bind(&user.id)
            .bind(digest.on)
            .bind(digest.hour)
            .execute(&mut *tx)
            .await?;
    }
    for t in input.community {
        sqlx::query("INSERT INTO notification_type_settings(user_id,kind,site,push) VALUES($1,$2,$3,$4) ON CONFLICT(user_id,kind) DO UPDATE SET site=$3,push=$4")
            .bind(&user.id).bind(t.kind).bind(t.site).bind(t.push).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    settings_json(&app, &user.id).await
}

/// POST /api/me/push: saves this browser's push subscription (at most ten per account).
async fn subscribe(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Subscription>,
) -> Res<Json<Value>> {
    let (mut tx, user, session) = auth::session(&app, &jar, false).await?;
    staff_push::validate(&input)?;
    if app.config.staff_push.private_key.is_empty() {
        return Err(Fail::unavailable("Push alerts are not available yet."));
    }
    let id = sec::digest(&input.endpoint);
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM push_subscriptions WHERE user_id=$1 AND id<>$2")
            .bind(&user.id)
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
    if count >= 10 {
        return Err(Fail::bad(
            "Push alerts are on for ten browsers already. Turn one off first.",
        ));
    }
    let sealed = sec::seal(
        &app,
        "push",
        &serde_json::to_string(&input).map_err(|_| Fail::internal())?,
    )?;
    sqlx::query("INSERT INTO push_subscriptions(id,user_id,subscription,session_id) VALUES($1,$2,$3,$4) ON CONFLICT(id) DO UPDATE SET user_id=EXCLUDED.user_id,subscription=EXCLUDED.subscription,session_id=EXCLUDED.session_id")
        .bind(&id).bind(&user.id).bind(sealed).bind(&session.id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"saved":true})))
}
#[derive(Deserialize)]
struct Endpoint {
    endpoint: String,
    /// The browser's time zone, for quiet hours and the digest. An unknown one is ignored.
    timezone: Option<String>,
}
/// PATCH /api/me/push: ties the alerts this browser already has to its current sign-in, so ending the
/// sign-in ends them. It never turns alerts on; `saved` says whether go-live alerts are on here.
async fn link_push(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Endpoint>,
) -> Res<Json<Value>> {
    let (mut tx, user, session) = auth::session(&app, &jar, false).await?;
    let mut saved = false;
    for (table, community) in [
        ("push_subscriptions", true),
        ("staff_push_subscriptions", false),
    ] {
        // Table names come from the list above.
        let linked = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET session_id=$3 WHERE id=$1 AND user_id=$2"
        )))
        .bind(sec::digest(&input.endpoint))
        .bind(&user.id)
        .bind(&session.id)
        .execute(&mut *tx)
        .await?;
        saved |= community && linked.rows_affected() > 0;
    }
    if let Some(zone) = &input.timezone {
        hold::save_zone(&mut tx, &user.id, zone).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"saved":saved})))
}
/// DELETE /api/me/push: forgets this browser's subscription. `staff_push` says staff push still
/// uses the same endpoint, so the browser must keep its subscription.
async fn unsubscribe_push(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Endpoint>,
) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let id = sec::digest(&input.endpoint);
    sqlx::query("DELETE FROM push_subscriptions WHERE id=$1 AND user_id=$2")
        .bind(&id)
        .bind(&user.id)
        .execute(&app.db)
        .await?;
    let staff_push: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM staff_push_subscriptions WHERE id=$1)")
            .bind(&id)
            .fetch_one(&app.db)
            .await?;
    Ok(Json(json!({"saved":false,"staff_push":staff_push})))
}

#[derive(Deserialize)]
struct FollowAlerts {
    alerts: bool,
}
/// PATCH /api/channels/{username}/follow: turns alerts for one followed channel on or off.
async fn follow_alerts(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
    Json(input): Json<FollowAlerts>,
) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let channel = profiles::eligible_by_name(&mut db, &name)
        .await?
        .ok_or_else(Fail::channel_missing)?;
    let updated =
        sqlx::query("UPDATE follows SET alerts=$3 WHERE follower_id=$1 AND following_id=$2")
            .bind(&user.id)
            .bind(&channel.id)
            .bind(input.alerts)
            .execute(&mut *db)
            .await?
            .rows_affected();
    if updated == 0 {
        return Err(Fail::bad("Follow this channel to get its alerts."));
    }
    Ok(Json(json!({"following":true,"alerts":input.alerts})))
}

#[derive(Deserialize)]
struct Token {
    token: String,
}
/// POST /api/notifications/unsubscribe?token=: the one-click email unsubscribe (RFC 8058). The
/// token names the account; it only ever turns go-live email off.
async fn unsubscribe_email(State(app): State<App>, Query(input): Query<Token>) -> Res<Json<Value>> {
    let user = sec::unseal(&app, "unsubscribe", &input.token)
        .map_err(|_| Fail::bad("This unsubscribe link is not valid."))?;
    sqlx::query("INSERT INTO notification_settings(user_id,email) SELECT id,false FROM users WHERE id=$1 ON CONFLICT(user_id) DO UPDATE SET email=false")
        .bind(user)
        .execute(&app.db)
        .await?;
    Ok(Json(json!({"unsubscribed":true})))
}

/// `ExponentPushToken[...]` or `ExpoPushToken[...]`. Anything else is refused, so the API never
/// stores an arbitrary URL or a native FCM/APNs token it would not know how to address.
fn valid_expo_token(token: &str) -> bool {
    let inner = token
        .strip_prefix("ExponentPushToken[")
        .or_else(|| token.strip_prefix("ExpoPushToken["))
        .and_then(|rest| rest.strip_suffix(']'));
    inner.is_some_and(|inner| {
        (16..=200).contains(&inner.len())
            && inner
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    })
}

#[derive(Deserialize)]
struct ExpoToken {
    token: String,
    /// The phone's time zone, as in [`Endpoint`].
    timezone: Option<String>,
}

/// POST /api/me/push/expo: saves this phone's Expo push token (at most ten per account).
async fn register_expo(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<ExpoToken>,
) -> Res<Json<Value>> {
    let (mut tx, user, session) = auth::session(&app, &jar, false).await?;
    if !valid_expo_token(&input.token) {
        return Err(Fail::bad("That push token is not valid."));
    }
    let id = sec::digest(&input.token);
    let sealed = sec::seal(&app, "expo-push", &input.token)?;
    // A phone that signs into a different account must not deliver the previous queue.
    sqlx::query("DELETE FROM expo_push_jobs WHERE device_id=$1 AND EXISTS(SELECT 1 FROM expo_devices WHERE id=$1 AND user_id<>$2)")
        .bind(&id).bind(&user.id).execute(&mut *tx).await?;
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM expo_devices WHERE user_id=$1 AND id<>$2")
            .bind(&user.id)
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
    if count >= 10 {
        return Err(Fail::bad(
            "Push alerts are on for ten phones already. Turn one off first.",
        ));
    }
    sqlx::query("INSERT INTO expo_devices(id,user_id,token,session_id) VALUES($1,$2,$3,$4) ON CONFLICT(id) DO UPDATE SET user_id=EXCLUDED.user_id,token=EXCLUDED.token,session_id=EXCLUDED.session_id")
        .bind(&id).bind(&user.id).bind(sealed).bind(&session.id).execute(&mut *tx).await?;
    if let Some(zone) = &input.timezone {
        hold::save_zone(&mut tx, &user.id, zone).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"saved": true})))
}

/// DELETE /api/me/push/expo: forgets this phone. Another account's row is left alone.
async fn forget_expo(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<ExpoToken>,
) -> Res<Json<Value>> {
    let user = signed_in(&app, &jar).await?;
    if !valid_expo_token(&input.token) {
        return Err(Fail::bad("That push token is not valid."));
    }
    sqlx::query("DELETE FROM expo_devices WHERE id=$1 AND user_id=$2")
        .bind(sec::digest(&input.token))
        .bind(&user.id)
        .execute(&app.db)
        .await?;
    Ok(Json(json!({"saved": false})))
}

fn expo_message(token: &str, title: &str, body: &str, url: &str, channel: &str) -> Value {
    json!({
        "to": token,
        "title": title,
        "body": body,
        "data": {"url": url},
        "sound": "default",
        "priority": if channel == "live" { "high" } else { "default" },
        "channelId": channel,
    })
}

fn classify_expo(status: reqwest::StatusCode, ticket: &Value) -> Sent {
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        return Sent::Retry;
    }
    if ticket["details"]["error"].as_str() == Some("DeviceNotRegistered") {
        return Sent::Gone;
    }
    if status.is_success() && ticket["status"] == "ok" {
        return Sent::Accepted;
    }
    Sent::Retry
}

/// Sends up to 100 messages (Expo's limit) in one request; the answers come back in order.
async fn post_expo(app: &App, messages: &[Value]) -> Vec<Sent> {
    let post = async |messages: &[Value]| {
        let response = app
            .http
            .post(&app.config.expo_push_url)
            .bearer_auth(&app.config.expo_access_token)
            .json(messages)
            .send()
            .await
            .ok()?;
        let status = response.status();
        let body = response.json::<Value>().await.unwrap_or(Value::Null);
        Some((status, body))
    };
    let read = |status, body: &Value, n: usize| -> Vec<Sent> {
        (0..n)
            .map(|i| classify_expo(status, &body["data"][i]))
            .collect()
    };
    match post(messages).await {
        // One message Expo won't take refuses the whole request, so each then goes alone.
        Some((reqwest::StatusCode::BAD_REQUEST, _)) if messages.len() > 1 => {
            let mut out = Vec::new();
            for message in messages {
                out.extend(match post(std::slice::from_ref(message)).await {
                    Some((status, body)) => read(status, &body, 1),
                    None => vec![Sent::Retry],
                });
            }
            out
        }
        Some((status, body)) => read(status, &body, messages.len()),
        None => messages.iter().map(|_| Sent::Retry).collect(),
    }
}

/// job, device, sealed token, attempts, channel username, display name, kind, payload, recipient, actor, guild, dropped (a stale DM, or push turned off for the kind),
/// guild a go-live came through, the phone's account, notification id, broadcast id.
type ExpoRow = (
    String,
    String,
    String,
    i32,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<Value>,
    Option<String>,
    Option<String>,
    Option<String>,
    bool,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
);

/// Sends queued phone notifications. Kinds that are in-site only never get a job here.
/// Go-live copy is fixed; other kinds reuse the title and body already stored for browser push.
pub async fn deliver_expo(app: &App) -> Res<()> {
    sqlx::query("DELETE FROM expo_push_jobs WHERE notification_id IS NOT NULL AND created_at<now()-interval '1 day'")
        .execute(&app.db).await?;
    sqlx::query("DELETE FROM expo_push_jobs j USING broadcasts b WHERE b.id=j.broadcast_id AND (b.state='ENDED' OR j.created_at<now()-interval '1 hour')")
        .execute(&app.db).await?;
    drop_guild_pushes(app, "expo_push_jobs", "expo_devices", "device_id").await?;
    if app.config.expo_access_token.is_empty() {
        return Ok(());
    }
    for _ in 0..20 {
        let mut tx = app.db.begin().await?;
        let rows: Vec<ExpoRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT j.id,d.id,d.token,j.attempts,c.username,c.display_name,n.kind,n.payload,n.user_id,n.channel_id,n.guild_id,({STALE_DM} OR {PUSH_OFF}),{},d.user_id,j.notification_id,j.broadcast_id FROM expo_push_jobs j JOIN expo_devices d ON d.id=j.device_id JOIN users u ON u.id=d.user_id AND u.deleted_at IS NULL LEFT JOIN broadcasts b ON b.id=j.broadcast_id LEFT JOIN channel_users c ON c.id=b.owner_id LEFT JOIN notifications n ON n.id=j.notification_id WHERE j.available_at<=now() ORDER BY j.available_at FOR UPDATE OF j SKIP LOCKED FOR KEY SHARE OF u SKIP LOCKED LIMIT 100", via_guild("d.user_id"))))
            .fetch_all(&mut *tx).await?;
        if rows.is_empty() {
            break;
        }
        let mut one = OneEach::default();
        let (mut jobs, mut messages) = (Vec::new(), Vec::new());
        for (
            job,
            device,
            sealed,
            attempts,
            username,
            display_name,
            kind,
            payload,
            recipient,
            actor,
            guild,
            stale,
            via,
            owner,
            notification,
            broadcast,
        ) in rows
        {
            if !one.takes(&owner, &notification, &broadcast) {
                continue;
            }
            let token = match sec::unseal(app, "expo-push", &sealed) {
                Ok(token) if valid_expo_token(&token) => token,
                _ => {
                    sqlx::query("DELETE FROM expo_devices WHERE id=$1")
                        .bind(&device)
                        .execute(&mut *tx)
                        .await?;
                    continue;
                }
            };
            let allowed = match &kind {
                None => username.is_some(),
                Some(_) => {
                    let user = recipient.as_deref().unwrap_or("");
                    let actor = actor.as_deref().unwrap_or("");
                    !stale
                        && !user.is_empty()
                        && !actor.is_empty()
                        && !profiles::blocked_between(&mut tx, user, actor).await?
                        && profiles::channel_user_by_id(&mut tx, user)
                            .await?
                            .is_some_and(|row| row.eligible)
                        && profiles::channel_user_by_id(&mut tx, actor)
                            .await?
                            .is_some_and(|row| row.eligible)
                        && match &guild {
                            Some(id) => crate::guilds::notify_allowed(&mut tx, id, user).await?,
                            None => true,
                        }
                }
            };
            let message = if !allowed {
                None
            } else if let (Some(username), Some(display_name)) = (&username, &display_name) {
                Some(expo_message(
                    &token,
                    &format!("{display_name} is live"),
                    &live_body(via.as_deref()),
                    &format!("/{username}"),
                    "live",
                ))
            } else if let Some(payload) = &payload {
                let title: String = payload["title"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .take(120)
                    .collect();
                let body: String = payload["body"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .take(200)
                    .collect();
                let url = payload["url"].as_str().unwrap_or("");
                if title.is_empty()
                    || url.len() > 500
                    || !url.starts_with('/')
                    || url.starts_with("//")
                    || url.contains("://")
                {
                    None
                } else {
                    Some(expo_message(&token, &title, &body, url, "alerts"))
                }
            } else {
                None
            };
            let alert = Alert {
                user: &owner,
                notification: notification.as_deref(),
                broadcast: broadcast.as_deref(),
            };
            match message {
                Some(message) if alert.ready(app, &mut tx).await? => {
                    let event = alert.event(&mut tx).await?.0;
                    messages.push(message);
                    jobs.push((job, device, attempts, owner, event));
                }
                _ => {
                    sqlx::query("DELETE FROM expo_push_jobs WHERE id=$1")
                        .bind(&job)
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }
        claim(
            tx,
            "expo_push_jobs",
            jobs.iter().map(|j| j.0.clone()).collect(),
        )
        .await?;
        let sent = if messages.is_empty() {
            Vec::new()
        } else {
            post_expo(app, &messages).await
        };
        let mut tx = settle(app, jobs.iter().map(|j| j.3.clone()).collect()).await?;
        for ((job, device, attempts, owner, event), sent) in jobs.into_iter().zip(sent) {
            match sent {
                Sent::Accepted => {
                    hold::record(&mut tx, &owner, &event).await?;
                    sqlx::query("DELETE FROM expo_push_jobs WHERE id=$1")
                        .bind(&job)
                        .execute(&mut *tx)
                        .await?;
                }
                Sent::Gone => {
                    sqlx::query("DELETE FROM expo_devices WHERE id=$1")
                        .bind(&device)
                        .execute(&mut *tx)
                        .await?;
                }
                Sent::Retry => {
                    sqlx::query("UPDATE expo_push_jobs SET attempts=attempts+1,available_at=now()+make_interval(secs=>$2) WHERE id=$1")
                    .bind(&job).bind(f64::from(30 * 2_i32.pow(attempts.min(4) as u32))).execute(&mut *tx).await?;
                }
            }
        }
        tx.commit().await?;
    }
    Ok(())
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/me/notifications", get(list))
        .route("/api/me/notifications/read", post(mark_read))
        .route(
            "/api/me/notifications/settings",
            get(get_settings).put(put_settings),
        )
        .route(
            "/api/me/push",
            post(subscribe).patch(link_push).delete(unsubscribe_push),
        )
        .route("/api/me/push/expo", post(register_expo).delete(forget_expo))
        .route("/api/channels/{username}/follow", patch(follow_alerts))
        .route("/api/notifications/unsubscribe", post(unsubscribe_email))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expo_tokens_and_tickets() {
        assert!(valid_expo_token("ExponentPushToken[alertfana000000000001]"));
        assert!(valid_expo_token("ExpoPushToken[alertfana000000000001]"));
        assert!(!valid_expo_token("https://exp.host/--/api/v2/push/send"));
        assert!(!valid_expo_token("ExponentPushToken[short]"));
        assert!(!valid_expo_token("ExponentPushToken[has space inside]"));
        assert!(matches!(
            classify_expo(
                reqwest::StatusCode::OK,
                &json!({"status":"ok","id":"synthetic"})
            ),
            Sent::Accepted
        ));
        assert!(matches!(
            classify_expo(
                reqwest::StatusCode::OK,
                &json!({"status":"error","details":{"error":"DeviceNotRegistered"}})
            ),
            Sent::Gone
        ));
        assert!(matches!(
            classify_expo(
                reqwest::StatusCode::OK,
                &json!({"status":"error","details":{"error":"InvalidCredentials"}})
            ),
            Sent::Retry
        ));
        assert!(matches!(
            classify_expo(reqwest::StatusCode::TOO_MANY_REQUESTS, &json!({})),
            Sent::Retry
        ));
    }
}
