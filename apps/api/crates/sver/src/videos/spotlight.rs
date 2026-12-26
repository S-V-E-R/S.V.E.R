use super::*;

/// Called by MAGNet in its feature transaction. Room signals choose the moment;
/// this module marks the turn in the recording and, with `clip`, saves a suggestion, which always
/// needs human approval.
pub async fn spotlight(db: &mut PgConnection, owner: &str, feature: &str, clip: bool) -> Res<()> {
    let Some(source) = live_source(db, owner).await? else {
        return Ok(());
    };
    // Several lanes can feature one stream at once; the moment gets one chapter.
    let marked: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM video_chapters WHERE video_id=$1 AND source='MAGNET' AND offset_ms>$2-60000)")
        .bind(&source.id).bind(source.duration_ms).fetch_one(&mut *db).await?;
    if !marked {
        chapter(db, owner, "MAGNET", Some(feature), "MAGNet spotlight").await?;
    }
    // Once copying stops, the end of the recording is no longer what is on screen.
    if !clip || stalled(db, &source).await? {
        return Ok(());
    }
    let length = match source.genre.as_deref() {
        Some(
            "fps_battle_royale" | "fighting" | "sports_racing" | "speedrunning" | "rts_moba"
            | "strategy_4x" | "card_board" | "puzzle_simulation" | "mmos_rpgs" | "coop_party"
            | "cozy_sandbox",
        ) => 35000,
        Some("crafting_making" | "art" | "music") => 60000,
        _ => 45000,
    };
    suggest(
        db,
        owner,
        &source,
        &format!("magnet:{feature}"),
        "MAGNet spotlight",
        source.duration_ms,
        length,
        0,
    )
    .await
    .map(|_| ())
}
/// The owner's live recording, locked; every suggestion is made under one lock so two can't race.
pub(crate) async fn live_source(db: &mut PgConnection, owner: &str) -> Res<Option<Video>> {
    sqlx::query("SELECT pg_advisory_xact_lock(80742)")
        .execute(&mut *db)
        .await?;
    Ok(sqlx::query_as("SELECT * FROM videos WHERE owner_id=$1 AND kind='VOD' AND status='RECORDING' AND ended_at IS NULL FOR UPDATE").bind(owner).fetch_optional(&mut *db).await?)
}
/// A clip of the `length` ms of a recording before `end`, waiting for its owner's approval: its id,
/// or why there is none (`auto_moments.outcome`): clipping is off, the recording is held,
/// that part is too short or isn't all copied yet (`GAPPED`), or another suggested clip ends within
/// `gap` ms of where this one would start. A win or an endgame gives way only to another of those, or
/// to a clip that already shows it.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn suggest(
    db: &mut PgConnection,
    owner: &str,
    source: &Video,
    key: &str,
    title: &str,
    end: i64,
    length: i64,
    gap: i64,
) -> Res<std::result::Result<String, &'static str>> {
    let settings = settings(db, owner).await?;
    if settings.copyright_restricted || settings.clip_permission == "OFF" {
        return Ok(Err("OFF"));
    }
    if held(db, &source.id).await? {
        return Ok(Err("HELD"));
    }
    let segments:Vec<(String,i64,i64)>=sqlx::query_as("SELECT s.id,s.start_ms,s.duration_ms FROM video_segments s JOIN video_objects o ON o.key=s.object_key WHERE s.video_id=$1 AND o.ready AND s.start_ms>=greatest(0,$2-$3) AND s.start_ms<$2 ORDER BY s.start_ms").bind(&source.id).bind(end).bind(length).fetch_all(&mut *db).await?;
    let (Some(first), Some(last)) = (segments.first(), segments.last()) else {
        return Ok(Err("SHORT"));
    };
    // Before `end` is cut to what was recorded: a stream can stop seconds after a win.
    let moment = end - super::auto::AFTER_MS;
    let start = first.1;
    let end = last.1 + last.2;
    let duration = end - start;
    if segments.windows(2).any(|w| w[0].1 + w[0].2 != w[1].1) {
        return Ok(Err("GAPPED"));
    }
    if !(5000..=60000).contains(&duration) {
        return Ok(Err("SHORT"));
    }
    // Several lanes, or a lane and a detector, can catch one moment; it's offered only once.
    let ending = key.starts_with("auto:win:") || key.starts_with("auto:endgame:");
    let overlapping: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM videos WHERE parent_id=$1 AND kind='CLIP' AND (request_key LIKE 'magnet:%' OR request_key LIKE 'auto:%') AND CASE WHEN $4 AND request_key NOT LIKE 'auto:win:%' AND request_key NOT LIKE 'auto:endgame:%' THEN $5 BETWEEN source_start_ms AND source_end_ms ELSE source_end_ms>$2-$3 END)")
        .bind(&source.id).bind(start).bind(gap).bind(ending).bind(moment).fetch_one(&mut *db).await?;
    if overlapping {
        return Ok(Err("TOO_CLOSE"));
    }
    let id = profiles::new_id();
    let added=sqlx::query("INSERT INTO videos(id,owner_id,clipper_id,broadcast_id,parent_id,kind,status,approval,visibility,mature,title,category_id,category,genre,faction,started_at,ended_at,duration_ms,source_start_ms,source_end_ms,request_key) VALUES($1,$2,$2,$3,$4,'CLIP','PROCESSING','PENDING',$5,$6,$17,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16) ON CONFLICT(clipper_id,request_key) DO NOTHING")
        .bind(&id).bind(owner).bind(&source.broadcast_id).bind(&source.id).bind(&source.visibility).bind(source.mature).bind(&source.category_id).bind(&source.category).bind(&source.genre).bind(&source.faction).bind(source.started_at+chrono::Duration::milliseconds(start)).bind(source.started_at+chrono::Duration::milliseconds(end)).bind(duration).bind(start).bind(end).bind(key).bind(title).execute(&mut *db).await?.rows_affected();
    if added == 0 {
        return Ok(Err("DUPLICATE"));
    }
    for (position, (segment, _, _)) in segments.iter().enumerate() {
        sqlx::query(
            "INSERT INTO video_copy_sources(video_id,position,segment_id) VALUES($1,$2,$3)",
        )
        .bind(&id)
        .bind(position as i32)
        .bind(segment)
        .execute(&mut *db)
        .await?;
    }
    copy_replay(db, &source.id, &id, owner, start, end, true).await?;
    enqueue(
        db,
        &id,
        "ASSEMBLE",
        Some(&format!("{id}:assemble")),
        json!({}),
    )
    .await?;
    Ok(Ok(id))
}

/// Moderation evidence (Joe, October 12, 2026): the last minute of a live stream when someone in
/// its chat is timed out or banned. A private clip only the channel's team and staff can play,
/// kept out of the library, held 90 days. Returns its id, or None when there's no live recording.
/// ponytail: one fixed 90-day window; keep evidence for a ban's whole appeal if staff need longer.
pub async fn evidence(db: &mut PgConnection, owner: &str, key: &str) -> Res<Option<String>> {
    let source:Option<Video>=sqlx::query_as("SELECT * FROM videos WHERE owner_id=$1 AND kind='VOD' AND status='RECORDING' AND ended_at IS NULL").bind(owner).fetch_optional(&mut *db).await?;
    let Some(source) = source else {
        return Ok(None);
    };
    if settings(db, owner).await?.copyright_restricted
        || held(db, &source.id).await?
        || stalled(db, &source).await?
    {
        return Ok(None);
    }
    let segments:Vec<(String,i64,i64)>=sqlx::query_as("SELECT s.id,s.start_ms,s.duration_ms FROM video_segments s JOIN video_objects o ON o.key=s.object_key WHERE s.video_id=$1 AND o.ready AND s.start_ms>=greatest(0,$2-60000) ORDER BY s.start_ms").bind(&source.id).bind(source.duration_ms).fetch_all(&mut *db).await?;
    let (Some(first), Some(last)) = (segments.first(), segments.last()) else {
        return Ok(None);
    };
    let (start, end) = (first.1, last.1 + last.2);
    if end - start < 1000 || segments.windows(2).any(|w| w[0].1 + w[0].2 != w[1].1) {
        return Ok(None);
    }
    let id = profiles::new_id();
    let added=sqlx::query("INSERT INTO videos(id,owner_id,clipper_id,broadcast_id,parent_id,kind,status,visibility,mature,title,category_id,category,genre,faction,started_at,ended_at,duration_ms,source_start_ms,source_end_ms,request_key,expires_at) VALUES($1,$2,$2,$3,$4,'CLIP','PROCESSING','PRIVATE',$5,'Moderation evidence',$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,now()+interval '90 days') ON CONFLICT(clipper_id,request_key) DO NOTHING")
        .bind(&id).bind(owner).bind(&source.broadcast_id).bind(&source.id).bind(source.mature).bind(&source.category_id).bind(&source.category).bind(&source.genre).bind(&source.faction).bind(source.started_at+chrono::Duration::milliseconds(start)).bind(source.started_at+chrono::Duration::milliseconds(end)).bind(end-start).bind(start).bind(end).bind(format!("evidence:{key}")).execute(&mut *db).await?.rows_affected();
    if added == 0 {
        return Ok(None);
    }
    for (position, (segment, _, _)) in segments.iter().enumerate() {
        sqlx::query(
            "INSERT INTO video_copy_sources(video_id,position,segment_id) VALUES($1,$2,$3)",
        )
        .bind(&id)
        .bind(position as i32)
        .bind(segment)
        .execute(&mut *db)
        .await?;
    }
    enqueue(
        db,
        &id,
        "ASSEMBLE",
        Some(&format!("{id}:assemble")),
        json!({}),
    )
    .await?;
    Ok(Some(id))
}
