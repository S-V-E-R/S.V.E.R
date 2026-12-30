use super::{FACTIONS, Tuning};
use crate::{
    App, ledger,
    profiles::{self, Res},
};
use chrono::{DateTime, Datelike, Duration, Months, Utc};
use serde_json::{Value, json};
use sqlx::{Connection, FromRow, PgConnection};

#[derive(FromRow, Clone)]
pub(super) struct Season {
    pub id: i64,
    pub number: i32,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub next_starts_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub winners: Vec<String>,
}
#[derive(FromRow, Clone)]
pub(super) struct Week {
    pub id: i64,
    pub season_id: i64,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

pub(crate) async fn lock(db: &mut PgConnection) -> Res<()> {
    // ponytail: one transaction lock serializes war writes; shard awards by member if measured
    // throughput requires it, retaining an exclusive checkpoint barrier for exact results.
    sqlx::query("SELECT pg_advisory_xact_lock(1398162770)")
        .execute(db)
        .await?;
    Ok(())
}
/// Runs a due checkpoint if no one else is, without waiting: read endpoints call this, then read
/// without the war lock, so page loads never queue influence awards behind them.
pub(super) async fn catch_up(app: &App) -> Res<()> {
    let mut tx = app.db.begin().await?;
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(1398162770)")
        .fetch_one(&mut *tx)
        .await?;
    if locked {
        let at = now(&mut tx).await?;
        try_advance(&mut tx, &app.config.factions, at).await?;
    }
    tx.commit().await?;
    Ok(())
}
pub(super) async fn now(db: &mut PgConnection) -> Res<DateTime<Utc>> {
    Ok(sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(db)
        .await?)
}
pub(super) async fn current(db: &mut PgConnection, at: DateTime<Utc>) -> Res<Option<Week>> {
    Ok(sqlx::query_as(
        "SELECT * FROM faction_weeks WHERE starts_at<=$1 AND ends_at>$1 AND completed_at IS NULL",
    )
    .bind(at)
    .fetch_optional(db)
    .await?)
}
pub(super) async fn latest(db: &mut PgConnection) -> Res<Option<Season>> {
    Ok(
        sqlx::query_as("SELECT * FROM faction_seasons ORDER BY number DESC LIMIT 1")
            .fetch_optional(db)
            .await?,
    )
}
fn next_monday(at: DateTime<Utc>) -> DateTime<Utc> {
    let date = at.date_naive() + Duration::days(7 - i64::from(at.weekday().num_days_from_monday()));
    date.and_hms_opt(0, 0, 0).unwrap().and_utc()
}
async fn create_week(db: &mut PgConnection, season: &Season, start: DateTime<Utc>) -> Res<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO faction_weeks(season_id,starts_at,ends_at) VALUES($1,$2,$3) RETURNING id",
    )
    .bind(season.id)
    .bind(start)
    .bind(next_monday(start).min(season.ends_at))
    .fetch_one(db)
    .await?)
}
async fn create_season(db: &mut PgConnection, number: i32, start: DateTime<Utc>) -> Res<Season> {
    let end = start
        .checked_add_months(Months::new(3))
        .ok_or_else(profiles::Fail::internal)?;
    let season: Season = sqlx::query_as("INSERT INTO faction_seasons(number,starts_at,ends_at,next_starts_at) VALUES($1,$2,$3,$4) RETURNING *")
        .bind(number).bind(start).bind(end).bind(end+Duration::days(7)).fetch_one(&mut *db).await?;
    sqlx::query("INSERT INTO faction_territories(season_id,genre,holder) SELECT $1,id,home FROM faction_genres")
        .bind(season.id).execute(&mut *db).await?;
    // King of the Hill: one genre per season, neutral ones first, picked by the season number.
    sqlx::query("UPDATE faction_seasons s SET hill=(SELECT g.id FROM faction_genres g ORDER BY (g.home IS NOT NULL),md5(s.number::text||g.id),g.id LIMIT 1) WHERE s.id=$1")
        .bind(season.id).execute(&mut *db).await?;
    create_week(db, &season, start).await?;
    Ok(season)
}

/// Must run under lock, in the same transaction as the caller's contribution/membership write.
/// Persisted completion and successor rows make recovery replay-safe, including long outages.
pub(super) async fn advance(db: &mut PgConnection, tuning: &Tuning, at: DateTime<Utc>) -> Res<()> {
    let Some(start) = tuning.starts_at else {
        return Ok(());
    };
    let mut season = match latest(db).await? {
        Some(s) => s,
        None => create_season(db, 1, start).await?,
    };
    loop {
        if at < season.starts_at {
            break;
        }
        let due: Option<Week> = sqlx::query_as("SELECT * FROM faction_weeks WHERE season_id=$1 AND completed_at IS NULL AND ends_at<=$2 ORDER BY ends_at LIMIT 1")
            .bind(season.id).bind(at).fetch_optional(&mut *db).await?;
        if let Some(week) = due {
            checkpoint(db, tuning, &week, at).await?;
            if week.ends_at < season.ends_at {
                let next = create_week(db, &season, week.ends_at).await?;
                elect(db, week.id, next).await?;
            } else {
                finish(db, tuning, &season, at).await?;
                season.finished_at = Some(at);
            }
            continue;
        }
        if season.finished_at.is_some() && at >= season.next_starts_at {
            season = create_season(db, season.number + 1, season.next_starts_at).await?;
            continue;
        }
        break;
    }
    Ok(())
}

/// `advance` for work that must not fail with it (chat, playback, payments, pages): a checkpoint
/// that fails is undone alone and logged, and `tick` retries it. Nothing counts until it succeeds,
/// because the week that ended is still the open one.
pub(super) async fn try_advance(
    db: &mut PgConnection,
    tuning: &Tuning,
    at: DateTime<Utc>,
) -> Res<()> {
    let mut step = db.begin().await?;
    if advance(&mut step, tuning, at).await.is_ok() {
        step.commit().await?;
    } else {
        step.rollback().await?;
        eprintln!("faction_event=checkpoint outcome=left_to_tick");
    }
    Ok(())
}

pub(super) async fn standings(
    db: &mut PgConnection,
    tuning: &Tuning,
    week: &Week,
    at: DateTime<Utc>,
) -> Res<Value> {
    let active: Vec<(String,i64)> = sqlx::query_as("SELECT i.faction,count(DISTINCT i.user_id) FROM faction_influence i JOIN faction_members m ON m.user_id=i.user_id AND m.faction=i.faction WHERE i.points>0 AND i.happened_at >= $1-interval '14 days' AND i.happened_at<$1 GROUP BY i.faction")
        .bind(at).fetch_all(&mut *db).await?;
    let totals: Vec<(String,String,i64)> = sqlx::query_as("SELECT genre,faction,sum(points)::bigint FROM faction_influence WHERE week_id=$1 GROUP BY genre,faction")
        .bind(week.id).fetch_all(&mut *db).await?;
    type GenreRow = (
        String,
        String,
        Option<String>,
        Option<String>,
        i32,
        Vec<String>,
        Option<i32>,
        Option<i32>,
        bool,
    );
    let genres: Vec<GenreRow> = sqlx::query_as("SELECT g.id,g.name,g.home,t.holder,g.position,g.neighbors,g.map_q,g.map_r,g.capital FROM faction_genres g JOIN faction_territories t ON t.genre=g.id AND t.season_id=$1 ORDER BY g.position,g.id")
        .bind(week.season_id).fetch_all(&mut *db).await?;
    let members: Vec<Value> = FACTIONS.iter().map(|f| json!({"faction":f,"active_members":active.iter().find(|(a,_)| a==f).map_or(0,|(_,n)|*n)})).collect();
    let rows: Vec<Value> = genres.into_iter().map(|(id,name,home,holder,position,neighbors,map_q,map_r,capital)| {
        let scores: Vec<(&str,(i64,i64))> = FACTIONS.iter().map(|f| {
            let raw=totals.iter().find(|(g,a,_)| g==&id && a==f).map_or(0,|(_,_,n)| *n);
            let divisor=active.iter().find(|(a,_)| a==f).map_or(0,|(_,n)|*n).max(tuning.minimum_divisor);
            (*f,(raw,divisor))
        }).collect();
        // Who takes the genre if the week ends on these scores. It changes hands only at the checkpoint.
        let pending = taker(tuning, holder.as_deref(), &scores);
        let scores: Vec<Value> = scores.iter().map(|(f,(raw,divisor))| json!({"faction":f,"influence":raw,"score":*raw as f64 / *divisor as f64})).collect();
        json!({"id":id,"name":name,"home":home,"holder":holder,"position":position,"neighbors":neighbors,"map":map_q.zip(map_r).map(|(q,r)| json!({"q":q,"r":r})),"capital":capital,"scores":scores,"pending":pending})
    }).collect();
    Ok(json!({"genres":rows,"factions":members}))
}

/// Integer cross multiplication avoids floating-point territory flips at the margin.
fn beats(a: (i64, i64), b: (i64, i64), margin: i64) -> bool {
    i128::from(a.0) * i128::from(b.1) * 10_000
        > i128::from(b.0) * i128::from(a.1) * i128::from(10_000 + margin)
}
/// The faction that takes a genre from `holder` on these (influence, divisor) scores, if any. The
/// live standings and the checkpoint both use it, so a pending flip is the flip that would happen.
fn taker<'a>(
    tuning: &Tuning,
    holder: Option<&str>,
    scores: &[(&'a str, (i64, i64))],
) -> Option<&'a str> {
    scores
        .iter()
        .find(|(f, score)| {
            if holder == Some(*f) || score.0 == 0 {
                return false;
            }
            if holder.is_none() && score.0 < tuning.neutral_minimum {
                return false;
            }
            scores.iter().all(|(other, other_score)| {
                other == f
                    || beats(
                        *score,
                        *other_score,
                        if holder.is_none() || holder == Some(*other) {
                            tuning.flip_margin_bps
                        } else {
                            0
                        },
                    )
            })
        })
        .map(|(f, _)| *f)
}
async fn checkpoint(
    db: &mut PgConnection,
    tuning: &Tuning,
    week: &Week,
    at: DateTime<Utc>,
) -> Res<()> {
    let mut result = standings(db, tuning, week, week.ends_at).await?;
    for item in result["genres"].as_array_mut().unwrap() {
        let taker = item.as_object_mut().unwrap().remove("pending");
        item["previous_holder"] = item["holder"].clone();
        if let Some(Value::String(faction)) = taker {
            sqlx::query("UPDATE faction_territories SET holder=$3 WHERE season_id=$1 AND genre=$2")
                .bind(week.season_id)
                .bind(item["id"].as_str())
                .bind(&faction)
                .execute(&mut *db)
                .await?;
            item["holder"] = json!(faction);
        }
    }
    for faction in FACTIONS {
        crate::events::emit_topic(
            &mut *db,
            &format!("faction:{faction}:war"),
            json!({"type": "checkpoint", "week": week.id, "result": result}),
        )
        .await?;
    }
    sqlx::query("UPDATE faction_weeks SET completed_at=$2,result=$3,last_error=NULL,attempts=attempts+1 WHERE id=$1 AND completed_at IS NULL")
        .bind(week.id).bind(at).bind(result).execute(db).await?;
    Ok(())
}
async fn elect(db: &mut PgConnection, previous: i64, next: i64) -> Res<()> {
    // Votes are private; no voter identities leave this module. A switch invalidates a stale vote.
    sqlx::query("INSERT INTO faction_targets(week_id,faction,genre) SELECT $2,faction,genre FROM (SELECT v.faction,v.genre,row_number() OVER(PARTITION BY v.faction ORDER BY count(*) DESC,v.genre) AS rank FROM faction_votes v JOIN faction_members m ON m.user_id=v.user_id AND m.faction=v.faction WHERE v.week_id=$1 GROUP BY v.faction,v.genre) t WHERE rank=1")
        .bind(previous).bind(next).execute(&mut *db).await?;
    let rows: Vec<(String,String,i64)> = sqlx::query_as("SELECT v.faction,v.candidate_id,count(*) FROM faction_moderator_votes v JOIN faction_members voter ON voter.user_id=v.user_id AND voter.faction=v.faction JOIN faction_members c ON c.user_id=v.candidate_id AND c.faction=v.faction AND c.moderator_candidate WHERE v.week_id=$1 GROUP BY v.faction,v.candidate_id HAVING count(*)>=3 ORDER BY count(*) DESC,v.candidate_id")
        .bind(previous).fetch_all(&mut *db).await?;
    let mut elected = [0; 3];
    for (faction, candidate, _) in rows {
        let index = FACTIONS.iter().position(|f| *f == faction).unwrap();
        if elected[index] >= 3 {
            continue;
        }
        if !profiles::channel_user_by_id(db, &candidate)
            .await?
            .is_some_and(|u| u.eligible && u.email_verified)
        {
            continue;
        }
        sqlx::query("INSERT INTO faction_moderators(week_id,user_id,faction) VALUES($1,$2,$3)")
            .bind(next)
            .bind(candidate)
            .bind(faction)
            .execute(&mut *db)
            .await?;
        elected[index] += 1;
    }
    Ok(())
}
async fn finish(
    db: &mut PgConnection,
    tuning: &Tuning,
    season: &Season,
    at: DateTime<Utc>,
) -> Res<()> {
    let counts: Vec<(String,i64)> = sqlx::query_as("SELECT holder,count(*) FROM faction_territories WHERE season_id=$1 AND holder IS NOT NULL GROUP BY holder")
        .bind(season.id).fetch_all(&mut *db).await?;
    let history: Vec<(String,i64)> = sqlx::query_as("SELECT h,count(*) FROM faction_weeks w CROSS JOIN LATERAL jsonb_array_elements(w.result->'genres') g CROSS JOIN LATERAL (SELECT CASE WHEN g ? 'previous_holder' THEN g->>'previous_holder' ELSE g->>'holder' END AS h) x WHERE w.season_id=$1 AND h IS NOT NULL GROUP BY 1")
        .bind(season.id).fetch_all(&mut *db).await?;
    // King of the Hill: whoever holds the Hill when the season ends gets it as extra territories.
    let hill_holder: Option<String> = sqlx::query_scalar("SELECT t.holder FROM faction_territories t JOIN faction_seasons s ON s.id=t.season_id AND s.hill=t.genre WHERE t.season_id=$1")
        .bind(season.id).fetch_optional(&mut *db).await?.flatten();
    let score = |f: &str| {
        (
            counts.iter().find(|(a, _)| a == f).map_or(0, |(_, n)| *n)
                + if hill_holder.as_deref() == Some(f) {
                    super::skirmish::HILL_BONUS
                } else {
                    0
                },
            history.iter().find(|(a, _)| a == f).map_or(0, |(_, n)| *n),
        )
    };
    let best = FACTIONS.iter().map(|f| score(f)).max().unwrap();
    // If both specified tie-breaks are equal, award joint winners; never choose by faction ID.
    let winners: Vec<String> = FACTIONS
        .iter()
        .filter(|f| score(f) == best)
        .map(|f| f.to_string())
        .collect();
    sqlx::query(
        "UPDATE faction_seasons SET finished_at=$2,winners=$3 WHERE id=$1 AND finished_at IS NULL",
    )
    .bind(season.id)
    .bind(at)
    .bind(&winners)
    .execute(&mut *db)
    .await?;
    // Rewards go to real members who fought for the winning side this season: verified, eligible,
    // and with influence earned for that faction. Joining the winner at the end earns nothing.
    // The bonus Valor is owed only to those who earned its minimum.
    sqlx::query("INSERT INTO faction_rewards(season_id,user_id,faction,awarded_at,valor_pending) SELECT $1,m.user_id,m.faction,$2,e.points>=$4 FROM faction_members m JOIN channel_users c ON c.id=m.user_id AND c.eligible JOIN users u ON u.id=m.user_id AND u.email_verified JOIN (SELECT i.user_id,i.faction,sum(i.points)::bigint AS points FROM faction_influence i JOIN faction_weeks w ON w.id=i.week_id WHERE w.season_id=$1 GROUP BY i.user_id,i.faction) e ON e.user_id=m.user_id AND e.faction=m.faction AND e.points>0 WHERE m.faction=ANY($3) ON CONFLICT DO NOTHING")
        .bind(season.id).bind(at).bind(&winners).bind(tuning.season_valor_minimum()).execute(&mut *db).await?;
    // Every member hears the result once, on the bell only. After an outage longer than the break
    // the next season starts in this same transaction, so switching isn't offered.
    let switching = if at < season.next_starts_at {
        format!(
            " You can switch factions until Season {} starts.",
            season.number + 1
        )
    } else {
        String::new()
    };
    let badge = format!(
        "Your side won, and the Season {} badge is on your profile.",
        season.number
    );
    let paid = if tuning.season_valor > 0 {
        format!(
            "Your side won. The Season {} badge is on your profile, and {} bonus Valor is on its way to your wallet.",
            season.number, tuning.season_valor
        )
    } else {
        badge.clone()
    };
    sqlx::query("INSERT INTO notifications(id,user_id,kind,channel_id,event_key,payload) SELECT gen_random_uuid()::text,m.user_id,'season',m.user_id,'season:'||$1,jsonb_build_object('title',$2::text,'body',CASE WHEN r.valor_pending THEN $6 WHEN r.user_id IS NOT NULL THEN $3 WHEN m.faction=ANY($4) THEN 'Your side won.' ELSE 'Next season, the map is redrawn.' END||$5,'url','/war-map')
        FROM faction_members m JOIN channel_users c ON c.id=m.user_id AND c.eligible LEFT JOIN faction_rewards r ON r.season_id=$1 AND r.user_id=m.user_id ON CONFLICT DO NOTHING")
        .bind(season.id)
        .bind(format!("Season {} is over: {} won", season.number, super::names(&winners)))
        .bind(badge)
        .bind(&winners)
        .bind(switching)
        .bind(paid)
        .execute(db).await?;
    Ok(())
}

pub async fn tick(app: &App) -> Res<()> {
    let mut tx = app.db.begin().await?;
    lock(&mut tx).await?;
    let at = now(&mut tx).await?;
    let outcome = advance(&mut tx, &app.config.factions, at).await;
    match outcome {
        Ok(()) => {
            tx.commit().await?;
            Ok(())
        }
        Err(error) => {
            tx.rollback().await?;
            sqlx::query("UPDATE faction_weeks SET attempts=attempts+1,last_error='Checkpoint failed; retry is safe.' WHERE completed_at IS NULL AND ends_at<=$1")
                .bind(at).execute(&app.db).await?;
            Err(error)
        }
    }
}

/// Credits the bonus Valor of every season reward still owed, once an amount is set. It runs apart
/// from the checkpoint and holds no war lock: a tribute takes its wallet's lock before the war's.
pub async fn pay_rewards(app: &App) -> Res<()> {
    let valor = app.config.factions.season_valor;
    if valor == 0 {
        return Ok(());
    }
    // A member restricted since the season ended is paid if the restriction lifts.
    let due: Vec<(i64, String)> = sqlx::query_as("SELECT r.season_id,r.user_id FROM faction_rewards r JOIN channel_users c ON c.id=r.user_id AND c.eligible WHERE r.valor_pending ORDER BY r.season_id,r.user_id LIMIT 500")
        .fetch_all(&app.db).await?;
    for (season, user) in due {
        // One member's failure never holds up the others.
        if pay_reward(app, season, &user, valor).await.is_err() {
            eprintln!("faction_event=season_valor outcome=retry");
        }
    }
    Ok(())
}
async fn pay_reward(app: &App, season: i64, user: &str, valor: i64) -> Res<()> {
    let wallet = format!("valor:{user}");
    let mut tx = app.db.begin().await?;
    ledger::lock(&mut tx, &wallet).await?;
    let owed = sqlx::query("UPDATE faction_rewards SET valor_pending=false WHERE season_id=$1 AND user_id=$2 AND valor_pending")
        .bind(season).bind(user).execute(&mut *tx).await?.rows_affected();
    if owed == 1 {
        ledger::post(
            &mut tx,
            "season_reward",
            &format!("season:{season}:{user}"),
            json!({"user": user, "season": season, "valor": valor}),
            &[
                (&wallet, "valor", valor),
                ("valor:rewards", "valor", -valor),
            ],
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn who_takes_a_genre() {
        let tuning = Tuning {
            flip_margin_bps: 500,
            neutral_minimum: 100,
            ..Tuning::default()
        };
        // (holder, influence per faction in FACTIONS order at equal size, taker)
        for (holder, points, expected) in [
            (Some("myria"), [100, 105, 0], None),
            (Some("myria"), [100, 106, 0], Some("aetheron")),
            (Some("myria"), [0, 1, 0], Some("aetheron")),
            (Some("myria"), [0, 0, 0], None),
            // Between two challengers any lead decides; the margin protects only the holder.
            (Some("myria"), [0, 200, 201], Some("glint")),
            (Some("myria"), [0, 200, 200], None),
            // Second place never takes it, even clear of the holder.
            (Some("myria"), [100, 150, 300], Some("glint")),
            (None, [99, 0, 0], None),
            (None, [100, 0, 0], Some("myria")),
            (None, [0, 1000, 1050], None),
            (None, [0, 1000, 1051], Some("glint")),
        ] {
            let scores: Vec<_> = FACTIONS
                .iter()
                .zip(points)
                .map(|(f, n)| (*f, (n, 1)))
                .collect();
            assert_eq!(
                taker(&tuning, holder, &scores),
                expected,
                "{holder:?} {points:?}"
            );
        }
    }
    #[test]
    fn checkpoint_edges() {
        assert!(!beats((105, 25), (100, 25), 500));
        assert!(beats((106, 25), (100, 25), 500));
        assert!(!beats((1000, 100), (250, 25), 500));
        let monday = "2026-10-05T00:00:00Z".parse().unwrap();
        assert_eq!(
            next_monday(monday),
            "2026-10-12T00:00:00Z".parse::<DateTime<Utc>>().unwrap()
        );
    }
}
