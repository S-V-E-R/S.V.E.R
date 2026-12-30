//! Module 9 acceptance (docs/BEACONS.md "Done when") against real FFmpeg output.
use super::chat::{call, person};
use super::*;

async fn fetch(app: &App, path: &str, cookie: Option<&str>) -> (StatusCode, Vec<u8>) {
    let mut request = Request::builder()
        .uri(path)
        .extension(ConnectInfo("127.0.0.1:1234".parse::<SocketAddr>().unwrap()));
    if let Some(cookie) = cookie {
        request = request.header("cookie", format!("{}={cookie}", app.config.cookie_name()));
    }
    let response = sver::router(app.clone())
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    (
        status,
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
}
async fn put_bytes(e: &Env, path: &str, body: Vec<u8>) -> StatusCode {
    let request = Request::builder()
        .method("PUT")
        .uri(path)
        .header("origin", &e.app.config.origin)
        .header("cookie", format!("sver_dev={}", e.cookie))
        .extension(ConnectInfo("127.0.0.1:1234".parse::<SocketAddr>().unwrap()))
        .body(Body::from(body))
        .unwrap();
    sver::router(e.app.clone())
        .oneshot(request)
        .await
        .unwrap()
        .status()
}
fn ffmpeg(args: &[&str]) {
    let out = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .output()
        .expect("FFmpeg is required for Beacon acceptance");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
/// A landscape test video carrying location, device and editing metadata the output must drop.
fn source(path: &std::path::Path, seconds: &str, size: &str) {
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        &format!("testsrc2=size={size}:rate=25"),
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440",
        "-t",
        seconds,
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-g",
        "25",
        "-bf",
        "0",
        "-c:a",
        "aac",
        "-shortest",
        "-metadata",
        "location=+40.7128-074.0060/",
        "-metadata",
        "com.apple.quicktime.make=SyntheticPhone",
        "-metadata",
        "title=Private working title",
        "-metadata",
        "creation_time=2026-01-01T00:00:00Z",
        "-movflags",
        "+use_metadata_tags",
        path.to_str().unwrap(),
    ]);
}
fn probe(path: &std::path::Path) -> Value {
    let out = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}
/// A grayscale frame at 216×384 for comparing the watermarked copy against the clean one.
fn frame(path: &std::path::Path, at: f64) -> Vec<u8> {
    let out = std::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-ss",
            &format!("{at:.3}"),
            "-i",
        ])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "scale=216:384,format=gray",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert_eq!(out.stdout.len(), 216 * 384);
    out.stdout
}
/// Mean difference where one corner's mark sits on a 216x384 frame. The left mark spans about
/// 6-43% of the width and the right one 43-80%, so only each mark's outer part is compared.
fn corner_difference(a: &[u8], b: &[u8], corner: sver::beacons::watermark::Corner) -> f64 {
    use sver::beacons::watermark::Corner::*;
    let (x0, x1) = match corner {
        TopLeft | BottomLeft => (13, 70),
        TopRight | BottomRight => (112, 172),
    };
    let (y0, y1) = match corner {
        TopLeft | TopRight => (22, 46),
        BottomLeft | BottomRight => (272, 296),
    };
    let mut total = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            total += (a[y * 216 + x] as f64 - b[y * 216 + x] as f64).abs();
        }
    }
    total / ((x1 - x0) * (y1 - y0)) as f64
}
async fn work(app: &App) {
    while sver::beacons::worker::run_one(app).await.unwrap() {}
}
async fn beacon(e: &Env, id: &str) -> Value {
    sqlx::query_scalar("SELECT to_jsonb(b) FROM beacons b WHERE id=$1")
        .bind(id)
        .fetch_one(&e.app.db)
        .await
        .unwrap()
}

async fn clip_visibility(e: &Env, id: &str, visibility: &str) {
    sqlx::query("UPDATE videos SET visibility=$2 WHERE id=$1")
        .bind(id)
        .bind(visibility)
        .execute(&e.app.db)
        .await
        .unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn beacons_publish_watermark_count_and_remove() {
    let (admin, db, schema) = isolated_database().await;
    let root = std::env::temp_dir().join(format!("sver-beacons-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(root.join("private")).unwrap();
    let fake = Arc::new(Mutex::new(Media::default()));
    let mut config = Config::from_env().unwrap();
    config.resend_key.clear();
    config.videos.storage = sver::media::Storage::Filesystem(root.join("private"));
    config.media.storage = sver::media::Storage::Filesystem(root.join("public"));
    // A fake CDN that records what it was asked to purge.
    let purge = axum::Router::new().route(
        "/purge",
        axum::routing::post(|axum::Json(body): axum::Json<Value>| async move {
            let files = body["files"].as_array().cloned().unwrap_or_default();
            PURGED.lock().unwrap().extend(
                files
                    .into_iter()
                    .filter_map(|f| f.as_str().map(str::to_owned)),
            );
            axum::Json(json!({"success": true}))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    config.take_down.purge_url = format!("http://{}/purge", listener.local_addr().unwrap());
    config.take_down.purge_token = "synthetic-purge".into();
    tokio::spawn(async move { axum::serve(listener, purge).await.unwrap() });
    config.beacons.uploads = true;
    config.beacons.tuning.likes_per_user_hour = 4;
    config.beacons.tuning.taps_per_ip_hour = 2;
    config.beacons.tuning.guest_sessions_per_network_hour = 2;
    let app = App::new(db.clone(), config).await.unwrap();
    let e = synthetic_owner(app, fake).await;
    let viewer = person(&e, "bc-viewer", "BeaconViewer", true).await;
    let other = person(&e, "bc-other", "OtherCreator", true).await;

    // A clip of the channel: a 16:9 MP4 like the clip worker produces.
    let clip_file = root.join("clip.mp4");
    source(&clip_file, "8", "640x360");
    let clip = uuid::Uuid::new_v4().to_string();
    std::fs::create_dir_all(root.join("private").join(&clip)).unwrap();
    std::fs::copy(
        &clip_file,
        root.join("private").join(&clip).join("clip.mp4"),
    )
    .unwrap();
    sqlx::query("INSERT INTO videos(id,owner_id,clipper_id,kind,status,approval,visibility,title,category,genre,started_at,duration_ms,mp4_key) VALUES($1,'stream-owner','bc-viewer','CLIP','READY','APPROVED','PUBLIC','Big play','Minecraft','sandbox',now(),8000,$2)")
        .bind(&clip).bind(format!("{clip}/clip.mp4")).execute(&db).await.unwrap();
    let crop = json!({"x":0.3,"y":0.0,"width":0.3164});
    let create = |request: &str| json!({"source":"CLIP","clip_id":clip,"crop":crop,"title":"Clutch round","request_id":request});

    // Only people who have streamed at least once can post.
    let first = uuid::Uuid::new_v4().to_string();
    let (status, _) = e
        .request("POST", "/api/me/beacons", create(&first), true, true, false)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,ended_at,confirmed_live_at) VALUES('bc-b1','stream-owner','p',1,'ENDED','s','s','c',now()-interval '1 day',now()-interval '1 day',now()-interval '1 day',now()-interval '20 hours',now()-interval '1 day')").await;
    let studio = e.call("GET", "/api/me/beacons", Value::Null).await;
    assert_eq!(studio["eligible"], true);
    assert_eq!(studio["clips"][0]["id"], clip);

    // From a clip: a chosen 9:16 crop, one durable job, and idempotent retries of the request.
    let created = e.call("POST", "/api/me/beacons", create(&first)).await;
    let id = created["id"].as_str().unwrap().to_string();
    assert_eq!(
        e.call("POST", "/api/me/beacons", create(&first)).await["id"],
        id
    );
    assert_eq!(beacon(&e, &id).await["status"], "PROCESSING");
    // A crashed lease is recovered and the job still runs exactly once.
    e.sql("UPDATE beacon_jobs SET lease_until=now()-interval '1 second',lease_token='dead'")
        .await;
    work(&e.app).await;
    let row = beacon(&e, &id).await;
    assert_eq!(row["status"], "PUBLISHED", "{row}");
    assert_eq!(row["clipper_id"], "bc-viewer");
    assert_eq!(
        e.call("GET", "/api/me/beacons", Value::Null).await["last_crop"],
        crop
    );
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT beacon_approved FROM videos WHERE id=$1")
            .bind(&clip)
            .fetch_one(&db)
            .await
            .unwrap()
    );

    // Auto Beacons: approving a waiting clip makes nothing until the streamer opts in; then the
    // approval posts it in their last crop, once, and the approval stands either way.
    let waiting = |id: &str| {
        let id = id.to_string();
        let db = db.clone();
        let key = format!("{clip}/clip.mp4");
        async move {
            sqlx::query("INSERT INTO videos(id,owner_id,kind,status,approval,visibility,title,category,genre,started_at,duration_ms,mp4_key) VALUES($1,'stream-owner','CLIP','READY','PENDING','PUBLIC','Victory','Minecraft','sandbox',now(),8000,$2)")
                .bind(&id).bind(key).execute(&db).await.unwrap();
        }
    };
    let approve = json!({"approve":true,"reason":"Approved in Creator Studio"});
    let off = uuid::Uuid::new_v4().to_string();
    waiting(&off).await;
    let approved = e
        .call(
            "POST",
            &format!("/api/videos/{off}/approval"),
            approve.clone(),
        )
        .await;
    assert_eq!(approved["beacon"], Value::Null, "off by default");
    let mut settings = e.call("GET", "/api/me/videos", Value::Null).await["settings"].clone();
    assert_eq!(settings["auto_beacons"], false);
    settings["auto_beacons"] = json!(true);
    e.call("PUT", "/api/me/videos", settings.clone()).await;
    let on = uuid::Uuid::new_v4().to_string();
    waiting(&on).await;
    let approved = e
        .call(
            "POST",
            &format!("/api/videos/{on}/approval"),
            approve.clone(),
        )
        .await;
    let auto = approved["beacon"]
        .as_str()
        .expect("posted as a Beacon")
        .to_string();
    let made = beacon(&e, &auto).await;
    assert_eq!(made["clip_id"], on.as_str());
    assert_eq!(made["crop"], crop, "the streamer's last crop");
    assert_eq!(made["publish"], true);
    assert_eq!(made["status"], "PROCESSING");
    let again = e
        .call("POST", &format!("/api/videos/{on}/approval"), approve)
        .await;
    assert_eq!(again["beacon"], Value::Null, "one Beacon per clip");
    // Out of the way of the daily limit and feed checks below.
    for sql in [
        "DELETE FROM beacon_jobs WHERE beacon_id=$1",
        "DELETE FROM beacons WHERE id=$1",
    ] {
        sqlx::query(sql).bind(&auto).execute(&db).await.unwrap();
    }
    settings["auto_beacons"] = json!(false);
    e.call("PUT", "/api/me/videos", settings).await;

    // Outputs: 9:16 H.264/AAC at 1080×1920 and 720×1280, fast start, metadata stripped.
    let private = root.join("private");
    let hd = private.join(row["mp4_key"].as_str().unwrap());
    let sd = private.join(row["mp4_small_key"].as_str().unwrap());
    let clean = private.join(row["clean_key"].as_str().unwrap());
    assert!(
        private
            .join(row["thumbnail_key"].as_str().unwrap())
            .exists()
    );
    for (path, width, height) in [(&hd, 1080, 1920), (&sd, 720, 1280), (&clean, 1080, 1920)] {
        let info = probe(path);
        let video = info["streams"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["codec_type"] == "video")
            .unwrap();
        assert_eq!(
            (
                video["width"].as_i64().unwrap(),
                video["height"].as_i64().unwrap()
            ),
            (width, height)
        );
        assert_eq!(video["codec_name"], "h264");
        assert!(
            info["streams"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["codec_name"] == "aac")
        );
        let tags = info["format"]["tags"].to_string().to_lowercase();
        for leaked in [
            "location",
            "syntheticphone",
            "private working title",
            "creation_time",
            "encoder",
        ] {
            assert!(!tags.contains(leaked), "{leaked} survived in {tags}");
        }
        // Fast start: the moov box precedes the media data.
        let bytes = std::fs::read(path).unwrap();
        let moov = bytes.windows(4).position(|w| w == b"moov").unwrap();
        let mdat = bytes.windows(4).position(|w| w == b"mdat").unwrap();
        assert!(moov < mdat);
    }
    // The watermark sits in the planned corner, then moves to the next one.
    let seed: i64 = sqlx::query_scalar("SELECT seed FROM beacons WHERE id=$1")
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap();
    let steps = sver::beacons::watermark::plan(seed, 8000, 3000, 6000);
    for (at, corner) in [
        (0.3, steps[0].1),
        (steps[1].0 as f64 / 1000.0 + 0.4, steps[1].1),
    ] {
        let (marked, plain) = (frame(&hd, at), frame(&clean, at));
        let here = corner_difference(&marked, &plain, corner);
        use sver::beacons::watermark::Corner::*;
        for elsewhere in [TopLeft, TopRight, BottomRight, BottomLeft]
            .into_iter()
            .filter(|c| *c != corner)
        {
            let there = corner_difference(&marked, &plain, elsewhere);
            assert!(
                here > there * 3.0 + 0.5,
                "watermark not in {corner:?} at {at}: {here} vs {there} in {elsewhere:?}"
            );
        }
    }

    // Public copies play with a ticket; the clean copy only for its creator.
    let page = call(&e, "GET", &format!("/api/beacons/{id}"), None, Value::Null)
        .await
        .1;
    let hd_url = page["playback"]["hd"].as_str().unwrap().to_string();
    assert_eq!(fetch(&e.app, &hd_url, None).await.0, StatusCode::OK);
    assert_eq!(
        fetch(&e.app, &hd_url.replace("q=hd", "q=clean"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &e,
            "POST",
            &format!("/api/beacons/{id}/download"),
            Some(&viewer),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let clean_url = e
        .call("POST", &format!("/api/beacons/{id}/download"), Value::Null)
        .await["url"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, body) = fetch(&e.app, &clean_url, Some(&e.cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, std::fs::read(&clean).unwrap());
    assert_eq!(
        fetch(&e.app, &clean_url, Some(&viewer)).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        fetch(&e.app, &clean_url, None).await.0,
        StatusCode::FORBIDDEN
    );

    // Vertical export: the creator asks for a captioned copy; only they can download it.
    let export_path = format!("/api/beacons/{id}/export");
    assert_eq!(
        call(
            &e,
            "POST",
            &export_path,
            Some(&viewer),
            json!({"caption":"Mine now"})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        e.request(
            "POST",
            &export_path,
            json!({"caption":"Big win 🔥"}),
            true,
            true,
            false
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        e.request(
            "POST",
            &format!("{export_path}/download"),
            Value::Null,
            true,
            true,
            false
        )
        .await
        .0,
        StatusCode::BAD_REQUEST,
        "nothing to download before an export is made"
    );
    e.call(
        "POST",
        &export_path,
        json!({"caption":"The clutch round that won the season"}),
    )
    .await;
    let studio = e.call("GET", "/api/me/beacons", Value::Null).await;
    let mine = |studio: &Value| {
        studio["beacons"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["beacon"]["id"] == id.as_str())
            .unwrap()["export"]
            .clone()
    };
    assert_eq!(mine(&studio)["making"], true);
    work(&e.app).await;
    let exported = mine(&e.call("GET", "/api/me/beacons", Value::Null).await);
    assert_eq!(exported["ready"], true, "{exported}");
    assert_eq!(exported["making"], false);
    assert_eq!(exported["caption"], "The clutch round that won the season");
    let row = beacon(&e, &id).await;
    let export = private.join(row["export_key"].as_str().unwrap());
    let info = probe(&export);
    let video = info["streams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["codec_type"] == "video")
        .unwrap();
    assert_eq!(
        (video["width"].as_i64(), video["height"].as_i64()),
        (Some(1080), Some(1920))
    );
    assert_eq!(video["codec_name"], "h264");
    assert!(
        info["streams"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["codec_name"] == "aac")
    );
    let tags = info["format"]["tags"].to_string().to_lowercase();
    assert!(
        !tags.contains("encoder") && !tags.contains("location"),
        "{tags}"
    );
    let bytes = std::fs::read(&export).unwrap();
    let moov = bytes.windows(4).position(|w| w == b"moov").unwrap();
    let mdat = bytes.windows(4).position(|w| w == b"mdat").unwrap();
    assert!(moov < mdat, "fast start");
    // The caption band sits near the top, the middle of the frame is untouched, and the moving
    // watermark is in the same planned corner as on the public copy.
    let (marked, plain) = (frame(&export, 0.3), frame(&clean, 0.3));
    let band = |y0: usize, y1: usize| {
        let mut total = 0.0;
        for y in y0..y1 {
            for x in 40..176 {
                total += (marked[y * 216 + x] as f64 - plain[y * 216 + x] as f64).abs();
            }
        }
        total / ((y1 - y0) * 136) as f64
    };
    assert!(band(50, 96) > 20.0, "caption band: {}", band(50, 96));
    assert!(band(160, 240) < 3.0, "middle: {}", band(160, 240));
    let here = corner_difference(&marked, &plain, steps[0].1);
    for elsewhere in [
        sver::beacons::watermark::Corner::BottomLeft,
        sver::beacons::watermark::Corner::BottomRight,
    ]
    .into_iter()
    .filter(|c| *c != steps[0].1)
    {
        let there = corner_difference(&marked, &plain, elsewhere);
        assert!(
            here > there * 3.0 + 0.5,
            "watermark not in {:?}: {here} vs {there} in {elsewhere:?}",
            steps[0].1
        );
    }
    assert!(
        row["hashes"].as_array().unwrap().len() >= 5,
        "the export's hash is kept"
    );
    let export_url = e
        .call("POST", &format!("{export_path}/download"), Value::Null)
        .await["url"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, body) = fetch(&e.app, &export_url, Some(&e.cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, bytes);
    assert_eq!(
        fetch(&e.app, &export_url, Some(&viewer)).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        fetch(&e.app, &export_url, None).await.0,
        StatusCode::FORBIDDEN
    );
    // Each ticket opens only its own file.
    for url in [
        export_url.replace("q=export", "q=hd"),
        export_url.replace("q=export", "q=clean"),
        clean_url.replace("q=clean", "q=export"),
        hd_url.replace("q=hd", "q=export"),
    ] {
        assert_eq!(
            fetch(&e.app, &url, Some(&e.cookie)).await.0,
            StatusCode::NOT_FOUND,
            "{url}"
        );
    }
    assert_eq!(
        call(
            &e,
            "POST",
            &format!("{export_path}/download"),
            Some(&viewer),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // A new export replaces the old file; an empty caption leaves only the watermark.
    e.call("POST", &export_path, json!({"caption":""})).await;
    work(&e.app).await;
    let again = beacon(&e, &id).await;
    assert_ne!(again["export_key"], row["export_key"]);
    assert!(!export.exists(), "the previous export is deleted");
    let plain_export = private.join(again["export_key"].as_str().unwrap());
    let (marked, plain) = (frame(&plain_export, 0.3), frame(&clean, 0.3));
    let mut top = 0.0;
    for y in 50..96 {
        for x in 40..176 {
            top += (marked[y * 216 + x] as f64 - plain[y * 216 + x] as f64).abs();
        }
    }
    assert!(
        top / (46.0 * 136.0) < 3.0,
        "no caption band without a caption"
    );

    // Uploads: the server's own probe decides. Not a video, too long and too big never publish.
    let upload = |title: &str| json!({"source":"UPLOAD","title":title,"category_id":"art","request_id":uuid::Uuid::new_v4().to_string()});
    let fake_video = e
        .call("POST", "/api/me/beacons", upload("Not a video"))
        .await;
    let fake_id = fake_video["id"].as_str().unwrap().to_string();
    assert_eq!(
        e.request(
            "POST",
            &format!("/api/beacons/{fake_id}/complete"),
            Value::Null,
            true,
            true,
            false
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        put_bytes(
            &e,
            fake_video["upload"]["url"].as_str().unwrap(),
            b"<html>video.mp4</html>".repeat(100)
        )
        .await,
        StatusCode::OK
    );
    e.call(
        "POST",
        &format!("/api/beacons/{fake_id}/complete"),
        Value::Null,
    )
    .await;
    let long_file = root.join("long.mov");
    source(&long_file, "62", "320x180");
    let long = e.call("POST", "/api/me/beacons", upload("Too long")).await;
    let long_id = long["id"].as_str().unwrap().to_string();
    put_bytes(
        &e,
        long["upload"]["url"].as_str().unwrap(),
        std::fs::read(&long_file).unwrap(),
    )
    .await;
    e.call(
        "POST",
        &format!("/api/beacons/{long_id}/complete"),
        Value::Null,
    )
    .await;
    let big = e.call("POST", "/api/me/beacons", upload("Too big")).await;
    let big_id = big["id"].as_str().unwrap().to_string();
    let big_path = private.join(format!("beacons/{big_id}/upload"));
    std::fs::create_dir_all(big_path.parent().unwrap()).unwrap();
    std::fs::File::create(&big_path)
        .unwrap()
        .set_len(200 * 1024 * 1024 + 1)
        .unwrap();
    e.call(
        "POST",
        &format!("/api/beacons/{big_id}/complete"),
        Value::Null,
    )
    .await;
    let tall_file = root.join("tall.mp4");
    source(&tall_file, "6", "480x360");
    let good = e
        .call("POST", "/api/me/beacons", upload("Workbench build"))
        .await;
    let good_id = good["id"].as_str().unwrap().to_string();
    put_bytes(
        &e,
        good["upload"]["url"].as_str().unwrap(),
        std::fs::read(&tall_file).unwrap(),
    )
    .await;
    e.call(
        "POST",
        &format!("/api/beacons/{good_id}/complete"),
        Value::Null,
    )
    .await;
    // WebM uploads work like MP4 and MOV ones.
    let webm_file = root.join("good.webm");
    ffmpeg(&[
        "-i",
        tall_file.to_str().unwrap(),
        "-c:v",
        "libvpx",
        "-deadline",
        "realtime",
        "-c:a",
        "libopus",
        webm_file.to_str().unwrap(),
    ]);
    let webm = e
        .call("POST", "/api/me/beacons", upload("WebM build"))
        .await;
    let webm_id = webm["id"].as_str().unwrap().to_string();
    put_bytes(
        &e,
        webm["upload"]["url"].as_str().unwrap(),
        std::fs::read(&webm_file).unwrap(),
    )
    .await;
    e.call(
        "POST",
        &format!("/api/beacons/{webm_id}/complete"),
        Value::Null,
    )
    .await;
    work(&e.app).await;
    assert_eq!(beacon(&e, &webm_id).await["status"], "PUBLISHED");
    e.call("DELETE", &format!("/api/beacons/{webm_id}"), Value::Null)
        .await;
    assert_eq!(
        beacon(&e, &fake_id).await["failure"],
        "That file isn't a video we can read."
    );
    assert_eq!(
        beacon(&e, &long_id).await["failure"],
        "Beacons are 5–60 seconds long."
    );
    assert_eq!(
        beacon(&e, &big_id).await["failure"],
        "Videos can be up to 200 MB."
    );
    for failed in [&fake_id, &long_id, &big_id] {
        assert_eq!(beacon(&e, failed).await["status"], "FAILED");
    }
    let good_row = beacon(&e, &good_id).await;
    assert_eq!(good_row["status"], "PUBLISHED");
    assert_eq!(
        good_row["upload_key"],
        Value::Null,
        "the upload is removed once processed"
    );
    let original = private.join(format!("beacons/{good_id}/upload"));
    assert!(!original.exists());
    // The signed link lasts an hour: a file put back with it goes once the link has expired.
    std::fs::write(&original, b"put back").unwrap();
    e.sql("UPDATE beacon_objects SET deleted_at=now()-interval '65 minutes' WHERE key LIKE '%/upload' AND deleted_at IS NOT NULL")
        .await;
    sver::beacons::worker::maintain(&e.app).await.unwrap();
    assert!(!original.exists());
    // Uploads are padded, not stretched: the 4:3 picture keeps black bars above and below
    // (rows 0-110 of 384). Rows 24-46 are skipped, where a top-corner watermark may sit.
    let padded = frame(&private.join(good_row["mp4_key"].as_str().unwrap()), 1.0);
    assert!(padded[..216 * 20].iter().all(|p| *p < 24));
    assert!(padded[216 * 50..216 * 100].iter().all(|p| *p < 24));

    // A Take It Down blocklist match never publishes, including a retry of the same file.
    let blocked = e
        .call("POST", "/api/me/beacons", upload("Blocked copy"))
        .await;
    let blocked_id = blocked["id"].as_str().unwrap().to_string();
    put_bytes(
        &e,
        blocked["upload"]["url"].as_str().unwrap(),
        std::fs::read(&tall_file).unwrap(),
    )
    .await;
    let hash: String = sqlx::query_scalar("SELECT hashes[1] FROM beacons WHERE id=$1")
        .bind(&good_id)
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO blocked_media_hashes(hash) VALUES($1)")
        .bind(&hash)
        .execute(&db)
        .await
        .unwrap();
    e.call(
        "POST",
        &format!("/api/beacons/{blocked_id}/complete"),
        Value::Null,
    )
    .await;
    work(&e.app).await;
    assert_eq!(
        beacon(&e, &blocked_id).await["failure"],
        "This video can't be published."
    );
    e.call(
        "POST",
        &format!("/api/beacons/{blocked_id}/retry"),
        Value::Null,
    )
    .await;
    work(&e.app).await;
    assert_eq!(beacon(&e, &blocked_id).await["status"], "FAILED");
    sqlx::query("DELETE FROM blocked_media_hashes WHERE hash=$1")
        .bind(&hash)
        .execute(&db)
        .await
        .unwrap();

    // Ten a day; failures give their slot back.
    e.sql("INSERT INTO beacons(id,owner_id,source,status,title,seed,request_key) SELECT gen_random_uuid()::text,'stream-owner','CLIP','DELETED','Filler',1,gen_random_uuid()::text FROM generate_series(1,8)").await;
    assert_eq!(
        e.call("GET", "/api/me/beacons", Value::Null).await["remaining"],
        0
    );
    let (status, body) = e
        .request(
            "POST",
            "/api/me/beacons",
            create(&uuid::Uuid::new_v4().to_string()),
            true,
            true,
            false,
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    e.sql("DELETE FROM beacons WHERE title='Filler'").await;

    // The feed: followed, faction and fair-rotation sources; signed out sees the rotation only.
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,ended_at,confirmed_live_at) VALUES('bc-b2','bc-other','q',1,'ENDED','s','s','c',now(),now(),now(),now(),now())").await;
    e.sql("INSERT INTO faction_members(user_id,faction,chosen_at,joined_at) VALUES('bc-viewer','glint',now(),now()),('bc-other','glint',now(),now())").await;
    for n in 0..3 {
        sqlx::query("INSERT INTO beacons(id,owner_id,source,status,title,seed,request_key,published_at,duration_ms) VALUES($1,'bc-other','CLIP','PUBLISHED',$2,1,$1,now()-make_interval(mins=>$3),6000)")
            .bind(uuid::Uuid::new_v4().to_string()).bind(format!("Other {n}")).bind(n).execute(&db).await.unwrap();
    }
    // Huge view and like counts never move a Beacon up.
    e.sql("UPDATE beacons SET views=1000000,likes=1000000 WHERE title='Other 2'")
        .await;
    let guest = call(&e, "GET", "/api/beacons/feed?seed=abc", None, Value::Null)
        .await
        .1;
    let owners: Vec<String> = guest["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["channel"]["username"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(owners.len(), 5);
    // Every creator gets a turn before anyone gets a second.
    assert_ne!(owners[0], owners[1]);
    let others: Vec<&str> = guest["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["channel"]["username"] == "OtherCreator")
        .map(|i| i["beacon"]["title"].as_str().unwrap())
        .collect();
    assert_eq!(others, ["Other 0", "Other 1", "Other 2"]);
    let mine = call(
        &e,
        "GET",
        "/api/beacons/feed?seed=abc",
        Some(&viewer),
        Value::Null,
    )
    .await
    .1;
    // The viewer's faction source leads with the faction creator before the rotation.
    assert_eq!(mine["items"][0]["channel"]["username"], "OtherCreator");
    // Faction tabs: only Beacons tagged to that faction when they were made, in the rotation.
    let tab = |faction: &'static str| {
        let e = &e;
        async move {
            call(
                e,
                "GET",
                &format!("/api/beacons/feed?seed=abc&faction={faction}"),
                None,
                Value::Null,
            )
            .await
        }
    };
    let glint = tab("glint").await.1;
    let tagged: Vec<&str> = glint["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["channel"]["username"].as_str().unwrap())
        .collect();
    assert_eq!(tagged, ["OtherCreator"; 3], "{glint}");
    assert!(tab("myria").await.1["items"].as_array().unwrap().is_empty());
    assert_eq!(tab("nope").await.0, StatusCode::NOT_FOUND);
    e.sql("UPDATE faction_members SET faction='myria' WHERE user_id='bc-other'")
        .await;
    assert_eq!(
        tab("glint").await.1["items"].as_array().unwrap().len(),
        3,
        "a later switch doesn't move old Beacons"
    );
    e.sql("UPDATE faction_members SET faction='glint' WHERE user_id='bc-other'")
        .await;
    // Comments: verified accounts, the owner's chat rules, no links, blocks, deletes, reports.
    let target = glint["items"][0]["beacon"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let path = format!("/api/beacons/{target}/comments");
    let comment = |token: &str, body: &str| {
        let (e, token, path, body) = (&e, token.to_string(), path.clone(), body.to_string());
        async move { call(e, "POST", &path, Some(&token), json!({"body": body})).await }
    };
    let (status, posted) = comment(&viewer, "Great clip!").await;
    assert_eq!(status, StatusCode::OK, "{posted}");
    assert_eq!(posted["count"], 1);
    assert_eq!(posted["comments"][0]["body"], "Great clip!");
    assert_eq!(
        comment(&viewer, "see example.com").await.0,
        StatusCode::BAD_REQUEST,
        "no links"
    );
    assert_eq!(comment(&viewer, "").await.0, StatusCode::BAD_REQUEST);
    let comment_id = posted["comments"][0]["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &e,
        "POST",
        "/api/reports",
        Some(&other),
        json!({"target_type": "beacon_comment", "target_id": comment_id, "reason": "spam"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "comments can be reported");
    e.sql("INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('bc-other','bc-viewer')")
        .await;
    assert_eq!(
        comment(&viewer, "hello?").await.0,
        StatusCode::NOT_FOUND,
        "not across a block"
    );
    e.sql("DELETE FROM user_blocks WHERE blocker_id='bc-other' AND blocked_id='bc-viewer'")
        .await;
    let (status, left) = call(
        &e,
        "DELETE",
        &format!("{path}/{comment_id}"),
        Some(&other),
        Value::Null,
    )
    .await;
    assert_eq!(
        (status, &left["count"]),
        (StatusCode::OK, &json!(0)),
        "the owner deletes"
    );
    e.sql("DELETE FROM reports WHERE target_type='beacon_comment'")
        .await;
    call(
        &e,
        "PUT",
        "/api/beacons/mutes/OtherCreator",
        Some(&viewer),
        Value::Null,
    )
    .await;
    let muted = call(
        &e,
        "GET",
        "/api/beacons/feed?seed=abc",
        Some(&viewer),
        Value::Null,
    )
    .await
    .1;
    assert!(
        muted["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["channel"]["username"] != "OtherCreator")
    );
    call(
        &e,
        "DELETE",
        "/api/beacons/mutes/OtherCreator",
        Some(&viewer),
        Value::Null,
    )
    .await;
    // 18+ Beacons appear only for viewers who passed the gate.
    e.sql("UPDATE beacons SET mature=true WHERE title='Other 1'")
        .await;
    let gated = call(&e, "GET", "/api/beacons/feed?seed=abc", None, Value::Null)
        .await
        .1;
    assert!(
        gated["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["beacon"]["title"] != "Other 1")
    );
    // Signed in, the account's age decides with no prompt; only guests confirm.
    let shows = |page: &Value| {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["beacon"]["title"] == "Other 1")
    };
    let adult = call(
        &e,
        "GET",
        "/api/beacons/feed?seed=abc",
        Some(&viewer),
        Value::Null,
    )
    .await
    .1;
    assert!(shows(&adult), "an adult account isn't asked");
    let guest = call(
        &e,
        "GET",
        "/api/beacons/feed?seed=abc&age_ack=true",
        None,
        Value::Null,
    )
    .await
    .1;
    assert!(shows(&guest), "a guest who confirmed");
    e.sql("UPDATE users SET date_of_birth=current_date-interval '15 years' WHERE id='bc-viewer'")
        .await;
    let minor = call(
        &e,
        "GET",
        "/api/beacons/feed?seed=abc&age_ack=true",
        Some(&viewer),
        Value::Null,
    )
    .await
    .1;
    assert!(!shows(&minor), "an under-18 account can't click past it");
    e.sql("UPDATE users SET date_of_birth='1990-01-01' WHERE id='bc-viewer'")
        .await;
    // One 18+ Beacon by its link: the same rule covers its page, its file and its heartbeat. The mobile
    // app has no age check of its own (docs/MOBILE.md "App Links").
    e.sql("UPDATE beacons SET mature=true").await;
    let link = format!("/api/beacons/{id}?age_ack=true");
    let beat = json!({"browser_id":uuid::Uuid::new_v4().to_string(),"media_time":0.0,"visible":true,"age_ack":true});
    let unconfirmed = call(&e, "GET", &format!("/api/beacons/{id}"), None, Value::Null).await;
    assert_eq!(unconfirmed.0, StatusCode::FORBIDDEN);
    assert_eq!(
        unconfirmed.1["error"], "Confirm that you are 18 or older to watch.",
        "the app looks for this wording to offer Log in"
    );
    let adult = call(
        &e,
        "GET",
        &format!("/api/beacons/{id}"),
        Some(&viewer),
        Value::Null,
    )
    .await;
    assert_eq!(adult.0, StatusCode::OK, "{:?}", adult.1);
    let file = adult.1["playback"]["sd"].as_str().unwrap();
    assert_eq!(fetch(&e.app, file, Some(&viewer)).await.0, StatusCode::OK);
    for birth in [
        "UPDATE users SET date_of_birth=current_date-interval '15 years' WHERE id='bc-viewer'",
        "UPDATE users SET date_of_birth=NULL WHERE id='bc-viewer'",
    ] {
        e.sql(birth).await;
        let refused = call(&e, "GET", &link, Some(&viewer), Value::Null).await;
        assert_eq!(refused.0, StatusCode::FORBIDDEN, "{birth}");
        assert_eq!(
            refused.1["error"], "This Beacon is for viewers aged 18 and over.",
            "{birth}"
        );
        assert_eq!(
            fetch(&e.app, file, Some(&viewer)).await.0,
            StatusCode::FORBIDDEN,
            "a ticket issued before is no way round it: {birth}"
        );
        assert_eq!(
            call(
                &e,
                "POST",
                &format!("/api/beacons/{id}/beat"),
                Some(&viewer),
                beat.clone()
            )
            .await
            .0,
            StatusCode::FORBIDDEN,
            "{birth}"
        );
    }
    e.sql("UPDATE users SET date_of_birth='1990-01-01' WHERE id='bc-viewer'")
        .await;
    e.sql("UPDATE beacons SET mature=false").await;

    // Views: 3 seconds of visible, advancing playback from a counted session, once a day.
    let beat_path = format!("/api/beacons/{id}/beat");
    assert_eq!(
        call(
            &e,
            "POST",
            &beat_path,
            Some(&viewer),
            json!({"media_time":0.0,"visible":true})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let browser = uuid::Uuid::new_v4().to_string();
    let beat =
        |at: f64, visible: bool| json!({"browser_id":browser,"media_time":at,"visible":visible});
    let first = call(&e, "POST", &beat_path, Some(&viewer), beat(0.0, true)).await;
    assert_eq!(first.1["counted"], false, "{first:?}");
    // Hidden-tab playback earns nothing.
    e.sql("UPDATE beacon_playback SET updated_at=now()-interval '4 seconds'")
        .await;
    assert_eq!(
        call(&e, "POST", &beat_path, Some(&viewer), beat(4.0, false))
            .await
            .1["counted"],
        false
    );
    e.sql("UPDATE beacon_playback SET updated_at=now()-interval '4 seconds',media_time=0")
        .await;
    assert_eq!(
        call(&e, "POST", &beat_path, Some(&viewer), beat(4.0, true))
            .await
            .1["counted"],
        true
    );
    e.sql("UPDATE beacon_playback SET updated_at=now()-interval '4 seconds'")
        .await;
    call(&e, "POST", &beat_path, Some(&viewer), beat(7.9, true)).await;
    assert_eq!(beacon(&e, &id).await["views"], 1);
    // The creator's own playback is never counted.
    let own = e
        .call(
            "POST",
            &beat_path,
            json!({"browser_id":browser,"media_time":1.0,"visible":true}),
        )
        .await;
    assert_eq!(own["recorded"], false);
    // Guests can mint browser IDs, so new guest sessions are capped per network.
    let guest = |b: &str| json!({"browser_id": b, "media_time": 0.0, "visible": true});
    let (first, second) = (id_like(), id_like());
    for b in [&first, &second, &first] {
        assert_eq!(
            call(&e, "POST", &beat_path, None, guest(b)).await.0,
            StatusCode::OK
        );
    }
    assert_eq!(
        call(&e, "POST", &beat_path, None, guest(&id_like()))
            .await
            .0,
        StatusCode::TOO_MANY_REQUESTS,
        "a third new guest session from one network"
    );

    // Likes: signed in only, one per account, can be taken back, rate-limited.
    let like = format!("/api/beacons/{id}/like");
    assert_eq!(
        call(&e, "PUT", &like, None, Value::Null).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&e, "PUT", &like, Some(&viewer), Value::Null).await.1["likes"],
        1
    );
    assert_eq!(
        call(&e, "PUT", &like, Some(&viewer), Value::Null).await.1["likes"],
        1
    );
    assert_eq!(
        call(&e, "DELETE", &like, Some(&viewer), Value::Null)
            .await
            .1["likes"],
        0
    );
    call(&e, "PUT", &like, Some(&viewer), Value::Null).await;
    assert_eq!(
        call(&e, "PUT", &like, Some(&viewer), Value::Null).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );

    // Live now jumps to the stream; the tap becomes a live join once that session is counted.
    let tap = format!("/api/beacons/{id}/live");
    assert_eq!(
        call(
            &e,
            "POST",
            &tap,
            Some(&viewer),
            json!({"browser_id":browser})
        )
        .await
        .1["live"],
        false
    );
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,confirmed_live_at) VALUES('bc-live','stream-owner','p',2,'LIVE','s','s','c',now(),now(),now(),now())").await;
    let feed = call(
        &e,
        "GET",
        "/api/beacons/feed?seed=abc",
        Some(&viewer),
        Value::Null,
    )
    .await
    .1;
    assert!(
        feed["live"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["username"] == "Streamer")
    );
    let jumped = call(
        &e,
        "POST",
        &tap,
        Some(&viewer),
        json!({"browser_id":browser}),
    )
    .await
    .1;
    assert_eq!(jumped["url"], "/Streamer/live");
    // Taps are limited per network too, since guests can mint browser IDs.
    let tapped = |b: String| json!({"browser_id": b});
    assert_eq!(
        call(&e, "POST", &tap, None, tapped(id_like())).await.0,
        StatusCode::OK
    );
    assert_eq!(
        call(&e, "POST", &tap, None, tapped(id_like())).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    e.sql("INSERT INTO playback_leases(broadcast_id,viewer_key,expires_at,level) VALUES('bc-live','u:bc-viewer',now()+interval '1 minute','counted')").await;
    sver::beacons::worker::maintain(&e.app).await.unwrap();
    assert_eq!(
        call(
            &e,
            "PUT",
            "/api/follows/Streamer",
            Some(&viewer),
            Value::Null
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &e,
            "POST",
            &format!("/api/beacons/{id}/followed"),
            Some(&viewer),
            Value::Null
        )
        .await
        .1["recorded"],
        true
    );
    let studio = e.call("GET", "/api/me/beacons", Value::Null).await;
    let stats = &studio["beacons"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["beacon"]["id"] == id)
        .unwrap()["stats"];
    assert_eq!(stats["live_joins"], 1, "{stats}");
    assert_eq!(stats["follows"], 1);
    assert_eq!(stats["completions"], 1);

    // Where Beacons appear: home shelf, channel tab, search and link previews.
    assert!(
        call(&e, "GET", "/api/beacons/shelf", None, Value::Null)
            .await
            .1["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["beacon"]["id"] == id)
    );
    assert!(
        call(
            &e,
            "GET",
            "/api/channels/Streamer/beacons",
            None,
            Value::Null
        )
        .await
        .1["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["beacon"]["id"] == id)
    );
    assert!(
        call(&e, "GET", "/api/search?q=Clutch", None, Value::Null)
            .await
            .1["beacons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["beacon"]["id"] == id)
    );
    let share = call(
        &e,
        "GET",
        &format!("/api/beacons/{id}/share"),
        None,
        Value::Null,
    )
    .await
    .1;
    assert_eq!(
        share["url"],
        format!("{}/beacons/{id}", e.app.config.origin)
    );
    assert!(
        share["thumbnail"]
            .as_str()
            .unwrap()
            .contains("/thumbnail?ticket=")
    );
    // What a search engine needs to list the video, and the sitemap that leads it there.
    assert!(share["uploaded_at"].is_string() && share["duration_ms"].as_i64().unwrap() > 0);
    let map = call(&e, "GET", "/api/discovery/sitemap", None, Value::Null).await;
    assert!(map.1["beacons"].as_array().unwrap().contains(&json!(id)));
    // A clip Beacon follows its source clip: while the clip isn't public, only its owner sees it.
    {
        let watch = format!("/api/beacons/{id}");
        let comments = format!("/api/beacons/{id}/comments");
        let preview = format!("/api/beacons/{id}/share");
        let origin = e.app.config.origin.to_string();
        let (status, body) = call(&e, "GET", &watch, None, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let playback = body["playback"]["hd"].as_str().unwrap().to_string();
        let thumbnail = share["thumbnail"].as_str().unwrap().replace(&origin, "");
        for url in [&playback, &thumbnail] {
            assert_eq!(fetch(&e.app, url, None).await.0, StatusCode::OK);
        }
        clip_visibility(&e, &clip, "SUBSCRIBERS").await;
        let map = call(&e, "GET", "/api/discovery/sitemap", None, Value::Null).await;
        assert!(!map.1["beacons"].as_array().unwrap().contains(&json!(id)));
        let lists = [
            ("/api/beacons/shelf", "items"),
            ("/api/channels/Streamer/beacons", "items"),
            ("/api/search?q=Clutch", "beacons"),
            ("/api/beacons/feed?seed=abc", "items"),
        ];
        let viewers: [Option<&str>; 2] = [None, Some(&viewer)];
        for who in viewers {
            for (path, key) in lists {
                let (status, body) = call(&e, "GET", path, who, Value::Null).await;
                assert_eq!(status, StatusCode::OK, "{path}: {body}");
                let items = body[key].as_array().unwrap();
                assert!(items.iter().all(|i| i["beacon"]["id"] != id), "{path}");
            }
            for path in [&watch, &preview, &comments] {
                let (status, _) = call(&e, "GET", path, who, Value::Null).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            }
            // Tickets handed out earlier stop working too, the 7-day share ticket included.
            for url in [&playback, &thumbnail] {
                let (status, _) = fetch(&e.app, url, who).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{url}");
            }
        }
        let comment = json!({"body":"Nice one"});
        let (status, _) = call(&e, "POST", &comments, Some(&viewer), comment).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        // The owner still previews it, Studio says why nobody else can, and the clip isn't offered.
        let mine = e.call("GET", &watch, Value::Null).await;
        assert_eq!(mine["is_owner"], true, "{mine}");
        let (status, _) = e
            .request("GET", &comments, Value::Null, true, true, false)
            .await;
        assert_eq!(status, StatusCode::OK);
        let studio = e.call("GET", "/api/me/beacons", Value::Null).await;
        let listed = studio["beacons"].as_array().unwrap();
        let item = listed.iter().find(|i| i["beacon"]["id"] == id).unwrap();
        assert_eq!(item["clip_restricted"], true);
        let clips = studio["clips"].as_array().unwrap();
        assert!(clips.iter().all(|c| c["id"] != clip));
        let fresh = uuid::Uuid::new_v4().to_string();
        let (status, body) = e
            .request("POST", "/api/me/beacons", create(&fresh), true, true, false)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body:?}");
        // The refusal is about the clip's visibility, not the daily limit.
        assert!(format!("{body:?}").contains("Only public clips can become Beacons."));
        // Public again: everything is back without touching the Beacon.
        clip_visibility(&e, &clip, "PUBLIC").await;
        let (_, body) = call(&e, "GET", "/api/beacons/shelf", None, Value::Null).await;
        let items = body["items"].as_array().unwrap();
        assert!(items.iter().any(|i| i["beacon"]["id"] == id));
        let (status, _) = call(&e, "GET", &watch, None, Value::Null).await;
        assert_eq!(status, StatusCode::OK);
        let studio = e.call("GET", "/api/me/beacons", Value::Null).await;
        let listed = studio["beacons"].as_array().unwrap();
        let item = listed.iter().find(|i| i["beacon"]["id"] == id).unwrap();
        assert_eq!(item["clip_restricted"], false);
        // Auto Beacons skip a clip that isn't public; the approval itself still goes through.
        let videos = e.call("GET", "/api/me/videos", Value::Null).await;
        let mut settings = videos["settings"].clone();
        settings["auto_beacons"] = json!(true);
        e.call("PUT", "/api/me/videos", settings.clone()).await;
        let subs = uuid::Uuid::new_v4().to_string();
        waiting(&subs).await;
        clip_visibility(&e, &subs, "SUBSCRIBERS").await;
        let approve = json!({"approve":true,"reason":"Approved in Creator Studio"});
        let approved = e
            .call("POST", &format!("/api/videos/{subs}/approval"), approve)
            .await;
        assert_eq!(approved["beacon"], Value::Null, "not a public clip");
        settings["auto_beacons"] = json!(false);
        e.call("PUT", "/api/me/videos", settings).await;
    }
    // Link previews are cached by the sites that show them, so their ticket lasts days.
    let raw = share["mp4"]
        .as_str()
        .unwrap()
        .split("ticket=")
        .nth(1)
        .unwrap();
    let sealed: String = url::form_urlencoded::parse(format!("t={raw}").as_bytes())
        .next()
        .unwrap()
        .1
        .into_owned();
    let ticket: Value =
        serde_json::from_str(&sver::security::unseal(&e.app, "beacon-ticket", &sealed).unwrap())
            .unwrap();
    assert!(ticket["until"].as_i64().unwrap() > chrono::Utc::now().timestamp() + 6 * 24 * 3600);

    // A charity link shows only while its approval stands, under the name staff approved.
    e.sql("INSERT INTO charity_links(url,charity_name,status) VALUES('https://charity.example/give','Synthetic Relief','approved')")
        .await;
    sqlx::query("UPDATE beacons SET charity_name='Typed name',charity_url='https://charity.example/give' WHERE id=$1")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    let path = format!("/api/beacons/{id}");
    let (_, shown) = call(&e, "GET", &path, None, Value::Null).await;
    assert!(
        shown.to_string().contains("Synthetic Relief") && !shown.to_string().contains("Typed name"),
        "{shown}"
    );
    e.sql("UPDATE charity_links SET status='rejected' WHERE url='https://charity.example/give'")
        .await;
    let (_, shown) = call(&e, "GET", &path, None, Value::Null).await;
    assert!(!shown.to_string().contains("charity.example"), "{shown}");

    // Reports reach the admin queue; the Beacon keeps playing until staff act.
    let (status, _) = call(
        &e,
        "POST",
        "/api/reports",
        Some(&viewer),
        json!({"target_type":"beacon","target_id":id,"reason":"spam"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        call(&e, "GET", &format!("/api/beacons/{id}"), None, Value::Null)
            .await
            .0,
        StatusCode::OK
    );
    let staff = person(&e, "bc-staff", "BeaconStaff", true).await;
    e.sql("UPDATE users SET mfa_enabled=true,mfa_secret='synthetic' WHERE id='bc-staff'")
        .await;
    e.sql("UPDATE sessions SET mfa_verified=true WHERE user_id='bc-staff'")
        .await;
    e.sql("INSERT INTO staff_roles(user_id,role) VALUES('bc-staff','admin')")
        .await;
    let queue = call(&e, "GET", "/api/admin/reports", Some(&staff), Value::Null)
        .await
        .1;
    assert!(queue.to_string().contains(&id), "{queue}");
    assert_eq!(
        call(
            &e,
            "POST",
            &format!("/api/admin/beacons/{id}/hide"),
            Some(&viewer),
            json!({"hidden":true,"reason":"Under review"})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (status, body) = call(
        &e,
        "POST",
        &format!("/api/admin/beacons/{id}/hide"),
        Some(&staff),
        json!({"hidden":true,"reason":"Under review"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        call(&e, "GET", &format!("/api/beacons/{id}"), None, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    call(
        &e,
        "POST",
        &format!("/api/admin/beacons/{id}/hide"),
        Some(&staff),
        json!({"hidden":false,"reason":"Cleared"}),
    )
    .await;
    // Hidden for two reasons at once, it returns only when both have ended, whichever ends first.
    let flag = async || {
        let mut tx = db.begin().await.unwrap();
        sver::media::frames::flag(&mut tx, &format!("beacon:{id}"), "image:synthetic")
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };
    let dismiss_report = async || {
        let path = format!("/api/admin/reports/beacon/{id}/actions");
        let body = json!({"action":"dismiss","note":"A different video"});
        let (status, body) = call(&e, "POST", &path, Some(&staff), body).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    };
    let hidden = async || beacon(&e, &id).await["hidden"].as_bool().unwrap();
    // Staff hide it and return it to the feeds during the request, then a match hides it again.
    let request = removal_request(&e, "TID-TWO-1", &id).await;
    let path = format!("/api/admin/beacons/{id}/hide");
    for hide in [true, false] {
        let body = json!({"hidden":hide,"reason":"Synthetic check"});
        let (status, body) = call(&e, "POST", &path, Some(&staff), body).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    flag().await;
    dismiss_report().await;
    assert!(hidden().await, "the request is still under review");
    dismiss(&e, &staff, &request).await;
    assert!(!hidden().await);
    // A request that repeats a dismissed one doesn't keep it hidden.
    flag().await;
    let request = removal_request(&e, "TID-TWO-2", &id).await;
    dismiss_report().await;
    assert!(!hidden().await);
    dismiss(&e, &staff, &request).await;
    let request = removal_request(&e, "TID-TWO-3", &id).await;
    flag().await;
    dismiss(&e, &staff, &request).await;
    assert!(hidden().await, "a possible copy still waits for staff");
    dismiss_report().await;
    assert!(!hidden().await);
    // One whose account is gone never returns, even with nothing else holding it.
    let mut tx = db.begin().await.unwrap();
    sqlx::query("UPDATE beacons SET hidden=true,owner_id=NULL WHERE id=$1")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .unwrap();
    sver::beacons::review::unhide(&mut tx, &id, &json!({"previous":false}))
        .await
        .unwrap();
    let kept: bool = sqlx::query_scalar("SELECT hidden FROM beacons WHERE id=$1")
        .bind(&id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(kept);
    tx.rollback().await.unwrap();
    // Opening the evidence or dismissing another report while a Take It Down request is open isn't
    // a decision to keep the Beacon down: dismissing the request brings it back.
    for (number, method, path) in [
        (
            "TID-SEEN-1",
            "GET",
            format!("/api/admin/beacons/{id}/review"),
        ),
        (
            "TID-SEEN-2",
            "POST",
            format!("/api/admin/reports/beacon/{id}/actions"),
        ),
    ] {
        let request = removal_request(&e, number, &id).await;
        let body = json!({"action":"dismiss","note":"Nothing wrong here"});
        let (status, body) = call(&e, method, &path, Some(&staff), body).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(beacon(&e, &id).await["hidden"], true);
        dismiss(&e, &staff, &request).await;
        assert_eq!(beacon(&e, &id).await["hidden"], false, "{path}");
    }
    let (status, body) = call(
        &e,
        "POST",
        &format!("/api/admin/reports/beacon/{id}/actions"),
        Some(&staff),
        json!({"action":"remove_content","note":"reviewed"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(beacon(&e, &id).await["status"], "REMOVED");
    let page = format!("{}/beacons/{id}", e.app.config.origin);
    assert!(
        PURGED.lock().unwrap().contains(&page),
        "staff removal purges the page"
    );
    assert_eq!(
        call(&e, "GET", &format!("/api/beacons/{id}"), None, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // An open Take It Down request keeps the Beacon until staff decide it.
    let request = removal_request(&e, "TID-HELD-1", &id).await;
    let path = format!("/api/beacons/{id}");
    assert_eq!(
        call(&e, "DELETE", &path, Some(&e.cookie), Value::Null)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(beacon(&e, &id).await["status"], "REMOVED");
    dismiss(&e, &staff, &request).await;

    // Deleting removes every rendition, the thumbnail and the clean copy.
    e.call("DELETE", &format!("/api/beacons/{id}"), Value::Null)
        .await;
    work(&e.app).await;
    assert_eq!(beacon(&e, &id).await["status"], "DELETED");
    for path in [&hd, &sd, &clean] {
        assert!(!path.exists());
    }
    assert!(
        !private
            .join(row["thumbnail_key"].as_str().unwrap())
            .exists()
    );
    assert_eq!(fetch(&e.app, &hd_url, None).await.0, StatusCode::FORBIDDEN);

    // A staff removal blocks posting the same video again, and deleting a clip (not a legal
    // removal) removes every Beacon made from it.
    e.sql("UPDATE beacons SET quota=false").await;
    let clip2 = uuid::Uuid::new_v4().to_string();
    std::fs::create_dir_all(root.join("private").join(&clip2)).unwrap();
    std::fs::copy(
        &clip_file,
        root.join("private").join(&clip2).join("clip.mp4"),
    )
    .unwrap();
    sqlx::query("INSERT INTO videos(id,owner_id,clipper_id,kind,status,approval,visibility,title,category,genre,started_at,duration_ms,mp4_key) VALUES($1,'stream-owner','bc-viewer','CLIP','READY','APPROVED','PUBLIC','Big play','Minecraft','sandbox',now(),8000,$2)")
        .bind(&clip2).bind(format!("{clip2}/clip.mp4")).execute(&db).await.unwrap();
    let post = || json!({"source":"CLIP","clip_id":clip2,"crop":crop,"title":"Again","request_id":uuid::Uuid::new_v4().to_string()});
    let first = e.call("POST", "/api/me/beacons", post()).await["id"]
        .as_str()
        .unwrap()
        .to_string();
    work(&e.app).await;
    assert_ne!(beacon(&e, &first).await["status"], "FAILED");
    let mut tx = db.begin().await.unwrap();
    sver::beacons::review::remove(&mut tx, &first)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let again = e.call("POST", "/api/me/beacons", post()).await["id"]
        .as_str()
        .unwrap()
        .to_string();
    work(&e.app).await;
    assert_eq!(
        beacon(&e, &again).await["status"],
        "FAILED",
        "a staff-removed video can't be posted again"
    );
    let request = removal_request(&e, "TID-HELD-2", &again).await;
    let mut tx = db.begin().await.unwrap();
    sver::videos::request_delete(&mut tx, &clip2, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    work(&e.app).await;
    let kept = beacon(&e, &again).await;
    assert_eq!(
        (&kept["status"], &kept["hidden"]),
        (&json!("FAILED"), &json!(true)),
        "a Beacon named in an open request outlives its clip, out of view"
    );
    dismiss(&e, &staff, &request).await;
    work(&e.app).await;
    assert_eq!(
        beacon(&e, &again).await["status"],
        "DELETED",
        "and goes once the request is dismissed"
    );
    assert_eq!(
        beacon(&e, &first).await["status"],
        "DELETED",
        "deleting the clip removes its Beacons"
    );

    // Take It Down on a clip removes every Beacon made from it and blocks its exact copies.
    let from_clip = e
        .call(
            "POST",
            "/api/me/beacons",
            create(&uuid::Uuid::new_v4().to_string()),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    work(&e.app).await;
    let hashes: Vec<String> = sqlx::query_scalar("SELECT unnest(hashes) FROM beacons WHERE id=$1")
        .bind(&from_clip)
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(hashes.len(), 4);
    // While a removal hold is on the clip, its Beacons are out of public view.
    sqlx::query("INSERT INTO video_holds(video_id,kind,reference) VALUES($1,'TAKE_DOWN','1')")
        .bind(&clip)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        call(
            &e,
            "GET",
            &format!("/api/beacons/{from_clip}"),
            None,
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let mut tx = db.begin().await.unwrap();
    sver::videos::review::remove(&mut tx, &clip, true, true)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    work(&e.app).await;
    assert_eq!(beacon(&e, &from_clip).await["status"], "DELETED");
    let blocked: i64 =
        sqlx::query_scalar("SELECT count(*) FROM blocked_media_hashes WHERE hash=ANY($1)")
            .bind(&hashes)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(blocked, 4);

    // Frame matching (docs/TAKE_IT_DOWN.md): the removed Beacon's frames join the removed set,
    // so a re-encoded copy that dodges the exact blocklist is hidden and reported, not published.
    let removed: i64 =
        sqlx::query_scalar("SELECT count(*) FROM removed_frames WHERE source='beacon:'||$1")
            .bind(&from_clip)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(removed > 0, "a legal removal records its frames");
    let copy_file = root.join("copy.mp4");
    ffmpeg(&[
        "-i",
        clip_file.to_str().unwrap(),
        "-vf",
        "scale=480:270",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-crf",
        "32",
        "-g",
        "25",
        "-c:a",
        "aac",
        copy_file.to_str().unwrap(),
    ]);
    let copy = e
        .call("POST", "/api/me/beacons", upload("Re-encoded copy"))
        .await;
    let copy_id = copy["id"].as_str().unwrap().to_string();
    put_bytes(
        &e,
        copy["upload"]["url"].as_str().unwrap(),
        std::fs::read(&copy_file).unwrap(),
    )
    .await;
    e.call(
        "POST",
        &format!("/api/beacons/{copy_id}/complete"),
        Value::Null,
    )
    .await;
    work(&e.app).await;
    let copy_row = beacon(&e, &copy_id).await;
    assert_eq!(
        (copy_row["status"].as_str(), copy_row["hidden"].as_bool()),
        (Some("PUBLISHED"), Some(true)),
        "{copy_row}"
    );
    assert_eq!(
        call(
            &e,
            "GET",
            &format!("/api/beacons/{copy_id}"),
            None,
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let report: (Option<String>, String) = sqlx::query_as("SELECT reporter_id,note FROM reports WHERE target_type='beacon' AND target_id=$1 AND reason='removal_match' AND status='OPEN'")
        .bind(&copy_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(report.0, None, "S.V.E.R files the report itself");
    assert!(report.1.contains("closely match"), "{}", report.1);
    let (status, matches) = call(
        &e,
        "GET",
        "/api/admin/take-it-down",
        Some(&staff),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{matches}");
    assert!(matches["frame_matches"].as_i64().unwrap() >= 1, "{matches}");
    let filtered = call(
        &e,
        "GET",
        "/api/admin/reports?reason=removal_match",
        Some(&staff),
        Value::Null,
    )
    .await
    .1;
    assert!(filtered.to_string().contains(&copy_id), "{filtered}");
    // A near match is not proof: staff dismiss it and the Beacon returns.
    let (status, body) = call(
        &e,
        "POST",
        &format!("/api/admin/reports/beacon/{copy_id}/actions"),
        Some(&staff),
        json!({"action":"dismiss","note":"A different video"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(beacon(&e, &copy_id).await["hidden"], false);
    assert_eq!(
        call(
            &e,
            "GET",
            &format!("/api/beacons/{copy_id}"),
            None,
            Value::Null
        )
        .await
        .0,
        StatusCode::OK
    );
    // Media removed later is compared with what is already published: one removed still from
    // the clip is enough to find the copy again.
    let still = root.join("still.png");
    ffmpeg(&[
        "-ss",
        "2",
        "-i",
        clip_file.to_str().unwrap(),
        "-frames:v",
        "1",
        still.to_str().unwrap(),
    ]);
    let still = image::open(&still).unwrap();
    let hash = sver::media::frames::image_hash(&still).expect("an informative still");
    let mut tx = db.begin().await.unwrap();
    sver::media::frames::removed_hashes(&mut tx, "image:synthetic-still", &[hash])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sver::media::frames::tick(&e.app).await.unwrap();
    assert_eq!(beacon(&e, &copy_id).await["hidden"], true);
    let open: i64 = sqlx::query_scalar("SELECT count(*) FROM reports WHERE target_type='beacon' AND target_id=$1 AND reason='removal_match' AND status='OPEN'")
        .bind(&copy_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(open, 1);
    let unscanned: i64 =
        sqlx::query_scalar("SELECT count(*) FROM removed_frames WHERE NOT scanned")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(unscanned, 0);
    // Deleting a Beacon drops its frames from the comparison set.
    e.call("DELETE", &format!("/api/beacons/{copy_id}"), Value::Null)
        .await;
    work(&e.app).await;
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM frame_hashes WHERE source='beacon:'||$1")
            .bind(&copy_id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(left, 0);
    let _ = other;

    std::fs::remove_dir_all(&root).ok();
    db.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&admin)
        .await
        .unwrap();
}

/// An open Take It Down request naming a Beacon, hidden as a submission hides it.
async fn removal_request(e: &Env, number: &str, beacon: &str) -> String {
    let mut tx = e.app.db.begin().await.unwrap();
    let hidden = sver::beacons::review::hide(&mut tx, beacon).await.unwrap();
    let details = json!({"name":"Synthetic Requester","email":"requester@example.invalid","capacity":"shown","locations":[],"good_faith":true,"signature":"Synthetic Requester","signed_on":"2026-12-01"});
    let seal = |purpose: &str, value: Value| {
        sver::security::seal(&e.app, purpose, &value.to_string()).unwrap()
    };
    sqlx::query("WITH r AS (INSERT INTO take_down_requests(number,email_hash,details) VALUES($1,'synthetic',$2) RETURNING id) INSERT INTO take_down_targets(request_id,kind,target_id,owner_id,snapshot) SELECT id,'beacon',$3,'stream-owner',$4 FROM r")
        .bind(number)
        .bind(seal("take-down-request", details))
        .bind(beacon)
        .bind(seal("take-down-target", json!({"content":null,"previous":hidden})))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    number.into()
}
async fn dismiss(e: &Env, staff: &str, number: &str) {
    let (status, body) = call(
        e,
        "POST",
        &format!("/api/admin/take-it-down/{number}"),
        Some(staff),
        json!({"action":"dismiss","reason":"Synthetic mistaken request"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// URLs the fake CDN was asked to purge.
static PURGED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
/// A fresh guest browser ID.
fn id_like() -> String {
    uuid::Uuid::new_v4().to_string()
}
