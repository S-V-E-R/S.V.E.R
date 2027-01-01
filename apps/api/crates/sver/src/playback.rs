//! Module 3 playback: public live state, playback URLs and heartbeat-based viewer counts.
use crate::{
    App,
    profiles::{self, Fail, Res},
    security as sec,
};
use axum::{
    Json, Router,
    extract::{ConnectInfo, Path, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use axum_extra::extract::cookie::CookieJar;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::net::SocketAddr;

/// Public playback bases. Each is optional; with neither, live state shows but nothing plays.
#[derive(Clone, Default)]
pub struct Config {
    /// HLS base including the SRS app (`https://media.example/rebuild`); serves `{base}/{id}.m3u8`.
    pub hls_url: Option<String>,
    /// SRS WHEP endpoint (`https://media.example/rtc/v1/whep`); `/?app=..&stream={id}` is appended.
    pub whep_url: Option<String>,
    /// CDN base in front of the HLS origin (`https://cdn.example/rebuild`); replaces `hls_url`.
    pub cdn_url: Option<String>,
    /// Bunny token authentication key; CDN URLs are signed for one stream's files.
    pub cdn_key: String,
    /// Shared secret the CDN sends to the origin as `X-Sver-Origin`; nginx refuses origin HLS
    /// without it, so the API's own probe (which reads `hls_url`) sends it too.
    pub origin_secret: Option<String>,
    /// Measured direct-WebRTC limits (viewers per broadcast, and across all broadcasts). Unset
    /// means no automatic switching; set privately from the load test (docs/LOAD_TEST.md).
    pub webrtc_per_broadcast: Option<i64>,
    pub webrtc_global: Option<i64>,
}
impl Config {
    pub fn from_env(production: bool) -> std::result::Result<Self, String> {
        let read = |name: &str| -> std::result::Result<Option<String>, String> {
            let value = std::env::var(name).unwrap_or_default();
            if value.is_empty() {
                return Ok(None);
            }
            let url = url::Url::parse(&value).map_err(|_| format!("Invalid {name}"))?;
            let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1"));
            if !(url.scheme() == "https" || (!production && local && url.scheme() == "http"))
                || url.query().is_some()
                || url.fragment().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err(format!(
                    "{name} must be an HTTPS URL without query or credentials"
                ));
            }
            Ok(Some(value.trim_end_matches('/').to_string()))
        };
        let cdn_url = read("STREAM_CDN_URL")?;
        let cdn_key = std::env::var("STREAM_CDN_TOKEN_KEY").unwrap_or_default();
        if cdn_url.is_some() && cdn_key.is_empty() {
            return Err("STREAM_CDN_URL needs STREAM_CDN_TOKEN_KEY".into());
        }
        let limit = |name: &str| -> std::result::Result<Option<i64>, String> {
            match std::env::var(name).unwrap_or_default().as_str() {
                "" => Ok(None),
                v => v
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .map(Some)
                    .ok_or_else(|| format!("{name} must be a positive number")),
            }
        };
        Ok(Self {
            hls_url: read("STREAM_HLS_URL")?,
            whep_url: read("STREAM_WHEP_URL")?,
            cdn_url,
            cdn_key,
            origin_secret: std::env::var("STREAM_ORIGIN_SECRET")
                .ok()
                .filter(|v| !v.is_empty()),
            webrtc_per_broadcast: limit("STREAM_WEBRTC_PER_BROADCAST")?,
            webrtc_global: limit("STREAM_WEBRTC_GLOBAL")?,
        })
    }
}

/// Bunny directory token (docs: cdn/security/token-authentication/advanced) for one stream's
/// playlist and segments, which share the `{path}/{id}` prefix. Expiry rounds up to a six-hour
/// boundary so the URL stays the same between polls and a playing viewer never restarts.
/// ponytail: not bound to the viewer's IP (IPv4/IPv6 can differ between site and CDN), so a shared
/// URL works until it expires; bind the IP if restreaming abuse shows up.
pub fn cdn_hls(base: &str, key: &str, id: &str, now: i64) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use hmac::{Hmac, KeyInit, Mac};
    const WINDOW: i64 = 6 * 3600;
    let (origin, path) = match base
        .find("://")
        .and_then(|i| base[i + 3..].find('/').map(|j| i + 3 + j))
    {
        Some(i) => (&base[..i], &base[i..]),
        None => (base, ""),
    };
    let token_path = format!("{path}/{id}");
    let expires = (now.div_euclid(WINDOW) + 2) * WINDOW;
    let params = format!("token_ignore_params=true&token_path={token_path}");
    let mut mac =
        Hmac::<sha2::Sha256>::new_from_slice(key.as_bytes()).expect("HMAC accepts any key length");
    mac.update(format!("{token_path}{expires}{params}").as_bytes());
    let signature = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    let encoded = url::form_urlencoded::byte_serialize(token_path.as_bytes()).collect::<String>();
    format!(
        "{origin}/bcdn_token=HS256-{signature}&expires={expires}&token_ignore_params=true&token_path={encoded}{token_path}.m3u8"
    )
}

#[derive(sqlx::FromRow)]
struct Live {
    id: String,
    public_id: String,
    state: String,
    delivery: String,
    /// The probe found closed captions in this broadcast's video.
    captions: bool,
    /// The probe found B-frames, which SRS drops on the WebRTC path (choppy picture there).
    b_frames: bool,
    /// The channel's default caption size (s, m, l) and position (center, fractions of the player).
    caption_size: Option<String>,
    caption_x: Option<f64>,
    caption_y: Option<f64>,
    started_at: DateTime<Utc>,
    title: String,
    category: Option<String>,
    /// The streamer's tags (docs/CHANNEL_ADDITIONS.md "Stream tags").
    tags: Vec<String>,
    viewers: i64,
    /// Labeled paid promotion at any point in this broadcast (docs/CHANNEL_ADDITIONS.md).
    paid_promotion: bool,
}

/// One broadcast's delivery state for the switch.
#[derive(sqlx::FromRow, Clone, Debug, PartialEq)]
pub struct Delivery {
    pub id: String,
    pub cdn: bool,
    /// Unexpired playback leases that passed the security check (Turnstile or a verified account),
    /// at any level: excluded viewers still use bandwidth. Unchecked guests (a bare scripted beat,
    /// or the HLS-only mobile app) don't count, so one client can't force the switch.
    pub audience: i64,
    pub over_since: Option<DateTime<Utc>>,
    pub under_since: Option<DateTime<Utc>>,
}
/// The transport policy (docs/LIVE_STREAMS.md "Playback and capacity"). Smallest audiences take the
/// global WebRTC budget first, so it moves the biggest streams (the most capacity per switch):
/// over the limit for 30 seconds moves a broadcast to
/// the CDN; at or under 70% of it for 120 seconds brings it back. Returns the changed rows.
pub fn decide(
    mut all: Vec<Delivery>,
    per_broadcast: i64,
    global: Option<i64>,
    now: DateTime<Utc>,
) -> Vec<Delivery> {
    all.sort_by(|a, b| a.audience.cmp(&b.audience).then(a.id.cmp(&b.id)));
    let (mut direct, mut changed) = (0, Vec::new());
    for row in all {
        let mut next = row.clone();
        let total = direct + row.audience;
        if row.cdn {
            let under = row.audience * 10 <= per_broadcast * 7
                && global.is_none_or(|g| total * 10 <= g * 7);
            next.under_since = under.then(|| row.under_since.unwrap_or(now));
            next.over_since = None;
            if next
                .under_since
                .is_some_and(|t| now - t >= chrono::Duration::seconds(120))
            {
                (next.cdn, next.under_since) = (false, None);
            }
        } else {
            let over = row.audience > per_broadcast || global.is_some_and(|g| total > g);
            next.over_since = over.then(|| row.over_since.unwrap_or(now));
            next.under_since = None;
            if next
                .over_since
                .is_some_and(|t| now - t >= chrono::Duration::seconds(30))
            {
                (next.cdn, next.over_since) = (true, None);
            }
        }
        if !next.cdn {
            direct += row.audience;
        }
        if next != row {
            changed.push(next);
        }
    }
    changed
}
/// Every 5 seconds: applies `decide` to live broadcasts when a WebRTC limit and the CDN are set.
pub async fn tick(app: &App) -> Res<()> {
    let p = &app.config.playback;
    let (Some(limit), true) = (
        p.webrtc_per_broadcast,
        p.cdn_url.is_some() || p.hls_url.is_some(),
    ) else {
        return Ok(());
    };
    let rows: Vec<Delivery> = sqlx::query_as("SELECT b.id, b.delivery='cdn' AS cdn, (SELECT count(*) FROM playback_leases l WHERE l.broadcast_id=b.id AND l.expires_at>now() AND (l.turnstile_ok OR (l.signed_in AND l.verified))) AS audience, b.delivery_over_since AS over_since, b.delivery_under_since AS under_since FROM broadcasts b WHERE b.state IN ('LIVE','RECONNECTING')")
        .fetch_all(&app.db)
        .await?;
    for row in decide(rows, limit, p.webrtc_global, Utc::now()) {
        sqlx::query("UPDATE broadcasts SET delivery=$2, delivery_over_since=$3, delivery_under_since=$4 WHERE id=$1")
            .bind(&row.id)
            .bind(if row.cdn { "cdn" } else { "webrtc" })
            .bind(row.over_since)
            .bind(row.under_since)
            .execute(&app.db)
            .await?;
    }
    Ok(())
}

/// SQL expression: whether the user whose id is the SQL expression `id` has a public broadcast.
pub fn live_sql(id: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM broadcasts lb WHERE lb.owner_id={id} AND lb.state IN ('LIVE','RECONNECTING'))"
    )
}
pub async fn is_live(db: &mut PgConnection, owner: &str) -> sqlx::Result<bool> {
    // The live expression uses the literal $1 placeholder; the owner is bound.
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT {}", live_sql("$1"))))
        .bind(owner)
        .fetch_one(db)
        .await
}
/// Which of these owners are live (the rule `live_sql` states), in one query.
pub async fn live_among(
    db: &mut PgConnection,
    owners: &[String],
) -> sqlx::Result<std::collections::HashSet<String>> {
    let live: Vec<String> = sqlx::query_scalar("SELECT DISTINCT owner_id FROM broadcasts WHERE owner_id=ANY($1) AND state IN ('LIVE','RECONNECTING')")
        .bind(owners).fetch_all(db).await?;
    Ok(live.into_iter().collect())
}

/// Only confirmed media (LIVE) or the reconnect grace (RECONNECTING) is public; STARTING is not,
/// except a broadcast that was live and whose publisher is back (shown as still reconnecting).
#[derive(Deserialize)]
pub struct LiveQuery {
    transport: Option<String>,
}
/// The live payload is per viewer (playback URLs, bans, war eligibility). Browsers must not share it.
fn private_json(body: Value) -> Response {
    ([(header::CACHE_CONTROL, "private, no-store")], Json(body)).into_response()
}
pub async fn live(
    State(app): State<App>,
    jar: CookieJar,
    Path(name): Path<String>,
    axum::extract::Query(query): axum::extract::Query<LiveQuery>,
) -> Res<Response> {
    let owner = profiles::channel_id(&app, &name).await?;
    let current: Option<Live> = sqlx::query_as("SELECT b.id,b.public_id,CASE WHEN b.state='STARTING' THEN 'RECONNECTING' ELSE b.state END AS state,b.delivery,coalesce((b.health->>'captions')::bool,false) AS captions,coalesce((b.health->>'b_frames_seen')::bool,false) AS b_frames,s.caption_size,s.caption_x,s.caption_y,b.started_at,coalesce(s.title,u.username||'''s stream') AS title,c.name AS category,coalesce(s.tags,'{}') AS tags,(SELECT count(*) FROM playback_leases l WHERE l.broadcast_id=b.id AND l.expires_at>now() AND l.level IN ('counted','trusted')) AS viewers,b.paid_promotion FROM broadcasts b JOIN users u ON u.id=b.owner_id LEFT JOIN stream_settings s ON s.owner_id=b.owner_id LEFT JOIN stream_categories c ON c.id=s.category_id WHERE b.owner_id=$1 AND (b.state IN ('LIVE','RECONNECTING') OR (b.state='STARTING' AND b.confirmed_live_at IS NOT NULL))")
        .bind(&owner).fetch_optional(&app.db).await?;
    let Some(b) = current else {
        // An offline channel may host a live one; its page shows that stream.
        return Ok(private_json(
            match crate::raids::hosting(&app, &owner).await? {
                Some(hosting) => json!({"live": false, "hosting": hosting}),
                None => json!({"live": false}),
            },
        ));
    };
    let viewer = profiles::viewer(&app, &jar).await?;
    let mature: bool = sqlx::query_scalar(
        "SELECT coalesce((SELECT mature FROM stream_settings WHERE owner_id=$1),false)",
    )
    .bind(&owner)
    .fetch_one(&app.db)
    .await?;
    // Adults who chose "Don't warn me about mature streams" skip the warning screen.
    let skip_warning: bool = match &viewer {
        Some(v) => sqlx::query_scalar("SELECT skip_mature_warning AND coalesce(date_of_birth<=current_date-interval '18 years',false) FROM users WHERE id=$1")
            .bind(&v.id)
            .fetch_one(&app.db)
            .await?,
        None => false,
    };
    // Mature label: an under-18 account gets no playback (adults and guests see a warning first).
    if crate::streams::mature_blocked(
        &mut *app.db.acquire().await?,
        &owner,
        viewer.as_ref().map(|v| v.id.as_str()),
    )
    .await?
    {
        return Ok(private_json(json!({
            "live": true, "broadcast_id": b.id, "state": b.state, "title": b.title,
            "category": b.category, "started_at": b.started_at, "viewers": b.viewers,
            "is_owner": false, "mature": true, "mature_blocked": true, "playback": null,
        })));
    }
    // A channel ban refuses signed-in playback (logged-out viewing cannot be prevented).
    if let Some(v) = &viewer
        && crate::moderation::banned(&app, &owner, &v.id).await?
    {
        return Ok(private_json(json!({
            "live": true, "broadcast_id": b.id, "state": b.state, "title": b.title,
            "category": b.category, "started_at": b.started_at, "viewers": b.viewers,
            "is_owner": false, "banned": true, "playback": null,
        })));
    }
    let stream_app = app
        .config
        .streaming
        .as_ref()
        .map_or("rebuild", |c| c.app.as_str());
    let p = &app.config.playback;
    // The WHEP and HLS addresses of one stream: the broadcast, or its 480p rendition.
    let urls = |stream: &str| {
        let webrtc = p
            .whep_url
            .as_ref()
            .map(|u| format!("{u}/?app={stream_app}&stream={stream}"));
        let hls = match &p.cdn_url {
            Some(cdn) => Some(cdn_hls(cdn, &p.cdn_key, stream, Utc::now().timestamp())),
            None => p.hls_url.as_ref().map(|u| format!("{u}/{stream}.m3u8")),
        };
        (webrtc, hls)
    };
    let (webrtc, hls) = urls(&b.public_id);
    // Over the measured WebRTC limit the broadcast is on the CDN (`tick`): no WHEP URL is offered,
    // and open players move within one 15-second poll. Otherwise WebRTC first; the player falls
    // back to HLS on failure, and `?transport=hls` (latency tests, or a viewer who prefers it)
    // asks for HLS. Asking for HLS is always allowed. A stream with B-frames prefers HLS too: SRS
    // drops B-frames for WebRTC, so direct viewers would get a fraction of the frames.
    // The nginx playback gate refuses WHEP for a broadcast on the CDN (streams::authorize_playback).
    let webrtc = webrtc.filter(|_| b.delivery == "webrtc" || hls.is_none());
    let preferred = if webrtc.is_some()
        && query.transport.as_deref() != Some("hls")
        && !(b.b_frames && hls.is_some())
    {
        "webrtc"
    } else {
        "hls"
    };
    // The 480p option (crate::low_quality), offered once its encode is running; it follows the
    // same delivery as the broadcast.
    let low = crate::low_quality::ready(&b.public_id).then(|| {
        let (low_webrtc, low_hls) = urls(&crate::low_quality::rendition(&b.public_id));
        json!({"webrtc": low_webrtc.filter(|_| webrtc.is_some()), "hls": low_hls})
    });
    Ok(private_json(json!({
        "live": true, "broadcast_id": b.id, "state": b.state, "title": b.title,
        "category": b.category, "tags": b.tags, "started_at": b.started_at, "viewers": b.viewers,
        "is_owner": viewer.as_ref().is_some_and(|v| v.id == owner), "mature": mature,
        "mature_warn": mature && !skip_warning,
        "paid_promotion": b.paid_promotion,
        "playback": {"webrtc": webrtc, "hls": hls, "preferred": preferred, "low": low},
        // Browsers drop caption data from WebRTC, so the player shows captions over HLS.
        "captions": b.captions && hls.is_some(),
        "caption_style": {"size": b.caption_size.as_deref().unwrap_or("m"), "x": b.caption_x.unwrap_or(0.5), "y": b.caption_y.unwrap_or(0.85)},
        "raid": crate::raids::for_viewers(&app, &b.id, viewer.as_ref().map(|v| v.id.as_str())).await?,
        "ad_break": crate::adserve::for_live(&app, &owner, viewer.as_ref().map(|v| v.id.as_str())).await?,
        "war": crate::factions::activity(&app, viewer.as_ref(), &owner, &b.id).await?,
    })))
}

/// GET /api/channels/{username}/overlay: public numbers for a creator's own OBS browser source.
/// Those load from local files, so any origin may read it; it uses no cookies and returns only
/// what the channel page already shows.
pub async fn overlay(State(app): State<App>, Path(name): Path<String>) -> Res<impl IntoResponse> {
    let owner = profiles::channel_id(&app, &name).await?;
    let mut db = app.db.acquire().await?;
    let stream: Option<(String, Option<String>, i64)> = sqlx::query_as("SELECT coalesce(s.title,u.username||'''s stream'),c.name,(SELECT count(*) FROM playback_leases l WHERE l.broadcast_id=b.id AND l.expires_at>now() AND l.level IN ('counted','trusted')) FROM broadcasts b JOIN users u ON u.id=b.owner_id LEFT JOIN stream_settings s ON s.owner_id=b.owner_id LEFT JOIN stream_categories c ON c.id=s.category_id WHERE b.owner_id=$1 AND b.state IN ('LIVE','RECONNECTING')")
        .bind(&owner).fetch_optional(&mut *db).await?;
    let (followers, _) = profiles::follower_counts(&mut db, &owner).await?;
    let stream = stream.map(
        |(title, category, viewers)| json!({"title":title,"category":category,"viewerCount":viewers}),
    );
    Ok((
        [
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        Json(
            json!({"isLive":stream.is_some(),"stream":stream,"stats":{"followerCount":followers}}),
        ),
    ))
}

#[derive(Deserialize)]
pub struct Beat {
    broadcast_id: String,
    browser_id: String,
    /// Whether the page was visible since the last beat.
    #[serde(default)]
    visible: bool,
    /// The player's media time in seconds.
    #[serde(default)]
    media_time: Option<f64>,
    /// A Turnstile token, sent once when the server asks for the security check.
    #[serde(default)]
    turnstile: Option<String>,
    /// The raid that brought this viewer, from the raid link; counted only within 60 seconds.
    #[serde(default)]
    raid: Option<String>,
    /// The MAGNet Hype lane this viewer is watching from, for the streamer's feature history.
    #[serde(default)]
    magnet: Option<String>,
    /// How the viewer reached this player, for the streamer's analytics (docs/ANALYTICS.md).
    #[serde(default)]
    source: Option<String>,
    /// For an outside link: the referring site's host name.
    #[serde(default)]
    referrer: Option<String>,
}

/// The coarse device class kept on a visit (docs/ANALYTICS.md "Audience"); the user agent itself
/// is never stored. ponytail: iPadOS Safari reports as a Mac, so it counts as `computer`.
fn device(headers: &HeaderMap, desktop: bool) -> &'static str {
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let has = |s: &str| ua.contains(s);
    if desktop {
        "desktop_app"
    } else if has("okhttp") {
        "android_app"
    } else if has("CFNetwork") && has("Darwin") {
        "ios_app"
    } else if headers
        .get("sec-ch-ua-mobile")
        .is_some_and(|v| v.as_bytes() == b"?1")
    {
        "phone"
    } else if has("iPad") || has("Tablet") || (has("Android") && !has("Mobile")) {
        "tablet"
    } else if ["Mobi", "iPhone", "iPod", "Android"].into_iter().any(has) {
        "phone"
    } else {
        "computer"
    }
}

/// Sent every ten seconds by a player whose media is advancing. Signed-in viewers count once per
/// account, guests once per browser ID; never merged by IP. The owner's own preview never counts.
pub async fn beat(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
    Path(name): Path<String>,
    Json(input): Json<Beat>,
) -> Res<Json<Value>> {
    let id = &input.browser_id;
    if !(16..=64).contains(&id.len()) || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err(Fail::bad("Invalid browser ID."));
    }
    let ip = sec::client_ip(&app, peer, &headers);
    sec::reserve(&app, vec![format!("playback-beat:{ip}")], 240, 60).await?;
    let owner = profiles::channel_id(&app, &name).await?;
    // S.V.E.R Desktop's player beats with the viewer's token (`viewer:act`).
    let viewer = if headers.contains_key("authorization") {
        Some(crate::devapps::viewer(&app, &headers, &jar).await?)
    } else {
        profiles::viewer(&app, &jar).await?
    };
    let key = match &viewer {
        Some(v) if v.id == owner => return Ok(Json(json!({"recorded":false}))),
        Some(v) if crate::moderation::banned(&app, &owner, &v.id).await? => {
            return Ok(Json(json!({"recorded":false})));
        }
        Some(v) => format!("u:{}", v.id),
        None => format!("b:{}", sec::digest(id)),
    };
    sec::reserve(&app, vec![format!("playback-viewer:{key}")], 12, 60).await?;
    let verified = match &viewer {
        Some(v) => {
            v.email_verified
                && sqlx::query_scalar::<_, bool>(
                    "SELECT coalesce((SELECT eligible FROM channel_users WHERE id=$1),false)",
                )
                .bind(&v.id)
                .fetch_one(&app.db)
                .await?
        }
        None => false,
    };
    let media_time = input.media_time.filter(|m| m.is_finite() && *m >= 0.0);
    let browser = sec::digest(id);
    let report = crate::integrity::Report {
        visible: input.visible,
        media_time,
        browser: &browser,
        turnstile: input.turnstile.as_deref(),
    };
    let outcome = crate::integrity::record(
        &app,
        &input.broadcast_id,
        &owner,
        &key,
        viewer.is_some(),
        verified,
        ip,
        report,
    )
    .await?;
    if let (Some(_), Some(raid)) = (&outcome, &input.raid) {
        crate::raids::arrived(&app, &input.broadcast_id, &key, raid).await?;
    }
    let mut in_magnet = false;
    if let (Some(_), Some(lane)) = (&outcome, &input.magnet) {
        // Only a session that started while that lane features this broadcast is MAGNet's: the
        // tag keeps it out of the stream's moment signals and explains its arrival to viewer
        // integrity, so a client can't claim it for any other session.
        sqlx::query("UPDATE playback_leases l SET magnet_lane=$3 WHERE l.broadcast_id=$1 AND l.viewer_key=$2 AND l.magnet_lane IS NULL AND EXISTS(SELECT 1 FROM magnet_features f WHERE f.lane=$3 AND f.broadcast_id=$1 AND f.ended_at IS NULL AND l.created_at>=f.started_at-interval '15 seconds')")
            .bind(&input.broadcast_id).bind(&key).bind(lane).execute(&app.db).await?;
        in_magnet = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM magnet_features WHERE lane=$2 AND broadcast_id=$1 AND ended_at IS NULL)")
            .bind(&input.broadcast_id).bind(lane).fetch_one(&app.db).await?;
    }
    if let Some((level, _)) = &outcome {
        // MAGNet and raids are decided here; every other source is the player's claim.
        let source = if in_magnet {
            "magnet_channel"
        } else if input.raid.is_some() {
            "raid"
        } else {
            crate::analytics::source(input.source.as_deref())
        };
        let referrer = crate::analytics::referrer_host(input.referrer.as_deref());
        let counted = matches!(level.name(), "counted" | "trusted");
        let country = app.config.networks.country(ip);
        crate::analytics::beat(
            &app,
            &input.broadcast_id,
            &owner,
            &key,
            source,
            referrer.as_deref(),
            counted,
            device(&headers, headers.contains_key("authorization")),
            country.as_deref(),
        )
        .await?;
    }
    Ok(Json(match outcome {
        None => json!({"recorded":false}),
        Some((level, needs_turnstile)) => {
            json!({"recorded":true,"level":level.name(),"needs_turnstile":needs_turnstile})
        }
    }))
}

const PROBLEMS: [&str; 6] = [
    "stutter",
    "no_audio",
    "wont_load",
    "out_of_sync",
    "blurry",
    "distorted",
];
#[derive(Deserialize)]
pub struct Problem {
    broadcast_id: String,
    browser_id: String,
    kind: String,
    #[serde(default)]
    transport: Option<String>,
    #[serde(default)]
    delay_ms: Option<i32>,
    #[serde(default)]
    height: Option<i32>,
    #[serde(default)]
    dropped_frames: Option<i32>,
}
/// POST /api/channels/{username}/live/problem: the player menu's one-tap "Report playback
/// problem" (fixed choices plus what the player measured; staff and the streamer see counts). Guests
/// may report; one report per viewer per broadcast every 10 minutes.
pub async fn problem(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
    Path(name): Path<String>,
    Json(input): Json<Problem>,
) -> Res<Json<Value>> {
    let id = &input.browser_id;
    if !(16..=64).contains(&id.len()) || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err(Fail::bad("Invalid browser ID."));
    }
    if !PROBLEMS.contains(&input.kind.as_str()) {
        return Err(Fail::field("kind", "Choose what went wrong."));
    }
    let transport = input.transport.filter(|t| t == "webrtc" || t == "hls");
    let ip = sec::client_ip(&app, peer, &headers);
    sec::reserve(&app, vec![format!("playback-problem:{ip}")], 20, 3600).await?;
    let owner = profiles::channel_id(&app, &name).await?;
    let viewer = profiles::viewer(&app, &jar).await?;
    let key = match &viewer {
        Some(v) => format!("u:{}", v.id),
        None => {
            // A guest's browser ID is whatever the browser says, and the streamer is alerted to
            // these reports, so one address can't pose as a crowd.
            sec::reserve(
                &app,
                vec![format!(
                    "playback-problem:guest:{ip}:{}",
                    input.broadcast_id
                )],
                3,
                600,
            )
            .await?;
            format!("b:{}", sec::digest(id))
        }
    };
    sec::reserve(
        &app,
        vec![format!("playback-problem:{key}:{}", input.broadcast_id)],
        1,
        600,
    )
    .await?;
    let saved = sqlx::query("INSERT INTO playback_problems(id,broadcast_id,user_id,kind,transport,delay_ms,height,dropped_frames) SELECT $1,b.id,$3,$4,$5,$6,$7,$8 FROM broadcasts b WHERE b.id=$2 AND b.owner_id=$9 AND b.state IN ('LIVE','RECONNECTING')")
        .bind(profiles::new_id()).bind(&input.broadcast_id).bind(viewer.as_ref().map(|v| &v.id)).bind(&input.kind).bind(transport)
        .bind(input.delay_ms.map(|d| d.clamp(0, 600_000))).bind(input.height.map(|h| h.clamp(0, 4320))).bind(input.dropped_frames.map(|d| d.max(0)))
        .bind(&owner).execute(&app.db).await?;
    if saved.rows_affected() == 0 {
        return Err(Fail::bad("This stream has ended."));
    }
    Ok(Json(json!({"saved": true})))
}

/// What viewers of the owner's current stream reported in the last 10 minutes, as viewers per kind
/// (never who), for Creator Studio, the OBS dock and S.V.E.R Desktop; null while offline. People the
/// streamer blocked or banned don't count.
pub async fn recent_problems(db: &mut PgConnection, owner: &str) -> Res<Value> {
    let found: Option<Value> = sqlx::query_scalar("SELECT jsonb_build_object('broadcast_id',b.id,'counts',(SELECT coalesce(jsonb_object_agg(kind,n),'{}') FROM (
            SELECT p.kind,count(DISTINCT coalesce(p.user_id,p.id)) n FROM playback_problems p WHERE p.broadcast_id=b.id AND p.created_at>now()-interval '10 minutes'
            AND NOT EXISTS(SELECT 1 FROM user_blocks k WHERE k.blocker_id=b.owner_id AND k.blocked_id=p.user_id)
            AND NOT EXISTS(SELECT 1 FROM channel_restrictions r WHERE r.channel_id=b.owner_id AND r.user_id=p.user_id AND r.kind='ban')
            GROUP BY p.kind) x)) FROM broadcasts b WHERE b.owner_id=$1 AND b.state IN ('LIVE','RECONNECTING')")
        .bind(owner)
        .fetch_optional(db)
        .await?;
    Ok(found.unwrap_or(Value::Null))
}

type DirectoryRow = (String, DateTime<Utc>, String, Option<String>, i64, bool);

/// A circular queue advances one place every 30 seconds. Every faction stream gets a turn;
/// viewer counts only label the result. Module 5 can replace this with its full MAGNet scheduler.
pub async fn faction_streams(
    app: &App,
    db: &mut PgConnection,
    faction: &str,
    at: DateTime<Utc>,
) -> Res<Vec<Value>> {
    let rows:Vec<DirectoryRow>=sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH live AS (SELECT b.*,row_number() OVER(ORDER BY b.started_at,b.id)-1 AS pos,count(*) OVER() AS total FROM broadcasts b WHERE b.state='LIVE' AND {}=$1)
         SELECT b.owner_id,b.started_at,coalesce(s.title,'Live stream'),c.name,(SELECT count(*) FROM playback_leases l WHERE l.broadcast_id=b.id AND l.expires_at>now() AND l.level IN ('counted','trusted')),b.paid_promotion FROM live b LEFT JOIN stream_settings s ON s.owner_id=b.owner_id LEFT JOIN stream_categories c ON c.id=s.category_id ORDER BY (b.pos-$2%b.total+b.total)%b.total LIMIT 12",
        crate::factions::membership_sql("b.owner_id"))))
        .bind(faction).bind(at.timestamp().div_euclid(30)).fetch_all(&mut *db).await?;
    let users =
        profiles::public_channels(db, &rows.iter().map(|r| r.0.clone()).collect::<Vec<_>>())
            .await?;
    Ok(rows.into_iter().filter_map(|(id,started_at,title,category,viewers,paid_promotion)| {
        users.iter().find(|u|u.id==id).map(|u|json!({"user":profiles::chip(app,u),"banner":profiles::banner_json(app,u.banner_key.as_deref()),"started_at":started_at,"title":title,"category":category,"viewers":viewers,"live":true,"paid_promotion":paid_promotion}))
    }).take(6).collect())
}
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/channels/{username}/live", get(live))
        .route("/api/channels/{username}/overlay", get(overlay))
        .route("/api/channels/{username}/live/beat", post(beat))
        .route("/api/channels/{username}/live/problem", post(problem))
}

#[cfg(test)]
mod device_tests {
    use super::{HeaderMap, device};

    fn class(ua: &str, mobile_hint: bool, desktop: bool) -> &'static str {
        let mut h = HeaderMap::new();
        h.insert("user-agent", ua.parse().unwrap());
        if mobile_hint {
            h.insert("sec-ch-ua-mobile", "?1".parse().unwrap());
        }
        device(&h, desktop)
    }

    #[test]
    fn classifies_each_rule() {
        let chrome_win = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";
        assert_eq!(class(chrome_win, false, true), "desktop_app");
        assert_eq!(class("okhttp/4.12.0", false, false), "android_app");
        assert_eq!(
            class("SVER/12 CFNetwork/1568.200.51 Darwin/24.1.0", false, false),
            "ios_app"
        );
        assert_eq!(
            class("Mozilla/5.0 (Linux) Chrome/131", true, false),
            "phone"
        );
        assert_eq!(
            class(
                "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) Safari/604.1",
                false,
                false
            ),
            "tablet"
        );
        assert_eq!(
            class(
                "Mozilla/5.0 (Linux; Android 14; SM-X710) Chrome/131 Safari/537.36",
                false,
                false
            ),
            "tablet"
        );
        assert_eq!(
            class(
                "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) Mobile/15E148",
                false,
                false
            ),
            "phone"
        );
        assert_eq!(class(chrome_win, false, false), "computer");
        assert_eq!(device(&HeaderMap::new(), false), "computer");
    }
}

#[cfg(test)]
mod cdn_tests {
    #[test]
    fn signed_url_matches_bunny_directory_tokens() {
        // Expected value from the legacy signer (same algorithm, same inputs).
        let url = super::cdn_hls(
            "https://cdn.example/rebuild",
            "example-key",
            "abc",
            1_000_000_000,
        );
        assert_eq!(
            url,
            "https://cdn.example/bcdn_token=HS256-WdByBiFlvZtzVQxRRq9KW0QDxyWuflom-74Mllaz6Yk&expires=1000036800&token_ignore_params=true&token_path=%2Frebuild%2Fabc/rebuild/abc.m3u8"
        );
        // Stable within the window, so polling never restarts playback; at least six hours left.
        assert_eq!(
            url,
            super::cdn_hls(
                "https://cdn.example/rebuild",
                "example-key",
                "abc",
                1_000_000_000 + 1500
            )
        );
        let expires: i64 = url
            .split("expires=")
            .nth(1)
            .unwrap()
            .split('&')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(expires - 1_000_000_000 >= 6 * 3600);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: &str, cdn: bool, audience: i64) -> Delivery {
        Delivery {
            id: id.into(),
            cdn,
            audience,
            over_since: None,
            under_since: None,
        }
    }
    #[test]
    fn switches_with_hysteresis_and_the_global_budget() {
        let t0 = Utc::now();
        let secs = |s| t0 + chrono::Duration::seconds(s);
        // Over the limit: noted, then moved after 30 seconds.
        let noted = decide(vec![row("a", false, 71)], 70, None, t0);
        assert_eq!(noted[0].over_since, Some(t0));
        assert!(!noted[0].cdn);
        assert!(
            decide(noted.clone(), 70, None, secs(29)).is_empty(),
            "still waiting"
        );
        let moved = decide(noted, 70, None, secs(30));
        assert!(moved[0].cdn);
        // A dip below the limit resets the clock.
        let dip = decide(
            vec![Delivery {
                over_since: Some(t0),
                ..row("a", false, 70)
            }],
            70,
            None,
            secs(40),
        );
        assert_eq!(dip[0].over_since, None);
        // Back only at or under 70% (49 of 70) for 120 seconds.
        assert!(decide(vec![row("a", true, 50)], 70, None, t0).is_empty());
        let under = decide(vec![row("a", true, 49)], 70, None, t0);
        assert!(decide(under.clone(), 70, None, secs(119)).is_empty());
        assert!(!decide(under, 70, None, secs(120))[0].cdn);
        // The global budget moves the biggest stream first.
        let global = decide(
            vec![row("small", false, 30), row("big", false, 60)],
            70,
            Some(80),
            t0,
        );
        assert_eq!(
            global.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["big"]
        );
        let after = decide(
            vec![
                row("small", false, 30),
                Delivery {
                    over_since: Some(t0),
                    ..row("big", false, 60)
                },
            ],
            70,
            Some(80),
            secs(30),
        );
        assert!(after[0].cdn && after[0].id == "big");
    }
}
