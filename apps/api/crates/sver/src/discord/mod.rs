//! The S.V.E.R Discord bot (docs/COMMUNITY.md "Discord bot"): a streamer adds it to their Discord
//! server, it posts when they go live and keeps Discord roles in step with S.V.E.R: subscribers to
//! the channel, each faction, and members of the streamer's guild. REST only, with the bot token;
//! no gateway connection. `DISCORD_BOT_TOKEN` (plus the Discord sign-in app's client ID and secret)
//! turns it on.
//!
//! Roles are the streamer's own, picked in Studio. The bot only removes a role it gave (recorded in
//! `discord_grants`), so roles a server's moderators hand out by hand are never touched.
//!
//! The community bot on the S.V.E.R home server (docs/DISCORD_BOT.md) adds a Gateway connection
//! (`gateway`), slash commands (`commands`), the staff settings for that server (`home`), levels,
//! factions, the S.V.E.R sync (`sync`), streamers (`streamers`, `collab`), moderation
//! (`moderation`) and the community features (`community`).
pub mod card;
pub mod collab;
pub mod commands;
pub mod community;
pub mod factions;
pub mod gateway;
pub mod home;
pub mod levels;
pub mod moderation;
pub mod personal;
pub mod quests;
pub mod streamers;
pub mod sync;

/// Gives (or takes back) a role on a server; false when Discord refused.
pub(crate) async fn role(app: &App, guild: &str, user: &str, role: &str, give: bool) -> bool {
    let method = if give { Method::PUT } else { Method::DELETE };
    let path = format!("/guilds/{guild}/members/{user}/roles/{role}");
    matches!(call(app, method, &path, None).await, Some((status, _)) if status < 300)
}
/// True when Discord says someone isn't on the server (any other answer isn't proof).
pub(crate) async fn left(app: &App, guild: &str, user: &str) -> bool {
    let path = format!("/guilds/{guild}/members/{user}");
    matches!(call(app, Method::GET, &path, None).await, Some((404, b)) if b["code"] == 10007)
}
/// Sends a direct message; false when the member's DMs are closed to the bot.
pub(crate) async fn dm(app: &App, user: &str, message: Value) -> bool {
    let Some((200, channel)) = call(
        app,
        Method::POST,
        "/users/@me/channels",
        Some(json!({"recipient_id": user})),
    )
    .await
    else {
        return false;
    };
    match channel["id"].as_str() {
        Some(id) => send(app, id, message).await.is_some(),
        None => false,
    }
}
/// Posts a message to a channel; its id when Discord took it.
pub(crate) async fn send(app: &App, channel: &str, message: Value) -> Option<String> {
    match call(
        app,
        Method::POST,
        &format!("/channels/{channel}/messages"),
        Some(message),
    )
    .await
    {
        Some((status, body)) if status < 300 => body["id"].as_str().map(String::from),
        _ => None,
    }
}

use crate::{
    App,
    profiles::{self, Fail, Res},
    security as sec,
};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::Redirect,
    routing::{get, post},
};
use axum_extra::extract::cookie::CookieJar;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// View Channels, Send Messages, Embed Links and Manage Roles: nothing more.
const PERMISSIONS: u64 = 1024 | 2048 | 16384 | 268_435_456;
/// A full role sweep per server this often (plus right after Studio saves).
const SWEEP_MINUTES: i32 = 15;
/// The colour of every post that isn't about a faction, a season or a staff alert: the site's steel
/// accent (docs/DISCORD_BOT.md "The bot's look").
pub(crate) const HOUSE: u32 = 0xC9_CED6;
const FACTIONS: [&str; 3] = ["myria", "aetheron", "glint"];

pub(crate) fn api() -> String {
    std::env::var("DISCORD_API").unwrap_or_else(|_| "https://discord.com/api/v10".into())
}
pub(crate) fn bot_token() -> Option<String> {
    std::env::var("DISCORD_BOT_TOKEN")
        .ok()
        .filter(|t| !t.is_empty())
}
fn client(app: &App) -> Option<&crate::oauth::Provider> {
    app.config.providers.iter().find(|p| p.name == "discord")
}
fn available(app: &App) -> bool {
    bot_token().is_some() && client(app).is_some()
}
fn callback(app: &App) -> String {
    format!("{}/api/me/discord/callback", app.config.origin)
}

/// One Discord API call: the status and JSON body, or None when Discord couldn't be reached. A
/// rate-limited call waits as Discord asks (up to 5 seconds) and is tried once more.
pub(crate) async fn call(
    app: &App,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Option<(u16, Value)> {
    let token = bot_token()?;
    for attempt in 0..2 {
        let mut request = app
            .http
            .request(method.clone(), format!("{}{path}", api()))
            .header("Authorization", format!("Bot {token}"));
        if let Some(body) = &body {
            request = request.json(body);
        }
        let response = request.send().await.ok()?;
        let status = response.status().as_u16();
        let body = response.json().await.unwrap_or(Value::Null);
        if status == 429 && attempt == 0 {
            let wait = body["retry_after"].as_f64().unwrap_or(1.0).clamp(0.0, 5.0);
            tokio::time::sleep(std::time::Duration::from_secs_f64(wait)).await;
            continue;
        }
        return Some((status, body));
    }
    None
}

/// What a failed call means for the streamer, shown in Studio; None for a passing problem.
fn problem((status, body): &(u16, Value)) -> Option<&'static str> {
    match (status, body["code"].as_i64()) {
        (403, Some(50013)) => Some(
            "The bot can't give one of the roles. In Discord, open Server Settings → Roles and drag the S.V.E.R role above every role you picked.",
        ),
        (403, Some(50001)) | (404, Some(10004)) => {
            Some("The bot isn't in your Discord server anymore. Add it again.")
        }
        (404, Some(10003)) => Some("The go-live channel was deleted in Discord. Pick another one."),
        (404, Some(10011)) => Some("One of the roles was deleted in Discord. Pick it again."),
        _ => None,
    }
}
async fn set_problem(app: &App, channel: &str, problem: Option<&str>) -> Res<()> {
    sqlx::query("UPDATE discord_servers SET problem=$2 WHERE channel_id=$1")
        .bind(channel)
        .bind(problem)
        .execute(&app.db)
        .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Server {
    guild_id: String,
    guild_name: String,
    post_channel: Option<String>,
    sub_role: Option<String>,
    guild_role: Option<String>,
    faction_roles: Value,
    problem: Option<String>,
    synced_at: Option<chrono::DateTime<chrono::Utc>>,
    /// The Discord account that added the bot; None for links older than migration 0222.
    linked_by: Option<String>,
}
async fn server(app: &App, channel: &str) -> Res<Option<Server>> {
    Ok(sqlx::query_as("SELECT guild_id,guild_name,post_channel,sub_role,guild_role,faction_roles,problem,synced_at,linked_by FROM discord_servers WHERE channel_id=$1")
        .bind(channel).fetch_optional(&app.db).await?)
}

const ADMINISTRATOR: u64 = 1 << 3;
const MANAGE_GUILD: u64 = 1 << 5;
const MANAGE_ROLES: u64 = 1 << 28;
/// What makes a role a staff role, which the bot never hands out: Kick, Ban, Administrator, Manage
/// Channels, Manage Server, Manage Messages, Manage Roles, Manage Webhooks, Moderate Members.
const STAFF_ROLE: u64 = 1 << 1
    | 1 << 2
    | ADMINISTRATOR
    | 1 << 4
    | MANAGE_GUILD
    | 1 << 13
    | MANAGE_ROLES
    | 1 << 29
    | 1 << 40;
/// A role whose permissions can't be read counts as staff.
fn staff_role(role: &Value) -> bool {
    role["permissions"]
        .as_str()
        .and_then(|p| p.parse::<u64>().ok())
        .is_none_or(|p| p & STAFF_ROLE != 0)
}
/// Someone's server-wide permissions, from Discord's guild object: @everyone's (its id is the
/// server's) plus each of their roles'. The server's owner has them all.
fn permissions(server: &Value, guild: &str, user: &str, roles: &[String]) -> u64 {
    if server["owner_id"] == user {
        return u64::MAX;
    }
    server["roles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["id"] == guild || roles.iter().any(|m| r["id"] == m.as_str()))
        .filter_map(|r| r["permissions"].as_str()?.parse::<u64>().ok())
        .fold(0, |all, p| all | p)
}

/// The link still stands: whoever added the bot manages that Discord server today. Its staff roles,
/// or why not: a conflict that stays until someone acts, or unavailable while Discord can't say.
async fn standing(app: &App, s: &Server) -> Res<HashSet<String>> {
    let again = || {
        Fail::conflict(
            "S.V.E.R can't confirm that whoever added the bot still manages this Discord server, so posts and roles are paused. Add the bot again with a Discord account that has Manage Server there.",
        )
    };
    let linker = s.linked_by.as_deref().ok_or_else(again)?;
    let server = read(app, &format!("/guilds/{}", s.guild_id)).await?;
    if server["owner_id"] != linker {
        let path = format!("/guilds/{}/members/{linker}", s.guild_id);
        let member = match call(app, Method::GET, &path, None).await {
            Some((200, member)) => member,
            Some((404, _)) => return Err(again()),
            _ => return Err(unanswered()),
        };
        let roles: Vec<String> =
            serde_json::from_value(member["roles"].clone()).map_err(|_| unanswered())?;
        if permissions(&server, &s.guild_id, linker, &roles) & (MANAGE_GUILD | ADMINISTRATOR) == 0 {
            return Err(again());
        }
    }
    staff_ids(&server["roles"])
}
fn staff_ids(roles: &Value) -> Res<HashSet<String>> {
    Ok(roles
        .as_array()
        .ok_or_else(unanswered)?
        .iter()
        .filter(|r| staff_role(r))
        .filter_map(|r| r["id"].as_str().map(String::from))
        .collect())
}

/// A server read live from Discord: every channel (id, name, type, parent), every role but
/// @everyone and managed ones (whether the bot can give it, and whether it's a staff role), and the
/// bot's own server-wide permissions.
pub(crate) struct Lists {
    pub channels: Vec<Value>,
    pub roles: Vec<Value>,
    pub permissions: u64,
}
/// One read from Discord: a conflict when `problem` can explain the refusal, unavailable otherwise.
async fn read(app: &App, path: &str) -> Res<Value> {
    match call(app, Method::GET, path, None).await {
        Some((200, body)) => Ok(body),
        refused => Err(match refused.as_ref().and_then(problem) {
            Some(why) => Fail::conflict(why),
            None => unanswered(),
        }),
    }
}
fn unanswered() -> Fail {
    Fail::unavailable("Discord didn't answer. Try again in a minute.")
}
pub(crate) async fn lists(app: &App, guild: &str) -> Res<Lists> {
    // The first refusal ends it: Discord blocks an address that keeps collecting them.
    let channels = read(app, &format!("/guilds/{guild}/channels")).await?;
    let roles = read(app, &format!("/guilds/{guild}/roles")).await?;
    let me = read(app, "/users/@me").await?;
    let me = me["id"].as_str().unwrap_or_default();
    let bot = read(app, &format!("/guilds/{guild}/members/{me}")).await?;
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let position = |id: &str| {
        list(&roles)
            .iter()
            .find(|r| r["id"] == id)
            .and_then(|r| r["position"].as_i64())
            .unwrap_or(0)
    };
    // The bot can give a role only below its own highest role.
    let mine: Vec<String> = list(&bot["roles"])
        .iter()
        .filter_map(|r| r.as_str().map(String::from))
        .collect();
    let top = mine.iter().map(|r| position(r)).max().unwrap_or(0);
    // Server-wide permissions: @everyone's (its id is the server's) plus each of the bot's roles.
    let permissions = list(&roles)
        .iter()
        .filter(|r| r["id"] == guild || mine.iter().any(|m| r["id"] == m.as_str()))
        .filter_map(|r| r["permissions"].as_str()?.parse::<u64>().ok())
        .fold(0, |all, p| all | p);
    let channels = list(&channels)
        .into_iter()
        .map(|c| json!({"id": c["id"], "name": c["name"], "type": c["type"], "parent": c["parent_id"]}))
        .collect();
    let roles = list(&roles)
        .into_iter()
        .filter(|r| r["id"] != guild && r["managed"] != true)
        .map(|r| json!({"id": r["id"], "name": r["name"], "givable": r["position"].as_i64().unwrap_or(0) < top, "staff": staff_role(&r)}))
        .collect();
    Ok(Lists {
        channels,
        roles,
        permissions,
    })
}

/// The server's staff roles, which the bot never hands out.
pub(crate) async fn staff_roles(app: &App, guild: &str) -> Res<HashSet<String>> {
    staff_ids(&read(app, &format!("/guilds/{guild}/roles")).await?)
}
/// Why a command can't have the bot give this role, if it can't: the bot has to be able to, it's a
/// staff role, or the person asking couldn't give it themselves in Discord.
pub(crate) async fn cannot_give(
    app: &App,
    guild: &str,
    i: &commands::Interaction,
    role: &str,
) -> Res<Option<&'static str>> {
    let l = lists(app, guild).await?;
    let Some(picked) = l
        .roles
        .iter()
        .find(|r| r["id"] == role && r["givable"] == true)
    else {
        return Ok(Some(
            "Pick a role below the bot's own role (Server Settings → Roles).",
        ));
    };
    if picked["staff"] != false {
        return Ok(Some(
            "The bot doesn't give roles that carry staff permissions. Pick another one.",
        ));
    }
    let server = read(app, &format!("/guilds/{guild}")).await?;
    if server["owner_id"] == i.user.as_str() {
        return Ok(None);
    }
    let top = |held: &[String]| {
        let roles = server["roles"].as_array().into_iter().flatten();
        roles
            .filter(|r| held.iter().any(|h| r["id"] == h.as_str()))
            .filter_map(|r| r["position"].as_i64())
            .max()
    };
    let gives_roles =
        permissions(&server, guild, &i.user, &i.roles) & (MANAGE_ROLES | ADMINISTRATOR) != 0;
    // A role Discord doesn't list for the server has no position, and is refused.
    let below = top(&[role.to_string()]).is_some_and(|p| Some(p) < top(&i.roles));
    Ok((!gives_roles || !below).then_some(
        "Pick a role you could give yourself: that needs Manage Roles, and a role of yours above it.",
    ))
}

/// The server's text channels and roles, read live from Discord, for a link that still stands.
/// Every caller shares one limit per account, which has one server.
async fn choices(app: &App, account: &str, s: &Server) -> Res<(Vec<Value>, Vec<Value>)> {
    profiles::rate(app, format!("discord-lists:{account}"), 20, 60).await?;
    standing(app, s).await?;
    let l = lists(app, &s.guild_id).await?;
    let text = l
        .channels
        .into_iter()
        .filter(|c| matches!(c["type"].as_i64(), Some(0 | 5)))
        .map(|c| json!({"id": c["id"], "name": c["name"]}))
        .collect();
    Ok((text, l.roles))
}

/// GET /api/me/discord: whether the bot is available, and the linked server with its choices.
async fn mine(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let me = profiles::signed_in(&app, &jar).await?;
    let Some(s) = server(&app, &me.id).await? else {
        return Ok(Json(json!({"available": available(&app), "server": null})));
    };
    let (channels, roles, error) = match choices(&app, &me.id, &s).await {
        Ok((c, r)) => (c, r, None),
        Err(e) => (vec![], vec![], Some(e.message)),
    };
    Ok(Json(json!({"available": available(&app), "server": {
        "guild_name": s.guild_name, "post_channel": s.post_channel, "sub_role": s.sub_role,
        "guild_role": s.guild_role, "faction_roles": s.faction_roles,
        "problem": error.or(s.problem.map(Into::into)), "synced_at": s.synced_at,
        "channels": channels, "roles": roles,
    }})))
}

/// POST /api/me/discord/install: Discord's "add to server" page for this channel.
async fn install(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let me = profiles::signed_in(&app, &jar).await?;
    Ok(Json(json!({"url": install_url(&app, &me.id).await?})))
}
/// Adding the bot again can reset its permissions to the ones asked for, so for the home server the
/// page asks for everything the community bot needs. A channel linked to it gets only that server;
/// a staff member with no link gets it picked already. Anyone else who picks it is sent back for
/// the rest (`link`).
async fn install_url(app: &App, account: &str) -> Res<String> {
    let Some(p) = client(app).filter(|_| available(app)) else {
        return Err(Fail::unavailable("The Discord bot isn't available yet."));
    };
    let home: Option<(String, bool)> = sqlx::query_as("SELECT h.guild_id,s.channel_id IS NOT NULL FROM discord_home h LEFT JOIN discord_servers s ON s.channel_id=$1 WHERE s.guild_id=h.guild_id OR (s.channel_id IS NULL AND EXISTS(SELECT 1 FROM staff_roles WHERE user_id=$1 AND role='admin'))")
        .bind(account).fetch_optional(&app.db).await?;
    let permissions = PERMISSIONS | home.as_ref().map_or(0, |_| home::needed());
    // The state names this account and what was asked for, and expires in 10 minutes; sealed, so it
    // can't be forged.
    let expires = chrono::Utc::now().timestamp() + 600;
    let state = sec::seal(
        app,
        "discord-install",
        &format!("{account}:{expires}:{permissions}"),
    )?;
    let mut url = url::Url::parse("https://discord.com/oauth2/authorize")
        .map_err(|_| Fail::bad("Invalid URL."))?;
    url.query_pairs_mut()
        .append_pair("client_id", &p.client_id)
        .append_pair("scope", "bot identify")
        .append_pair("permissions", &permissions.to_string())
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &callback(app))
        .append_pair("integration_type", "0")
        .append_pair("state", &state);
    if let Some((guild, linked)) = &home {
        url.query_pairs_mut()
            .append_pair("guild_id", guild)
            .append_pair("disable_guild_select", &linked.to_string());
    }
    Ok(url.into())
}

#[derive(Deserialize)]
pub struct Callback {
    code: Option<String>,
    state: Option<String>,
}
/// GET /api/me/discord/callback: Discord sends the streamer back after adding the bot. The code
/// exchange proves which server it joined and which Discord account added it.
async fn callback_route(
    State(app): State<App>,
    jar: CookieJar,
    Query(input): Query<Callback>,
) -> Redirect {
    let target = |outcome: &str| Redirect::to(&format!("/studio/discord?{outcome}"));
    match link(&app, &jar, input).await {
        Ok(None) => target("linked=1"),
        Ok(Some(again)) => Redirect::to(&again),
        Err(e) => target(&format!(
            "error={}",
            url::form_urlencoded::byte_serialize(e.message.as_bytes()).collect::<String>()
        )),
    }
}
/// Links the server. Returns Discord's page to visit again when the home server was added without
/// asking for all the community bot needs there.
async fn link(app: &App, jar: &CookieJar, input: Callback) -> Res<Option<String>> {
    let me = profiles::signed_in(app, jar).await?;
    let refused = || Fail::bad("Adding the bot didn't finish. Try again from Studio.");
    let (Some(code), Some(state)) = (input.code, input.state) else {
        return Err(refused());
    };
    let opened = sec::unseal(app, "discord-install", &state).map_err(|_| refused())?;
    let [who, expires, asked] = opened.split(':').collect::<Vec<_>>()[..] else {
        return Err(refused());
    };
    if who != me.id || expires.parse::<i64>().unwrap_or(0) < chrono::Utc::now().timestamp() {
        return Err(refused());
    }
    profiles::rate(app, format!("discord-link:{}", me.id), 10, 600).await?;
    let p = client(app).ok_or_else(refused)?;
    let response = app
        .http
        .post(format!("{}/oauth2/token", api()))
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", &callback(app)),
            ("client_id", &p.client_id),
            ("client_secret", &p.client_secret),
        ])
        .send()
        .await
        .map_err(|_| refused())?;
    let body: Value = response.json().await.map_err(|_| refused())?;
    let (Some(guild), name) = (body["guild"]["id"].as_str(), body["guild"]["name"].as_str()) else {
        return Err(refused());
    };
    let linker: Value = app
        .http
        .get(format!("{}/users/@me", api()))
        .bearer_auth(body["access_token"].as_str().ok_or_else(refused)?)
        .send()
        .await
        .map_err(|_| refused())?
        .json()
        .await
        .map_err(|_| refused())?;
    let linker = linker["id"].as_str().ok_or_else(refused)?;
    let digits = |id: &str| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit());
    if !digits(guild) || !digits(linker) {
        return Err(refused());
    }
    let mut tx = app.db.begin().await?;
    // A different server replaces the old link; the old server's grants no longer apply.
    sqlx::query("DELETE FROM discord_grants WHERE channel_id=$1 AND guild_id<>$2")
        .bind(&me.id)
        .bind(guild)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO discord_servers(channel_id,guild_id,guild_name,linked_by) VALUES($1,$2,$3,$4) ON CONFLICT(channel_id) DO UPDATE SET guild_name=EXCLUDED.guild_name,linked_by=EXCLUDED.linked_by,problem=NULL,synced_at=NULL,
        post_channel=CASE WHEN discord_servers.guild_id=EXCLUDED.guild_id THEN discord_servers.post_channel END,
        sub_role=CASE WHEN discord_servers.guild_id=EXCLUDED.guild_id THEN discord_servers.sub_role END,
        guild_role=CASE WHEN discord_servers.guild_id=EXCLUDED.guild_id THEN discord_servers.guild_role END,
        faction_roles=CASE WHEN discord_servers.guild_id=EXCLUDED.guild_id THEN discord_servers.faction_roles ELSE '{}' END,
        guild_id=EXCLUDED.guild_id")
        .bind(&me.id).bind(guild).bind(name.unwrap_or("")).bind(linker).execute(&mut *tx).await?;
    tx.commit().await?;
    if home::guild(app).await.as_deref() == Some(guild)
        && asked != (PERMISSIONS | home::needed()).to_string()
    {
        return Ok(Some(install_url(app, &me.id).await?));
    }
    Ok(None)
}

#[derive(Deserialize)]
pub struct Settings {
    post_channel: Option<String>,
    sub_role: Option<String>,
    guild_role: Option<String>,
    #[serde(default)]
    faction_roles: HashMap<String, String>,
}
/// PUT /api/me/discord: where go-live posts go and which roles to keep in sync. Every ID must be
/// one of the server's own channels, or a role the bot can give that isn't a staff role.
async fn save(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Settings>,
) -> Res<Json<Value>> {
    let me = profiles::signed_in(&app, &jar).await?;
    let s = server(&app, &me.id).await?.ok_or_else(Fail::missing)?;
    let (channels, roles) = choices(&app, &me.id, &s).await?;
    let has = |list: &[Value], id: &str, givable: bool| {
        list.iter()
            .any(|x| x["id"] == id && (!givable || (x["givable"] == true && x["staff"] == false)))
    };
    if input
        .post_channel
        .as_deref()
        .is_some_and(|c| !has(&channels, c, false))
    {
        return Err(Fail::field(
            "post_channel",
            "Pick one of the server's text channels.",
        ));
    }
    if input
        .faction_roles
        .keys()
        .any(|f| !FACTIONS.contains(&f.as_str()))
    {
        return Err(Fail::field("faction_roles", "Unknown faction."));
    }
    let picked = [&input.sub_role, &input.guild_role]
        .into_iter()
        .flatten()
        .chain(input.faction_roles.values());
    for role in picked {
        if !has(&roles, role, true) {
            return Err(Fail::field(
                "roles",
                "Pick roles below the S.V.E.R role (Server Settings → Roles in Discord) that carry no staff permissions.",
            ));
        }
    }
    sqlx::query("UPDATE discord_servers SET post_channel=$2,sub_role=$3,guild_role=$4,faction_roles=$5,problem=NULL,synced_at=NULL WHERE channel_id=$1")
        .bind(&me.id).bind(&input.post_channel).bind(&input.sub_role).bind(&input.guild_role)
        .bind(json!(input.faction_roles)).execute(&app.db).await?;
    mine(State(app), jar).await
}

/// POST /api/me/discord/test: a sample go-live post, to check the channel and permissions.
async fn test(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let me = profiles::signed_in(&app, &jar).await?;
    profiles::rate(&app, format!("discord-test:{}", me.id), 5, 600).await?;
    let s = server(&app, &me.id).await?.ok_or_else(Fail::missing)?;
    standing(&app, &s).await?;
    let to = s
        .post_channel
        .ok_or_else(|| Fail::field("post_channel", "Pick a go-live channel first."))?;
    let content = format!(
        "This is a test. When you go live, a post like this appears here:\n**{}** is live on S.V.E.R\n{}/{}",
        me.username, app.config.origin, me.username
    );
    let result = send_post(&app, &to, &content)
        .await
        .ok_or_else(|| Fail::unavailable("Discord didn't answer. Try again in a minute."))?;
    if result.0 >= 300 {
        return Err(Fail::conflict(problem(&result).unwrap_or(
            "Discord refused the post. Check the bot can send messages in that channel.",
        )));
    }
    Ok(Json(json!({"posted": true})))
}

/// DELETE /api/me/discord: takes back the roles the bot gave, leaves the server and forgets it. A
/// link that no longer stands is only forgotten. The bot also stays (`left` is false) on the home
/// server and on one another channel linked.
async fn unlink(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let me = profiles::signed_in(&app, &jar).await?;
    let s = server(&app, &me.id).await?.ok_or_else(Fail::missing)?;
    let mut leave: bool = sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM discord_home WHERE guild_id=$1) AND NOT EXISTS(SELECT 1 FROM discord_servers WHERE guild_id=$1 AND channel_id<>$2)")
        .bind(&s.guild_id).bind(&me.id).fetch_one(&app.db).await?;
    if standing(&app, &s).await.is_ok() {
        let grants: Vec<(String, String)> =
            sqlx::query_as("SELECT discord_user,role_id FROM discord_grants WHERE channel_id=$1")
                .bind(&me.id)
                .fetch_all(&app.db)
                .await?;
        // ponytail: one request per grant, best effort; a big server's cleanup would want batching.
        for (user, role_id) in grants {
            role(&app, &s.guild_id, &user, &role_id, false).await;
        }
    } else {
        leave = false;
    }
    if leave {
        let path = format!("/users/@me/guilds/{}", s.guild_id);
        call(&app, Method::DELETE, &path, None).await;
    }
    sqlx::query("DELETE FROM discord_servers WHERE channel_id=$1")
        .bind(&me.id)
        .execute(&app.db)
        .await?;
    sqlx::query("DELETE FROM discord_grants WHERE channel_id=$1")
        .bind(&me.id)
        .execute(&app.db)
        .await?;
    Ok(Json(
        json!({"available": available(&app), "server": null, "left": leave}),
    ))
}

async fn send_post(app: &App, to: &str, content: &str) -> Option<(u16, Value)> {
    // No pings: a title can't mention @everyone or a role.
    call(
        app,
        Method::POST,
        &format!("/channels/{to}/messages"),
        Some(json!({"content": content, "allowed_mentions": {"parse": []}})),
    )
    .await
}

/// Every few seconds: due go-live posts (queued by `alerts::fan_out`), then servers due a sweep.
pub async fn tick(app: &App) -> Res<()> {
    if bot_token().is_none() {
        return Ok(());
    }
    deliver(app).await?;
    let due: Vec<String> = sqlx::query_scalar("SELECT channel_id FROM discord_servers WHERE problem IS NULL AND (synced_at IS NULL OR synced_at<now()-make_interval(mins=>$1)) ORDER BY synced_at NULLS FIRST LIMIT 5")
        .bind(SWEEP_MINUTES).fetch_all(&app.db).await?;
    for channel in due {
        sweep(app, &channel).await?;
    }
    moderation::tick(app).await?;
    personal::tick(app).await?;
    community::tick(app).await
}

type Due = (
    i64,
    String,
    i32,
    Option<String>,
    String,
    String,
    String,
    Option<String>,
);
async fn deliver(app: &App) -> Res<()> {
    // A delivered post whose stream ended is removed, so the go-live channel shows only who is live.
    let ended: Vec<(i64, String, String)> = sqlx::query_as("SELECT p.id,p.post_channel,p.message_id FROM discord_posts p JOIN broadcasts b ON b.id=p.broadcast_id WHERE p.message_id IS NOT NULL AND b.state='ENDED' LIMIT 20")
        .fetch_all(&app.db).await?;
    for (id, to, message) in ended {
        // Already deleted by hand, or the channel is gone: the post is cleared either way.
        if matches!(call(app, Method::DELETE, &format!("/channels/{to}/messages/{message}"), None).await, Some((s, _)) if s < 300 || s == 404 || s == 403)
        {
            sqlx::query("UPDATE discord_posts SET message_id=NULL WHERE id=$1")
                .bind(id)
                .execute(&app.db)
                .await?;
        }
    }
    // A go-live post older than two hours, or for a stream that already ended, is dropped.
    sqlx::query("UPDATE discord_posts p SET available_at='infinity',error='The stream ended before the post went out.' FROM broadcasts b WHERE b.id=p.broadcast_id AND p.delivered_at IS NULL AND p.available_at<>'infinity' AND (b.state='ENDED' OR p.created_at<now()-interval '2 hours')")
        .execute(&app.db).await?;
    let due: Vec<Due> = sqlx::query_as("SELECT p.id,p.channel_id,p.attempts,s.post_channel,u.username,u.display_name,coalesce(st.title,''),c.name
        FROM discord_posts p JOIN discord_servers s ON s.channel_id=p.channel_id JOIN channel_users u ON u.id=p.channel_id
        LEFT JOIN stream_settings st ON st.owner_id=p.channel_id LEFT JOIN stream_categories c ON c.id=st.category_id
        WHERE p.delivered_at IS NULL AND p.available_at<=now() ORDER BY p.id LIMIT 10")
        .fetch_all(&app.db).await?;
    for (id, channel, attempts, to, username, display, title, category) in due {
        // A recorded problem doesn't hold the post: it may be about a role. What would stop the post
        // itself is asked again below.
        let Some(to) = to else {
            give_up(app, id, "No go-live channel is set.").await?;
            continue;
        };
        let Some(s) = server(app, &channel).await? else {
            continue;
        };
        if let Err(e) = standing(app, &s).await {
            if e.status == StatusCode::CONFLICT {
                set_problem(app, &channel, Some(&e.message)).await?;
                give_up(app, id, &e.message).await?;
            } else {
                retry(app, id, attempts, &e.message).await?;
            }
            continue;
        }
        let mut content = format!("**{display}** is live on S.V.E.R");
        if !title.is_empty() {
            content.push_str(&format!(": {title}"));
        }
        if let Some(category) = category {
            content.push_str(&format!(" ({category})"));
        }
        content.push_str(&format!("\n{}/{username}", app.config.origin));
        match send_post(app, &to, &content).await {
            Some((status, body)) if status < 300 => {
                sqlx::query("UPDATE discord_posts SET delivered_at=now(),attempts=attempts+1,error=NULL,post_channel=$2,message_id=$3 WHERE id=$1")
                    .bind(id).bind(&to).bind(body["id"].as_str()).execute(&app.db).await?;
            }
            Some(result) if problem(&result).is_some() => {
                set_problem(app, &channel, problem(&result)).await?;
                give_up(app, id, problem(&result).unwrap_or_default()).await?;
            }
            other => {
                let error = match other {
                    Some((status, _)) => format!("Discord answered {status}."),
                    None => "Discord didn't answer.".into(),
                };
                retry(app, id, attempts, &error).await?;
            }
        }
    }
    Ok(())
}
async fn retry(app: &App, id: i64, attempts: i32, error: &str) -> Res<()> {
    sqlx::query("UPDATE discord_posts SET attempts=$2,error=$3,available_at=CASE WHEN $2>=6 THEN 'infinity' ELSE now()+make_interval(secs=>10*power(2,$2-1)) END WHERE id=$1")
        .bind(id).bind(attempts + 1).bind(error).execute(&app.db).await?;
    Ok(())
}
async fn give_up(app: &App, id: i64, error: &str) -> Res<()> {
    sqlx::query("UPDATE discord_posts SET available_at='infinity',error=$2 WHERE id=$1")
        .bind(id)
        .bind(error)
        .execute(&app.db)
        .await?;
    Ok(())
}

/// Brings one server's mapped roles in line with S.V.E.R for everyone with a linked Discord
/// account: gives what they've earned, takes back what the bot gave and they no longer have. A link
/// that no longer stands changes nothing, and a role that became a staff role is taken back.
async fn sweep(app: &App, channel: &str) -> Res<()> {
    sqlx::query("UPDATE discord_servers SET synced_at=now() WHERE channel_id=$1")
        .bind(channel)
        .execute(&app.db)
        .await?;
    let Some(s) = server(app, channel).await? else {
        return Ok(());
    };
    let staff = match standing(app, &s).await {
        Ok(staff) => staff,
        Err(e) if e.status == StatusCode::CONFLICT => {
            return set_problem(app, channel, Some(&e.message)).await;
        }
        // Discord can't say right now: the next sweep asks again.
        Err(_) => return Ok(()),
    };
    // Linked, eligible accounts and the roles each should have here.
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT i.subject,r.role FROM identities i JOIN channel_users c ON c.id=i.user_id AND c.eligible
        CROSS JOIN LATERAL (VALUES
            (CASE WHEN EXISTS(SELECT 1 FROM channel_subs x WHERE x.channel_id=$1 AND x.user_id=i.user_id AND x.paid_through>now()) THEN $2 END),
            ($3::jsonb->>(SELECT faction FROM faction_members WHERE user_id=i.user_id)),
            (CASE WHEN EXISTS(SELECT 1 FROM guild_members a JOIN guild_members b ON b.guild_id=a.guild_id WHERE a.user_id=$1 AND b.user_id=i.user_id) THEN $4 END)
        ) r(role) WHERE i.provider='discord' AND r.role IS NOT NULL")
        .bind(channel).bind(&s.sub_role).bind(&s.faction_roles).bind(&s.guild_role)
        .fetch_all(&app.db).await?;
    let wanted: HashSet<(String, String)> = rows
        .into_iter()
        .filter(|(_, role)| !staff.contains(role))
        .collect();
    let given: HashSet<(String, String)> =
        sqlx::query_as("SELECT discord_user,role_id FROM discord_grants WHERE channel_id=$1")
            .bind(channel)
            .fetch_all(&app.db)
            .await?
            .into_iter()
            .collect();
    // ponytail: one request per change, plus one per entitled person not in the server each sweep;
    // fine for small communities, list members (needs the members intent) past a few thousand.
    for (user, role) in wanted.difference(&given) {
        let path = format!("/guilds/{}/members/{user}/roles/{role}", s.guild_id);
        match call(app, Method::PUT, &path, None).await {
            Some((status, _)) if status < 300 => {
                sqlx::query("INSERT INTO discord_grants(channel_id,discord_user,role_id,guild_id) VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING")
                    .bind(channel).bind(user).bind(role).bind(&s.guild_id).execute(&app.db).await?;
            }
            // Not in this server (yet): nothing to do.
            Some((404, body)) if body["code"] == 10007 => {}
            Some(result) => {
                if let Some(why) = problem(&result) {
                    return set_problem(app, channel, Some(why)).await;
                }
                // Rate limited or a passing error: the next sweep picks it up.
                return Ok(());
            }
            None => return Ok(()),
        }
    }
    for (user, role) in given.difference(&wanted) {
        let path = format!("/guilds/{}/members/{user}/roles/{role}", s.guild_id);
        match call(app, Method::DELETE, &path, None).await {
            // Gone from the server or the role deleted: the grant is over either way.
            Some((status, body))
                if status < 300
                    || (status == 404 && matches!(body["code"].as_i64(), Some(10007 | 10011))) =>
            {
                sqlx::query("DELETE FROM discord_grants WHERE channel_id=$1 AND discord_user=$2 AND role_id=$3")
                    .bind(channel).bind(user).bind(role).execute(&app.db).await?;
            }
            Some(result) => {
                if let Some(why) = problem(&result) {
                    return set_problem(app, channel, Some(why)).await;
                }
                return Ok(());
            }
            None => return Ok(()),
        }
    }
    let picked = [&s.sub_role, &s.guild_role].into_iter().flatten();
    let factions = s.faction_roles.as_object().into_iter().flatten();
    if picked
        .map(String::as_str)
        .chain(factions.filter_map(|(_, role)| role.as_str()))
        .any(|role| staff.contains(role))
    {
        let why = "One of the roles you picked now carries staff permissions, which the bot never gives. Pick another one.";
        return set_problem(app, channel, Some(why)).await;
    }
    Ok(())
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/me/discord", get(mine).put(save).delete(unlink))
        .route("/api/me/discord/install", post(install))
        .route("/api/me/discord/callback", get(callback_route))
        .route("/api/me/discord/test", post(test))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explains_discord_errors() {
        assert!(
            problem(&(403, json!({"code": 50013})))
                .unwrap()
                .contains("drag the S.V.E.R role")
        );
        assert!(
            problem(&(404, json!({"code": 10004})))
                .unwrap()
                .contains("isn't in your Discord server")
        );
        assert_eq!(problem(&(429, json!({"retry_after": 1.5}))), None);
        assert_eq!(problem(&(500, Value::Null)), None);
    }
}
