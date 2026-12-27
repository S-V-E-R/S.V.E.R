//! Guild tournaments (docs/TOURNAMENTS.md): signups, check-in, matches (bracket.rs), results both
//! captains report, casters and player records. Every change locks its tournament's row, so signups, reports
//! and results on one tournament happen one at a time.
use super::bracket::{self, Game, Plan};
use super::*;
use chrono::{DateTime, Duration, Utc};
use std::collections::{HashMap, HashSet};

const CHECK_IN: Duration = Duration::minutes(60);
const CASTERS: i64 = 4;
/// Open or running tournaments one guild can have at once.
const ACTIVE: i64 = 3;

#[derive(FromRow)]
struct Tournament {
    id: String,
    guild_id: String,
    category_id: String,
    title: String,
    rules: String,
    prize: String,
    format: String,
    swiss_rounds: Option<i16>,
    swiss_wins: Option<i16>,
    playoff: Option<String>,
    advance: Option<i16>,
    third_place: bool,
    final_reset: bool,
    team_size: i16,
    substitutes: i16,
    capacity: i16,
    best_of: i16,
    final_best_of: i16,
    adults_only: bool,
    starts_at: DateTime<Utc>,
    status: String,
    featured: Option<i16>,
    started_at: Option<DateTime<Utc>>,
    ended_at: Option<DateTime<Utc>>,
    revision: i64,
}
impl Tournament {
    fn plan(&self) -> Plan {
        Plan {
            format: self.format.clone(),
            rounds: self.swiss_rounds,
            wins: self.swiss_wins,
            playoff: self.playoff.clone(),
            advance: self.advance,
            third: self.third_place,
            reset: self.final_reset,
        }
    }
}
#[derive(FromRow)]
struct Entry {
    id: String,
    user_id: Option<String>,
    name: String,
    join_code: Option<String>,
    seed: Option<i16>,
    checked_in_at: Option<DateTime<Utc>>,
    out_at: Option<DateTime<Utc>>,
    place: Option<i16>,
}
async fn find(db: &mut PgConnection, id: &str, lock: bool) -> Res<(Tournament, Guild)> {
    // Only a fixed clause is interpolated.
    let t: Tournament = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT * FROM tournaments WHERE id=$1 AND removed_at IS NULL{}",
        if lock { " FOR UPDATE" } else { "" }
    )))
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(Fail::missing)?;
    let g = sqlx::query_as("SELECT * FROM guilds WHERE id=$1 AND status<>'REMOVED'")
        .bind(&t.guild_id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or_else(Fail::missing)?;
    Ok((t, g))
}
async fn entries(db: &mut PgConnection, t: &Tournament) -> Res<Vec<Entry>> {
    Ok(sqlx::query_as("SELECT * FROM tournament_entries WHERE tournament_id=$1 ORDER BY seed NULLS LAST,created_at,id")
        .bind(&t.id).fetch_all(db).await?)
}
async fn players(db: &mut PgConnection, entry: &str) -> Res<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM tournament_players WHERE entry_id=$1")
            .bind(entry)
            .fetch_one(db)
            .await?,
    )
}
/// A running tournament's matches, with who's in it (best seed first) and who has left.
struct Board {
    games: Vec<Game>,
    seeds: Vec<String>,
    out: HashSet<String>,
}
impl Board {
    async fn load(db: &mut PgConnection, t: &Tournament) -> Res<Self> {
        let games =
            sqlx::query_as("SELECT * FROM tournament_matches WHERE tournament_id=$1 ORDER BY n")
                .bind(&t.id)
                .fetch_all(&mut *db)
                .await?;
        let all = entries(db, t).await?;
        let out = all.iter().filter(|e| e.out_at.is_some());
        Ok(Self {
            games,
            out: out.map(|e| e.id.clone()).collect(),
            seeds: all.into_iter().map(|e| e.id).collect(),
        })
    }
    fn at(&self, n: i16) -> Res<usize> {
        self.games
            .iter()
            .position(|g| g.n == n)
            .ok_or_else(|| Fail::bad("Choose a match in this tournament."))
    }
    /// Moves everything on after a change, saves what's different from `was`, ends (or resumes) the
    /// tournament and tells captains whose match is newly ready.
    async fn save(
        mut self,
        db: &mut PgConnection,
        t: &Tournament,
        g: &Guild,
        was: &[Game],
    ) -> Res<()> {
        bracket::advance(&mut self.games, &t.plan(), &self.seeds, &self.out);
        let count = self.games.len() as i16;
        sqlx::query("DELETE FROM tournament_matches WHERE tournament_id=$1 AND n>$2")
            .bind(&t.id)
            .bind(count)
            .execute(&mut *db)
            .await?;
        for (i, m) in self.games.iter().enumerate() {
            if was.get(i) == Some(m) {
                continue;
            }
            sqlx::query("INSERT INTO tournament_matches(tournament_id,n,stage,round,slot,a_entry,b_entry,a_set,b_set,a_says_a,a_says_b,b_says_a,b_says_b,a_score,b_score,winner_entry,decided,forfeit,settled,win_to,win_b,lose_to,lose_b,starts_at)
                VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24)
                ON CONFLICT(tournament_id,n) DO UPDATE SET stage=$3,round=$4,slot=$5,a_entry=$6,b_entry=$7,a_set=$8,b_set=$9,a_says_a=$10,a_says_b=$11,b_says_a=$12,b_says_b=$13,a_score=$14,b_score=$15,winner_entry=$16,decided=$17,forfeit=$18,settled=$19,win_to=$20,win_b=$21,lose_to=$22,lose_b=$23,starts_at=$24")
                .bind(&t.id).bind(m.n).bind(&m.stage).bind(m.round).bind(m.slot).bind(&m.a_entry).bind(&m.b_entry)
                .bind(m.a_set).bind(m.b_set).bind(m.a_says_a).bind(m.a_says_b).bind(m.b_says_a).bind(m.b_says_b)
                .bind(m.a_score).bind(m.b_score).bind(&m.winner_entry).bind(m.decided).bind(m.forfeit).bind(m.settled)
                .bind(m.win_to).bind(m.win_b).bind(m.lose_to).bind(m.lose_b).bind(m.starts_at)
                .execute(&mut *db).await?;
        }
        let over = self.games.iter().all(|m| m.decided);
        sqlx::query("UPDATE tournaments SET status=CASE WHEN $2 THEN 'COMPLETED' ELSE 'LIVE' END,started_at=coalesce(started_at,now()),ended_at=CASE WHEN $2 THEN coalesce(ended_at,now()) END,featured=CASE WHEN featured<=$3 THEN featured END WHERE id=$1")
            .bind(&t.id).bind(over).bind(count).execute(&mut *db).await?;
        let (ids, places): (Vec<_>, Vec<_>) = bracket::places(&self.games, &self.seeds, &self.out)
            .into_iter()
            .unzip();
        sqlx::query("UPDATE tournament_entries e SET place=(SELECT p FROM unnest($2::text[],$3::smallint[]) x(id,p) WHERE x.id=e.id) WHERE tournament_id=$1")
            .bind(&t.id).bind(ids).bind(places).execute(&mut *db).await?;
        for n in bracket::ready(&self.games) {
            let m = &self.games[n as usize - 1];
            let same = |old: &&Game| (&old.a_entry, &old.b_entry) == (&m.a_entry, &m.b_entry);
            if was.get(n as usize - 1).filter(same).is_none() {
                ready(db, t, g, m).await?;
            }
        }
        Ok(())
    }
}
/// The team's name, or the player's.
const ENTRY_NAME: &str = "coalesce(nullif(e.name,''),(SELECT CASE WHEN c.eligible THEN c.display_name ELSE c.username END FROM channel_users c WHERE c.id=e.user_id AND c.deleted_at IS NULL),'Deleted user')";

/// A tournament notice. It's about something the recipient signed up for or runs, so neither a guild
/// mute nor a block with whoever acted (`by`) holds it back; a caster invitation checks those first.
/// Each call is a new event: the same news can be true twice (invited again, moved back).
async fn tell(
    db: &mut PgConnection,
    t: &Tournament,
    g: &Guild,
    recipient: &str,
    by: Option<&str>,
    title: &str,
) -> Res<()> {
    if by == Some(recipient) {
        return Ok(());
    }
    crate::alerts::community(
        db,
        recipient,
        None,
        "tournament",
        &format!("{}:{}", t.id, profiles::new_id()),
        None,
        &json!({"title":title,"body":t.title,"url":format!("/g/{}/tournaments/{}",g.slug,t.id)}),
    )
    .await
}
/// The tournament's own log, for its managers. The guild's log only gets hosting and cancelling, so a
/// long results list can't push membership changes out of it.
async fn log(
    db: &mut PgConnection,
    t: &Tournament,
    actor: &str,
    action: &str,
    n: Option<i16>,
    detail: &str,
) -> Res<()> {
    sqlx::query("INSERT INTO tournament_events(tournament_id,actor_id,action,n,detail) VALUES($1,$2,$3,$4,$5)")
        .bind(&t.id).bind(actor).bind(action).bind(n).bind(detail).execute(db).await?;
    Ok(())
}
async fn captains(db: &mut PgConnection, t: &str) -> Res<Vec<String>> {
    Ok(sqlx::query_scalar("SELECT user_id FROM tournament_entries WHERE tournament_id=$1 AND user_id IS NOT NULL AND out_at IS NULL")
        .bind(t).fetch_all(db).await?)
}

#[derive(Deserialize)]
struct Details {
    title: String,
    category: String,
    #[serde(default)]
    rules: String,
    #[serde(default)]
    prize: String,
    format: String,
    swiss_rounds: Option<i16>,
    swiss_wins: Option<i16>,
    playoff: Option<String>,
    advance: Option<i16>,
    #[serde(default)]
    third_place: bool,
    #[serde(default)]
    final_reset: bool,
    team_size: i16,
    #[serde(default)]
    substitutes: i16,
    capacity: i16,
    best_of: i16,
    final_best_of: i16,
    #[serde(default)]
    adults_only: bool,
    starts_at: DateTime<Utc>,
    revision: Option<i64>,
}
/// Settings that fit the format. Ones that don't apply to it are cleared, not refused.
fn format(d: &mut Details) -> Res<()> {
    let swiss = d.format == "SWISS";
    let table = swiss || d.format == "ROUND_ROBIN";
    if !table && !matches!(d.format.as_str(), "SINGLE" | "DOUBLE") {
        return Err(Fail::field("format", "Choose a format."));
    }
    if !swiss {
        (d.swiss_rounds, d.swiss_wins) = (None, None);
    } else if !matches!(
        (d.swiss_rounds, d.swiss_wins),
        (Some(3..=9), None) | (None, Some(2..=4))
    ) {
        return Err(Fail::field(
            "swiss_rounds",
            "Play 3 to 9 rounds, or until 2 to 4 wins or losses.",
        ));
    }
    if !table {
        d.playoff = None;
    }
    match d.playoff.as_deref() {
        None | Some("SINGLE" | "DOUBLE") => {}
        _ => {
            return Err(Fail::field(
                "playoff",
                "Choose single or double elimination.",
            ));
        }
    }
    if d.playoff.is_none() || d.swiss_wins.is_some() {
        d.advance = None;
    } else if !matches!(d.advance, Some(2 | 4 | 8 | 16)) {
        return Err(Fail::field("advance", "Choose how many reach the playoff."));
    }
    if d.format == "ROUND_ROBIN" && d.capacity > 16 {
        return Err(Fail::field("capacity", "Round robin takes up to 16."));
    }
    let ends = if table {
        d.playoff.as_deref()
    } else {
        Some(d.format.as_str())
    };
    (d.third_place, d.final_reset) = (
        d.third_place && ends == Some("SINGLE"),
        d.final_reset && ends == Some("DOUBLE"),
    );
    Ok(())
}
async fn check(db: &mut PgConnection, d: &mut Details, was: Option<&Tournament>) -> Res<()> {
    d.title = text::plain(&d.title, "title", 3, 80, 0, true)?;
    d.rules = text::plain(&d.rules, "rules", 0, 4000, 80, true)?;
    d.prize = text::plain(&d.prize, "prize", 0, 300, 3, true)?;
    if !(1..=10).contains(&d.team_size) {
        return Err(Fail::field("team_size", "Teams have 1 to 10 players."));
    }
    if !(0..=5).contains(&d.substitutes) || d.team_size == 1 && d.substitutes > 0 {
        return Err(Fail::field(
            "substitutes",
            "Teams can have up to 5 substitutes.",
        ));
    }
    format(d)?;
    if ![4, 8, 16, 32, 64].contains(&d.capacity) {
        return Err(Fail::field("capacity", "Choose 4, 8, 16, 32 or 64 places."));
    }
    if ![1, 3, 5, 7].contains(&d.best_of) || ![1, 3, 5, 7].contains(&d.final_best_of) {
        return Err(Fail::field("best_of", "Choose best of 1, 3, 5 or 7."));
    }
    let now = Utc::now();
    if was.is_none_or(|t| t.starts_at != d.starts_at)
        && !(now + Duration::minutes(5)..now + Duration::days(90)).contains(&d.starts_at)
    {
        return Err(Fail::field(
            "starts_at",
            "Choose a start time in the next 90 days.",
        ));
    }
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM stream_categories WHERE id=$1 AND (active OR id=$2))",
    )
    .bind(&d.category)
    .bind(was.map(|t| &t.category_id))
    .fetch_one(db)
    .await?;
    if !known {
        return Err(Fail::field("category", "Choose a game or category."));
    }
    Ok(())
}
async fn create(
    State(app): State<App>,
    jar: CookieJar,
    Path(slug): Path<String>,
    Json(mut d): Json<Details>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::rate(&app, format!("tournament-create:{}", user.id), 20, 86400).await?;
    let mut tx = app.db.begin().await?;
    // The guild lock keeps two officers from both taking the last place under the limit.
    lock(&mut tx).await?;
    let g = load(&mut tx, &slug).await?;
    manager(&mut tx, &g, &user.id, false).await?;
    // The picker also lists catalog games no one has streamed yet; choosing one adds its category.
    d.category = streams::catalog::select(&mut tx, &d.category).await?;
    check(&mut tx, &mut d, None).await?;
    let active: i64 = sqlx::query_scalar("SELECT count(*) FROM tournaments WHERE guild_id=$1 AND status IN ('OPEN','LIVE') AND removed_at IS NULL")
        .bind(&g.id).fetch_one(&mut *tx).await?;
    if active >= ACTIVE {
        return Err(Fail::conflict(
            "A guild can have three open tournaments. Finish or cancel one first.",
        ));
    }
    let id = profiles::new_id();
    sqlx::query("INSERT INTO tournaments(id,guild_id,created_by,category_id,title,rules,prize,team_size,capacity,best_of,final_best_of,adults_only,starts_at,format,swiss_rounds,swiss_wins,playoff,advance,third_place,final_reset,substitutes) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)")
        .bind(&id).bind(&g.id).bind(&user.id).bind(&d.category).bind(&d.title).bind(&d.rules).bind(&d.prize)
        .bind(d.team_size).bind(d.capacity).bind(d.best_of).bind(d.final_best_of).bind(d.adults_only).bind(d.starts_at)
        .bind(&d.format).bind(d.swiss_rounds).bind(d.swiss_wins).bind(&d.playoff).bind(d.advance).bind(d.third_place).bind(d.final_reset).bind(d.substitutes)
        .execute(&mut *tx).await?;
    event(&mut tx, &g.id, Some(&user.id), None, "tournament_created").await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id,"slug":g.slug})))
}
async fn edit(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    Json(mut d): Json<Details>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    let mut tx = app.db.begin().await?;
    let (t, g) = find(&mut tx, &id, true).await?;
    manager(&mut tx, &g, &user.id, false).await?;
    if t.status != "OPEN" {
        return Err(Fail::conflict("This tournament has already started."));
    }
    if d.revision != Some(t.revision) {
        return Err(Fail::stale());
    }
    d.category = streams::catalog::select(&mut tx, &d.category).await?;
    check(&mut tx, &mut d, Some(&t)).await?;
    let entered = entries(&mut tx, &t).await?.len();
    // People signed up for this game, team size and age limit.
    if entered > 0
        && (d.category != t.category_id
            || d.team_size != t.team_size
            || d.substitutes < t.substitutes
            || d.adults_only != t.adults_only)
    {
        return Err(Fail::conflict(
            "The game, team size and 18+ setting can't change after someone signs up, or substitutes go down.",
        ));
    }
    if entered > d.capacity as usize {
        return Err(Fail::field(
            "capacity",
            "More than that many have signed up.",
        ));
    }
    let moved = d.starts_at != t.starts_at;
    sqlx::query("UPDATE tournaments SET category_id=$2,title=$3,rules=$4,prize=$5,team_size=$6,capacity=$7,best_of=$8,final_best_of=$9,adults_only=$10,starts_at=$11,checkin_notified_at=CASE WHEN $12 THEN NULL ELSE checkin_notified_at END,format=$13,swiss_rounds=$14,swiss_wins=$15,playoff=$16,advance=$17,third_place=$18,final_reset=$19,substitutes=$20,revision=revision+1 WHERE id=$1")
        .bind(&t.id).bind(&d.category).bind(&d.title).bind(&d.rules).bind(&d.prize).bind(d.team_size).bind(d.capacity)
        .bind(d.best_of).bind(d.final_best_of).bind(d.adults_only).bind(d.starts_at).bind(moved)
        .bind(&d.format).bind(d.swiss_rounds).bind(d.swiss_wins).bind(&d.playoff).bind(d.advance).bind(d.third_place).bind(d.final_reset).bind(d.substitutes).execute(&mut *tx).await?;
    if moved {
        sqlx::query("UPDATE tournament_entries SET checked_in_at=NULL WHERE tournament_id=$1")
            .bind(&t.id)
            .execute(&mut *tx)
            .await?;
        for captain in captains(&mut tx, &t.id).await? {
            tell(
                &mut tx,
                &t,
                &g,
                &captain,
                Some(&user.id),
                "Tournament start time changed",
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok(Json(json!({"saved":true})))
}

/// Tells both captains who they play.
async fn ready(db: &mut PgConnection, t: &Tournament, g: &Guild, m: &Game) -> Res<()> {
    let (Some(a), Some(b)) = (&m.a_entry, &m.b_entry) else {
        return Ok(());
    };
    for (mine, theirs) in [(a, b), (b, a)] {
        // ENTRY_NAME is a fixed fragment; the ids are bound.
        let row: Option<(Option<String>, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT (SELECT user_id FROM tournament_entries WHERE id=$1),{ENTRY_NAME} FROM tournament_entries e WHERE e.id=$2")))
            .bind(mine).bind(theirs).fetch_optional(&mut *db).await?;
        if let Some((Some(captain), name)) = row {
            let title = format!("Your match is ready: you play {name}");
            tell(db, t, g, &captain, None, &title).await?;
        }
    }
    Ok(())
}
/// Draws the first matches from the entries that checked in with a full team. Seeds a manager set
/// come first, in order; everyone else is drawn at random. The rest are removed.
async fn start(db: &mut PgConnection, t: &Tournament, g: &Guild) -> Res<()> {
    sqlx::query("DELETE FROM tournament_entries e WHERE tournament_id=$1 AND (checked_in_at IS NULL OR user_id IS NULL OR (SELECT count(*) FROM tournament_players p WHERE p.entry_id=e.id)<$2)")
        .bind(&t.id).bind(i64::from(t.team_size)).execute(&mut *db).await?;
    let field = sqlx::query("UPDATE tournament_entries e SET seed=x.n,join_code=NULL FROM (SELECT id,row_number() OVER (ORDER BY seed NULLS LAST,random())::smallint AS n FROM tournament_entries WHERE tournament_id=$1) x WHERE e.id=x.id")
        .bind(&t.id).execute(&mut *db).await?.rows_affected();
    if field < 2 {
        // The caller's transaction rolls back, so nobody is removed.
        return Err(Fail::conflict(
            "At least two full, checked-in entries are needed to start.",
        ));
    }
    Board::load(db, t).await?.save(db, t, g, &[]).await
}
/// An entry leaves: gone from the list before the start; after it, their open match goes to the
/// opponent, now or as soon as there is one.
async fn withdraw(db: &mut PgConnection, t: &Tournament, g: &Guild, entry: &Entry) -> Res<()> {
    if t.status == "OPEN" {
        sqlx::query("DELETE FROM tournament_entries WHERE id=$1")
            .bind(&entry.id)
            .execute(db)
            .await?;
        return Ok(());
    }
    let mut board = Board::load(db, t).await?;
    let table = board.games.iter().all(|m| m.stage == "TABLE");
    let playing = board
        .games
        .iter()
        .any(|m| !m.decided && (table || m.side(&entry.id).is_some()));
    if t.status != "LIVE" || entry.out_at.is_some() || !playing {
        return Err(Fail::conflict("They're already out of this tournament."));
    }
    sqlx::query("UPDATE tournament_entries SET out_at=now() WHERE id=$1")
        .bind(&entry.id)
        .execute(&mut *db)
        .await?;
    board.out.insert(entry.id.clone());
    let was = board.games.clone();
    board.save(db, t, g, &was).await
}
async fn cancel(db: &mut PgConnection, t: &Tournament, g: &Guild, actor: Option<&str>) -> Res<()> {
    sqlx::query(
        "UPDATE tournaments SET status='CANCELLED',ended_at=now(),revision=revision+1 WHERE id=$1",
    )
    .bind(&t.id)
    .execute(&mut *db)
    .await?;
    event(db, &g.id, actor, None, "tournament_cancelled").await?;
    let casters: Vec<String> = sqlx::query_scalar(
        "SELECT user_id FROM tournament_casters WHERE tournament_id=$1 AND accepted_at IS NOT NULL",
    )
    .bind(&t.id)
    .fetch_all(&mut *db)
    .await?;
    let mut people = captains(db, &t.id).await?;
    people.extend(casters);
    people.sort();
    people.dedup();
    for person in people {
        let title = "Tournament cancelled";
        tell(db, t, g, &person, actor, title).await?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Move {
    Enter {
        #[serde(default)]
        name: String,
        handle: String,
    },
    Join {
        code: String,
        handle: String,
    },
    Leave,
    CheckIn {
        entry: Option<String>,
    },
    RemovePlayer {
        username: String,
    },
    /// A captain's report: their wins and their opponent's.
    Report {
        n: i16,
        mine: i16,
        theirs: i16,
    },
    AcceptCast,
    DeclineCast,
    /// The match on the cast, or none.
    Feature {
        n: Option<i16>,
    },
    /// Puts a caster on a match, or takes them off: a manager for anyone, a caster for themself.
    Cast {
        n: i16,
        username: String,
        on: bool,
    },
    /// When a match is played.
    Schedule {
        n: i16,
        starts_at: Option<DateTime<Utc>>,
    },
    Start,
    Cancel,
    Seed {
        entry: String,
        seed: Option<i16>,
    },
    RemoveEntry {
        entry: String,
    },
    /// A manager's result: a score, or the entry that wins by forfeit.
    Result {
        n: i16,
        a: Option<i16>,
        b: Option<i16>,
        winner: Option<String>,
    },
    InviteCaster {
        username: String,
        role: String,
    },
    RemoveCaster {
        username: String,
    },
}
/// Someone who can sign up here: a verified account in good standing the guild hasn't blocked, not
/// already in this tournament, and 18 or older when it asks for that.
async fn may_play(db: &mut PgConnection, t: &Tournament, g: &Guild, user: &str) -> Res<()> {
    if t.status != "OPEN" || g.status != "ACTIVE" {
        return Err(Fail::conflict("Signups are closed."));
    }
    eligible(db, user).await?;
    if barred(db, g, user).await? {
        return Err(Fail::denied("You can't join this guild's tournaments."));
    }
    let (inside, adult): (bool, bool) = sqlx::query_as("SELECT EXISTS(SELECT 1 FROM tournament_players WHERE tournament_id=$1 AND user_id=$2),coalesce((SELECT date_of_birth<=(now()-interval '18 years')::date FROM users WHERE id=$2),false)")
        .bind(&t.id).bind(user).fetch_one(db).await?;
    if inside {
        return Err(Fail::conflict("You're already in this tournament."));
    }
    if t.adults_only && !adult {
        return Err(Fail::denied(
            "This tournament is for players 18 or older, by the date of birth on your account.",
        ));
    }
    Ok(())
}
async fn barred(db: &mut PgConnection, g: &Guild, user: &str) -> Res<bool> {
    let blocked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM guild_blocks WHERE guild_id=$1 AND user_id=$2)",
    )
    .bind(&g.id)
    .bind(user)
    .fetch_one(&mut *db)
    .await?;
    Ok(blocked
        || match &g.leader_id {
            Some(leader) => profiles::blocked_between(db, leader, user).await?,
            None => true,
        })
}
async fn put_player(
    db: &mut PgConnection,
    t: &Tournament,
    entry: &str,
    user: &str,
    handle: &str,
) -> Res<()> {
    let handle = text::plain(handle, "handle", 1, 40, 0, true)?;
    sqlx::query(
        "INSERT INTO tournament_players(tournament_id,entry_id,user_id,handle) VALUES($1,$2,$3,$4)",
    )
    .bind(&t.id)
    .bind(entry)
    .bind(user)
    .bind(handle)
    .execute(db)
    .await?;
    Ok(())
}
async fn act(
    State(app): State<App>,
    jar: CookieJar,
    Path(id): Path<String>,
    Json(input): Json<Move>,
) -> Res<Json<Value>> {
    let user = profiles::signed_in(&app, &jar).await?;
    profiles::rate(&app, format!("tournament-action:{}", user.id), 90, 60).await?;
    if matches!(input, Move::InviteCaster { .. }) {
        profiles::rate(&app, format!("tournament-caster:{}", user.id), 30, 86400).await?;
    }
    let mut tx = app.db.begin().await?;
    let (t, g) = find(&mut tx, &id, true).await?;
    let all = entries(&mut tx, &t).await?;
    let mine = all
        .iter()
        .find(|e| e.user_id.as_deref() == Some(user.id.as_str()));
    let captain = || mine.ok_or_else(|| Fail::denied("Only the captain of an entry can do that."));
    let pick = |entry: &str| {
        all.iter()
            .find(|e| e.id == entry)
            .ok_or_else(|| Fail::bad("Choose an entry in this tournament."))
    };
    if matches!(
        input,
        Move::Start
            | Move::Cancel
            | Move::Seed { .. }
            | Move::RemoveEntry { .. }
            | Move::Result { .. }
            | Move::Schedule { .. }
            | Move::InviteCaster { .. }
            | Move::RemoveCaster { .. }
            | Move::CheckIn { entry: Some(_) }
    ) {
        manager(&mut tx, &g, &user.id, false).await?;
    } else {
        eligible(&mut tx, &user.id).await?;
    }
    let ended = matches!(t.status.as_str(), "COMPLETED" | "CANCELLED");
    match input {
        Move::Enter { name, handle } => {
            may_play(&mut tx, &t, &g, &user.id).await?;
            if all.len() >= t.capacity as usize {
                return Err(Fail::conflict("This tournament is full."));
            }
            let team = t.team_size > 1;
            let name = if team {
                text::plain(&name, "name", 2, 30, 0, true)?
            } else {
                String::new()
            };
            if team
                && all
                    .iter()
                    .any(|e| e.name.to_lowercase() == name.to_lowercase())
            {
                return Err(Fail::field("name", "Another team has that name."));
            }
            let entry = profiles::new_id();
            sqlx::query("INSERT INTO tournament_entries(id,tournament_id,user_id,name,join_code) VALUES($1,$2,$3,$4,$5)")
                .bind(&entry).bind(&t.id).bind(&user.id).bind(name).bind(team.then(profiles::new_id)).execute(&mut *tx).await?;
            put_player(&mut tx, &t, &entry, &user.id, &handle).await?;
        }
        Move::Join { code, handle } => {
            may_play(&mut tx, &t, &g, &user.id).await?;
            let entry = all
                .iter()
                .find(|e| e.join_code.as_deref() == Some(code.trim()))
                .ok_or_else(|| {
                    Fail::bad("That team link no longer works. Ask the captain for a new one.")
                })?;
            if let Some(captain) = &entry.user_id
                && profiles::blocked_between(&mut tx, captain, &user.id).await?
            {
                return Err(Fail::denied("You can't join this team."));
            }
            if players(&mut tx, &entry.id).await? >= i64::from(t.team_size + t.substitutes) {
                return Err(Fail::conflict("This team is full."));
            }
            put_player(&mut tx, &t, &entry.id, &user.id, &handle).await?;
        }
        Move::Leave => match mine {
            Some(entry) if !ended => withdraw(&mut tx, &t, &g, entry).await?,
            _ if t.status == "OPEN" => remove_player(&mut tx, &t, &user.id).await?,
            _ => {
                return Err(Fail::conflict(
                    "Only the captain can withdraw a team after the start.",
                ));
            }
        },
        Move::RemovePlayer { username } => {
            let entry = captain()?;
            if t.status != "OPEN" {
                return Err(Fail::conflict("Teams are locked after the start."));
            }
            let player = profiles::account_by_name(&mut tx, username.trim())
                .await?
                .ok_or_else(Fail::channel_missing)?;
            let teammate: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM tournament_players WHERE entry_id=$1 AND user_id=$2)",
            )
            .bind(&entry.id)
            .bind(&player.id)
            .fetch_one(&mut *tx)
            .await?;
            if !teammate || player.id == user.id {
                return Err(Fail::bad("Choose one of your teammates."));
            }
            remove_player(&mut tx, &t, &player.id).await?;
            // The link they joined with stops working, so they can't come straight back.
            sqlx::query("UPDATE tournament_entries SET join_code=$2 WHERE id=$1")
                .bind(&entry.id)
                .bind(profiles::new_id())
                .execute(&mut *tx)
                .await?;
        }
        Move::CheckIn { entry } => {
            let entry = match &entry {
                Some(id) => pick(id)?,
                None => captain()?,
            };
            if t.status != "OPEN" || Utc::now() < t.starts_at - CHECK_IN {
                return Err(Fail::conflict(
                    "Check-in opens an hour before the start time.",
                ));
            }
            if players(&mut tx, &entry.id).await? < i64::from(t.team_size) {
                return Err(Fail::conflict("The team needs enough players to check in."));
            }
            sqlx::query("UPDATE tournament_entries SET checked_in_at=coalesce(checked_in_at,now()) WHERE id=$1")
                .bind(&entry.id).execute(&mut *tx).await?;
        }
        Move::Report { n, mine, theirs } => {
            let entry = captain()?;
            let mut board = Board::load(&mut tx, &t).await?;
            let i = board.at(n)?;
            let was = board.games.clone();
            let m = &mut board.games[i];
            let b = m
                .side(&entry.id)
                .ok_or_else(|| Fail::denied("You aren't playing this match."))?;
            if t.status != "LIVE" || matches!(m.state(), "done" | "waiting") {
                return Err(Fail::conflict("This match isn't waiting for a score."));
            }
            let said = if b { (theirs, mine) } else { (mine, theirs) };
            score_ok(&t, m, said)?;
            if b {
                (m.b_says_a, m.b_says_b) = (Some(said.0), Some(said.1));
            } else {
                (m.a_says_a, m.a_says_b) = (Some(said.0), Some(said.1));
            }
            match m.reported(!b) {
                Some(other) if other == said => {
                    let winner = if said.0 > said.1 {
                        &m.a_entry
                    } else {
                        &m.b_entry
                    };
                    let winner = winner.clone().ok_or_else(Fail::internal)?;
                    bracket::decide(&mut board.games, i, &winner, Some(said), false, &board.out);
                }
                Some(_) if was[i].state() != "disputed" => {
                    let managers: Vec<String> = sqlx::query_scalar("SELECT user_id FROM guild_members WHERE guild_id=$1 AND (officer OR user_id=$2)")
                        .bind(&g.id).bind(&g.leader_id).fetch_all(&mut *tx).await?;
                    for person in managers {
                        let title = "A match needs you: the captains reported different scores";
                        tell(&mut tx, &t, &g, &person, None, title).await?;
                    }
                }
                _ => {}
            }
            board.save(&mut tx, &t, &g, &was).await?;
        }
        Move::AcceptCast => {
            if ended {
                return Err(Fail::conflict("This tournament is over."));
            }
            let changed = sqlx::query("UPDATE tournament_casters SET accepted_at=coalesce(accepted_at,now()) WHERE tournament_id=$1 AND user_id=$2")
                .bind(&t.id).bind(&user.id).execute(&mut *tx).await?.rows_affected();
            if changed == 0 {
                return Err(Fail::conflict("There's no caster invitation to accept."));
            }
        }
        Move::DeclineCast => {
            sqlx::query("DELETE FROM tournament_casters WHERE tournament_id=$1 AND user_id=$2")
                .bind(&t.id)
                .bind(&user.id)
                .execute(&mut *tx)
                .await?;
        }
        Move::Feature { n } => {
            if !casting(&mut tx, &t, &user.id).await? {
                manager(&mut tx, &g, &user.id, false).await?;
            }
            if let Some(n) = n {
                Board::load(&mut tx, &t).await?.at(n)?;
            }
            sqlx::query("UPDATE tournaments SET featured=$2 WHERE id=$1")
                .bind(&t.id)
                .bind(n)
                .execute(&mut *tx)
                .await?;
        }
        Move::Cast { n, username, on } => {
            let caster =
                profiles::account_by_name(&mut tx, username.trim().trim_start_matches('@'))
                    .await?
                    .ok_or_else(Fail::channel_missing)?;
            if caster.id != user.id {
                manager(&mut tx, &g, &user.id, false).await?;
            }
            if !casting(&mut tx, &t, &caster.id).await? {
                return Err(Fail::bad("Choose a caster who accepted."));
            }
            Board::load(&mut tx, &t).await?.at(n)?;
            sqlx::query(if on {
                "INSERT INTO tournament_cast(tournament_id,n,user_id) VALUES($1,$2,$3) ON CONFLICT DO NOTHING"
            } else {
                "DELETE FROM tournament_cast WHERE tournament_id=$1 AND n=$2 AND user_id=$3"
            })
            .bind(&t.id)
            .bind(n)
            .bind(&caster.id)
            .execute(&mut *tx)
            .await?;
        }
        Move::Schedule { n, starts_at } => {
            let now = Utc::now();
            if starts_at.is_some_and(|at| {
                !(now - Duration::days(1)..now + Duration::days(90)).contains(&at)
            }) {
                return Err(Fail::field(
                    "starts_at",
                    "Choose a time in the next 90 days.",
                ));
            }
            let changed = sqlx::query("UPDATE tournament_matches SET starts_at=$3 WHERE tournament_id=$1 AND n=$2 AND NOT decided")
                .bind(&t.id).bind(n).bind(starts_at).execute(&mut *tx).await?.rows_affected();
            if changed == 0 {
                return Err(Fail::conflict("Choose a match that hasn't been played."));
            }
        }
        Move::Start => {
            if t.status != "OPEN" {
                return Err(Fail::conflict("This tournament has already started."));
            }
            if Utc::now() < t.starts_at {
                return Err(Fail::conflict(
                    "You can start it at the start time. To begin sooner, change the time first.",
                ));
            }
            start(&mut tx, &t, &g).await?;
            log(&mut tx, &t, &user.id, "started", None, "").await?;
        }
        Move::Cancel => {
            if ended {
                return Err(Fail::conflict("This tournament is over."));
            }
            cancel(&mut tx, &t, &g, Some(&user.id)).await?;
        }
        Move::Seed { entry, seed } => {
            let entry = pick(&entry)?;
            if t.status != "OPEN" {
                return Err(Fail::conflict("Seeds are set before the start."));
            }
            if seed.is_some_and(|s| !(1..=64).contains(&s)) {
                return Err(Fail::field("seed", "Seeds are 1 to 64."));
            }
            if seed.is_some() && all.iter().any(|e| e.seed == seed && e.id != entry.id) {
                return Err(Fail::field("seed", "Another entry has that seed."));
            }
            sqlx::query("UPDATE tournament_entries SET seed=$2 WHERE id=$1")
                .bind(&entry.id)
                .bind(seed)
                .execute(&mut *tx)
                .await?;
        }
        Move::RemoveEntry { entry } => {
            let entry = pick(&entry)?;
            // ENTRY_NAME is a fixed fragment; the id is bound.
            let name: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT {ENTRY_NAME} FROM tournament_entries e WHERE e.id=$1"
            )))
            .bind(&entry.id)
            .fetch_one(&mut *tx)
            .await?;
            withdraw(&mut tx, &t, &g, entry).await?;
            log(&mut tx, &t, &user.id, "removed", None, &name).await?;
            if let Some(captain) = &entry.user_id {
                let title = "You were removed from a tournament";
                tell(&mut tx, &t, &g, captain, Some(&user.id), title).await?;
            }
        }
        Move::Result { n, a, b, winner } => {
            if !matches!(t.status.as_str(), "LIVE" | "COMPLETED") {
                return Err(Fail::conflict("This tournament isn't running."));
            }
            let mut board = Board::load(&mut tx, &t).await?;
            let i = board.at(n)?;
            let was = board.games.clone();
            let m = was[i].clone();
            let (Some(a_entry), Some(b_entry)) = (&m.a_entry, &m.b_entry) else {
                return Err(Fail::conflict("This match doesn't have two sides."));
            };
            if board.out.contains(a_entry) || board.out.contains(b_entry) {
                return Err(Fail::conflict("One side of this match withdrew."));
            }
            let score = a.zip(b);
            let winner = match (score, &winner) {
                (Some(s), None) => {
                    score_ok(&t, &m, s)?;
                    if s.0 > s.1 { a_entry } else { b_entry }
                }
                (None, Some(w)) if m.side(w).is_some() => w,
                _ => return Err(Fail::bad("Enter a score, or choose who wins by forfeit.")),
            };
            if m.decided && !bracket::reopen(&mut board.games, &t.plan(), i) {
                return Err(Fail::conflict(
                    "A later match that depends on this one has been played, so it can't change.",
                ));
            }
            bracket::decide(&mut board.games, i, winner, score, true, &board.out);
            board.save(&mut tx, &t, &g, &was).await?;
            let detail = score.map_or("forfeit".into(), |(a, b)| format!("{a}–{b}"));
            log(&mut tx, &t, &user.id, "result", Some(n), &detail).await?;
        }
        Move::InviteCaster { username, role } => {
            if !matches!(role.as_str(), "play_by_play" | "analyst" | "host") {
                return Err(Fail::field("role", "Choose what they do on the cast."));
            }
            if ended {
                return Err(Fail::conflict("This tournament is over."));
            }
            let caster =
                profiles::account_by_name(&mut tx, username.trim().trim_start_matches('@'))
                    .await?
                    .ok_or_else(Fail::channel_missing)?;
            if !caster.eligible
                || !caster.email_verified
                || barred(&mut tx, &g, &caster.id).await?
                || profiles::blocked_between(&mut tx, &user.id, &caster.id).await?
            {
                return Err(Fail::denied("You can't invite this account."));
            }
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM tournament_casters WHERE tournament_id=$1 AND user_id<>$2",
            )
            .bind(&t.id)
            .bind(&caster.id)
            .fetch_one(&mut *tx)
            .await?;
            if count >= CASTERS {
                return Err(Fail::conflict("A tournament can have four casters."));
            }
            // A manager casting their own guild's tournament has nothing to accept.
            let fresh: bool = sqlx::query_scalar("INSERT INTO tournament_casters(tournament_id,user_id,invited_by,accepted_at,role) VALUES($1,$2,$3,CASE WHEN $2=$3 THEN now() END,$4) ON CONFLICT(tournament_id,user_id) DO UPDATE SET role=$4 RETURNING xmax=0")
                .bind(&t.id).bind(&caster.id).bind(&user.id).bind(&role).fetch_one(&mut *tx).await?;
            if fresh && notify_allowed(&mut tx, &g.id, &caster.id).await? {
                let title = "You're invited to cast a tournament";
                tell(&mut tx, &t, &g, &caster.id, Some(&user.id), title).await?;
            }
        }
        Move::RemoveCaster { username } => {
            sqlx::query("DELETE FROM tournament_casters WHERE tournament_id=$1 AND user_id=(SELECT id FROM users WHERE lower(username)=lower($2))")
                .bind(&t.id).bind(username.trim()).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(Json(json!({"saved":true})))
}
async fn casting(db: &mut PgConnection, t: &Tournament, user: &str) -> Res<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM tournament_casters WHERE tournament_id=$1 AND user_id=$2 AND accepted_at IS NOT NULL)")
        .bind(&t.id).bind(user).fetch_one(db).await?)
}
fn score_ok(t: &Tournament, m: &Game, score: (i16, i16)) -> Res<()> {
    let best_of = if m.is_final() {
        t.final_best_of
    } else {
        t.best_of
    };
    if bracket::valid_score(best_of, score) {
        return Ok(());
    }
    Err(Fail::bad(format!(
        "This match is best of {best_of}: the winner needs {} and the other side fewer.",
        best_of / 2 + 1
    )))
}
/// A teammate leaves before the start; the team checks in again once it's full.
async fn remove_player(db: &mut PgConnection, t: &Tournament, user: &str) -> Res<()> {
    let entry: Option<String> = sqlx::query_scalar(
        "DELETE FROM tournament_players WHERE tournament_id=$1 AND user_id=$2 RETURNING entry_id",
    )
    .bind(&t.id)
    .bind(user)
    .fetch_optional(&mut *db)
    .await?;
    let entry = entry.ok_or_else(|| Fail::conflict("You aren't in this tournament."))?;
    sqlx::query("UPDATE tournament_entries SET checked_in_at=NULL WHERE id=$1")
        .bind(entry)
        .execute(db)
        .await?;
    Ok(())
}

/// Cards for a list: `filter` is one of the fixed clauses below, with `$1` bound to `arg`.
async fn cards(app: &App, filter: &'static str, arg: Option<&str>) -> Res<Value> {
    // ENTRY_NAME and the filter are fixed SQL.
    let items: Vec<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT jsonb_build_object('id',t.id,'title',t.title,'category',k.name,'team_size',t.team_size,'capacity',t.capacity,'format',t.format,'starts_at',t.starts_at,'status',t.status,
            'entries',(SELECT count(*) FROM tournament_entries e WHERE e.tournament_id=t.id),
            'champion',CASE WHEN t.status='COMPLETED' THEN (SELECT {ENTRY_NAME} FROM tournament_entries e WHERE e.tournament_id=t.id AND e.place=1) END,
            'guild',jsonb_build_object('slug',g.slug,'name',g.name,'tag',g.tag,'verified',g.verified))
        FROM tournaments t JOIN guilds g ON g.id=t.guild_id JOIN stream_categories k ON k.id=t.category_id
        WHERE t.removed_at IS NULL AND g.status<>'REMOVED' AND {filter}"
    )))
    .bind(arg)
    .fetch_all(&app.db)
    .await?;
    Ok(json!({ "items": items }))
}
/// GET /api/tournaments: up to six running ones, then the next to start, across every guild. One that
/// started over two weeks ago is left to its guild's page, so an abandoned one can't hold a place.
async fn upcoming(State(app): State<App>) -> Res<Json<Value>> {
    Ok(Json(cards(&app, "$1::text IS NULL AND g.status='ACTIVE' AND t.id IN ((SELECT x.id FROM tournaments x JOIN guilds y ON y.id=x.guild_id AND y.status='ACTIVE' WHERE x.status='LIVE' AND x.removed_at IS NULL AND x.started_at>now()-interval '14 days' ORDER BY x.started_at DESC LIMIT 6) UNION ALL (SELECT x.id FROM tournaments x JOIN guilds y ON y.id=x.guild_id AND y.status='ACTIVE' WHERE x.status='OPEN' AND x.removed_at IS NULL ORDER BY x.starts_at LIMIT 12)) ORDER BY t.status='LIVE' DESC,t.starts_at,t.id LIMIT 12", None).await?))
}
async fn of_guild(State(app): State<App>, Path(slug): Path<String>) -> Res<Json<Value>> {
    // ponytail: the newest 30, no paging; add an offset when a guild has run more than that.
    Ok(Json(cards(&app, "lower(g.slug)=lower($1) AND t.status<>'CANCELLED' ORDER BY t.status IN ('OPEN','LIVE') DESC,CASE WHEN t.status IN ('OPEN','LIVE') THEN t.starts_at END,t.starts_at DESC,t.id LIMIT 30", Some(&slug)).await?))
}
async fn page(State(app): State<App>, jar: CookieJar, Path(id): Path<String>) -> Res<Json<Value>> {
    let viewer = profiles::viewer(&app, &jar).await?;
    let me = viewer.as_ref().map_or("", |u| u.id.as_str());
    let mut db = app.db.acquire().await?;
    let (t, g) = find(&mut db, &id, false).await?;
    let manage = !me.is_empty()
        && match manager(&mut db, &g, me, false).await {
            Ok(()) => true,
            Err(e) if e.status == axum::http::StatusCode::FORBIDDEN => false,
            Err(e) => return Err(e),
        };
    let category: String = sqlx::query_scalar("SELECT name FROM stream_categories WHERE id=$1")
        .bind(&t.category_id)
        .fetch_one(&mut *db)
        .await?;
    let all = entries(&mut db, &t).await?;
    // chip_sql is a fixed fragment.
    let rows: Vec<(String, String, String, Value)> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT p.entry_id,p.user_id,p.handle,{} FROM tournament_players p JOIN channel_users c ON c.id=p.user_id WHERE p.tournament_id=$1 ORDER BY p.joined_at,p.user_id", profiles::chip_sql("c"))))
        .bind(&t.id).fetch_all(&mut *db).await?;
    // Every tournament they've played, this one included.
    let records: HashMap<String, (i64, i64)> = sqlx::query_as::<_, (String, i64, i64)>("SELECT p.user_id,count(*) FILTER (WHERE m.winner_entry=p.entry_id),count(*) FILTER (WHERE m.winner_entry<>p.entry_id) FROM tournament_players here JOIN tournament_players p ON p.user_id=here.user_id JOIN tournaments t ON t.id=p.tournament_id AND t.removed_at IS NULL JOIN tournament_matches m ON m.a_entry=p.entry_id OR m.b_entry=p.entry_id WHERE here.tournament_id=$1 AND m.winner_entry IS NOT NULL AND m.a_entry IS NOT NULL AND m.b_entry IS NOT NULL GROUP BY p.user_id")
        .bind(&t.id).fetch_all(&mut *db).await?.into_iter().map(|(id, won, lost)| (id, (won, lost))).collect();
    let mine = rows.iter().find(|p| p.1 == me).map(|p| p.0.clone());
    let inside = manage || mine.is_some();
    let list: Vec<Value> = all
        .iter()
        .map(|e| {
            let team: Vec<Value> = rows
                .iter()
                .filter(|p| p.0 == e.id)
                .map(|p| {
                    json!({"user":p.3,"captain":e.user_id.as_deref()==Some(p.1.as_str()),"handle":inside.then_some(&p.2),"record":records.get(&p.1)})
                })
                .collect();
            json!({"id":e.id,"name":e.name,"seed":e.seed,"checked_in":e.checked_in_at.is_some(),"out":e.out_at.is_some(),"place":e.place,"players":team})
        })
        .collect();
    let captain = all
        .iter()
        .find(|e| !me.is_empty() && e.user_id.as_deref() == Some(me));
    let board = Board::load(&mut db, &t).await?;
    let matches: Vec<Value> = board
        .games
        .iter()
        .map(|m| {
            // Reports stay between the two captains and the managers.
            let side = captain.and_then(|e| m.side(&e.id));
            let reports = (manage || side.is_some())
                .then(|| json!({"a":m.reported(false),"b":m.reported(true)}));
            json!({"n":m.n,"stage":m.stage,"round":m.round,"slot":m.slot,"a":m.a_entry,"b":m.b_entry,"a_set":m.a_set,"b_set":m.b_set,"a_score":m.a_score,"b_score":m.b_score,"winner":m.winner_entry,"forfeit":m.forfeit,"settled":m.settled,"state":m.state(),"win_to":m.win_to,"win_b":m.win_b,"lose_to":m.lose_to,"lose_b":m.lose_b,"starts_at":m.starts_at,"reports":reports})
        })
        .collect();
    let standings: Vec<Value> = if board.games.iter().any(|m| m.stage == "TABLE") {
        let drawn = |e: &str| {
            let inside = |m: &Game| m.stage != "TABLE" && m.side(e).is_some();
            board.games.iter().any(inside)
        };
        let playoff = board.games.iter().any(|m| m.stage != "TABLE");
        bracket::table(&board.games, &board.seeds)
            .into_iter()
            .map(|l| {
                let state = if board.out.contains(&l.entry) {
                    "withdrew"
                } else if t.swiss_wins.is_some_and(|w| l.wins >= w) || drawn(&l.entry) {
                    "through"
                } else if t.swiss_wins.is_some_and(|w| l.losses >= w) || playoff {
                    "out"
                } else {
                    "playing"
                };
                json!({"entry":l.entry,"wins":l.wins,"losses":l.losses,"buchholz":l.buchholz,"sonneborn":l.sonneborn,"games":l.games,"state":state})
            })
            .collect()
    } else {
        Vec::new()
    };
    let casters: Vec<(String, bool, String, Vec<i16>, Value)> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT k.user_id,k.accepted_at IS NOT NULL,k.role,ARRAY(SELECT x.n FROM tournament_cast x WHERE x.tournament_id=k.tournament_id AND x.user_id=k.user_id ORDER BY x.n),{} FROM tournament_casters k JOIN channel_users c ON c.id=k.user_id WHERE k.tournament_id=$1 ORDER BY k.created_at,k.user_id", profiles::chip_sql("c"))))
        .bind(&t.id).fetch_all(&mut *db).await?;
    let casting = casters.iter().find(|k| k.0 == me).map(|k| k.1);
    // An invitation is public only once the caster accepts it.
    let shown: Vec<Value> = casters
        .iter()
        .filter(|k| k.1 || manage)
        .map(|k| json!({"user":k.4,"role":k.2,"matches":k.3,"accepted":k.1}))
        .collect();
    let log: Vec<Value> = if manage {
        sqlx::query_scalar("SELECT jsonb_build_object('id',e.id,'action',e.action,'n',e.n,'detail',e.detail,'actor',(SELECT username FROM channel_users WHERE id=e.actor_id AND deleted_at IS NULL),'created_at',e.created_at) FROM tournament_events e WHERE e.tournament_id=$1 ORDER BY e.id DESC LIMIT 200")
            .bind(&t.id).fetch_all(&mut *db).await?
    } else {
        Vec::new()
    };
    let mut value = json!({
        "tournament":{"id":t.id,"title":t.title,"rules":t.rules,"prize":t.prize,"category":{"id":t.category_id,"name":category},"format":t.format,"swiss_rounds":t.swiss_rounds,"swiss_wins":t.swiss_wins,"playoff":t.playoff,"advance":t.advance,"third_place":t.third_place,"final_reset":t.final_reset,"team_size":t.team_size,"substitutes":t.substitutes,"capacity":t.capacity,"best_of":t.best_of,"final_best_of":t.final_best_of,"adults_only":t.adults_only,"starts_at":t.starts_at,"checkin_at":t.starts_at-CHECK_IN,"status":t.status,"started_at":t.started_at,"ended_at":t.ended_at,"featured":t.featured,"revision":t.revision},
        "guild":read::card(&app,&mut db,&g).await?,
        "entries":list,"matches":matches,"standings":standings,"casters":shown,"log":log,
        "viewer":{"signed_in":viewer.is_some(),"can_manage":manage,"entry":mine,"captain":captain.is_some(),"join_code":captain.and_then(|e|e.join_code.as_ref()),"casting":casting},
    });
    profiles::hydrate(&app, &mut value);
    Ok(Json(value))
}

/// GET /api/channels/{username}/tournaments: finished tournaments this person played, with their
/// record, and the ones they cast.
async fn of_channel(State(app): State<App>, Path(username): Path<String>) -> Res<Json<Value>> {
    let mut db = app.db.acquire().await?;
    let user = profiles::eligible_by_name(&mut db, &username)
        .await?
        .ok_or_else(Fail::channel_missing)?;
    // ponytail: the latest 50, and the record adds up only those; page it when someone gets there.
    let played: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',t.id,'title',t.title,'guild',g.slug,'category',k.name,'team',e.name,'place',e.place,'entries',(SELECT count(*) FROM tournament_entries x WHERE x.tournament_id=t.id),'ended_at',t.ended_at,'wins',r.wins,'losses',r.losses) FROM tournament_players p JOIN tournament_entries e ON e.id=p.entry_id JOIN tournaments t ON t.id=p.tournament_id AND t.status='COMPLETED' AND t.removed_at IS NULL JOIN guilds g ON g.id=t.guild_id AND g.status<>'REMOVED' JOIN stream_categories k ON k.id=t.category_id
        CROSS JOIN LATERAL (SELECT count(*) FILTER (WHERE m.winner_entry=e.id) AS wins,count(*) FILTER (WHERE m.winner_entry<>e.id) AS losses FROM tournament_matches m WHERE (m.a_entry=e.id OR m.b_entry=e.id) AND m.a_entry IS NOT NULL AND m.b_entry IS NOT NULL) r
        WHERE p.user_id=$1 ORDER BY t.ended_at DESC,t.id LIMIT 50")
        .bind(&user.id).fetch_all(&mut *db).await?;
    let cast: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('id',t.id,'title',t.title,'guild',g.slug,'category',k.name,'role',c.role,'ended_at',t.ended_at) FROM tournament_casters c JOIN tournaments t ON t.id=c.tournament_id AND t.status='COMPLETED' AND t.removed_at IS NULL JOIN guilds g ON g.id=t.guild_id AND g.status<>'REMOVED' JOIN stream_categories k ON k.id=t.category_id WHERE c.user_id=$1 AND c.accepted_at IS NOT NULL ORDER BY t.ended_at DESC,t.id LIMIT 50")
        .bind(&user.id).fetch_all(&mut *db).await?;
    let sum = |key: &str| played.iter().filter_map(|p| p[key].as_i64()).sum::<i64>();
    Ok(Json(
        json!({"wins":sum("wins"),"losses":sum("losses"),"played":played,"cast":cast}),
    ))
}

/// Opens check-in (one notice to each captain an hour before the start), and cancels what can no
/// longer run: nobody pressed start within a day, or the guild closed.
pub(super) async fn tick(app: &App) -> Res<()> {
    let due: Vec<String> = sqlx::query_scalar("SELECT t.id FROM tournaments t JOIN guilds g ON g.id=t.guild_id WHERE t.removed_at IS NULL AND ((t.status='OPEN' AND (t.checkin_notified_at IS NULL AND t.starts_at<=now()+interval '60 minutes' OR t.starts_at<=now()-interval '1 day')) OR (t.status IN ('OPEN','LIVE') AND g.status<>'ACTIVE')) ORDER BY t.starts_at LIMIT 50")
        .fetch_all(&app.db).await?;
    for id in due {
        let mut tx = app.db.begin().await?;
        let t: Tournament = sqlx::query_as("SELECT * FROM tournaments WHERE id=$1 FOR UPDATE")
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
        let g: Guild = sqlx::query_as("SELECT * FROM guilds WHERE id=$1")
            .bind(&t.guild_id)
            .fetch_one(&mut *tx)
            .await?;
        // It may have started or ended since the list was read.
        let open = t.status == "OPEN";
        if (open || t.status == "LIVE") && g.status != "ACTIVE"
            || open && t.starts_at <= Utc::now() - Duration::days(1)
        {
            cancel(&mut tx, &t, &g, None).await?;
        } else if open && t.starts_at <= Utc::now() + CHECK_IN {
            let first = sqlx::query("UPDATE tournaments SET checkin_notified_at=now() WHERE id=$1 AND checkin_notified_at IS NULL")
                .bind(&t.id).execute(&mut *tx).await?.rows_affected();
            if first == 1 {
                for captain in captains(&mut tx, &t.id).await? {
                    let title = "Check-in is open: check in before the start";
                    tell(&mut tx, &t, &g, &captain, None, title).await?;
                }
            }
        }
        tx.commit().await?;
    }
    Ok(())
}

// ---- Reports and staff removal (safety.rs) ----

/// The guild's owner answers for a tournament's text, as for the guild's own page.
pub async fn owner(db: &mut PgConnection, id: &str) -> Res<Option<String>> {
    let guild: Option<String> = sqlx::query_scalar("SELECT guild_id FROM tournaments WHERE id=$1")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?;
    match guild {
        Some(guild) => super::owner(db, &guild).await,
        None => Ok(None),
    }
}
pub async fn snapshot(db: &mut PgConnection, id: &str) -> Res<Value> {
    Ok(sqlx::query_scalar("SELECT jsonb_build_object('title',t.title,'rules',t.rules,'prize',t.prize,'guild',g.name,'teams',(SELECT coalesce(jsonb_agg(e.name ORDER BY e.created_at),'[]') FROM tournament_entries e WHERE e.tournament_id=t.id AND e.name<>''),'status',t.status,'removed',t.removed_at IS NOT NULL) FROM tournaments t JOIN guilds g ON g.id=t.guild_id WHERE t.id=$1")
        .bind(id).fetch_optional(db).await?.unwrap_or(Value::Null))
}
pub async fn target(
    db: &mut PgConnection,
    id: &str,
    reporter: &str,
) -> Res<Option<(String, String, Value)>> {
    if let Err(e) = find(db, id, false).await {
        return if e.status == axum::http::StatusCode::NOT_FOUND {
            Ok(None)
        } else {
            Err(e)
        };
    }
    let Some(leader) = owner(db, id).await? else {
        return Ok(None);
    };
    let Some(user) = profiles::channel_user_by_id(db, &leader).await? else {
        return Ok(None);
    };
    if profiles::blocked_between(db, reporter, &leader).await? {
        return Ok(None);
    }
    Ok(Some((leader, user.username, snapshot(db, id).await?)))
}
pub async fn remove(db: &mut PgConnection, id: &str) -> Res<Value> {
    let visible: bool =
        sqlx::query_scalar("SELECT removed_at IS NULL FROM tournaments WHERE id=$1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *db)
            .await?
            .ok_or_else(Fail::missing)?;
    if visible {
        sqlx::query("UPDATE tournaments SET removed_at=now() WHERE id=$1")
            .bind(id)
            .execute(db)
            .await?;
    }
    let previous = if visible { "VISIBLE" } else { "REMOVED" };
    Ok(json!({"type":"tournament","id":id,"previous":previous}))
}
pub async fn restore(db: &mut PgConnection, id: &str, previous: &str) -> Res<()> {
    if previous == "VISIBLE" {
        sqlx::query("UPDATE tournaments SET removed_at=NULL WHERE id=$1")
            .bind(id)
            .execute(db)
            .await?;
    }
    Ok(())
}

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/tournaments", get(upcoming))
        .route("/api/guilds/{slug}/tournaments", get(of_guild).post(create))
        .route("/api/tournaments/{id}", get(page).patch(edit))
        .route("/api/tournaments/{id}/actions", post(act))
        .route("/api/channels/{username}/tournaments", get(of_channel))
}
