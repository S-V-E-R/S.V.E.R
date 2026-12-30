//! Developer platform, part 1 (docs/DEVELOPER_PLATFORM.md §1): developer apps, OAuth 2.1 with
//! PKCE (authorization code only; no implicit flow), rotating refresh tokens with reuse detection,
//! revocation, the connected-apps list, and the first scoped API calls. Money is never reachable
//! through an app, and `stream:key` is never granted here.
use crate::{
    App, auth,
    profiles::{self, Fail, Res},
    security as sec,
};
use axum::{
    Form, Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use axum_extra::extract::cookie::CookieJar;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const SCOPES: [(&str, &str); 10] = [
    ("user:read", "See your username, display name and faction"),
    (
        "channel:read",
        "See who chatted during your live stream, and how many people are watching",
    ),
    ("chat:read", "Read chat as you"),
    ("chat:write", "Send chat messages as you"),
    ("channel:moderate", "Moderate your channel's chat"),
    (
        "channel:edit",
        "Change your stream's title, category, language, tags and labels",
    ),
    (
        "events:private",
        "Receive your channel's private events, such as subscriptions and tributes",
    ),
    (
        "board:control",
        "Control your CrowdSync board like a connected game",
    ),
    ("whispers:read", "Read your direct messages as they arrive"),
    (
        "channel:run",
        "Run raids, polls, predictions, highlight markers, reaction clips and the board's pause on your channel",
    ),
];
/// S.V.E.R Desktop's client ID: a built-in app with no owner (migration 0150).
pub const DESKTOP_APP: &str = "sver-desktop";
/// Only S.V.E.R Desktop may ask for this, and only through sver.tv/go.
pub const STREAM_KEY: (&str, &str) = (
    "stream:key",
    "Get your stream key to go live (asks for your authenticator code each time)",
);
/// Only S.V.E.R Desktop may ask for this: it acts for a viewer on their own clicks, so unlike other
/// apps it counts as watching, votes and presses the board (spending their Engagement Valor).
pub const VIEWER_ACT: (&str, &str) = (
    "viewer:act",
    "Count you as watching, vote in polls and press CrowdSync buttons when you choose to, spending your Engagement Valor",
);
/// Only S.V.E.R Desktop may ask for this: it uploads clips the streamer exported from their Library.
pub const CLIPS_UPLOAD: (&str, &str) = ("clips:upload", "Upload clips to your channel");
/// Only S.V.E.R Desktop may ask for this: it edits alerts and adds the alerts overlay to its scenes.
pub const ALERTS_EDIT: (&str, &str) = (
    "alerts:edit",
    "Change your alerts, send test alerts and make your alerts overlay link",
);
const MAX_APPS: i64 = 10;
const ACCESS_SECONDS: i64 = 3600;
const REFRESH_DAYS: i32 = 60;

/// A redirect URI an app may register: HTTPS, or `http://127.0.0.1` (any port) for desktop apps.
fn check_redirect(uri: &str) -> Option<String> {
    let parsed = url::Url::parse(uri.trim()).ok()?;
    let ok = match parsed.scheme() {
        "https" => parsed.host_str().is_some_and(|h| h != "localhost"),
        "http" => parsed.host_str() == Some("127.0.0.1"),
        _ => false,
    };
    (ok && parsed.fragment().is_none()
        && parsed.username().is_empty()
        && parsed.password().is_none())
    .then(|| parsed.to_string())
}
/// Whether a requested redirect matches a registered one (loopback matches on any port, RFC 8252).
fn redirect_matches(registered: &[String], asked: &str) -> bool {
    let Ok(asked) = url::Url::parse(asked) else {
        return false;
    };
    registered
        .iter()
        .filter_map(|r| url::Url::parse(r).ok())
        .any(|mut r| {
            if r.host_str() == Some("127.0.0.1") && asked.host_str() == Some("127.0.0.1") {
                let _ = r.set_port(asked.port());
            }
            r == asked
        })
}
/// Requested scopes, deduplicated; None when one is unknown, or `stream:key` unless `desktop`.
fn parse_scopes(scope: &str, desktop: bool) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for s in scope.split_whitespace() {
        if !(SCOPES.iter().any(|(k, _)| *k == s)
            || desktop && [STREAM_KEY.0, VIEWER_ACT.0, CLIPS_UPLOAD.0, ALERTS_EDIT.0].contains(&s))
        {
            return None;
        }
        if !out.iter().any(|o| o == s) {
            out.push(s.to_string());
        }
    }
    Some(out)
}
fn challenge_of(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

// ---- Developer apps (Settings → Developer) ----

pub(crate) async fn developer(app: &App, jar: &CookieJar) -> Res<auth::User> {
    let (tx, user, session) = auth::session(app, jar, false).await?;
    tx.commit().await?;
    auth::authorize_streaming(&user, &session).map_err(|_| {
        Fail::denied("Developer apps need a verified email and two-factor sign-in.")
    })?;
    Ok(user)
}
/// An app icon's sizes (the avatar sizes), or null.
fn icon_json(app: &App, key: Option<&str>) -> Value {
    key.map_or(Value::Null, |k| profiles::avatar_json(app, Some(k)))
}
/// Turns each row's stored `icon` key into its sizes.
fn icons(app: &App, rows: &mut [Value]) {
    for row in rows {
        row["icon"] = icon_json(app, row["icon"].as_str());
    }
}
/// POST /api/me/apps/{id}/icon: a square icon through the image pipeline (fingerprinted and
/// covered by Take It Down, like avatars).
async fn upload_icon(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    multipart: axum::extract::Multipart,
) -> Res<Json<Value>> {
    let user = developer(&app, &jar).await?;
    if !app.config.media.storage.available() {
        return Err(Fail::unavailable("Uploads aren't available yet."));
    }
    let (bytes, crop, _) = crate::media::read_upload(multipart, crate::media::Kind::Avatar).await?;
    profiles::rate(&app, format!("image-upload:{}", user.id), 20, 3600).await?;
    let processed = crate::media::process_async(bytes, crate::media::Kind::Avatar, crop).await?;
    crate::media::store(&app, &processed).await?;
    let mut tx = app.db.begin().await?;
    let old: Option<Option<String>> =
        sqlx::query_scalar("SELECT icon_key FROM dev_apps WHERE id=$1 AND owner_id=$2 FOR UPDATE")
            .bind(&id)
            .bind(&user.id)
            .fetch_optional(&mut *tx)
            .await?;
    let old = old.ok_or_else(Fail::missing)?;
    crate::media::record(&mut tx, &user.id, crate::media::Kind::Avatar, &processed).await?;
    sqlx::query("UPDATE dev_apps SET icon_key=$2 WHERE id=$1")
        .bind(&id)
        .bind(&processed.stored)
        .execute(&mut *tx)
        .await?;
    crate::media::queue_delete(&mut tx, old.as_deref(), Some(&processed.stored)).await?;
    tx.commit().await?;
    my_apps(&app, &user.id).await
}
/// DELETE /api/me/apps/{id}/icon
async fn remove_icon(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let user = developer(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    let old: Option<Option<String>> =
        sqlx::query_scalar("SELECT icon_key FROM dev_apps WHERE id=$1 AND owner_id=$2 FOR UPDATE")
            .bind(&id)
            .bind(&user.id)
            .fetch_optional(&mut *tx)
            .await?;
    let old = old.ok_or_else(Fail::missing)?;
    sqlx::query("UPDATE dev_apps SET icon_key=NULL WHERE id=$1")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    crate::media::queue_delete(&mut tx, old.as_deref(), None).await?;
    tx.commit().await?;
    my_apps(&app, &user.id).await
}
async fn my_apps(app: &App, owner: &str) -> Res<Json<Value>> {
    let mut apps: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('client_id',id,'name',name,'icon',icon_key,'redirect_uris',redirect_uris,'confidential',secret_hash IS NOT NULL,'suspended',suspended_at IS NOT NULL,'created_at',created_at,
            'users',(SELECT count(*) FROM oauth_grants g WHERE g.app_id=a.id AND g.revoked_at IS NULL)) FROM dev_apps a WHERE owner_id=$1 ORDER BY created_at")
        .bind(owner).fetch_all(&app.db).await?;
    icons(app, &mut apps);
    Ok(Json(json!({"apps": apps, "max": MAX_APPS})))
}
/// GET /api/me/apps
async fn list_apps(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    my_apps(&app, &user.id).await
}
#[derive(Deserialize)]
pub struct NewApp {
    name: String,
    redirect_uris: Vec<String>,
    #[serde(default)]
    confidential: bool,
}
fn clean_app(name: &str, uris: &[String]) -> Res<(String, Vec<String>)> {
    let name = name.trim();
    if !(1..=40).contains(&name.chars().count()) {
        return Err(Fail::field("name", "Name your app (1–40 characters)."));
    }
    if uris.is_empty() || uris.len() > 10 {
        return Err(Fail::field("redirect_uris", "Add 1–10 redirect URIs."));
    }
    let uris: Option<Vec<String>> = uris.iter().map(|u| check_redirect(u)).collect();
    let uris = uris.ok_or_else(|| {
        Fail::field(
            "redirect_uris",
            "Redirect URIs must be https://, or http://127.0.0.1 for desktop apps.",
        )
    })?;
    Ok((name.to_string(), uris))
}
/// POST /api/me/apps: registers an app; a confidential (server) app's secret is shown once.
async fn create_app(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<NewApp>,
) -> Res<Json<Value>> {
    let user = developer(&app, &jar).await?;
    let (name, uris) = clean_app(&input.name, &input.redirect_uris)?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM dev_apps WHERE owner_id=$1")
        .bind(&user.id)
        .fetch_one(&app.db)
        .await?;
    if count >= MAX_APPS {
        return Err(Fail::bad("You can register up to 10 apps."));
    }
    let id = format!("sv_{}", &sec::token()[..24]);
    let secret = input.confidential.then(|| format!("svs_{}", sec::token()));
    sqlx::query(
        "INSERT INTO dev_apps(id,owner_id,name,redirect_uris,secret_hash) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(&id)
    .bind(&user.id)
    .bind(&name)
    .bind(&uris)
    .bind(secret.as_deref().map(sec::digest))
    .execute(&app.db)
    .await?;
    let Json(mut view) = my_apps(&app, &user.id).await?;
    view["created"] = json!({"client_id": id, "client_secret": secret});
    Ok(Json(view))
}
#[derive(Deserialize)]
pub struct ChangeApp {
    name: String,
    redirect_uris: Vec<String>,
}
/// PATCH /api/me/apps/{id}
async fn change_app(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    Json(input): Json<ChangeApp>,
) -> Res<Json<Value>> {
    let user = developer(&app, &jar).await?;
    let (name, uris) = clean_app(&input.name, &input.redirect_uris)?;
    let changed =
        sqlx::query("UPDATE dev_apps SET name=$3,redirect_uris=$4 WHERE id=$1 AND owner_id=$2")
            .bind(&id)
            .bind(&user.id)
            .bind(&name)
            .bind(&uris)
            .execute(&app.db)
            .await?;
    if changed.rows_affected() == 0 {
        return Err(Fail::missing());
    }
    my_apps(&app, &user.id).await
}
/// POST /api/me/apps/{id}/secret: a new client secret (shown once); the old one stops working.
async fn rotate_secret(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let user = developer(&app, &jar).await?;
    let secret = format!("svs_{}", sec::token());
    let changed = sqlx::query("UPDATE dev_apps SET secret_hash=$3 WHERE id=$1 AND owner_id=$2")
        .bind(&id)
        .bind(&user.id)
        .bind(sec::digest(&secret))
        .execute(&app.db)
        .await?;
    if changed.rows_affected() == 0 {
        return Err(Fail::missing());
    }
    Ok(Json(json!({"client_id": id, "client_secret": secret})))
}
/// DELETE /api/me/apps/{id}: deletes the app and every grant and token it held.
async fn delete_app(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    let owned: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM dev_apps WHERE id=$1 AND owner_id=$2)")
            .bind(&id)
            .bind(&user.id)
            .fetch_one(&mut *tx)
            .await?;
    if owned {
        // Its catalog listing goes with it, and the listing's images are queued for deletion.
        crate::catalog::forget(&mut tx, &id).await?;
    }
    sqlx::query("DELETE FROM dev_apps WHERE id=$1 AND owner_id=$2")
        .bind(&id)
        .bind(&user.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    my_apps(&app, &user.id).await
}

// ---- Consent (the /oauth/authorize page) ----

#[derive(Deserialize, Clone)]
pub struct Authorize {
    client_id: String,
    redirect_uri: String,
    #[serde(default)]
    response_type: String,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    code_challenge: String,
    #[serde(default)]
    code_challenge_method: String,
    #[serde(default)]
    approve: bool,
    /// "May set my board", ticked on the consent screen.
    #[serde(default)]
    may_define: bool,
}
/// Whether an approval makes the app a CrowdSync game connection, which is what the "May set my
/// board" tick box is for (S.V.E.R Desktop connects as the bridge, which can't set a board).
fn is_game(client: &str, scopes: &[String]) -> bool {
    client != DESKTOP_APP && scopes.iter().any(|s| s == "board:control")
}
/// The person's grant for an app, made or updated by an approval. "May set my board" is the
/// choice on that approval; leaving it off also brings the streamer's board back if this app's
/// board is live.
async fn grant(
    app: &App,
    client: &str,
    user: &str,
    scopes: &[String],
    may_define: bool,
) -> Res<String> {
    let id: String = sqlx::query_scalar("INSERT INTO oauth_grants(id,app_id,user_id,scopes,may_define) VALUES($1,$2,$3,$4,$5) ON CONFLICT(app_id,user_id) WHERE revoked_at IS NULL DO UPDATE SET scopes=EXCLUDED.scopes,may_define=EXCLUDED.may_define RETURNING id")
        .bind(profiles::new_id()).bind(client).bind(user).bind(scopes).bind(may_define).fetch_one(&app.db).await?;
    if !may_define {
        crate::boards::lost_permission(app, user, client).await?;
    }
    Ok(id)
}
type Request = (String, Option<String>, Vec<String>, String);
/// Validates an authorization request: (app name, owner, scopes, redirect).
async fn request(app: &App, q: &Authorize) -> Res<Request> {
    let found: Option<(String, Option<String>, Vec<String>)> = sqlx::query_as("SELECT a.name,u.username,a.redirect_uris FROM dev_apps a LEFT JOIN users u ON u.id=a.owner_id WHERE a.id=$1 AND a.suspended_at IS NULL")
        .bind(&q.client_id).fetch_optional(&app.db).await?;
    let (name, owner, uris) = found.ok_or_else(|| Fail::bad("That app isn't available."))?;
    if !redirect_matches(&uris, &q.redirect_uri) {
        return Err(Fail::bad("That app's redirect address isn't registered."));
    }
    if q.response_type != "code"
        || q.code_challenge_method != "S256"
        || !(43..=128).contains(&q.code_challenge.len())
    {
        return Err(Fail::bad(
            "The app must use the authorization code flow with PKCE (S256).",
        ));
    }
    let scopes = parse_scopes(&q.scope, false)
        .ok_or_else(|| Fail::bad("The app asked for a permission S.V.E.R doesn't offer."))?;
    Ok((name, owner, scopes, q.redirect_uri.clone()))
}
/// GET /api/oauth/authorize: what the consent screen shows.
async fn consent(
    State(app): State<App>,
    jar: CookieJar,
    Query(q): Query<Authorize>,
) -> Res<Json<Value>> {
    profiles::signed_in(&app, &jar).await?;
    let (name, owner, scopes, _) = request(&app, &q).await?;
    let icon: Option<String> = sqlx::query_scalar("SELECT icon_key FROM dev_apps WHERE id=$1")
        .bind(&q.client_id)
        .fetch_one(&app.db)
        .await?;
    let described: Vec<Value> = scopes
        .iter()
        .map(|s| {
            let text = SCOPES.iter().find(|(k, _)| k == s).map_or("", |x| x.1);
            json!({"scope": s, "text": text})
        })
        .collect();
    Ok(Json(
        json!({"app": {"name": name, "owner": owner, "icon": icon_json(&app, icon.as_deref())}, "scopes": described, "game": is_game(&q.client_id, &scopes)}),
    ))
}
/// POST /api/oauth/authorize: the person approves or refuses; returns where to send the browser.
async fn decide(
    State(app): State<App>,
    jar: CookieJar,
    Json(q): Json<Authorize>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let (_, _, scopes, redirect) = request(&app, &q).await?;
    let mut target = url::Url::parse(&redirect).map_err(|_| Fail::bad("Invalid redirect."))?;
    if q.approve {
        let code = sec::token();
        sqlx::query("INSERT INTO oauth_codes(code_hash,app_id,user_id,scopes,redirect_uri,challenge,may_define,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,now()+interval '10 minutes')")
            .bind(sec::digest(&code)).bind(&q.client_id).bind(&user.id).bind(&scopes).bind(&redirect).bind(&q.code_challenge)
            .bind(q.may_define && is_game(&q.client_id, &scopes))
            .execute(&app.db).await?;
        target.query_pairs_mut().append_pair("code", &code);
    } else {
        target
            .query_pairs_mut()
            .append_pair("error", "access_denied");
    }
    if let Some(state) = q.state.as_deref() {
        target.query_pairs_mut().append_pair("state", state);
    }
    Ok(Json(json!({"redirect": target.to_string()})))
}

// ---- Token, refresh and revoke (no cookies; client credentials and PKCE) ----

#[derive(Deserialize)]
pub struct TokenRequest {
    grant_type: String,
    client_id: String,
    #[serde(default)]
    client_secret: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    redirect_uri: Option<String>,
    #[serde(default)]
    code_verifier: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    device_code: Option<String>,
}
/// Issues an access and a refresh token under a grant.
async fn issue(app: &App, grant: &str, scopes: &[String]) -> Res<Value> {
    let access = format!("sva_{}", sec::token());
    let refresh = format!("svr_{}", sec::token());
    sqlx::query("INSERT INTO oauth_tokens(token_hash,grant_id,kind,expires_at,scopes) VALUES($1,$3,'access',now()+make_interval(secs=>$4),$6),($2,$3,'refresh',now()+make_interval(days=>$5),$6)")
        .bind(sec::digest(&access)).bind(sec::digest(&refresh)).bind(grant).bind(ACCESS_SECONDS as f64).bind(REFRESH_DAYS).bind(scopes)
        .execute(&app.db).await?;
    Ok(
        json!({"access_token": access, "token_type": "Bearer", "expires_in": ACCESS_SECONDS, "refresh_token": refresh, "scope": scopes.join(" ")}),
    )
}
/// POST /api/oauth/token (form-encoded, as OAuth clients send it).
async fn token(
    State(app): State<App>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Form(input): Form<TokenRequest>,
) -> Response {
    let ip = sec::network(sec::client_ip(&app, peer, &headers));
    match exchange(&app, ip, input).await {
        Ok(Ok(body)) => (StatusCode::OK, Json(body)).into_response(),
        Ok(Err((code, why))) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": code, "error_description": why})),
        )
            .into_response(),
        Err(error) => error.into_response(),
    }
}
type Outcome = Result<Value, (&'static str, &'static str)>;
/// A device poll: (fresh, polled too soon, decision, approver, scopes, "May set my board").
type Polled = (
    bool,
    bool,
    Option<String>,
    Option<String>,
    Vec<String>,
    bool,
);
type Refresh = (
    String,
    Option<chrono::DateTime<chrono::Utc>>,
    bool,
    bool,
    Vec<String>,
);
async fn exchange(app: &App, ip: std::net::IpAddr, input: TokenRequest) -> Res<Outcome> {
    // Per app and address: the client ID is public, so a budget keyed on it alone would let
    // anyone use up another app's. The digest keeps an oversized ID out of the key.
    profiles::rate(
        app,
        format!("oauth-token:{}:{ip}", sec::digest(&input.client_id)),
        120,
        60,
    )
    .await?;
    let client: Option<(Option<String>, bool)> =
        sqlx::query_as("SELECT secret_hash,suspended_at IS NOT NULL FROM dev_apps WHERE id=$1")
            .bind(&input.client_id)
            .fetch_optional(&app.db)
            .await?;
    let Some((secret_hash, suspended)) = client else {
        return Ok(Err(("invalid_client", "Unknown client.")));
    };
    if suspended {
        return Ok(Err(("invalid_client", "This app is suspended.")));
    }
    if let Some(hash) = secret_hash
        && input.client_secret.as_deref().map(sec::digest).as_deref() != Some(hash.as_str())
    {
        return Ok(Err(("invalid_client", "The client secret is wrong.")));
    }
    match input.grant_type.as_str() {
        "authorization_code" => {
            let code = input.code.unwrap_or_default();
            let found: Option<(String, Vec<String>, String, String, bool, bool)> = sqlx::query_as("DELETE FROM oauth_codes WHERE code_hash=$1 AND app_id=$2 RETURNING user_id,scopes,redirect_uri,challenge,expires_at>now(),may_define")
                .bind(sec::digest(&code)).bind(&input.client_id).fetch_optional(&app.db).await?;
            let Some((user, scopes, redirect, challenge, fresh, may_define)) = found else {
                return Ok(Err((
                    "invalid_grant",
                    "That code is invalid or was already used.",
                )));
            };
            if !fresh || input.redirect_uri.as_deref() != Some(redirect.as_str()) {
                return Ok(Err((
                    "invalid_grant",
                    "The code expired or the redirect URI doesn't match.",
                )));
            }
            if input.code_verifier.as_deref().map(challenge_of).as_deref()
                != Some(challenge.as_str())
            {
                return Ok(Err((
                    "invalid_grant",
                    "The PKCE code verifier doesn't match.",
                )));
            }
            let grant = grant(app, &input.client_id, &user, &scopes, may_define).await?;
            Ok(Ok(issue(app, &grant, &scopes).await?))
        }
        "refresh_token" => {
            let token = input.refresh_token.unwrap_or_default();
            let found: Option<Refresh> = sqlx::query_as("SELECT t.grant_id,t.used_at,t.expires_at>now(),g.revoked_at IS NULL,ARRAY(SELECT s FROM unnest(g.scopes) s WHERE t.scopes IS NULL OR s=ANY(t.scopes)) FROM oauth_tokens t JOIN oauth_grants g ON g.id=t.grant_id WHERE t.token_hash=$1 AND t.kind='refresh' AND g.app_id=$2")
                .bind(sec::digest(&token)).bind(&input.client_id).fetch_optional(&app.db).await?;
            let Some((grant, used, fresh, live, scopes)) = found else {
                return Ok(Err(("invalid_grant", "That refresh token is invalid.")));
            };
            if used.is_some() {
                // A spent refresh token came back: someone else may hold it. End the whole grant.
                sqlx::query(
                    "UPDATE oauth_grants SET revoked_at=now() WHERE id=$1 AND revoked_at IS NULL",
                )
                .bind(&grant)
                .execute(&app.db)
                .await?;
                return Ok(Err((
                    "invalid_grant",
                    "That refresh token was already used; access was revoked.",
                )));
            }
            if !fresh || !live {
                return Ok(Err((
                    "invalid_grant",
                    "That refresh token expired or was revoked.",
                )));
            }
            let spent = sqlx::query(
                "UPDATE oauth_tokens SET used_at=now() WHERE token_hash=$1 AND used_at IS NULL",
            )
            .bind(sec::digest(&token))
            .execute(&app.db)
            .await?;
            if spent.rows_affected() == 0 {
                return Ok(Err((
                    "invalid_grant",
                    "That refresh token was already used.",
                )));
            }
            Ok(Ok(issue(app, &grant, &scopes).await?))
        }
        "urn:ietf:params:oauth:grant-type:device_code" => {
            let device = sec::digest(input.device_code.as_deref().unwrap_or_default());
            let found: Option<Polled> = sqlx::query_as("UPDATE oauth_devices d SET last_poll_at=now() FROM (SELECT device_hash,last_poll_at AS previous FROM oauth_devices WHERE device_hash=$1 AND app_id=$2) p
                WHERE d.device_hash=p.device_hash RETURNING d.expires_at>now(),coalesce(p.previous>now()-interval '5 seconds',false),d.decision,d.user_id,d.scopes,d.may_define")
                .bind(&device).bind(&input.client_id).fetch_optional(&app.db).await?;
            let Some((fresh, too_soon, decision, user, scopes, may_define)) = found else {
                return Ok(Err(("invalid_grant", "Unknown device code.")));
            };
            if !fresh {
                return Ok(Err(("expired_token", "The code expired; start again.")));
            }
            match (decision.as_deref(), user) {
                (Some("approved"), Some(user)) => {
                    // Used once: the device code is gone after the tokens are issued.
                    let taken = sqlx::query("DELETE FROM oauth_devices WHERE device_hash=$1")
                        .bind(&device)
                        .execute(&app.db)
                        .await?;
                    if taken.rows_affected() == 0 {
                        return Ok(Err(("invalid_grant", "That code was already used.")));
                    }
                    let grant = grant(app, &input.client_id, &user, &scopes, may_define).await?;
                    Ok(Ok(issue(app, &grant, &scopes).await?))
                }
                (Some(_), _) => {
                    sqlx::query("DELETE FROM oauth_devices WHERE device_hash=$1")
                        .bind(&device)
                        .execute(&app.db)
                        .await?;
                    Ok(Err(("access_denied", "The person refused.")))
                }
                _ if too_soon => Ok(Err(("slow_down", "Poll at most every 5 seconds."))),
                _ => Ok(Err((
                    "authorization_pending",
                    "Waiting for approval at sver.tv/go.",
                ))),
            }
        }
        _ => Ok(Err((
            "unsupported_grant_type",
            "Use authorization_code or refresh_token.",
        ))),
    }
}
#[derive(Deserialize)]
pub struct RevokeRequest {
    token: String,
    client_id: String,
}
/// POST /api/oauth/revoke (RFC 7009): ends the grant the token belongs to. Always 200.
async fn revoke(State(app): State<App>, Form(input): Form<RevokeRequest>) -> Res<Json<Value>> {
    sqlx::query("UPDATE oauth_grants g SET revoked_at=now() FROM oauth_tokens t WHERE t.token_hash=$1 AND t.grant_id=g.id AND g.app_id=$2 AND g.revoked_at IS NULL")
        .bind(sec::digest(&input.token)).bind(&input.client_id).execute(&app.db).await?;
    Ok(Json(json!({})))
}

// ---- Device sign-in at sver.tv/go (RFC 8628) ----

/// No vowels (no words) and no lookalikes (0/O, 1/I/L).
const CODE_ALPHABET: &[u8] = b"BCDFGHJKMNPQRSTVWXZ23456789";
fn user_code() -> String {
    let mut bits = uuid::Uuid::new_v4().as_u128();
    (0..6)
        .map(|_| {
            let c = CODE_ALPHABET[(bits % CODE_ALPHABET.len() as u128) as usize] as char;
            bits /= CODE_ALPHABET.len() as u128;
            c
        })
        .collect()
}
/// "abc-def", "ABC DEF" and "ABCDEF" are the same code.
fn normalize(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}
#[derive(Deserialize)]
pub struct DeviceRequest {
    client_id: String,
    #[serde(default)]
    scope: String,
}
/// POST /api/oauth/device: a desktop, TV or console app asks for a code to show.
async fn device(
    State(app): State<App>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Form(input): Form<DeviceRequest>,
) -> Response {
    let ip = sec::client_ip(&app, peer, &headers);
    if let Err(error) =
        profiles::rate(&app, format!("oauth-device:{}", sec::network(ip)), 20, 3600).await
    {
        return error.into_response();
    }
    let known: Result<bool, sqlx::Error> = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM dev_apps WHERE id=$1 AND suspended_at IS NULL)",
    )
    .bind(&input.client_id)
    .fetch_one(&app.db)
    .await;
    if !known.unwrap_or(false) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_client"})),
        )
            .into_response();
    }
    let desktop = input.client_id == DESKTOP_APP;
    let Some(scopes) = parse_scopes(&input.scope, desktop) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_scope"})),
        )
            .into_response();
    };
    let device = format!("svd_{}", sec::token());
    let code = user_code();
    let network = app.config.networks.describe(ip);
    let saved = sqlx::query("INSERT INTO oauth_devices(device_hash,user_code,app_id,scopes,network,expires_at) VALUES($1,$2,$3,$4,$5,now()+interval '10 minutes')")
        .bind(sec::digest(&device)).bind(&code).bind(&input.client_id).bind(&scopes).bind(&network)
        .execute(&app.db).await;
    if saved.is_err() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "temporarily_unavailable"})),
        )
            .into_response();
    }
    let shown = format!("{}-{}", &code[..3], &code[3..]);
    let page = format!("{}/go", app.config.origin);
    Json(json!({"device_code": device, "user_code": shown, "verification_uri": page, "verification_uri_complete": format!("{page}?code={shown}"), "expires_in": 600, "interval": 5})).into_response()
}
type Pending = (
    String,
    Option<String>,
    Vec<String>,
    Option<String>,
    Option<String>,
    String,
);
async fn pending(app: &App, code: &str) -> Res<Pending> {
    let found: Option<Pending> = sqlx::query_as("SELECT a.name,u.username,d.scopes,d.network,a.icon_key,a.id FROM oauth_devices d JOIN dev_apps a ON a.id=d.app_id AND a.suspended_at IS NULL LEFT JOIN users u ON u.id=a.owner_id
        WHERE d.user_code=$1 AND d.expires_at>now() AND d.decision IS NULL")
        .bind(normalize(code)).fetch_optional(&app.db).await?;
    found.ok_or_else(|| {
        Fail::bad("That code is wrong or has expired. Check the code on your device.")
    })
}
/// GET /api/oauth/device/{code}: what /go shows before the person approves.
async fn device_lookup(
    State(app): State<App>,
    jar: CookieJar,
    Path(code): Path<String>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::rate(&app, format!("oauth-go:{}", user.id), 20, 600).await?;
    let (name, owner, scopes, network, icon, client) = pending(&app, &code).await?;
    let described: Vec<Value> = scopes
        .iter()
        .map(|s| json!({"scope": s, "text": SCOPES.iter().chain([&STREAM_KEY, &VIEWER_ACT, &CLIPS_UPLOAD, &ALERTS_EDIT]).find(|(k, _)| k == s).map_or("", |x| x.1)}))
        .collect();
    Ok(Json(
        json!({"app": {"name": name, "owner": owner, "icon": icon_json(&app, icon.as_deref())}, "scopes": described, "network": network, "game": is_game(&client, &scopes)}),
    ))
}
#[derive(Deserialize)]
pub struct DeviceDecision {
    approve: bool,
    /// "May set my board", ticked on the approval screen.
    #[serde(default)]
    may_define: bool,
}
/// POST /api/oauth/device/{code}: approve or refuse; the device then gets its tokens (or not).
async fn device_decide(
    State(app): State<App>,
    jar: CookieJar,
    Path(code): Path<String>,
    Json(input): Json<DeviceDecision>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::rate(&app, format!("oauth-go:{}", user.id), 20, 600).await?;
    let (_, _, scopes, _, _, client) = pending(&app, &code).await?;
    // Handing out the stream key needs what Studio needs: a verified email and two-factor sign-in.
    if input.approve && scopes.iter().any(|s| s == STREAM_KEY.0) {
        let (tx, user, session) = auth::session(&app, &jar, false).await?;
        tx.commit().await?;
        auth::authorize_streaming(&user, &session)?;
    }
    sqlx::query("UPDATE oauth_devices SET user_id=$2,decision=$3,may_define=$4 WHERE user_code=$1 AND decision IS NULL AND expires_at>now()")
        .bind(normalize(&code)).bind(&user.id).bind(if input.approve { "approved" } else { "denied" })
        .bind(input.approve && input.may_define && is_game(&client, &scopes))
        .execute(&app.db).await?;
    Ok(Json(json!({"approved": input.approve})))
}

// ---- Bearer access for the API ----

fn unauthorized(message: &'static str) -> Fail {
    Fail::new(StatusCode::UNAUTHORIZED, message)
}
/// The calling app from `SVER-Client-Id` (required on every API call), and the person when a
/// bearer token is given; `scope` is required when set. Rate-limited per app and person.
/// Checks an app (and, with a token, the person and their granted scopes). Shared by the HTTP API
/// and the events socket, which passes them as query parameters.
pub async fn identify(
    app: &App,
    client: &str,
    token: Option<&str>,
) -> Res<Option<(String, Vec<String>)>> {
    let Some(token) = token else {
        let known: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM dev_apps WHERE id=$1 AND suspended_at IS NULL)",
        )
        .bind(client)
        .fetch_one(&app.db)
        .await?;
        return if known {
            Ok(None)
        } else {
            Err(unauthorized("Unknown or suspended app."))
        };
    };
    let found: Option<(String, String, Vec<String>)> = sqlx::query_as("UPDATE oauth_grants g SET last_used_at=now() FROM oauth_tokens t, dev_apps a
        WHERE t.token_hash=$1 AND t.kind='access' AND t.expires_at>now() AND g.id=t.grant_id AND g.revoked_at IS NULL AND a.id=g.app_id AND a.suspended_at IS NULL
        RETURNING g.user_id,g.app_id,ARRAY(SELECT s FROM unnest(g.scopes) s WHERE t.scopes IS NULL OR s=ANY(t.scopes))")
        .bind(sec::digest(token)).fetch_optional(&app.db).await?;
    let (user, app_id, scopes) =
        found.ok_or_else(|| unauthorized("That access token is invalid or expired."))?;
    if app_id != client {
        return Err(unauthorized("That token belongs to another app."));
    }
    Ok(Some((user, scopes)))
}
/// A person's permanent ID as one app sees them: the same after a rename, different in every app,
/// and never the internal ID. In chat events and `GET /api/v1/me`.
pub fn person_id(app: &App, client: &str, user: &str) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(&app.config.key).expect("HMAC accepts any key length");
    mac.update(format!("app-person:{client}:{user}").as_bytes());
    URL_SAFE_NO_PAD.encode(&mac.finalize().into_bytes()[..18])
}
/// Ends every app's access to a person's account; the tokens stop working at once.
pub async fn revoke_all(db: &mut sqlx::PgConnection, user: &str) -> Res<()> {
    sqlx::query("UPDATE oauth_grants SET revoked_at=now() WHERE user_id=$1 AND revoked_at IS NULL")
        .bind(user)
        .execute(&mut *db)
        .await?;
    // Approvals not yet exchanged would otherwise make a fresh grant afterwards.
    sqlx::query("DELETE FROM oauth_codes WHERE user_id=$1")
        .bind(user)
        .execute(&mut *db)
        .await?;
    sqlx::query("DELETE FROM oauth_devices WHERE user_id=$1")
        .bind(user)
        .execute(db)
        .await?;
    Ok(())
}
/// Whether a connection `identify` let in may stay open. Like the integration gateway it follows
/// the grant, not the hour-long access token: it ends once the grant is removed or the app suspended.
pub async fn connected(app: &App, client: &str, user: Option<&str>) -> Res<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM dev_apps a WHERE a.id=$1 AND a.suspended_at IS NULL
        AND ($2::text IS NULL OR EXISTS(SELECT 1 FROM oauth_grants g WHERE g.app_id=a.id AND g.user_id=$2 AND g.revoked_at IS NULL)))")
        .bind(client).bind(user).fetch_one(&app.db).await?)
}
/// `ip` is the requester's address (security::client_ip), for calls that allow no token (`scope`
/// None): the client ID is public, so the token-less budget is per app and address.
pub async fn caller(
    app: &App,
    headers: &HeaderMap,
    scope: Option<&str>,
    ip: Option<std::net::IpAddr>,
) -> Res<(String, Option<String>)> {
    let client = headers
        .get("sver-client-id")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| unauthorized("Send your app's SVER-Client-Id header."))?
        .to_string();
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let user = match identify(app, &client, token).await? {
        Some((user, scopes)) => {
            if scope.is_some_and(|s| !scopes.iter().any(|g| g == s)) {
                return Err(Fail::denied(
                    "This token doesn't have the permission for that.",
                ));
            }
            Some(user)
        }
        None if scope.is_some() => return Err(unauthorized("This call needs an access token.")),
        None => None,
    };
    // Per app and person; without a token, per app and address (the client ID is public, so one
    // requester mustn't spend an app's whole anonymous budget), as in events::socket.
    let key = match (&user, ip) {
        (None, Some(ip)) => format!("api:{client}:-:{}", sec::network(ip)),
        _ => format!("api:{client}:{}", user.as_deref().unwrap_or("-")),
    };
    let reserved = sec::reserve(app, vec![key.clone()], API_LIMIT, 60).await?;
    // The budget left, for the RateLimit-* headers (`rate_headers`).
    let used: i32 = sqlx::query_scalar("SELECT count FROM rate_limits WHERE key=$1")
        .bind(&key)
        .fetch_optional(&app.db)
        .await?
        .unwrap_or(1);
    let reset = reserved.first().map_or(60, |(_, at)| {
        (*at - chrono::Utc::now()).num_seconds().max(0)
    });
    let _ = BUDGET.try_with(|b| b.set(Some((API_LIMIT, (API_LIMIT - used).max(0), reset))));
    Ok((client, user))
}

/// Calls a minute per app and person.
const API_LIMIT: i32 = 600;
tokio::task_local! {
    /// The calling app's budget for this request: (limit, remaining, seconds until reset).
    static BUDGET: std::cell::Cell<Option<(i32, i32, i64)>>;
}
/// Adds `RateLimit-Limit`, `RateLimit-Remaining` and `RateLimit-Reset` to responses for calls an
/// app made with its client ID (docs/DEVELOPER_PLATFORM.md §1).
pub async fn rate_headers(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    BUDGET
        .scope(std::cell::Cell::new(None), async move {
            let mut response = next.run(request).await;
            if let Some((limit, remaining, reset)) = BUDGET.with(|b| b.get()) {
                let headers = response.headers_mut();
                for (name, value) in [
                    ("ratelimit-limit", limit as i64),
                    ("ratelimit-remaining", remaining as i64),
                    ("ratelimit-reset", reset),
                ] {
                    headers.insert(name, value.into());
                }
            }
            response
        })
        .await
}
/// A person who can act through an app: not deleted, held or banned.
pub async fn person(app: &App, id: &str) -> Res<Option<auth::User>> {
    Ok(sqlx::query_as("SELECT * FROM users u WHERE id=$1 AND deleted_at IS NULL AND NOT legacy_deletion_hold
        AND NOT EXISTS(SELECT 1 FROM account_bans b WHERE b.user_id=u.id AND b.status='ACTIVE' AND (b.until IS NULL OR b.until>now()))")
        .bind(id).fetch_optional(&app.db).await?)
}
/// The person acting on a page or app-callable endpoint: an app with their bearer token,
/// `SVER-Client-Id` and `scope`, or else the signed-in person. A request with a bearer token never
/// falls back to the cookie (lib.rs skips the origin check for app-callable paths only then).
pub async fn actor(
    app: &App,
    headers: &HeaderMap,
    jar: &CookieJar,
    scope: &str,
) -> Res<auth::User> {
    if !headers.contains_key("authorization") {
        return profiles::signed_in(app, jar).await;
    }
    let (_, user) = caller(app, headers, Some(scope), None).await?;
    let id = user.ok_or_else(Fail::missing)?;
    person(app, &id)
        .await?
        .ok_or_else(|| Fail::denied("This account can't do that right now."))
}
/// The viewer: S.V.E.R Desktop's token with `viewer:act`, or else the signed-in person.
pub async fn viewer(app: &App, headers: &HeaderMap, jar: &CookieJar) -> Res<auth::User> {
    actor(app, headers, jar, VIEWER_ACT.0).await
}
/// GET /api/v1/me (user:read). `id` is the author ID the app sees on their chat messages.
async fn v1_me(State(app): State<App>, headers: HeaderMap) -> Res<Json<Value>> {
    let (client, user) = caller(&app, &headers, Some("user:read"), None).await?;
    let user = user.ok_or_else(Fail::missing)?;
    let mut me: Value = sqlx::query_scalar("SELECT jsonb_build_object('username',c.username,'display_name',c.display_name,'faction',(SELECT faction FROM faction_members WHERE user_id=c.id)) FROM channel_users c WHERE c.id=$1")
        .bind(&user).fetch_one(&app.db).await?;
    me["id"] = json!(person_id(&app, &client, &user));
    Ok(Json(me))
}
/// GET /api/v1/channels/{name}: a channel's public information (client ID only).
async fn v1_channel(
    State(app): State<App>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Res<Json<Value>> {
    caller(
        &app,
        &headers,
        None,
        Some(sec::client_ip(&app, peer, &headers)),
    )
    .await?;
    let channel: Option<Value> = sqlx::query_scalar("SELECT jsonb_build_object('username',c.username,'display_name',c.display_name,'faction',(SELECT faction FROM faction_members WHERE user_id=c.id),
            'live',EXISTS(SELECT 1 FROM broadcasts b WHERE b.owner_id=c.id AND b.state IN ('LIVE','RECONNECTING')),
            'title',s.title,'category',k.name,'category_id',s.category_id,'revision',s.revision,'followers',(SELECT count(*) FROM follows WHERE following_id=c.id AND counted_at IS NOT NULL))
        FROM channel_users c LEFT JOIN stream_settings s ON s.owner_id=c.id LEFT JOIN stream_categories k ON k.id=s.category_id
        WHERE lower(c.username)=lower($1) AND c.eligible")
        .bind(&name).fetch_optional(&app.db).await?;
    Ok(Json(channel.ok_or_else(Fail::missing)?))
}

// ---- Connected apps (Settings → Connections) and staff ----

/// GET /api/me/connections
async fn connections(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut rows: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',g.id,'app',a.name,'icon',a.icon_key,'owner',u.username,'scopes',g.scopes,'created_at',g.created_at,'last_used_at',g.last_used_at,
            'game',a.id<>$2 AND 'board:control'=ANY(g.scopes),'may_define',g.may_define)
        FROM oauth_grants g JOIN dev_apps a ON a.id=g.app_id LEFT JOIN users u ON u.id=a.owner_id WHERE g.user_id=$1 AND g.revoked_at IS NULL ORDER BY g.created_at DESC")
        .bind(&user.id).bind(DESKTOP_APP).fetch_all(&app.db).await?;
    icons(&app, &mut rows);
    Ok(Json(json!({"connections": rows})))
}
/// DELETE /api/me/connections/{id}: revokes an app's access; its tokens stop working at once.
async fn disconnect(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    sqlx::query(
        "UPDATE oauth_grants SET revoked_at=now() WHERE id=$1 AND user_id=$2 AND revoked_at IS NULL",
    )
    .bind(&id)
    .bind(&user.id)
    .execute(&app.db)
    .await?;
    connections(State(app), jar).await
}
#[derive(Deserialize)]
pub struct Allow {
    may_define: bool,
}
/// PUT /api/me/connections/{id}: "May set my board" for an app that connects to the board as a
/// game (docs/CROWDSYNC.md "Game-defined boards"). Off by default.
async fn allow(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    Json(input): Json<Allow>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let client: Option<String> = sqlx::query_scalar("UPDATE oauth_grants SET may_define=$3 WHERE id=$1 AND user_id=$2 AND revoked_at IS NULL AND 'board:control'=ANY(scopes) RETURNING app_id")
        .bind(&id)
        .bind(&user.id)
        .bind(input.may_define)
        .fetch_optional(&app.db)
        .await?;
    let client = client.ok_or_else(Fail::missing)?;
    if !input.may_define {
        crate::boards::lost_permission(&app, &user.id, &client).await?;
    }
    connections(State(app), jar).await
}
/// GET /api/admin/apps: every app, for staff.
async fn staff_apps(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    crate::safety::staff(&app, &jar).await?;
    let mut rows: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('client_id',a.id,'name',a.name,'icon',a.icon_key,'owner',u.username,'redirect_uris',a.redirect_uris,'suspended',a.suspended_at IS NOT NULL,'created_at',a.created_at,
            'users',(SELECT count(*) FROM oauth_grants g WHERE g.app_id=a.id AND g.revoked_at IS NULL))
        FROM dev_apps a LEFT JOIN users u ON u.id=a.owner_id ORDER BY a.created_at DESC LIMIT 500")
        .fetch_all(&app.db).await?;
    icons(&app, &mut rows);
    Ok(Json(json!({"apps": rows})))
}
#[derive(Deserialize)]
pub struct Suspend {
    suspended: bool,
}
/// POST /api/admin/apps/{id}/suspend: a suspended app's tokens and logins stop working.
async fn suspend(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    Json(input): Json<Suspend>,
) -> Res<Json<Value>> {
    let staff = crate::safety::staff_write(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE dev_apps SET suspended_at=CASE WHEN $2 THEN coalesce(suspended_at,now()) END WHERE id=$1")
        .bind(&id).bind(input.suspended).execute(&mut *tx).await?;
    let action = if input.suspended {
        "app_suspend"
    } else {
        "app_restore"
    };
    crate::safety::audit(
        &mut tx,
        Some(&staff.id),
        action,
        "dev_app",
        &id,
        &[],
        "Developer app",
        json!({}),
        false,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"suspended": input.suspended})))
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/me/apps", get(list_apps).post(create_app))
        .route(
            "/api/me/apps/{id}",
            axum::routing::patch(change_app).delete(delete_app),
        )
        .route("/api/me/apps/{id}/secret", post(rotate_secret))
        .route(
            "/api/me/apps/{id}/icon",
            post(upload_icon)
                .delete(remove_icon)
                .layer(axum::extract::DefaultBodyLimit::max(
                    crate::media::UPLOAD_LIMIT,
                )),
        )
        .route("/api/oauth/authorize", get(consent).post(decide))
        .route("/api/oauth/token", post(token))
        .route("/api/oauth/revoke", post(revoke))
        .route("/api/oauth/device", post(device))
        .route(
            "/api/oauth/device/{code}",
            get(device_lookup).post(device_decide),
        )
        .route("/api/v1/me", get(v1_me))
        .route("/api/v1/channels/{name}", get(v1_channel))
        .route("/api/me/connections", get(connections))
        .route("/api/me/connections/{id}", delete(disconnect).put(allow))
        .route("/api/admin/apps", get(staff_apps))
        .route("/api/admin/apps/{id}/suspend", post(suspend))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redirects_scopes_and_pkce() {
        assert!(check_redirect("https://example.com/cb").is_some());
        assert!(check_redirect("http://127.0.0.1:4000/cb").is_some());
        assert!(check_redirect("http://example.com/cb").is_none());
        assert!(check_redirect("https://localhost/cb").is_none());
        assert!(check_redirect("https://example.com/cb#x").is_none());
        let registered = vec![
            "http://127.0.0.1/cb".to_string(),
            "https://example.com/cb".to_string(),
        ];
        assert!(redirect_matches(&registered, "http://127.0.0.1:51234/cb"));
        assert!(!redirect_matches(&registered, "https://example.com/other"));
        assert_eq!(
            parse_scopes("user:read chat:read user:read", false),
            Some(vec!["user:read".into(), "chat:read".into()])
        );
        assert_eq!(parse_scopes("stream:key", false), None);
        assert_eq!(parse_scopes("viewer:act", false), None);
        assert_eq!(
            parse_scopes("user:read stream:key", true),
            Some(vec!["user:read".into(), "stream:key".into()])
        );
        let code = user_code();
        assert!(code.len() == 6 && code.bytes().all(|b| CODE_ALPHABET.contains(&b)));
        assert_eq!(normalize("bcd-fg h"), "BCDFGH");
        // RFC 7636 appendix B.
        assert_eq!(
            challenge_of("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}
