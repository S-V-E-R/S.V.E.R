//! Staff alerts about reports (docs/NOTIFICATIONS.md "Staff alerts"): live streams and private
//! messages at once, everything else in one daily summary.
use super::Env;
use super::chat::{call, person};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sver::security as sec;

/// Queued staff pushes as (staff member, payload), in a stable order.
async fn pushes(e: &Env) -> Vec<(String, Value)> {
    sqlx::query_as("SELECT s.user_id,j.payload FROM staff_push_jobs j JOIN staff_push_subscriptions s ON s.id=j.subscription_id ORDER BY s.user_id,j.payload->>'title'")
        .fetch_all(&e.app.db).await.unwrap()
}
/// Queued emails to staff as (staff member, subject, text).
async fn mails(e: &Env) -> Vec<(String, String, String)> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT user_id,payload FROM mail_jobs WHERE user_id LIKE 'sa-%' ORDER BY user_id,created_at")
            .fetch_all(&e.app.db)
            .await
            .unwrap();
    rows.into_iter()
        .map(|(user, sealed)| {
            let mail: Value =
                serde_json::from_str(&sec::unseal(&e.app, "mail", &sealed).unwrap()).unwrap();
            assert_eq!(mail["to"], json!([format!("{user}@example.test")]));
            (
                user,
                mail["subject"].as_str().unwrap().into(),
                mail["text"].as_str().unwrap().into(),
            )
        })
        .collect()
}
async fn clear(e: &Env) {
    e.sql("DELETE FROM staff_push_jobs").await;
    e.sql("DELETE FROM mail_jobs").await;
    e.sql("DELETE FROM rate_limits").await;
}
async fn report(e: &Env, token: &str, kind: &str, target: &str) -> StatusCode {
    call(
        e,
        "POST",
        "/api/reports",
        Some(token),
        json!({"target_type":kind,"target_id":target,"reason":"harassment","note":"synthetic secret note"}),
    )
    .await
    .0
}
async fn open_reports(e: &Env) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM reports WHERE status='OPEN'")
        .fetch_one(&e.app.db)
        .await
        .unwrap()
}
fn who<T>(sent: &[(String, T)]) -> Vec<&str> {
    sent.iter().map(|(user, _)| user.as_str()).collect()
}
async fn live(e: &Env, id: &str, owner: &str) {
    sqlx::query("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline) VALUES($1,$2,$1,1,'LIVE','s','v','c',now(),now(),now())")
        .bind(id).bind(owner).execute(&e.app.db).await.unwrap();
}
/// What anyone reading a lock screen or an inbox may not learn.
fn anonymous(text: &str) {
    for secret in ["SaAuthor", "SaFirst", "SaSecond", "synthetic secret"] {
        assert!(!text.contains(secret), "{text}");
    }
}

pub async fn exercise(e: &Env) {
    let author = person(e, "sa-author", "SaAuthor", true).await;
    let first = person(e, "sa-first", "SaFirst", true).await;
    let second = person(e, "sa-second", "SaSecond", true).await;
    // One admin with push, one without, one whose role ends, and one who signs out.
    person(e, "sa-push", "SaPush", true).await;
    person(e, "sa-mail", "SaMail", true).await;
    person(e, "sa-left", "SaLeft", true).await;
    let leaving = person(e, "sa-out", "SaOut", true).await;
    e.sql("INSERT INTO staff_roles(user_id,role) VALUES('sa-push','admin'),('sa-mail','admin'),('sa-left','admin'),('sa-out','admin')").await;
    for user in ["sa-push", "sa-left", "sa-out"] {
        sqlx::query("INSERT INTO staff_push_subscriptions(id,user_id,subscription,session_id) VALUES($1||'-sub',$1,'sealed',$1||'-session')")
            .bind(user).execute(&e.app.db).await.unwrap();
    }

    // A reported live stream reaches every admin at once: push where it's on, email for each.
    live(e, "sa-live", "sa-author").await;
    assert_eq!(
        report(e, &first, "live_stream", "sa-live").await,
        StatusCode::OK
    );
    let sent = pushes(e).await;
    assert_eq!(who(&sent), ["sa-left", "sa-out", "sa-push"]);
    let payload = &sent[0].1;
    assert_eq!(payload["title"], "New report: live stream");
    assert_eq!(payload["url"], "/admin/reports?type=live_stream");
    anonymous(&payload.to_string());
    let mail = mails(e).await;
    let to: Vec<&str> = mail.iter().map(|m| m.0.as_str()).collect();
    assert_eq!(to, ["sa-left", "sa-mail", "sa-out", "sa-push"]);
    assert_eq!(mail[1].1, "New report: live stream");
    assert!(
        mail[1].2.contains(&format!(
            "{}/admin/reports?type=live_stream",
            e.app.config.origin
        )),
        "{}",
        mail[1].2
    );
    anonymous(&mail[1].2);

    // Someone whose role ended, or who signed out, gets no push already waiting and no later alert.
    e.sql("DELETE FROM staff_roles WHERE user_id='sa-left'")
        .await;
    assert_eq!(
        call(e, "POST", "/api/auth/logout", Some(&leaving), Value::Null)
            .await
            .0,
        StatusCode::OK
    );
    sver::staff_push::tick(&e.app).await.unwrap();
    assert_eq!(who(&pushes(e).await), ["sa-push"]);
    e.sql("DELETE FROM staff_roles WHERE user_id='sa-out'")
        .await;

    // More reports on a stream that already has an open one don't alert again, even from the same
    // person; once it's handled, the next report does.
    clear(e).await;
    assert_eq!(
        report(e, &second, "live_stream", "sa-live").await,
        StatusCode::OK
    );
    assert_eq!(
        report(e, &first, "live_stream", "sa-live").await,
        StatusCode::OK
    );
    assert_eq!((pushes(e).await.len(), mails(e).await.len()), (0, 0));
    assert_eq!(open_reports(e).await, 2);
    e.sql("UPDATE reports SET status='DISMISSED',closed_at=now()")
        .await;
    // Two people reporting it at the same moment make one alert.
    let (a, b) = tokio::join!(
        report(e, &first, "live_stream", "sa-live"),
        report(e, &second, "live_stream", "sa-live")
    );
    assert_eq!((a, b), (StatusCode::OK, StatusCode::OK));
    assert_eq!((pushes(e).await.len(), mails(e).await.len()), (1, 2));

    // A private message alerts the same way, without a word of it.
    clear(e).await;
    e.sql("INSERT INTO follows(follower_id,following_id) VALUES('sa-author','sa-first'),('sa-first','sa-author')").await;
    let (_, dm) = call(
        e,
        "POST",
        "/api/dms/SaFirst",
        Some(&author),
        json!({"body":"synthetic secret words"}),
    )
    .await;
    let dm = dm["message"]["id"].as_str().unwrap().to_string();
    assert_eq!(report(e, &first, "dm_message", &dm).await, StatusCode::OK);
    let sent = pushes(e).await;
    assert_eq!(who(&sent), ["sa-push"]);
    assert_eq!(sent[0].1["title"], "New report: private message");
    assert_eq!(sent[0].1["url"], "/admin/reports?type=dm_message");
    anonymous(&sent[0].1.to_string());
    let mail = mails(e).await;
    assert_eq!(mail.len(), 2);
    anonymous(&mail[0].2);

    // Staff who are the one reported can't act on it, so only the others hear.
    clear(e).await;
    live(e, "sa-staff-live", "sa-push").await;
    assert_eq!(
        report(e, &first, "live_stream", "sa-staff-live").await,
        StatusCode::OK
    );
    assert_eq!(pushes(e).await.len(), 0);
    let mail = mails(e).await;
    assert_eq!((mail.len(), mail[0].0.as_str()), (1, "sa-mail"));

    // Every other kind waits for the summary.
    clear(e).await;
    let (_, chat) = call(
        e,
        "POST",
        "/api/channels/SaAuthor/chat",
        Some(&author),
        json!({"id":super::chat::id(),"body":"synthetic secret chat"}),
    )
    .await;
    let chat = chat["message"]["id"].as_str().unwrap().to_string();
    assert_eq!(
        report(e, &first, "chat_message", &chat).await,
        StatusCode::OK
    );
    assert_eq!((pushes(e).await.len(), mails(e).await.len()), (0, 0));

    // A report S.V.E.R files itself has its own staff push (media/frames.rs), so it never alerts
    // here. The first person to report the same stream after it still does.
    live(e, "sa-matched", "sa-second").await;
    let mut db = e.app.db.acquire().await.unwrap();
    assert!(
        sver::safety::system_report(&mut db, "live_stream", "sa-matched", "match", json!({}))
            .await
            .unwrap_or_else(|_| panic!("system report"))
            .is_some()
    );
    drop(db);
    assert_eq!(
        report(e, &first, "live_stream", "sa-matched").await,
        StatusCode::OK
    );
    assert_eq!((pushes(e).await.len(), mails(e).await.len()), (1, 2));
    clear(e).await;

    // Someone reports a stream while staff are closing the earlier report on it: that one closes,
    // the new one stays open, and staff hear about it.
    person(e, "sa-host", "SaHost", true).await;
    live(e, "sa-closing", "sa-host").await;
    assert_eq!(
        report(e, &first, "live_stream", "sa-closing").await,
        StatusCode::OK
    );
    clear(e).await;
    let admin = super::bans::staff(e, "sa-closer", "SaCloser").await;
    let blocked_by = |pid: i32| async move {
        for _ in 0..200 {
            let waiting: Option<i32> = sqlx::query_scalar(
                "SELECT pid FROM pg_stat_activity WHERE $1=ANY(pg_blocking_pids(pid)) LIMIT 1",
            )
            .bind(pid)
            .fetch_optional(&e.app.db)
            .await
            .unwrap();
            if waiting.is_some() {
                return waiting;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        None
    };
    // Holds the close open: it waits for this row, having read nothing yet.
    let mut held = e.app.db.begin().await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid() FROM (SELECT 1 FROM reports WHERE target_id='sa-closing' FOR UPDATE) r")
        .fetch_one(&mut *held).await.unwrap();
    let close = call(
        e,
        "POST",
        "/api/admin/reports/live_stream/sa-closing/actions",
        Some(&admin),
        json!({"action":"dismiss","note":"synthetic"}),
    );
    let (closed, filed) = tokio::join!(close, async {
        let closer = blocked_by(pid).await.expect("the close is waiting");
        let filing = report(e, &second, "live_stream", "sa-closing");
        tokio::pin!(filing);
        // The report waits for the close, so it can't take the closing report for an open one.
        tokio::select! {
            _ = &mut filing => panic!("the report didn't wait for the close"),
            waiting = blocked_by(closer) => assert!(waiting.is_some()),
        }
        held.commit().await.unwrap();
        filing.await
    });
    assert_eq!((closed.0, filed), (StatusCode::OK, StatusCode::OK));
    assert_eq!((pushes(e).await.len(), mails(e).await.len()), (1, 3));
    e.sql("DELETE FROM staff_roles WHERE user_id='sa-closer'")
        .await;
    clear(e).await;

    // An alert that can't be queued never costs the member their report, and leaves nothing half
    // queued.
    live(e, "sa-broken", "sa-first").await;
    e.sql("ALTER TABLE mail_jobs ADD CONSTRAINT synthetic_failure CHECK(false) NOT VALID")
        .await;
    let before = open_reports(e).await;
    assert_eq!(
        report(e, &second, "live_stream", "sa-broken").await,
        StatusCode::OK
    );
    e.sql("ALTER TABLE mail_jobs DROP CONSTRAINT synthetic_failure")
        .await;
    assert_eq!(open_reports(e).await, before + 1);
    assert_eq!((pushes(e).await.len(), mails(e).await.len()), (0, 0));

    summary(e).await;
}

async fn summary(e: &Env) {
    let daily = |at: &'static str| async move {
        sver::staff_push::daily(&e.app, at.parse::<DateTime<Utc>>().unwrap())
            .await
            .unwrap_or_else(|_| panic!("daily summary"));
    };
    clear(e).await;
    let reports = open_reports(e).await;
    assert!(reports > 1);
    e.sql("INSERT INTO strikes(id,user_id,reason,severity,content_snapshot,penalty,penalty_starts_at,level,issued_by,expires_at) VALUES('sa-strike','sa-author','spam','STANDARD','{}','WARNING',now(),1,'sa-push',now()+interval '90 days')").await;
    e.sql("INSERT INTO account_bans(id,user_id,reason,issued_by) VALUES('sa-ban','sa-second','synthetic','sa-push')").await;
    e.sql("INSERT INTO appeals(id,strike_id,user_id,body) VALUES('sa-appeal','sa-strike','sa-author','synthetic secret appeal')").await;
    e.sql("INSERT INTO appeals(id,ban_id,user_id,body) VALUES('sa-ban-appeal','sa-ban','sa-second','synthetic secret appeal')").await;
    e.sql("INSERT INTO integrity_cases(id,broadcast_id,owner_id,evidence) VALUES('sa-case','sa-live','sa-author','{}')").await;

    // 8:59 in New York is too early; 9:00 sends one push and one email a head, with counts and links.
    daily("2026-12-23T13:59:00Z").await;
    assert_eq!((pushes(e).await.len(), mails(e).await.len()), (0, 0));
    daily("2026-12-23T14:00:00Z").await;
    let sent = pushes(e).await;
    assert_eq!(who(&sent), ["sa-push"]);
    assert_eq!(sent[0].1["title"], "Waiting for staff review");
    assert_eq!(sent[0].1["url"], "/admin");
    assert_eq!(
        sent[0].1["body"],
        format!("Reports: {reports}, Strike appeals: 1, Ban appeals: 1, Viewer integrity cases: 1"),
        "urgent reports still open count too"
    );
    let mail = mails(e).await;
    let to: Vec<&str> = mail.iter().map(|m| m.0.as_str()).collect();
    assert_eq!(to, ["sa-mail", "sa-push"]);
    let origin = &e.app.config.origin;
    for line in [
        format!("Reports: {reports}\n{origin}/admin/reports\n"),
        format!("Strike appeals: 1\n{origin}/admin/appeals\n"),
        format!("Ban appeals: 1\n{origin}/admin/bans\n"),
        format!("Viewer integrity cases: 1\n{origin}/admin/integrity\n"),
    ] {
        assert!(mail[0].2.contains(&line), "{line} in {}", mail[0].2);
    }
    anonymous(&mail[0].2);

    // Later passes the same day, a restart included, send nothing more.
    clear(e).await;
    daily("2026-12-23T14:00:30Z").await;
    daily("2026-12-24T04:59:00Z").await;
    assert_eq!((pushes(e).await.len(), mails(e).await.len()), (0, 0));

    // A day that couldn't be queued is tried again rather than marked as sent.
    e.sql("ALTER TABLE mail_jobs ADD CONSTRAINT synthetic_failure CHECK(false) NOT VALID")
        .await;
    assert!(
        sver::staff_push::daily(&e.app, "2026-12-24T14:00:00Z".parse().unwrap())
            .await
            .is_err()
    );
    e.sql("ALTER TABLE mail_jobs DROP CONSTRAINT synthetic_failure")
        .await;
    assert_eq!((pushes(e).await.len(), mails(e).await.len()), (0, 0));
    // Only what is waiting is listed.
    e.sql("UPDATE appeals SET status='UPHELD'").await;
    e.sql("UPDATE integrity_cases SET status='DISMISSED',decided_at=now()")
        .await;
    daily("2026-12-24T14:00:30Z").await;
    assert_eq!(pushes(e).await[0].1["body"], format!("Reports: {reports}"));

    // Nothing waiting sends nothing, and something new that day waits for the next morning, which
    // is 9:00 in New York in summer too.
    clear(e).await;
    e.sql("UPDATE reports SET status='DISMISSED',closed_at=now()")
        .await;
    daily("2027-07-01T13:00:00Z").await;
    e.sql("UPDATE integrity_cases SET status='OPEN',decided_at=NULL")
        .await;
    daily("2027-07-01T18:00:00Z").await;
    daily("2027-07-02T12:59:00Z").await;
    assert_eq!((pushes(e).await.len(), mails(e).await.len()), (0, 0));
    daily("2027-07-02T13:00:00Z").await;
    assert_eq!((pushes(e).await.len(), mails(e).await.len()), (1, 2));

    signups(e).await;
}

/// Sign-up alerts: only the admin who turned them on, by push only, grouped every 15 minutes.
async fn signups(e: &Env) {
    let admin = person(e, "su-on", "SuOn", true).await;
    person(e, "su-off", "SuOff", true).await;
    let member = person(e, "su-member", "SuMember", true).await;
    e.sql("INSERT INTO staff_roles(user_id,role) VALUES('su-on','admin'),('su-off','admin')")
        .await;
    e.sql("INSERT INTO staff_push_subscriptions(id,user_id,subscription,session_id) SELECT id||'-sub',id,'sealed',id||'-session' FROM users WHERE id IN ('su-on','su-off')").await;
    e.sql("UPDATE users SET mfa_enabled=true,mfa_secret='synthetic' WHERE id='su-on'")
        .await;
    e.sql("UPDATE sessions SET mfa_verified=true,authenticated_at=now() WHERE id='su-on-session'")
        .await;
    // Everyone so far joined long ago.
    e.sql("UPDATE users SET created_at=now()-interval '1 day'")
        .await;
    clear(e).await;
    let path = "/api/admin/push/signups";
    let set = |token: String, on: bool| async move {
        call(e, "POST", path, Some(&token), json!({"on":on}))
            .await
            .0
    };
    let shown = || async {
        call(e, "GET", "/api/admin/push", Some(&admin), Value::Null)
            .await
            .1["signup_alerts"]
            .clone()
    };
    assert_eq!(set(member, true).await, StatusCode::NOT_FOUND);
    assert_eq!(shown().await, false);
    assert_eq!(set(admin.clone(), true).await, StatusCode::OK);
    assert_eq!(shown().await, true);

    let run = || async { sver::staff_push::signups(&e.app).await.unwrap() };
    let last =
        "UPDATE staff_roles SET signup_alerts_at=now()-interval '20 minutes' WHERE user_id='su-on'";
    // Nobody new sends nothing.
    e.sql(last).await;
    run().await;
    assert_eq!(pushes(e).await.len(), 0);
    // One new account, once, and only to the admin who asked.
    person(e, "su-new-1", "SuNewOne", false).await;
    e.sql("UPDATE users SET created_at=now()-interval '5 minutes' WHERE id='su-new-1'")
        .await;
    run().await;
    run().await;
    let sent = pushes(e).await;
    assert_eq!(who(&sent), ["su-on"]);
    assert_eq!(sent[0].1["title"], "New sign-up");
    assert_eq!(sent[0].1["body"], "@SuNewOne made an account.");
    assert_eq!(sent[0].1["url"], "/admin/users/SuNewOne");
    assert_eq!(mails(e).await.len(), 0);

    // More within 15 minutes wait, then come as one alert.
    clear(e).await;
    e.sql("INSERT INTO users(id,email,username,date_of_birth,created_at) SELECT 'su-rush-'||n,'su-rush-'||n||'@example.test','SuRush'||n,'1990-01-01',now()-make_interval(secs=>60+n) FROM generate_series(1,5) n").await;
    e.sql(
        "UPDATE staff_roles SET signup_alerts_at=now()-interval '4 minutes' WHERE user_id='su-on'",
    )
    .await;
    run().await;
    assert_eq!(pushes(e).await.len(), 0);
    e.sql("UPDATE users SET created_at=now()-interval '1 day' WHERE id='su-new-1'")
        .await;
    e.sql(last).await;
    run().await;
    let sent = pushes(e).await;
    assert_eq!(who(&sent), ["su-on"]);
    assert_eq!(sent[0].1["title"], "5 new sign-ups");
    assert_eq!(sent[0].1["body"], "@SuRush1, @SuRush2, @SuRush3 and 2 more");

    // Off means off.
    clear(e).await;
    e.sql(last).await;
    assert_eq!(set(admin.clone(), false).await, StatusCode::OK);
    run().await;
    assert_eq!(pushes(e).await.len(), 0);
}
