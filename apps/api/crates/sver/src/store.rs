//! Creator storefronts, phase 1 (docs/STOREFRONTS.md): a booth per creator at `/store/{username}`
//! selling digital goods. Files go to the private recording store under `store/`. Before a listing
//! can go live they're checked for size, type, ZIP contents and exact copies of another booth's
//! files, then scanned by ClamAV. Checkout comes next; the "Store sales" switch starts off.
use crate::{
    App, auth,
    media::{self, Kind},
    profiles::{self, Fail, Res},
    security, support, switches, text,
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Multipart, Path, Query, State},
    routing::{get, post, put},
};
use axum_extra::extract::cookie::CookieJar;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::time::Duration;

pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;
/// Where browsers upload. Signed upload URLs only ever name keys here, so nothing a seller can
/// write is ever served: the scan writes the bytes it checked to `store/{product}/{file}`. A
/// bucket lifecycle rule should expire this prefix after 2 days.
const STAGING: &str = "store-uploads/";
const MAX_IMAGES: usize = 6;
const MAX_VERSIONS: i64 = 20;
const LICENSES: [&str; 3] = ["PERSONAL", "ON_STREAM", "COMMERCIAL"];
const COMPATIBILITY: [&str; 4] = ["OBS", "SVER_DESKTOP", "SVER_OVERLAYS", "STREAMLABS"];
const SCAN_ATTEMPTS: i32 = 6;
/// A listing the public can see: listed, not removed by staff, in an open booth of an eligible
/// channel, with a file that passed its scan.
const PUBLIC: &str = "FROM store_products p JOIN booths b ON b.owner_id=p.owner_id AND b.status='OPEN' JOIN channel_users u ON u.id=p.owner_id AND u.eligible
    WHERE p.status='LISTED' AND p.removed_at IS NULL AND EXISTS(SELECT 1 FROM digital_assets a WHERE a.product_id=p.id AND a.scan_status='CLEAN')";

/// Whether creators can upload files: private storage exists, and in production ClamAV does too.
fn uploads(app: &App) -> bool {
    app.config.videos.storage.available()
        && (app.config.store_clamd.is_some() || !app.config.production)
}
fn image_urls(app: &App, keys: &[String]) -> Vec<Value> {
    keys.iter()
        .map(|k| json!({"key": k, "small": profiles::media_url(app, &format!("{k}/400.webp")), "large": profiles::media_url(app, &format!("{k}/1600.webp"))}))
        .collect()
}

// ---- Studio: the creator's booth ----

/// A seller: the same rule as earning (verified, authenticator 2FA, finished payout setup).
async fn seller(app: &App, jar: &CookieJar) -> Res<auth::User> {
    let user = profiles::signed_in(app, jar).await?;
    let mut db = app.db.acquire().await?;
    profiles::ensure_unrestricted(&mut db, &user.id).await?;
    if !support::can_earn(&mut db, &user.id).await? {
        return Err(Fail::denied(
            "To sell, verify your email, turn on authenticator 2FA and finish payout setup.",
        ));
    }
    Ok(user)
}
type ProductRow = (
    String,
    String,
    String,
    String,
    i32,
    bool,
    String,
    Vec<String>,
    Option<i32>,
    Vec<String>,
    String,
    bool,
    Value,
);
async fn studio_view(app: &App, user: &auth::User) -> Res<Json<Value>> {
    let mut db = app.db.acquire().await?;
    let can_sell = support::can_earn(&mut db, &user.id).await?;
    let booth: Option<String> = sqlx::query_scalar("SELECT status FROM booths WHERE owner_id=$1")
        .bind(&user.id)
        .fetch_optional(&mut *db)
        .await?;
    let rows: Vec<ProductRow> = sqlx::query_as("SELECT p.id,p.slug,p.title,p.description,p.price_cents,p.pwyw,p.license,p.compatibility,p.download_limit,p.image_keys,p.status,p.removed_at IS NOT NULL,
            (SELECT coalesce(jsonb_agg(jsonb_build_object('id',a.id,'version',a.version,'filename',a.filename,'bytes',a.bytes,'status',a.scan_status,'note',a.scan_note,'created_at',a.created_at) ORDER BY a.version DESC),'[]') FROM digital_assets a WHERE a.product_id=p.id)
        FROM store_products p WHERE p.owner_id=$1 ORDER BY p.created_at DESC")
        .bind(&user.id).fetch_all(&mut *db).await?;
    let products: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({"id": r.0, "slug": r.1, "title": r.2, "description": r.3, "price_cents": r.4, "pwyw": r.5, "license": r.6, "compatibility": r.7, "download_limit": r.8, "images": image_urls(app, &r.9), "status": r.10, "removed": r.11, "files": r.12}))
        .collect();
    let sales_open = !switches::off(&mut db, "store_sales").await?;
    Ok(Json(
        json!({"booth": booth.map(|s| json!({"status": s})), "can_sell": can_sell, "uploads": uploads(app), "sales_open": sales_open, "max_file_bytes": MAX_FILE_BYTES, "products": products}),
    ))
}
/// GET /api/me/booth: the creator's booth, listings and files, for Studio → Store.
async fn mine(State(app): State<App>, jar: CookieJar) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    studio_view(&app, &user).await
}
#[derive(Deserialize)]
struct BoothInput {
    open: bool,
}
/// PUT /api/me/booth: opens the booth (creating it the first time) or closes it to the public.
async fn save_booth(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<BoothInput>,
) -> Res<Json<Value>> {
    let user = if input.open {
        seller(&app, &jar).await?
    } else {
        profiles::signed_in(&app, &jar).await?
    };
    let status = if input.open { "OPEN" } else { "CLOSED" };
    sqlx::query("INSERT INTO booths(owner_id,status) VALUES($1,$2) ON CONFLICT(owner_id) DO UPDATE SET status=EXCLUDED.status,updated_at=now()")
        .bind(&user.id).bind(status).execute(&app.db).await?;
    studio_view(&app, &user).await
}

#[derive(Deserialize)]
struct ProductInput {
    title: String,
    #[serde(default)]
    description: String,
    price_cents: i32,
    #[serde(default)]
    pwyw: bool,
    license: String,
    #[serde(default)]
    compatibility: Vec<String>,
    download_limit: Option<i32>,
    /// Only on edits: DRAFT, LISTED or UNLISTED.
    status: Option<String>,
}
struct Checked {
    title: String,
    description: String,
    compatibility: Vec<String>,
}
fn check(input: &ProductInput) -> Res<Checked> {
    let title = text::plain(&input.title, "title", 3, 80, 0, true)?;
    let description = text::plain(&input.description, "description", 0, 4000, 60, true)?;
    if !(300..=100_000).contains(&input.price_cents) {
        return Err(Fail::field(
            "price_cents",
            "Prices go from $3.00 to $1,000.00.",
        ));
    }
    if !LICENSES.contains(&input.license.as_str()) {
        return Err(Fail::field("license", "Choose a license."));
    }
    let mut compatibility = input.compatibility.clone();
    compatibility.sort();
    compatibility.dedup();
    if compatibility
        .iter()
        .any(|c| !COMPATIBILITY.contains(&c.as_str()))
    {
        return Err(Fail::field("compatibility", "Choose from the list."));
    }
    if input
        .download_limit
        .is_some_and(|n| !(1..=100).contains(&n))
    {
        return Err(Fail::field(
            "download_limit",
            "Allow from 1 to 100 downloads, or leave it unlimited.",
        ));
    }
    Ok(Checked {
        title,
        description,
        compatibility,
    })
}
/// A URL-safe item name from its title, at most 60 characters.
fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(60);
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "item".into() } else { out }
}
/// POST /api/me/store/products: a new draft listing.
async fn create(
    State(app): State<App>,
    jar: CookieJar,
    Json(input): Json<ProductInput>,
) -> Res<Json<Value>> {
    let user = seller(&app, &jar).await?;
    let checked = check(&input)?;
    profiles::rate(&app, format!("store-product:{}", user.id), 30, 3600).await?;
    let mut tx = app.db.begin().await?;
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM booths WHERE owner_id=$1 AND status='OPEN')",
    )
    .bind(&user.id)
    .fetch_one(&mut *tx)
    .await?;
    if !open {
        return Err(Fail::bad("Open your booth first."));
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM store_products WHERE owner_id=$1")
        .bind(&user.id)
        .fetch_one(&mut *tx)
        .await?;
    if count >= 200 {
        return Err(Fail::conflict("A booth can have up to 200 listings."));
    }
    // The first free slug: `pack`, then `pack-2`, `pack-3`...
    let base = slug(&checked.title);
    let stem = base[..base.len().min(55)].trim_end_matches('-').to_string();
    let taken: Vec<String> = sqlx::query_scalar(
        "SELECT slug FROM store_products WHERE owner_id=$1 AND (slug=$2 OR slug LIKE $3||'-%')",
    )
    .bind(&user.id)
    .bind(&base)
    .bind(&stem)
    .fetch_all(&mut *tx)
    .await?;
    let slug = (1..)
        .map(|n| {
            if n == 1 {
                base.clone()
            } else {
                format!("{stem}-{n}")
            }
        })
        .find(|s| !taken.contains(s))
        .unwrap_or(base);
    let id = profiles::new_id();
    sqlx::query("INSERT INTO store_products(id,owner_id,slug,title,description,price_cents,pwyw,license,compatibility,download_limit) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)")
        .bind(&id).bind(&user.id).bind(&slug).bind(&checked.title).bind(&checked.description).bind(input.price_cents).bind(input.pwyw).bind(&input.license).bind(&checked.compatibility).bind(input.download_limit)
        .execute(&mut *tx).await?;
    tx.commit().await?;
    studio_view(&app, &user).await
}
/// The creator's own product, locked for the change.
async fn owned(db: &mut PgConnection, user: &str, id: &str) -> Res<(String, bool)> {
    sqlx::query_as("SELECT status,removed_at IS NOT NULL FROM store_products WHERE id=$1 AND owner_id=$2 FOR UPDATE")
        .bind(id).bind(user).fetch_optional(db).await?.ok_or_else(Fail::missing)
}
/// PATCH /api/me/store/products/{id}: edits a listing, and lists or unlists it. Listing needs a
/// file that passed its scan; a listing staff removed can't come back.
async fn edit(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    Json(input): Json<ProductInput>,
) -> Res<Json<Value>> {
    // Only listing needs the seller rule: a creator who lost it can still edit and unlist.
    let user = if input.status.as_deref() == Some("LISTED") {
        seller(&app, &jar).await?
    } else {
        let user = profiles::signed_in(&app, &jar).await?;
        profiles::ensure_unrestricted(&mut *app.db.acquire().await?, &user.id).await?;
        user
    };
    let checked = check(&input)?;
    let mut tx = app.db.begin().await?;
    let (current, removed) = owned(&mut tx, &user.id, &id).await?;
    if removed {
        return Err(Fail::conflict(
            "Staff removed this listing. See sver.tv/settings/standing.",
        ));
    }
    let status = input.status.clone().unwrap_or(current);
    if !["DRAFT", "LISTED", "UNLISTED"].contains(&status.as_str()) {
        return Err(Fail::field("status", "Choose draft, listed or unlisted."));
    }
    if status == "LISTED" {
        let clean: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM digital_assets WHERE product_id=$1 AND scan_status='CLEAN')")
            .bind(&id).fetch_one(&mut *tx).await?;
        if !clean {
            return Err(Fail::bad(
                "Upload a file and wait for its scan to finish before listing.",
            ));
        }
    }
    sqlx::query("UPDATE store_products SET title=$2,description=$3,price_cents=$4,pwyw=$5,license=$6,compatibility=$7,download_limit=$8,status=$9,updated_at=now() WHERE id=$1")
        .bind(&id).bind(&checked.title).bind(&checked.description).bind(input.price_cents).bind(input.pwyw).bind(&input.license).bind(&checked.compatibility).bind(input.download_limit).bind(&status)
        .execute(&mut *tx).await?;
    tx.commit().await?;
    studio_view(&app, &user).await
}
/// DELETE /api/me/store/products/{id}: deletes a listing and its files.
// Checkout must refuse this once a listing has sales (buyers keep their access).
async fn remove(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    let (_, removed) = owned(&mut tx, &user.id, &id).await?;
    if removed {
        // Kept for the report and any appeal.
        return Err(Fail::conflict("Staff removed this listing."));
    }
    // Staff need the listing and its files to act on a report.
    let reported: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM reports WHERE target_type='store_product' AND target_id=$1 AND status='OPEN')")
        .bind(&id).fetch_one(&mut *tx).await?;
    if reported {
        return Err(Fail::conflict(
            "This listing has an open report, so it can't be deleted yet. You can unlist it.",
        ));
    }
    // Deleting the file rows (not just reading them) waits for a scan that's committing, so the key
    // queued is the one it committed.
    sqlx::query("WITH gone AS (DELETE FROM digital_assets WHERE product_id=$1 RETURNING storage_key) INSERT INTO store_file_deletions(storage_key) SELECT storage_key FROM gone ON CONFLICT DO NOTHING")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    let images: Vec<String> =
        sqlx::query_scalar("DELETE FROM store_products WHERE id=$1 RETURNING image_keys")
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
    for key in &images {
        media::queue_delete(&mut tx, Some(key), None).await?;
    }
    tx.commit().await?;
    studio_view(&app, &user).await
}

// ---- Preview images ----

/// POST /api/me/store/products/{id}/images: adds a preview image (any shape, up to 6).
async fn add_image(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    multipart: Multipart,
) -> Res<Json<Value>> {
    let user = seller(&app, &jar).await?;
    if !app.config.media.storage.available() {
        return Err(Fail::unavailable("Uploads aren't available yet."));
    }
    let (bytes, _, _) = media::read_upload(multipart, Kind::SetupPhoto).await?;
    profiles::rate(&app, format!("image-upload:{}", user.id), 20, 3600).await?;
    let processed = media::process_async(bytes, Kind::SetupPhoto, None).await?;
    media::store(&app, &processed).await?;
    let mut tx = app.db.begin().await?;
    let (_, removed) = owned(&mut tx, &user.id, &id).await?;
    if removed {
        return Err(Fail::conflict("Staff removed this listing."));
    }
    media::record(&mut tx, &user.id, Kind::SetupPhoto, &processed).await?;
    let added = sqlx::query("UPDATE store_products SET image_keys=array_append(image_keys,$2),updated_at=now() WHERE id=$1 AND cardinality(image_keys)<$3 AND NOT $2=ANY(image_keys)")
        .bind(&id).bind(&processed.stored).bind(MAX_IMAGES as i32).execute(&mut *tx).await?.rows_affected();
    if added == 0 {
        return Err(Fail::conflict("A listing can have up to 6 images."));
    }
    tx.commit().await?;
    studio_view(&app, &user).await
}
/// DELETE /api/me/store/products/{id}/images/{key}: removes a preview image. The key has a slash
/// (`setup/{hash}`), so the route takes the rest of the path.
async fn remove_image(
    State(app): State<App>,
    jar: CookieJar,
    Path((id, key)): Path<(String, String)>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    owned(&mut tx, &user.id, &id).await?;
    let removed = sqlx::query("UPDATE store_products SET image_keys=array_remove(image_keys,$2),updated_at=now() WHERE id=$1 AND $2=ANY(image_keys)")
        .bind(&id).bind(&key).execute(&mut *tx).await?.rows_affected();
    if removed == 1 {
        media::queue_delete(&mut tx, Some(&key), None).await?;
    }
    tx.commit().await?;
    studio_view(&app, &user).await
}
/// Whether a stored image root belongs to a listing, so media cleanup keeps it.
pub async fn referenced(db: &mut PgConnection, key: &str) -> Res<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM store_products p, unnest(p.image_keys) k WHERE $1=k OR $1 LIKE k||'/%')")
        .bind(key).fetch_one(db).await?)
}

// ---- Files ----

#[derive(Deserialize)]
struct FileInput {
    filename: String,
}
/// POST /api/me/store/products/{id}/files: starts a new file version and says where to upload it.
async fn start_file(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    Json(input): Json<FileInput>,
) -> Res<Json<Value>> {
    let user = seller(&app, &jar).await?;
    if !uploads(&app) {
        return Err(Fail::unavailable("File uploads aren't available yet."));
    }
    let filename = text::plain(&input.filename, "filename", 1, 120, 0, false)?;
    if filename.contains(['/', '\\']) || filename.starts_with('.') {
        return Err(Fail::field("filename", "Use a plain file name."));
    }
    profiles::rate(&app, format!("store-file:{}", user.id), 30, 3600).await?;
    let mut tx = app.db.begin().await?;
    let (_, removed) = owned(&mut tx, &user.id, &id).await?;
    if removed {
        return Err(Fail::conflict("Staff removed this listing."));
    }
    // An unfinished upload is reused, so abandoned attempts don't pile up.
    let pending: Option<(String, String)> = sqlx::query_as("UPDATE digital_assets SET filename=$2 WHERE product_id=$1 AND scan_status='UPLOADING' RETURNING id,storage_key")
        .bind(&id).bind(&filename).fetch_optional(&mut *tx).await?;
    let (asset, key) = match pending {
        Some(row) => row,
        None => {
            let versions: i64 =
                sqlx::query_scalar("SELECT count(*) FROM digital_assets WHERE product_id=$1 AND scan_status<>'REJECTED'")
                    .bind(&id)
                    .fetch_one(&mut *tx)
                    .await?;
            if versions >= MAX_VERSIONS {
                return Err(Fail::conflict("A listing can have up to 20 file versions."));
            }
            let asset = profiles::new_id();
            let key = format!("{STAGING}{asset}");
            sqlx::query("INSERT INTO digital_assets(id,product_id,version,filename,storage_key) VALUES($1,$2,(SELECT coalesce(max(version),0)+1 FROM digital_assets WHERE product_id=$2),$3,$4)")
                .bind(&asset).bind(&id).bind(&filename).bind(&key).execute(&mut *tx).await?;
            (asset, key)
        }
    };
    tx.commit().await?;
    Ok(Json(
        json!({"id": asset, "upload": upload_target(&app, &asset, &user.id, &key)?}),
    ))
}
/// A signed URL straight to private storage, or in development a signed local endpoint.
fn upload_target(app: &App, asset: &str, user: &str, key: &str) -> Res<Value> {
    if let media::Storage::S3(s3) = &app.config.videos.storage {
        return Ok(
            json!({"method": "PUT", "url": s3.presign_put(key, 900)?, "max_bytes": MAX_FILE_BYTES}),
        );
    }
    let sealed = security::seal(
        app,
        "store-upload",
        &json!({"id": asset, "user": user, "until": Utc::now().timestamp() + 900}).to_string(),
    )?;
    let token: String = url::form_urlencoded::byte_serialize(sealed.as_bytes()).collect();
    Ok(
        json!({"method": "PUT", "url": format!("/api/store/files/{asset}/upload?ticket={token}"), "max_bytes": MAX_FILE_BYTES}),
    )
}
#[derive(Deserialize)]
struct Ticket {
    ticket: String,
}
/// PUT /api/store/files/{id}/upload (local storage only; production uploads go to the bucket).
async fn local_upload(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    Query(link): Query<Ticket>,
    body: Bytes,
) -> Res<Json<Value>> {
    if !matches!(app.config.videos.storage, media::Storage::Filesystem(_)) {
        return Err(Fail::missing());
    }
    let user = profiles::signed_in(&app, &jar).await?;
    let expired = || Fail::denied("Upload link expired.");
    let ticket: Value = serde_json::from_str(
        &security::unseal(&app, "store-upload", &link.ticket).map_err(|_| expired())?,
    )
    .map_err(|_| expired())?;
    if ticket["id"] != id
        || ticket["user"] != user.id
        || ticket["until"]
            .as_i64()
            .is_none_or(|t| t <= Utc::now().timestamp())
    {
        return Err(expired());
    }
    let key: String = sqlx::query_scalar(
        "SELECT storage_key FROM digital_assets WHERE id=$1 AND scan_status='UPLOADING'",
    )
    .bind(&id)
    .fetch_optional(&app.db)
    .await?
    .ok_or_else(|| Fail::bad("This upload is already complete."))?;
    app.config
        .videos
        .storage
        .put_typed(
            &app.http,
            &key,
            body.to_vec(),
            "application/octet-stream",
            "private, no-store",
        )
        .await?;
    Ok(Json(json!({"uploaded": true})))
}
/// POST /api/me/store/files/{id}/complete: the upload is done; the scan takes it from here.
async fn complete(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let (key, status): (String, String) = sqlx::query_as("SELECT a.storage_key,a.scan_status FROM digital_assets a JOIN store_products p ON p.id=a.product_id WHERE a.id=$1 AND p.owner_id=$2")
        .bind(&id).bind(&user.id).fetch_optional(&app.db).await?.ok_or_else(Fail::missing)?;
    if status != "UPLOADING" {
        return studio_view(&app, &user).await;
    }
    let size = app.config.videos.storage.head(&app.http, &key).await?;
    let mut tx = app.db.begin().await?;
    match size {
        None | Some(0) => return Err(Fail::bad("Upload the file first.")),
        Some(bytes) if bytes > MAX_FILE_BYTES => {
            sqlx::query("UPDATE digital_assets SET scan_status='REJECTED',bytes=$2,scan_note='Files can be up to 100 MB.' WHERE id=$1 AND scan_status='UPLOADING'")
                .bind(&id).bind(bytes as i64).execute(&mut *tx).await?;
            queue_delete(&mut tx, &key).await?;
            tx.commit().await?;
        }
        Some(bytes) => {
            sqlx::query("UPDATE digital_assets SET scan_status='SCANNING',bytes=$2 WHERE id=$1 AND scan_status='UPLOADING'")
                .bind(&id).bind(bytes as i64).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO store_scan_jobs(asset_id) VALUES($1) ON CONFLICT DO NOTHING")
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
        }
    }
    studio_view(&app, &user).await
}

// ---- The scan ----

/// File types a booth can sell, from their first bytes.
fn file_type(b: &[u8]) -> Option<&'static str> {
    let at = |i: usize, sig: &[u8]| b.get(i..i + sig.len()) == Some(sig);
    Some(match () {
        _ if at(0, b"PK\x03\x04") || at(0, b"PK\x05\x06") => "zip",
        _ if at(0, b"\x89PNG\r\n\x1a\n") => "png",
        _ if at(0, &[0xFF, 0xD8, 0xFF]) => "jpeg",
        _ if at(0, b"GIF87a") || at(0, b"GIF89a") => "gif",
        _ if at(0, b"RIFF") && at(8, b"WEBP") => "webp",
        _ if at(0, b"RIFF") && at(8, b"WAVE") => "wav",
        _ if at(0, b"%PDF-") => "pdf",
        _ if at(4, b"ftyp") => "mp4",
        _ if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) => "webm",
        _ if at(0, b"OggS") => "ogg",
        _ if at(0, b"fLaC") => "flac",
        _ if at(0, b"ID3") || at(0, &[0xFF, 0xFB]) || at(0, &[0xFF, 0xF3]) => "mp3",
        _ if at(0, &[0, 1, 0, 0]) => "ttf",
        _ if at(0, b"OTTO") => "otf",
        _ if at(0, b"wOFF") || at(0, b"wOF2") => "woff",
        _ if at(0, b"8BPS") => "psd",
        _ => return None,
    })
}
/// Executables and scripts, refused as the file itself and inside packs (docs/STOREFRONTS.md
/// "Upload checks").
const BLOCKED: &[&str] = &[
    "exe",
    "dll",
    "so",
    "dylib",
    "bat",
    "cmd",
    "com",
    "scr",
    "pif",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "mjs",
    "cjs",
    "wsf",
    "wsh",
    "msi",
    "msix",
    "appx",
    "jar",
    "sh",
    "bash",
    "zsh",
    "command",
    "app",
    "lnk",
    "hta",
    "cpl",
    "reg",
    "py",
    "pyw",
    "rb",
    "pl",
    "php",
    "apk",
    "deb",
    "rpm",
    "dmg",
    "pkg",
    "iso",
    "lua",
    "img",
    "vhd",
    "vhdx",
    "chm",
    "msc",
    "msp",
    "mst",
    "ws",
    "sct",
    "scf",
    "vb",
    "application",
    "appinstaller",
    "msixbundle",
    "appxbundle",
    "appimage",
];
/// Archives inside a pack, which these checks can't look into.
const NESTED: &[&str] = &[
    "zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "cab", "zipx", "zst", "lzma", "wim",
    "ace", "arj",
];
/// The extensions each sold type may carry, so the name buyers download matches what was checked.
fn extensions(kind: &str) -> &'static [&'static str] {
    match kind {
        "zip" => &["zip"],
        "png" => &["png"],
        "jpeg" => &["jpg", "jpeg"],
        "gif" => &["gif"],
        "webp" => &["webp"],
        "wav" => &["wav"],
        "pdf" => &["pdf"],
        "mp4" => &["mp4", "m4v", "m4a", "mov"],
        "webm" => &["webm", "mkv"],
        "ogg" => &["ogg", "oga", "opus"],
        "flac" => &["flac"],
        "mp3" => &["mp3"],
        "ttf" => &["ttf"],
        "otf" => &["otf"],
        "woff" => &["woff", "woff2"],
        "psd" => &["psd"],
        _ => &[],
    }
}
/// A name's extension as Windows extracts it: trailing dots and spaces dropped, lowercased.
fn extension(name: &str) -> String {
    name.trim_end_matches(['.', ' '])
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}
/// Whether the end of a file holds a ZIP directory, as in a picture with a ZIP appended.
fn zip_tail(b: &[u8]) -> bool {
    let tail = &b[b.len().saturating_sub(65_557)..];
    tail.windows(4)
        .any(|w| w == b"PK\x05\x06" || w == b"PK\x06\x06")
}
/// The file names in a ZIP. Each central-directory name must match its local header (extractors
/// read either), and Unicode path fields, ZIP64 and encryption are refused.
fn zip_names(b: &[u8]) -> Result<Vec<String>, &'static str> {
    const BAD: &str = "We couldn't read that ZIP file.";
    const MISMATCH: &str = "That ZIP's file names don't match. Re-create it with a standard tool.";
    let u16at = |i: usize| {
        b.get(i..i + 2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]) as usize)
            .ok_or(BAD)
    };
    let u32at = |i: usize| {
        b.get(i..i + 4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
            .ok_or(BAD)
    };
    // An Info-ZIP Unicode path field (0x7075) would replace the name being checked.
    let unicode_path = |mut at: usize, len: usize| -> Result<bool, &'static str> {
        let end = at + len;
        while at + 4 <= end {
            if u16at(at)? == 0x7075 {
                return Ok(true);
            }
            at += 4 + u16at(at + 2)?;
        }
        Ok(false)
    };
    let last = b.len().checked_sub(22).ok_or(BAD)?;
    let end = (last.saturating_sub(65_535)..=last)
        .rev()
        .find(|&i| b[i..].starts_with(b"PK\x05\x06"))
        .ok_or(BAD)?;
    let (on_disk, count, size) = (u16at(end + 8)?, u16at(end + 10)?, u32at(end + 12)?);
    let mut at = u32at(end + 16)?;
    if count == 0xFFFF
        || at == 0xFFFF_FFFF
        || size == 0xFFFF_FFFF
        || (end >= 20 && b[end - 20..].starts_with(b"PK\x06\x07"))
    {
        return Err("ZIP64 files aren't supported. Split the pack into smaller ZIPs.");
    }
    // Extractors find entries by the directory's size or count or a ZIP64 record; with the directory
    // ending exactly at its end record and every count agreeing, they all see the names checked.
    if on_disk != count || at.checked_add(size) != Some(end) {
        return Err(MISMATCH);
    }
    let directory = at;
    let mut names = Vec::with_capacity(count);
    let mut spans = Vec::with_capacity(count);
    for _ in 0..count {
        if b.get(at..at + 4) != Some(b"PK\x01\x02") {
            return Err(BAD);
        }
        let flags = u16at(at + 8)?;
        if flags & 1 != 0 {
            return Err("Password-protected ZIP files can't be scanned.");
        }
        let (n, extra, comment) = (u16at(at + 28)?, u16at(at + 30)?, u16at(at + 32)?);
        let name = b.get(at + 46..at + 46 + n).ok_or(BAD)?;
        let local = u32at(at + 42)?;
        let (local_n, local_extra) = (u16at(local + 26)?, u16at(local + 28)?);
        if b.get(local..local + 4) != Some(b"PK\x03\x04")
            || b.get(local + 30..local + 30 + local_n) != Some(name)
            || unicode_path(at + 46 + n, extra)?
            || unicode_path(local + 30 + local_n, local_extra)?
        {
            return Err(MISMATCH);
        }
        // Where this entry's data (and its data descriptor, if flagged) ends.
        let mut stop = local + 30 + local_n + local_extra + u32at(at + 20)?;
        if flags & 8 != 0 {
            stop += if b.get(stop..stop + 4) == Some(b"PK\x07\x08") {
                16
            } else {
                12
            };
        }
        spans.push((local, stop));
        names.push(String::from_utf8_lossy(name).into_owned());
        at += 46 + n + extra + comment;
    }
    if at != end {
        return Err(MISMATCH);
    }
    // Local entries must cover everything before the directory, with no gaps: streaming readers
    // walk local headers and never read the directory.
    spans.sort_unstable();
    let mut next = 0;
    for (start, stop) in spans {
        if start != next {
            return Err(MISMATCH);
        }
        next = stop;
    }
    if next != directory {
        return Err(MISMATCH);
    }
    Ok(names)
}
/// The checks before the virus scan: a supported type named for what it is, nothing hidden after
/// it, and for a ZIP, safe names and no programs, scripts or archives inside.
fn inspect(bytes: &[u8], filename: &str) -> Result<&'static str, &'static str> {
    let kind = file_type(bytes).ok_or(
        "That file type isn't supported. Use a ZIP, image, video, audio, PDF or font file.",
    )?;
    if !extensions(kind).contains(&extension(filename).as_str()) {
        return Err(
            "The file name doesn't match the file. Name it for what it is, such as .zip or .png.",
        );
    }
    if kind != "zip" && zip_tail(bytes) {
        return Err("That file has a ZIP hidden inside it. Upload the ZIP on its own.");
    }
    if kind == "zip" {
        for name in zip_names(bytes)? {
            let name = name.replace('\\', "/");
            if name.chars().any(char::is_control)
                || name.starts_with('/')
                || name.contains(':')
                // "..", and forms Windows reads as it, such as ".. " or "...".
                || name.split('/').any(|p| {
                    let p = p.trim_end_matches(' ');
                    p.len() >= 2 && p.bytes().all(|c| c == b'.')
                })
            {
                return Err("That ZIP has unsafe file paths.");
            }
            if name.ends_with('/') {
                continue;
            }
            let ext = extension(&name);
            if BLOCKED.contains(&ext.as_str()) {
                return Err("Packs can't contain programs or scripts.");
            }
            if NESTED.contains(&ext.as_str()) {
                return Err("Put every file in one ZIP; ZIPs inside it can't be checked.");
            }
        }
    }
    Ok(kind)
}
/// Scans bytes with clamd's INSTREAM command: `None` when clean, or the signature it found. The
/// whole exchange has one deadline, so a stalled clamd becomes a retry.
async fn clamd(addr: &str, bytes: &[u8]) -> std::io::Result<Option<String>> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let exchange = async {
        let mut stream = tokio::net::TcpStream::connect(addr).await?;
        stream.write_all(b"zINSTREAM\0").await?;
        for chunk in bytes.chunks(64 * 1024) {
            stream
                .write_all(&(chunk.len() as u32).to_be_bytes())
                .await?;
            stream.write_all(chunk).await?;
        }
        stream.write_all(&0u32.to_be_bytes()).await?;
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).await?;
        Ok::<_, std::io::Error>(reply)
    };
    let reply = tokio::time::timeout(Duration::from_secs(300), exchange).await??;
    let reply = String::from_utf8_lossy(&reply);
    let reply = reply.trim_end_matches('\0').trim();
    if reply.ends_with(" OK") {
        Ok(None)
    } else if let Some(found) = reply.strip_suffix(" FOUND") {
        Ok(Some(found.trim_start_matches("stream:").trim().to_string()))
    } else {
        // For example "INSTREAM size limit exceeded. ERROR": clamd's StreamMaxLength is too low.
        Err(std::io::Error::other(reply.to_string()))
    }
}
/// Queues a private store object for deletion by `maintain`, inside the caller's transaction.
async fn queue_delete(db: &mut PgConnection, key: &str) -> Res<()> {
    sqlx::query("INSERT INTO store_file_deletions(storage_key) VALUES($1) ON CONFLICT DO NOTHING")
        .bind(key)
        .execute(db)
        .await?;
    Ok(())
}
/// Pushes a scan job back without a verdict.
async fn retry_later(app: &App, asset: &str, token: &str, minutes: i32) -> Res<bool> {
    sqlx::query("UPDATE store_scan_jobs SET lease_until=NULL,available_at=now()+make_interval(mins=>$3) WHERE asset_id=$1 AND lease_token=$2")
        .bind(asset).bind(token).bind(minutes).execute(&app.db).await?;
    Ok(true)
}
enum Verdict {
    Clean(String, Option<&'static str>),
    Reject(String, &'static str),
}
const UNSCANNABLE: &str = "We couldn't scan this file. Upload it again.";
/// Store files move up to 100 MB, past the shared client's 10-second timeout.
static TRANSFERS: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(900))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("SVER/2.0")
        .build()
        .unwrap_or_default()
});
/// Scans the next queued file. Returns whether there was one.
pub async fn scan_one(app: &App) -> Res<bool> {
    let token = profiles::new_id();
    let job: Option<(String, i32)> = sqlx::query_as("UPDATE store_scan_jobs SET lease_until=now()+interval '10 minutes',lease_token=$1,attempts=attempts+1 WHERE asset_id=(SELECT asset_id FROM store_scan_jobs WHERE available_at<=now() AND (lease_until IS NULL OR lease_until<=now()) ORDER BY available_at FOR UPDATE SKIP LOCKED LIMIT 1) RETURNING asset_id,attempts")
        .bind(&token).fetch_optional(&app.db).await?;
    let Some((asset, attempts)) = job else {
        return Ok(false);
    };
    let row: Option<(String, String, String, String)> = sqlx::query_as("SELECT a.storage_key,a.filename,p.id,p.owner_id FROM digital_assets a JOIN store_products p ON p.id=a.product_id WHERE a.id=$1 AND a.scan_status='SCANNING'")
        .bind(&asset).fetch_optional(&app.db).await?;
    let Some((key, filename, product, owner)) = row else {
        sqlx::query("DELETE FROM store_scan_jobs WHERE asset_id=$1 AND lease_token=$2")
            .bind(&asset)
            .bind(&token)
            .execute(&app.db)
            .await?;
        return Ok(true);
    };
    // Production never passes a file unscanned, even if clamd was configured when it was queued.
    if app.config.store_clamd.is_none() && app.config.production {
        eprintln!("store_event=scan_waiting asset={asset} reason=no_clamd");
        // Waiting isn't a failed attempt.
        sqlx::query(
            "UPDATE store_scan_jobs SET attempts=attempts-1 WHERE asset_id=$1 AND lease_token=$2",
        )
        .bind(&asset)
        .bind(&token)
        .execute(&app.db)
        .await?;
        return retry_later(app, &asset, &token, 5).await;
    }
    let storage = &app.config.videos.storage;
    // At most one byte over the limit is read, so an object swapped for a huge one can't fill memory.
    // Failures that aren't the file's fault (storage, clamd) are retried with backoff, then
    // rejected, so a file never stays in SCANNING.
    let stored = storage.get_limited(&TRANSFERS, &key, MAX_FILE_BYTES).await;
    let mut checked = None;
    let verdict = match stored {
        Err(_) if attempts < SCAN_ATTEMPTS => {
            eprintln!("store_event=scan_retry asset={asset} reason=storage_read");
            return retry_later(app, &asset, &token, attempts * attempts).await;
        }
        Err(_) => {
            eprintln!("store_event=scan_failed asset={asset} reason=storage_read");
            Verdict::Reject(String::new(), UNSCANNABLE)
        }
        Ok(None) => Verdict::Reject(String::new(), "The upload is missing. Upload it again."),
        Ok(Some(bytes)) if bytes.len() as u64 > MAX_FILE_BYTES => {
            Verdict::Reject(String::new(), "Files can be up to 100 MB.")
        }
        Ok(Some(bytes)) => {
            let sha: String = Sha256::digest(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let verdict = match inspect(&bytes, &filename) {
                Err(note) => Verdict::Reject(sha, note),
                Ok(_) => match &app.config.store_clamd {
                    Some(addr) => match clamd(addr, &bytes).await {
                        Ok(None) => Verdict::Clean(sha, None),
                        Ok(Some(found)) => {
                            eprintln!("store_event=scan_flagged asset={asset} signature={found}");
                            Verdict::Reject(sha, "A virus scan flagged this file.")
                        }
                        Err(error) if attempts < SCAN_ATTEMPTS => {
                            eprintln!("store_event=scan_retry asset={asset} error={error}");
                            return retry_later(app, &asset, &token, attempts * attempts).await;
                        }
                        Err(error) => {
                            eprintln!("store_event=scan_failed asset={asset} error={error}");
                            Verdict::Reject(sha, UNSCANNABLE)
                        }
                    },
                    None => Verdict::Clean(sha, Some("Not virus-scanned (development).")),
                },
            };
            checked = Some(bytes);
            verdict
        }
    };
    // The bytes that passed go to a key no upload URL names, so what's served is what was checked.
    // The key is new for each lease, so a worker that lost its lease can't overwrite a file another
    // worker committed.
    let final_key = format!("store/{product}/{asset}-{token}");
    let mut written = None;
    let verdict = match (verdict, checked) {
        (Verdict::Clean(sha, note), Some(bytes)) => {
            // Reserved for deletion before the write, due after any lease could end; committing
            // the file drops the reservation, so every other outcome deletes it.
            sqlx::query("INSERT INTO store_file_deletions(storage_key,created_at) VALUES($1,now()+interval '1 hour') ON CONFLICT DO NOTHING")
                .bind(&final_key).execute(&app.db).await?;
            let size = bytes.len() as i64;
            let put = storage
                .put_typed(
                    &TRANSFERS,
                    &final_key,
                    bytes,
                    "application/octet-stream",
                    "private, no-store",
                )
                .await;
            match put {
                Ok(()) => {
                    written = Some(size);
                    Verdict::Clean(sha, note)
                }
                Err(_) => {
                    if attempts < SCAN_ATTEMPTS {
                        eprintln!("store_event=scan_retry asset={asset} reason=storage_write");
                        return retry_later(app, &asset, &token, attempts * attempts).await;
                    }
                    eprintln!("store_event=scan_failed asset={asset} reason=storage_write");
                    Verdict::Reject(sha, UNSCANNABLE)
                }
            }
        }
        (verdict, _) => verdict,
    };
    let mut tx = app.db.begin().await?;
    let leased = sqlx::query("DELETE FROM store_scan_jobs WHERE asset_id=$1 AND lease_token=$2")
        .bind(&asset)
        .bind(&token)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if leased != 1 {
        // The lease lapsed, or the listing was deleted while the scan ran.
        return Ok(true);
    }
    let verdict = match verdict {
        Verdict::Clean(sha, note) => {
            // One lock per file content, so two booths uploading the same file can't both pass.
            // Copies on listings staff removed don't count, so a creator isn't blocked by a thief.
            sqlx::query("SELECT pg_advisory_xact_lock(hashtext('store-sha:'||$1))")
                .bind(&sha)
                .execute(&mut *tx)
                .await?;
            let copied: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM digital_assets a JOIN store_products p ON p.id=a.product_id WHERE a.sha256=$1 AND a.scan_status='CLEAN' AND p.owner_id<>$2 AND p.removed_at IS NULL)")
                .bind(&sha).bind(&owner).fetch_one(&mut *tx).await?;
            if copied {
                Verdict::Reject(sha, "Another booth already sells this exact file.")
            } else {
                Verdict::Clean(sha, note)
            }
        }
        reject => reject,
    };
    // A clean file records the size that was checked and is served, not the upload's.
    let (status, sha, note, stored_key, size) = match &verdict {
        Verdict::Clean(sha, note) => ("CLEAN", sha, *note, &final_key, written),
        Verdict::Reject(sha, note) => ("REJECTED", sha, Some(*note), &key, None),
    };
    let updated = sqlx::query("UPDATE digital_assets SET scan_status=$2,sha256=NULLIF($3,''),scan_note=$4,storage_key=$5,bytes=coalesce($6,bytes) WHERE id=$1 AND scan_status='SCANNING'")
        .bind(&asset).bind(status).bind(sha).bind(note).bind(stored_key).bind(size).execute(&mut *tx).await?.rows_affected();
    if updated == 1 && status == "CLEAN" {
        sqlx::query("DELETE FROM store_file_deletions WHERE storage_key=$1")
            .bind(&final_key)
            .execute(&mut *tx)
            .await?;
    }
    queue_delete(&mut tx, &key).await?;
    tx.commit().await?;
    Ok(true)
}
/// Deletes queued store objects from private storage. Returns how many went. An upload waits until
/// its 15-minute signed link, which can put the file back, has expired.
pub async fn maintain(app: &App) -> Res<usize> {
    let keys: Vec<String> = sqlx::query_scalar("SELECT d.storage_key FROM store_file_deletions d WHERE NOT EXISTS(SELECT 1 FROM digital_assets a WHERE a.storage_key=d.storage_key AND a.scan_status<>'REJECTED') AND d.created_at<=now()-CASE WHEN starts_with(d.storage_key,$1) THEN interval '20 minutes' ELSE interval '0' END ORDER BY d.created_at LIMIT 50")
        .bind(STAGING)
        .fetch_all(&app.db).await?;
    let mut deleted = 0;
    for key in keys {
        app.config.videos.storage.delete(&app.http, &key).await?;
        sqlx::query("DELETE FROM store_file_deletions WHERE storage_key=$1")
            .bind(&key)
            .execute(&app.db)
            .await?;
        deleted += 1;
    }
    Ok(deleted)
}

// ---- Public booths ----

type BoothRow = (String, String, String, i32, bool, String, Vec<String>);
/// GET /api/store/{username}: an open booth and its listings.
async fn booth(State(app): State<App>, Path(name): Path<String>) -> Res<Json<Value>> {
    let mut db = app.db.acquire().await?;
    let channel = profiles::eligible_by_name(&mut db, &name)
        .await?
        .ok_or_else(Fail::missing)?;
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM booths WHERE owner_id=$1 AND status='OPEN')",
    )
    .bind(&channel.id)
    .fetch_one(&mut *db)
    .await?;
    if !open {
        return Err(Fail::missing());
    }
    let rows: Vec<BoothRow> = sqlx::query_as(
        sqlx::AssertSqlSafe(format!("SELECT p.id,p.slug,p.title,p.price_cents,p.pwyw,p.license,p.image_keys {PUBLIC} AND p.owner_id=$1 ORDER BY p.created_at DESC")),
    )
    .bind(&channel.id)
    .fetch_all(&mut *db)
    .await?;
    let products: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({"id": r.0, "slug": r.1, "title": r.2, "price_cents": r.3, "pwyw": r.4, "license": r.5, "image": image_urls(&app, &r.6).into_iter().next()}))
        .collect();
    let sales_open = !switches::off(&mut db, "store_sales").await?;
    let theme_variant =
        crate::persona::theme_variant(&mut db, &channel.id, channel.faction.as_deref()).await?;
    Ok(Json(json!({
        "owner": {"username": channel.username, "display_name": channel.display_name, "avatar": profiles::avatar_json(&app, channel.avatar_key.as_deref()), "faction": channel.faction, "theme_variant": theme_variant},
        "products": products,
        "sales_open": sales_open,
    })))
}
type ItemRow = (
    String,
    String,
    String,
    i32,
    bool,
    String,
    Vec<String>,
    Option<i32>,
    Vec<String>,
    Option<Value>,
);
/// GET /api/store/{username}/{slug}: one listing.
async fn item(
    State(app): State<App>,
    jar: CookieJar,
    Path((name, slug)): Path<(String, String)>,
) -> Res<Json<Value>> {
    let viewer = profiles::viewer(&app, &jar).await?;
    let mut db = app.db.acquire().await?;
    let channel = profiles::eligible_by_name(&mut db, &name)
        .await?
        .ok_or_else(Fail::missing)?;
    let row: Option<ItemRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.id,p.title,p.description,p.price_cents,p.pwyw,p.license,p.compatibility,p.download_limit,p.image_keys,
            (SELECT jsonb_build_object('filename',a.filename,'bytes',a.bytes,'version',a.version,'updated_at',a.created_at) FROM digital_assets a WHERE a.product_id=p.id AND a.scan_status='CLEAN' ORDER BY a.version DESC LIMIT 1)
        {PUBLIC} AND p.owner_id=$1 AND p.slug=$2"
    )))
    .bind(&channel.id)
    .bind(&slug)
    .fetch_optional(&mut *db)
    .await?;
    let r = row.ok_or_else(Fail::missing)?;
    let sales_open = !switches::off(&mut db, "store_sales").await?;
    let can_report = viewer.is_some_and(|v| v.id != channel.id);
    let theme_variant =
        crate::persona::theme_variant(&mut db, &channel.id, channel.faction.as_deref()).await?;
    Ok(Json(json!({
        "id": r.0, "slug": slug, "title": r.1, "description": r.2, "price_cents": r.3, "pwyw": r.4,
        "license": r.5, "compatibility": r.6, "download_limit": r.7, "images": image_urls(&app, &r.8), "file": r.9,
        "owner": {"username": channel.username, "display_name": channel.display_name, "avatar": profiles::avatar_json(&app, channel.avatar_key.as_deref()), "faction": channel.faction, "theme_variant": theme_variant},
        "sales_open": sales_open, "can_report": can_report,
    })))
}

/// Take It Down: drops a removed image from every listing and returns their sellers.
pub async fn remove_media(db: &mut PgConnection, root: &str) -> Res<Vec<String>> {
    Ok(sqlx::query_scalar("UPDATE store_products SET image_keys=array_remove(image_keys,$1),updated_at=now() WHERE $1=ANY(image_keys) RETURNING owner_id")
        .bind(root).fetch_all(db).await?)
}
/// Account erasure: queues every file of the account's listings for deletion before the rows
/// cascade away. Nothing is sold yet; once sales exist, whether sold files outlive the seller is a
/// policy question (docs/STOREFRONTS.md "Access after removal").
pub async fn erase(db: &mut PgConnection, user: &str) -> Res<()> {
    sqlx::query("WITH gone AS (DELETE FROM digital_assets a USING store_products p WHERE p.id=a.product_id AND p.owner_id=$1 RETURNING a.storage_key) INSERT INTO store_file_deletions(storage_key) SELECT storage_key FROM gone ON CONFLICT DO NOTHING")
        .bind(user).execute(db).await?;
    Ok(())
}

// ---- Reports (docs/STOREFRONTS.md "Rules and safety") ----

/// A public listing as a report target, for anyone but its owner. The owner is the seller.
pub async fn report_target(
    db: &mut PgConnection,
    id: &str,
    reporter: &str,
) -> Res<Option<(String, String, Value)>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT u.id,u.username,jsonb_build_object('title',p.title,'description',p.description,'image',CASE WHEN cardinality(p.image_keys)>0 THEN p.image_keys[1]||'/400.webp' END,'images',p.image_keys,'slug',p.slug) {PUBLIC} AND p.id=$1 AND p.owner_id<>$2 FOR SHARE OF p"
    )))
    .bind(id)
    .bind(reporter)
    .fetch_optional(db)
    .await?)
}
pub async fn owner(db: &mut PgConnection, id: &str) -> Res<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT owner_id FROM store_products WHERE id=$1")
            .bind(id)
            .fetch_optional(db)
            .await?,
    )
}
pub async fn current(db: &mut PgConnection, id: &str) -> Res<Value> {
    Ok(sqlx::query_scalar("SELECT jsonb_build_object('title',title,'description',description,'image',CASE WHEN cardinality(image_keys)>0 THEN image_keys[1]||'/400.webp' END,'images',image_keys,'status',status,'removed',removed_at IS NOT NULL) FROM store_products WHERE id=$1")
        .bind(id).fetch_optional(db).await?.unwrap_or(Value::Null))
}
/// Staff removal takes the listing off the booth; the owner can't list it again.
pub async fn remove_listing(db: &mut PgConnection, id: &str) -> Res<Value> {
    let visible: bool =
        sqlx::query_scalar("SELECT removed_at IS NULL FROM store_products WHERE id=$1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *db)
            .await?
            .ok_or_else(Fail::missing)?;
    if visible {
        sqlx::query("UPDATE store_products SET removed_at=now() WHERE id=$1")
            .bind(id)
            .execute(&mut *db)
            .await?;
    }
    let previous = if visible { "VISIBLE" } else { "REMOVED" };
    Ok(json!({"type": "store_product", "id": id, "previous": previous}))
}
/// An overturned strike puts the listing back as it was.
pub async fn restore(db: &mut PgConnection, id: &str, previous: &str) -> Res<()> {
    if previous == "VISIBLE" {
        sqlx::query("UPDATE store_products SET removed_at=NULL WHERE id=$1")
            .bind(id)
            .execute(db)
            .await?;
    }
    Ok(())
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/me/booth", get(mine).put(save_booth))
        .route("/api/me/store/products", post(create))
        .route(
            "/api/me/store/products/{id}",
            axum::routing::patch(edit).delete(remove),
        )
        .route(
            "/api/me/store/products/{id}/images",
            post(add_image).layer(DefaultBodyLimit::max(media::UPLOAD_LIMIT)),
        )
        .route(
            "/api/me/store/products/{id}/images/{*key}",
            axum::routing::delete(remove_image),
        )
        .route("/api/me/store/products/{id}/files", post(start_file))
        .route("/api/me/store/files/{id}/complete", post(complete))
        .route(
            "/api/store/files/{id}/upload",
            put(local_upload).layer(DefaultBodyLimit::max(MAX_FILE_BYTES as usize)),
        )
        .route("/api/store/{username}", get(booth))
        .route("/api/store/{username}/{slug}", get(item))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ZIP with stored, empty entries: local headers, the central directory and its end.
    fn zip(names: &[&str], encrypted: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for name in names {
            let offset = out.len() as u32;
            out.extend(b"PK\x03\x04");
            out.extend([20, 0, encrypted as u8, 0]);
            out.extend([0u8; 18]);
            out.extend((name.len() as u16).to_le_bytes());
            out.extend([0, 0]);
            out.extend(name.as_bytes());
            central.extend(b"PK\x01\x02");
            central.extend([20, 0, 20, 0, encrypted as u8, 0]);
            central.extend([0u8; 18]);
            central.extend((name.len() as u16).to_le_bytes());
            central.extend([0u8; 12]);
            central.extend(offset.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let start = out.len() as u32;
        out.extend(&central);
        out.extend(b"PK\x05\x06");
        out.extend([0u8; 4]);
        out.extend((names.len() as u16).to_le_bytes());
        out.extend((names.len() as u16).to_le_bytes());
        out.extend((central.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn packs_are_inspected_before_the_scan() {
        let pack = |names: &[&str]| inspect(&zip(names, false), "pack.zip");
        let ok = zip(&["alerts/", "alerts/follow.webm", "README.txt"], false);
        assert_eq!(zip_names(&ok).unwrap().len(), 3);
        assert_eq!(inspect(&ok, "Alerts.ZIP"), Ok("zip"));
        assert!(pack(&["widget/main.JS"]).is_err(), "scripts");
        assert!(pack(&["setup.exe"]).is_err(), "programs");
        assert!(pack(&["alerts/overlay.lua"]).is_err(), "OBS scripts");
        assert!(pack(&["setup.VHDX"]).is_err(), "disk images");
        assert!(pack(&["inner.zst"]).is_err(), "other archives");
        assert!(pack(&["setup.exe."]).is_err(), "trailing dot");
        assert!(pack(&["setup.exe "]).is_err(), "trailing space");
        assert!(pack(&["inner.zip"]).is_err(), "nested archives");
        assert!(pack(&["../escape.png"]).is_err(), "paths");
        assert!(pack(&[".. /escape.png"]).is_err(), "padded parent");
        assert!(pack(&["a/.../escape.png"]).is_err(), "dotted parent");
        assert_eq!(pack(&["./a.png", "b..c.png"]), Ok("zip"));
        assert!(pack(&["C:/x.png"]).is_err(), "drives");
        assert!(pack(&["a\npng.txt"]).is_err(), "control characters");
        assert!(
            inspect(&zip(&["a.png"], true), "pack.zip").is_err(),
            "encrypted"
        );
        // The local header names another file than the central directory.
        let mut swapped = zip(&["a.png"], false);
        swapped[30..35].copy_from_slice(b"a.exe");
        assert!(inspect(&swapped, "pack.zip").is_err(), "name mismatch");
        // The end record counts fewer entries than the directory holds.
        let mut hidden = zip(&["a.png", "b.exe"], false);
        let end = hidden.len() - 22;
        hidden[end + 8..end + 12].copy_from_slice(&[1, 0, 1, 0]);
        assert!(inspect(&hidden, "pack.zip").is_err(), "short count");
        // The directory size points extractors somewhere other than the offset does.
        let mut sized = zip(&["a.png"], false);
        let end = sized.len() - 22;
        sized[end + 12] += 1;
        assert!(inspect(&sized, "pack.zip").is_err(), "size disagrees");
        let mut zip64 = zip(&["a.png"], false);
        let end = zip64.len() - 22;
        let locator = [b"PK\x06\x07".as_slice(), &[0; 16]].concat();
        zip64.splice(end..end, locator);
        assert!(inspect(&zip64, "pack.zip").is_err(), "ZIP64 locator");
        // A local entry the directory doesn't list, which streaming readers would still extract.
        let mut stray = zip(&["a.png"], false);
        stray.splice(35..35, zip(&["b.exe"], false)[..35].to_vec());
        let end = stray.len() - 22;
        stray[end + 16..end + 20].copy_from_slice(&70u32.to_le_bytes());
        assert!(inspect(&stray, "pack.zip").is_err(), "unlisted local entry");
        assert!(inspect(b"PK\x03\x04 truncated", "pack.zip").is_err());

        let png = b"\x89PNG\r\n\x1a\n....".as_slice();
        assert_eq!(inspect(png, "frame.png"), Ok("png"));
        assert!(inspect(png, "frame.zip").is_err(), "named for another type");
        assert!(inspect(png, "frame").is_err(), "no extension");
        let polyglot = [png, &zip(&["setup.exe"], false)].concat();
        assert!(inspect(&polyglot, "frame.png").is_err(), "ZIP appended");
        assert_eq!(inspect(b"%PDF-1.7", "guide.pdf"), Ok("pdf"));
        assert!(
            inspect(b"MZ\x90\x00 a windows program", "setup.exe").is_err(),
            "unknown type"
        );
    }

    #[test]
    fn slugs_are_url_safe_and_bounded() {
        assert_eq!(slug("Neon Alerts Pack (v2)!"), "neon-alerts-pack-v2");
        assert_eq!(slug("¡¡¡"), "item");
        assert!(slug(&"long ".repeat(40)).len() <= 60);
    }
}
