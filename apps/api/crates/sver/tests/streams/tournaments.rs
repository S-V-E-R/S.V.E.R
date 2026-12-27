//! Guild tournaments (docs/TOURNAMENTS.md) against real Postgres: who can sign up, check-in, byes,
//! matching and disputed reports, corrections, withdrawals, casters, staff removal and upkeep.
use super::{
    Env,
    chat::{call, person},
};
use axum::http::StatusCode;
use serde_json::{Value, json};

struct Cup<'a> {
    e: &'a Env,
    id: String,
}
impl Cup<'_> {
    async fn act(&self, token: &str, body: Value) -> (StatusCode, Value) {
        let path = format!("/api/tournaments/{}/actions", self.id);
        call(self.e, "POST", &path, Some(token), body).await
    }
    async fn ok(&self, token: &str, body: Value) {
        let (s, v) = self.act(token, body.clone()).await;
        assert_eq!(s, StatusCode::OK, "{body}: {v}");
    }
    async fn refused(&self, token: &str, status: StatusCode, body: Value) {
        let (s, v) = self.act(token, body.clone()).await;
        assert_eq!(s, status, "{body}: {v}");
    }
    async fn page(&self, token: Option<&str>) -> Value {
        let path = format!("/api/tournaments/{}", self.id);
        let (s, v) = call(self.e, "GET", &path, token, Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }
    async fn game(&self, n: i64) -> Value {
        let page = self.page(None).await;
        page["matches"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["n"] == n)
            .unwrap()
            .clone()
    }
    async fn begins(&self, when: &str) {
        // `when` is a fixed interval from this test.
        self.e
            .sql(sqlx::AssertSqlSafe(format!(
                "UPDATE tournaments SET starts_at=now(){when} WHERE id='{}'",
                self.id
            )))
            .await;
    }
}
fn details(title: &str) -> Value {
    json!({"title":title,"category":"minecraft","rules":"Be on time.","prize":"","format":"SINGLE","team_size":1,"capacity":8,"best_of":3,"final_best_of":5,"adults_only":false,"starts_at":chrono::Utc::now()+chrono::Duration::days(2)})
}
async fn host<'a>(e: &'a Env, token: &str, body: Value) -> Cup<'a> {
    let (s, v) = call(
        e,
        "POST",
        "/api/guilds/cup_guild/tournaments",
        Some(token),
        body,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    Cup {
        e,
        id: v["id"].as_str().unwrap().into(),
    }
}
async fn told(e: &Env, user: &str, title: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM notifications WHERE user_id=$1 AND kind='tournament' AND payload->>'title' LIKE $2||'%'")
        .bind(user).bind(title).fetch_one(&e.app.db).await.unwrap()
}

pub async fn exercise(e: &Env) {
    let mut t = Vec::new();
    for i in 0..9 {
        t.push(person(e, &format!("cup-{i}"), &format!("CupPerson{i}"), true).await);
    }
    let (boss, officer) = (t[0].clone(), t[8].clone());
    e.sql("INSERT INTO guilds(id,slug,name,tag,leader_id) VALUES('cup-guild','cup_guild','Cup Guild','CUP','cup-0')").await;
    e.sql("INSERT INTO guild_members(guild_id,user_id,officer) VALUES('cup-guild','cup-0',false),('cup-guild','cup-8',true),('cup-guild','cup-7',false)").await;

    solo(e, &t, &boss, &officer).await;
    teams(e, &t, &boss).await;
    double(e, &t, &boss).await;
    swiss(e, &t, &boss).await;
    upkeep(e, &t, &boss).await;
}

async fn solo(e: &Env, t: &[String], boss: &str, officer: &str) {
    let new = "/api/guilds/cup_guild/tournaments";
    let (s, _) = call(e, "POST", new, Some(&t[7]), details("Not mine")).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "a plain member can't host");
    let (s, _) = call(e, "POST", new, None, details("Nobody")).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    for (field, value) in [
        ("capacity", json!(5)),
        ("team_size", json!(11)),
        ("best_of", json!(2)),
        ("title", json!("")),
        ("format", json!("LADDER")),
        ("format", json!("SWISS")),
        ("substitutes", json!(1)),
        ("category", json!("no-such-game")),
        ("starts_at", json!("2020-01-01T00:00:00Z")),
    ] {
        let mut bad = details("Bad cup");
        bad[field] = value;
        let (s, v) = call(e, "POST", new, Some(boss), bad).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{field}: {v}");
    }

    let cup = host(e, officer, details("Solo cup")).await;
    let enter = |n: usize| json!({"action":"enter","handle":format!("player{n}")});
    for (n, token) in t.iter().enumerate().take(6).skip(1) {
        cup.ok(token, enter(n)).await;
    }
    cup.refused(&t[1], StatusCode::CONFLICT, enter(1)).await;
    // Blocked by the guild, unverified, or under 18 where 18+ is asked for.
    e.sql("INSERT INTO guild_blocks(guild_id,user_id) VALUES('cup-guild','cup-6')")
        .await;
    cup.refused(&t[6], StatusCode::FORBIDDEN, enter(6)).await;
    e.sql("DELETE FROM guild_blocks WHERE user_id='cup-6'")
        .await;
    e.sql("UPDATE users SET email_verified=false WHERE id='cup-6'")
        .await;
    cup.refused(&t[6], StatusCode::FORBIDDEN, enter(6)).await;
    e.sql("UPDATE users SET email_verified=true WHERE id='cup-6'")
        .await;

    // In-game names are for people in the tournament; the public sees who's playing.
    let public = cup.page(None).await;
    assert_eq!(public["entries"].as_array().unwrap().len(), 5);
    assert_eq!(public["entries"][0]["players"][0]["handle"], Value::Null);
    let inside = cup.page(Some(&t[1])).await;
    assert_eq!(inside["entries"][0]["players"][0]["handle"], "player1");
    assert_eq!(inside["viewer"]["can_manage"], false);

    // Edits: a stale form, and terms people already signed up to.
    let path = format!("/api/tournaments/{}", cup.id);
    let mut change = details("Solo cup two");
    let (s, _) = call(e, "PATCH", &path, Some(boss), change.clone()).await;
    assert_eq!(s, StatusCode::CONFLICT, "no revision");
    change["revision"] = inside["tournament"]["revision"].clone();
    change["team_size"] = json!(2);
    let (s, _) = call(e, "PATCH", &path, Some(boss), change.clone()).await;
    assert_eq!(s, StatusCode::CONFLICT, "team size is fixed after a signup");
    change["team_size"] = json!(1);
    let (s, _) = call(e, "PATCH", &path, Some(&t[1]), change.clone()).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // A block with whoever moves it doesn't hide the change.
    e.sql("INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('cup-1','cup-8')")
        .await;
    let (s, v) = call(e, "PATCH", &path, Some(officer), change).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    e.sql("DELETE FROM user_blocks WHERE blocker_id='cup-1'")
        .await;
    assert_eq!(told(e, "cup-1", "Tournament start time changed").await, 1);

    // Check-in opens an hour before; only entries that check in play.
    let check_in = json!({"action":"check_in"});
    cup.refused(&t[1], StatusCode::CONFLICT, check_in.clone())
        .await;
    cup.begins("+interval '30 minutes'").await;
    sver::guilds::tick(&e.app).await.unwrap();
    sver::guilds::tick(&e.app).await.unwrap();
    assert_eq!(told(e, "cup-1", "Check-in is open").await, 1);
    for token in &t[1..=3] {
        cup.ok(token, check_in.clone()).await;
    }
    cup.refused(boss, StatusCode::CONFLICT, json!({"action":"start"}))
        .await;
    let entry = |page: &Value, user: usize| {
        page["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["players"][0]["user"]["username"] == format!("CupPerson{user}"))
            .map(|x| x["id"].as_str().unwrap().to_owned())
    };
    let page = cup.page(None).await;
    let ids: Vec<_> = (0..6)
        .map(|n| entry(&page, n).unwrap_or_default())
        .collect();
    for (n, id) in ids.iter().enumerate().skip(1) {
        cup.ok(boss, json!({"action":"seed","entry":id,"seed":n}))
            .await;
    }
    cup.refused(
        boss,
        StatusCode::BAD_REQUEST,
        json!({"action":"seed","entry":ids[1],"seed":2}),
    )
    .await;
    // A manager can check someone in; a player can't check in someone else.
    let other = json!({"action":"check_in","entry":ids[4]});
    cup.refused(&t[1], StatusCode::FORBIDDEN, other.clone())
        .await;
    cup.ok(officer, other).await;
    cup.begins("-interval '1 minute'").await;
    cup.refused(&t[1], StatusCode::FORBIDDEN, json!({"action":"start"}))
        .await;
    cup.ok(boss, json!({"action":"start"})).await;
    cup.refused(&t[6], StatusCode::CONFLICT, enter(6)).await;

    // Four played, seeded 1v4 and 2v3; the fifth never checked in and is gone.
    let page = cup.page(None).await;
    assert_eq!(page["tournament"]["status"], "LIVE");
    assert_eq!(page["entries"].as_array().unwrap().len(), 4);
    assert_eq!(page["matches"].as_array().unwrap().len(), 3);
    let first = cup.game(1).await;
    assert_eq!((&first["a"], &first["b"]), (&json!(ids[1]), &json!(ids[4])));
    assert_eq!(told(e, "cup-1", "Your match is ready").await, 1);

    // Both captains report the same score from their own side: it stands.
    let report = |n: i64, mine: i64, theirs: i64| json!({"action":"report","n":n,"mine":mine,"theirs":theirs});
    cup.refused(&t[2], StatusCode::FORBIDDEN, report(1, 2, 0))
        .await;
    cup.refused(&t[1], StatusCode::BAD_REQUEST, report(1, 3, 0))
        .await;
    cup.refused(&t[1], StatusCode::FORBIDDEN, report(3, 3, 0))
        .await;
    cup.ok(&t[1], report(1, 2, 1)).await;
    let seen = cup.page(None).await;
    assert_eq!(
        seen["matches"][0]["reports"],
        Value::Null,
        "reports aren't public"
    );
    cup.ok(&t[4], report(1, 1, 2)).await;
    let done = cup.game(1).await;
    assert_eq!(done["winner"], ids[1].as_str());
    assert_eq!(done["settled"], false);
    cup.refused(&t[4], StatusCode::CONFLICT, report(1, 2, 1))
        .await;

    // Two different scores: a dispute the guild settles, then corrects while nothing depends on it.
    cup.ok(&t[2], report(2, 2, 0)).await;
    cup.ok(&t[3], report(2, 2, 0)).await;
    assert_eq!(cup.game(2).await["state"], "disputed");
    for manager in ["cup-0", "cup-8"] {
        assert_eq!(told(e, manager, "A match needs you").await, 1);
    }
    assert_eq!(told(e, "cup-7", "A match needs you").await, 0);
    let result = |n: i64, a: i64, b: i64| json!({"action":"result","n":n,"a":a,"b":b});
    cup.refused(&t[2], StatusCode::FORBIDDEN, result(2, 2, 0))
        .await;
    cup.ok(boss, result(2, 2, 0)).await;
    assert_eq!(cup.game(3).await["b"], ids[2].as_str());
    cup.ok(boss, result(2, 1, 2)).await;
    let fixed = cup.game(2).await;
    assert_eq!(
        (&fixed["winner"], &fixed["settled"]),
        (&json!(ids[3]), &json!(true))
    );
    assert_eq!(cup.game(3).await["b"], ids[3].as_str());

    // A score reported in the final holds the matches before it.
    cup.ok(&t[1], report(3, 3, 1)).await;
    cup.refused(boss, StatusCode::CONFLICT, result(2, 1, 2))
        .await;
    let log = cup.page(Some(boss)).await["log"].clone();
    assert_eq!(
        (&log[0]["n"], &log[0]["detail"]),
        (&json!(2), &json!("1–2"))
    );
    assert_eq!(cup.page(Some(&t[1])).await["log"], json!([]));

    // The final is best of five and ends it; its own result can still be corrected.
    cup.refused(boss, StatusCode::BAD_REQUEST, result(3, 2, 0))
        .await;
    cup.ok(boss, result(3, 3, 2)).await;
    assert_eq!(cup.page(None).await["tournament"]["status"], "COMPLETED");
    cup.refused(boss, StatusCode::CONFLICT, result(1, 2, 0))
        .await;
    cup.ok(boss, json!({"action":"result","n":3,"winner":ids[3]}))
        .await;
    let last = cup.game(3).await;
    assert_eq!(
        (&last["winner"], &last["forfeit"]),
        (&json!(ids[3]), &json!(true))
    );
    cup.refused(boss, StatusCode::CONFLICT, json!({"action":"cancel"}))
        .await;
    let (_, list) = call(e, "GET", new, None, Value::Null).await;
    assert_eq!(list["items"][0]["champion"], "CupPerson3");

    // Staff removal hides it everywhere; a report names the guild's leader.
    let (s, v) = call(
        e,
        "POST",
        "/api/reports",
        Some(&t[5]),
        json!({"target_type":"tournament","target_id":cup.id,"reason":"spam","note":""}),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let mut db = e.app.db.acquire().await.unwrap();
    let removed = sver::guilds::tournaments::remove(&mut db, &cup.id)
        .await
        .unwrap();
    let (s, _) = call(e, "GET", &path, Some(boss), Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    sver::guilds::tournaments::restore(&mut db, &cup.id, removed["previous"].as_str().unwrap())
        .await
        .unwrap();
    cup.page(None).await;
}

/// Teams of two joined by the captain's link, three entries (so a bye), withdrawals and casters.
async fn teams(e: &Env, t: &[String], boss: &str) {
    let mut body = details("Team cup");
    body["team_size"] = json!(2);
    body["adults_only"] = json!(true);
    body["capacity"] = json!(4);
    let cup = host(e, boss, body).await;
    e.sql("UPDATE users SET date_of_birth=(now()-interval '16 years')::date WHERE id='cup-7'")
        .await;
    let enter = |name: &str| json!({"action":"enter","name":name,"handle":"cap"});
    cup.refused(&t[7], StatusCode::FORBIDDEN, enter("Minors"))
        .await;
    e.sql("UPDATE users SET date_of_birth='1990-01-01' WHERE id='cup-7'")
        .await;
    let mut codes = Vec::new();
    for (captain, name) in [(1, "Alpha"), (3, "Bravo"), (5, "Comet")] {
        cup.ok(&t[captain], enter(name)).await;
        let page = cup.page(Some(&t[captain])).await;
        codes.push(page["viewer"]["join_code"].as_str().unwrap().to_owned());
    }
    cup.refused(&t[7], StatusCode::BAD_REQUEST, enter("alpha"))
        .await;
    assert_eq!(
        cup.page(Some(&t[7])).await["viewer"]["join_code"],
        Value::Null
    );
    let join = |code: &str| json!({"action":"join","code":code,"handle":"mate"});
    cup.refused(&t[2], StatusCode::BAD_REQUEST, join("nope"))
        .await;
    cup.ok(&t[2], join(&codes[0])).await;
    cup.refused(&t[7], StatusCode::CONFLICT, join(&codes[0]))
        .await;
    // Removing a teammate retires the link they came in by.
    let kick = json!({"action":"remove_player","username":"CupPerson2"});
    cup.refused(&t[3], StatusCode::BAD_REQUEST, kick.clone())
        .await;
    cup.ok(&t[1], kick).await;
    cup.refused(&t[2], StatusCode::BAD_REQUEST, join(&codes[0]))
        .await;
    let fresh = cup.page(Some(&t[1])).await["viewer"]["join_code"]
        .as_str()
        .unwrap()
        .to_owned();
    cup.ok(&t[2], join(&fresh)).await;
    cup.ok(&t[4], join(&codes[1])).await;

    cup.begins("+interval '10 minutes'").await;
    let check_in = json!({"action":"check_in"});
    cup.refused(&t[5], StatusCode::CONFLICT, check_in.clone())
        .await;
    cup.ok(&t[6], join(&codes[2])).await;
    for captain in [1, 3, 5] {
        cup.ok(&t[captain], check_in.clone()).await;
    }
    // A teammate leaving undoes the team's check-in.
    cup.ok(&t[6], json!({"action":"leave"})).await;
    let page = cup.page(None).await;
    let team = |page: &Value, name: &str| {
        page["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(team(&page, "Comet")["checked_in"], false);
    cup.ok(&t[6], join(&codes[2])).await;
    cup.ok(&t[5], check_in).await;
    for (seed, name) in ["Alpha", "Bravo", "Comet"].iter().enumerate() {
        cup.ok(
            boss,
            json!({"action":"seed","entry":team(&page, name)["id"],"seed":seed+1}),
        )
        .await;
    }

    // Casters: invited, unseen until they accept, then they can pick the match on the cast.
    cup.ok(
        boss,
        json!({"action":"invite_caster","username":"CupPerson7","role":"analyst"}),
    )
    .await;
    assert_eq!(told(e, "cup-7", "You're invited to cast").await, 1);
    assert_eq!(cup.page(None).await["casters"], json!([]));
    assert_eq!(cup.page(Some(&t[7])).await["viewer"]["casting"], false);
    // Declining and being invited again is news again; changing the role isn't.
    let again = json!({"action":"invite_caster","username":"CupPerson7","role":"analyst"});
    cup.ok(boss, again.clone()).await;
    assert_eq!(told(e, "cup-7", "You're invited to cast").await, 1);
    cup.ok(&t[7], json!({"action":"decline_cast"})).await;
    cup.ok(boss, again).await;
    assert_eq!(told(e, "cup-7", "You're invited to cast").await, 2);
    cup.begins("-interval '1 minute'").await;
    cup.ok(boss, json!({"action":"start"})).await;
    let feature = json!({"action":"feature","n":2});
    cup.refused(&t[7], StatusCode::FORBIDDEN, feature.clone())
        .await;
    cup.ok(&t[7], json!({"action":"accept_cast"})).await;
    cup.ok(&t[7], feature).await;
    let page = cup.page(None).await;
    assert_eq!(page["casters"][0]["user"]["username"], "CupPerson7");
    assert_eq!(page["tournament"]["featured"], json!(2));

    assert_eq!(page["casters"][0]["role"], "analyst");
    // Casters take matches; a manager can put any caster on one. Match times are the managers'.
    let cast = |on: bool| json!({"action":"cast","n":2,"username":"CupPerson7","on":on});
    cup.refused(&t[1], StatusCode::FORBIDDEN, cast(true)).await;
    cup.ok(&t[7], cast(true)).await;
    assert_eq!(cup.page(None).await["casters"][0]["matches"], json!([2]));
    cup.ok(boss, cast(false)).await;
    let when = json!({"action":"schedule","n":2,"starts_at":chrono::Utc::now()+chrono::Duration::hours(3)});
    cup.refused(&t[7], StatusCode::FORBIDDEN, when.clone())
        .await;
    cup.ok(boss, when).await;
    assert!(cup.game(2).await["starts_at"].is_string());

    // The top seed had a bye and withdraws while waiting; whoever wins the other match wins it all.
    let bye = cup.game(1).await;
    assert_eq!((&bye["b"], &bye["state"]), (&Value::Null, &json!("done")));
    let alpha = team(&page, "Alpha")["id"].clone();
    assert_eq!(cup.game(3).await["a"], alpha);
    cup.refused(&t[2], StatusCode::CONFLICT, json!({"action":"leave"}))
        .await;
    cup.refused(
        boss,
        StatusCode::CONFLICT,
        json!({"action":"result","n":1,"winner":alpha}),
    )
    .await;
    cup.ok(&t[1], json!({"action":"leave"})).await;
    cup.refused(&t[1], StatusCode::CONFLICT, json!({"action":"leave"}))
        .await;
    assert_eq!(cup.game(3).await["state"], "waiting");
    let bravo = team(&page, "Bravo")["id"].clone();
    cup.ok(boss, json!({"action":"remove_entry","entry":bravo}))
        .await;
    assert_eq!(told(e, "cup-3", "You were removed").await, 1);
    let page = cup.page(None).await;
    assert_eq!(page["tournament"]["status"], "COMPLETED");
    assert_eq!(cup.game(3).await["winner"], team(&page, "Comet")["id"]);
}

/// Signs up and checks in `n` solo players in seed order, then starts.
async fn field<'a>(e: &'a Env, t: &[String], boss: &str, body: Value, n: usize) -> Cup<'a> {
    let cup = host(e, boss, body).await;
    cup.begins("-interval '1 minute'").await;
    for (i, token) in t.iter().enumerate().take(n + 1).skip(1) {
        cup.ok(token, json!({"action":"enter","handle":"p"})).await;
        cup.ok(token, json!({"action":"check_in"})).await;
        let page = cup.page(None).await;
        let entry = &page["entries"].as_array().unwrap().last().unwrap()["id"];
        cup.ok(boss, json!({"action":"seed","entry":entry,"seed":i}))
            .await;
    }
    cup.ok(boss, json!({"action":"start"})).await;
    cup
}
/// The lower bracket, a grand final the lower side forces to a reset, substitutes, and the places
/// and records that follow.
async fn double(e: &Env, t: &[String], boss: &str) {
    let mut body = details("Double cup");
    body["format"] = json!("DOUBLE");
    body["final_reset"] = json!(true);
    let cup = field(e, t, boss, body, 4).await;
    // Better seeds win everything up to the grand final.
    for _ in 0..5 {
        let page = cup.page(None).await;
        let next = page["matches"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["state"] == "ready" && m["stage"] != "FINAL")
            .cloned();
        let Some(m) = next else { break };
        let seed = |id: &Value| {
            page["entries"]
                .as_array()
                .unwrap()
                .iter()
                .find(|x| x["id"] == *id)
                .unwrap()["seed"]
                .as_i64()
                .unwrap()
        };
        let (a, b) = if seed(&m["a"]) < seed(&m["b"]) {
            (2, 0)
        } else {
            (0, 2)
        };
        cup.ok(boss, json!({"action":"result","n":m["n"],"a":a,"b":b}))
            .await;
    }
    let of = |page: &Value, stage: &str| {
        page["matches"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["stage"] == stage)
            .unwrap()
            .clone()
    };
    let last = of(&cup.page(None).await, "FINAL");
    assert_eq!(last["state"], "ready");
    cup.ok(boss, json!({"action":"result","n":last["n"],"a":1,"b":3}))
        .await;
    let page = cup.page(None).await;
    assert_eq!(page["tournament"]["status"], "LIVE");
    let reset = of(&page, "RESET");
    assert_eq!(reset["state"], "ready");
    cup.ok(boss, json!({"action":"result","n":reset["n"],"a":0,"b":3}))
        .await;
    let page = cup.page(None).await;
    assert_eq!(page["tournament"]["status"], "COMPLETED");
    let places: Vec<_> = page["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x["seed"].as_i64().unwrap(), x["place"].as_i64().unwrap()))
        .collect();
    for want in [(2, 1), (1, 2), (3, 3), (4, 4)] {
        assert!(places.contains(&want), "{want:?} in {places:?}");
    }
    let (s, v) = call(
        e,
        "GET",
        "/api/channels/CupPerson2/tournaments",
        None,
        Value::Null,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let run = &v["played"][0];
    assert_eq!(
        (&run["title"], &run["place"], &run["wins"], &run["losses"]),
        (&json!("Double cup"), &json!(1), &json!(4), &json!(1))
    );
    let (_, v) = call(
        e,
        "GET",
        "/api/channels/CupPerson7/tournaments",
        None,
        Value::Null,
    )
    .await;
    assert_eq!(v["cast"][0]["role"], "analyst");
}
/// Swiss to two wins or losses, then a playoff for those through. A correction redraws the round
/// after it until that round has a result.
async fn swiss(e: &Env, t: &[String], boss: &str) {
    let mut body = details("Swiss cup");
    body["format"] = json!("SWISS");
    body["swiss_wins"] = json!(2);
    body["playoff"] = json!("SINGLE");
    let cup = field(e, t, boss, body, 8).await;
    let table = |page: &Value| {
        page["matches"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["stage"] == "TABLE")
            .cloned()
            .collect::<Vec<_>>()
    };
    let win = |n: &Value| json!({"action":"result","n":n,"a":2,"b":0});
    for m in table(&cup.page(None).await) {
        cup.ok(boss, win(&m["n"])).await;
    }
    let page = cup.page(None).await;
    assert_eq!(table(&page).len(), 8, "round two is drawn");
    // Round one, match one goes the other way: round two is drawn again.
    cup.ok(boss, json!({"action":"result","n":1,"a":0,"b":2}))
        .await;
    let page = cup.page(None).await;
    let two: Vec<_> = table(&page)
        .into_iter()
        .filter(|m| m["round"] == 2)
        .collect();
    assert_eq!(two.len(), 4);
    let loser = page["matches"][0]["a"].clone();
    assert!(two.iter().any(|m| m["a"] == loser || m["b"] == loser));
    cup.ok(boss, win(&two[0]["n"])).await;
    cup.refused(boss, StatusCode::CONFLICT, win(&json!(1)))
        .await;
    for m in &two[1..] {
        cup.ok(boss, win(&m["n"])).await;
    }
    let page = cup.page(None).await;
    for m in table(&page).iter().filter(|m| m["round"] == 3) {
        cup.ok(boss, win(&m["n"])).await;
    }
    let page = cup.page(None).await;
    let count = |state: &str| {
        page["standings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["state"] == state)
            .count()
    };
    assert_eq!((count("through"), count("out")), (4, 4));
    let upper = |m: &&Value| m["stage"] == "UPPER" || m["stage"] == "FINAL";
    let playoff = page["matches"].as_array().unwrap().iter().filter(upper);
    assert_eq!(playoff.count(), 3);
    // Withdrawing in the playoff hands over the match.
    let first = page["matches"].as_array().unwrap().iter().find(upper);
    let gone = first.unwrap()["a"].clone();
    cup.ok(boss, json!({"action":"remove_entry","entry":gone}))
        .await;
    assert_eq!(cup.page(None).await["tournament"]["status"], "LIVE");
    cup.ok(boss, json!({"action":"cancel"})).await;
}

/// The limit, cancelling, and what upkeep cancels on its own.
async fn upkeep(e: &Env, t: &[String], boss: &str) {
    let mut cups = Vec::new();
    for n in 0..3 {
        cups.push(host(e, boss, details(&format!("Cup {n}"))).await);
    }
    let new = "/api/guilds/cup_guild/tournaments";
    let (s, _) = call(e, "POST", new, Some(boss), details("One too many")).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (_, all) = call(e, "GET", "/api/tournaments", None, Value::Null).await;
    assert_eq!(all["items"].as_array().unwrap().len(), 3);
    // One left running for weeks stays on its guild's page only.
    let old = "UPDATE tournaments SET status='LIVE',started_at=now()-interval '15 days' WHERE id=";
    let sql = format!("{old}'{}'", cups[2].id);
    e.sql(sqlx::AssertSqlSafe(sql)).await;
    let (_, all) = call(e, "GET", "/api/tournaments", None, Value::Null).await;
    assert_eq!(all["items"].as_array().unwrap().len(), 2);
    let sql = format!(
        "UPDATE tournaments SET status='OPEN',started_at=NULL WHERE id='{}'",
        cups[2].id
    );
    e.sql(sqlx::AssertSqlSafe(sql)).await;
    let enter = json!({"action":"enter","handle":"p"});
    for cup in &cups {
        cup.ok(&t[1], enter.clone()).await;
    }
    cups[0].ok(boss, json!({"action":"cancel"})).await;
    // This one and the Swiss cup.
    assert_eq!(told(e, "cup-1", "Tournament cancelled").await, 2);
    // Too few checked in: starting fails and loses nobody.
    cups[1].begins("-interval '1 hour'").await;
    cups[1]
        .refused(boss, StatusCode::CONFLICT, json!({"action":"start"}))
        .await;
    assert_eq!(
        cups[1].page(None).await["entries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Never started: cancelled a day later. A closed guild's tournaments go with it.
    cups[1].begins("-interval '25 hours'").await;
    sver::guilds::tick(&e.app).await.unwrap();
    assert_eq!(
        cups[1].page(None).await["tournament"]["status"],
        "CANCELLED"
    );
    assert_eq!(cups[2].page(None).await["tournament"]["status"], "OPEN");
    e.sql("UPDATE guilds SET status='ARCHIVED' WHERE id='cup-guild'")
        .await;
    sver::guilds::tick(&e.app).await.unwrap();
    assert_eq!(
        cups[2].page(None).await["tournament"]["status"],
        "CANCELLED"
    );
    // A deleted account leaves its teams' history standing.
    e.sql("DELETE FROM users WHERE id='cup-3'").await;
}
