//! Vertical exports (docs/BEACONS.md "Export for TikTok, Shorts and Reels"): on request, the
//! creator's clean copy is re-encoded with a caption drawn near the top and the same moving
//! watermark as the public copies, ready to post on short-video apps. Only the creator can
//! download it, like the clean copy.
use super::*;
use axum::{
    Json,
    extract::{Path, State},
    routing::post,
};

pub const MAX_CAPTION: usize = 80;
const LINE_CHARS: usize = 20;
const MAX_LINES: usize = 4;
/// Exports a creator can request per day; each one is a re-encode.
const DAILY_EXPORTS: i32 = 20;

/// The caption as it will be drawn: one string per line, wrapped at word boundaries (a word
/// longer than a line is split). Empty means no caption, only the watermark.
pub fn caption_lines(value: &str) -> Res<Vec<String>> {
    let text = crate::text::clean(value, "caption", false)?;
    if text.chars().count() > MAX_CAPTION {
        return Err(Fail::field(
            "caption",
            "Use a caption of up to 80 characters.",
        ));
    }
    if text.chars().any(crate::text::is_emoji) {
        return Err(Fail::field(
            "caption",
            "Emoji and symbols can't be drawn in the caption. Use letters and punctuation.",
        ));
    }
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();
        while !word.is_empty() {
            let used = line.chars().count();
            let gap = usize::from(used > 0);
            if used + gap + word.len() <= LINE_CHARS {
                if gap == 1 {
                    line.push(' ');
                }
                line.extend(word.drain(..));
            } else if used > 0 {
                lines.push(std::mem::take(&mut line));
            } else {
                line.extend(word.drain(..LINE_CHARS));
                lines.push(std::mem::take(&mut line));
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > MAX_LINES {
        return Err(Fail::field(
            "caption",
            "That caption runs past four lines. Shorten it or use shorter words.",
        ));
    }
    Ok(lines)
}

/// drawtext filters for the caption on a 1080×1920 frame: white text on a dark band, centered,
/// starting 13.5% down so it clears the apps' top bar, and above the bottom area where their own
/// description and buttons sit. Each line is read from `caption-{n}.txt` in the working directory
/// with expansion off, so no caption text ever reaches the filter graph.
pub fn caption_filters(font: &str, lines: usize) -> Vec<String> {
    let font: String = font
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "/._-".contains(*c))
        .collect();
    (0..lines.min(MAX_LINES))
        .map(|n| {
            format!(
                "drawtext=fontfile='{font}':textfile='caption-{n}.txt':expansion=none:fontsize=60:fontcolor=white:box=1:boxcolor=black@0.6:boxborderw=22:x=(w-tw)/2:y={}",
                260 + n * 110
            )
        })
        .collect()
}

#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    caption: String,
}
/// POST /api/beacons/{id}/export: queue a captioned, watermarked vertical copy for the creator.
async fn request(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    Json(input): Json<Request>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::ensure_unrestricted(&mut *app.db.acquire().await?, &user.id).await?;
    let lines = caption_lines(&input.caption)?;
    let caption = lines.join(" ");
    if !caption.is_empty() {
        moderation::check_clip(&app, &user.id, &user, &caption).await?;
    }
    if uuid::Uuid::parse_str(&id).is_err() {
        return Err(Fail::missing());
    }
    let mut tx = app.db.begin().await?;
    let beacon: Beacon = sqlx::query_as("SELECT * FROM beacons WHERE id=$1 FOR UPDATE")
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Fail::missing)?;
    if beacon.owner_id.as_deref() != Some(&user.id)
        || matches!(beacon.status.as_str(), "DELETING" | "DELETED")
    {
        return Err(Fail::missing());
    }
    if beacon.clean_key.is_none() || !matches!(beacon.status.as_str(), "READY" | "PUBLISHED") {
        return Err(Fail::bad(
            "You can export a Beacon once it has finished processing.",
        ));
    }
    let busy: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM beacon_jobs WHERE beacon_id=$1 AND kind='EXPORT' AND lease_until>now())",
    )
    .bind(&id)
    .fetch_one(&mut *tx)
    .await?;
    if busy {
        return Err(Fail::bad(
            "An export of this Beacon is being made. Try again when it's ready.",
        ));
    }
    security::reserve(
        &app,
        vec![format!("beacon-export:{}", user.id)],
        DAILY_EXPORTS,
        86400,
    )
    .await?;
    sqlx::query("UPDATE beacons SET export_failure=NULL WHERE id=$1")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    enqueue(&mut tx, &id, "EXPORT", json!({"caption": caption})).await?;
    tx.commit().await?;
    Ok(Json(json!({"queued":true})))
}
/// POST /api/beacons/{id}/export/download: a short-lived link to the creator's latest export.
async fn download(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let beacon = load(&mut *app.db.acquire().await?, &id).await?;
    if beacon.owner_id.as_deref() != Some(&user.id) {
        return Err(Fail::missing());
    }
    if beacon.export_key.is_none() || !matches!(beacon.status.as_str(), "READY" | "PUBLISHED") {
        return Err(Fail::bad("Make an export first."));
    }
    let token = ticket(&app, &beacon, Some(&user), "export", true)?;
    Ok(Json(
        json!({"url":format!("/api/beacons/{id}/file?q=export&ticket={token}")}),
    ))
}
pub fn routes() -> axum::Router<App> {
    axum::Router::new()
        .route("/api/beacons/{id}/export", post(request))
        .route("/api/beacons/{id}/export/download", post(download))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn captions_wrap_into_at_most_four_lines() {
        assert!(caption_lines("").unwrap().is_empty());
        assert_eq!(
            caption_lines("  The clutch round that won   the whole season  ").unwrap(),
            ["The clutch round", "that won the whole", "season"]
        );
        // A word longer than a line is split across lines.
        assert_eq!(
            caption_lines("Supercalifragilisticexpialidocious!").unwrap(),
            ["Supercalifragilistic", "expialidocious!"]
        );
        assert!(caption_lines(&"word ".repeat(16)).is_ok());
        assert!(caption_lines(&"a".repeat(81)).is_err());
        assert!(
            caption_lines(
                "abcdefghijklmnop qrstuvwxyzabcdefghij klmnopqrstuvwxyzab cdefghijklmnopqrstu vw"
            )
            .is_err()
        );
        assert!(caption_lines("Big win 🔥").is_err());
        assert!(caption_lines("line\nbreak").is_err());
        assert_eq!(
            caption_lines("Ça marche, ¿sí?").unwrap(),
            ["Ça marche, ¿sí?"]
        );
    }
    #[test]
    fn caption_filters_never_carry_caption_text() {
        let filters = caption_filters("/fonts/a b'.ttf", 6);
        assert_eq!(filters.len(), MAX_LINES);
        assert!(filters[0].contains("fontfile='/fonts/ab.ttf'"));
        assert!(filters[3].contains("textfile='caption-3.txt':expansion=none"));
        assert!(filters[1].ends_with("y=370"));
    }
}
