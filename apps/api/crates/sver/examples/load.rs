//! Load generator for docs/LOAD_TEST.md scenarios 5 (bursts) and 7 (chat): it seeds a throwaway
//! database, then plays viewers, chatters and sign-ins against a local API. It refuses any address
//! that isn't loopback, so it can't be pointed at sver.tv.
//!
//!   cargo run --release --example load -- seed
//!   cargo run --release --example load -- watch viewers=500 over=10 hold=30 page=api
//!   cargo run --release --example load -- watch viewers=2000 over=70 hold=30 page=none poll=0 rate=20
//!   cargo run --release --example load -- login count=500 over=10
//!   cargo run --release --example load -- alerts passes=3 delay=150
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use sver::security as sec;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

const USERS: i64 = 20_000;
/// Live channels `load_c0`..; `load_c0` is the one everyone arrives at, followed by a quarter of
/// the accounts, and `load_c1` raids it.
const LIVE: i64 = 40;
const PASSWORD: &str = "load-test-only-password";
/// One millisecond per bucket; the last holds everything slower.
const BUCKETS: usize = 30_001;

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static TIMES: LazyLock<Mutex<BTreeMap<String, Arc<Vec<AtomicU64>>>>> =
    LazyLock::new(Mutex::default);
static ERRORS: LazyLock<Mutex<BTreeMap<String, u64>>> = LazyLock::new(Mutex::default);

fn series(name: &str) -> Arc<Vec<AtomicU64>> {
    let mut all = TIMES.lock().unwrap();
    if let Some(s) = all.get(name) {
        return s.clone();
    }
    let s = Arc::new((0..BUCKETS).map(|_| AtomicU64::new(0)).collect::<Vec<_>>());
    all.insert(name.into(), s.clone());
    s
}
fn took(series: &[AtomicU64], ms: u128) {
    series[(ms as usize).min(BUCKETS - 1)].fetch_add(1, Relaxed);
}
fn failed(name: &str, why: impl std::fmt::Display) {
    *ERRORS
        .lock()
        .unwrap()
        .entry(format!("{name}: {why}"))
        .or_default() += 1;
}
fn report() {
    println!(
        "{:<34}{:>9}{:>8}{:>8}{:>8}{:>8}",
        "", "count", "p50 ms", "p95 ms", "p99 ms", "max ms"
    );
    for (name, s) in TIMES.lock().unwrap().iter() {
        let counts: Vec<u64> = s.iter().map(|n| n.load(Relaxed)).collect();
        let total: u64 = counts.iter().sum();
        let at = |q: f64| {
            let (goal, mut seen) = ((total as f64 * q).ceil() as u64, 0);
            counts
                .iter()
                .position(|n| {
                    seen += n;
                    seen >= goal.max(1)
                })
                .unwrap_or(0)
        };
        println!(
            "{name:<34}{total:>9}{:>8}{:>8}{:>8}{:>8}",
            at(0.5),
            at(0.95),
            at(0.99),
            at(1.0)
        );
    }
    for (what, n) in ERRORS.lock().unwrap().iter() {
        println!("FAILED {n:>7}  {what}");
    }
}

/// CPU seconds used so far by every process with one of these names (Linux; empty elsewhere).
fn cpu() -> HashMap<String, f64> {
    let mut used = HashMap::new();
    let Ok(all) = std::fs::read_dir("/proc") else {
        return used;
    };
    for stat in all.flatten().filter_map(|p| {
        p.file_name().to_str()?.parse::<u32>().ok()?;
        std::fs::read_to_string(p.path().join("stat")).ok()
    }) {
        let (Some(open), Some(close)) = (stat.find('('), stat.rfind(')')) else {
            continue;
        };
        let name = match &stat[open + 1..close] {
            n if n.starts_with("next-server") || n == "node" || n == "MainThread" => "web",
            n @ ("sver" | "postgres" | "load") => n,
            _ => continue,
        };
        let fields: Vec<&str> = stat[close + 2..].split(' ').collect();
        let ticks: f64 = [11, 12, 13, 14]
            .iter()
            .filter_map(|i| fields.get(*i)?.parse::<f64>().ok())
            .sum();
        *used.entry(name.to_string()).or_default() += ticks / 100.0;
    }
    used
}
/// Prints the cores each process used, every ten seconds and over the whole run.
fn watch_cpu() -> tokio::task::JoinHandle<()> {
    tokio::spawn(async {
        let mut last = cpu();
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let now = cpu();
            let mut line = format!("[{:>4}s] cores used:", START.elapsed().as_secs());
            for name in ["sver", "postgres", "web", "load"] {
                let used = now.get(name).unwrap_or(&0.0) - last.get(name).unwrap_or(&0.0);
                line += &format!(" {name} {:.2}", used / 10.0);
            }
            println!("{line}");
            last = now;
        }
    })
}

fn local(name: &str, default: &str) -> String {
    let value = std::env::var(name).unwrap_or_else(|_| default.into());
    let url = url::Url::parse(&value).expect("a URL");
    assert!(
        matches!(url.host_str(), Some("localhost" | "127.0.0.1")),
        "{name} must be a loopback address: load never goes to a real server"
    );
    value.trim_end_matches('/').to_string()
}
fn token(user: i64) -> String {
    format!("load-session-{user}")
}
/// A different address for every viewer, so the per-address limits act as they would for real ones.
fn address(viewer: i64) -> String {
    format!(
        "10.{}.{}.{}",
        viewer >> 16 & 255,
        viewer >> 8 & 255,
        viewer & 255
    )
}

async fn seed() {
    let db = sver::connect(&local("DATABASE_URL", "")).await.unwrap();
    let foreign: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id NOT LIKE 'load-%')")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(
        !foreign,
        "this database has real accounts; use an empty one"
    );
    let hash = sec::hash_sync(PASSWORD).unwrap();
    let tokens: Vec<String> = (0..USERS).map(|i| sec::digest(&token(i))).collect();
    let mut tx = db.begin().await.unwrap();
    sqlx::query("DELETE FROM users")
        .execute(&mut *tx)
        .await
        .unwrap();
    // `load_c{n}` for the first LIVE accounts, `load_u{n}` for the rest.
    sqlx::query("INSERT INTO users(id,email,username,email_verified,date_of_birth,password_hash,created_at) SELECT 'load-'||i,'load'||i||'@example.test',CASE WHEN i<$2 THEN 'load_c' ELSE 'load_u' END||i,true,'1990-01-01',$3,now()-interval '90 days' FROM generate_series(0,$1-1) i")
        .bind(USERS).bind(LIVE).bind(hash).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO profiles(user_id,display_name) SELECT id,username FROM users")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO sessions(id,user_id,token_hash,auth_version,user_agent) SELECT 'load-s'||(n-1),'load-'||(n-1),t,0,'load' FROM unnest($1::text[]) WITH ORDINALITY x(t,n)")
        .bind(tokens).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO faction_members(user_id,faction,chosen_at,joined_at) SELECT id,(ARRAY['myria','aetheron','glint'])[1+abs(hashtext(id))%3],now(),now()-interval '30 days' FROM users WHERE abs(hashtext(id))%4>0")
        .execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO follows(follower_id,following_id) SELECT 'load-'||i,'load-0' FROM generate_series($1,$2/4+$1-1) i UNION SELECT 'load-'||i,'load-'||((i*7919+k*104729)%$2) FROM generate_series(0,$2-1) i, generate_series(1,5) k WHERE i<>(i*7919+k*104729)%$2 ON CONFLICT DO NOTHING")
        .bind(LIVE).bind(USERS).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO stream_settings(owner_id,title,category_id) SELECT 'load-'||i,'Load test stream '||i,(SELECT id FROM stream_categories ORDER BY id OFFSET i%(SELECT count(*) FROM stream_categories) LIMIT 1) FROM generate_series(0,$1-1) i")
        .bind(LIVE).execute(&mut *tx).await.unwrap();
    // Each live channel has thirty past streams, and hundreds of others have streamed before.
    sqlx::query("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,confirmed_live_at,ended_at,end_reason,alert_state) SELECT 'load-old-'||i||'-'||d,'load-'||i,'load-old-'||i||'-'||d,1,'ENDED','s','v','c',t,t,t,t,t+interval '3 hours','test','skipped' FROM generate_series(0,599) i, generate_series(1,30) d, LATERAL (SELECT now()-make_interval(days=>d) AS t) x WHERE i<$1 OR d%6=0")
        .bind(LIVE).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,confirmed_live_at,alert_state) SELECT 'load-b'||i,'load-'||i,'load-b'||i,1,'LIVE','s','v','c',t,t,t,t,'skipped' FROM generate_series(0,$1-1) i, LATERAL (SELECT now()-make_interval(mins=>5+i::int) AS t) x")
        .bind(LIVE).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::raw_sql("DELETE FROM rate_limits; ANALYZE")
        .execute(&db)
        .await
        .unwrap();
    println!("Seeded {USERS} accounts, {LIVE} live channels.");
}

struct Site {
    http: reqwest::Client,
    api: String,
    web: String,
    origin: String,
}
impl Site {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap(),
            api: local("API", "http://127.0.0.1:18080"),
            web: local("WEB", "http://127.0.0.1:13000"),
            origin: local("APP_ORIGIN", "http://localhost:3000"),
        })
    }
    /// One request as `viewer`; its time and any refusal are recorded under `name`.
    async fn call(
        &self,
        name: &str,
        base: &str,
        path: &str,
        body: Option<Value>,
        viewer: i64,
        signed_in: bool,
    ) {
        let mut request = match body {
            Some(body) => self.http.post(format!("{base}{path}")).json(&body),
            None => self.http.get(format!("{base}{path}")),
        }
        .header("origin", &self.origin)
        .header("x-real-ip", address(viewer));
        if signed_in {
            request = request.header("cookie", format!("sver_dev={}", token(viewer)));
        }
        let began = Instant::now();
        let result = async {
            let response = request.send().await?;
            let status = response.status();
            response.bytes().await?;
            Ok::<_, reqwest::Error>(status)
        }
        .await;
        match result {
            Ok(status) => {
                took(&series(name), began.elapsed().as_millis());
                // A viewer's page asks some things only staff or the owner may read: 403 and 404 are normal.
                if status == 429 || status.is_server_error() {
                    failed(name, status.as_u16());
                }
            }
            Err(e) => {
                failed(
                    name,
                    if e.is_timeout() {
                        "timeout"
                    } else {
                        "connection"
                    },
                );
            }
        }
    }
    async fn get(&self, name: &str, path: &str, viewer: i64, signed_in: bool) {
        self.call(name, &self.api, path, None, viewer, signed_in)
            .await
    }
    /// A page or link prefetch from the web server.
    async fn html(&self, name: &str, path: &str, prefetch: Option<&str>, who: (i64, bool)) {
        let mut request = self.http.get(format!("{}{path}", self.web));
        if let Some(part) = prefetch {
            request = request
                .header("rsc", "1")
                .header("next-router-prefetch", "1")
                .header("next-url", "/load_c0/live")
                .header(
                    if part == "tree" {
                        "next-router-segment-prefetch"
                    } else {
                        "next-router-state-tree"
                    },
                    if part == "tree" {
                        "/_tree"
                    } else {
                        METADATA_ONLY
                    },
                );
        }
        if who.1 {
            request = request.header("cookie", format!("sver_dev={}", token(who.0)));
        }
        let began = Instant::now();
        let result = async { request.send().await?.error_for_status()?.bytes().await }.await;
        took(&series(name), began.elapsed().as_millis());
        if let Err(e) = result {
            failed(
                name,
                e.status().map_or("no answer".into(), |s| s.to_string()),
            );
        }
    }
    /// What opening the watch page asks for, as recorded from a real browser on December 27, 2026:
    /// the server's reads while it renders (through the web server with `page=web`, repeated here
    /// with `page=api`), then the browser's own.
    async fn open_page(&self, how: &str, channel: &str, viewer: i64, signed_in: bool) {
        let began = Instant::now();
        let c = format!("/api/channels/{channel}");
        if how == "web" {
            let path = format!("/{channel}/live");
            self.html("page html", &path, None, (viewer, signed_in))
                .await;
        } else {
            for path in [format!("{c}/resolve"), format!("{c}?tab=1")] {
                self.get("ssr channel", &path, viewer, signed_in).await;
            }
            let signed = [
                "/api/auth/me",
                "/api/me/alerts",
                "/api/me/progression",
                "/api/dms/unread",
                "/api/me/supporter",
                "/api/me/moderating",
            ];
            let mut paths = vec![
                "/api/discovery/home".to_string(),
                "/api/site".into(),
                "/api/discovery/live".into(),
                "/api/factions/war".into(),
                format!("{c}/suggestions"),
                format!("{c}/squad"),
            ];
            if signed_in {
                paths.extend(signed.map(String::from));
            }
            self.together("ssr", channel, &paths, viewer, signed_in)
                .await;
        }
        took(&series("page (server part)"), began.elapsed().as_millis());
        let mut paths = ["crowd", "loyalty", "outside-emotes", "recording"]
            .map(|p| format!("{c}/{p}"))
            .to_vec();
        if signed_in {
            paths.extend(["subscription", "stream", "chat/moderation"].map(|p| format!("{c}/{p}")));
            paths.extend(["/api/me/editing", "/api/me/orders"].map(String::from));
        }
        self.together("browser", channel, &paths, viewer, signed_in)
            .await;
    }
    /// The links Next.js prefetches once the page is up: about 25 more requests to the web server.
    async fn prefetch(&self, channel: &str, viewer: i64, signed_in: bool) {
        let mut links: Vec<(String, &str)> = Vec::new();
        for path in [
            "/",
            "/browse",
            "/war-map",
            "/magnet",
            "/beacons",
            "/factions",
            "/factions/myria",
        ] {
            links.push((path.into(), "tree"));
            links.push((path.into(), "metadata"));
        }
        links.push((format!("/{channel}?home"), "tree"));
        links.push((format!("/{channel}?home"), "metadata"));
        links.extend((LIVE - 7..LIVE - 1).map(|n| (format!("/load_c{n}/live"), "metadata")));
        // A browser sends about six at once over HTTP/1.1, more over HTTP/2.
        futures_util::stream::iter(links)
            .for_each_concurrent(6, |(path, part)| async move {
                self.html("page prefetch", &path, Some(part), (viewer, signed_in))
                    .await;
            })
            .await;
    }
    async fn together(
        &self,
        who: &str,
        channel: &str,
        paths: &[String],
        viewer: i64,
        signed_in: bool,
    ) {
        futures_util::future::join_all(paths.iter().map(|p| {
            let name = format!(
                "{who} {}",
                p.replace(&format!("/api/channels/{channel}"), "*")
            );
            async move { self.get(&name, p, viewer, signed_in).await }
        }))
        .await;
    }
}
/// The router state Next.js sends when it only wants a page's metadata.
const METADATA_ONLY: &str = "%5B%22%22%2C%7B%7D%2Cnull%2C%22metadata-only%22%5D";

/// Reads chat until the run ends; each line's body carries when it was sent.
async fn read_chat(site: Arc<Site>, channel: String, viewer: i64, signed_in: bool) {
    let url = format!(
        "{}/api/chat/ws?channel={channel}",
        site.api.replacen("http", "ws", 1)
    );
    let mut request = url.into_client_request().unwrap();
    let headers = request.headers_mut();
    headers.insert("origin", site.origin.parse().unwrap());
    headers.insert("x-real-ip", address(viewer).parse().unwrap());
    if signed_in {
        let cookie = format!("sver_dev={}", token(viewer));
        headers.insert("cookie", cookie.parse().unwrap());
    }
    let began = Instant::now();
    let mut socket = match tokio_tungstenite::connect_async(request).await {
        Ok((socket, _)) => socket,
        Err(tokio_tungstenite::tungstenite::Error::Http(r)) => {
            return failed("chat socket", r.status().as_u16());
        }
        Err(e) => return failed("chat socket", e),
    };
    let (joined, delivered) = (
        series("chat join to first snapshot"),
        series("chat delivery"),
    );
    let mut open = false;
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(text))) => {
                if !open {
                    open = true;
                    took(&joined, began.elapsed().as_millis());
                } else if let Some(at) = text.split("load t=").nth(1).and_then(|t| {
                    let end = t.find(|c: char| !c.is_ascii_digit())?;
                    t[..end].parse::<u128>().ok()
                }) {
                    took(&delivered, START.elapsed().as_millis().saturating_sub(at));
                }
            }
            Some(Ok(Message::Close(frame))) => {
                return failed(
                    "chat socket closed",
                    frame.map_or("no reason".into(), |f| f.reason.to_string()),
                );
            }
            Some(Ok(_)) => {}
            Some(Err(e)) => return failed("chat socket dropped", e),
            None => return failed("chat socket dropped", "end"),
        }
    }
}

/// Runs `work` every `seconds`, the first time after `seconds`.
async fn every<F: Future<Output = ()>>(seconds: u64, mut work: impl FnMut() -> F) {
    let every = Duration::from_secs(seconds);
    let mut timer = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    loop {
        timer.tick().await;
        work().await;
    }
}

/// `viewers` people open the watch page over `over` seconds and stay `hold` more, reading chat,
/// asking for the stream every 15 seconds and reporting playback every 10, as the player does.
/// `rate` chat lines a second are sent into it. `rooms` spreads everyone over that many channels.
async fn watch(o: &Options) {
    let (viewers, over, hold) = (o.n("viewers", 500), o.n("over", 10), o.n("hold", 30));
    let (signed, rate, rooms) = (o.n("signed", 50), o.n("rate", 0), o.n("rooms", 1).min(LIVE));
    let (page, poll, chat) = (o.s("page", "api"), o.n("poll", 1) > 0, o.n("chat", 1) > 0);
    let prefetch = page == "web" && o.n("prefetch", 1) > 0;
    let site = Site::new();
    let (began, all) = (cpu(), Instant::now());
    let ticker = watch_cpu();
    let mut tasks = tokio::task::JoinSet::new();
    for i in 0..viewers {
        let (site, page) = (site.clone(), page.clone());
        tasks.spawn(async move {
            tokio::time::sleep(Duration::from_millis((i * over * 1000 / viewers.max(1)) as u64))
                .await;
            // Channel owners don't watch themselves; signed-in viewers are followers.
            let (viewer, signed_in) = (LIVE + i, i * 37 % 100 < signed);
            let channel = format!("load_c{}", i % rooms);
            let path = format!("/api/channels/{channel}/live");
            if page != "none" {
                site.open_page(&page, &channel, viewer, signed_in).await;
                if prefetch {
                    let (site, channel) = (site.clone(), channel.clone());
                    tokio::spawn(async move { site.prefetch(&channel, viewer, signed_in).await });
                }
            }
            if poll {
                site.get("player live", &path, viewer, signed_in).await;
            }
            let reading = async {
                if chat {
                    read_chat(site.clone(), channel.clone(), viewer, signed_in).await;
                }
                std::future::pending::<()>().await
            };
            let asking = every(15, || async {
                if poll {
                    site.get("player live", &path, viewer, signed_in).await;
                }
            });
            let played = Instant::now();
            let beating = every(10, || async {
                if poll {
                    let beat = json!({"broadcast_id":format!("load-b{}", i % rooms),"browser_id":format!("load-browser-{viewer:08}"),"visible":true,"media_time":played.elapsed().as_secs_f64(),"source":"alert"});
                    site.call("player beat", &site.api, &format!("{path}/beat"), Some(beat), viewer, signed_in)
                        .await;
                }
            });
            tokio::join!(reading, asking, beating);
        });
    }
    if rate > 0 {
        let site = site.clone();
        tasks.spawn(async move {
            tokio::time::sleep(Duration::from_secs(over as u64)).await;
            let mut timer = tokio::time::interval(Duration::from_micros(1_000_000 / rate as u64));
            for n in 0..i64::MAX {
                timer.tick().await;
                let site = site.clone();
                tokio::spawn(async move {
                    // Two thousand accounts take turns, so nobody reaches their own rate limit.
                    let (author, room) = (USERS - 1 - n % 2000, n % rooms);
                    let body = format!("load t={} line {n}", START.elapsed().as_millis());
                    let id = uuid::Uuid::new_v4().to_string();
                    site.call(
                        "chat send",
                        &site.api,
                        &format!("/api/channels/load_c{room}/chat"),
                        Some(json!({"id":id,"body":body})),
                        author,
                        true,
                    )
                    .await;
                });
            }
        });
    }
    tokio::time::sleep(Duration::from_secs((over + hold) as u64)).await;
    finish(began, all);
    ticker.abort();
    tasks.abort_all();
}

fn finish(began: HashMap<String, f64>, all: Instant) {
    let (now, seconds) = (cpu(), all.elapsed().as_secs_f64());
    report();
    for name in ["sver", "postgres", "web", "load"] {
        let used = now.get(name).unwrap_or(&0.0) - began.get(name).unwrap_or(&0.0);
        println!(
            "{name}: {used:.1} CPU seconds, {:.2} cores on average",
            used / seconds
        );
    }
}

/// `count` password sign-ins spread over `over` seconds.
async fn login(o: &Options) {
    let (count, over) = (o.n("count", 500), o.n("over", 10));
    let site = Site::new();
    let (began, all) = (cpu(), Instant::now());
    let mut tasks = tokio::task::JoinSet::new();
    for i in 0..count {
        let site = site.clone();
        tasks.spawn(async move {
            tokio::time::sleep(Duration::from_millis((i * over * 1000 / count) as u64)).await;
            let viewer = LIVE + i;
            let body = json!({"identifier":format!("load_u{viewer}"),"password":PASSWORD});
            site.call(
                "password sign-in",
                &site.api,
                "/api/auth/login",
                Some(body),
                viewer,
                false,
            )
            .await;
        });
    }
    tasks.join_all().await;
    println!(
        "{count} sign-ins finished in {:.1}s",
        all.elapsed().as_secs_f64()
    );
    finish(began, all);
}

/// `load_c0` goes live to its followers: how long queuing the alerts takes, and how many emails and
/// phone pushes leave per maintenance pass when each provider call takes `delay` ms. A verification
/// email asked for just after shows how long other mail waits. Runs the API's own jobs in-process
/// against a stand-in provider, so stop the API first.
async fn alerts(o: &Options) {
    let (passes, delay) = (o.n("passes", 3), o.n("delay", 150) as u64);
    let sent = Arc::new([AtomicU64::new(0), AtomicU64::new(0)]);
    let verified = Arc::new(Mutex::new(None));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stand_in = format!("http://{}", listener.local_addr().unwrap());
    let provider = |n: usize| {
        let (sent, verified) = (sent.clone(), verified.clone());
        axum::routing::post(move |axum::Json(body): axum::Json<Value>| {
            let (sent, verified) = (sent.clone(), verified.clone());
            async move {
                tokio::time::sleep(Duration::from_millis(delay)).await;
                let count = body.as_array().map_or(1, Vec::len);
                sent[n].fetch_add(count as u64, Relaxed);
                if body["subject"] == "Verify" {
                    *verified.lock().unwrap() = Some(Instant::now());
                }
                let ticket = json!({"status":"ok","id":"x"});
                axum::Json(json!({"id":"x","data":vec![ticket; count]}))
            }
        })
    };
    let routes = axum::Router::new()
        .route("/mail", provider(0))
        .route("/mail/batch", provider(0))
        .route("/push", provider(1));
    tokio::spawn(async { axum::serve(listener, routes).await });
    let db = sver::connect(&local("DATABASE_URL", "")).await.unwrap();
    let mut config = sver::Config::from_env().unwrap();
    config.resend_url = format!("{stand_in}/mail");
    config.expo_push_url = format!("{stand_in}/push");
    (config.resend_key, config.mail_from) = ("load".into(), "load@example.test".into());
    config.expo_access_token = "load".into();
    config.mail_daily_limit = 0;
    let app = sver::App::new(db, config).await.unwrap();
    // Every follower has the phone app.
    let phone = "ExponentPushToken[loadloadloadloadloadlo]";
    let sealed = sec::seal(&app, "expo-push", phone).unwrap();
    for sql in [
        "DELETE FROM mail_jobs",
        "DELETE FROM expo_devices",
        "DELETE FROM notifications",
        "UPDATE broadcasts SET alert_state=NULL WHERE id='load-b0'",
    ] {
        sqlx::query(sql).execute(&app.db).await.unwrap();
    }
    sqlx::query("INSERT INTO expo_devices(id,user_id,token) SELECT 'load-d'||follower_id,follower_id,$1 FROM follows WHERE following_id='load-0'")
        .bind(sealed).execute(&app.db).await.unwrap();
    let began = Instant::now();
    sver::alerts::fan_out(&app).await.unwrap();
    let queued: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM mail_jobs),(SELECT count(*) FROM expo_push_jobs)",
    )
    .fetch_one(&app.db)
    .await
    .unwrap();
    println!(
        "Queued {} emails and {} phone pushes in {} ms",
        queued.0,
        queued.1,
        began.elapsed().as_millis()
    );
    let mail = json!({"to":["new@example.test"],"subject":"Verify","text":"Verify"});
    sqlx::query("INSERT INTO mail_jobs(id,user_id,payload,expires_at) VALUES('load-verify','load-9999',$1,now()+interval '1 day')")
        .bind(sec::seal(&app, "mail", &mail.to_string()).unwrap()).execute(&app.db).await.unwrap();
    for pass in 1..=passes {
        let at = Instant::now();
        sver::jobs::tick(&app).await.unwrap();
        println!(
            "[{:>4}s] pass {pass} took {:.1}s; sent so far: {} emails, {} phone pushes; verification email {}",
            began.elapsed().as_secs(),
            at.elapsed().as_secs_f64(),
            sent[0].load(Relaxed),
            sent[1].load(Relaxed),
            verified
                .lock()
                .unwrap()
                .map_or("still waiting".into(), |t: Instant| format!(
                    "left after {}s",
                    (t - began).as_secs()
                ))
        );
        // main.rs waits 30 seconds between passes.
        if pass < passes {
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    }
}

struct Options(HashMap<String, String>);
impl Options {
    fn s(&self, key: &str, default: &str) -> String {
        self.0.get(key).cloned().unwrap_or_else(|| default.into())
    }
    fn n(&self, key: &str, default: i64) -> i64 {
        self.0
            .get(key)
            .map_or(default, |v| v.parse().expect("a number"))
    }
}

#[tokio::main]
async fn main() {
    LazyLock::force(&START);
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let options = Options(
        args.map(|a| {
            let (k, v) = a.split_once('=').expect("options are name=value");
            (k.into(), v.into())
        })
        .collect(),
    );
    match command.as_str() {
        "seed" => seed().await,
        "watch" => watch(&options).await,
        "login" => login(&options).await,
        "alerts" => alerts(&options).await,
        _ => eprintln!("load seed | watch | login | alerts, then name=value options"),
    }
}
