//! Quiet hours, push caps and the go-live email digest (docs/NOTIFICATIONS.md "Settings" and
//! "Rules"). A push or optional email that has to wait becomes a `held_alerts` row; everything a
//! person has waiting goes out as one summary.
use super::{PUSH_OFF, STALE_DM, live_mail};
use crate::{
    App,
    guilds::NOTIFY_ALLOWED,
    profiles::{self, Fail, Res},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgConnection;

/// Push caps per person. Safe example values live here; production reads `ALERTS_TUNING_FILE`.
#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tuning {
    pub push_per_hour: i64,
    pub push_per_day: i64,
}
impl Default for Tuning {
    fn default() -> Self {
        Self {
            push_per_hour: 10,
            push_per_day: 40,
        }
    }
}
impl Tuning {
    pub fn from_env() -> std::result::Result<Self, String> {
        let tuning: Self = match std::env::var("ALERTS_TUNING_FILE") {
            Ok(path) if !path.is_empty() => {
                let text = std::fs::read_to_string(path)
                    .map_err(|_| "ALERTS_TUNING_FILE is not readable")?;
                serde_json::from_str(&text).map_err(|_| "ALERTS_TUNING_FILE is not valid")?
            }
            _ => Self::default(),
        };
        // A cap of zero would hold every push for good.
        if tuning.push_per_hour < 1 || tuning.push_per_day < 1 {
            return Err("ALERTS_TUNING_FILE caps must be at least 1".into());
        }
        Ok(tuning)
    }
}

/// The person's time zone until one of their devices reports it.
pub(super) const ZONE: &str = "coalesce(s.timezone,'America/New_York')";
/// Quiet hours are switched on. `u` is their users row and `s` their notification_settings row (LEFT
/// JOIN). Unset means on for under-18s; an account with no date of birth counts as under 18.
pub(super) const QUIET_ON: &str =
    "coalesce(s.quiet,u.date_of_birth>current_date-interval '18 years',true)";
/// It is quiet hours for them right now. The range may cross midnight.
pub(super) fn quiet_now() -> String {
    let now = format!("(now() AT TIME ZONE {ZONE})::time");
    let (start, end) = (
        "coalesce(s.quiet_start,'22:00'::time)",
        "coalesce(s.quiet_end,'08:00'::time)",
    );
    format!(
        "({QUIET_ON} AND CASE WHEN {start}<{end} THEN {now}>={start} AND {now}<{end} ELSE {now}>={start} OR {now}<{end} END)"
    )
}
/// Below both caps. $2 is the hourly cap and $3 the daily one.
const UNDER_CAPS: &str = "((SELECT count(*) FROM alert_sends a WHERE a.user_id=u.id AND a.sent_at>now()-interval '1 hour')<$2 AND (SELECT count(*) FROM alert_sends a WHERE a.user_id=u.id AND a.sent_at>now()-interval '1 day')<$3)";
/// Neither the person ($1) nor the channel `c` has blocked the other.
const UNBLOCKED: &str = "NOT EXISTS(SELECT 1 FROM user_blocks k WHERE (k.blocker_id=$1 AND k.blocked_id=c.id) OR (k.blocker_id=c.id AND k.blocked_id=$1))";
/// The person ($1) isn't banned from the channel `c`, nor under 18 while it or its broadcast `b` is
/// marked mature. `fan_out`
/// checks both too, but either can change while an alert waits.
const WELCOME: &str = "NOT EXISTS(SELECT 1 FROM channel_restrictions r WHERE r.channel_id=c.id AND r.user_id=$1 AND r.kind='ban') AND NOT ((b.mature OR coalesce((SELECT mature FROM stream_settings WHERE owner_id=c.id),false)) AND coalesce((SELECT date_of_birth>current_date-interval '18 years' FROM users WHERE id=$1),true))";

/// The current name of a zone that browsers and phones still report by its old one. The database may
/// know only the current name: Debian moved the old ones to a package its Postgres image lacks.
fn current_name(zone: &str) -> &str {
    match zone {
        "Africa/Asmera" => "Africa/Asmara",
        "America/Buenos_Aires" => "America/Argentina/Buenos_Aires",
        "America/Catamarca" => "America/Argentina/Catamarca",
        "America/Cordoba" => "America/Argentina/Cordoba",
        "America/Godthab" => "America/Nuuk",
        "America/Indianapolis" => "America/Indiana/Indianapolis",
        "America/Jujuy" => "America/Argentina/Jujuy",
        "America/Louisville" => "America/Kentucky/Louisville",
        "America/Mendoza" => "America/Argentina/Mendoza",
        "Asia/Calcutta" => "Asia/Kolkata",
        "Asia/Katmandu" => "Asia/Kathmandu",
        "Asia/Rangoon" => "Asia/Yangon",
        "Asia/Saigon" => "Asia/Ho_Chi_Minh",
        "Atlantic/Faeroe" => "Atlantic/Faroe",
        "Europe/Kiev" => "Europe/Kyiv",
        "Pacific/Enderbury" => "Pacific/Kanton",
        "Pacific/Ponape" => "Pacific/Pohnpei",
        "Pacific/Truk" => "Pacific/Chuuk",
        _ => zone,
    }
}
/// Forgets saved zones this database doesn't know (its zone data can change under us). One of them
/// would fail every query that reads the person's local time, for everyone in it. Runs at startup.
pub async fn forget_unknown_zones(db: &sqlx::PgPool) -> sqlx::Result<()> {
    sqlx::query("UPDATE notification_settings SET timezone=NULL WHERE timezone IS NOT NULL AND timezone NOT IN (SELECT name FROM pg_timezone_names)")
        .execute(db)
        .await?;
    Ok(())
}
/// Saves the zone a device reported. One Postgres doesn't know is ignored: nobody chose it, so it
/// never fails the save it came with.
pub(super) async fn save_zone(db: &mut PgConnection, user: &str, zone: &str) -> Res<()> {
    let zone = current_name(zone);
    let saved: Option<String> =
        sqlx::query_scalar("SELECT timezone FROM notification_settings WHERE user_id=$1")
            .bind(user)
            .fetch_optional(&mut *db)
            .await?
            .flatten();
    if saved.as_deref() == Some(zone) {
        return Ok(());
    }
    let known: bool = zone.len() <= 64
        && sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_timezone_names WHERE name=$1)")
            .bind(zone)
            .fetch_one(&mut *db)
            .await?;
    if known {
        sqlx::query("INSERT INTO notification_settings(user_id,timezone) VALUES($1,$2) ON CONFLICT(user_id) DO UPDATE SET timezone=$2")
            .bind(user).bind(zone).execute(db).await?;
    }
    Ok(())
}

/// A push about to go out: a notification or a broadcast, never both.
pub(super) struct Alert<'a> {
    pub user: &'a str,
    pub notification: Option<&'a str>,
    pub broadcast: Option<&'a str>,
}
impl Alert<'_> {
    /// Its name in `alert_sends`, and whether it ignores quiet hours and caps: leadership notices are
    /// required, and a summary has already waited. A direct-message notice that comes back after
    /// being read is a new push, so the name carries its time.
    pub async fn event(&self, db: &mut PgConnection) -> Res<(String, bool)> {
        match (self.notification, self.broadcast) {
            (Some(id), _) => Ok(sqlx::query_as("SELECT id||':'||extract(epoch FROM created_at),kind='summary' OR coalesce(split_part(event_key,':',2)='unmutable',false) FROM notifications WHERE id=$1")
                .bind(id).fetch_one(db).await?),
            (None, Some(id)) => Ok((id.to_string(), false)),
            (None, None) => Err(Fail::internal()),
        }
    }
    /// True when it may be sent now. False means it is waiting for the summary (or this device
    /// missed an alert another one already showed, and it's now quiet): the job is done either way.
    pub async fn ready(&self, app: &App, db: &mut PgConnection) -> Res<bool> {
        let (event, exempt) = self.event(db).await?;
        if exempt {
            return Ok(true);
        }
        let (quiet, under, held, sent): (bool, bool, bool, bool) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            // Fixed fragments from this file.
            "SELECT {},{UNDER_CAPS},EXISTS(SELECT 1 FROM held_alerts h WHERE h.user_id=u.id AND h.medium='push' AND (h.notification_id=$4 OR h.broadcast_id=$5)),EXISTS(SELECT 1 FROM alert_sends a WHERE a.user_id=u.id AND a.event=$6) FROM users u LEFT JOIN notification_settings s ON s.user_id=u.id WHERE u.id=$1",
            quiet_now()
        )))
            .bind(self.user)
            .bind(app.config.alerts.push_per_hour)
            .bind(app.config.alerts.push_per_day)
            .bind(self.notification)
            .bind(self.broadcast)
            .bind(event)
            .fetch_one(&mut *db)
            .await?;
        if held {
            return Ok(false);
        }
        if sent {
            return Ok(!quiet);
        }
        if quiet || !under {
            // Above a cap, an hour's worth collects before the summary.
            sqlx::query("INSERT INTO held_alerts(user_id,medium,notification_id,broadcast_id,available_at) VALUES($1,'push',$2,$3,now()+CASE WHEN $4 THEN interval '0' ELSE interval '1 hour' END) ON CONFLICT DO NOTHING")
                .bind(self.user).bind(self.notification).bind(self.broadcast).bind(quiet).execute(db).await?;
            return Ok(false);
        }
        Ok(true)
    }
    /// Counts it toward the caps, once however many devices it reaches.
    pub async fn sent(&self, db: &mut PgConnection) -> Res<()> {
        let (event, _) = self.event(db).await?;
        record(db, self.user, &event).await
    }
}
/// `Alert::sent` for an alert whose event was read before it went out.
pub(super) async fn record(db: &mut PgConnection, user: &str, event: &str) -> Res<()> {
    sqlx::query("INSERT INTO alert_sends(user_id,event) VALUES($1,$2) ON CONFLICT DO NOTHING")
        .bind(user)
        .bind(event)
        .execute(db)
        .await?;
    Ok(())
}

/// Sends what has finished waiting. Runs before the push loops.
pub(super) async fn release(app: &App) -> Res<()> {
    sqlx::query("DELETE FROM alert_sends WHERE sent_at<now()-interval '1 day'")
        .execute(&app.db)
        .await?;
    release_push(app).await?;
    release_email(app).await
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}
/// "2 channels are live. New messages in 3 conversations. 1 other notification."
fn summary(live: usize, messages: usize, other: usize) -> String {
    let mut parts = Vec::new();
    if live > 0 {
        parts.push(plural(live, "channel is live.", "channels are live."));
    }
    if messages > 0 {
        parts.push(format!(
            "New messages in {}.",
            plural(messages, "conversation", "conversations")
        ));
    }
    if other > 0 {
        parts.push(plural(other, "other notification.", "other notifications."));
    }
    parts.join(" ")
}

async fn release_push(app: &App) -> Res<()> {
    let users: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        // Fixed fragments from this file. $1 is the batch size.
        "SELECT u.id FROM users u LEFT JOIN notification_settings s ON s.user_id=u.id WHERE EXISTS(SELECT 1 FROM held_alerts h WHERE h.user_id=u.id AND h.medium='push' AND h.available_at<=now()) AND NOT {} AND {UNDER_CAPS} LIMIT $1",
        quiet_now()
    )))
        .bind(200_i64)
        .bind(app.config.alerts.push_per_hour)
        .bind(app.config.alerts.push_per_day)
        .fetch_all(&app.db)
        .await?;
    for user in users {
        let mut tx = app.db.begin().await?;
        let held: Vec<(Option<String>, Option<String>)> = sqlx::query_as("DELETE FROM held_alerts WHERE user_id=$1 AND medium='push' RETURNING notification_id,broadcast_id")
            .bind(&user).fetch_all(&mut *tx).await?;
        let (notices, broadcasts): (Vec<_>, Vec<_>) = held.into_iter().unzip();
        let notices: Vec<String> = notices.into_iter().flatten().collect();
        let broadcasts: Vec<String> = broadcasts.into_iter().flatten().collect();
        // Streams that ended, notices already read, and anything since muted, blocked or turned off
        // are left out, as they are when a push is sent. A guild's go-live needs no follow.
        let live: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT b.id FROM broadcasts b JOIN channel_users c ON c.id=b.owner_id AND c.eligible LEFT JOIN notifications n ON n.broadcast_id=b.id AND n.user_id=$1 WHERE b.id=ANY($2) AND b.state<>'ENDED' AND n.read_at IS NULL AND coalesce((SELECT f.alerts FROM follows f WHERE f.follower_id=$1 AND f.following_id=c.id),n.guild_id IS NOT NULL) AND {NOTIFY_ALLOWED} AND {UNBLOCKED} AND {WELCOME} AND NOT EXISTS(SELECT 1 FROM notification_settings s WHERE s.user_id=$1 AND NOT s.push) AND NOT EXISTS(SELECT 1 FROM notification_type_settings t WHERE t.user_id=$1 AND t.kind=n.kind AND NOT t.push)")))
            .bind(&user).bind(&broadcasts).fetch_all(&mut *tx).await?;
        let other: Vec<(String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT n.id,n.kind FROM notifications n JOIN channel_users c ON c.id=n.channel_id AND c.eligible WHERE n.id=ANY($2) AND n.user_id=$1 AND n.read_at IS NULL AND NOT {STALE_DM} AND NOT {PUSH_OFF} AND {NOTIFY_ALLOWED} AND {UNBLOCKED}")))
            .bind(&user).bind(&notices).fetch_all(&mut *tx).await?;
        // One thing waiting goes out as itself; more go out as one summary, which opens the list.
        let (notification, broadcast) = match (live.as_slice(), other.as_slice()) {
            ([], []) => (None, None),
            ([id], []) => (None, Some(id.clone())),
            ([], [(id, _)]) => (Some(id.clone()), None),
            _ => {
                let messages = other.iter().filter(|(_, kind)| kind == "dm").count();
                let id = profiles::new_id();
                // The query keeps the app from reading the path as a channel's name.
                sqlx::query("INSERT INTO notifications(id,user_id,kind,channel_id,event_key,payload,site_visible) VALUES($1,$2,'summary',$2,'summary:'||$1,$3,false)")
                    .bind(&id).bind(&user)
                    .bind(json!({"title":"While you were away","body":summary(live.len(),messages,other.len()-messages),"url":"/notifications?from=summary"}))
                    .execute(&mut *tx).await?;
                (Some(id), None)
            }
        };
        if notification.is_some() || broadcast.is_some() {
            for (jobs, device, devices) in [
                ("push_jobs", "subscription_id", "push_subscriptions"),
                ("expo_push_jobs", "device_id", "expo_devices"),
            ] {
                // Table and column names come from the list above.
                sqlx::query(sqlx::AssertSqlSafe(format!("INSERT INTO {jobs}(id,{device},notification_id,broadcast_id) SELECT gen_random_uuid()::text,id,$2,$3 FROM {devices} WHERE user_id=$1 ON CONFLICT DO NOTHING")))
                    .bind(&user).bind(&notification).bind(&broadcast).execute(&mut *tx).await?;
            }
        }
        tx.commit().await?;
    }
    Ok(())
}

/// Held go-live emails: the daily digest at its hour (quiet hours don't move it, since the person picked
/// the time), or one email when quiet hours end.
async fn release_email(app: &App) -> Res<()> {
    let local = format!("(now() AT TIME ZONE {ZONE})");
    let at =
        format!("(date_trunc('day',{local})+make_interval(hours=>coalesce(s.digest_hour,18)))");
    // The last time the digest hour came round. What was held before it is due.
    let due = format!(
        "((CASE WHEN {at}<={local} THEN {at} ELSE {at}-interval '1 day' END) AT TIME ZONE {ZONE})"
    );
    // On the night the clocks go back, a repeated hour reads as its second pass. During the first,
    // that is still ahead, and everything new would count as due.
    let due = format!("({due}-CASE WHEN {due}>now() THEN interval '1 hour' ELSE interval '0' END)");
    let users: Vec<(String, String, bool, DateTime<Utc>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        // Fixed fragments from this file.
        "SELECT u.id,u.email,coalesce(s.digest,false),CASE WHEN s.digest THEN {due} ELSE now() END FROM users u LEFT JOIN notification_settings s ON s.user_id=u.id WHERE EXISTS(SELECT 1 FROM held_alerts h WHERE h.user_id=u.id AND h.medium='email' AND (NOT coalesce(s.digest,false) OR h.created_at<{due})) AND (coalesce(s.digest,false) OR NOT {}) LIMIT 200",
        quiet_now()
    )))
        .fetch_all(&app.db)
        .await?;
    for (user, email, digest, before) in users {
        let mut tx = app.db.begin().await?;
        let broadcasts: Vec<String> = sqlx::query_scalar("DELETE FROM held_alerts WHERE user_id=$1 AND medium='email' AND created_at<=$2 RETURNING broadcast_id")
            .bind(&user).bind(before).fetch_all(&mut *tx).await?;
        // One line per channel. After quiet hours only streams still live are worth an email.
        let mut channels: Vec<(String, String, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT DISTINCT ON (c.id) c.username,c.display_name,b.state<>'ENDED' FROM broadcasts b JOIN channel_users c ON c.id=b.owner_id AND c.eligible JOIN follows f ON f.following_id=c.id AND f.follower_id=$1 AND f.alerts JOIN channel_users me ON me.id=$1 AND me.eligible AND me.email_verified WHERE b.id=ANY($2) AND ($3 OR b.state<>'ENDED') AND {UNBLOCKED} AND {WELCOME} AND NOT EXISTS(SELECT 1 FROM notification_settings s WHERE s.user_id=$1 AND NOT s.email) ORDER BY c.id,(b.state<>'ENDED') DESC")))
            .bind(&user).bind(&broadcasts).bind(digest).fetch_all(&mut *tx).await?;
        // Live channels first, then by name.
        channels.sort_by_key(|(_, name, live)| (!live, name.to_lowercase()));
        if let Some((_, name, live)) = channels.first() {
            let subject = match (channels.len(), live) {
                (1, true) => format!("{name} is live on S.V.E.R"),
                (1, false) => format!("{name} went live on S.V.E.R"),
                (n, _) if channels.iter().all(|c| c.2) => {
                    format!("{n} channels you follow are live on S.V.E.R")
                }
                (n, _) => format!("{n} channels you follow went live on S.V.E.R"),
            };
            let mut lines: Vec<String> = channels
                .iter()
                .take(50)
                .map(|(username, name, live)| {
                    format!(
                        "{name}{}: {}/{username}?src=alert",
                        if *live { " (live now)" } else { "" },
                        app.config.origin
                    )
                })
                .collect();
            if channels.len() > 50 {
                lines.push(format!("And {} more.", channels.len() - 50));
            }
            // A digest stays useful for longer than a single go-live email.
            let hours = if digest { 12 } else { 2 };
            live_mail(
                app,
                &mut tx,
                &user,
                &email,
                &subject,
                &lines.join("\n"),
                hours,
            )
            .await?;
        }
        tx.commit().await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::summary;
    #[test]
    fn summary_text() {
        assert_eq!(
            summary(2, 3, 1),
            "2 channels are live. New messages in 3 conversations. 1 other notification."
        );
        assert_eq!(
            summary(1, 1, 0),
            "1 channel is live. New messages in 1 conversation."
        );
        assert_eq!(summary(0, 0, 4), "4 other notifications.");
    }
}
