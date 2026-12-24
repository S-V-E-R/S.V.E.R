//! Newcomers' pictures and the bot's personal data (docs/DISCORD_BOT.md "Automod" and "Deleting a
//! member's data"), against a fake Discord API: a picture posted too early is only removed, with a
//! note; every restriction comes with a way for staff to lift it; erasing a S.V.E.R account deletes
//! what the bot keeps about its linked Discord and nothing about anyone else; and the data download
//! has it.
use super::*;
use axum::http::{Method, Uri};
use sver::discord::{commands::interaction, gateway::dispatch, tick};

#[derive(Default)]
struct Fake {
    calls: Vec<String>,
    /// Discord answers 500 to every DELETE and PATCH.
    down: bool,
    /// Discord won't take the restricted role off.
    stuck: bool,
    /// Discord refuses posts in the mod log.
    silent: bool,
    /// 961 opened their DMs.
    open: bool,
}
type Shared = Arc<Mutex<Fake>>;

/// Every call is logged as "METHOD path?query body". 961 keeps DMs closed; 962 holds Community Member.
async fn fake(
    State(state): State<Shared>,
    method: Method,
    uri: Uri,
    body: String,
) -> (StatusCode, Json<Value>) {
    let mut s = state.lock().unwrap();
    s.calls.push(format!("{method} {uri} {body}"));
    let path = uri.path().to_string();
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let answer = match (method.as_str(), parts.as_slice()) {
        ("DELETE" | "PATCH", _) if s.down => {
            return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({})));
        }
        ("DELETE", ["guilds", _, "members", _, "roles", "51"]) if s.stuck => {
            return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({})));
        }
        ("POST", ["channels", "10", "messages"]) if s.silent => {
            return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({})));
        }
        ("POST", ["users", "@me", "channels"]) => {
            let to: Value = serde_json::from_str(&body).unwrap();
            if to["recipient_id"] == "961" && !s.open {
                return (StatusCode::FORBIDDEN, Json(json!({"code": 50007})));
            }
            json!({"id": format!("dm-{}", to["recipient_id"].as_str().unwrap())})
        }
        ("POST", ["channels", to, "messages"]) => json!({"id": format!("sent-{to}")}),
        // The transcripts channel: one ticket's transcript among others.
        ("GET", ["channels", "21", "messages"]) => json!([
            {"id": "5001", "attachments": [{"filename": "ticket-9001-transcript.txt"}]},
            {"id": "5002", "attachments": [{"filename": "ticket-9002-transcript.txt"}]},
            {"id": "5003", "attachments": []}]),
        ("GET", ["guilds", "900", "members", user]) => {
            json!({"user": {"id": user, "username": format!("u{user}")},
            "nick": if *user == "970" { "Streamer" } else { "Chosen name" },
            "roles": if *user == "962" { vec!["252"] } else { vec![] }, "joined_at": "2020-01-01T00:00:00Z"})
        }
        // Role 55 holds moderator permissions.
        ("GET", ["guilds", "900"]) => json!({"owner_id": "44", "roles": [
            {"id": "900", "position": 0, "permissions": "0"},
            {"id": "252", "position": 1, "permissions": "0"},
            {"id": "55", "position": 6, "permissions": "1099511635990"}]}),
        ("GET", ["guilds", _, "roles"]) => json!([]),
        _ => json!({}),
    };
    (StatusCode::OK, Json(answer))
}

/// The bot is off again once a test ends, passed or failed: `discord_bot` starts without it.
struct Reset;
impl Drop for Reset {
    fn drop(&mut self) {
        for name in [
            "DISCORD_API",
            "DISCORD_BOT_TOKEN",
            "TWITCH_API_BASE",
            "TWITCH_ID_BASE",
        ] {
            // SAFETY: only the tests that hold OUTSIDE_APIS touch these variables.
            unsafe { std::env::remove_var(name) };
        }
    }
}
async fn start(e: &Env) -> (Shared, Reset) {
    let state: Shared = Arc::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let service = Router::new().fallback(fake).with_state(state.clone());
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    // SAFETY: as above.
    unsafe {
        std::env::set_var("DISCORD_API", format!("http://{address}"));
        std::env::set_var("DISCORD_BOT_TOKEN", "test-only-bot-token");
        std::env::set_var("TWITCH_API_BASE", "http://127.0.0.1:9");
        std::env::set_var("TWITCH_ID_BASE", "http://127.0.0.1:9");
    }
    e.sql(r#"INSERT INTO discord_home(singleton,guild_id,settings) VALUES(true,'900','{"mod_log": "10", "mod_team": "50", "restricted": "51",
        "community": "252", "pending": "253", "welcome": "150", "transcripts": "21", "tickets": "20", "myria": "61", "birthday_role": "62",
        "now_live": "63", "mentor_role": "64", "banned_words": ["examplebadword"], "nsfw_words": ["examplensfw"], "mute_at": 3,
        "new_account_days": 3, "quarantine_hours": 24}')"#).await;
    e.sql("UPDATE discord_holidays SET active=false").await;
    (state, Reset)
}
fn taken(state: &Shared) -> Vec<String> {
    std::mem::take(&mut state.lock().unwrap().calls)
}
/// The one call containing every needle.
fn find(calls: &[String], needles: &[&str]) -> String {
    let hits: Vec<&String> = calls
        .iter()
        .filter(|c| needles.iter().all(|n| c.contains(n)))
        .collect();
    assert_eq!(hits.len(), 1, "{needles:?} in {calls:#?}");
    hits[0].clone()
}
fn none(calls: &[String], needle: &str) {
    assert!(
        !calls.iter().any(|c| c.contains(needle)),
        "{needle} in {calls:#?}"
    );
}
async fn count(e: &Env, sql: impl Into<String>) -> i64 {
    // Statements written in this file.
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.into()))
        .fetch_one(&e.app.db)
        .await
        .unwrap()
}

/// A picture from `user`, who holds `roles` and joined at `joined`.
fn picture(id: &str, user: &str, roles: Value, joined: &str, content: &str) -> Value {
    json!({"id": id, "channel_id": "30", "guild_id": "900", "author": {"id": user},
        "member": {"roles": roles, "joined_at": joined}, "content": content,
        "attachments": [{"filename": "cat.png", "content_type": "image/png", "url": "https://cdn.example/cat.png"}]})
}
/// No strike and no restriction was left behind.
async fn untouched(e: &Env, calls: &[String], user: &str) {
    none(calls, "/roles/51");
    none(calls, "Strikes:");
    none(calls, "Escalation");
    for sql in [
        "SELECT count(*) FROM discord_cases WHERE user_id=",
        "SELECT count(*) FROM discord_escalations WHERE user_id=",
        "SELECT count(*) FROM discord_members WHERE restricted_at IS NOT NULL AND discord_user=",
    ] {
        assert_eq!(count(e, format!("{sql}'{user}'")).await, 0, "{sql}");
    }
}

pub async fn newcomers(e: &Env) {
    let (state, _reset) = start(e).await;
    const LONG_AGO: &str = "2020-01-01T00:00:00Z";

    // Halfway through the welcome steps: the picture goes, and a DM says why with the step they're on.
    e.sql("INSERT INTO discord_members(discord_user,joined_at,onboarding) VALUES('960',now(),'faction')").await;
    dispatch(
        &e.app,
        "MESSAGE_CREATE",
        picture("8001", "960", json!(["253"]), LONG_AGO, "my cat"),
    )
    .await;
    let c = taken(&state);
    find(&c, &["DELETE /channels/30/messages/8001"]);
    untouched(e, &c, "960").await;
    find(
        &c,
        &[
            "POST /channels/dm-960/messages",
            "finish the welcome steps",
            "not a strike",
            "Choose your faction",
            "onb:faction:myria",
        ],
    );
    find(&c, &["POST /channels/10/messages", "removed, no strike"]);
    none(&c, "POST /channels/30/messages");
    // Another right behind it goes too, without a second note.
    dispatch(
        &e.app,
        "MESSAGE_CREATE",
        picture("8002", "960", json!(["253"]), LONG_AGO, ""),
    )
    .await;
    let c = taken(&state);
    find(&c, &["DELETE /channels/30/messages/8002"]);
    none(&c, "dm-960");
    untouched(e, &c, "960").await;

    // DMs closed: a note in the channel instead, taken down again soon after, even when Discord
    // refuses the first try.
    dispatch(
        &e.app,
        "MESSAGE_CREATE",
        picture("8003", "961", json!([]), LONG_AGO, ""),
    )
    .await;
    let c = taken(&state);
    find(
        &c,
        &[
            "POST /channels/30/messages",
            "<@961>",
            "Turn on direct messages",
        ],
    );
    untouched(e, &c, "961").await;
    tick(&e.app).await.unwrap();
    none(&taken(&state), "sent-30");
    e.sql("UPDATE discord_cleanup SET available_at=now()").await;
    state.lock().unwrap().down = true;
    tick(&e.app).await.unwrap();
    state.lock().unwrap().down = false;
    find(&taken(&state), &["DELETE /channels/30/messages/sent-30"]);
    e.sql("UPDATE discord_cleanup SET available_at=now()").await;
    tick(&e.app).await.unwrap();
    find(&taken(&state), &["DELETE /channels/30/messages/sent-30"]);
    assert_eq!(count(e, "SELECT count(*) FROM discord_cleanup").await, 0);

    // Just joined but done with the steps (media quarantine), and a brand-new account: removed and
    // told, nothing more, and no welcome step to do again.
    e.sql("INSERT INTO discord_members(discord_user,joined_at,onboarded_at) VALUES('962',now(),now())")
        .await;
    let now = chrono::Utc::now();
    dispatch(
        &e.app,
        "MESSAGE_CREATE",
        picture("8004", "962", json!(["252"]), &now.to_rfc3339(), ""),
    )
    .await;
    let c = taken(&state);
    find(&c, &["DELETE /channels/30/messages/8004"]);
    let told = find(&c, &["POST /channels/dm-962/messages", "right away"]);
    assert!(!told.contains("onb:"), "{told}");
    untouched(e, &c, "962").await;
    let fresh = (((now.timestamp_millis() as u64 - 1_420_070_400_000) << 22) | 5).to_string();
    dispatch(
        &e.app,
        "MESSAGE_CREATE",
        picture("8005", &fresh, json!(["252"]), LONG_AGO, ""),
    )
    .await;
    let c = taken(&state);
    find(&c, &["DELETE /channels/30/messages/8005"]);
    untouched(e, &c, &fresh).await;

    // Doing what the note says works, however soon and however often: with their DMs on, the same
    // picture brings the steps, and once they have the role it stays up. None of it is a strike, not
    // for repeating the caption nor for its capitals.
    e.sql(r#"UPDATE discord_home SET settings=settings||'{"dupes_count": 3, "dupes_seconds": 600, "caps_percent": 70, "caps_length": 8}'"#)
        .await;
    let post = async |id: &str, user: &str, roles: Value, content: &str| {
        dispatch(
            &e.app,
            "MESSAGE_CREATE",
            picture(id, user, roles, LONG_AGO, content),
        )
        .await;
        taken(&state)
    };
    let c = post("8011", "961", json!([]), "MY NEW SETUP").await;
    find(&c, &["DELETE /channels/30/messages/8011"]);
    none(&c, "POST /channels/30/messages");
    state.lock().unwrap().open = true;
    let c = post("8012", "961", json!([]), "MY NEW SETUP").await;
    find(&c, &["DELETE /channels/30/messages/8012"]);
    find(&c, &["POST /channels/dm-961/messages", "onb:rules"]);
    let c = post("8013", "961", json!([]), "MY NEW SETUP").await;
    find(&c, &["DELETE /channels/30/messages/8013"]);
    none(&c, "dm-961");
    let c = post("8014", "961", json!(["252"]), "MY NEW SETUP").await;
    none(&c, "DELETE");
    untouched(e, &c, "961").await;
    for id in ["8021", "8022", "8023"] {
        let c = post(id, "964", json!([]), "my dog").await;
        find(&c, &[&format!("DELETE /channels/30/messages/{id}")]);
        untouched(e, &c, "964").await;
    }
    let c = post("8024", "964", json!(["252"]), "my dog").await;
    none(&c, "DELETE");
    untouched(e, &c, "964").await;
    // Only those are left out: the same post over and over still counts for a member.
    post("8025", "964", json!(["252"]), "my dog").await;
    let c = post("8026", "964", json!(["252"]), "my dog").await;
    find(&c, &["Duplicate messages", "**Strikes:** 1"]);

    // Done with the steps but without the role: waiting won't help, so the DM doesn't say it will.
    e.sql("INSERT INTO discord_members(discord_user,onboarded_at) VALUES('967',now())")
        .await;
    let c = post("8027", "967", json!([]), "").await;
    let told = find(
        &c,
        &["dm-967", "need the Community Member role", "Reply here"],
    );
    assert!(!told.contains("again later"), "{told}");
    // Without tickets a reply goes nowhere, so it isn't offered.
    e.sql("UPDATE discord_home SET settings=settings-'tickets'")
        .await;
    e.sql("INSERT INTO discord_members(discord_user,onboarded_at) VALUES('968',now())")
        .await;
    let c = post("8028", "968", json!([]), "").await;
    let told = find(&c, &["dm-968", "A moderator can help"]);
    assert!(!told.contains("Reply here"), "{told}");

    // Held until staff decide: no welcome steps to walk in by.
    e.sql("INSERT INTO discord_members(discord_user,restricted_at) VALUES('965',now())")
        .await;
    let c = post("8029", "965", json!([]), "").await;
    let told = find(&c, &["dm-965", "still reviewing your access"]);
    assert!(!told.contains("onb:"), "{told}");
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM discord_members WHERE discord_user='965' AND onboarding IS NULL"
        )
        .await,
        1
    );

    // The other checks are as strict with newcomers as with anyone: a banned word is still a strike.
    dispatch(
        &e.app,
        "MESSAGE_CREATE",
        picture("8006", "960", json!(["253"]), LONG_AGO, "examplebadword"),
    )
    .await;
    find(&taken(&state), &["Banned word", "**Strikes:** 1"]);
}

/// Every restriction automod puts on comes with a way for staff to lift it.
pub async fn restrictions(e: &Env) {
    let (state, _reset) = start(e).await;
    e.sql("INSERT INTO discord_members(discord_user,joined_at,onboarded_at) VALUES('962',now(),now())")
        .await;
    let moderator = |id: &str, kind: u64, data: Value| {
        json!({"id": id, "token": "tk", "type": kind, "guild_id": "900", "channel_id": "30",
        "member": {"user": {"id": "42"}, "permissions": "1099511635990", "roles": ["55"]}, "data": data})
    };
    let nsfw = |id: &str| {
        json!({"id": id, "channel_id": "30", "guild_id": "900", "author": {"id": "962"},
        "member": {"roles": ["252"], "joined_at": "2020-01-01T00:00:00Z"}, "content": "examplensfw", "attachments": []})
    };
    let restricted = "SELECT count(*) FROM discord_members WHERE discord_user='962' AND restricted_at IS NOT NULL";

    // Below the ladder nothing used to ask staff, so nobody could lift it. They're asked once, and
    // letting the member back doesn't welcome them all over again.
    dispatch(&e.app, "MESSAGE_CREATE", nsfw("8007")).await;
    let c = taken(&state);
    find(&c, &["PUT /guilds/900/members/962/roles/51"]);
    assert_eq!(count(e, restricted).await, 1);
    find(
        &c,
        &[
            "POST /channels/10/messages",
            "Restricted by automod",
            "mod:new:approve:962",
            "mod:new:kick:962",
            "mod:new:ban:962",
        ],
    );
    let approve = json!({"custom_id": "mod:new:approve:962", "component_type": 2});
    interaction(&e.app, moderator("a1", 3, approve)).await;
    let c = taken(&state);
    find(&c, &["DELETE /guilds/900/members/962/roles/51"]);
    none(&c, "/channels/150/messages");
    assert_eq!(count(e, restricted).await, 0);

    // On the ladder, its own proposal has the buttons: one post, not two. The command lifts the
    // restriction and closes the proposal, as it does for anyone restricted before this.
    e.sql(r#"UPDATE discord_home SET settings=settings||'{"mute_at": 1}'"#)
        .await;
    dispatch(&e.app, "MESSAGE_CREATE", nsfw("8008")).await;
    let c = taken(&state);
    find(&c, &["Escalation: approval needed", "mod:esc:dismiss:"]);
    none(&c, "mod:new:approve");
    assert_eq!(count(e, restricted).await, 1);
    let lift = json!({"name": "mod", "options": [{"type": 1, "name": "unrestrict", "options": [{"name": "user", "value": "962"}]}]});
    interaction(&e.app, moderator("a2", 2, lift)).await;
    let c = taken(&state);
    find(&c, &["DELETE /guilds/900/members/962/roles/51"]);
    find(&c, &["POST /channels/10/messages", "Restriction lifted"]);
    assert_eq!(count(e, restricted).await, 0);
    assert_eq!(
        count(
            e,
            "SELECT count(*) FROM discord_escalations WHERE user_id='962' AND resolved_at IS NULL"
        )
        .await,
        0
    );

    // The bot's application, which the answers to a command or button go through.
    e.sql("INSERT INTO discord_gateway(application_id) VALUES('app') ON CONFLICT(singleton) DO UPDATE SET application_id='app'")
        .await;
    // Lifting it twice, or for someone who never was: said so, and nothing else happens. 963 has no
    // role yet, so a lift would have welcomed them.
    let lift = |user: &str| json!({"name": "mod", "options": [{"type": 1, "name": "unrestrict", "options": [{"name": "user", "value": user}]}]});
    for (id, user) in [("a3", "962"), ("a4", "963")] {
        interaction(&e.app, moderator(id, 2, lift(user))).await;
        let c = taken(&state);
        find(&c, &["@original", &format!("<@{user}> isn't restricted.")]);
        none(&c, "DELETE");
        none(&c, "/channels/");
    }

    // Discord won't take the role off: staff are told, and everything stays for another try.
    let open =
        "SELECT count(*) FROM discord_escalations WHERE user_id='962' AND resolved_at IS NULL";
    let press = |id: String| json!({"custom_id": id, "component_type": 2});
    dispatch(&e.app, "MESSAGE_CREATE", nsfw("8009")).await;
    let escalation = count(e, "SELECT max(id) FROM discord_escalations").await;
    taken(&state);
    state.lock().unwrap().stuck = true;
    // A private answer: the command's own, or a new message beside the post, whose buttons stay.
    let beside = "POST /webhooks/";
    for (id, kind, data, answer) in [
        ("a5", 2, lift("962"), "@original"),
        ("a6", 3, press("mod:new:approve:962".into()), beside),
        (
            "a7",
            3,
            press(format!("mod:esc:dismiss:{escalation}")),
            beside,
        ),
    ] {
        interaction(&e.app, moderator(id, kind, data)).await;
        let c = taken(&state);
        find(&c, &[answer, "still restricted", r#""flags":64"#]);
        none(&c, "/channels/");
        assert_eq!(
            (count(e, restricted).await, count(e, open).await),
            (1, 1),
            "{id}"
        );
    }
    // Approved: the mute is done and isn't offered again, only the restriction is.
    let approve = press(format!("mod:esc:approve:{escalation}"));
    interaction(&e.app, moderator("a8", 3, approve)).await;
    let c = taken(&state);
    find(
        &c,
        &[
            "PATCH /guilds/900/members/962",
            "communication_disabled_until",
        ],
    );
    find(
        &c,
        &[
            "@original",
            "**mute** approved",
            "still restricted",
            "mod:new:approve:962",
        ],
    );
    assert_eq!((count(e, restricted).await, count(e, open).await), (1, 0));
    state.lock().unwrap().stuck = false;
    interaction(
        &e.app,
        moderator("a9", 3, press("mod:new:approve:962".into())),
    )
    .await;
    find(&taken(&state), &["DELETE /guilds/900/members/962/roles/51"]);
    assert_eq!(count(e, restricted).await, 0);

    // The proposal's post never reached the mod log: the next hit asks with buttons of its own, and
    // the 30-minute reminder posts the proposal again.
    state.lock().unwrap().silent = true;
    dispatch(&e.app, "MESSAGE_CREATE", nsfw("8010")).await;
    state.lock().unwrap().silent = false;
    taken(&state);
    dispatch(&e.app, "MESSAGE_CREATE", nsfw("8011")).await;
    find(
        &taken(&state),
        &["Restricted by automod", "mod:new:approve:962"],
    );
    e.sql("UPDATE discord_escalations SET created_at=now()-interval '31 minutes' WHERE resolved_at IS NULL").await;
    tick(&e.app).await.unwrap();
    let c = taken(&state);
    find(&c, &["Escalation: approval needed", "mod:esc:approve:"]);
    find(
        &c,
        &[
            "waited 30 minutes",
            "https://discord.com/channels/900/10/sent-10",
        ],
    );
}

/// What erasing the account linked to a member does to a column that can hold their Discord id.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Then {
    /// Their row goes.
    Gone,
    /// The row stays for the other people in it, without their id.
    Blanked,
    /// The row stays: a moderation record, or something other people still need.
    Kept,
}
use Then::*;
/// Every column of the bot's tables that names a member. `erasure` fails on one missing here, so a
/// new table can't be forgotten.
const PEOPLE: &[(&str, &str, Then)] = &[
    ("discord_achievements", "discord_user", Gone),
    ("discord_anniversaries", "discord_user", Gone),
    ("discord_autolink_optouts", "discord_user", Gone),
    ("discord_birthdays", "discord_user", Gone),
    ("discord_collab_responses", "discord_user", Gone),
    ("discord_collabs", "discord_user", Gone),
    ("discord_event_rsvps", "discord_user", Gone),
    ("discord_giveaway_entries", "discord_user", Gone),
    ("discord_grants", "discord_user", Gone),
    ("discord_home_grants", "discord_user", Gone),
    ("discord_joins", "user_id", Gone),
    ("discord_members", "discord_user", Gone),
    ("discord_mentors", "discord_user", Gone),
    ("discord_messages", "author_id", Gone),
    ("discord_milestones", "discord_user", Gone),
    ("discord_multipliers", "target", Gone),
    ("discord_points", "discord_user", Gone),
    ("discord_poll_votes", "discord_user", Gone),
    ("discord_quest_milestones", "discord_user", Gone),
    ("discord_quest_progress", "discord_user", Gone),
    ("discord_questions", "user_id", Gone),
    ("discord_reminders", "discord_user", Gone),
    ("discord_schedules", "discord_user", Gone),
    ("discord_signals", "target_id", Gone),
    ("discord_signals", "user_id", Gone),
    ("discord_spotlights", "discord_user", Gone),
    ("discord_stream_accounts", "discord_user", Gone),
    ("discord_stream_sessions", "discord_user", Gone),
    ("discord_streamer_profiles", "discord_user", Gone),
    ("discord_tickets", "user_id", Gone),
    ("discord_wow", "discord_user", Gone),
    ("discord_wow_runs", "discord_user", Gone),
    ("discord_xp", "discord_user", Gone),
    ("discord_custom_commands", "created_by", Blanked),
    ("discord_events", "created_by", Blanked),
    ("discord_giveaways", "created_by", Blanked),
    ("discord_giveaways", "winner_ids", Blanked),
    ("discord_mentorships", "mentee", Blanked),
    ("discord_mentorships", "mentor", Blanked),
    ("discord_polls", "created_by", Blanked),
    ("discord_seasonal_events", "created_by", Blanked),
    ("discord_spotlights", "nominated_by", Blanked),
    ("discord_temp_rooms", "owner", Blanked),
    ("discord_threads", "created_by", Blanked),
    ("discord_cases", "moderator_id", Kept),
    ("discord_cases", "user_id", Kept),
    ("discord_escalations", "resolved_by", Kept),
    ("discord_escalations", "user_id", Kept),
    ("discord_giveaways", "reviewed_by", Kept),
    ("discord_lockdowns", "locked_by", Kept),
    ("discord_lockdowns", "raiders", Kept),
    ("discord_lockdowns", "unlocked_by", Kept),
    ("discord_servers", "linked_by", Kept),
    ("discord_ticket_messages", "author_id", Kept),
    ("discord_tickets", "claimed_by", Kept),
    ("discord_tickets", "closed_by", Kept),
    ("discord_voice", "discord_user", Kept),
];
/// Columns that look like a member's but hold a S.V.E.R account.
const ACCOUNTS: &[(&str, &str)] = &[
    ("discord_home", "updated_by"),
    ("discord_rank_shown", "user_id"),
];
/// The person's rows in these tables, on someone else's things or as staff, go or stay with those.
const INSIDE: &[(&str, &str)] = &[
    ("discord_collab_responses", "discord_user"),
    ("discord_spotlights", "nominated_by"),
    ("discord_ticket_messages", "author_id"),
    ("discord_tickets", "claimed_by"),
    ("discord_tickets", "closed_by"),
];

/// One row about $ME in every table, some of them with $OTHER in them too.
const SEED: &str = r#"
INSERT INTO discord_members(discord_user,faction,joined_at,onboarded_at,sver_level,nickname) VALUES('$ME','myria',now(),now(),4,false);
INSERT INTO discord_xp(discord_user,total,rank,messages) VALUES('$ME',5000,1,40);
INSERT INTO discord_points(discord_user,faction,kind,points) VALUES('$ME','myria','chat',12);
INSERT INTO discord_achievements(discord_user,key) VALUES('$ME','first_message');
INSERT INTO discord_quests(id,name,period,needs,role) VALUES(900$N,'Test quest $N','daily','{"messages": 1}','7$N');
INSERT INTO discord_quest_progress(quest_id,discord_user,period_key,completed_at) VALUES(900$N,'$ME','2026-12-23',now());
INSERT INTO discord_quest_milestones(discord_user,completions) VALUES('$ME',10);
INSERT INTO discord_multipliers(name,factor,kind,target) VALUES('Birthday',2,'user','$ME');
INSERT INTO discord_voice(discord_user,channel_id) VALUES('$ME','room-$N');
INSERT INTO discord_stream_accounts(discord_user,platform,handle,platform_id,live_since,post_channel,message_id,eventsub) VALUES('$ME','twitch','handle$N','tw$N',now(),'40','live-$N','{none}');
INSERT INTO discord_stream_sessions(discord_user,platform,handle,started_at,ended_at,minutes) VALUES('$ME','twitch','handle$N',now(),now(),60);
INSERT INTO discord_autolink_optouts(discord_user,platform) VALUES('$ME','kick');
INSERT INTO discord_streamer_profiles(discord_user,bio) VALUES('$ME','Bio of $ME');
INSERT INTO discord_schedules(discord_user,day,at,zone) VALUES('$ME',1,'18:00','UTC');
INSERT INTO discord_milestones(discord_user,kind,value) VALUES('$ME','hours',10);
INSERT INTO discord_spotlights(kind,discord_user,nominated_by) VALUES('hero','$ME','$OTHER');
INSERT INTO discord_collabs(id,discord_user,platform,description) VALUES(900$N,'$ME','sver','Play with $ME');
INSERT INTO discord_birthdays(discord_user,month,day,year,zone,role_until) VALUES('$ME',7,4,1990,'UTC',now()+interval '1 hour');
INSERT INTO discord_anniversaries(discord_user,years) VALUES('$ME',2);
INSERT INTO discord_events(id,title,zone,starts_at,created_by) VALUES(900$N,'Event $N','UTC',now()+interval '9 days','$ME');
INSERT INTO discord_polls(id,question,options,channel_id,created_by) VALUES(900$N,'Poll $N','{a,b}','30','$ME');
INSERT INTO discord_giveaways(id,prize,minutes,status,created_by,reviewed_by,winner_ids) VALUES(900$N,'Prize $N',60,'ended','$ME','$OTHER','{$ME,$OTHER}');
INSERT INTO discord_giveaways(prize,minutes,created_by) VALUES('Pending $N',60,'$ME');
INSERT INTO discord_reminders(discord_user,channel_id,message,remind_at) VALUES('$ME','30','Remind $ME',now()+interval '9 days');
INSERT INTO discord_mentors(discord_user) VALUES('$ME');
INSERT INTO discord_mentorships(mentor,mentee,help_with,status) VALUES('$ME','$OTHER','Help for $OTHER','active');
INSERT INTO discord_threads(thread_id,channel_id,name,created_by) VALUES('thread-$N','30','A thread','$ME');
INSERT INTO discord_temp_rooms(channel_id,owner) VALUES('room-$N','$ME');
INSERT INTO discord_custom_commands(name,response,created_by) VALUES('test$N','Hello','$ME');
INSERT INTO discord_seasonal_events(name,starts_at,ends_at,created_by) VALUES('Season $N',now()+interval '9 days',now()+interval '10 days','$ME');
INSERT INTO discord_wow(discord_user,character,realm) VALUES('$ME','C$N','R');
INSERT INTO discord_wow_runs(discord_user,character,realm,seconds,status) VALUES('$ME','C$N','R',60,'accepted');
INSERT INTO discord_messages(id,channel_id,author_id,content) VALUES('msg-$N','30','$ME','Words of $ME');
INSERT INTO discord_questions(message_id,channel_id,user_id) VALUES('q-$N','30','$ME');
INSERT INTO discord_joins(user_id) VALUES('$ME');
INSERT INTO discord_signals(kind,user_id) VALUES('caps','$ME');
INSERT INTO discord_signals(kind,user_id,target_id) VALUES('pile-on','','$ME');
INSERT INTO discord_home_grants(discord_user,role) VALUES('$ME','70');
INSERT INTO discord_grants(channel_id,discord_user,role_id,guild_id) VALUES('dp-third','$ME','80','901');
INSERT INTO discord_tickets(id,user_id,thread_id,status,claimed_by,closed_by,created_at,closed_at) VALUES(900$N,'$ME','tick-$N','closed','$OTHER','$OTHER',now()-interval '2 days',now()-interval '1 day');
INSERT INTO discord_ticket_messages(ticket_id,author_id,kind,content) VALUES(900$N,'$ME','user','Ticket words of $ME'),(900$N,'$OTHER','staff','Staff answer to $ME'),(900$N,'$OTHER','note','Staff note on $ME');
INSERT INTO discord_cases(user_id,moderator_id,action,reason) VALUES('$ME','$OTHER','warn','Rude to someone'),('$ME',NULL,'warn','Automod: Spam (9 messages in 9s)'),('$ME','$OTHER','note','Private note on $ME');
INSERT INTO discord_escalations(user_id,strikes,action,resolved_at,resolved_by) VALUES('$ME',2,'mute',now(),'$OTHER');
INSERT INTO discord_lockdowns(role_id,raiders,locked_by,unlocked_by,unlocked_at) VALUES('900','{$ME}','$ME','$OTHER',now());
INSERT INTO discord_collab_responses(collab_id,discord_user) VALUES(900$N,'$OTHER');
INSERT INTO discord_event_rsvps(event_id,discord_user,status) VALUES(900$N,'$ME','going'),(900$N,'$OTHER','going');
INSERT INTO discord_poll_votes(poll_id,discord_user,option) VALUES(900$N,'$ME',0),(900$N,'$OTHER',1);
INSERT INTO discord_giveaway_entries(giveaway_id,discord_user) VALUES(900$N,'$OTHER')"#;

/// Rows naming `who`, per column in `PEOPLE`, whether the column holds one id or a list.
async fn census(e: &Env, who: &str) -> Vec<i64> {
    let mut out = vec![];
    for (table, column, _) in PEOPLE {
        let sql = format!(
            "SELECT count(*) FROM {table} t WHERE to_jsonb(t)->'{column}' ? '{who}' OR to_jsonb(t)->>'{column}'='{who}'"
        );
        out.push(count(e, sql).await);
    }
    out
}
async fn erase(e: &Env, account: &str) {
    let mut tx = e.app.db.begin().await.unwrap();
    sver::profile_jobs::erase(&mut tx, account).await.unwrap();
    tx.commit().await.unwrap();
}

/// Two linked members with everything the bot can keep: 970 is the signed-in account's Discord,
/// 972 someone else's.
async fn seed(e: &Env) {
    e.sql("INSERT INTO users(id,email,username,email_verified,date_of_birth) SELECT x,x||'@example.test',x,true,'1990-01-01' FROM unnest(ARRAY['dp-other','dp-third','dp-plain','dp-held']) x").await;
    e.sql("INSERT INTO identities(provider,subject,user_id) VALUES('discord','970','stream-owner'),('discord','972','dp-other'),('discord','973','dp-held')").await;
    e.sql("INSERT INTO discord_servers(channel_id,guild_id,guild_name,linked_by) VALUES('dp-third','901','Other server','970')").await;
    e.sql(r#"UPDATE discord_ranks SET roles='{"none": "90", "myria": "91"}' WHERE rank=1"#)
        .await;
    for (me, other, n) in [("970", "972", "1"), ("972", "970", "2")] {
        for sql in SEED.split(";\n") {
            let sql = sql
                .replace("$ME", me)
                .replace("$OTHER", other)
                .replace("$N", n);
            sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
                .execute(&e.app.db)
                .await
                .unwrap_or_else(|x| panic!("{sql}: {x}"));
        }
    }
}

pub async fn download(e: &Env) {
    let _discord = start(e).await;
    seed(e).await;
    // A strike imported from the old bot, in whatever words that one used.
    e.sql("INSERT INTO discord_cases(user_id,action,reason) VALUES('970','warn','Automod: said examplebadword, 4 times in 6s')").await;
    let (status, file) = e
        .request("GET", "/api/auth/export", Value::Null, true, false, false)
        .await;
    assert_eq!(status, StatusCode::OK);
    let data = file["data"].as_object().unwrap();
    for (table, _, _) in PEOPLE.iter().filter(|p| p.2 != Kept) {
        // Anti-abuse records, roles the sync gave, a birthday's one-day bonus, and rooms and threads
        // on Discord itself.
        let left_out = [
            "discord_joins",
            "discord_signals",
            "discord_grants",
            "discord_home_grants",
            "discord_multipliers",
            "discord_temp_rooms",
            "discord_threads",
        ];
        assert_eq!(
            data.contains_key(*table),
            !left_out.contains(table),
            "{table} in the download"
        );
    }
    assert_eq!(data["discord_xp"][0]["total"], 5000);
    assert_eq!(data["discord_birthdays"][0]["month"], 7);
    assert_eq!(data["discord_mentorships"].as_array().unwrap().len(), 2);
    let text = file.to_string();
    for there in [
        "Ticket words of 970",
        "Staff answer to 970",
        "Words of 970",
        "Rude to someone",
        "\"Automod: Spam\"",
        "Help for 970",
    ] {
        assert!(text.contains(there), "{there}");
    }
    // Nothing of anyone else's, no staff names or notes, no automod numbers.
    for absent in [
        "\"972\"",
        "of 972",
        "for 972",
        "Private note",
        "Staff note",
        "messages in 9s",
        "examplebadword",
        "in 6s",
    ] {
        assert!(!text.contains(absent), "{absent}");
    }
}

pub async fn erasure(e: &Env) {
    let (state, _reset) = start(e).await;
    seed(e).await;

    // The list covers the schema: every column that can name a member.
    let columns: Vec<(String, String)> = sqlx::query_as("SELECT table_name::text,column_name::text FROM information_schema.columns
        WHERE table_schema=current_schema() AND table_name LIKE 'discord\\_%' AND data_type IN ('text','ARRAY')
            AND (column_name ~ '(user|_by)$' OR (table_name,column_name)=('discord_multipliers','target')
                OR column_name IN ('user_id','author_id','moderator_id','target_id','owner','mentor','mentee','raiders','winner_ids'))
        ORDER BY 1,2").fetch_all(&e.app.db).await.unwrap();
    assert_eq!(columns.len(), PEOPLE.len() + ACCOUNTS.len());
    for (table, column) in &columns {
        assert!(
            PEOPLE.iter().any(|p| p.0 == table && p.1 == column)
                || ACCOUNTS.iter().any(|p| p.0 == table && p.1 == column),
            "{table}.{column} names a member: what happens to it when they delete their account?"
        );
    }
    let before = (census(e, "970").await, census(e, "972").await);
    for (p, n) in PEOPLE.iter().zip(&before.0) {
        assert!(*n > 0, "{p:?} isn't in the test data");
    }

    // ---- Nothing goes before the deletion is final ----
    e.sql("UPDATE users SET deleted_at=now()-interval '13 days' WHERE id='stream-owner'")
        .await;
    sver::profile_jobs::tick(&e.app).await.unwrap();
    assert_eq!(census(e, "970").await, before.0);
    // Canceled: still all there.
    e.sql("UPDATE users SET deleted_at=NULL WHERE id='stream-owner'")
        .await;
    sver::profile_jobs::tick(&e.app).await.unwrap();
    assert_eq!(census(e, "970").await, before.0);
    // An erasure that fails at the end takes the bot's step back with it, and the next try works.
    let mut tx = e.app.db.begin().await.unwrap();
    sver::profile_jobs::erase(&mut tx, "stream-owner")
        .await
        .unwrap();
    drop(tx);
    assert_eq!(census(e, "970").await, before.0);
    assert_eq!(count(e, "SELECT count(*) FROM discord_cleanup").await, 0);
    let influence = count(e, "SELECT count(*) FROM faction_influence").await;
    e.sql("UPDATE users SET deleted_at=now()-interval '15 days' WHERE id='stream-owner'")
        .await;
    sver::profile_jobs::tick(&e.app).await.unwrap();
    assert_eq!(
        count(e, "SELECT count(*) FROM users WHERE id='stream-owner'").await,
        0
    );

    // ---- What is left ----
    let after = (census(e, "970").await, census(e, "972").await);
    for (n, (table, column, then)) in PEOPLE.iter().enumerate() {
        let inside = INSIDE.contains(&(table, column));
        if *then != Kept {
            assert_eq!(after.0[n], 0, "{table}.{column} after erasure");
        } else if !inside {
            assert_eq!(after.0[n], before.0[n], "{table}.{column} is kept");
        }
        if !inside {
            assert_eq!(after.1[n], before.1[n], "{table}.{column} of someone else");
        }
    }
    for (what, sql, n) in [
        (
            "the other's whole ticket",
            "SELECT count(*) FROM discord_ticket_messages WHERE ticket_id=9002",
            3,
        ),
        (
            "their own ticket's messages",
            "SELECT count(*) FROM discord_ticket_messages WHERE ticket_id=9001",
            0,
        ),
        (
            "the event others are going to",
            "SELECT count(*) FROM discord_events WHERE id=9001 AND created_by=''",
            1,
        ),
        (
            "an answer to it",
            "SELECT count(*) FROM discord_event_rsvps WHERE event_id=9001",
            1,
        ),
        (
            "a vote in their poll",
            "SELECT count(*) FROM discord_poll_votes WHERE poll_id=9001",
            1,
        ),
        (
            "their giveaway's other winner",
            "SELECT count(*) FROM discord_giveaways WHERE id=9001 AND winner_ids='{972}'",
            1,
        ),
        (
            "an entry in their giveaway",
            "SELECT count(*) FROM discord_giveaway_entries WHERE giveaway_id=9001",
            1,
        ),
        (
            "their unreviewed giveaway",
            "SELECT count(*) FROM discord_giveaways WHERE prize='Pending 1'",
            0,
        ),
        (
            "open mentorships",
            "SELECT count(*) FROM discord_mentorships WHERE status IN ('pending','active')",
            0,
        ),
        (
            "what they asked a mentor for",
            "SELECT count(*) FROM discord_mentorships WHERE help_with LIKE '%970%'",
            0,
        ),
        (
            "what the other asked for",
            "SELECT count(*) FROM discord_mentorships WHERE help_with='Help for 972'",
            1,
        ),
        (
            "their strikes",
            "SELECT count(*) FROM discord_cases WHERE user_id='970' AND action='warn' AND active",
            2,
        ),
    ] {
        assert_eq!(count(e, sql).await, n, "{what}");
    }
    assert_eq!(
        count(e, "SELECT count(*) FROM faction_influence").await,
        influence
    );

    // ---- On Discord ----
    // Discord is down first: nothing is lost, and the next try finishes.
    state.lock().unwrap().down = true;
    tick(&e.app).await.unwrap();
    tick(&e.app).await.unwrap();
    assert!(count(e, "SELECT count(*) FROM discord_cleanup").await > 0);
    state.lock().unwrap().down = false;
    taken(&state);
    e.sql("UPDATE discord_cleanup SET available_at=now()").await;
    tick(&e.app).await.unwrap();
    tick(&e.app).await.unwrap();
    let c = taken(&state);
    for path in [
        "DELETE /guilds/900/members/970/roles/91 ",
        "DELETE /guilds/900/members/970/roles/61 ",
        "DELETE /guilds/900/members/970/roles/62 ",
        "DELETE /guilds/900/members/970/roles/63 ",
        "DELETE /guilds/900/members/970/roles/64 ",
        "DELETE /guilds/900/members/970/roles/70 ",
        "DELETE /guilds/900/members/970/roles/71 ",
        "DELETE /guilds/901/members/970/roles/80 ",
        "DELETE /channels/40/messages/live-1 ",
        "DELETE /channels/tick-1 ",
        "DELETE /channels/21/messages/5001 ",
    ] {
        find(&c, &[path]);
    }
    // The deleted account's username was their nickname there, though they had turned the sync off.
    find(&c, &["PATCH /guilds/900/members/970 ", r#"{"nick":null}"#]);
    // They may still be in the server: Community Member stays, and so does everything of others'.
    none(&c, "roles/252");
    none(&c, "PATCH /guilds/900/members/972");
    none(&c, "roles/72");
    none(&c, "live-2");
    none(&c, "tick-2");
    none(&c, "messages/5002");
    assert_eq!(count(e, "SELECT count(*) FROM discord_cleanup").await, 0);

    // Still chatting there: they start again from nothing.
    dispatch(&e.app, "MESSAGE_CREATE", json!({"id": "8100", "channel_id": "30", "guild_id": "900", "author": {"id": "970"},
        "member": {"roles": ["252"], "joined_at": "2020-01-01T00:00:00Z"}, "content": "hello again everyone", "attachments": []})).await;
    assert_eq!(count(e, "SELECT count(*) FROM discord_xp WHERE discord_user='970' AND total BETWEEN 1 AND 999 AND messages=1").await, 1);

    // A restriction staff haven't lifted outlives the account: rejoining doesn't shake it off.
    e.sql("INSERT INTO discord_members(discord_user,faction,joined_at,onboarded_at,sver_level,nickname,restricted_at) VALUES('973','glint',now(),now(),9,true,now())").await;
    erase(e, "dp-held").await;
    assert_eq!(count(e, "SELECT count(*) FROM discord_members WHERE discord_user='973' AND restricted_at IS NOT NULL AND faction IS NULL AND joined_at IS NULL AND onboarded_at IS NULL AND sver_level IS NULL").await, 1);

    // Discord was down for that one, and by the next try they've earned a role again under another
    // account: it isn't taken. Nor is a nickname they chose since.
    e.sql("DELETE FROM discord_cleanup").await;
    e.sql("INSERT INTO discord_home_grants(discord_user,role) VALUES('973','70'),('973','77')")
        .await;
    e.sql("INSERT INTO users(id,email,username,email_verified,date_of_birth) VALUES('dp-again','dp-again@example.test','dp-again',true,'1990-01-01')").await;
    e.sql("INSERT INTO identities(provider,subject,user_id) VALUES('discord','973','dp-again')")
        .await;
    e.sql("UPDATE discord_members SET nickname=true WHERE discord_user='973'")
        .await;
    erase(e, "dp-again").await;
    state.lock().unwrap().down = true;
    tick(&e.app).await.unwrap();
    state.lock().unwrap().down = false;
    e.sql("INSERT INTO discord_home_grants(discord_user,role) VALUES('973','70')")
        .await;
    e.sql("UPDATE discord_cleanup SET available_at=now()").await;
    none(&taken(&state), "PATCH");
    tick(&e.app).await.unwrap();
    let c = taken(&state);
    find(&c, &["DELETE /guilds/900/members/973/roles/77 "]);
    none(&c, "roles/70");
    assert_eq!(count(e, "SELECT count(*) FROM discord_cleanup").await, 0);
    // After the last try the bot stops asking.
    e.sql("INSERT INTO discord_cleanup(path,tries) VALUES('/channels/40/messages/stuck',38)")
        .await;
    state.lock().unwrap().down = true;
    tick(&e.app).await.unwrap();
    assert_eq!(count(e, "SELECT count(*) FROM discord_cleanup").await, 1);
    e.sql("UPDATE discord_cleanup SET available_at=now()").await;
    tick(&e.app).await.unwrap();
    assert_eq!(count(e, "SELECT count(*) FROM discord_cleanup").await, 0);
    state.lock().unwrap().down = false;
    // A transcripts row that lost its date would delete the whole channel: the database refuses it.
    assert!(
        sqlx::query("INSERT INTO discord_cleanup(path,ticket_id) VALUES('/channels/21',9001)")
            .execute(&e.app.db)
            .await
            .is_err()
    );

    // No Discord linked: the account goes and the bot's data isn't touched. Twice is safe.
    let rest = census(e, "972").await;
    erase(e, "dp-plain").await;
    erase(e, "dp-plain").await;
    assert_eq!(
        count(e, "SELECT count(*) FROM users WHERE id='dp-plain'").await,
        0
    );
    assert_eq!(census(e, "972").await, rest);
}
