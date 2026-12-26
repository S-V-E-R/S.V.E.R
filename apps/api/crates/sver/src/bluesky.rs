//! Bluesky go-live posts (docs/COMMUNITY.md "Bluesky go-live posts"): a streamer links their own
//! Bluesky account with an app password and, once they turn it on, that account posts when they go
//! live: the title, the category and a link. Posts are queued by `alerts::fan_out` in the go-live
//! transaction, so the 6-hour throttle and the restriction rules are the same as every other
//! go-live alert, and delivered here with retries.
//!
//! An app password rather than AT Protocol OAuth: OAuth there needs DPoP-bound tokens, pushed
//! authorization requests and a published client key. An app password is one sealed string that the
//! streamer can revoke in Bluesky at any time, and it can't change the account's settings.
//! ponytail: one fresh session per post (createSession), fine at one post per channel per 6 hours;
//! keep the refresh token instead if posts ever become frequent.
use crate::{
    App, boards,
    profiles::{self, Fail, Res},
    security as sec,
    studio::capped_body,
};
use axum::{Json, Router, extract::State, routing::get};
use axum_extra::extract::cookie::CookieJar;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{net::SocketAddr, time::Duration};
use unicode_segmentation::UnicodeSegmentation;

/// Resolves handles to accounts (Bluesky's public AppView; `BLUESKY_APPVIEW` in tests).
fn appview() -> String {
    std::env::var("BLUESKY_APPVIEW").unwrap_or_else(|_| "https://public.api.bsky.app".into())
}
/// The did:plc directory (`BLUESKY_PLC` in tests).
fn plc() -> String {
    std::env::var("BLUESKY_PLC").unwrap_or_else(|_| "https://plc.directory".into())
}
/// Bluesky's limit on a post's text, in graphemes.
const LIMIT: usize = 300;
const PURPOSE: &str = "bluesky";

/// A handle as typed ("@Name.bsky.social" works too), lower-cased; None when it can't be one.
fn handle(input: &str) -> Option<String> {
    let handle = input.trim().trim_start_matches('@').to_ascii_lowercase();
    let labels: Vec<&str> = handle.split('.').collect();
    let label = |l: &&str| {
        (1..=63).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    (handle.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(label)
        && !labels[labels.len() - 1].bytes().all(|b| b.is_ascii_digit()))
    .then_some(handle)
}
/// Bluesky's app passwords look like `abcd-efgh-ijkl-mnop`. Anything else is most likely the
/// account's own password, which S.V.E.R never takes.
fn app_password(input: &str) -> bool {
    let groups: Vec<&str> = input.split('-').collect();
    groups.len() == 4
        && groups.iter().all(|g| {
            g.len() == 4
                && g.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}
fn did(input: &str) -> bool {
    (input.starts_with("did:plc:") || input.starts_with("did:web:"))
        && input.len() <= 2048
        && input
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".:-_".contains(&b))
}

/// The post's record: "{name} is live on S.V.E.R: {title} ({category})" with the link on its own
/// line, cut to Bluesky's limit (the title gives way first), the link marked so it opens.
pub fn record(display: &str, title: &str, category: Option<&str>, link: &str) -> Value {
    let head = format!("{display} is live on S.V.E.R");
    let tail = category.map(|c| format!(" ({c})")).unwrap_or_default();
    let count = |s: &str| s.graphemes(true).count();
    let room = LIMIT.saturating_sub(count(&head) + count(&tail) + 1 + count(link));
    let mut text = head;
    if !title.is_empty() && room > 3 {
        let title = if count(title) + 2 <= room {
            title.to_string()
        } else {
            let mut cut: String = title.graphemes(true).take(room - 3).collect();
            cut.push('…');
            cut
        };
        text.push_str(&format!(": {title}"));
    }
    if count(&text) + count(&tail) + 1 + count(link) <= LIMIT {
        text.push_str(&tail);
    }
    // An overlong display name alone: keep the link whole, cut the words before it.
    let words = LIMIT.saturating_sub(1 + count(link));
    if count(&text) > words {
        text = text.graphemes(true).take(words.saturating_sub(1)).collect();
        text.push('…');
    }
    text.push('\n');
    let start = text.len();
    text.push_str(link);
    json!({
        "$type": "app.bsky.feed.post",
        "text": text,
        "createdAt": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "facets": [{
            "index": {"byteStart": start, "byteEnd": text.len()},
            "features": [{"$type": "app.bsky.richtext.facet#link", "uri": link}],
        }],
        "embed": {
            "$type": "app.bsky.embed.external",
            "external": {"uri": link, "title": format!("{display} is live on S.V.E.R"), "description": title},
        },
    })
}

/// Why a call to Bluesky didn't work.
enum Why {
    /// Bluesky refused the app password (wrong, revoked) or can't find the account.
    Refused,
    /// Bluesky refused this one request (HTTP 400 or 403): not worth retrying, but the link may
    /// still be fine.
    Bad(String),
    /// Bluesky couldn't be reached or failed for now: worth another try.
    Down(String),
}
/// A client that reaches `url`'s host only at an address checked to be public (production): the
/// account's PDS and a did:web document come from the account, not from S.V.E.R.
async fn pinned(app: &App, url: &str) -> Option<(reqwest::Client, url::Url)> {
    let parsed = boards::webhook_target(app, url).ok()?;
    let host = parsed.host_str()?.to_string();
    let port = parsed.port_or_known_default()?;
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.trim_matches(['[', ']']), port))
        .await
        .ok()?
        .collect();
    let addr = *addrs.first()?;
    if app.config.production && addrs.iter().any(|a| !boards::public(a.ip())) {
        return None;
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .resolve(&host, addr)
        .user_agent("SVER/2.0")
        .build()
        .ok()?;
    Some((client, parsed))
}
/// Most a server may answer: the DID document and the PDS come from the account, not S.V.E.R.
const MAX_ANSWER: usize = 64 * 1024;
/// The JSON a server sent. Cut off partway is worth another try; too big or not JSON is
/// refused.
async fn answer(response: reqwest::Response) -> Result<Value, Why> {
    match capped_body(response, MAX_ANSWER).await {
        Some((_, false)) => Err(Why::Down("Bluesky's answer was cut off.".into())),
        Some((body, true)) => serde_json::from_slice(&body).map_err(|_| Why::Refused),
        None => Err(Why::Refused),
    }
}
/// The account a handle names, from Bluesky's AppView.
async fn resolve(app: &App, handle: &str) -> Result<String, Why> {
    let response = app
        .http
        .get(format!(
            "{}/xrpc/com.atproto.identity.resolveHandle",
            appview()
        ))
        .query(&[("handle", handle)])
        .send()
        .await
        .map_err(|_| Why::Down("Bluesky didn't answer.".into()))?;
    if response.status().is_server_error() || response.status().as_u16() == 429 {
        return Err(Why::Down("Bluesky didn't answer.".into()));
    }
    answer(response).await?["did"]
        .as_str()
        .filter(|d| did(d))
        .map(String::from)
        .ok_or(Why::Refused)
}
/// The PDS that hosts the account now, from its DID document.
async fn pds(app: &App, account: &str) -> Result<String, Why> {
    let down = || Why::Down("The account's DID document didn't load.".into());
    let response = if account.starts_with("did:plc:") {
        app.http.get(format!("{}/{account}", plc())).send().await
    } else {
        // did:web: the domain only (no port or path), over https.
        let host = account.trim_start_matches("did:web:");
        if host.contains(':') {
            return Err(Why::Refused);
        }
        let (client, url) = pinned(app, &format!("https://{host}/.well-known/did.json"))
            .await
            .ok_or(Why::Refused)?;
        client.get(url).send().await
    }
    .map_err(|_| down())?;
    if response.status().is_server_error() || response.status().as_u16() == 429 {
        return Err(down());
    }
    let doc = answer(response).await?;
    if doc["id"] != account {
        return Err(Why::Refused);
    }
    doc["service"]
        .as_array()
        .and_then(|services| {
            services.iter().find(|s| {
                s["type"] == "AtprotoPersonalDataServer"
                    && s["id"].as_str().is_some_and(|id| {
                        id == "#atproto_pds" || id == format!("{account}#atproto_pds")
                    })
            })
        })
        .and_then(|s| s["serviceEndpoint"].as_str())
        .map(|e| e.trim_end_matches('/').to_string())
        .ok_or(Why::Refused)
}
/// One XRPC call to the account's PDS: the JSON body of a success.
async fn xrpc(
    app: &App,
    pds: &str,
    method: &str,
    token: Option<&str>,
    body: &Value,
) -> Result<Value, Why> {
    let (client, url) = pinned(app, &format!("{pds}/xrpc/{method}"))
        .await
        .ok_or(Why::Refused)?;
    let mut request = client.request(Method::POST, url).json(body);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let response = request
        .send()
        .await
        .map_err(|_| Why::Down("Bluesky didn't answer.".into()))?;
    let status = response.status().as_u16();
    match status {
        // A sign-in cut off partway is worth another try. A post isn't: the account already has it,
        // and a second try would post it twice.
        200..=299 => match answer(response).await {
            Err(why @ Why::Down(_)) if token.is_none() => Err(why),
            body => Ok(body.unwrap_or(Value::Null)),
        },
        401 => Err(Why::Refused),
        400 | 403 => Err(Why::Bad(format!("Bluesky refused the request ({status})."))),
        _ => Err(Why::Down(format!("Bluesky answered {status}."))),
    }
}
/// Signs in to the account with its app password: the PDS and an access token.
async fn session(app: &App, account: &str, password: &str) -> Result<(String, String), Why> {
    let pds = pds(app, account).await?;
    let body = xrpc(
        app,
        &pds,
        "com.atproto.server.createSession",
        None,
        &json!({"identifier": account, "password": password}),
    )
    .await?;
    match (body["did"].as_str(), body["accessJwt"].as_str()) {
        (Some(d), Some(token)) if d == account => Ok((pds, token.to_string())),
        _ => Err(Why::Refused),
    }
}

async fn view(app: &App, channel: &str) -> Res<Json<Value>> {
    let account: Option<(String, bool, Option<String>)> =
        sqlx::query_as("SELECT handle,post_live,problem FROM bluesky_accounts WHERE channel_id=$1")
            .bind(channel)
            .fetch_optional(&app.db)
            .await?;
    Ok(Json(
        json!({"account": account.map(|(handle, post_live, problem)| json!({
            "handle": handle, "post_live": post_live, "problem": problem,
        }))}),
    ))
}
/// GET /api/me/bluesky: the linked account, if any, and whether it posts on go-live.
async fn mine(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let me = profiles::signed_in(&app, &jar).await?;
    view(&app, &me.id).await
}

#[derive(Deserialize)]
pub struct Link {
    handle: String,
    app_password: String,
}
/// PUT /api/me/bluesky: links (or links again) the streamer's Bluesky account. The app password is
/// checked by signing in once, then stored sealed. Linking never turns posting on by itself.
async fn link(State(app): State<App>, jar: CookieJar, Json(input): Json<Link>) -> Res<Json<Value>> {
    let me = profiles::signed_in(&app, &jar).await?;
    let handle = handle(&input.handle).ok_or_else(|| {
        Fail::field(
            "handle",
            "Enter your Bluesky handle, like name.bsky.social.",
        )
    })?;
    let password = input.app_password.trim().to_ascii_lowercase();
    if !app_password(&password) {
        return Err(Fail::field(
            "app_password",
            "Paste an app password from Bluesky (Settings → Privacy and security → App passwords). It looks like xxxx-xxxx-xxxx-xxxx. Never use your Bluesky account password here.",
        ));
    }
    // Every try signs in at Bluesky, so tries are few: this can't become a way to guess passwords.
    profiles::rate(&app, format!("bluesky-link:{}", me.id), 5, 3600).await?;
    let down = |_| Fail::unavailable("Bluesky didn't answer. Try again in a minute.");
    let account = match resolve(&app, &handle).await {
        Ok(account) => account,
        Err(Why::Refused | Why::Bad(_)) => {
            return Err(Fail::field(
                "handle",
                "Bluesky doesn't know that handle. Check the spelling.",
            ));
        }
        Err(Why::Down(why)) => return Err(down(why)),
    };
    profiles::rate(&app, format!("bluesky-link-account:{account}"), 10, 86_400).await?;
    match session(&app, &account, &password).await {
        Ok(_) => {}
        Err(Why::Refused | Why::Bad(_)) => {
            return Err(Fail::field(
                "app_password",
                "Bluesky didn't accept that app password. Check it, or make a new one.",
            ));
        }
        Err(Why::Down(why)) => return Err(down(why)),
    }
    sqlx::query("INSERT INTO bluesky_accounts(channel_id,did,handle,app_password) VALUES($1,$2,$3,$4)
        ON CONFLICT(channel_id) DO UPDATE SET did=EXCLUDED.did,handle=EXCLUDED.handle,app_password=EXCLUDED.app_password,problem=NULL")
        .bind(&me.id).bind(&account).bind(&handle).bind(sec::seal(&app, PURPOSE, &password)?)
        .execute(&app.db).await?;
    view(&app, &me.id).await
}

#[derive(Deserialize)]
pub struct Switch {
    post_live: bool,
}
/// PATCH /api/me/bluesky: turns go-live posts on or off.
async fn switch(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<Switch>,
) -> Res<Json<Value>> {
    let me = profiles::signed_in(&app, &jar).await?;
    let problem: Option<Option<String>> =
        sqlx::query_scalar("SELECT problem FROM bluesky_accounts WHERE channel_id=$1")
            .bind(&me.id)
            .fetch_optional(&app.db)
            .await?;
    match problem {
        None => return Err(Fail::missing()),
        Some(Some(_)) if input.post_live => {
            return Err(Fail::conflict("Link your Bluesky account again first."));
        }
        _ => {}
    }
    sqlx::query("UPDATE bluesky_accounts SET post_live=$2 WHERE channel_id=$1")
        .bind(&me.id)
        .bind(input.post_live)
        .execute(&app.db)
        .await?;
    view(&app, &me.id).await
}
/// DELETE /api/me/bluesky: forgets the account and its app password, and drops posts not yet sent.
async fn unlink(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let me = profiles::signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    sqlx::query("DELETE FROM bluesky_posts WHERE channel_id=$1 AND delivered_at IS NULL")
        .bind(&me.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM bluesky_accounts WHERE channel_id=$1")
        .bind(&me.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    view(&app, &me.id).await
}

/// post id, attempts, DID, sealed app password, still on, username, display name, title, category.
type Due = (
    i64,
    i32,
    String,
    String,
    bool,
    String,
    String,
    String,
    Option<String>,
);
/// Every few seconds: due go-live posts. Each is leased before it's sent, so two workers never
/// post the same one; a worker that stops mid-send leaves it to be tried again after the lease.
pub async fn tick(app: &App) -> Res<()> {
    // A go-live post for a stream that already ended, or older than two hours, is dropped.
    sqlx::query("UPDATE bluesky_posts p SET available_at='infinity',error='The stream ended before the post went out.' FROM broadcasts b WHERE b.id=p.broadcast_id AND p.delivered_at IS NULL AND p.available_at<>'infinity' AND (b.state='ENDED' OR p.created_at<now()-interval '2 hours')")
        .execute(&app.db).await?;
    for _ in 0..10 {
        let claimed: Option<i64> = sqlx::query_scalar("UPDATE bluesky_posts SET available_at=now()+interval '2 minutes' WHERE id=(SELECT id FROM bluesky_posts WHERE delivered_at IS NULL AND available_at<=now() ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING id")
            .fetch_optional(&app.db).await?;
        let Some(id) = claimed else {
            return Ok(());
        };
        let due: Option<Due> = sqlx::query_as("SELECT p.id,p.attempts,a.did,a.app_password,a.post_live AND a.problem IS NULL AND u.eligible,u.username,u.display_name,coalesce(st.title,''),c.name
            FROM bluesky_posts p JOIN bluesky_accounts a ON a.channel_id=p.channel_id JOIN channel_users u ON u.id=p.channel_id
            LEFT JOIN stream_settings st ON st.owner_id=p.channel_id LEFT JOIN stream_categories c ON c.id=st.category_id WHERE p.id=$1")
            .bind(id).fetch_optional(&app.db).await?;
        let Some((_, attempts, account, sealed, on, username, display, title, category)) = due
        else {
            give_up(app, id, "The Bluesky account is no longer linked.").await?;
            continue;
        };
        let Some(password) = sec::unseal(app, PURPOSE, &sealed).ok().filter(|_| on) else {
            give_up(
                app,
                id,
                "Bluesky posts were turned off, or the account needs linking again.",
            )
            .await?;
            continue;
        };
        let link = format!("{}/{username}", app.config.origin);
        let sent = match session(app, &account, &password).await {
            Ok((pds, token)) => {
                xrpc(
                    app,
                    &pds,
                    "com.atproto.repo.createRecord",
                    Some(&token),
                    &json!({"repo": account, "collection": "app.bsky.feed.post",
                        "record": record(&display, &title, category.as_deref(), &link)}),
                )
                .await
            }
            Err(why) => Err(why),
        };
        match sent {
            Ok(body) => {
                sqlx::query("UPDATE bluesky_posts SET delivered_at=now(),attempts=attempts+1,error=NULL,uri=$2 WHERE id=$1")
                    .bind(id).bind(body["uri"].as_str()).execute(&app.db).await?;
            }
            Err(Why::Refused) => {
                // Shown in Studio; posting stays paused until the streamer links again.
                let why = "Bluesky didn't accept the app password or couldn't find the account: link your account again.";
                sqlx::query("UPDATE bluesky_accounts a SET problem=$2 FROM bluesky_posts p WHERE p.id=$1 AND a.channel_id=p.channel_id")
                    .bind(id).bind(why).execute(&app.db).await?;
                give_up(app, id, why).await?;
            }
            Err(Why::Bad(error)) => give_up(app, id, &error).await?,
            Err(Why::Down(error)) => {
                sqlx::query("UPDATE bluesky_posts SET attempts=$2,error=$3,available_at=CASE WHEN $2>=6 THEN 'infinity' ELSE now()+make_interval(secs=>10*power(2,$2-1)) END WHERE id=$1")
                    .bind(id).bind(attempts + 1).bind(error).execute(&app.db).await?;
            }
        }
    }
    Ok(())
}
async fn give_up(app: &App, id: i64, error: &str) -> Res<()> {
    sqlx::query("UPDATE bluesky_posts SET available_at='infinity',error=$2 WHERE id=$1")
        .bind(id)
        .bind(error)
        .execute(&app.db)
        .await?;
    Ok(())
}

pub fn routes() -> Router<App> {
    Router::new().route(
        "/api/me/bluesky",
        get(mine).put(link).patch(switch).delete(unlink),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_and_app_passwords() {
        assert_eq!(
            handle(" @Name.BSKY.social "),
            Some("name.bsky.social".into())
        );
        assert_eq!(handle("example.com"), Some("example.com".into()));
        for bad in ["name", "name.", "-a.com", "a.123", "a b.com", "a..com", ""] {
            assert_eq!(handle(bad), None, "{bad}");
        }
        assert!(app_password("abcd-ef12-ijkl-mn0p"));
        for bad in [
            "abcd-efgh-ijkl",
            "hunter2",
            "abcd-efgh-ijkl-mno!",
            "ABCD-EFGH-IJKL-MNOP",
        ] {
            assert!(!app_password(bad), "{bad}");
        }
        assert!(did("did:plc:abc123"));
        assert!(!did("did:key:abc") && !did("did:plc:a/b"));
    }

    #[test]
    fn posts_fit_and_link() {
        let link = "https://sver.tv/Streamer";
        let r = record("Streamer", "Speedrun night", Some("Celeste"), link);
        let text = r["text"].as_str().unwrap();
        assert_eq!(
            text,
            "Streamer is live on S.V.E.R: Speedrun night (Celeste)\nhttps://sver.tv/Streamer"
        );
        let index = &r["facets"][0]["index"];
        let (start, end) = (
            index["byteStart"].as_u64().unwrap() as usize,
            index["byteEnd"].as_u64().unwrap() as usize,
        );
        assert_eq!(&text[start..end], link);
        // A long title gives way, and the link stays whole and marked.
        let long = "é".repeat(400);
        let r = record("Ünïcode", &long, Some("Art"), link);
        let text = r["text"].as_str().unwrap();
        assert_eq!(text.graphemes(true).count(), LIMIT);
        assert!(text.ends_with(&format!("… (Art)\n{link}")));
        let start = r["facets"][0]["index"]["byteStart"].as_u64().unwrap() as usize;
        assert_eq!(&text[start..], link);
        // No title, no category: just the name and the link.
        assert_eq!(
            record("A", "", None, link)["text"],
            format!("A is live on S.V.E.R\n{link}")
        );
        // An overlong display name still leaves the link whole.
        let r = record(&"N".repeat(400), "t", None, link);
        let text = r["text"].as_str().unwrap();
        assert!(text.graphemes(true).count() <= LIMIT && text.ends_with(&format!("…\n{link}")));
    }
}
