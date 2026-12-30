//! Creator storefronts phase 1 (docs/STOREFRONTS.md): booths, listings, file checks and the
//! ClamAV scan (against a fake clamd speaking INSTREAM), public booth pages and listing reports.
use super::chat::{call, person};
use super::*;

/// A fake clamd: flags any stream containing "EICAR", otherwise answers OK.
async fn fake_clamd() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let mut command = [0u8; 10];
                socket.read_exact(&mut command).await.unwrap();
                assert_eq!(&command, b"zINSTREAM\0");
                let mut data = Vec::new();
                loop {
                    let n = socket.read_u32().await.unwrap() as usize;
                    if n == 0 {
                        break;
                    }
                    let mut chunk = vec![0; n];
                    socket.read_exact(&mut chunk).await.unwrap();
                    data.extend(chunk);
                }
                let reply: &[u8] = if data.windows(5).any(|w| w == b"EICAR") {
                    b"stream: Eicar-Test-Signature FOUND\0"
                } else {
                    b"stream: OK\0"
                };
                socket.write_all(reply).await.unwrap();
            });
        }
    });
    addr
}
async fn put_file(e: &Env, token: &str, path: &str, body: Vec<u8>) -> StatusCode {
    let request = Request::builder()
        .method("PUT")
        .uri(path)
        .header("origin", &e.app.config.origin)
        .header("cookie", format!("sver_dev={token}"))
        .extension(ConnectInfo("127.0.0.1:1234".parse::<SocketAddr>().unwrap()))
        .body(Body::from(body))
        .unwrap();
    sver::router(e.app.clone())
        .oneshot(request)
        .await
        .unwrap()
        .status()
}
/// Uploads one file version and runs the scan; returns the booth as Studio sees it afterwards.
async fn upload(e: &Env, token: &str, product: &str, name: &str, bytes: Vec<u8>) -> Value {
    let (status, started) = call(
        e,
        "POST",
        &format!("/api/me/store/products/{product}/files"),
        Some(token),
        json!({"filename": name}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let url = started["upload"]["url"].as_str().unwrap();
    assert_eq!(put_file(e, token, url, bytes).await, StatusCode::OK);
    let id = started["id"].as_str().unwrap();
    let (status, queued) = call(
        e,
        "POST",
        &format!("/api/me/store/files/{id}/complete"),
        Some(token),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{queued}");
    while sver::store::scan_one(&e.app).await.unwrap() {}
    call(e, "GET", "/api/me/booth", Some(token), Value::Null)
        .await
        .1
}
fn file_of<'a>(booth: &'a Value, product: &str) -> &'a Value {
    &booth["products"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == product)
        .unwrap()["files"][0]
}
/// Adds a 96×96 PNG preview image to a listing; returns the booth as Studio sees it.
async fn add_image(e: &Env, token: &str, product: &str) -> (StatusCode, Value) {
    let image = image::RgbImage::from_fn(96, 96, |x, y| image::Rgb([x as u8, y as u8, 90]));
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut body = b"--img\r\nContent-Disposition: form-data; name=\"file\"; filename=\"p.png\"\r\nContent-Type: image/png\r\n\r\n".to_vec();
    body.extend(png.into_inner());
    body.extend(b"\r\n--img--\r\n");
    let request = Request::builder()
        .method("POST")
        .uri(format!("/api/me/store/products/{product}/images"))
        .header("content-type", "multipart/form-data; boundary=img")
        .header("cookie", format!("sver_dev={token}"))
        .header("origin", &e.app.config.origin)
        .extension(ConnectInfo("127.0.0.1:1234".parse::<SocketAddr>().unwrap()))
        .body(Body::from(body))
        .unwrap();
    let response = sver::router(e.app.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
async fn make_seller(e: &Env, id: &str, name: &str) -> String {
    let token = person(e, id, name, true).await;
    for statement in [
        "UPDATE users SET mfa_enabled=true,mfa_secret='synthetic' WHERE id=$1",
        "UPDATE sessions SET mfa_verified=true WHERE user_id=$1",
        "INSERT INTO payout_accounts(user_id,stripe_account,details_submitted) VALUES($1,'acct_test_'||$1,true)",
    ] {
        sqlx::query(statement)
            .bind(id)
            .execute(&e.app.db)
            .await
            .unwrap();
    }
    token
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn booths_list_scanned_files_and_take_reports() {
    let (admin, db, schema) = isolated_database().await;
    let root = std::env::temp_dir().join(format!("sver-store-{}", uuid::Uuid::new_v4().simple()));
    let private = root.join("private");
    std::fs::create_dir_all(&private).unwrap();
    let mut config = Config::from_env().unwrap();
    config.resend_key.clear();
    config.videos.storage = sver::media::Storage::Filesystem(private.clone());
    config.media.storage = sver::media::Storage::Filesystem(root.join("public"));
    config.store_clamd = Some(fake_clamd().await);
    let app = App::new(db.clone(), config).await.unwrap();
    let e = synthetic_owner(app, Arc::new(Mutex::new(Media::default()))).await;

    // Selling needs the earning rule: 2FA and finished payout setup.
    let plain = person(&e, "st-plain", "PlainViewer", true).await;
    let (status, _) = call(
        &e,
        "PUT",
        "/api/me/booth",
        Some(&plain),
        json!({"open": true}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let seller = make_seller(&e, "st-seller", "BoothSeller").await;
    let (status, booth) = call(
        &e,
        "PUT",
        "/api/me/booth",
        Some(&seller),
        json!({"open": true}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{booth}");
    assert_eq!(booth["booth"]["status"], "OPEN");
    assert_eq!(booth["sales_open"], false, "store sales start switched off");

    // Listings: $3 minimum, a known license, slugs fixed and unique per booth.
    let listing = |price: i64, license: &str| json!({"title": "Neon Alerts Pack", "description": "Six alerts.", "price_cents": price, "license": license, "compatibility": ["OBS"]});
    for (body, why) in [
        (listing(299, "PERSONAL"), "under $3"),
        (listing(500, "RESALE"), "unknown license"),
    ] {
        let (status, _) = call(&e, "POST", "/api/me/store/products", Some(&seller), body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{why}");
    }
    call(
        &e,
        "POST",
        "/api/me/store/products",
        Some(&seller),
        listing(500, "ON_STREAM"),
    )
    .await;
    let (_, booth) = call(
        &e,
        "POST",
        "/api/me/store/products",
        Some(&seller),
        listing(700, "PERSONAL"),
    )
    .await;
    let products = booth["products"].as_array().unwrap();
    assert_eq!(products.len(), 2);
    assert_eq!(products[0]["slug"], "neon-alerts-pack-2");
    assert_eq!(products[1]["slug"], "neon-alerts-pack");
    let (pack, draft) = (
        products[1]["id"].as_str().unwrap().to_string(),
        products[0]["id"].as_str().unwrap().to_string(),
    );
    let list = |id: &str| {
        let body = json!({"title": "Neon Alerts Pack", "description": "Six alerts.", "price_cents": 500, "license": "ON_STREAM", "compatibility": ["OBS"], "status": "LISTED"});
        let (token, path) = (seller.clone(), format!("/api/me/store/products/{id}"));
        let e = &e;
        async move { call(e, "PATCH", &path, Some(&token), body).await.0 }
    };
    assert_eq!(
        list(&pack).await,
        StatusCode::BAD_REQUEST,
        "no scanned file yet"
    );

    // A file is checked and scanned before the listing can go live.
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), b"overlay frame pixels"].concat();
    let booth = upload(&e, &seller, &pack, "frame.png", png.clone()).await;
    assert_eq!(file_of(&booth, &pack)["status"], "CLEAN", "{booth}");
    assert_eq!(file_of(&booth, &pack)["version"], 1);
    assert_eq!(list(&pack).await, StatusCode::OK);
    // Preview images are removed by their key, which has a slash in it.
    let (status, booth) = add_image(&e, &seller, &pack).await;
    assert_eq!(status, StatusCode::OK, "{booth}");
    let images = |booth: &Value| {
        booth["products"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == pack.as_str())
            .unwrap()["images"]
            .clone()
    };
    let key = images(&booth)[0]["key"].as_str().unwrap().to_string();
    assert!(key.starts_with("setup/"), "{key}");
    let (status, booth) = call(
        &e,
        "DELETE",
        &format!("/api/me/store/products/{pack}/images/{key}"),
        Some(&seller),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{booth}");
    assert_eq!(images(&booth), json!([]));
    // What passed was copied to its own key; the staged upload is deleted once its link expired.
    assert_eq!(sver::store::maintain(&e.app).await.unwrap(), 0);
    e.sql("UPDATE store_file_deletions SET created_at=now()-interval '20 minutes' WHERE storage_key LIKE 'store-uploads/%'")
        .await;
    assert!(sver::store::maintain(&e.app).await.unwrap() > 0);
    assert_eq!(
        std::fs::read_dir(private.join("store-uploads"))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(
        std::fs::read_dir(private.join("store").join(&pack))
            .unwrap()
            .count(),
        1
    );
    let booth = upload(
        &e,
        &seller,
        &draft,
        "setup.exe",
        b"MZ\x90\x00 program".to_vec(),
    )
    .await;
    assert_eq!(
        file_of(&booth, &draft)["status"],
        "REJECTED",
        "unsupported type"
    );
    let eicar = [b"\x89PNG\r\n\x1a\n".as_slice(), b"EICAR test"].concat();
    let booth = upload(&e, &seller, &draft, "art.png", eicar).await;
    assert_eq!(file_of(&booth, &draft)["status"], "REJECTED");
    assert_eq!(
        file_of(&booth, &draft)["note"],
        "A virus scan flagged this file."
    );
    assert_eq!(
        file_of(&booth, &draft)["version"],
        2,
        "each upload is a version"
    );
    let booth = upload(&e, &seller, &draft, "art.zip", png.clone()).await;
    assert_eq!(
        file_of(&booth, &draft)["note"],
        "The file name doesn't match the file. Name it for what it is, such as .zip or .png.",
        "a picture named as a ZIP"
    );

    // Another booth can't sell an exact copy.
    let copier = make_seller(&e, "st-copier", "BoothCopier").await;
    call(
        &e,
        "PUT",
        "/api/me/booth",
        Some(&copier),
        json!({"open": true}),
    )
    .await;
    let (_, theirs) = call(
        &e,
        "POST",
        "/api/me/store/products",
        Some(&copier),
        listing(400, "PERSONAL"),
    )
    .await;
    let copy = theirs["products"][0]["id"].as_str().unwrap().to_string();
    let theirs = upload(&e, &copier, &copy, "frame.png", png).await;
    assert_eq!(file_of(&theirs, &copy)["status"], "REJECTED");
    assert_eq!(
        file_of(&theirs, &copy)["note"],
        "Another booth already sells this exact file."
    );

    // The public booth shows listed items with a clean file; drafts stay hidden.
    let (status, public) = call(&e, "GET", "/api/store/BoothSeller", None, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{public}");
    assert_eq!(public["products"].as_array().unwrap().len(), 1);
    assert_eq!(public["sales_open"], false);
    // The owner has the same shape as elsewhere: avatar sizes (none yet) and faction, for the theme.
    assert_eq!(public["owner"]["username"], "BoothSeller");
    assert!(public["owner"]["avatar"].is_null());
    assert!(public["owner"].as_object().unwrap().contains_key("faction"));
    assert!(
        public["owner"]
            .as_object()
            .unwrap()
            .contains_key("theme_variant")
    );
    let (status, item) = call(
        &e,
        "GET",
        "/api/store/boothseller/neon-alerts-pack",
        None,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{item}");
    assert_eq!(item["file"]["filename"], "frame.png");
    assert_eq!(item["can_report"], false, "signed out");
    let (status, _) = call(
        &e,
        "GET",
        "/api/store/BoothSeller/neon-alerts-pack-2",
        None,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "drafts aren't public");

    // Anyone but the seller can report a listing; staff removal takes it down until restored.
    let report = |token: String| {
        let body = json!({"target_type": "store_product", "target_id": pack, "reason": "spam"});
        let e = &e;
        async move { call(e, "POST", "/api/reports", Some(&token), body).await.0 }
    };
    assert_eq!(
        report(seller.clone()).await,
        StatusCode::NOT_FOUND,
        "own listing"
    );
    assert_eq!(report(plain.clone()).await, StatusCode::OK);
    let mut tx = e.app.db.begin().await.unwrap();
    let removed = sver::store::remove_listing(&mut tx, &pack).await.unwrap();
    assert_eq!(removed["previous"], "VISIBLE");
    tx.commit().await.unwrap();
    let (status, _) = call(
        &e,
        "GET",
        "/api/store/BoothSeller/neon-alerts-pack",
        None,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "removed by staff");
    assert_eq!(list(&pack).await, StatusCode::CONFLICT, "can't be relisted");
    let mut tx = e.app.db.begin().await.unwrap();
    sver::store::restore(&mut tx, &pack, "VISIBLE")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // A closed booth is gone from the public; deleting a listing deletes its files.
    call(
        &e,
        "PUT",
        "/api/me/booth",
        Some(&seller),
        json!({"open": false}),
    )
    .await;
    let (status, _) = call(&e, "GET", "/api/store/BoothSeller", None, Value::Null).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let stored = private.join("store").join(&pack);
    assert!(stored.exists());
    let delete = || {
        let (token, path) = (seller.clone(), format!("/api/me/store/products/{pack}"));
        let e = &e;
        async move { call(e, "DELETE", &path, Some(&token), Value::Null).await.0 }
    };
    assert_eq!(delete().await, StatusCode::CONFLICT, "open report");
    sqlx::query("UPDATE reports SET status='DISMISSED' WHERE target_id=$1")
        .bind(&pack)
        .execute(&e.app.db)
        .await
        .unwrap();
    assert_eq!(delete().await, StatusCode::OK);
    sver::store::maintain(&e.app).await.unwrap();
    assert_eq!(
        std::fs::read_dir(&stored).map(|d| d.count()).unwrap_or(0),
        0
    );

    std::fs::remove_dir_all(&root).ok();
    db.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&admin)
        .await
        .unwrap();
}
