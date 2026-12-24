//! Module 7 CrowdSync, phase 1 (docs/CROWDSYNC.md "Boards"): streamer-built boards of controls
//! beside the stream. A press by a verified viewer on a counted or trusted playback session spends
//! the channel's Engagement Valor and is recorded, with its goal progress and webhook delivery, in
//! one transaction; effects go out on the chat hub carrying stream time, so each player shows them
//! when its own video reaches that moment. Webhooks leave through the Postgres outbox.
use crate::{
    App, auth,
    chat::Event,
    moderation::{self, Role},
    profiles::{self, Fail, Res},
    security as sec, stripe, text,
};
use axum::{
    Json, Router,
    extract::{
        ConnectInfo, DefaultBodyLimit, Path, Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post, put},
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Utc};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};

/// Preset on-stream effects (the S.V.E.R library). A control can instead play one of the
/// channel's own custom Skills (`custom:<skill id>`, its uploaded image and/or sound).
pub const EFFECTS: &[&str] = &[
    "none",
    "confetti",
    "hearts",
    "fireworks",
    "stars",
    "rain",
    "shake",
    "spotlight",
];
const KINDS: &[&str] = &["button", "label", "text", "goal", "joystick", "rally"];
const AUDIENCES: &[&str] = &["everyone", "followers", "subscribers", "moderators"];
/// Button styles (docs/CROWDSYNC.md "Builder and Studio layout"): the site's four theme palettes
/// and icons from the site's icon set. The web panel draws them (`components/Board.tsx`).
pub const COLORS: &[&str] = &["steel", "ember", "violet", "gold"];
pub const ICONS: &[&str] = &[
    "heart", "music", "bell", "shield", "flag", "clock", "message", "check", "cross", "ban",
    "lock", "search",
];
const MAX_SCREENS: usize = 4;
const MAX_CONTROLS: usize = 24;
/// Text inputs (**Proposed** in the spec).
const MAX_TEXT: usize = 200;
/// Webhook attempts before giving up (backoff doubles from 10 seconds).
const MAX_ATTEMPTS: i32 = 8;
/// The longest one webhook delivery may take, address lookup included.
const DELIVERY_TIMEOUT: Duration = Duration::from_secs(5);
/// Saved boards per channel (**Proposed**).
const MAX_LIBRARY: i64 = 20;
/// What every change of the live board shares: a new version, with game-set state and groups
/// cleared. Goals restart in the same transaction and `went_live` runs after it commits.
const NEW_VERSION: &str = "version=version+1, published_at=now(), live_state='{}', groups='{}'";
/// The live board is the streamer's own (no game's board is set).
const OWN: &str = "set_by=NULL, set_by_app=false, set_by_name=NULL, set_session=NULL, set_seen_at=NULL, set_aside=NULL";
/// The game left: "Starting…" ends, and the labels, unavailable controls and viewer groups it set
/// go with it (nobody is left to change them back).
pub(crate) const GAME_GONE: &str =
    "game_session=NULL, game_seen_at=NULL, game_ready=false, live_state='{}', groups='{}'";

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub screens: Vec<Screen>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Screen {
    pub name: String,
    #[serde(default)]
    pub controls: Vec<Control>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub id: String,
    pub kind: String,
    pub label: String,
    /// Engagement Valor per press; 0 is free.
    #[serde(default)]
    pub cost: i32,
    /// Per viewer.
    #[serde(default)]
    pub cooldown_seconds: i32,
    /// Presses by everyone during one stream.
    #[serde(default)]
    pub per_stream_limit: Option<i32>,
    #[serde(default = "everyone")]
    pub audience: String,
    #[serde(default = "no_effect")]
    pub effect: String,
    /// Goals only: progress needed (each press adds its cost, or 1 when free).
    #[serde(default)]
    pub target: Option<i32>,
    /// Grid columns (of 4).
    #[serde(default = "one")]
    pub width: u8,
    /// "Game confirms": a press holds the viewer's Valor until the game captures or releases it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub confirm: bool,
    /// Buttons and text inputs: one of `COLORS`. Other kinds ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Buttons and text inputs: one of `ICONS`, drawn before the label. Other kinds ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}
fn everyone() -> String {
    "everyone".into()
}
/// `custom:<id>`: one of the channel's custom Skills as the effect (ownership is checked on save).
fn is_custom(effect: &str) -> bool {
    effect
        .strip_prefix("custom:")
        .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
}
/// Every `custom:` effect on the board is one of the owner's own custom Skills with media.
async fn own_effects(app: &App, owner: &str, board: &Board) -> Res<()> {
    for screen in &board.screens {
        for c in &screen.controls {
            if is_custom(&c.effect) && media(app, owner, &c.effect).await?.0 == "none" {
                return Err(bad(
                    c,
                    "choose one of your own Skills that has an image or sound.",
                ));
            }
        }
    }
    Ok(())
}
/// What an effect plays: (effect, image URL, sound URL). A `custom:` effect becomes "custom" with
/// its Skill's files, or "none" once the Skill is deleted.
pub(crate) async fn media(app: &App, owner: &str, effect: &str) -> Res<(String, Value, Value)> {
    let Some(id) = effect.strip_prefix("custom:") else {
        return Ok((effect.to_string(), Value::Null, Value::Null));
    };
    Ok(match crate::skills::custom_media(app, owner, id).await? {
        Some((image, audio)) => ("custom".into(), json!(image), json!(audio)),
        None => ("none".into(), Value::Null, Value::Null),
    })
}
fn no_effect() -> String {
    "none".into()
}
fn one() -> u8 {
    1
}
impl Board {
    fn controls(&self) -> impl Iterator<Item = &Control> {
        self.screens.iter().flat_map(|s| s.controls.iter())
    }
    fn control(&self, id: &str) -> Option<&Control> {
        self.controls().find(|c| c.id == id)
    }
    fn screen_of(&self, id: &str) -> Option<usize> {
        self.screens
            .iter()
            .position(|s| s.controls.iter().any(|c| c.id == id))
    }
    fn empty() -> Self {
        Board {
            screens: vec![Screen {
                name: "Main".into(),
                controls: vec![],
            }],
        }
    }
}

fn bad(control: &Control, message: &str) -> Fail {
    Fail::bad(format!("{}: {message}", control.label.trim()))
}
/// Every rule the builder shows, checked again here.
pub fn validate(board: &Board) -> Res<()> {
    if !(1..=MAX_SCREENS).contains(&board.screens.len()) {
        return Err(Fail::bad("A board has 1 to 4 screens."));
    }
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for screen in &board.screens {
        let name = screen.name.trim();
        if !(1..=30).contains(&name.chars().count()) {
            return Err(Fail::bad("Screen names are 1–30 characters."));
        }
        text::filter(name, "name")?;
        // Groups route to a screen by name, so each name is unique.
        if !names.insert(name.to_lowercase()) {
            return Err(Fail::bad("Each screen needs its own name."));
        }
        if screen.controls.len() > MAX_CONTROLS {
            return Err(Fail::bad("A screen has up to 24 controls."));
        }
        for c in &screen.controls {
            if !(1..=24).contains(&c.id.len())
                || !c
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || !ids.insert(c.id.as_str())
            {
                return Err(Fail::bad("Each control needs its own short ID."));
            }
            let label = c.label.trim();
            if !(1..=40).contains(&label.chars().count()) {
                return Err(Fail::bad("Control labels are 1–40 characters."));
            }
            text::filter(label, "label")?;
            if !KINDS.contains(&c.kind.as_str()) {
                return Err(bad(c, "unknown control type."));
            }
            if !AUDIENCES.contains(&c.audience.as_str()) {
                return Err(bad(c, "choose who can use it."));
            }
            if !EFFECTS.contains(&c.effect.as_str()) && !is_custom(&c.effect) {
                return Err(bad(c, "choose an effect from the library."));
            }
            if !(0..=100_000).contains(&c.cost) {
                return Err(bad(c, "cost is 0 to 100,000 Engagement Valor."));
            }
            if !(0..=3600).contains(&c.cooldown_seconds) {
                return Err(bad(c, "cooldown is up to an hour."));
            }
            if c.per_stream_limit.is_some_and(|l| !(1..=1000).contains(&l)) {
                return Err(bad(c, "the per-stream limit is 1 to 1,000."));
            }
            if !(1..=4).contains(&c.width) {
                return Err(bad(c, "width is 1 to 4 columns."));
            }
            if c.color.as_deref().is_some_and(|v| !COLORS.contains(&v)) {
                return Err(bad(c, "choose a colour from the list."));
            }
            if c.icon.as_deref().is_some_and(|v| !ICONS.contains(&v)) {
                return Err(bad(c, "choose an icon from the list."));
            }
            if c.confirm && c.effect != "none" {
                return Err(bad(c, "the game plays the effect, so choose no effect."));
            }
            let simple = c.cost == 0
                && c.cooldown_seconds == 0
                && c.per_stream_limit.is_none()
                && c.effect == "none";
            match c.kind.as_str() {
                "label" if !simple => return Err(bad(c, "labels can't be pressed.")),
                "rally" if !simple => {
                    return Err(bad(c, "rallies are free and have no effect or limits."));
                }
                "joystick" if !simple => {
                    return Err(bad(c, "joysticks are free and have no effect or limits."));
                }
                "goal" if !c.target.is_some_and(|t| (1..=1_000_000).contains(&t)) => {
                    return Err(bad(c, "set a goal of 1 to 1,000,000."));
                }
                kind if kind != "goal" && c.target.is_some() => {
                    return Err(bad(c, "only goals have a target."));
                }
                "button" | "text" => {}
                _ if c.confirm => {
                    return Err(bad(c, "only buttons and text inputs wait for a game."));
                }
                _ => {}
            }
        }
    }
    Ok(())
}
fn pressable(c: &Control) -> bool {
    c.kind != "label"
}

/// The ready-made board Studio switches on in one click, also shown at /crowdsync. Two buttons are
/// free, so a viewer can play before earning anything.
pub fn starter() -> Board {
    templates().swap_remove(0).1
}
/// Starting points in the builder; the starter board is first.
pub fn templates() -> Vec<(&'static str, Board)> {
    let c = |id: &str, kind: &str, label: &str, cost: i32, effect: &str| Control {
        id: id.into(),
        kind: kind.into(),
        label: label.into(),
        cost,
        cooldown_seconds: if kind == "joystick" || kind == "label" {
            0
        } else {
            30
        },
        per_stream_limit: None,
        audience: "everyone".into(),
        effect: effect.into(),
        target: None,
        width: if kind == "label" { 4 } else { 1 },
        confirm: false,
        color: None,
        icon: None,
    };
    let screen = |name: &str, controls: Vec<Control>| Board {
        screens: vec![Screen {
            name: name.into(),
            controls,
        }],
    };
    let mut goal = c("goal", "goal", "Fill the hype bar", 10, "fireworks");
    goal.target = Some(1000);
    goal.width = 4;
    let mut fill = c(
        "fill",
        "goal",
        "Fill the bar for fireworks",
        10,
        "fireworks",
    );
    fill.target = Some(500);
    fill.width = 4;
    let mut say = c("say", "text", "Say something on stream", 50, "spotlight");
    say.width = 4;
    let icon = |mut control: Control, icon: &str| {
        control.icon = Some(icon.into());
        control
    };
    let mut stick = c("move", "joystick", "Move", 0, "none");
    stick.width = 2;
    vec![
        (
            "Starter board",
            screen(
                "Board",
                vec![
                    icon(c("hearts", "button", "Hearts", 0, "hearts"), "heart"),
                    c("stars", "button", "Stars", 0, "stars"),
                    c("confetti", "button", "Confetti", 25, "confetti"),
                    c("shake", "button", "Shake", 50, "shake"),
                    icon(say, "message"),
                    fill,
                ],
            ),
        ),
        (
            "Hype buttons",
            screen(
                "Hype",
                vec![
                    c("confetti", "button", "Confetti", 50, "confetti"),
                    c("hearts", "button", "Hearts", 25, "hearts"),
                    c("fireworks", "button", "Fireworks", 100, "fireworks"),
                    c("stars", "button", "Stars", 0, "stars"),
                ],
            ),
        ),
        (
            "Community goal",
            screen(
                "Goal",
                vec![
                    c(
                        "about",
                        "label",
                        "Fill the bar together for fireworks!",
                        0,
                        "none",
                    ),
                    goal,
                    c("cheer", "button", "Cheer", 0, "hearts"),
                ],
            ),
        ),
        (
            "Shout-outs",
            screen(
                "Shout-outs",
                vec![
                    c("about", "label", "Your message shows on stream.", 0, "none"),
                    c("say", "text", "Say something", 100, "spotlight"),
                ],
            ),
        ),
        (
            "Arcade",
            screen(
                "Arcade",
                vec![
                    stick,
                    c("a", "button", "A", 0, "none"),
                    c("b", "button", "B", 0, "none"),
                ],
            ),
        ),
    ]
}

/// Whether the channel has a published board (the watch page then opens with its panel and phone tab).
pub async fn published(db: &mut sqlx::PgConnection, channel: &str) -> Res<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM boards WHERE channel_id=$1 AND published IS NOT NULL)",
    )
    .bind(channel)
    .fetch_one(db)
    .await?)
}

#[derive(sqlx::FromRow)]
struct Row {
    draft: sqlx::types::Json<Board>,
    published: Option<sqlx::types::Json<Board>>,
    version: i32,
    published_at: Option<DateTime<Utc>>,
    disabled: bool,
    moderators_run: bool,
    /// The OBS overlay checked in within the last 30 seconds.
    overlay: bool,
    overlay_set: bool,
    webhook_url: Option<String>,
    /// What a connected game set: per-control label overrides and availability.
    live_state: Value,
    /// A game is connected but hasn't said "ready" yet.
    starting: bool,
    /// Most presses and joystick moves per second forwarded to the game.
    input_cap: Option<i16>,
    /// Viewer groups a game set (see `group_screen`).
    groups: Value,
    /// The connection whose game set the live board, if one did.
    set_by_name: Option<String>,
}
fn row_sql() -> String {
    format!("SELECT draft,published,version,published_at,disabled,moderators_run,
    coalesce(overlay_seen_at>now()-interval '30 seconds',false) AS overlay, overlay_token_hash IS NOT NULL AS overlay_set, webhook_url, live_state,
    {STARTING} AS starting, input_cap, groups, set_by_name FROM boards")
}
/// A game session checked in within the last minute and hasn't said "ready".
const STARTING: &str =
    "coalesce(game_seen_at>now()-interval '60 seconds' AND NOT game_ready,false)";
async fn row(app: &App, channel: &str) -> Res<Option<Row>> {
    // row_sql() is fixed SQL; the channel is bound.
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{} WHERE channel_id=$1",
        row_sql()
    )))
    .bind(channel)
    .fetch_optional(&app.db)
    .await?)
}
async fn channel(app: &App, name: &str) -> Res<String> {
    let mut conn = app.db.acquire().await?;
    Ok(profiles::eligible_by_name(&mut conn, name)
        .await?
        .ok_or_else(Fail::channel_missing)?
        .id)
}
/// The channel's live broadcast: (id, milliseconds since it started).
pub(crate) async fn live(app: &App, channel: &str) -> Res<Option<(String, i64)>> {
    Ok(sqlx::query_as("SELECT id,(extract(epoch FROM now()-started_at)*1000)::bigint FROM broadcasts WHERE owner_id=$1 AND state IN ('LIVE','RECONNECTING') AND started_at IS NOT NULL")
        .bind(channel)
        .fetch_optional(&app.db)
        .await?)
}
fn checklist(row: &Row) -> Vec<Value> {
    let draft = &row.draft.0;
    let usable = draft.controls().any(pressable);
    let changed = row.published.as_ref().is_none_or(|p| p.0 != *draft);
    vec![
        json!({"label": "At least one control viewers can use", "ok": usable, "required": true}),
        json!({"label": "Changes since the last publish", "ok": changed, "required": true}),
        json!({"label": "OBS overlay connected (otherwise effects show over the player)", "ok": row.overlay, "required": false}),
    ]
}

// ---- Creator Studio ----

/// GET /api/me/board
async fn mine(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    studio(&app, &user).await.map(Json)
}
async fn studio(app: &App, user: &auth::User) -> Res<Value> {
    let row = match row(app, &user.id).await? {
        Some(row) => row,
        None => Row {
            draft: sqlx::types::Json(Board::empty()),
            published: None,
            version: 0,
            published_at: None,
            disabled: false,
            moderators_run: false,
            overlay: false,
            overlay_set: false,
            webhook_url: None,
            live_state: json!({}),
            starting: false,
            input_cap: None,
            groups: json!({}),
            set_by_name: None,
        },
    };
    let templates: Vec<Value> = templates()
        .into_iter()
        .map(|(name, board)| json!({"name": name, "board": board}))
        .collect();
    Ok(json!({
        "username": user.username,
        "draft": row.draft.0, "published": row.published.as_ref().map(|p| &p.0),
        // A restored board can be "nothing published", which has no live-since time.
        "version": row.version, "published_at": row.published.as_ref().and(row.published_at),
        "disabled": row.disabled, "moderators_run": row.moderators_run,
        "overlay": {"set": row.overlay_set, "connected": row.overlay},
        "webhook_url": row.webhook_url, "input_cap": row.input_cap,
        "typical_balance": typical_balance(app, &user.id).await?,
        "set_by": row.set_by_name,
        "library": library(app, &user.id).await?, "library_max": MAX_LIBRARY,
        "checklist": checklist(&row),
        "templates": templates, "effects": EFFECTS, "custom_effects": crate::skills::board_options(app, &user.id).await?, "kinds": KINDS, "colors": COLORS, "icons": ICONS, "audiences": AUDIENCES,
    }))
}

#[derive(Deserialize)]
pub struct Draft {
    board: Board,
}
/// PUT /api/me/board/draft: editing never touches the live board.
async fn save(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Draft>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::ensure_unrestricted(&mut *app.db.acquire().await?, &user.id).await?;
    validate(&input.board)?;
    own_effects(&app, &user.id, &input.board).await?;
    set_draft(&app, &user.id, &input.board).await?;
    studio(&app, &user).await.map(Json)
}
async fn set_draft(app: &App, channel: &str, board: &Board) -> Res<()> {
    sqlx::query("INSERT INTO boards(channel_id,draft) VALUES($1,$2) ON CONFLICT(channel_id) DO UPDATE SET draft=EXCLUDED.draft, updated_at=now()")
        .bind(channel)
        .bind(sqlx::types::Json(board))
        .execute(&app.db)
        .await?;
    Ok(())
}

// ---- Library, import and export (docs/CROWDSYNC.md "Board library, import/export") ----

async fn library(app: &App, channel: &str) -> Res<Value> {
    Ok(sqlx::query_scalar("SELECT coalesce(jsonb_agg(jsonb_build_object('id',id,'name',name,'updated_at',updated_at,'from_game',source IS NOT NULL AND source NOT LIKE 'catalog:%','from_catalog',coalesce(source LIKE 'catalog:%',false)) ORDER BY lower(name), id),'[]') FROM board_library WHERE channel_id=$1")
        .bind(channel)
        .fetch_one(&app.db)
        .await?)
}
/// A board sent as JSON (a file, or a game's `define`).
fn parse(board: Value) -> Res<Board> {
    serde_json::from_value(board).map_err(|_| Fail::bad("That isn't a S.V.E.R board."))
}
fn board_name(name: &str) -> Res<&str> {
    let name = name.trim();
    if !(1..=40).contains(&name.chars().count()) {
        return Err(Fail::field("name", "Names are 1–40 characters."));
    }
    text::filter(name, "name")?;
    Ok(name)
}
/// Effects that aren't this channel's to use (another channel's custom Skill, or a deleted one)
/// become "none". Returns the labels of the controls that changed.
async fn own_or_none(app: &App, owner: &str, board: &mut Board) -> Res<Vec<String>> {
    let mut changed = Vec::new();
    for c in board.screens.iter_mut().flat_map(|s| s.controls.iter_mut()) {
        if c.effect.starts_with("custom:")
            && (!is_custom(&c.effect) || media(app, owner, &c.effect).await?.0 == "none")
        {
            c.effect = no_effect();
            changed.push(c.label.trim().to_string());
        }
    }
    Ok(changed)
}
/// Saves a board to the library: over the entry a game already has (`source`) or the streamer's
/// entry of the same name, otherwise as a new one while there's room. False when it's full.
async fn keep(
    db: &mut sqlx::PgConnection,
    channel: &str,
    name: &str,
    board: &Board,
    source: Option<&str>,
) -> Res<bool> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('board-library:'||$1, 7))")
        .bind(channel)
        .execute(&mut *db)
        .await?;
    let existing: Option<String> = sqlx::query_scalar("SELECT id FROM board_library WHERE channel_id=$1 AND CASE WHEN $3::text IS NULL THEN source IS NULL AND lower(name)=lower($2) ELSE source=$3 END")
        .bind(channel)
        .bind(name)
        .bind(source)
        .fetch_optional(&mut *db)
        .await?;
    if let Some(id) = existing {
        sqlx::query("UPDATE board_library SET name=$2, board=$3, updated_at=now() WHERE id=$1")
            .bind(id)
            .bind(name)
            .bind(sqlx::types::Json(board))
            .execute(&mut *db)
            .await?;
        return Ok(true);
    }
    let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM board_library WHERE channel_id=$1")
        .bind(channel)
        .fetch_one(&mut *db)
        .await?;
    if saved >= MAX_LIBRARY {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO board_library(id,channel_id,name,board,source) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(profiles::new_id())
    .bind(channel)
    .bind(name)
    .bind(sqlx::types::Json(board))
    .bind(source)
    .execute(&mut *db)
    .await?;
    Ok(true)
}
#[derive(Deserialize)]
pub struct Named {
    name: String,
    board: Value,
}
/// POST /api/me/board/library: saves the board being edited under a name (the same name again
/// replaces that entry). Nothing in the library is live.
async fn library_save(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Named>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::ensure_unrestricted(&mut *app.db.acquire().await?, &user.id).await?;
    let name = board_name(&input.name)?;
    let board = parse(input.board)?;
    validate(&board)?;
    own_effects(&app, &user.id, &board).await?;
    let mut tx = app.db.begin().await?;
    if !keep(&mut tx, &user.id, name, &board, None).await? {
        return Err(Fail::conflict(
            "Your library holds up to 20 boards. Delete one first.",
        ));
    }
    tx.commit().await?;
    studio(&app, &user).await.map(Json)
}
/// A board from the library or a file becomes the draft, checked like any save. The reply's
/// "changed" lists controls whose effect was replaced with "none".
async fn into_draft(app: &App, user: &auth::User, mut board: Board) -> Res<Json<Value>> {
    let changed = own_or_none(app, &user.id, &mut board).await?;
    validate(&board)?;
    set_draft(app, &user.id, &board).await?;
    let mut body = studio(app, user).await?;
    body["changed"] = json!(changed);
    Ok(Json(body))
}
/// POST /api/me/board/library/{id}/load: a saved board replaces the draft.
async fn library_load(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::ensure_unrestricted(&mut *app.db.acquire().await?, &user.id).await?;
    let board: Value =
        sqlx::query_scalar("SELECT board FROM board_library WHERE id=$1 AND channel_id=$2")
            .bind(&id)
            .bind(&user.id)
            .fetch_optional(&app.db)
            .await?
            .ok_or_else(Fail::missing)?;
    into_draft(&app, &user, parse(board)?).await
}
/// DELETE /api/me/board/library/{id}
async fn library_delete(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let deleted = sqlx::query("DELETE FROM board_library WHERE id=$1 AND channel_id=$2")
        .bind(&id)
        .bind(&user.id)
        .execute(&app.db)
        .await?
        .rows_affected();
    if deleted == 0 {
        return Err(Fail::missing());
    }
    studio(&app, &user).await.map(Json)
}
#[derive(Deserialize)]
pub struct BoardFile {
    sver_board: Value,
    board: Value,
}
/// POST /api/me/board/import: a `.sverboard.json` file (`{"sver_board": 1, "name", "board"}`)
/// becomes the draft. Another channel's custom Skills are replaced with no effect.
async fn import(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<BoardFile>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::ensure_unrestricted(&mut *app.db.acquire().await?, &user.id).await?;
    if input.sver_board != 1 {
        return Err(Fail::bad(
            "This board file is in a format S.V.E.R doesn't read yet.",
        ));
    }
    into_draft(&app, &user, parse(input.board)?).await
}

// ---- Catalog (docs/CROWDSYNC.md "Catalog"; catalog.rs) ----

/// The channel's draft (or one of its library boards), to publish in the catalog.
pub(crate) async fn saved(app: &App, channel: &str, library: Option<&str>) -> Res<Value> {
    let Some(id) = library else {
        let draft = row(app, channel).await?.map(|r| r.draft.0);
        return Ok(json!(draft.unwrap_or_else(Board::empty)));
    };
    sqlx::query_scalar("SELECT board FROM board_library WHERE id=$1 AND channel_id=$2")
        .bind(id)
        .bind(channel)
        .fetch_optional(&app.db)
        .await?
        .ok_or_else(Fail::missing)
}
/// A board checked for the catalog: the builder's rules, at least one control, and no custom
/// Skills (they belong to one channel, so they become "none").
pub(crate) fn shareable(board: Value) -> Res<Value> {
    let mut board = parse(board)?;
    for c in board.screens.iter_mut().flat_map(|s| s.controls.iter_mut()) {
        if c.effect.starts_with("custom:") {
            c.effect = no_effect();
        }
    }
    validate(&board)?;
    if board.screens.iter().all(|s| s.controls.is_empty()) {
        return Err(Fail::field(
            "board",
            "Add at least one control to the board.",
        ));
    }
    Ok(json!(board))
}
/// "Add to my boards": a catalog board goes into the channel's library, checked like an import.
/// Each listing (`source`) keeps one entry per channel. Returns the controls whose effect changed.
pub(crate) async fn add(
    app: &App,
    channel: &str,
    name: &str,
    source: &str,
    board: Value,
) -> Res<Vec<String>> {
    let mut board = parse(board)?;
    let changed = own_or_none(app, channel, &mut board).await?;
    validate(&board)?;
    let mut tx = app.db.begin().await?;
    if !keep(&mut tx, channel, board_name(name)?, &board, Some(source)).await? {
        return Err(Fail::conflict(
            "Your library holds up to 20 boards. Delete one in Studio → Board first.",
        ));
    }
    tx.commit().await?;
    Ok(changed)
}

/// POST /api/me/board/publish: the draft goes live as a new version; goals start over.
async fn publish(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::ensure_unrestricted(&mut *app.db.acquire().await?, &user.id).await?;
    let row = row(&app, &user.id)
        .await?
        .ok_or_else(|| Fail::bad("Build a board first."))?;
    validate(&row.draft.0)?;
    own_effects(&app, &user.id, &row.draft.0).await?;
    if let Some(missing) = checklist(&row)
        .iter()
        .find(|c| c["required"] == true && c["ok"] == false)
    {
        return Err(Fail::bad(format!(
            "Before publishing: {}.",
            missing["label"].as_str().unwrap_or_default()
        )));
    }
    let mut tx = app.db.begin().await?;
    // The streamer's own publish replaces a game's board for good; nothing is restored later.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE boards SET published=draft, {NEW_VERSION}, {OWN} WHERE channel_id=$1"
    )))
    .bind(&user.id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM board_goals WHERE channel_id=$1")
        .bind(&user.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    went_live(&app, &user.id).await;
    studio(&app, &user).await.map(Json)
}
/// DELETE /api/me/board/publish: the streamer's board comes off the channel; the draft stays.
async fn unpublish(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    // A game's board isn't the streamer's to take down here: "Take it back" ends it.
    let down = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE boards SET published=NULL, {NEW_VERSION} WHERE channel_id=$1 AND published IS NOT NULL AND set_session IS NULL"
    )))
    .bind(&user.id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if down == 0 {
        return Err(Fail::conflict("None of your boards is on your channel."));
    }
    sqlx::query("DELETE FROM board_goals WHERE channel_id=$1")
        .bind(&user.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    went_live(&app, &user.id).await;
    studio(&app, &user).await.map(Json)
}
/// After a new version commits: open boards reload, and held presses on controls that are no
/// longer on the board are released (refunded) now rather than after their 60 seconds.
async fn went_live(app: &App, channel: &str) {
    changed(app, channel);
    let released = async {
        let held: Vec<(String, String)> = sqlx::query_as("SELECT id, control_id FROM board_presses WHERE channel_id=$1 AND held_until IS NOT NULL AND outcome IS NULL")
            .bind(channel)
            .fetch_all(&app.db)
            .await?;
        if held.is_empty() {
            return Ok(());
        }
        let board: Option<sqlx::types::Json<Board>> =
            sqlx::query_scalar("SELECT published FROM boards WHERE channel_id=$1")
                .bind(channel)
                .fetch_optional(&app.db)
                .await?
                .flatten();
        for (id, control) in held {
            if board.as_ref().is_none_or(|b| b.0.control(&control).is_none()) {
                settle(app, channel, &id, false).await?;
            }
        }
        Ok::<_, Fail>(())
    }
    .await;
    if released.is_err() {
        // `tick` releases them when their hold runs out.
        eprintln!("board_event=release_removed outcome=retry");
    }
}

// ---- Game-defined boards (docs/CROWDSYNC.md "Game-defined boards") ----

/// The gateway connection defining a board: its ID (a Studio token's, or an app's client ID), the
/// name the streamer knows it by, and this socket's session.
pub(crate) struct Setter<'a> {
    pub id: &'a str,
    pub app: bool,
    pub name: &'a str,
    pub session: &'a str,
}
/// A game's board becomes the live board while the game is connected. The caller has checked the
/// streamer's "May set my board" for this connection. The board is checked like a draft, may not
/// use the channel's custom Skills, and costs no more than a typical viewer here has. The first
/// one saves the streamer's published board aside (`restore` brings it back); the draft is never
/// touched. Returns the new version.
pub(crate) async fn define(
    app: &App,
    channel: &str,
    by: &Setter<'_>,
    name: &str,
    board: Value,
) -> Res<i32> {
    profiles::ensure_unrestricted(&mut *app.db.acquire().await?, channel).await?;
    let name = board_name(name)?;
    let board = parse(board)?;
    validate(&board)?;
    if !board.controls().any(pressable) {
        return Err(Fail::bad(
            "A board needs at least one control viewers can use.",
        ));
    }
    let typical = typical_balance(app, channel).await?;
    for c in board.controls() {
        if c.effect.starts_with("custom:") {
            return Err(bad(c, "a game can't use the channel's own Skills."));
        }
        if let Some(most) = typical.filter(|most| i64::from(c.cost) > *most) {
            return Err(Fail::bad(format!(
                "{}: cost is at most {most} Engagement Valor on this channel (what a typical viewer here has).",
                c.label.trim()
            )));
        }
    }
    // Last of the checks, so a refused board can be fixed and sent again at once.
    let key = format!("board-define:{channel}:{}", by.id);
    if let Err(limited) = sec::reserve(app, vec![key], 1, 10).await {
        return Err(match Fail::from(limited) {
            fail if fail.status == StatusCode::TOO_MANY_REQUESTS => Fail {
                message: "A game can set the board once every 10 seconds.".into(),
                ..fail
            },
            fail => fail,
        });
    }
    let mut tx = app.db.begin().await?;
    sqlx::query(
        "INSERT INTO boards(channel_id,draft) VALUES($1,$2) ON CONFLICT(channel_id) DO NOTHING",
    )
    .bind(channel)
    .bind(sqlx::types::Json(Board::empty()))
    .execute(&mut *tx)
    .await?;
    let before: Option<String> =
        sqlx::query_scalar("SELECT set_session FROM boards WHERE channel_id=$1 FOR UPDATE")
            .bind(channel)
            .fetch_one(&mut *tx)
            .await?;
    // SET reads the old row: the streamer's board is saved aside only when no game's is live.
    let version: i32 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "UPDATE boards SET set_aside=CASE WHEN set_session IS NULL THEN published ELSE set_aside END, published=$2, {NEW_VERSION},
            set_by=$3, set_by_app=$4, set_by_name=$5, set_session=$6, set_seen_at=now() WHERE channel_id=$1 RETURNING version"
    )))
    .bind(channel)
    .bind(sqlx::types::Json(&board))
    .bind(by.id)
    .bind(by.app)
    .bind(by.name)
    .bind(by.session)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM board_goals WHERE channel_id=$1")
        .bind(channel)
        .execute(&mut *tx)
        .await?;
    // Also in the library, so the streamer can load, edit and publish it as their own. A full
    // library doesn't stop the game.
    keep(&mut tx, channel, name, &board, Some(by.id)).await?;
    if before.as_deref() != Some(by.session) {
        moderation::log(
            &mut tx,
            channel,
            channel,
            Role::Owner,
            "board_define",
            None,
            None,
            json!({"connection": by.name, "board": name}),
            "A connected game set the board",
        )
        .await?;
    }
    tx.commit().await?;
    went_live(app, channel).await;
    Ok(version)
}
/// The streamer's own board comes back as a new version (nothing published, if they had none):
/// when the game's session ends (`session`), stops checking in, or the streamer takes it back.
pub(crate) async fn restore(
    app: &App,
    channel: &str,
    session: Option<&str>,
    reason: &str,
) -> Res<bool> {
    let mut tx = app.db.begin().await?;
    let restored = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE boards SET published=set_aside, {NEW_VERSION}, {OWN} WHERE channel_id=$1 AND set_session IS NOT NULL AND ($2::text IS NULL OR set_session=$2)"
    )))
    .bind(channel)
    .bind(session)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if restored == 0 {
        return Ok(false);
    }
    sqlx::query("DELETE FROM board_goals WHERE channel_id=$1")
        .bind(channel)
        .execute(&mut *tx)
        .await?;
    moderation::log(
        &mut tx,
        channel,
        channel,
        Role::Owner,
        "board_restore",
        None,
        None,
        json!({}),
        reason,
    )
    .await?;
    tx.commit().await?;
    went_live(app, channel).await;
    Ok(true)
}
/// A connection lost "May set my board": if its game's board is live, the streamer's comes back.
pub(crate) async fn lost_permission(app: &App, channel: &str, by: &str) -> Res<()> {
    let session: Option<String> =
        sqlx::query_scalar("SELECT set_session FROM boards WHERE channel_id=$1 AND set_by=$2")
            .bind(channel)
            .bind(by)
            .fetch_optional(&app.db)
            .await?
            .flatten();
    if let Some(session) = session {
        restore(
            app,
            channel,
            Some(&session),
            "The game may no longer set the board",
        )
        .await?;
    }
    Ok(())
}
/// POST /api/me/board/take-back: the streamer's board comes back now and the game's connection
/// loses "May set my board".
async fn take_back(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let by: Option<(Option<String>, bool)> =
        sqlx::query_as("SELECT set_by, set_by_app FROM boards WHERE channel_id=$1")
            .bind(&user.id)
            .fetch_optional(&app.db)
            .await?;
    if let Some((Some(by), is_app)) = by {
        // First, so the game can't set it again in between.
        crate::gateway::forbid_define(&app, &user.id, &by, is_app).await?;
    }
    restore(&app, &user.id, None, "The streamer took the board back").await?;
    studio(&app, &user).await.map(Json)
}
/// Open boards and overlays reload.
pub(crate) fn changed(app: &App, channel: &str) {
    app.chat.publish(channel, None, 0, json!({"type": "board"}));
    let (app, channel) = (app.clone(), channel.to_string());
    tokio::spawn(async move {
        let _ =
            crate::events::emit_after(&app, &channel, "board", json!({"type": "changed"})).await;
    });
}

#[derive(Deserialize)]
pub struct Test {
    control: String,
}
/// POST /api/me/board/test: plays a draft control's effect in the Studio preview and the
/// streamer's OBS overlay only. Nothing is charged or recorded, and viewers see nothing.
async fn test(State(app): State<App>, jar: CookieJar, Json(input): Json<Test>) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    sec::reserve(&app, vec![format!("board-test:{}", user.id)], 30, 60).await?;
    let row = row(&app, &user.id).await?.ok_or_else(Fail::missing)?;
    let control = row
        .draft
        .0
        .control(&input.control)
        .ok_or_else(Fail::missing)?;
    let (played, image, audio) = media(&app, &user.id, &control.effect).await?;
    let effect = json!({"type": "board_effect", "test": true, "control": control.id, "label": control.label,
        "effect": played, "image": image, "audio": audio, "user": {"username": user.username}, "stream_ms": null,
        "at": Utc::now().timestamp_millis(), "overlay": row.overlay});
    app.chat
        .publish(&format!("overlay:{}", user.id), None, 0, effect.clone());
    Ok(Json(json!({"effect": effect})))
}

#[derive(Deserialize)]
pub struct Settings {
    moderators_run: bool,
    webhook_url: Option<String>,
    #[serde(default)]
    input_cap: Option<i16>,
}
/// PUT /api/me/board/settings: a new or changed webhook gets a new signing secret, shown once.
async fn settings(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Settings>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::ensure_unrestricted(&mut *app.db.acquire().await?, &user.id).await?;
    let url = input
        .webhook_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty());
    if let Some(url) = url {
        webhook_target(&app, url).map_err(|m| Fail::field("webhook_url", m))?;
    }
    check_cap(input.input_cap).map_err(|m| Fail::field("input_cap", m))?;
    let current: Option<Option<String>> =
        sqlx::query_scalar("SELECT webhook_url FROM boards WHERE channel_id=$1")
            .bind(&user.id)
            .fetch_optional(&app.db)
            .await?;
    let fresh = url.is_some() && current.flatten().as_deref() != url;
    let secret = fresh.then(|| format!("whsec_{}", sec::token()));
    let sealed = secret
        .as_deref()
        .map(|s| sec::seal(&app, "board-webhook", s))
        .transpose()?;
    sqlx::query("INSERT INTO boards(channel_id,draft,moderators_run,webhook_url,webhook_secret,input_cap) VALUES($1,$2,$3,$4,$5,$6)
        ON CONFLICT(channel_id) DO UPDATE SET moderators_run=EXCLUDED.moderators_run, webhook_url=EXCLUDED.webhook_url, input_cap=EXCLUDED.input_cap,
            webhook_secret=CASE WHEN EXCLUDED.webhook_url IS NULL THEN NULL ELSE coalesce(EXCLUDED.webhook_secret,boards.webhook_secret) END, updated_at=now()")
        .bind(&user.id)
        .bind(sqlx::types::Json(Board::empty()))
        .bind(input.moderators_run)
        .bind(url)
        .bind(sealed)
        .bind(input.input_cap)
        .execute(&app.db)
        .await?;
    let mut body = studio(&app, &user).await?;
    body["webhook_secret"] = json!(secret);
    Ok(Json(body))
}

pub(crate) fn check_cap(cap: Option<i16>) -> Result<(), &'static str> {
    match cap {
        Some(n) if !(1..=100).contains(&n) => Err("The input cap is 1–100 a second."),
        _ => Ok(()),
    }
}
/// Pricing guidance: the median Engagement Valor of viewers who watched or chatted here in the
/// last 30 days. None under 5 of them, so it never describes one person.
async fn typical_balance(app: &App, channel: &str) -> Res<Option<i64>> {
    Ok(sqlx::query_scalar("SELECT CASE WHEN count(*)>=5 THEN (percentile_disc(0.5) WITHIN GROUP (ORDER BY balance))::bigint END FROM engagement
        WHERE channel_id=$1 AND greatest(last_watch_at,last_chat_at)>now()-interval '30 days'")
        .bind(channel)
        .fetch_one(&app.db)
        .await?)
}
/// The input cap: one more input to the game this second, or "Busy, try again".
async fn within_cap(app: &App, channel: &str, cap: Option<i16>) -> Res<()> {
    let Some(cap) = cap else { return Ok(()) };
    match sec::reserve(app, vec![format!("board-cap:{channel}")], cap.into(), 1).await {
        Err(crate::Error(StatusCode::TOO_MANY_REQUESTS, ..)) => Err(Fail {
            retry: Some(1),
            ..Fail::new(StatusCode::TOO_MANY_REQUESTS, "Busy, try again.")
        }),
        other => other.map(drop).map_err(Fail::from),
    }
}

/// POST /api/me/board/overlay: a new private overlay URL (the old one stops working).
async fn overlay_token(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::ensure_unrestricted(&mut *app.db.acquire().await?, &user.id).await?;
    let token = sec::token();
    sqlx::query("INSERT INTO boards(channel_id,draft,overlay_token_hash) VALUES($1,$2,$3) ON CONFLICT(channel_id) DO UPDATE SET overlay_token_hash=EXCLUDED.overlay_token_hash, overlay_seen_at=NULL")
        .bind(&user.id)
        .bind(sqlx::types::Json(Board::empty()))
        .bind(sec::digest(&token))
        .execute(&app.db)
        .await?;
    Ok(Json(
        json!({"url": format!("{}/overlay/{token}", app.config.origin)}),
    ))
}
/// DELETE /api/me/board/overlay
async fn overlay_revoke(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    unlink_overlay(&mut *app.db.acquire().await?, &user.id).await?;
    studio(&app, &user).await.map(Json)
}
/// Ends the board overlay link (also at a password reset).
pub(crate) async fn unlink_overlay(db: &mut sqlx::PgConnection, channel: &str) -> Res<()> {
    sqlx::query(
        "UPDATE boards SET overlay_token_hash=NULL, overlay_seen_at=NULL WHERE channel_id=$1",
    )
    .bind(channel)
    .execute(db)
    .await?;
    Ok(())
}

// ---- Running the board (owner, staff, and moderators when allowed) ----

async fn runner(app: &App, jar: &CookieJar, channel: &str) -> Res<(auth::User, Role)> {
    let (user, role) = moderation::actor(app, jar, channel).await?;
    moderators_run(app, channel, role).await?;
    Ok((user, role))
}
/// Moderators run the board only if the streamer lets them.
async fn moderators_run(app: &App, channel: &str, role: Role) -> Res<()> {
    if role == Role::Moderator {
        let allowed: bool = sqlx::query_scalar(
            "SELECT coalesce((SELECT moderators_run FROM boards WHERE channel_id=$1),false)",
        )
        .bind(channel)
        .fetch_one(&app.db)
        .await?;
        if !allowed {
            return Err(Fail::denied(
                "The streamer hasn't let moderators run the board.",
            ));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct Panic {
    disabled: bool,
}
/// PUT /api/channels/{username}/board/disabled: the panic switch stops presses and effects at once.
async fn panic(
    State(app): State<App>,
    headers: axum::http::HeaderMap,
    jar: CookieJar,
    Path(name): Path<String>,
    Json(input): Json<Panic>,
) -> Res<Json<Value>> {
    let channel = channel(&app, &name).await?;
    let (actor, role) =
        moderation::actor_any(&app, &headers, &jar, &channel, "channel:run").await?;
    moderators_run(&app, &channel, role).await?;
    let mut tx = app.db.begin().await?;
    let updated = sqlx::query("UPDATE boards SET disabled=$2 WHERE channel_id=$1")
        .bind(&channel)
        .bind(input.disabled)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if updated == 0 {
        return Err(Fail::missing());
    }
    let action = if input.disabled {
        "board_disable"
    } else {
        "board_enable"
    };
    moderation::log(
        &mut tx,
        &channel,
        &actor.id,
        role,
        action,
        None,
        None,
        json!({}),
        if input.disabled {
            "Board paused"
        } else {
            "Board resumed"
        },
    )
    .await?;
    tx.commit().await?;
    changed(&app, &channel);
    Ok(Json(json!({"disabled": input.disabled})))
}

/// PUT|DELETE /api/channels/{username}/board/blocks/{user}: block a viewer from pressing.
async fn block(
    State(app): State<App>,
    jar: CookieJar,
    Path((name, target)): Path<(String, String)>,
) -> Res<Json<Value>> {
    set_block(app, jar, name, target, true).await
}
async fn unblock(
    State(app): State<App>,
    jar: CookieJar,
    Path((name, target)): Path<(String, String)>,
) -> Res<Json<Value>> {
    set_block(app, jar, name, target, false).await
}
async fn set_block(
    app: App,
    jar: CookieJar,
    name: String,
    target: String,
    on: bool,
) -> Res<Json<Value>> {
    let channel = channel(&app, &name).await?;
    let (actor, role) = runner(&app, &jar, &channel).await?;
    let target: String = sqlx::query_scalar(
        "SELECT id FROM channel_users WHERE lower(username)=lower($1) AND deleted_at IS NULL",
    )
    .bind(&target)
    .fetch_optional(&app.db)
    .await?
    .ok_or_else(Fail::missing)?;
    if on && moderation::protected(&app, &channel, &actor.id, &target).await? {
        return Err(Fail::denied("You can't block this person from the board."));
    }
    let mut tx = app.db.begin().await?;
    let sql = if on {
        "INSERT INTO board_blocks(channel_id,user_id) VALUES($1,$2) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM board_blocks WHERE channel_id=$1 AND user_id=$2"
    };
    sqlx::query(sql)
        .bind(&channel)
        .bind(&target)
        .execute(&mut *tx)
        .await?;
    let action = if on { "board_block" } else { "board_unblock" };
    moderation::log(
        &mut tx,
        &channel,
        &actor.id,
        role,
        action,
        Some(&target),
        None,
        json!({}),
        if on {
            "Blocked from the board"
        } else {
            "Unblocked from the board"
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"blocked": on})))
}

// ---- Viewers ----

/// GET /api/channels/{username}/board: the published board, goal progress, the viewer's balance,
/// last presses (for cooldowns) and this stream's use (for limits).
async fn view(
    State(app): State<App>,
    headers: axum::http::HeaderMap,
    jar: CookieJar,
    Path(name): Path<String>,
) -> Res<Json<Value>> {
    let channel = channel(&app, &name).await?;
    let Some(row) = row(&app, &channel).await? else {
        return Ok(Json(json!({"board": null})));
    };
    let Some(board) = row.published else {
        return Ok(Json(json!({"board": null})));
    };
    let viewer = if headers.contains_key("authorization") {
        Some(crate::devapps::viewer(&app, &headers, &jar).await?)
    } else {
        profiles::viewer(&app, &jar).await?
    };
    let live = live(&app, &channel).await?;
    let goals: Value = sqlx::query_scalar(
        "SELECT coalesce(jsonb_object_agg(control_id,progress),'{}') FROM board_goals WHERE channel_id=$1",
    )
    .bind(&channel)
    .fetch_one(&app.db)
    .await?;
    let used: Value = sqlx::query_scalar("SELECT coalesce(jsonb_object_agg(control_id,n),'{}') FROM (SELECT control_id,count(*) AS n FROM board_presses WHERE channel_id=$1 AND broadcast_id=$2 AND outcome IS DISTINCT FROM 'released' GROUP BY 1) u")
        .bind(&channel)
        .bind(live.as_ref().map(|l| &l.0))
        .fetch_one(&app.db)
        .await?;
    let (mut balance, mut last, mut can_run, mut blocks) = (None, json!({}), false, Value::Null);
    let mut screen = None;
    if let Some(v) = &viewer {
        if v.id != channel {
            balance = Some(sqlx::query_scalar::<_, i64>("SELECT coalesce((SELECT balance FROM engagement WHERE channel_id=$1 AND user_id=$2),0)")
                .bind(&channel).bind(&v.id).fetch_one(&app.db).await?);
            // A released (refunded) press starts no cooldown, as in `press`.
            last = sqlx::query_scalar("SELECT coalesce(jsonb_object_agg(control_id,at),'{}') FROM (SELECT control_id,max(created_at) AS at FROM board_presses WHERE channel_id=$1 AND user_id=$2 AND outcome IS DISTINCT FROM 'released' GROUP BY 1) p")
                .bind(&channel).bind(&v.id).fetch_one(&app.db).await?;
        }
        screen = group_screen(&app, &row.groups, &v.id).await?;
        if let Some(role) = moderation::role_of(&app, &channel, v).await? {
            can_run = role != Role::Moderator || row.moderators_run;
        }
        if can_run {
            blocks = sqlx::query_scalar("SELECT coalesce(jsonb_agg(u.username ORDER BY u.username),'[]') FROM board_blocks b JOIN channel_users u ON u.id=b.user_id WHERE b.channel_id=$1")
                .bind(&channel).fetch_one(&app.db).await?;
        }
    }
    Ok(Json(json!({
        "board": board.0, "version": row.version, "disabled": row.disabled, "live": live.is_some(), "state": row.live_state,
        "overlay": row.overlay, "starting": row.starting, "screen": screen, "goals": goals, "used": used, "last_press": last,
        "balance": balance, "signed_in": viewer.is_some(), "can_run": can_run, "blocks": blocks,
    })))
}

#[derive(Deserialize)]
pub struct Press {
    /// A UUID from the client, so a retried press is charged once.
    id: String,
    version: i32,
    control: String,
    text: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
}
/// POST /api/channels/{username}/board/press
async fn press(
    State(app): State<App>,
    headers: axum::http::HeaderMap,
    jar: CookieJar,
    Path(name): Path<String>,
    Json(input): Json<Press>,
) -> Res<Json<Value>> {
    let user = crate::devapps::viewer(&app, &headers, &jar).await?;
    profiles::ensure_verified(&user, "Verify your email address to use the board.")?;
    let channel = channel(&app, &name).await?;
    if channel == user.id {
        return Err(Fail::bad(
            "Use test mode in Creator Studio to try your own board.",
        ));
    }
    if uuid::Uuid::parse_str(&input.id).is_err() {
        return Err(Fail::bad("Invalid request ID."));
    }
    let row = row(&app, &channel).await?.ok_or_else(Fail::missing)?;
    let board = row.published.ok_or_else(Fail::missing)?.0;
    if row.disabled {
        return Err(Fail::conflict("The board is paused right now."));
    }
    if row.starting {
        return Err(Fail::conflict(
            "The game is starting. Try again in a moment.",
        ));
    }
    if input.version != row.version {
        return Err(Fail::stale());
    }
    let control = board
        .control(&input.control)
        .filter(|c| pressable(c))
        .ok_or_else(Fail::missing)?;
    if group_screen(&app, &row.groups, &user.id)
        .await?
        .is_some_and(|s| board.screen_of(&control.id) != Some(s))
    {
        return Err(Fail::denied("That control is for another group."));
    }
    if row.live_state[&control.id]["disabled"] == true {
        return Err(Fail::conflict("That control is unavailable right now."));
    }
    let (broadcast, stream_ms, net) = real_viewer(&app, &channel, &user).await?;
    // Per account and per network, across all controls; joystick moves have their own budget
    // (at most 10 a second per viewer).
    let (prefix, window) = if control.kind == "joystick" {
        ("board-joy", 1)
    } else {
        ("board", 10)
    };
    sec::reserve(&app, vec![format!("{prefix}:{}", user.id)], 10, window).await?;
    sec::reserve(&app, vec![format!("{prefix}-net:{net}")], 50, window).await?;
    let blocked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM board_blocks WHERE channel_id=$1 AND user_id=$2)",
    )
    .bind(&channel)
    .bind(&user.id)
    .fetch_one(&app.db)
    .await?;
    if blocked {
        return Err(Fail::denied("You can't use this board."));
    }
    audience(&app, &channel, &user, &control.audience).await?;
    if control.kind == "rally" {
        crate::surge::rally_for(&app, &channel, &user).await?;
        return Ok(Json(json!({"rallied": true})));
    }
    let author = json!({"username": user.username});
    let at = Utc::now().timestamp_millis();

    if control.kind == "joystick" {
        // ponytail: joystick moves are relayed, not stored (free, no outbox); persist them only
        // if a game or webhook ever needs replay.
        let (x, y) = (input.x.unwrap_or(0.0), input.y.unwrap_or(0.0));
        if !(-1.0..=1.0).contains(&x) || !(-1.0..=1.0).contains(&y) {
            return Err(Fail::bad("Joystick input is -1 to 1."));
        }
        within_cap(&app, &channel, row.input_cap).await?;
        app.chat.publish(&channel, Some(&user.id), 0, json!({"type": "board_input", "control": control.id,
            "x": x, "y": y, "user": author, "stream_ms": stream_ms, "at": at, "overlay": row.overlay}));
        return Ok(Json(json!({})));
    }
    let text = if control.kind == "text" {
        let text = text::viewer_line(input.text.as_deref().unwrap_or_default(), "text", MAX_TEXT)?;
        moderation::check_words(&app, &channel, &user, &text).await?;
        Some(text)
    } else {
        None
    };

    let mut tx = app.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('board:'||$1||':'||$2, 7))")
        .bind(&channel)
        .bind(&control.id)
        .execute(&mut *tx)
        .await?;
    let repeat: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM board_presses WHERE id=$1 AND user_id=$2)")
            .bind(&input.id)
            .bind(&user.id)
            .fetch_one(&mut *tx)
            .await?;
    if repeat {
        return Ok(Json(json!({"repeat": true})));
    }
    if control.cooldown_seconds > 0 {
        let ready: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT max(created_at)+make_interval(secs=>$4) FROM board_presses WHERE channel_id=$1 AND user_id=$2 AND control_id=$3 AND outcome IS DISTINCT FROM 'released'")
            .bind(&channel).bind(&user.id).bind(&control.id).bind(f64::from(control.cooldown_seconds))
            .fetch_one(&mut *tx).await?;
        if let Some(ready) = ready.filter(|r| *r > Utc::now()) {
            return Err(Fail {
                retry: Some((ready - Utc::now()).num_seconds().max(1)),
                ..Fail::conflict("That control is cooling down.")
            });
        }
    }
    if let Some(limit) = control.per_stream_limit {
        let used: i64 = sqlx::query_scalar("SELECT count(*) FROM board_presses WHERE channel_id=$1 AND control_id=$2 AND broadcast_id=$3 AND outcome IS DISTINCT FROM 'released'")
            .bind(&channel).bind(&control.id).bind(&broadcast)
            .fetch_one(&mut *tx).await?;
        if used >= i64::from(limit) {
            return Err(Fail::conflict(
                "That control has reached its limit for this stream.",
            ));
        }
    }
    let mut goal = None;
    if let Some(target) = control.target {
        let progress: i32 = sqlx::query_scalar("SELECT coalesce((SELECT progress FROM board_goals WHERE channel_id=$1 AND control_id=$2),0)")
            .bind(&channel).bind(&control.id).fetch_one(&mut *tx).await?;
        if progress >= target {
            return Err(Fail::conflict("That goal is complete."));
        }
        let progress = (progress + control.cost.max(1)).min(target);
        sqlx::query("INSERT INTO board_goals(channel_id,control_id,progress) VALUES($1,$2,$3) ON CONFLICT(channel_id,control_id) DO UPDATE SET progress=EXCLUDED.progress")
            .bind(&channel).bind(&control.id).bind(progress)
            .execute(&mut *tx).await?;
        goal = Some(json!({"progress": progress, "target": target, "reached": progress >= target}));
    }
    if control.cost > 0 {
        let paid = sqlx::query("UPDATE engagement SET balance=balance-$3 WHERE channel_id=$1 AND user_id=$2 AND balance>=$3")
            .bind(&channel).bind(&user.id).bind(i64::from(control.cost))
            .execute(&mut *tx).await?.rows_affected();
        if paid == 0 {
            return Err(Fail::conflict("You don't have enough Engagement Valor."));
        }
    }
    sqlx::query("INSERT INTO board_presses(id,channel_id,user_id,broadcast_id,version,control_id,cost,input,held_until) VALUES($1,$2,$3,$4,$5,$6,$7,$8,CASE WHEN $9 THEN now()+interval '60 seconds' END)")
        .bind(&input.id).bind(&channel).bind(&user.id).bind(&broadcast).bind(row.version)
        .bind(&control.id).bind(control.cost).bind(text.as_ref().map(|t| json!({"text": t}))).bind(control.confirm)
        .execute(&mut *tx).await?;
    if row.webhook_url.is_some() {
        sqlx::query("INSERT INTO outbox(channel_id,kind,payload) VALUES($1,'webhook',$2)")
            .bind(&channel)
            .bind(json!({"type": "board.press", "id": input.id, "channel": name.to_lowercase(), "control": control.id,
                "label": control.label, "user": author, "text": text, "cost": control.cost, "goal": goal,
                "stream_ms": stream_ms, "created_at": Utc::now()}))
            .execute(&mut *tx).await?;
    }
    // Last, so a press refused for cooldown or balance doesn't use a slot (the tx rolls back on Busy).
    within_cap(&app, &channel, row.input_cap).await?;
    let balance: i64 = sqlx::query_scalar(
        "SELECT coalesce((SELECT balance FROM engagement WHERE channel_id=$1 AND user_id=$2),0)",
    )
    .bind(&channel)
    .bind(&user.id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    // The press is committed and charged: what follows is best effort and never reported as a
    // failure (the client would press again and be charged twice).
    let after = async {
    crate::surge::participated(&mut *app.db.acquire().await?, &channel, &user.id).await?;
    // The effect plays once: in the video when the overlay is connected, otherwise over the player.
    let (played, image, audio) = media(&app, &channel, &control.effect).await?;
    app.chat.publish(&channel, Some(&user.id), 0, json!({"type": "board_effect", "id": input.id, "confirm": control.confirm, "control": control.id,
        "label": control.label, "effect": played, "image": image, "audio": audio, "user": author, "text": text, "goal": goal,
        "stream_ms": stream_ms, "at": at, "overlay": row.overlay}));
    // Live events never name under-18 accounts.
    // A missing date of birth counts as under 18, as everywhere else.
    let minor = !crate::auth::is_adult(&mut *app.db.acquire().await?, &user.id).await?;
    crate::events::emit_after(&app, &channel, "board", json!({"type": "press", "id": input.id, "control": control.id,
        "label": control.label, "effect": control.effect, "user": if minor { Value::Null } else { json!(user.username) },
        "text": text, "goal": goal, "held": control.confirm})).await?;
    Ok::<_, Fail>(())
    }
    .await;
    if after.is_err() {
        eprintln!("board_event=press_after outcome=partial");
    }
    Ok(Json(
        json!({"balance": balance, "goal": goal, "held": control.confirm}),
    ))
}

/// The game or bridge confirms a held press: captured (charged) or released (refunded). Repeating
/// the same answer is harmless; the opposite answer after the first is refused.
pub(crate) async fn settle(app: &App, channel: &str, press: &str, capture: bool) -> Res<()> {
    let outcome = if capture { "captured" } else { "released" };
    let mut tx = app.db.begin().await?;
    let settled: Option<(String, String, i32)> = sqlx::query_as("UPDATE board_presses SET outcome=$3 WHERE id=$1 AND channel_id=$2 AND held_until IS NOT NULL AND outcome IS NULL RETURNING user_id, control_id, cost")
        .bind(press).bind(channel).bind(outcome)
        .fetch_optional(&mut *tx).await?;
    let Some((user, control, cost)) = settled else {
        let before: Option<Option<String>> = sqlx::query_scalar("SELECT outcome FROM board_presses WHERE id=$1 AND channel_id=$2 AND held_until IS NOT NULL")
            .bind(press).bind(channel).fetch_optional(&mut *tx).await?;
        return match before {
            Some(Some(o)) if o == outcome => Ok(()),
            Some(_) => Err(Fail::conflict(format!(
                "That press was already {}.",
                if capture { "released" } else { "captured" }
            ))),
            None => Err(Fail::missing()),
        };
    };
    if !capture && cost > 0 {
        sqlx::query("UPDATE engagement SET balance=balance+$3 WHERE channel_id=$1 AND user_id=$2")
            .bind(channel)
            .bind(&user)
            .bind(i64::from(cost))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    // The viewer's panel shows the result; games and bridges see auto-releases too. First, so a
    // failed event below can't leave the viewer waiting on a press that is already settled.
    app.chat.publish(
        channel,
        Some(&user),
        0,
        json!({"type": "board_result", "id": press, "control": control, "outcome": outcome}),
    );
    crate::events::emit_after(
        app,
        channel,
        "board",
        json!({"type": "result", "id": press, "control": control, "outcome": outcome}),
    )
    .await?;
    Ok(())
}
/// The screen a viewer's group sees, if a game grouped them.
async fn group_screen(app: &App, groups: &Value, user: &str) -> Res<Option<usize>> {
    let map = &groups["map"];
    let index = match groups["by"].as_str() {
        Some("users") => &map[user],
        Some("random") => {
            // Stable for the viewer: the first 4 bytes of a digest of their ID.
            let n = map.as_array().map_or(0, Vec::len).max(1);
            let hash = u32::from_str_radix(&sec::digest(user)[..8], 16).unwrap_or(0);
            &map[hash as usize % n]
        }
        Some("faction") => {
            let faction: Option<String> =
                sqlx::query_scalar("SELECT faction FROM faction_members WHERE user_id=$1")
                    .bind(user)
                    .fetch_optional(&app.db)
                    .await?;
            match faction {
                Some(f) => &map[f.as_str()],
                None => return Ok(None),
            }
        }
        _ => return Ok(None),
    };
    Ok(index.as_u64().map(|i| i as usize))
}
/// A game's grouping (docs/DEVELOPER_PLATFORM.md §3 "Groups"): `by` "faction" with
/// {faction: screen name}, "random" with [screen names], "users" with {username: screen name}
/// (up to 500), or null to clear. Screens are named as on the published board.
pub(crate) async fn set_groups(
    app: &App,
    channel: &str,
    by: Option<&str>,
    screens: &Value,
) -> Res<()> {
    let published: Option<sqlx::types::Json<Board>> =
        sqlx::query_scalar("SELECT published FROM boards WHERE channel_id=$1")
            .bind(channel)
            .fetch_optional(&app.db)
            .await?
            .flatten();
    let board = published
        .ok_or_else(|| Fail::conflict("Publish a board first."))?
        .0;
    let index = |name: &Value| {
        name.as_str()
            .and_then(|n| board.screens.iter().position(|s| s.name == n))
            .map(|i| json!(i))
            .ok_or_else(|| Fail::bad(format!("No screen named {name} on the published board.")))
    };
    let groups = match (by, screens) {
        (None, _) => json!({}),
        (Some("random"), Value::Array(names)) if (2..=MAX_SCREENS).contains(&names.len()) => {
            json!({"by": "random", "map": names.iter().map(index).collect::<Res<Vec<_>>>()?})
        }
        (Some("faction"), Value::Object(names)) => {
            let mut map = serde_json::Map::new();
            for (faction, name) in names {
                if !["myria", "aetheron", "glint"].contains(&faction.as_str()) {
                    return Err(Fail::bad("Factions are myria, aetheron and glint."));
                }
                map.insert(faction.clone(), index(name)?);
            }
            json!({"by": "faction", "map": map})
        }
        (Some("users"), Value::Object(names)) if names.len() <= 500 => {
            let mut map = serde_json::Map::new();
            for (username, name) in names {
                let mut conn = app.db.acquire().await?;
                let user = profiles::eligible_by_name(&mut conn, username)
                    .await?
                    .ok_or_else(|| Fail::bad(format!("No viewer named {username}.")))?;
                map.insert(user.id, index(name)?);
            }
            json!({"by": "users", "map": map})
        }
        _ => {
            return Err(Fail::bad(
                "Group by \"faction\" (an object), \"random\" (2–4 screen names) or \"users\" (up to 500), or null.",
            ));
        }
    };
    sqlx::query("UPDATE boards SET groups=$2 WHERE channel_id=$1")
        .bind(channel)
        .bind(groups)
        .execute(&app.db)
        .await?;
    changed(app, channel);
    Ok(())
}
/// Releases presses no game confirmed within 60 seconds, and brings back the streamer's board
/// when the game that set the live one is gone.
pub async fn tick(app: &App) -> Res<()> {
    let expired: Vec<(String, String)> = sqlx::query_as("SELECT id, channel_id FROM board_presses WHERE held_until<now() AND outcome IS NULL LIMIT 200")
        .fetch_all(&app.db).await?;
    let mut released = Ok(());
    for (id, channel) in expired {
        // One press that can't be released doesn't hold up the others, or the boards below.
        if let Err(fail) = settle(app, &channel, &id, false).await {
            released = Err(fail);
        }
    }
    // A game whose connection missed two 30-second checks is gone (a crash or an API restart
    // skips the goodbye): what it set is cleared, as when it disconnects.
    // GAME_GONE is fixed SQL.
    let left: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "UPDATE boards SET {GAME_GONE} WHERE game_session IS NOT NULL AND game_seen_at<now()-interval '70 seconds' RETURNING channel_id"
    )))
    .fetch_all(&app.db)
    .await?;
    for channel in left {
        changed(app, &channel);
    }
    let gone: Vec<String> = sqlx::query_scalar("SELECT channel_id FROM boards WHERE set_session IS NOT NULL AND set_seen_at<now()-interval '70 seconds'")
        .fetch_all(&app.db).await?;
    for channel in gone {
        restore(app, &channel, None, "The game stopped responding").await?;
    }
    released
}
/// The published board as integrations see it: definition, version, pause, game-set state and
/// goal progress (null board when nothing is published).
pub(crate) async fn snapshot(db: &mut sqlx::PgConnection, channel: &str) -> Res<Value> {
    // row_sql() is fixed SQL; the channel is bound.
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{} WHERE channel_id=$1",
        row_sql()
    )))
    .bind(channel)
    .fetch_optional(&mut *db)
    .await?;
    let goals: Value = sqlx::query_scalar(
        "SELECT coalesce(jsonb_object_agg(control_id,progress),'{}') FROM board_goals WHERE channel_id=$1",
    )
    .bind(channel)
    .fetch_one(&mut *db)
    .await?;
    Ok(match row {
        Some(Row {
            published: Some(board),
            version,
            disabled,
            live_state,
            starting,
            input_cap,
            ..
        }) => {
            json!({"board": board.0, "version": version, "disabled": disabled, "state": live_state, "goals": goals,
                "starting": starting, "input_cap": input_cap})
        }
        _ => {
            json!({"board": null, "version": 0, "disabled": false, "state": {}, "goals": {}, "starting": false, "input_cap": null})
        }
    })
}
/// A game's update to the published board (docs/CROWDSYNC.md "Game SDK"): per control, a label
/// override ("label": text, or null to restore), availability ("disabled") and, for goals,
/// progress (0 to the target). Applied together or not at all; returns the new snapshot.
pub(crate) async fn apply_state(
    db: &mut sqlx::PgConnection,
    channel: &str,
    changes: &serde_json::Map<String, Value>,
) -> Res<Value> {
    if changes.is_empty() || changes.len() > MAX_SCREENS * MAX_CONTROLS {
        return Err(Fail::bad("Send 1 to 96 control changes."));
    }
    let row: Option<(Option<sqlx::types::Json<Board>>, Value)> =
        sqlx::query_as("SELECT published, live_state FROM boards WHERE channel_id=$1 FOR UPDATE")
            .bind(channel)
            .fetch_optional(&mut *db)
            .await?;
    let Some((Some(board), mut state)) = row else {
        return Err(Fail::conflict("Publish a board first."));
    };
    let mut goals = Vec::new();
    for (id, change) in changes {
        let control = board
            .0
            .control(id)
            .ok_or_else(|| Fail::bad(format!("No control {id} on the published board.")))?;
        let change = change
            .as_object()
            .ok_or_else(|| Fail::bad("Each change is an object."))?;
        let entry = state
            .as_object_mut()
            .ok_or_else(Fail::internal)?
            .entry(id.clone())
            .or_insert_with(|| json!({}));
        for (field, value) in change {
            match (field.as_str(), value) {
                ("label", Value::Null) => {
                    entry.as_object_mut().map(|e| e.remove("label"));
                }
                ("label", Value::String(label)) => {
                    let label = label.trim();
                    if !(1..=40).contains(&label.chars().count()) {
                        return Err(Fail::bad("Labels are 1–40 characters."));
                    }
                    text::filter(label, "label")?;
                    entry["label"] = json!(label);
                }
                ("disabled", Value::Bool(off)) => entry["disabled"] = json!(off),
                ("progress", Value::Number(n)) if control.target.is_some() => {
                    let target = i64::from(control.target.unwrap_or(0));
                    let progress = n
                        .as_i64()
                        .filter(|p| (0..=target).contains(p))
                        .ok_or_else(|| Fail::bad("Progress is 0 to the goal's target."))?;
                    goals.push((id.clone(), progress as i32));
                }
                _ => {
                    return Err(Fail::bad(format!("Unsupported change {field} for {id}.")));
                }
            }
        }
    }
    sqlx::query("UPDATE boards SET live_state=$2 WHERE channel_id=$1")
        .bind(channel)
        .bind(&state)
        .execute(&mut *db)
        .await?;
    for (id, progress) in goals {
        sqlx::query("INSERT INTO board_goals(channel_id,control_id,progress) VALUES($1,$2,$3) ON CONFLICT(channel_id,control_id) DO UPDATE SET progress=EXCLUDED.progress")
            .bind(channel).bind(id).bind(progress)
            .execute(&mut *db).await?;
    }
    snapshot(db, channel).await
}
/// Whether the channel's effects are paused (panic) and whether its OBS overlay is connected.
pub(crate) async fn effects_state(db: &mut sqlx::PgConnection, channel: &str) -> Res<(bool, bool)> {
    Ok(sqlx::query_as("SELECT disabled, coalesce(overlay_seen_at>now()-interval '30 seconds',false) FROM boards WHERE channel_id=$1")
        .bind(channel)
        .fetch_optional(db)
        .await?
        .unwrap_or((false, false)))
}
/// Plays an effect that isn't a board press (Skills, emote combos, Surge levels) the same way:
/// once, in the overlay when it's connected, otherwise over each player at its own delay; nothing
/// while the channel's effects are paused.
pub(crate) async fn play(
    app: &App,
    channel: &str,
    author: Option<&str>,
    mut effect: Value,
) -> Res<()> {
    let (paused, overlay) = effects_state(&mut *app.db.acquire().await?, channel).await?;
    if paused {
        return Ok(());
    }
    let stream_ms = live(app, channel).await?.map(|l| l.1);
    effect["type"] = json!("board_effect");
    effect["overlay"] = json!(overlay);
    effect["stream_ms"] = json!(stream_ms);
    effect["at"] = json!(Utc::now().timestamp_millis());
    app.chat.publish(channel, author, 0, effect);
    Ok(())
}
/// Only real viewers act (docs/CROWDSYNC.md "Rules that apply everywhere"): a verified account,
/// not the owner, with a Counted or Trusted playback lease on the channel's live broadcast, not
/// banned or timed out there, and not blocked either way. Returns the broadcast, its stream time
/// in milliseconds and a key for per-network rate limits. Shared by boards, polls and predictions.
pub(crate) async fn real_viewer(
    app: &App,
    channel: &str,
    user: &auth::User,
) -> Res<(String, i64, String)> {
    profiles::ensure_verified(user, "Verify your email address to take part.")?;
    let (broadcast, stream_ms) = live(app, channel)
        .await?
        .ok_or_else(|| Fail::conflict("This works while the stream is live."))?;
    let network: Option<Option<String>> = sqlx::query_scalar("SELECT net_hash FROM playback_leases WHERE broadcast_id=$1 AND viewer_key='u:'||$2 AND expires_at>now() AND level IN ('counted','trusted')")
        .bind(&broadcast)
        .bind(&user.id)
        .fetch_optional(&app.db)
        .await?;
    let Some(network) = network else {
        return Err(Fail::denied("Watch the stream to take part."));
    };
    moderation::check_restriction(app, channel, &user.id).await?;
    if profiles::blocked_between(&mut *app.db.acquire().await?, channel, &user.id).await? {
        return Err(Fail::denied("You can't take part in this channel."));
    }
    let net = network.unwrap_or_else(|| format!("user:{}", user.id));
    Ok((broadcast, stream_ms, net))
}
async fn audience(app: &App, channel: &str, user: &auth::User, audience: &str) -> Res<()> {
    let (ok, message) = match audience {
        "followers" => (
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM follows WHERE follower_id=$1 AND following_id=$2)",
            )
            .bind(&user.id)
            .bind(channel)
            .fetch_one(&app.db)
            .await?,
            "Follow the channel to use this control.",
        ),
        "subscribers" => (
            crate::subs::active_tier(app, channel, &user.id)
                .await?
                .is_some(),
            "This control is for subscribers.",
        ),
        "moderators" => (
            moderation::role_of(app, channel, user).await?.is_some(),
            "This control is for moderators.",
        ),
        _ => (true, ""),
    };
    if ok {
        Ok(())
    } else {
        Err(Fail::denied(message))
    }
}

// ---- OBS overlay ----

#[derive(Deserialize)]
pub struct OverlayQuery {
    token: String,
}
/// GET /api/boards/overlay/ws?token=: the browser source's socket. The private token is the only
/// credential (OBS has no session); it reaches effects and nothing else.
async fn overlay_socket(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<OverlayQuery>,
    upgrade: WebSocketUpgrade,
) -> Res<Response> {
    if headers.get("origin").and_then(|v| v.to_str().ok()) != Some(app.config.origin.as_str()) {
        return Err(Fail::denied("Invalid request origin."));
    }
    let ip = sec::client_ip(&app, peer, &headers);
    sec::reserve(&app, vec![format!("overlay-connect:{ip}")], 30, 60).await?;
    let digest = sec::digest(&query.token);
    let channel: String =
        sqlx::query_scalar("SELECT channel_id FROM boards WHERE overlay_token_hash=$1")
            .bind(&digest)
            .fetch_optional(&app.db)
            .await?
            .ok_or_else(Fail::missing)?;
    Ok(upgrade
        .max_message_size(1024)
        .on_upgrade(move |ws| overlay_session(app, channel, digest, ws)))
}
async fn overlay_session(app: App, channel: String, digest: String, mut ws: WebSocket) {
    let test_room = format!("overlay:{channel}");
    let mut events = crate::chat::Rooms::default();
    events.set(&app.chat, &[channel.clone(), test_room.clone()]);
    // The overlay shows the channel's counters from the start.
    let Ok(counters) =
        async { crate::crowd::counters_json(&mut *app.db.acquire().await?, &channel).await }.await
    else {
        return;
    };
    let snapshot = json!({"type": "counters", "counters": counters}).to_string();
    if ws.send(Message::Text(snapshot.into())).await.is_err() {
        return;
    }
    let mut beat = tokio::time::interval(Duration::from_secs(10));
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut beat_ok = true;
    while beat_ok {
        tokio::select! {
            _ = beat.tick() => {
                // Check in (so pages stop drawing effects) and stop if the token was replaced.
                let still = sqlx::query("UPDATE boards SET overlay_seen_at=now() WHERE channel_id=$1 AND overlay_token_hash=$2")
                    .bind(&channel).bind(&digest).execute(&app.db).await;
                beat_ok = matches!(still, Ok(r) if r.rows_affected() == 1);
            }
            event = events.recv() => match event {
                Ok(e) if forward(&e) => {
                    if ws.send(Message::Text(e.payload.to_string().into())).await.is_err() { break; }
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            },
            incoming = ws.recv() => match incoming {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
        }
    }
    // Closed: pages draw effects again at once instead of waiting out the 30-second window.
    let _ = sqlx::query(
        "UPDATE boards SET overlay_seen_at=NULL WHERE channel_id=$1 AND overlay_token_hash=$2",
    )
    .bind(&channel)
    .bind(&digest)
    .execute(&app.db)
    .await;
}

fn forward(e: &Arc<Event>) -> bool {
    matches!(
        e.payload["type"].as_str(),
        Some("board_effect" | "board_input" | "board" | "poll" | "counters" | "rally" | "surge")
    )
}

// ---- Webhooks (outbox) ----

/// A webhook URL the platform will call: HTTPS (plain HTTP only in development), no credentials,
/// and never a private address (checked again against DNS at every delivery).
pub(crate) fn webhook_target(app: &App, url: &str) -> Result<url::Url, &'static str> {
    if url.len() > 500 {
        return Err("The URL is too long.");
    }
    let parsed = url::Url::parse(url).map_err(|_| "Enter a full https:// URL.")?;
    if !(parsed.scheme() == "https" || (!app.config.production && parsed.scheme() == "http")) {
        return Err("Webhooks must use https://.");
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Don't put credentials in the URL.");
    }
    let private = match parsed.host() {
        None => return Err("Enter a full https:// URL."),
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => !public(IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => !public(IpAddr::V6(ip)),
    };
    if private && app.config.production {
        return Err("Webhooks can't go to private addresses.");
    }
    Ok(parsed)
}
/// Globally routable unicast only: no loopback, private, link-local, shared (CGNAT), benchmark,
/// documentation, multicast, reserved or NAT64 ranges.
pub fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_documentation()
                || v.is_multicast()
                || o[0] == 0
                || o[0] >= 240
                || (o[0] == 100 && (o[1] & 0xc0) == 64)
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 198 && (o[1] & 0xfe) == 18))
        }
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return public(IpAddr::V4(v4));
            }
            let s = v.segments();
            !(v.is_loopback()
                || v.is_unspecified()
                || v.is_multicast()
                || v.is_unique_local()
                || v.is_unicast_link_local()
                || (s[0] == 0x2001 && s[1] == 0x0db8)
                || (s[0] == 0x64 && s[1] == 0xff9b)
                || s[0] == 0)
        }
    }
}
pub(crate) async fn deliver(app: &App, url: &str, secret: &str, body: &[u8]) -> Result<(), String> {
    tokio::time::timeout(DELIVERY_TIMEOUT, post_signed(app, url, secret, body))
        .await
        .unwrap_or_else(|_| Err("The webhook didn't respond.".into()))
}
async fn post_signed(app: &App, url: &str, secret: &str, body: &[u8]) -> Result<(), String> {
    let parsed = webhook_target(app, url).map_err(String::from)?;
    let host = parsed.host_str().ok_or("No host")?.to_string();
    let port = parsed.port_or_known_default().ok_or("No port")?;
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.trim_matches(['[', ']']), port))
        .await
        .map_err(|_| "The webhook's host didn't resolve.".to_string())?
        .collect();
    // Every address must be public, and the request goes to the one checked (no re-resolution).
    let Some(addr) = addrs.first().copied() else {
        return Err("The webhook's host didn't resolve.".into());
    };
    if app.config.production && addrs.iter().any(|a| !public(a.ip())) {
        return Err("The webhook's host points to a private address.".into());
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .resolve(&host, addr)
        .user_agent("SVER-Webhooks/1")
        .build()
        .map_err(|_| "Internal error".to_string())?;
    let response = client
        .post(parsed)
        .header("content-type", "application/json")
        .header(
            "sver-signature",
            stripe::sign(secret, body, Utc::now().timestamp()),
        )
        .body(body.to_vec())
        .send()
        .await
        .map_err(|_| "The webhook didn't respond.".to_string())?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(format!(
            "The webhook answered HTTP {}.",
            response.status().as_u16()
        ))
    }
}

/// One webhook pass over (owner, delivery) rows: an owner's rows go in order, different owners side
/// by side, and an owner past the time limit waits for the next pass, so a slow endpoint costs the
/// others seconds at most. A row that fails here is logged and tried again later.
pub(crate) async fn fan_out<T, F>(rows: Vec<(String, T)>, send: impl Fn(T) -> F)
where
    F: Future<Output = Res<()>>,
{
    let mut owners: HashMap<String, Vec<T>> = HashMap::new();
    for (owner, row) in rows {
        owners.entry(owner).or_default().push(row);
    }
    let started = Instant::now();
    let send = &send;
    stream::iter(owners.into_values())
        .for_each_concurrent(32, |rows| async move {
            for row in rows {
                if send(row).await.is_err() {
                    eprintln!("webhooks_event=deliver outcome=retry");
                }
                if started.elapsed() >= DELIVERY_TIMEOUT {
                    break;
                }
            }
        })
        .await;
}

type Due = (i64, String, Value, i32);
/// Each channel's next due rows, everyone's first before anyone's second, so a backlog neither fills a
/// pass nor gets read whole.
pub const DUE: &str = "SELECT o.id,o.channel_id,o.payload,o.attempts FROM (SELECT id,n FROM
            (SELECT q.id,row_number() OVER (PARTITION BY b.channel_id ORDER BY q.id) n FROM boards b CROSS JOIN LATERAL
                (SELECT id FROM outbox WHERE channel_id=b.channel_id AND delivered_at IS NULL AND available_at<=now() ORDER BY available_at,id LIMIT 100) q) ranked
            ORDER BY n,id LIMIT 500) d
        JOIN outbox o ON o.id=d.id ORDER BY d.n,o.id";
/// Deletes week-old deliveries, looking only at the oldest rows.
pub const EXPIRE: &str = "DELETE FROM outbox WHERE id=ANY(ARRAY(SELECT id FROM outbox ORDER BY id LIMIT 5000)) AND created_at<now()-interval '7 days'";
/// Sends due webhook deliveries; called every few seconds from its own loop. A failure retries
/// with doubling backoff, up to MAX_ATTEMPTS.
pub async fn deliver_due(app: &App) -> Res<()> {
    let due: Vec<Due> = sqlx::query_as(DUE).fetch_all(&app.db).await?;
    let due = due.into_iter().map(|row| (row.1.clone(), row)).collect();
    fan_out(due, |row| deliver_one(app, row)).await;
    sqlx::query(EXPIRE).execute(&app.db).await?;
    Ok(())
}
async fn deliver_one(app: &App, (id, channel, payload, attempts): Due) -> Res<()> {
    // Claimed just before sending, so another pass can't send it too; after a crash it's due again.
    let claimed = sqlx::query("UPDATE outbox SET available_at=now()+interval '30 seconds' WHERE id=$1 AND delivered_at IS NULL AND available_at<=now()")
        .bind(id)
        .execute(&app.db)
        .await?
        .rows_affected();
    if claimed == 0 {
        return Ok(());
    }
    let target: Option<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT webhook_url,webhook_secret FROM boards WHERE channel_id=$1")
            .bind(&channel)
            .fetch_optional(&app.db)
            .await?;
    let Some((Some(url), Some(sealed))) = target else {
        // The streamer removed the webhook; nothing to send.
        sqlx::query("DELETE FROM outbox WHERE id=$1")
            .bind(id)
            .execute(&app.db)
            .await?;
        return Ok(());
    };
    let secret = sec::unseal(app, "board-webhook", &sealed)?;
    let body = serde_json::to_vec(&payload).map_err(|_| Fail::internal())?;
    match deliver(app, &url, &secret, &body).await {
        Ok(()) => {
            sqlx::query(
                "UPDATE outbox SET delivered_at=now(), attempts=attempts+1, error=NULL WHERE id=$1",
            )
            .bind(id)
            .execute(&app.db)
            .await?;
        }
        Err(error) => {
            sqlx::query("UPDATE outbox SET attempts=$2, error=$3, available_at=CASE WHEN $2>=$4 THEN 'infinity' ELSE now()+make_interval(secs=>10*power(2,$2-1)) END WHERE id=$1")
                .bind(id).bind(attempts + 1).bind(error).bind(MAX_ATTEMPTS)
                .execute(&app.db).await?;
        }
    }
    Ok(())
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/me/board", get(mine))
        .route(
            "/api/me/board/draft",
            put(save).layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .route("/api/me/board/publish", post(publish).delete(unpublish))
        .route(
            "/api/me/board/library",
            post(library_save).layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .route(
            "/api/me/board/library/{id}",
            axum::routing::delete(library_delete),
        )
        .route("/api/me/board/library/{id}/load", post(library_load))
        .route(
            "/api/me/board/import",
            post(import).layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .route("/api/me/board/take-back", post(take_back))
        .route("/api/me/board/test", post(test))
        .route("/api/me/board/settings", put(settings))
        .route(
            "/api/me/board/overlay",
            post(overlay_token).delete(overlay_revoke),
        )
        .route("/api/channels/{username}/board", get(view))
        .route("/api/channels/{username}/board/press", post(press))
        .route("/api/channels/{username}/board/disabled", put(panic))
        .route(
            "/api/channels/{username}/board/blocks/{user}",
            put(block).delete(unblock),
        )
        .route("/api/boards/overlay/ws", get(overlay_socket))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_receive_webhooks() {
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "198.18.0.1",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "64:ff9b::a00:1",
            "2001:db8::1",
        ] {
            assert!(!public(private.parse().unwrap()), "{private}");
        }
        for open in ["93.184.216.34", "1.1.1.1", "2606:4700::1111"] {
            assert!(public(open.parse().unwrap()), "{open}");
        }
    }

    #[test]
    fn templates_are_valid_and_rules_hold() {
        for (name, board) in templates() {
            validate(&board).unwrap_or_else(|e| panic!("{name}: {}", e.message));
        }
        let named = |name: &str| {
            let found = templates().into_iter().find(|(n, _)| *n == name);
            found.unwrap_or_else(|| panic!("no template {name}")).1
        };
        let mut board = named("Hype buttons");
        board.screens[0].controls[1].id = board.screens[0].controls[0].id.clone();
        assert!(validate(&board).is_err(), "duplicate IDs");
        let mut board = named("Arcade");
        board.screens[0].controls[0].cost = 5;
        assert!(validate(&board).is_err(), "joysticks are free");
        let mut board = named("Community goal");
        board.screens[0].controls[1].target = None;
        assert!(validate(&board).is_err(), "goals need a target");
        assert!(validate(&Board { screens: vec![] }).is_err());
    }
}
