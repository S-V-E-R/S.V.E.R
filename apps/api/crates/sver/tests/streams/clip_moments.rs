//! Automatic clip suggestions (docs/VODS_CLIPS.md): a clip shows the seconds after its moment, a
//! moment that makes no clip says why, and a MAGNet turn where nothing happened suggests none.
use super::{
    Env,
    chat::{call, person},
};
use axum::http::StatusCode;
use sver::videos::auto::{decide, moment};

type Clip = (String, i64, i64);
async fn clips(e: &Env) -> Vec<Clip> {
    sqlx::query_as("SELECT title,source_start_ms,source_end_ms FROM videos WHERE parent_id='xm-v' ORDER BY source_start_ms")
        .fetch_all(&e.app.db)
        .await
        .unwrap()
}
/// (kind, at, outcome, made a clip), oldest first.
async fn noted(e: &Env) -> Vec<(String, i64, String, bool)> {
    sqlx::query_as("SELECT kind,at_ms,outcome,clip_id IS NOT NULL FROM auto_moments WHERE video_id='xm-v' ORDER BY id")
        .fetch_all(&e.app.db)
        .await
        .unwrap()
}
fn row(kind: &str, at: i64, outcome: &str) -> (String, i64, String, bool) {
    (kind.into(), at, outcome.into(), outcome == "SUGGESTED")
}
async fn clear(e: &Env) {
    e.sql("DELETE FROM auto_moments WHERE video_id='xm-v'")
        .await;
    e.sql("UPDATE videos SET request_key=id WHERE parent_id='xm-v'")
        .await;
}

pub async fn exercise(e: &Env) {
    let owner = person(e, "xm-owner", "XmOwner", true).await;
    let stranger = person(e, "xm-stranger", "XmStranger", true).await;
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline,alert_state) VALUES('xm-b','xm-owner','xm-b',1,'LIVE','s','v','c',now()-interval '130 seconds',now(),now(),'skipped')").await;
    e.sql("INSERT INTO videos(id,owner_id,broadcast_id,kind,status,visibility,title,started_at,duration_ms) VALUES('xm-v','xm-owner','xm-b','VOD','RECORDING','PUBLIC','Synthetic',now()-interval '130 seconds',130000)").await;
    // 130 seconds in one-second segments, the last just copied.
    e.sql("INSERT INTO video_objects(key,video_id,content_type,ready) SELECT 'xm-v/'||n,'xm-v','video/mp2t',true FROM generate_series(0,129) n").await;
    e.sql("INSERT INTO video_segments(id,video_id,object_key,source_identity,start_ms,duration_ms,wall_start) SELECT 'xm-s'||n,'xm-v','xm-v/'||n,'xm-'||n,n*1000,1000,now()-make_interval(secs=>130-n) FROM generate_series(0,129) n").await;

    // Only a turn that came for a moment suggests a clip; every turn marks the recording.
    let spotlight = async |feature: &str, clip: bool| {
        let mut tx = e.app.db.begin().await.unwrap();
        sver::videos::spotlight(&mut tx, "xm-owner", feature, clip)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };
    spotlight("xm-fair", false).await;
    assert_eq!(clips(e).await, vec![]);
    let marked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM video_chapters WHERE video_id='xm-v' AND source='MAGNET'",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap();
    assert_eq!(marked, 1);
    spotlight("xm-moment", true).await;
    assert_eq!(clips(e).await.len(), 1);
    e.sql("UPDATE videos SET source_end_ms=0,source_start_ms=0 WHERE parent_id='xm-v'")
        .await;
    clear(e).await;

    let app = &e.app;
    let loud = Some((-9.0, -26.0));
    // 25 seconds before a loud moment and 10 after it. The fight going on is the same moment.
    for at in [60_000, 61_000, 94_000] {
        moment(app, "xm-b", "loud", "Loud moment", Some(at), loud)
            .await
            .unwrap();
    }
    decide(app).await.unwrap();
    assert_eq!(noted(e).await, vec![row("loud", 60_000, "SUGGESTED")]);
    assert_eq!(
        clips(e).await[1..],
        [("Loud moment".to_string(), 35_000, 70_000)]
    );
    let levels: (f32, f32) =
        sqlx::query_as("SELECT level_db,usual_db FROM auto_moments WHERE video_id='xm-v'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(Some(levels), loud);
    // The next one is within the gap: no clip, and the record says so.
    moment(app, "xm-b", "loud", "Loud moment", Some(100_000), loud)
        .await
        .unwrap();
    // Chat reacts late, so a room moment is the 35 seconds up to now.
    moment(app, "xm-b", "room", "Chat is going off", None, None)
        .await
        .unwrap();
    decide(app).await.unwrap();
    assert_eq!(
        noted(e).await[1..],
        [
            row("loud", 100_000, "TOO_CLOSE"),
            row("room", 130_000, "TOO_CLOSE")
        ]
    );
    clear(e).await;

    // A segment still being copied is waited for, but not forever.
    e.sql("UPDATE video_objects SET ready=false WHERE key='xm-v/20'")
        .await;
    moment(app, "xm-b", "win", "Victory", Some(30_000), None)
        .await
        .unwrap();
    decide(app).await.unwrap();
    assert_eq!(noted(e).await, vec![row("win", 30_000, "PENDING")]);
    e.sql("UPDATE auto_moments SET created_at=now()-interval '2 minutes' WHERE video_id='xm-v'")
        .await;
    decide(app).await.unwrap();
    assert_eq!(noted(e).await, vec![row("win", 30_000, "GAPPED")]);
    clear(e).await;

    // A win gives way to a clip that already shows it or to another win, not to a loud moment before.
    for (kind, at) in [
        ("loud", 60_000),
        ("win", 64_000),
        ("win", 80_000),
        ("win", 117_000),
    ] {
        // One of a kind every 35 seconds: the first win is made older for the second.
        e.sql(
            "UPDATE auto_moments SET at_ms=0 WHERE video_id='xm-v' AND kind='win' AND at_ms=64000",
        )
        .await;
        moment(app, "xm-b", kind, "Synthetic", Some(at), None)
            .await
            .unwrap();
        decide(app).await.unwrap();
    }
    let outcomes: Vec<String> = noted(e).await.into_iter().map(|row| row.2).collect();
    assert_eq!(
        outcomes,
        ["SUGGESTED", "TOO_CLOSE", "SUGGESTED", "TOO_CLOSE"]
    );
    // Notes older than 30 days go without a new one arriving.
    e.sql("UPDATE auto_moments SET created_at=now()-interval '31 days' WHERE video_id='xm-v'")
        .await;
    decide(app).await.unwrap();
    assert_eq!(noted(e).await, vec![]);
    clear(e).await;

    // Desktop hears the microphone apart from the game: a reaction makes a clip, loud gameplay none.
    let voice = async |who: &str, reacted: bool| {
        let body = serde_json::json!({ "reacted": reacted });
        call(e, "POST", "/api/channels/XmOwner/reaction", Some(who), body)
            .await
            .0
    };
    assert_eq!(voice(&stranger, true).await, StatusCode::FORBIDDEN);
    assert_eq!(voice(&owner, false).await, StatusCode::OK);
    moment(app, "xm-b", "loud", "Loud moment", Some(60_000), loud)
        .await
        .unwrap();
    assert_eq!(voice(&owner, true).await, StatusCode::OK);
    decide(app).await.unwrap();
    let rows = noted(e).await;
    assert_eq!(rows[0], row("loud", 60_000, "REACTIONS_ONLY"));
    assert_eq!((rows.len(), rows[1].0.as_str()), (2, "reaction"));
    assert_eq!(rows[1].2, "PENDING", "the seconds after it come first");
    assert!((125_000..190_000).contains(&rows[1].1), "{rows:?}");
    e.sql("UPDATE videos SET voice_at=NULL WHERE id='xm-v'")
        .await;
    clear(e).await;

    // A reaction is weighed against what else is going on: a strong one stands alone, a weaker one
    // needs loud game sound, a busy chat or an alert.
    e.sql("DELETE FROM stream_activity WHERE channel_id='xm-owner'")
        .await;
    let (alert, chat) = (
        "INSERT INTO stream_activity(channel_id,kind,data) VALUES('xm-owner','raid','{}')",
        "INSERT INTO chat_messages(id,channel_id,author_id,body,created_at,expires_at) SELECT 'xm-c'||id,'xm-owner',id,'wow',now(),now()+interval '1 day' FROM users WHERE id<>'xm-owner' LIMIT 3",
    );
    for (levels, setup, title, outcome) in [
        ((2.4, 0.5), None, "Streamer reaction", "UNBACKED"),
        ((3.5, 0.5), None, "Streamer reaction", "SUGGESTED"),
        ((2.4, 2.5), None, "Reaction to a loud moment", "SUGGESTED"),
        (
            (2.4, 0.0),
            Some(chat),
            "Reaction while chat goes off",
            "SUGGESTED",
        ),
        ((2.4, 0.0), Some(alert), "Reaction to a raid", "SUGGESTED"),
    ] {
        if let Some(setup) = setup {
            e.sql(setup).await;
        }
        moment(
            app,
            "xm-b",
            "reaction",
            "Streamer reaction",
            Some(60_000),
            Some(levels),
        )
        .await
        .unwrap();
        decide(app).await.unwrap();
        let made: (String, String) =
            sqlx::query_as("SELECT title,outcome FROM auto_moments WHERE video_id='xm-v'")
                .fetch_one(&app.db)
                .await
                .unwrap();
        assert_eq!(made, (title.to_string(), outcome.to_string()));
        clear(e).await;
    }
    e.sql("DELETE FROM stream_activity WHERE channel_id='xm-owner'")
        .await;
    e.sql("DELETE FROM chat_messages WHERE channel_id='xm-owner'")
        .await;

    // Through the endpoint: a yell takes the place of a raised voice still waiting, never the reverse,
    // and after one that already has its clip it is still noted.
    for (sent, kept) in [(2.4, 2.4), (500.0, 99.0), (3.0, 99.0)] {
        let body = serde_json::json!({"reacted": true, "voice": sent, "game": 0.5});
        let path = "/api/channels/XmOwner/reaction";
        assert_eq!(
            call(e, "POST", path, Some(&owner), body).await.0,
            StatusCode::OK
        );
        let levels: Vec<(f32, f32)> =
            sqlx::query_as("SELECT voice_sd,game_sd FROM auto_moments WHERE video_id='xm-v'")
                .fetch_all(&app.db)
                .await
                .unwrap();
        assert_eq!(levels, [(kept, 0.5)]);
    }
    e.sql("UPDATE videos SET voice_at=NULL WHERE id='xm-v'")
        .await;
    clear(e).await;
    for (at, voice) in [(60_000, 3.5), (80_000, 6.0)] {
        moment(
            app,
            "xm-b",
            "reaction",
            "Streamer reaction",
            Some(at),
            Some((voice, 0.0)),
        )
        .await
        .unwrap();
        decide(app).await.unwrap();
    }
    assert_eq!(
        noted(e).await,
        vec![
            row("reaction", 60_000, "SUGGESTED"),
            row("reaction", 80_000, "TOO_CLOSE")
        ]
    );
    clear(e).await;

    // The counter can be hidden for a while: the endgame waits longer than its clip needs.
    moment(app, "xm-b", "endgame", "Endgame", Some(101_000), None)
        .await
        .unwrap();
    decide(app).await.unwrap();
    assert_eq!(noted(e).await, vec![row("endgame", 101_000, "PENDING")]);
    clear(e).await;

    // An endgame is one clip, of how it ended: it waits while the count is still being read, however
    // long ago it began.
    for (left, at) in [(9, 60_000), (5, 90_000), (2, 119_000), (2, 123_000)] {
        let title = format!("Endgame: {left} players left");
        moment(app, "xm-b", "endgame", &title, Some(at), None)
            .await
            .unwrap();
    }
    decide(app).await.unwrap();
    assert_eq!(noted(e).await, vec![row("endgame", 123_000, "PENDING")]);
    let title: String = sqlx::query_scalar("SELECT title FROM auto_moments WHERE video_id='xm-v'")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(title, "Endgame: 2 players left");
    clear(e).await;

    // The seconds after a win aren't recorded yet; if the stream ends there, the clip does too.
    moment(app, "xm-b", "win", "Victory", Some(126_000), None)
        .await
        .unwrap();
    decide(app).await.unwrap();
    assert_eq!(noted(e).await, vec![row("win", 126_000, "PENDING")]);
    e.sql("UPDATE videos SET ended_at=now() WHERE id='xm-v'")
        .await;
    decide(app).await.unwrap();
    assert_eq!(noted(e).await, vec![row("win", 126_000, "SUGGESTED")]);
    assert_eq!(
        clips(e).await.last().unwrap(),
        &("Victory".to_string(), 101_000, 130_000)
    );
    clear(e).await;

    // Whether another clip shows a win is about the win itself, even when the stream ends seconds
    // after it: a loud clip ending just before it, ending on it, or starting after it.
    for (from, to, outcome) in [
        (90_000, 125_000, "SUGGESTED"),
        (91_000, 126_000, "TOO_CLOSE"),
        (127_000, 130_000, "SUGGESTED"),
    ] {
        moment(app, "xm-b", "loud", "Loud moment", Some(60_000), loud)
            .await
            .unwrap();
        decide(app).await.unwrap();
        sqlx::query("UPDATE videos SET source_start_ms=$1,source_end_ms=$2 WHERE parent_id='xm-v' AND request_key LIKE 'auto:loud:%'")
            .bind(from)
            .bind(to)
            .execute(&app.db)
            .await
            .unwrap();
        moment(app, "xm-b", "win", "Victory", Some(126_000), None)
            .await
            .unwrap();
        decide(app).await.unwrap();
        assert_eq!(
            noted(e).await,
            vec![
                row("loud", 60_000, "SUGGESTED"),
                row("win", 126_000, outcome)
            ]
        );
        clear(e).await;
    }

    // Once copying stalls, the recording's end is no longer what the room is reacting to.
    e.sql("UPDATE videos SET ended_at=NULL WHERE id='xm-v'")
        .await;
    e.sql("UPDATE video_segments SET wall_start=wall_start-interval '10 minutes' WHERE video_id='xm-v'")
        .await;
    moment(app, "xm-b", "room", "Chat is going off", None, None)
        .await
        .unwrap();
    assert_eq!(noted(e).await, vec![]);

    // Nothing here is a real file: leave no media work behind.
    e.sql("DELETE FROM video_jobs WHERE video_id IN (SELECT id FROM videos WHERE owner_id='xm-owner')").await;
    e.sql("UPDATE videos SET status='DELETED' WHERE owner_id='xm-owner'")
        .await;
    e.sql("UPDATE broadcasts SET state='ENDED',started_at=now()-interval '90 days',ended_at=now()-interval '90 days' WHERE id='xm-b'")
        .await;
}
