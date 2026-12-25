//! Reversible storage quarantine and exact-copy blocking, owned by the media module.
use super::*;
use crate::security;
use base64::{Engine, engine::general_purpose::STANDARD};

pub fn fingerprints(bytes: &[u8], image: &DynamicImage) -> Vec<String> {
    vec![hex(&Sha256::digest(bytes)), pixel_hash(&image.to_rgba8())]
}
/// The hash of an image's decoded pixels.
fn pixel_hash(rgba: &image::RgbaImage) -> String {
    let mut pixels = Sha256::new();
    pixels.update(rgba.width().to_be_bytes());
    pixels.update(rgba.height().to_be_bytes());
    pixels.update(rgba.as_raw());
    hex(&pixels.finalize())
}

/// The hash of an animation's frame, or None for a single flat color: a blank frame is not a copy
/// of anything.
pub fn frame_hash(rgba: &image::RgbaImage) -> Option<String> {
    let mut pixels = rgba.pixels();
    let first = pixels.next()?;
    pixels.any(|p| p != first).then(|| pixel_hash(rgba))
}
fn animated(bytes: &[u8]) -> bool {
    use image::ImageFormat::{Gif, Png, WebP};
    let cursor = Cursor::new(bytes);
    match image::guess_format(bytes) {
        Ok(Gif) => true,
        Ok(WebP) => image::codecs::webp::WebPDecoder::new(cursor).is_ok_and(|d| d.has_animation()),
        Ok(Png) => {
            image::codecs::png::PngDecoder::new(cursor).is_ok_and(|d| d.is_apng().unwrap_or(false))
        }
        _ => false,
    }
}
/// A stored file's own fingerprints, then those of the frames it shows. An animation is matched as
/// a whole by its bytes; its frames, and the stills made from them, are kept apart, because anyone
/// can copy someone else's image into one frame.
pub fn prints(key: &str, bytes: &[u8], image: &DynamicImage) -> (Vec<String>, Vec<String>) {
    let still = key.ends_with(".still.webp");
    if !still && !animated(bytes) {
        return (fingerprints(bytes, image), vec![]);
    }
    let whole = (!still).then(|| hex(&Sha256::digest(bytes)));
    let frame = frame_hash(&image.to_rgba8());
    (whole.into_iter().collect(), frame.into_iter().collect())
}

/// Fingerprints for any stored object: the byte hash always, plus the pixel hash and video-frame
/// hash when it decodes as an image. A file that won't decode (corrupt, truncated, a format the
/// decoder rejects) is still indexed and still hidden, so it can never stall indexing or removal.
pub fn identify(key: &str, bytes: &[u8]) -> (Vec<String>, Vec<String>, Option<i64>) {
    // A GIF (an outside emote) only decodes as an emote.
    match decode(bytes, Kind::Banner).or_else(|_| decode(bytes, Kind::Emote)) {
        Ok(decoded) => {
            let (hashes, frames) = prints(key, bytes, &decoded);
            (hashes, frames, super::frames::image_hash(&decoded))
        }
        Err(_) => (vec![hex(&Sha256::digest(bytes))], vec![], None),
    }
}
async fn save(db: &mut PgConnection, root: &str, hashes: &[String], frames: &[String]) -> Res<()> {
    sqlx::query("INSERT INTO media_fingerprints(root,hashes,frames) VALUES($1,$2,$3) ON CONFLICT(root) DO UPDATE SET hashes=(SELECT ARRAY(SELECT DISTINCT unnest(media_fingerprints.hashes || EXCLUDED.hashes))),frames=(SELECT ARRAY(SELECT DISTINCT unnest(media_fingerprints.frames || EXCLUDED.frames)))")
        .bind(root).bind(hashes).bind(frames).execute(db).await?;
    Ok(())
}

pub async fn upload_allowed(db: &mut PgConnection, processed: &Processed) -> Res<()> {
    // Serialize publication with quarantine registration. Record checks again in its transaction.
    sqlx::query("SELECT pg_advisory_xact_lock(1414087745)")
        .execute(&mut *db)
        .await?;
    let denied: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM blocked_media_hashes WHERE hash=ANY($1)) OR EXISTS(SELECT 1 FROM media_removal_holds h LEFT JOIN media_fingerprints f USING(root) WHERE f.hashes && $1 OR h.root=$2)")
        .bind([&processed.fingerprints[..], &processed.frames].concat()).bind(stored_prefix(&processed.stored)).fetch_one(&mut *db).await?;
    if denied {
        return Err(Fail::field("file", "This image is unavailable for upload."));
    }
    save(
        db,
        stored_prefix(&processed.stored),
        &processed.fingerprints,
        &processed.frames,
    )
    .await
}

/// Historical uploads have no source file; index the published files without fetching user URLs.
pub async fn index_existing(app: &App) -> Res<usize> {
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT key FROM media_objects WHERE NOT fingerprinted OR reindex ORDER BY key LIMIT 100",
    )
    .fetch_all(&app.db)
    .await?;
    let count = keys.len();
    for key in keys {
        let root = root_of_key(&key);
        let Some(bytes) = app.config.media.storage.get(&app.http, &key).await? else {
            sqlx::query("UPDATE media_objects SET fingerprinted=true,reindex=false WHERE key=$1")
                .bind(&key)
                .execute(&app.db)
                .await?;
            continue;
        };
        let (hashes, frames, _) = identify(&key, &bytes);
        save(&mut *app.db.acquire().await?, root, &hashes, &frames).await?;
        sqlx::query(
            "UPDATE media_objects SET fingerprinted=true,reindex=false,bytes=$2 WHERE key=$1",
        )
        .bind(key)
        .bind(bytes.len() as i64)
        .execute(&app.db)
        .await?;
    }
    Ok(count)
}

/// A stored value's directory (`avatars/<hash>/<size>.webp`), or the key itself for a single file.
/// Sounds sit flat in one folder shared by every channel, so each sound is its own root: one
/// report must never hold the whole folder.
pub fn root_of_key(key: &str) -> &str {
    if key.matches('/').count() >= 2 && !key.starts_with("alerts/sounds/") {
        key.rsplit_once('/').unwrap().0
    } else {
        key
    }
}

pub async fn held(db: &mut PgConnection, key: &str) -> Res<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM media_removal_holds WHERE root=$1 OR $1 LIKE root||'/%')",
    )
    .bind(key)
    .fetch_one(db)
    .await?)
}
/// Batch visibility check for a catalog of stored image roots.
pub async fn held_roots(
    db: &mut PgConnection,
    roots: &[String],
) -> Res<std::collections::HashSet<String>> {
    Ok(
        sqlx::query_scalar::<_, String>("SELECT root FROM media_removal_holds WHERE root=ANY($1)")
            .bind(roots)
            .fetch_all(db)
            .await?
            .into_iter()
            .collect(),
    )
}
pub async fn existing_root(db: &mut PgConnection, key: &str) -> Res<Option<String>> {
    if !valid_key(key) {
        return Ok(None);
    }
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM media_objects WHERE key=$1)")
            .bind(key)
            .fetch_one(db)
            .await?;
    Ok(exists.then(|| root_of_key(key).to_string()))
}

/// Expands known exact matches, then durably registers the hold before touching object storage.
/// An image brings the animations that show it; an animation never brings the images in its frames.
pub async fn hold(db: &mut PgConnection, roots: &[String]) -> Res<Vec<String>> {
    sqlx::query("SELECT pg_advisory_xact_lock(1414087745)")
        .execute(&mut *db)
        .await?;
    let mut all = roots.to_vec();
    loop {
        let copies: Vec<String> = sqlx::query_scalar("SELECT DISTINCT b.root FROM media_fingerprints a JOIN media_fingerprints b ON a.hashes && b.hashes OR a.hashes && b.frames WHERE a.root=ANY($1)")
            .bind(&all).fetch_all(&mut *db).await?;
        let n = all.len();
        all.extend(copies);
        all.sort();
        all.dedup();
        if all.len() == n {
            break;
        }
    }
    for root in &all {
        sqlx::query("INSERT INTO media_removal_holds(root) VALUES($1) ON CONFLICT DO NOTHING")
            .bind(root)
            .execute(&mut *db)
            .await?;
    }
    Ok(all)
}

/// Public images and animations that share a frame with these roots but aren't held: possible
/// copies that [`hold`] leaves up, for staff to look at. One file of each.
pub async fn frame_matches(app: &App, roots: &[String]) -> Res<Vec<Value>> {
    let mut tx = app.db.begin().await?;
    // Postgres itself stops a slow search, so it can't keep a connection busy.
    sqlx::query("SET LOCAL statement_timeout='5s'")
        .execute(&mut *tx)
        .await?;
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as("SELECT DISTINCT ON (o.root) k.key,k.kind,u.username FROM media_fingerprints m JOIN media_fingerprints o ON o.hashes && m.frames OR o.frames && m.frames JOIN media_objects k ON k.key=o.root OR k.key LIKE o.root||'/%' LEFT JOIN users u ON u.id=k.owner_id WHERE m.root=ANY($1) AND o.root<>ALL($1) AND k.delete_after IS NULL AND NOT EXISTS(SELECT 1 FROM media_removal_holds h WHERE h.root=o.root) ORDER BY o.root,k.key LIMIT 200")
        .bind(roots)
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(rows
        .into_iter()
        .map(|(key, kind, owner)| json!({"url":media_url(app, &key),"kind":kind,"owner":owner}))
        .collect())
}

async fn purge(app: &App, keys: &[String]) -> Res<()> {
    let urls: Vec<String> = keys
        .iter()
        .flat_map(|key| {
            [
                media_url(app, key),
                format!("{}/api/media/{key}", app.config.origin),
            ]
        })
        .collect();
    purge_urls(app, &urls).await
}
pub async fn purge_urls(app: &App, urls: &[String]) -> Res<()> {
    if !app.config.production
        && matches!(app.config.media.storage, Storage::Filesystem(_))
        && app.config.take_down.purge_url.is_empty()
    {
        return Ok(());
    }
    let config = &app.config.take_down;
    if config.purge_url.is_empty() || config.purge_token.is_empty() {
        return Err(Fail::unavailable(
            "Media cache removal is not configured. Staff have been alerted.",
        ));
    }
    for urls in urls.chunks(25) {
        let response = app
            .http
            .post(&config.purge_url)
            .bearer_auth(&config.purge_token)
            .json(&json!({"files":urls}))
            .send()
            .await
            .map_err(|_| Fail::unavailable("Media cache removal will retry."))?;
        if !response.status().is_success()
            || response
                .json::<Value>()
                .await
                .map_err(|_| Fail::internal())?["success"]
                != true
        {
            return Err(Fail::unavailable("Media cache removal will retry."));
        }
    }
    Ok(())
}

/// Frame hashes for a hold whose originals were saved before frame matching existed, taken
/// from the sealed originals. Runs on every quarantine call, which a decision makes before
/// `make_permanent`, and from the Take It Down tick.
pub async fn index_saved_frames(app: &App, root: &str) -> Res<()> {
    let mut tx = app.db.begin().await?;
    let saved: Option<String> = sqlx::query_scalar("SELECT saved FROM media_removal_holds WHERE root=$1 AND frames IS NULL AND saved IS NOT NULL FOR UPDATE")
        .bind(root)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(saved) = saved else { return Ok(()) };
    let originals: serde_json::Map<String, Value> =
        serde_json::from_str(&security::unseal(app, "media-quarantine", &saved)?)
            .map_err(|_| Fail::internal())?;
    let mut frames = vec![];
    for value in originals.values() {
        let bytes = STANDARD
            .decode(value.as_str().ok_or_else(Fail::internal)?)
            .map_err(|_| Fail::internal())?;
        if let Ok(decoded) = decode(&bytes, Kind::Banner) {
            frames.extend(super::frames::image_hash(&decoded));
        }
    }
    frames.sort_unstable();
    frames.dedup();
    sqlx::query("UPDATE media_removal_holds SET frames=$2 WHERE root=$1")
        .bind(root)
        .bind(&frames)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
pub async fn index_all_saved_frames(app: &App) -> Res<()> {
    let roots: Vec<String> = sqlx::query_scalar("SELECT root FROM media_removal_holds WHERE frames IS NULL AND saved IS NOT NULL ORDER BY created_at LIMIT 20")
        .fetch_all(&app.db)
        .await?;
    for root in roots {
        index_saved_frames(app, &root).await?;
    }
    Ok(())
}

/// Each original is encrypted in Postgres before deleting its public object. A crash retries the
/// delete and purge, never overwriting a saved original with an empty result.
pub async fn quarantine(app: &App, root: &str) -> Res<()> {
    index_saved_frames(app, root).await?;
    let mut tx = app.db.begin().await?;
    let row: Option<(Option<String>, Option<chrono::DateTime<Utc>>)> =
        sqlx::query_as("SELECT saved,hidden_at FROM media_removal_holds WHERE root=$1 FOR UPDATE")
            .bind(root)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((saved, hidden)) = row else {
        return Ok(());
    };
    if hidden.is_some() {
        return Ok(());
    }
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT key FROM media_objects WHERE key=$1 OR key LIKE $1||'/%' ORDER BY key",
    )
    .bind(root)
    .fetch_all(&mut *tx)
    .await?;
    if saved.is_none() {
        let mut originals = serde_json::Map::new();
        let mut frames = vec![];
        for key in &keys {
            if let Some(bytes) = app.config.media.storage.get(&app.http, key).await? {
                let (hashes, shown, frame) = identify(key, &bytes);
                save(&mut tx, root, &hashes, &shown).await?;
                frames.extend(frame);
                originals.insert(key.clone(), json!(STANDARD.encode(bytes)));
            }
        }
        frames.sort_unstable();
        frames.dedup();
        sqlx::query("UPDATE media_removal_holds SET frames=$2 WHERE root=$1")
            .bind(root)
            .bind(&frames)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE media_objects SET fingerprinted=true,reindex=false WHERE key=$1 OR key LIKE $1||'/%'",
        )
        .bind(root)
        .execute(&mut *tx)
        .await?;
        let sealed = security::seal(
            app,
            "media-quarantine",
            &Value::Object(originals).to_string(),
        )?;
        sqlx::query("UPDATE media_removal_holds SET saved=$2 WHERE root=$1")
            .bind(root)
            .bind(sealed)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    let mut tx = app.db.begin().await?;
    let exists: Option<String> =
        sqlx::query_scalar("SELECT root FROM media_removal_holds WHERE root=$1 FOR UPDATE")
            .bind(root)
            .fetch_optional(&mut *tx)
            .await?;
    if exists.is_none() {
        return Ok(());
    }
    for key in &keys {
        app.config.media.storage.delete(&app.http, key).await?;
    }
    purge(app, &keys).await?;
    sqlx::query("UPDATE media_removal_holds SET hidden_at=now() WHERE root=$1")
        .bind(root)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn make_permanent(db: &mut PgConnection, root: &str, minor: bool) -> Res<()> {
    // A removed animation's frames are blocked too, except one that is also someone's published
    // image: that image isn't part of this removal.
    sqlx::query("INSERT INTO blocked_media_hashes(hash) SELECT unnest(hashes) FROM media_fingerprints WHERE root=$1
        UNION SELECT f FROM media_fingerprints m,unnest(m.frames) f WHERE m.root=$1 AND NOT EXISTS(SELECT 1 FROM media_fingerprints o JOIN media_objects k ON k.key=o.root OR k.key LIKE o.root||'/%' WHERE o.hashes && ARRAY[f] AND o.root<>$1 AND k.delete_after IS NULL)
        ON CONFLICT DO NOTHING")
        .bind(root).execute(&mut *db).await?;
    // Video frames showing this image are found by frames::tick and at each new upload.
    sqlx::query("INSERT INTO removed_frames(source,hash) SELECT 'image:'||root,unnest(frames) FROM media_removal_holds WHERE root=$1 AND hidden_at IS NOT NULL ON CONFLICT DO NOTHING")
        .bind(root).execute(&mut *db).await?;
    sqlx::query("UPDATE media_removal_holds SET permanent=true,legal_hold=legal_hold OR $2,saved=CASE WHEN legal_hold OR $2 THEN saved ELSE NULL END WHERE root=$1 AND hidden_at IS NOT NULL")
        .bind(root).bind(minor).execute(&mut *db).await?;
    sqlx::query("DELETE FROM media_objects WHERE key=$1 OR key LIKE $1||'/%'")
        .bind(root)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn restore(app: &App, root: &str) -> Res<()> {
    let mut tx = app.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(1414087745)")
        .execute(&mut *tx)
        .await?;
    let saved: Option<Option<String>> = sqlx::query_scalar(
        "SELECT saved FROM media_removal_holds WHERE root=$1 AND NOT permanent FOR UPDATE",
    )
    .bind(root)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(saved) = saved else { return Ok(()) };
    if let Some(saved) = saved {
        let originals: serde_json::Map<String, Value> =
            serde_json::from_str(&security::unseal(app, "media-quarantine", &saved)?)
                .map_err(|_| Fail::internal())?;
        let keys: Vec<String> = originals.keys().cloned().collect();
        for (key, value) in originals {
            let bytes = STANDARD
                .decode(value.as_str().ok_or_else(Fail::internal)?)
                .map_err(|_| Fail::internal())?;
            app.config.media.storage.put(&app.http, &key, bytes).await?;
        }
        purge(app, &keys).await?;
    }
    sqlx::query("DELETE FROM media_removal_holds WHERE root=$1")
        .bind(root)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
pub async fn evidence_keys(app: &App, root: &str) -> Res<Vec<String>> {
    let sealed: Option<String> =
        sqlx::query_scalar("SELECT saved FROM media_removal_holds WHERE root=$1")
            .bind(root)
            .fetch_optional(&app.db)
            .await?
            .flatten();
    let Some(sealed) = sealed else {
        return Ok(vec![]);
    };
    let saved: serde_json::Map<String, Value> =
        serde_json::from_str(&security::unseal(app, "media-quarantine", &sealed)?)
            .map_err(|_| Fail::internal())?;
    Ok(saved.into_iter().map(|(key, _)| key).collect())
}
pub async fn evidence(app: &App, key: &str) -> Res<Vec<u8>> {
    let sealed: Option<String> =
        sqlx::query_scalar("SELECT saved FROM media_removal_holds WHERE root=$1")
            .bind(root_of_key(key))
            .fetch_optional(&app.db)
            .await?
            .flatten();
    let sealed = sealed.ok_or_else(Fail::missing)?;
    let saved: Value = serde_json::from_str(&security::unseal(app, "media-quarantine", &sealed)?)
        .map_err(|_| Fail::internal())?;
    STANDARD
        .decode(saved[key].as_str().ok_or_else(Fail::missing)?)
        .map_err(|_| Fail::internal())
}
pub async fn ready(db: &mut PgConnection) -> Res<bool> {
    Ok(!sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM media_objects WHERE NOT fingerprinted OR reindex)",
    )
    .fetch_one(db)
    .await?)
}
