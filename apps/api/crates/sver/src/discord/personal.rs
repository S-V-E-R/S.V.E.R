//! What the bot keeps about one Discord member (docs/DISCORD_BOT.md "Deleting a member's data"):
//! deleted when the S.V.E.R account linked to it is erased, and part of that account's data
//! download. Moderation records stay. What the bot put on Discord itself (roles, nickname, ticket
//! threads, transcripts, go-live posts) is queued in `discord_cleanup` in the same transaction and
//! cleared from `tick`, so a failed call is retried and nothing is lost when Discord is down.
use super::{bot_token, call, home};
use crate::{App, profiles::Res};
use chrono::{DateTime, Duration, Utc};
use reqwest::Method;
use serde_json::{Map, Value, json};
use sqlx::PgConnection;

/// Rows that belong to the member alone: table, the column with their Discord id, and whether the
/// data download has them (joins and signals are anti-abuse records). All are deleted. A new
/// `discord_` table with a member's id goes here or in `forget`; `tests/streams/discord_privacy.rs`
/// fails until it does.
const OWN: [(&str, &str, bool); 29] = [
    ("discord_xp", "discord_user", true),
    ("discord_points", "discord_user", true),
    ("discord_achievements", "discord_user", true),
    ("discord_quest_progress", "discord_user", true),
    ("discord_quest_milestones", "discord_user", true),
    ("discord_stream_accounts", "discord_user", true),
    ("discord_stream_sessions", "discord_user", true),
    ("discord_autolink_optouts", "discord_user", true),
    ("discord_streamer_profiles", "discord_user", true),
    ("discord_schedules", "discord_user", true),
    ("discord_milestones", "discord_user", true),
    ("discord_spotlights", "discord_user", true),
    ("discord_collabs", "discord_user", true),
    ("discord_collab_responses", "discord_user", true),
    ("discord_birthdays", "discord_user", true),
    ("discord_anniversaries", "discord_user", true),
    ("discord_event_rsvps", "discord_user", true),
    ("discord_poll_votes", "discord_user", true),
    ("discord_giveaway_entries", "discord_user", true),
    ("discord_reminders", "discord_user", true),
    ("discord_mentors", "discord_user", true),
    ("discord_wow", "discord_user", true),
    ("discord_wow_runs", "discord_user", true),
    ("discord_messages", "author_id", true),
    ("discord_questions", "user_id", true),
    ("discord_joins", "user_id", false),
    ("discord_signals", "user_id", false),
    ("discord_signals", "target_id", false),
    ("discord_tickets", "user_id", true),
];
/// Things the member made that other people take part in: they stay, without the member's id.
const HOSTED: [&str; 5] = [
    "discord_events",
    "discord_polls",
    "discord_giveaways",
    "discord_seasonal_events",
    "discord_custom_commands",
];
/// Left out of the download: staff's and other members' ids, and Twitch's subscription ids.
const HIDDEN: [&str; 7] = [
    "claimed_by",
    "closed_by",
    "reviewed_by",
    "nominated_by",
    "winner_ids",
    "eventsub",
    "target_id",
];
/// Tries before the bot stops asking Discord: about a month, once a day after the first day.
const TRIES: i32 = 40;
/// The roles that stand for what the bot keeps about a member ($1), as the path that takes each
/// back: rank, faction, birthday, Now Live, Mentor, quest rewards, and what the S.V.E.R sync gave on
/// any server.
const HELD: &str = "SELECT DISTINCT '/guilds/'||guild||'/members/'||$1||'/roles/'||role AS path FROM (
        SELECT h.guild_id guild,r.roles->>coalesce(m.faction,'none') role FROM discord_home h,discord_xp x JOIN discord_ranks r ON r.rank=x.rank
            LEFT JOIN discord_members m ON m.discord_user=x.discord_user WHERE x.discord_user=$1
        UNION ALL SELECT h.guild_id,h.settings->>m.faction FROM discord_home h,discord_members m WHERE m.discord_user=$1
        UNION ALL SELECT h.guild_id,h.settings->>'birthday_role' FROM discord_home h,discord_birthdays b WHERE b.discord_user=$1 AND b.role_until IS NOT NULL
        UNION ALL SELECT h.guild_id,h.settings->>'now_live' FROM discord_home h,discord_stream_accounts a WHERE a.discord_user=$1 AND a.live_since IS NOT NULL
        UNION ALL SELECT h.guild_id,h.settings->>'mentor_role' FROM discord_home h,discord_mentors m WHERE m.discord_user=$1
        UNION ALL SELECT h.guild_id,q.role FROM discord_home h,discord_quest_progress p JOIN discord_quests q ON q.id=p.quest_id WHERE p.discord_user=$1 AND p.completed_at IS NOT NULL
        UNION ALL SELECT h.guild_id,g.role FROM discord_home h,discord_home_grants g WHERE g.discord_user=$1
        UNION ALL SELECT guild_id,role_id FROM discord_grants WHERE discord_user=$1
    ) held WHERE role<>''";

/// The Discord accounts linked to a S.V.E.R account.
async fn linked(db: &mut PgConnection, account: &str) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT subject FROM identities WHERE provider='discord' AND user_id=$1")
        .bind(account)
        .fetch_all(db)
        .await
}

/// Erasure's step for the bot's data. Runs before the account's row, and with it the link, goes.
pub async fn erase(db: &mut PgConnection, account: &str) -> sqlx::Result<()> {
    for member in linked(db, account).await? {
        forget(db, &member).await?;
    }
    Ok(())
}

/// Deletes what the bot keeps about one Discord member, in the caller's transaction. Moderation
/// records stay: cases, escalations, a lockdown's raid list, and a restriction staff haven't lifted.
/// So does `discord_voice`, who is in a voice channel right now: it goes when they leave it, and
/// without it a room they're sitting in would count as empty and be deleted.
pub async fn forget(db: &mut PgConnection, member: &str) -> sqlx::Result<()> {
    // Community Member isn't among them, so a member who is still in the server isn't locked out.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO discord_cleanup(path) {HELD}"
    )))
    .bind(member)
    .execute(&mut *db)
    .await?;
    // The account's username, if the bot made it their nickname. Turning that off leaves the name
    // there, so the setting doesn't say; `unnamed` looks.
    sqlx::query("INSERT INTO discord_cleanup(path,nick) SELECT '/guilds/'||h.guild_id||'/members/'||$1,u.username FROM discord_home h,discord_members m
        JOIN identities i ON i.provider='discord' AND i.subject=m.discord_user JOIN users u ON u.id=i.user_id WHERE m.discord_user=$1")
        .bind(member)
        .execute(&mut *db)
        .await?;
    // Their go-live posts, ticket threads and ticket transcripts.
    sqlx::query("INSERT INTO discord_cleanup(path) SELECT '/channels/'||post_channel||'/messages/'||message_id FROM discord_stream_accounts
        WHERE discord_user=$1 AND post_channel IS NOT NULL AND message_id IS NOT NULL
        UNION ALL SELECT '/channels/'||thread_id FROM discord_tickets WHERE user_id=$1 AND thread_id IS NOT NULL")
        .bind(member)
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT INTO discord_cleanup(path,ticket_id,ticket_opened,ticket_closed)
        SELECT '/channels/'||(h.settings->>'transcripts'),t.id,t.created_at,t.closed_at FROM discord_home h,discord_tickets t
        WHERE t.user_id=$1 AND h.settings->>'transcripts'<>''")
        .bind(member)
        .execute(&mut *db)
        .await?;

    for (table, column, _) in OWN {
        // Fixed names from the list above; the member's id is bound.
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE {column}=$1"
        )))
        .bind(member)
        .execute(&mut *db)
        .await?;
    }
    for sql in [
        "DELETE FROM discord_home_grants WHERE discord_user=$1",
        "DELETE FROM discord_grants WHERE discord_user=$1",
        "DELETE FROM discord_multipliers WHERE kind='user' AND target=$1",
        // A giveaway still waiting for staff has nobody else in it.
        "DELETE FROM discord_giveaways WHERE created_by=$1 AND status='pending'",
        "UPDATE discord_giveaways SET winner_ids=array_remove(winner_ids,$1) WHERE $1=ANY(winner_ids)",
        // An open mentorship ends, so the other person can be matched again. What the mentee wrote
        // goes with the mentee.
        "UPDATE discord_mentorships SET status=CASE WHEN status IN ('pending','active') THEN 'cancelled' ELSE status END,
            help_with=CASE WHEN mentee=$1 THEN '' ELSE help_with END,
            mentor=CASE WHEN mentor=$1 THEN '' ELSE mentor END,mentee=CASE WHEN mentee=$1 THEN '' ELSE mentee END
            WHERE mentor=$1 OR mentee=$1",
        "UPDATE discord_spotlights SET nominated_by=NULL WHERE nominated_by=$1",
        "UPDATE discord_threads SET created_by=NULL WHERE created_by=$1",
        "UPDATE discord_temp_rooms SET owner='' WHERE owner=$1",
    ] {
        sqlx::query(sql).bind(member).execute(&mut *db).await?;
    }
    for table in HOSTED {
        // Fixed names, as above.
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET created_by='' WHERE created_by=$1"
        )))
        .bind(member)
        .execute(&mut *db)
        .await?;
    }
    // Faction, onboarding and sync go with the row; an open restriction comes back alone.
    let restricted: Option<DateTime<Utc>> = sqlx::query_scalar(
        "DELETE FROM discord_members WHERE discord_user=$1 RETURNING restricted_at",
    )
    .bind(member)
    .fetch_optional(&mut *db)
    .await?
    .flatten();
    if let Some(at) = restricted {
        sqlx::query("INSERT INTO discord_members(discord_user,restricted_at) VALUES($1,$2)")
            .bind(member)
            .bind(at)
            .execute(&mut *db)
            .await?;
    }
    Ok(())
}

/// The bot's rows about a S.V.E.R account's linked Discord, for the data download: one list per
/// table, as the rest of the file. Empty when no Discord is linked. A moderation case comes with its
/// reason but not who acted. An automod one names only the rule, never the numbers or words that set
/// it off, so one in other words (imported from the old bot) says just "Automod". Staff notes, open
/// escalations and anti-abuse signals stay out.
pub async fn export(db: &mut PgConnection, account: &str) -> sqlx::Result<Map<String, Value>> {
    let members = linked(db, account).await?;
    let mut data = Map::new();
    if members.is_empty() {
        return Ok(data);
    }
    let whole = OWN
        .iter()
        .filter(|t| t.2)
        .map(|t| (t.0, t.1))
        .chain([("discord_members", "discord_user")])
        .chain(HOSTED.map(|t| (t, "created_by")))
        .map(|(t, c)| (t, format!("SELECT * FROM {t} WHERE {c}=ANY($1)")));
    let picked = [
        ("discord_ticket_messages", "SELECT m.ticket_id,m.kind,m.content,m.attachments,m.created_at FROM discord_ticket_messages m JOIN discord_tickets t ON t.id=m.ticket_id WHERE t.user_id=ANY($1) AND m.kind<>'note' ORDER BY m.id"),
        ("discord_mentorships", "SELECT CASE WHEN mentee=ANY($1) THEN 'mentee' ELSE 'mentor' END AS you_were,CASE WHEN mentee=ANY($1) THEN help_with END AS help_with,platform,status,created_at,completed_at FROM discord_mentorships WHERE mentor=ANY($1) OR mentee=ANY($1)"),
        ("discord_cases", "SELECT id,action,CASE WHEN moderator_id IS NOT NULL OR reason IN ('Automod: mass spam','Posted in the ban trap','The timed ban ended') THEN reason
            ELSE coalesce(substring(reason FROM '^(Automod: (NSFW content|NSFW link|NSFW attachment|NSFW flagged media|NSFW embed|Spam|Blocked link|Excessive caps|Duplicate messages|Banned word|Unverified media|Media quarantine)) \\('),'Automod') END AS reason,active,expires_at,lifted_at,created_at FROM discord_cases WHERE user_id=ANY($1) AND action<>'note' ORDER BY id"),
    ]
    .map(|(t, sql)| (t, sql.to_string()));
    for (table, sql) in whole.chain(picked) {
        // Fixed statements and names from the lists above; the ids are bound.
        let rows: Value = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT coalesce(jsonb_agg(to_jsonb(t)-$2::text[]),'[]') FROM ({sql}) t"
        )))
        .bind(&members)
        .bind(&HIDDEN[..])
        .fetch_one(&mut *db)
        .await?;
        if rows.as_array().is_some_and(|r| !r.is_empty()) {
            data.insert(table.into(), rows);
        }
    }
    Ok(data)
}

/// Queues a message the bot posted to be deleted in `seconds`.
pub(super) async fn delete_later(app: &App, channel: &str, message: &str, seconds: i32) -> Res<()> {
    sqlx::query(
        "INSERT INTO discord_cleanup(path,available_at) VALUES($1,now()+make_interval(secs=>$2))",
    )
    .bind(format!("/channels/{channel}/messages/{message}"))
    .bind(f64::from(seconds))
    .execute(&app.db)
    .await?;
    Ok(())
}

/// Done when it's deleted or already gone; else Discord's status, 0 when it didn't answer.
async fn deleted(app: &App, path: &str) -> Result<(), u16> {
    settled(call(app, Method::DELETE, path, None).await)
}
fn settled(answer: Option<(u16, Value)>) -> Result<(), u16> {
    match answer {
        Some((status, _)) if status < 300 || status == 404 => Ok(()),
        Some((status, _)) => Err(status),
        None => Err(0),
    }
}

/// Clears the nickname the bot gave a member (`path`), unless they have another one by now.
async fn unnamed(app: &App, path: &str, nick: &str) -> Result<(), u16> {
    match call(app, Method::GET, path, None).await {
        Some((200, m)) if m["nick"] == nick => {
            settled(call(app, Method::PATCH, path, Some(json!({"nick": null}))).await)
        }
        answer => settled(answer),
    }
}

/// The transcripts the bot posted for one ticket, found by their file name: `path` is the channel.
/// More than one when the ticket was reopened. Err while any may be left.
// ponytail: reads the channel 100 messages at a time from the day the ticket opened; keep each
// transcript's message id on the ticket if that channel ever holds tens of thousands.
async fn transcripts(
    app: &App,
    path: &str,
    ticket: i64,
    opened: DateTime<Utc>,
    closed: Option<DateTime<Utc>>,
) -> Result<(), u16> {
    let name = format!("ticket-{ticket}-transcript.txt");
    // A Discord id holds its time: the first possible id at that moment.
    let id_at = |t: DateTime<Utc>| ((t.timestamp_millis() - 1_420_070_400_000).max(0) as u64) << 22;
    let last = closed.map_or(u64::MAX, |t| id_at(t + Duration::hours(1)));
    let mut after = id_at(opened);
    loop {
        let page = match call(
            app,
            Method::GET,
            &format!("{path}/messages?limit=100&after={after}"),
            None,
        )
        .await
        {
            Some((200, page)) => page.as_array().cloned().unwrap_or_default(),
            // The channel is gone, and its transcripts with it.
            Some((404, _)) => return Ok(()),
            answer => return Err(answer.map_or(0, |a| a.0)),
        };
        for m in &page {
            let ours = m["attachments"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|a| a["filename"] == name.as_str());
            if let (true, Some(id)) = (ours, m["id"].as_str()) {
                deleted(app, &format!("{path}/messages/{id}")).await?;
            }
        }
        let newest = page
            .iter()
            .filter_map(|m| m["id"].as_str()?.parse::<u64>().ok())
            .max();
        match newest {
            Some(id) if page.len() == 100 && id > after && id < last => after = id,
            _ => return Ok(()),
        }
    }
}

#[derive(sqlx::FromRow)]
struct Due {
    id: i64,
    path: String,
    nick: Option<String>,
    ticket_id: Option<i64>,
    ticket_opened: Option<DateTime<Utc>>,
    ticket_closed: Option<DateTime<Utc>>,
    tries: i32,
}
impl Due {
    /// For the log. The path itself stays out of it: it names the member.
    fn kind(&self) -> &'static str {
        match (&self.nick, self.ticket_id) {
            (Some(_), _) => "nickname",
            (_, Some(_)) => "transcript",
            _ if self.path.contains("/roles/") => "role",
            _ if self.path.contains("/messages/") => "message",
            _ => "ticket_thread",
        }
    }
}
/// Every few seconds: what is due to be cleared on Discord. A failure waits longer each time, up to
/// a day.
pub async fn tick(app: &App) -> Res<()> {
    if bot_token().is_none() || home::guild(app).await.is_none() {
        return Ok(());
    }
    let due: Vec<Due> = sqlx::query_as("UPDATE discord_cleanup SET tries=tries+1,available_at=now()+least(make_interval(mins=>power(2,least(tries,11))::int),interval '1 day')
        WHERE id IN (SELECT id FROM discord_cleanup WHERE available_at<=now() ORDER BY available_at LIMIT 10 FOR UPDATE SKIP LOCKED)
        RETURNING id,path,nick,ticket_id,ticket_opened,ticket_closed,tries")
        .fetch_all(&app.db).await?;
    for d in due {
        let done = if let Some(nick) = &d.nick {
            unnamed(app, &d.path, nick).await
        } else if let (Some(ticket), Some(opened)) = (d.ticket_id, d.ticket_opened) {
            transcripts(app, &d.path, ticket, opened, d.ticket_closed).await
        } else if held(app, &d.path).await? {
            Ok(())
        } else {
            deleted(app, &d.path).await
        };
        if let Err(status) = done {
            if d.tries < TRIES {
                continue;
            }
            eprintln!(
                "discord_event=cleanup outcome=gave_up kind={} status={status} id={}",
                d.kind(),
                d.id
            );
        }
        sqlx::query("DELETE FROM discord_cleanup WHERE id=$1")
            .bind(d.id)
            .execute(&app.db)
            .await?;
    }
    Ok(())
}
/// Whether this takes back a role its member has since earned again: then it's theirs to keep.
async fn held(app: &App, path: &str) -> Res<bool> {
    let ["", "guilds", _, "members", member, "roles", _] = path.split('/').collect::<Vec<_>>()[..]
    else {
        return Ok(false);
    };
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS(SELECT 1 FROM ({HELD}) h WHERE path=$2)"
    )))
    .bind(member)
    .bind(path)
    .fetch_one(&app.db)
    .await?)
}
