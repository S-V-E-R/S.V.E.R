use super::*;
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
    routing::get,
};
use http_body_util::BodyExt;
use sqlx::postgres::PgPoolOptions;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

fn game(id: &str, name: &str, genre: &str, aliases: &str) -> Value {
    json!({"game":{"value":format!("http://www.wikidata.org/entity/{id}")},"name":{"value":name},"genres":{"value":genre},"aliases":{"value":aliases}})
}
#[test]
fn classifies_explicit_genres_and_rejects_ambiguous_prose() {
    for (source, expected) in [
        ("first-person shooter", "fps_battle_royale"),
        (
            "massively multiplayer online role-playing game",
            "mmos_rpgs",
        ),
        ("third-person shooter", "fps_battle_royale"),
        ("racing video game", "sports_racing"),
        ("platform game", "speedrunning"),
        ("2D platform game", "speedrunning"),
        ("2.5D platform game", "speedrunning"),
        ("puzzle-platformer", "speedrunning"),
        ("collect-a-thon platformer", "speedrunning"),
        ("Metroidvania", "speedrunning"),
        ("rhythm game", "music"),
        ("rhythm platformer", "music"),
        ("karaoke video game", "music"),
        ("platform fighter", "fighting"),
    ] {
        assert_eq!(classify(&[source.into()], ""), Some(expected));
    }
    assert_eq!(
        classify(
            &[
                "action-adventure game".into(),
                "third-person shooter".into()
            ],
            ""
        ),
        Some("fps_battle_royale")
    );
    assert_eq!(
        classify(
            &[
                "first-person shooter".into(),
                "role-playing video game".into()
            ],
            ""
        ),
        None
    );
    assert_eq!(
        classify(&[], "2026 first-person shooter video game"),
        Some("fps_battle_royale")
    );
    assert_eq!(
        classify(
            &[],
            "A puzzle game with elements inspired by a first-person shooter"
        ),
        None
    );
    assert_eq!(classify(&[], "Not a first-person shooter"), None);
    assert_eq!(classify(&[], "The Shooter's Apprentice"), None);
    // Platformer and rhythm only fill a gap; two of them still go to review.
    let two = |a: &str, b: &str| classify(&[a.into(), b.into()], "");
    assert_eq!(
        two("platform game", "battle royale game"),
        Some("fps_battle_royale")
    );
    assert_eq!(
        two("puzzle video game", "platform game"),
        Some("puzzle_simulation")
    );
    assert_eq!(two("platform game", "rhythm game"), None);
    assert_eq!(classify(&[], "free-to-play cross-platform game"), None);
    assert_eq!(classify(&[], "2019 rhythm game"), Some("music"));
    let platform = || vec!["platform game".to_string()];
    assert_eq!(
        classify(&platform(), "2019 role-playing video game"),
        Some("mmos_rpgs")
    );
    assert_eq!(
        classify(&platform(), "2019 video game"),
        Some("speedrunning")
    );
    assert_eq!(
        classify(&platform(), "Not a puzzle video game"),
        Some("speedrunning")
    );
    assert_eq!(
        classify(
            &["platform game".into(), "rhythm game".into()],
            "party video game"
        ),
        Some("coop_party")
    );
    assert!(query("Q12\" } UNION {", true).is_err());
    for recent in [false, true] {
        let q = query("", recent).unwrap();
        assert!(
            q.matches("ORDER BY STR(?game)").count() == 2 && !q.contains("ORDER BY ?game"),
            "pages in cursor order"
        );
    }
    assert!(source_id("https://example.test/Q123").is_err());
    assert!(!valid_id("Q0"));
}

async fn choices(app: &App, query: &str) -> Value {
    let response = crate::router(app.clone())
        .oneshot(
            Request::builder()
                .uri(format!("/api/categories?{query}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

/// A migrated schema of its own on the local test database: (admin pool, app pool, schema).
async fn isolated() -> (sqlx::PgPool, sqlx::PgPool, String) {
    let url = std::env::var("DATABASE_URL").expect("use scripts/dev.ps1 test");
    let parsed = url::Url::parse(&url).unwrap();
    assert!(
        matches!(parsed.host_str(), Some("localhost" | "127.0.0.1"))
            && parsed.path() == "/sver_rebuild"
    );
    let admin = PgPoolOptions::new()
        .max_connections(2)
        .connect(&url)
        .await
        .unwrap();
    let schema = format!("catalog_test_{}", uuid::Uuid::new_v4().simple());
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&admin)
        .await
        .unwrap();
    let statement = format!("SET search_path TO {schema}");
    let db = PgPoolOptions::new()
        .max_connections(4)
        .after_connect(move |connection, _| {
            let statement = statement.clone();
            Box::pin(async move {
                sqlx::query(sqlx::AssertSqlSafe(statement))
                    .execute(connection)
                    .await?;
                Ok(())
            })
        })
        .connect(&url)
        .await
        .unwrap();
    sqlx::migrate!("../../../../migrations")
        .run(&db)
        .await
        .unwrap();
    (admin, db, schema)
}

#[tokio::test]
async fn refresh_preserves_local_choices_through_outages_and_staff_changes() {
    let (admin, db, schema) = isolated().await;
    let app = App::new(db.clone(), crate::Config::from_env().unwrap())
        .await
        .unwrap();
    let response = Arc::new(Mutex::new((
        StatusCode::OK,
        json!({"results":{"bindings":[
            game("Q100","Synthetic Frontier","first-person shooter","SF 4|Frontier IV"),
            game("Q101","Synthetic Kingdom","massively multiplayer online role-playing game",""),
            game("Q102","Synthetic Hybrid","first-person shooter|role-playing video game",""),
            game("Q103","Minecraft","sandbox game","")
        ]}}),
    )));
    let state = response.clone();
    let router = Router::new().route(
        "/sparql",
        get(move || {
            let (status, body) = state.lock().unwrap().clone();
            async move { (status, [("retry-after", "600")], Json(body)) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/sparql", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let result=tokio::spawn(async move {
        tick_at(&app,&endpoint).await.unwrap();
        let matches=choices(&app,"q=SF%204").await;
        assert_eq!(matches["categories"][0]["name"],"Synthetic Frontier");
        assert_eq!(choices(&app,"q=Hybrid").await["categories"],json!([]));
        let total:i64=sqlx::query_scalar("SELECT count(*) FROM stream_categories").fetch_one(&app.db).await.unwrap();
        assert_eq!(total,8,"unselected imports must not flood Browse");
        assert_eq!(choices(&app,"q=minecraft").await["categories"].as_array().unwrap().len(),1);
        let mut tx=app.db.begin().await.unwrap();
        let selected=select(&mut tx,"wikidata-q100").await.unwrap();
        assert_eq!(selected,"wikidata-q100");
        tx.commit().await.unwrap();
        let genre:String=sqlx::query_scalar("SELECT genre FROM stream_categories WHERE id='wikidata-q100'").fetch_one(&app.db).await.unwrap();
        assert_eq!(genre,"fps_battle_royale");
        // Staff edits win even after the upstream game changes its title and genre.
        sqlx::query("UPDATE stream_categories SET name='Staff title',genre='mmos_rpgs',active=false WHERE id='wikidata-q100'").execute(&app.db).await.unwrap();
        response.lock().unwrap().1=json!({"results":{"bindings":[game("Q100","Provider rename","racing video game","SF 4")]}});
        sqlx::query("UPDATE game_catalog_sync SET next_run_at=now()").execute(&app.db).await.unwrap();
        tick_at(&app,&endpoint).await.unwrap();
        let row:(String,String,bool)=sqlx::query_as("SELECT name,genre,active FROM stream_categories WHERE id='wikidata-q100'").fetch_one(&app.db).await.unwrap();
        assert_eq!(row,("Staff title".into(),"mmos_rpgs".into(),false));
        assert_eq!(choices(&app,"q=SF%204").await["categories"],json!([]),"hidden imports never reappear");
        *response.lock().unwrap()=(StatusCode::SERVICE_UNAVAILABLE,json!({"error":"offline"}));
        sqlx::query("UPDATE game_catalog_sync SET next_run_at=now()").execute(&app.db).await.unwrap();
        assert!(tick_at(&app,&endpoint).await.is_err());
        assert_eq!(choices(&app,"q=Kingdom").await["categories"][0]["name"],"Synthetic Kingdom");
        let mut tx=app.db.begin().await.unwrap();
        assert_eq!(select(&mut tx,"wikidata-q101").await.unwrap(),"wikidata-q101");
        assert!(select(&mut tx,"wikidata-q999").await.is_err());
        assert!(select(&mut tx,"wikidata-q102").await.is_err());
        tx.commit().await.unwrap();
        let (failures,scheduled):(i32,bool)=sqlx::query_as("SELECT failures,next_run_at>now()+interval '9 minutes' FROM game_catalog_sync").fetch_one(&app.db).await.unwrap();
        assert_eq!((failures,scheduled),(1,true));
        // The lease prevents duplicate workers from issuing a concurrent refresh.
        sqlx::query("UPDATE game_catalog_sync SET next_run_at=now(),lease_until=now()+interval '1 minute',lease_token='other-worker'").execute(&app.db).await.unwrap();
        tick_at(&app,&endpoint).await.unwrap();
        // Malformed response cannot advance the cursor or delete saved data.
        *response.lock().unwrap()=(StatusCode::OK,json!({"results":{"bindings":[game("Q102","Z","racing game",""),game("Q101","A","racing game","")]}}));
        sqlx::query("UPDATE game_catalog_sync SET lease_until=NULL,next_run_at=now()").execute(&app.db).await.unwrap();
        assert!(tick_at(&app,&endpoint).await.is_err());
        let cursor:String=sqlx::query_scalar("SELECT cursor FROM game_catalog_sync").fetch_one(&app.db).await.unwrap();
        assert_eq!(cursor,"");
    }).await;
    server.abort();
    db.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&admin)
        .await
        .unwrap();
    result.unwrap();
}

fn cover(red: u8) -> Vec<u8> {
    let image = image::RgbImage::from_fn(600, 900, |x, y| {
        image::Rgb([red, (x % 256) as u8, (y % 256) as u8])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}
fn item(appid: i64, name: &str, tags: &[u64], descriptors: &[i64]) -> Value {
    json!({"appid":appid,"success":1,"visible":true,"type":0,"name":name,"content_descriptorids":descriptors,
        "tags":tags.iter().enumerate().map(|(i,t)| json!({"tagid":t,"weight":1000-i})).collect::<Vec<_>>()})
}

/// The picker shows 50 at most, and a short name like "art" is inside far more games than that.
#[tokio::test]
async fn category_search_puts_the_closest_names_first() {
    let (admin, db, schema) = isolated().await;
    let app = App::new(db.clone(), crate::Config::from_env().unwrap())
        .await
        .unwrap();
    let db2 = db.clone();
    let result = tokio::spawn(async move {
        sqlx::query("INSERT INTO game_catalog(source_id,name,suggested_genre) SELECT 'Q'||n,'A'||n||' Earth',(SELECT min(id) FROM faction_genres) FROM generate_series(100,160) n UNION ALL SELECT 'Q200','Art of Rally',min(id) FROM faction_genres")
            .execute(&app.db).await.unwrap();
        let names = async |query: &str| -> Vec<String> {
            choices(&app, query).await["categories"].as_array().unwrap().iter()
                .map(|c| c["name"].as_str().unwrap().to_owned()).collect()
        };
        let found = names("q=%20ART%20").await;
        assert_eq!(found[..3], ["Art", "Art of Rally", "A100 Earth"], "{found:?}");
        assert_eq!(found.len(), 50);
        let kept = names("q=art&include=minecraft").await;
        assert_eq!(kept[..2], ["Minecraft", "Art"], "the chosen one stays: {kept:?}");
        // A whole alternative title beats a name that only starts with it.
        sqlx::query("INSERT INTO game_catalog(source_id,name,aliases,suggested_genre) SELECT 'Q201','Tales of Earth','{Another Name,ToE}'::text[],min(id) FROM faction_genres UNION ALL SELECT 'Q202','Toe Clone','{}',min(id) FROM faction_genres")
            .execute(&db2).await.unwrap();
        assert_eq!(names("q=toe").await, ["Tales of Earth", "Toe Clone"]);
        assert_eq!(names("q=name%20toe").await, ["Tales of Earth"]);
        // An empty search opens on the eight categories S.V.E.R already has, then the catalog.
        let open = names("").await;
        assert_eq!(open[..2], ["Art", "Coding"], "{open:?}");
        assert_eq!(open[8], "A100 Earth", "{open:?}");
    }).await;
    db.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&admin)
        .await
        .unwrap();
    result.unwrap();
}

#[tokio::test]
async fn steam_games_arrive_classified_and_categories_get_stored_art() {
    let (admin, db, schema) = isolated().await;
    let app = App::new(db.clone(), crate::Config::from_env().unwrap())
        .await
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let files = base.clone();
    let wikidata = Arc::new(Mutex::new(json!({"results":{"bindings":[]}})));
    let page = wikidata.clone();
    let red = Arc::new(Mutex::new(1u8));
    let shade = red.clone();
    let late = Arc::new(Mutex::new(Vec::<Value>::new()));
    let later = late.clone();
    let router = Router::new()
        .route("/IStoreService/GetAppList/v1/", get(|| async {
            Json(json!({"response":{"apps":[{"appid":20},{"appid":99},{"appid":500},{"appid":600},{"appid":610},{"appid":730},{"appid":800},{"appid":840},{"appid":850},{"appid":860},{"appid":870},{"appid":880}],"have_more_results":false,"last_appid":880}}))
        }))
        .route("/IStoreBrowseService/GetItems/v1/", get(move || {
            let mut items = later.lock().unwrap().clone();
            items.extend([
                item(20, "Synthetic Wander", &[19, 21, 492], &[]),
                item(99, "Synthetic Adult", &[1663], &[3]),
                item(500, "Synthetic Racer", &[19, 699], &[]),
                item(600, "Synthetic Farm", &[87918], &[]),
                item(730, "Counter-Strike 2", &[1663, 9], &[2, 5]),
                item(610, "Synthetic Jumper", &[1663], &[]),
                item(800, "Art", &[87918], &[]),
                item(840, "Synthetic Beat", &[1752, 1625], &[]),
                item(850, "Live Music", &[1752], &[]),
                // Same title: the shooter takes it from the older platformer.
                item(860, "Synthetic Twin", &[1625], &[]),
                item(870, "Synthetic Twin", &[1663], &[]),
                item(880, "Synthetic Echo", &[1663], &[]),
            ]);
            async move { Json(json!({"response":{"store_items":items}})) }
        }))
        .route("/sparql", get(move || {
            let body = page.lock().unwrap().clone();
            async move { Json(body) }
        }))
        .route("/steam/apps/730/library_600x900_2x.jpg", get(move || {
            let red = *shade.lock().unwrap();
            async move { if red == 0 { Err(StatusCode::SERVICE_UNAVAILABLE) } else { Ok(cover(red)) } }
        }))
        .route("/steam/apps/730/library_600x900.jpg", get(|| async { cover(9) }))
        .route("/steam/apps/840/library_600x900_2x.jpg", get(|| async { cover(5) }))
        .route("/grid/grids/steam/500", get(move || {
            let files = files.clone();
            async move { Json(json!({"success":true,"data":[{"url":"https://elsewhere.test/x.png"},{"url":format!("{files}/files/racer.png")}]})) }
        }))
        .route("/files/racer.png", get(|| async { cover(2) }));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let result = tokio::spawn(async move {
        steam::tick_at(&app, &base, "test-key").await.unwrap();
        let rows: Vec<(String, Option<String>, bool)> = sqlx::query_as("SELECT source_id,suggested_genre,mature FROM game_catalog ORDER BY source_id").fetch_all(&app.db).await.unwrap();
        assert_eq!(rows, vec![
            ("steam500".into(), Some("sports_racing".into()), false),
            ("steam600".into(), Some("cozy_sandbox".into()), false),
            ("steam610".into(), Some("fps_battle_royale".into()), false),
            ("steam730".into(), Some("fps_battle_royale".into()), true),
            ("steam800".into(), Some("cozy_sandbox".into()), false),
            ("steam840".into(), Some("music".into()), false),
            ("steam850".into(), Some("music".into()), false),
            ("steam870".into(), Some("fps_battle_royale".into()), false),
            ("steam880".into(), Some("fps_battle_royale".into()), false),
        ], "unclassifiable and adult-only games stay out");
        let art_game: Option<String> = sqlx::query_scalar("SELECT category_id FROM game_catalog WHERE source_id='steam800'").fetch_one(&app.db).await.unwrap();
        assert_eq!(art_game, None, "a game titled Art never joins the Art category");
        let linked: Option<String> = sqlx::query_scalar("SELECT category_id FROM game_catalog WHERE source_id='steam730'").fetch_one(&app.db).await.unwrap();
        assert_eq!(linked.as_deref(), Some("counter-strike-2"), "the seeded category is linked by title");
        let choice = choices(&app, "q=racer").await;
        assert_eq!(choice["categories"][0]["id"], "steam500");
        let mut tx = app.db.begin().await.unwrap();
        assert_eq!(select(&mut tx, "steam500").await.unwrap(), "steam500");
        assert_eq!(select(&mut tx, "steam840").await.unwrap(), "steam840");
        // A rhythm game named like a staff Music category joins it, but never gives it art.
        sqlx::query("INSERT INTO stream_categories(id,name,genre) VALUES('live-music','Live Music','music')").execute(&mut *tx).await.unwrap();
        assert_eq!(select(&mut tx, "steam850").await.unwrap(), "live-music");
        tx.commit().await.unwrap();
        // Wikidata knows two of them: the chosen one keeps its category, the unused one is taken over.
        let mut racer = game("Q200", "Synthetic Racer", "racing video game", "");
        racer["steam"] = json!({"value":"500"});
        // Action-adventure maps to no group, so these two have only Steam's genre to go on.
        let mut climber = game("Q320", "Synthetic Climber", "action-adventure game", "");
        climber["steam"] = json!({"value":"920"});
        // Wikidata calls these platformers, Steam shooters: the specific genre wins either way.
        let mut gunner = game("Q340", "Synthetic Gunner", "platform game", "");
        gunner["steam"] = json!({"value":"940"});
        // Wikidata holds app 880 under another title; Steam's same-title platformer then stays.
        let mut echo = game("Q350", "Synthetic Echo: Remastered", "first-person shooter", "");
        echo["steam"] = json!({"value":"880"});
        *wikidata.lock().unwrap() = json!({"results":{"bindings":[racer, game("Q300","Synthetic Farm","farming simulation game",""), game("Q310","Synthetic Jumper","platform game",""), climber, game("Q330","Synthetic Sprinter","action-adventure game",""), gunner, echo]}});
        tick_at(&app, &format!("{base}/sparql")).await.unwrap();
        let merged: Vec<(String, Option<String>, Option<i64>)> = sqlx::query_as("SELECT source_id,category_id,steam_app_id FROM game_catalog WHERE source_id IN ('Q200','Q300','steam500','steam600') ORDER BY source_id").fetch_all(&app.db).await.unwrap();
        assert_eq!(merged, vec![
            ("Q200".into(), Some("steam500".into()), None),
            ("Q300".into(), None, Some(600)),
            ("steam500".into(), Some("steam500".into()), Some(500)),
        ]);
        let genres = "SELECT source_id,suggested_genre,steam_app_id FROM game_catalog WHERE source_id IN ('Q310','Q320','Q330','Q340','steam610','steam920','steam930','steam940') ORDER BY source_id";
        let found: Vec<(String, Option<String>, Option<i64>)> = sqlx::query_as(genres).fetch_all(&app.db).await.unwrap();
        assert_eq!(found, vec![
            ("Q310".into(), Some("fps_battle_royale".into()), Some(610)),
            ("Q320".into(), None, Some(920)),
            ("Q330".into(), None, None),
            ("Q340".into(), Some("speedrunning".into()), Some(940)),
        ], "Wikidata keeps the genre of the Steam entry it takes over");
        // Steam lists the games after Wikidata: by app id, or by title when Wikidata has no app id.
        late.lock().unwrap().extend([item(920, "Synthetic Climber", &[699], &[]), item(930, "Synthetic Sprinter", &[1663], &[]), item(940, "Synthetic Gunner", &[1663], &[]), item(875, "Synthetic Echo", &[1625], &[])]);
        sqlx::query("UPDATE game_catalog_sync SET steam_next_run_at=now(),steam_cursor=0").execute(&app.db).await.unwrap();
        steam::tick_at(&app, &base, "test-key").await.unwrap();
        let expected: Vec<(String, Option<String>, Option<i64>)> = vec![
            ("Q310".into(), Some("fps_battle_royale".into()), Some(610)),
            ("Q320".into(), Some("sports_racing".into()), Some(920)),
            ("Q330".into(), Some("fps_battle_royale".into()), Some(930)),
            ("Q340".into(), Some("fps_battle_royale".into()), Some(940)),
        ];
        assert_eq!(sqlx::query_as::<_, (String, Option<String>, Option<i64>)>(genres).fetch_all(&app.db).await.unwrap(), expected, "no second entry for the same game");
        let echoes: Vec<String> = sqlx::query_scalar("SELECT source_id FROM game_catalog WHERE name LIKE 'Synthetic Echo%' ORDER BY source_id").fetch_all(&app.db).await.unwrap();
        assert_eq!(echoes, ["Q350", "steam875"], "nothing deleted for an entry that can't be inserted");
        // The next Wikidata sweep keeps Steam's genre where its own settle none.
        sqlx::query("UPDATE game_catalog_sync SET next_run_at=now()").execute(&app.db).await.unwrap();
        tick_at(&app, &format!("{base}/sparql")).await.unwrap();
        assert_eq!(sqlx::query_as::<_, (String, Option<String>, Option<i64>)>(genres).fetch_all(&app.db).await.unwrap(), expected);
        assert_eq!(choices(&app, "q=climber").await["categories"][0]["id"], "wikidata-q320");
        // Art: Steam's cover first, else SteamGridDB (only from its file host). Never Art or Coding, but
        // a rhythm game's own Music category gets its cover.
        sqlx::query("UPDATE stream_categories SET image_manual=true WHERE id='minecraft'").execute(&app.db).await.unwrap();
        let sources = art::Sources { steam: &base, grid: &format!("{base}/grid"), grid_files: &format!("{base}/files/"), grid_key: "test-key" };
        for _ in 0..4 {
            art::tick_at(&app, &sources).await.unwrap();
        }
        let art: Vec<(String, String)> = sqlx::query_as("SELECT id,image_key FROM stream_categories WHERE image_key IS NOT NULL ORDER BY id").fetch_all(&app.db).await.unwrap();
        assert_eq!(art.iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["counter-strike-2", "steam500", "steam840"]);
        assert!(art.iter().all(|a| a.1.starts_with("categories/") && a.1.ends_with("@600")));
        let site: i64 = sqlx::query_scalar("SELECT count(*) FROM media_objects WHERE kind='category_art' AND owner_id IS NULL AND delete_after IS NULL").fetch_one(&app.db).await.unwrap();
        assert_eq!(site, 6, "two sizes each, kept");
        let tried: Option<bool> = sqlx::query_scalar("SELECT image_checked_at IS NULL FROM stream_categories WHERE id='art'").fetch_one(&app.db).await.unwrap();
        assert_eq!(tried, Some(true), "non-game categories are never searched by name");
        let tried: Option<bool> = sqlx::query_scalar("SELECT image_checked_at IS NULL FROM stream_categories WHERE id='live-music'").fetch_one(&app.db).await.unwrap();
        assert_eq!(tried, Some(true), "a staff Music category never takes a game's cover");
        // Automatic art is checked again weekly: an unchanged cover stays, a new one replaces it.
        let key = "SELECT image_key FROM stream_categories WHERE id='counter-strike-2'";
        let week = "UPDATE stream_categories SET image_checked_at=now()-interval '8 days' WHERE id='counter-strike-2'";
        let before: String = sqlx::query_scalar(key).fetch_one(&app.db).await.unwrap();
        sqlx::query(week).execute(&app.db).await.unwrap();
        art::tick_at(&app, &sources).await.unwrap();
        assert_eq!(sqlx::query_scalar::<_, String>(key).fetch_one(&app.db).await.unwrap(), before);
        // A failing full-size cover never falls back to the smaller file on a re-check.
        *red.lock().unwrap() = 0;
        sqlx::query(week).execute(&app.db).await.unwrap();
        art::tick_at(&app, &sources).await.unwrap();
        assert_eq!(sqlx::query_scalar::<_, String>(key).fetch_one(&app.db).await.unwrap(), before, "kept through an outage");
        *red.lock().unwrap() = 3;
        art::tick_at(&app, &sources).await.unwrap();
        assert_eq!(sqlx::query_scalar::<_, String>(key).fetch_one(&app.db).await.unwrap(), before, "not before a week");
        sqlx::query(week).execute(&app.db).await.unwrap();
        art::tick_at(&app, &sources).await.unwrap();
        let after: String = sqlx::query_scalar(key).fetch_one(&app.db).await.unwrap();
        assert_ne!(after, before, "the new cover replaces the old");
        let old = format!("{}/%", before.split_once('@').unwrap().0);
        let (gone, kept): (bool, bool) = sqlx::query_as("SELECT bool_and(delete_after IS NOT NULL),(SELECT bool_and(delete_after IS NULL) FROM media_objects WHERE key LIKE $2) FROM media_objects WHERE key LIKE $1")
            .bind(&old).bind(format!("{}/%", after.split_once('@').unwrap().0)).fetch_one(&app.db).await.unwrap();
        assert!(gone && kept, "the old cover is queued for deletion, the new one kept");
        let mut conn = app.db.acquire().await.unwrap();
        let file = |k: &str| format!("{}/600.webp", k.split_once('@').unwrap().0);
        assert!(crate::media::in_use(&mut conn, &file(&after)).await.unwrap(), "cleanup sees category art");
        assert!(!crate::media::in_use(&mut conn, &file(&before)).await.unwrap());
        let response = crate::router(app.clone())
            .oneshot(Request::builder().uri("/api/discovery/browse").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let browse: Value = serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
        let tile = browse["genres"].as_array().unwrap().iter().flat_map(|g| g["categories"].as_array().unwrap()).find(|c| c["id"] == "counter-strike-2").unwrap().clone();
        assert!(tile["image"]["300"].as_str().unwrap().ends_with("/300.webp"));
        assert!(tile["image"]["600"].as_str().unwrap().ends_with("/600.webp"));
    })
    .await;
    server.abort();
    db.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&admin)
        .await
        .unwrap();
    result.unwrap();
}
