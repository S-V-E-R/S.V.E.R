//! Live events (docs/DEVELOPER_PLATFORM.md §2): public topics with a client ID, private ones only
//! with the owner's `events:private` token, fan-out from the outbox, replay after an ID, ping.
use super::chat::{call, next_json, person};
use super::*;
use futures_util::SinkExt;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

pub async fn exercise(e: &Env) {
    let created = e
        .call(
            "POST",
            "/api/me/apps",
            json!({"name":"Alerts Overlay","redirect_uris":["https://example.test/cb"]}),
        )
        .await;
    let client = created["created"]["client_id"]
        .as_str()
        .unwrap()
        .to_string();
    // An owner's token with events:private (as the OAuth flow would issue).
    e.sql("INSERT INTO oauth_grants(id,app_id,user_id,scopes) SELECT 'ev-grant',id,'stream-owner',ARRAY['events:private','chat:write','user:read','whispers:read','channel:edit'] FROM dev_apps WHERE name='Alerts Overlay'").await;
    sqlx::query("INSERT INTO oauth_tokens(token_hash,grant_id,kind,expires_at) VALUES($1,'ev-grant','access',now()+interval '1 hour')")
        .bind(sver::security::digest("ev-owner-token")).execute(&e.app.db).await.unwrap();
    sver::events::drain(&e.app).await.unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = sver::router(e.app.clone());
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    let connect = |query: String| async move {
        tokio_tungstenite::connect_async(
            format!("ws://{address}/api/events?{query}")
                .into_client_request()
                .unwrap(),
        )
        .await
    };
    match connect("client_id=sv_nobody".into()).await {
        Err(tungstenite::Error::Http(response)) => {
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED)
        }
        other => panic!("an unknown app is refused, got {:?}", other.map(|_| ())),
    }
    let send = |text: Value| tungstenite::Message::Text(text.to_string().into());
    let (mut public, _) = connect(format!("client_id={client}")).await.unwrap();
    public.send(send(json!({"type":"method","id":1,"method":"subscribe","params":{"topics":["channel:Streamer:follows","channel:streamer:subs","channel:streamer:nonsense"]}}))).await.unwrap();
    let reply = next_json(&mut public).await;
    assert_eq!(
        (&reply["id"], &reply["result"]["subscribed"]),
        (&json!(1), &json!(["channel:streamer:follows"])),
        "{reply}"
    );
    assert_eq!(
        reply["result"]["refused"].as_array().unwrap().len(),
        2,
        "private needs the owner's token"
    );
    let (mut owner, _) = connect(format!("client_id={client}&access_token=ev-owner-token"))
        .await
        .unwrap();
    owner.send(send(json!({"type":"method","id":"a","method":"subscribe","params":{"topics":["channel:streamer:follows:detail"]}}))).await.unwrap();
    assert_eq!(
        next_json(&mut owner).await["result"]["subscribed"],
        json!(["channel:streamer:follows:detail"])
    );

    // A call names at most 200 topics, whether or not they exist.
    let many: Vec<String> = (0..201).map(|n| format!("chat:nobody{n}")).collect();
    public
        .send(send(
            json!({"type":"method","id":9,"method":"subscribe","params":{"topics":many}}),
        ))
        .await
        .unwrap();
    assert_eq!(
        next_json(&mut public).await["error"],
        "Up to 200 topics per call."
    );

    // A follow: the count is public, the follower's name only on the private topic.
    let fan = person(e, "ev-fan", "EvFan", true).await;
    e.watched_all().await;
    call(e, "PUT", "/api/follows/Streamer", Some(&fan), Value::Null).await;
    sver::events::drain(&e.app).await.unwrap();
    let count = next_json(&mut public).await;
    assert_eq!(count["topic"], "channel:streamer:follows");
    assert!(count["data"]["followers"].as_i64().unwrap() >= 1);
    assert!(
        !count.to_string().contains("EvFan"),
        "public events don't name followers"
    );
    let detail = next_json(&mut owner).await;
    assert_eq!(detail["data"]["user"], "EvFan");

    // Replay after an ID, and ping.
    let since = count["id"].as_i64().unwrap() - 1;
    let (mut late, _) = connect(format!("client_id={client}")).await.unwrap();
    late.send(send(json!({"type":"method","id":2,"method":"subscribe","params":{"topics":["channel:streamer:follows"],"since":since}}))).await.unwrap();
    next_json(&mut late).await;
    assert_eq!(
        next_json(&mut late).await["id"],
        count["id"],
        "missed events are replayed"
    );
    late.send(send(json!({"type":"method","id":3,"method":"ping"})))
        .await
        .unwrap();
    assert_eq!(next_json(&mut late).await["result"], "pong");

    // Chat over the socket: an app with chat:write posts as the person; readers need only the
    // client ID. Apps can't spend Valor.
    late.send(send(
        json!({"type":"method","id":4,"method":"subscribe","params":{"topics":["chat:Streamer"]}}),
    ))
    .await
    .unwrap();
    assert_eq!(
        next_json(&mut late).await["result"]["subscribed"],
        json!(["chat:streamer"])
    );
    let say = |id: i64, extra: Value| {
        let mut params = json!({"channel":"streamer","id":uuid::Uuid::new_v4().to_string(),"body":"Hello from an app"});
        params
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        send(json!({"type":"method","id":id,"method":"send","params":params}))
    };
    owner.send(say(5, json!({"tribute": 10}))).await.unwrap();
    assert_eq!(
        next_json(&mut owner).await["error"],
        "Apps can't spend Valor."
    );
    owner.send(say(6, json!({}))).await.unwrap();
    assert_eq!(
        next_json(&mut owner).await["result"]["message"]["body"],
        "Hello from an app"
    );
    let heard = next_json(&mut late).await;
    assert_eq!(
        (
            heard["topic"].as_str(),
            heard["data"]["message"]["body"].as_str()
        ),
        (Some("chat:streamer"), Some("Hello from an app"))
    );
    // Each author has a permanent ID for this app: the one `/api/v1/me` gives them, the same live
    // and in history, another in another app, and never the internal one.
    let author = heard["data"]["message"]["author"]["id"].clone();
    assert_eq!(
        author,
        sver::devapps::person_id(&e.app, &client, "stream-owner")
    );
    assert_ne!(
        author,
        sver::devapps::person_id(&e.app, "sv_other", "stream-owner")
    );
    assert!(!heard.to_string().contains("stream-owner"));
    let me: Value = reqwest::Client::new()
        .get(format!("http://{address}/api/v1/me"))
        .bearer_auth("ev-owner-token")
        .header("sver-client-id", &client)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["id"], author);
    late.send(say(7, json!({}))).await.unwrap();
    assert_eq!(
        next_json(&mut late).await["error"],
        "Sending chat needs an access token."
    );
    late.send(send(
        json!({"type":"method","id":8,"method":"history","params":{"topic":"chat:streamer"}}),
    ))
    .await
    .unwrap();
    let history = next_json(&mut late).await;
    let last = history["result"]["messages"].as_array().unwrap().last();
    assert_eq!(last.unwrap()["body"], "Hello from an app");
    assert_eq!(last.unwrap()["author"]["id"], author);

    // A merged co-stream moves the channel's chat into a shared room: the topic follows it there
    // for reading, history, sending and deletes, and comes back when it ends.
    let partner = person(e, "ev-partner", "EvPartner", true).await;
    let kept = json!({"id":uuid::Uuid::new_v4().to_string(),"body":"Joining is open"});
    owner.send(say(20, kept.clone())).await.unwrap();
    let first = next_json(&mut owner).await["result"]["message"].clone();
    assert_eq!(first["body"], "Joining is open");
    assert_eq!(next_json(&mut late).await["data"]["message"], first);
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline) VALUES('ev-sq-host','ev-partner','ev-sq-host',1,'LIVE','s','v','ev-c',now(),now(),now()),('ev-sq-guest','stream-owner','ev-sq-guest',1,'LIVE','s','v','ev-c2',now(),now(),now())").await;
    e.sql("INSERT INTO squads(id,host_id,mode) VALUES('ev-sq','ev-partner','MERGED')")
        .await;
    e.sql("INSERT INTO squad_members(squad_id,user_id,broadcast_id) VALUES('ev-sq','ev-partner','ev-sq-host'),('ev-sq','stream-owner','ev-sq-guest')").await;
    let line = uuid::Uuid::new_v4().to_string();
    let (status, body) = call(
        e,
        "POST",
        "/api/squads/ev-sq/chat",
        Some(&partner),
        json!({"id":line,"body":"!play"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // That was sent before the socket heard of the merge: it is caught up on, once.
    let mut db = e.app.db.acquire().await.unwrap();
    let roster = json!({"members":["EvPartner","Streamer"]});
    sver::events::emit(&mut db, "stream-owner", "costream", roster)
        .await
        .unwrap();
    sver::events::drain(&e.app).await.unwrap();
    let heard = next_json(&mut late).await;
    assert_eq!(
        (heard["topic"].as_str(), &heard["data"]["message"]["body"]),
        (Some("chat:streamer"), &json!("!play"))
    );
    assert_eq!(
        heard["data"]["message"]["author"]["id"],
        sver::devapps::person_id(&e.app, &client, "ev-partner")
    );
    // An app that resends what it sent before the merge gets that message back.
    owner.send(say(21, kept)).await.unwrap();
    let again = next_json(&mut owner).await;
    assert_eq!(again["result"]["message"]["id"], first["id"], "{again}");
    e.sql("DELETE FROM rate_limits WHERE key LIKE 'chat-%'")
        .await;
    owner
        .send(say(11, json!({"body":"The race is on"})))
        .await
        .unwrap();
    let sent = next_json(&mut owner).await;
    assert_eq!(
        sent["result"]["message"]["author"]["id"], author,
        "an app can post in the shared chat: {sent}"
    );
    assert_eq!(
        next_json(&mut late).await["data"]["message"]["body"],
        "The race is on"
    );
    let past =
        json!({"type":"method","id":12,"method":"history","params":{"topic":"chat:streamer"}});
    late.send(send(past)).await.unwrap();
    let history = next_json(&mut late).await;
    let bodies: Vec<&str> = history["result"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["body"].as_str())
        .collect();
    assert_eq!(bodies, ["!play", "The race is on"]);
    let (status, _) = call(
        e,
        "DELETE",
        &format!("/api/squads/ev-sq/chat/messages/{line}"),
        Some(&partner),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        next_json(&mut late).await["data"],
        json!({"type":"delete","id":line})
    );
    // Brought back by a moderator, it arrives again though it was first heard by catching up.
    sqlx::query("UPDATE chat_messages SET deleted_at=NULL WHERE id=$1")
        .bind(&line)
        .execute(&e.app.db)
        .await
        .unwrap();
    assert!(sver::chat::notify_changed(&e.app, &line).await.is_ok());
    assert_eq!(next_json(&mut late).await["data"]["message"]["id"], line);
    // Another member's linked-platform lines join it, named by their channel, and leave it when
    // that member hides them.
    sver::linked_chat::post_system(
        &e.app,
        "ev-partner",
        None,
        "twitch",
        "tw-ann",
        "Ann",
        "hi from Twitch",
    )
    .await
    .unwrap();
    let linked = next_json(&mut late).await["data"]["message"].clone();
    assert_eq!(
        (&linked["body"], &linked["outside"]["channel"]),
        (&json!("hi from Twitch"), &json!("EvPartner"))
    );
    // Games keep linked players by this ID (/developers#chat-games).
    assert_eq!(linked["outside"]["sender_id"], "tw-ann");
    let hide = format!(
        "/api/channels/EvPartner/chat/outside/{}/hide",
        linked["id"].as_str().unwrap()
    );
    let (status, _) = call(e, "POST", &hide, Some(&partner), Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        next_json(&mut late).await["data"],
        json!({"type":"delete","id":linked["id"]})
    );
    // A member who joins later: their linked lines sent before the socket heard are caught up on,
    // once, and nothing else is repeated.
    person(e, "ev-third", "EvThird", true).await;
    e.sql("INSERT INTO broadcasts(id,owner_id,public_id,generation,state,server_id,service_id,client_id,started_at,publisher_started_at,startup_deadline) VALUES('ev-sq-third','ev-third','ev-sq-third',1,'LIVE','s','v','ev-c3',now(),now(),now())").await;
    e.sql("INSERT INTO squad_members(squad_id,user_id,broadcast_id) VALUES('ev-sq','ev-third','ev-sq-third')").await;
    sver::linked_chat::post_system(
        &e.app,
        "ev-third",
        None,
        "twitch",
        "tw-bo",
        "Bo",
        "!play from Twitch",
    )
    .await
    .unwrap();
    for _ in 0..2 {
        let roster = json!({"members":["EvPartner","Streamer","EvThird"]});
        sver::events::emit(&mut db, "stream-owner", "costream", roster)
            .await
            .unwrap();
    }
    sver::events::drain(&e.app).await.unwrap();
    let caught = next_json(&mut late).await["data"]["message"].clone();
    assert_eq!(
        (&caught["body"], &caught["outside"]["channel"]),
        (&json!("!play from Twitch"), &json!("EvThird"))
    );
    // Someone banned or blocked in any member's channel, or under 18 while one is mature, gets
    // none of the shared chat through an app: not live, in history or by sending.
    person(e, "ev-reader", "EvReader", true).await;
    e.sql("INSERT INTO oauth_grants(id,app_id,user_id,scopes) SELECT 'ev-reader-grant',id,'ev-reader',ARRAY['chat:write'] FROM dev_apps WHERE name='Alerts Overlay'").await;
    sqlx::query("INSERT INTO oauth_tokens(token_hash,grant_id,kind,expires_at) VALUES($1,'ev-reader-grant','access',now()+interval '1 hour')")
        .bind(sver::security::digest("ev-reader-token")).execute(&e.app.db).await.unwrap();
    e.sql("INSERT INTO stream_settings(owner_id,title) VALUES('ev-partner','Partner') ON CONFLICT DO NOTHING")
        .await;
    for (why, close, open) in [
        ("nothing", "SELECT 1", "SELECT 1"),
        (
            "a ban",
            "INSERT INTO channel_restrictions(channel_id,user_id,kind) VALUES('ev-partner','ev-reader','ban')",
            "DELETE FROM channel_restrictions WHERE user_id='ev-reader'",
        ),
        (
            "a block",
            "INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('ev-partner','ev-reader')",
            "DELETE FROM user_blocks WHERE blocker_id='ev-partner'",
        ),
        (
            "their age",
            "WITH u AS (UPDATE users SET date_of_birth=current_date-interval '15 years' WHERE id='ev-reader') UPDATE stream_settings SET mature=true WHERE owner_id='ev-partner'",
            "UPDATE stream_settings SET mature=false WHERE owner_id='ev-partner'",
        ),
    ] {
        let closed = why != "nothing";
        e.sql(close).await;
        let (mut reader, _) = connect(format!("client_id={client}&access_token=ev-reader-token"))
            .await
            .unwrap();
        for (method, params) in [
            ("subscribe", json!({"topics":["chat:streamer"]})),
            ("history", json!({"topic":"chat:streamer"})),
        ] {
            let ask = json!({"type":"method","id":method,"method":method,"params":params});
            reader.send(send(ask)).await.unwrap();
            let got = next_json(&mut reader).await;
            assert!(got["error"].is_null(), "{why}: {got}");
            if method == "history" {
                let shown = got.to_string().contains("The race is on");
                assert_eq!(shown, !closed, "history despite {why}: {got}");
            }
        }
        e.sql("DELETE FROM rate_limits WHERE key LIKE 'chat-%'")
            .await;
        let secret = format!("shared, whatever {why}");
        let (status, _) = call(
            e,
            "POST",
            "/api/squads/ev-sq/chat",
            Some(&partner),
            json!({"id":uuid::Uuid::new_v4().to_string(),"body":secret}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            next_json(&mut late).await["data"]["message"]["body"],
            json!(secret)
        );
        if closed {
            // The next thing they hear is the refusal of what they send, not that line.
            reader.send(say(22, json!({}))).await.unwrap();
            let refused = next_json(&mut reader).await;
            assert!(refused["error"].is_string(), "{why}: {refused}");
        } else {
            assert_eq!(
                next_json(&mut reader).await["data"]["message"]["body"],
                json!(secret)
            );
        }
        drop(reader);
        e.sql(open).await;
    }
    for statement in [
        "DELETE FROM squad_members WHERE squad_id='ev-sq'",
        "DELETE FROM chat_messages WHERE squad_id='ev-sq'",
        "DELETE FROM squads WHERE id='ev-sq'",
        "DELETE FROM outside_chat_messages WHERE channel_id IN ('ev-partner','ev-third')",
        "DELETE FROM oauth_grants WHERE id='ev-reader-grant'",
        "DELETE FROM stream_settings WHERE owner_id='ev-partner'",
        "DELETE FROM channel_moderation_log WHERE actor_id='ev-partner'",
        "DELETE FROM broadcasts WHERE id IN ('ev-sq-host','ev-sq-guest','ev-sq-third')",
    ] {
        e.sql(statement).await;
    }
    sver::events::emit(&mut db, "stream-owner", "costream", json!({"members":[]}))
        .await
        .unwrap();
    drop(db);
    sver::events::drain(&e.app).await.unwrap();
    // Linked chat reaches the topic live too, marked with its platform.
    sver::linked_chat::post_system(
        &e.app,
        "stream-owner",
        None,
        "bot",
        "bot",
        "Channel bot",
        "From outside",
    )
    .await
    .unwrap();
    let heard = next_json(&mut late).await;
    assert_eq!(
        (
            heard["topic"].as_str(),
            heard["data"]["message"]["body"].as_str(),
            heard["data"]["message"]["outside"]["platform"].as_str()
        ),
        (Some("chat:streamer"), Some("From outside"), Some("bot"))
    );
    e.sql("DELETE FROM outside_chat_messages WHERE body='From outside'")
        .await;
    // Someone who blocks a channel's moderator still reaches that moderator's chat topic.
    let troll = person(e, "ev-troll", "EvTroll", true).await;
    person(e, "ev-mod", "EvMod", true).await;
    e.sql("INSERT INTO channel_moderators(channel_id,user_id) VALUES('stream-owner','ev-mod')")
        .await;
    e.sql("INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('ev-troll','ev-mod')")
        .await;
    e.sql("INSERT INTO oauth_grants(id,app_id,user_id,scopes) SELECT 'ev-mod-grant',id,'ev-mod',ARRAY['user:read'] FROM dev_apps WHERE name='Alerts Overlay'").await;
    sqlx::query("INSERT INTO oauth_tokens(token_hash,grant_id,kind,expires_at) VALUES($1,'ev-mod-grant','access',now()+interval '1 hour')")
        .bind(sver::security::digest("ev-mod-token")).execute(&e.app.db).await.unwrap();
    let (mut moderating, _) = connect(format!("client_id={client}&access_token=ev-mod-token"))
        .await
        .unwrap();
    moderating
        .send(send(json!({"type":"method","id":"m","method":"subscribe","params":{"topics":["chat:streamer"]}})))
        .await
        .unwrap();
    assert_eq!(
        next_json(&mut moderating).await["result"]["subscribed"],
        json!(["chat:streamer"])
    );
    let (status, _) = call(
        e,
        "POST",
        "/api/channels/streamer/chat",
        Some(&troll),
        json!({"id":uuid::Uuid::new_v4().to_string(),"body":"blocked you anyway"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        next_json(&mut moderating).await["data"]["message"]["body"],
        "blocked you anyway"
    );
    // The anonymous reader of that topic hears it too.
    assert_eq!(
        next_json(&mut late).await["data"]["message"]["body"],
        "blocked you anyway"
    );
    // A chat labeled mature while an under-18 person follows it over the socket is dropped at the
    // next 5-second recheck, as the browser chat closes with 4003.
    e.sql("UPDATE users SET date_of_birth=current_date-interval '15 years' WHERE id='ev-mod'")
        .await;
    e.sql("UPDATE stream_settings SET mature=true WHERE owner_id='stream-owner'")
        .await;
    let dropped = tokio::time::timeout(std::time::Duration::from_secs(8), async {
        while let Some(Ok(message)) = futures_util::StreamExt::next(&mut moderating).await {
            if let tungstenite::Message::Text(text) = message {
                let m: Value = serde_json::from_str(&text).unwrap();
                if m["type"] == "revoked" {
                    return m["topics"].clone();
                }
            }
        }
        Value::Null
    })
    .await;
    assert_eq!(
        dropped,
        Ok(json!(["chat:streamer"])),
        "a minor's chat topic is dropped once the channel is labeled mature"
    );
    e.sql("UPDATE stream_settings SET mature=false WHERE owner_id='stream-owner'")
        .await;
    e.sql("UPDATE users SET date_of_birth='1990-01-01' WHERE id='ev-mod'")
        .await;
    drop(moderating);
    // A moderator's private feeds last only while they're in good standing: a restricted (banned)
    // moderator's token is refused the channel's private topics.
    e.sql("UPDATE oauth_grants SET scopes=scopes||ARRAY['events:private'] WHERE id='ev-mod-grant'")
        .await;
    let subs = json!({"type":"method","id":"p","method":"subscribe","params":{"topics":["channel:streamer:subs"]}});
    for (restricted, expected) in [(false, json!(["channel:streamer:subs"])), (true, json!([]))] {
        if restricted {
            e.sql("INSERT INTO profiles(user_id,display_name,restricted_until) VALUES('ev-mod','EvMod',now()+interval '1 day') ON CONFLICT(user_id) DO UPDATE SET restricted_until=EXCLUDED.restricted_until")
                .await;
        }
        let (mut socket, _) = connect(format!("client_id={client}&access_token=ev-mod-token"))
            .await
            .unwrap();
        socket.send(send(subs.clone())).await.unwrap();
        assert_eq!(
            next_json(&mut socket).await["result"]["subscribed"],
            expected
        );
    }
    e.sql("UPDATE profiles SET restricted_until=NULL WHERE user_id='ev-mod'")
        .await;
    for statement in [
        "DELETE FROM chat_messages WHERE author_id='ev-troll'",
        "DELETE FROM user_blocks WHERE blocker_id='ev-troll'",
        "DELETE FROM channel_moderators WHERE user_id='ev-mod'",
        "DELETE FROM oauth_tokens WHERE grant_id='ev-mod-grant'",
        "DELETE FROM oauth_grants WHERE id='ev-mod-grant'",
    ] {
        e.sql(statement).await;
    }

    // The person's own topics, only with their own token.
    late.send(send(json!({"type":"method","id":9,"method":"subscribe","params":{"topics":["user:streamer:notifications"]}}))).await.unwrap();
    assert_eq!(
        next_json(&mut late).await["result"]["refused"],
        json!(["user:streamer:notifications"])
    );
    owner.send(send(json!({"type":"method","id":10,"method":"subscribe","params":{"topics":["user:streamer:notifications","user:streamer:whispers"]}}))).await.unwrap();
    assert_eq!(
        next_json(&mut owner).await["result"]["subscribed"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // Whispers come from the DM hub, not the chat bus.
    e.app.dms.publish(
        "dm:stream-owner",
        None,
        1,
        json!({"type":"dm","with":"EvFan","message":{"body":"psst"}}),
    );
    let whisper = next_json(&mut owner).await;
    assert_eq!(
        (
            whisper["topic"].as_str(),
            whisper["data"]["message"]["body"].as_str()
        ),
        (Some("user:streamer:whispers"), Some("psst"))
    );
    // A notice from a guild that's no longer active is skipped, as in the notifications list.
    e.sql("INSERT INTO guilds(id,slug,name,tag,status) VALUES('ev-guild','ev_guild','Ev Guild','EVG','ARCHIVED')").await;
    e.sql("INSERT INTO notifications(id,user_id,kind,channel_id,event_key,payload,guild_id) VALUES('ev-guild-note','stream-owner','guild_decision','stream-owner','ev-guild-note',jsonb_build_object('title','Archived','body','Ev Guild','url','/g/ev_guild'),'ev-guild')").await;
    e.sql("INSERT INTO notifications(id,user_id,kind,channel_id,event_key,payload) VALUES('ev-note','stream-owner','sub_ending','stream-owner','ev-note',jsonb_build_object('title','Hi','body','There','url','/'))").await;
    // Notifications are polled every 5 seconds; next_json waits longer.
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let notice = next_json(&mut owner).await;
    assert_eq!(
        (
            notice["topic"].as_str(),
            notice["data"]["payload"]["title"].as_str()
        ),
        (Some("user:streamer:notifications"), Some("Hi"))
    );
    e.sql("DELETE FROM notifications WHERE id IN ('ev-note','ev-guild-note')")
        .await;
    e.sql("DELETE FROM guilds WHERE id='ev-guild'").await;

    // Stream details are a public update event, and the channel's chat tells open watch pages.
    let mut chat = format!("ws://{address}/api/chat/ws?channel=streamer")
        .into_client_request()
        .unwrap();
    chat.headers_mut()
        .insert("origin", e.app.config.origin.parse().unwrap());
    let (mut chat, _) = tokio_tungstenite::connect_async(chat).await.unwrap();
    super::chat::next_of(&mut chat, "snapshot").await;
    let settings = e.mine().await["settings"].clone();
    e.call(
        "PATCH",
        "/api/me/stream",
        json!({"title":"Events title","category_id":e.call("GET", "/api/categories", Value::Null).await["categories"][0]["id"],"revision":settings["revision"]}),
    )
    .await;
    super::chat::next_of(&mut chat, "stream_info").await;
    let updated: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM events WHERE topic='channel:streamer:update' AND data->>'title'='Events title' AND data->'paid_promotion'='false')")
        .fetch_one(&e.app.db).await.unwrap();
    assert!(updated);
    // Apps act with the person's token and the right scope (Stream Deck, bots), with no Origin.
    let api = reqwest::Client::new();
    let act = |method: reqwest::Method, path: &str, body: Value| {
        api.request(method, format!("http://{address}{path}"))
            .bearer_auth("ev-owner-token")
            .header("sver-client-id", &client)
            .json(&body)
            .send()
    };
    let titled = act(reqwest::Method::PATCH, "/api/me/stream", json!({"title":"From an app","category_id":e.call("GET", "/api/categories", Value::Null).await["categories"][0]["id"],"revision":settings["revision"].as_i64().unwrap() + 1})).await.unwrap();
    assert_eq!(
        titled.status().as_u16(),
        200,
        "channel:edit changes the title"
    );
    // After the app's edit, which expects the revision right after the one above.
    stream_tags(e).await;
    let raid = || {
        act(
            reqwest::Method::POST,
            "/api/me/raids",
            json!({"username":"nobody"}),
        )
    };
    assert_eq!(
        raid().await.unwrap().status().as_u16(),
        403,
        "raids need channel:run"
    );
    e.sql("UPDATE oauth_grants SET scopes=scopes||'{channel:run}' WHERE id='ev-grant'")
        .await;
    let status = raid().await.unwrap().status().as_u16();
    assert!(
        ![401, 403].contains(&status),
        "with channel:run the raid is judged on its merits ({status})"
    );
    let paused = act(
        reqwest::Method::PUT,
        "/api/channels/streamer/board/disabled",
        json!({"disabled":true}),
    )
    .await
    .unwrap();
    assert_eq!(
        paused.status().as_u16(),
        404,
        "past the permission check: this channel has no board"
    );
    sqlx::query("UPDATE stream_settings SET title=$1,category_id=$2,revision=$3 WHERE owner_id='stream-owner'")
        .bind(settings["title"].as_str())
        .bind(settings["category_id"].as_str())
        .bind(settings["revision"].as_i64())
        .execute(&e.app.db)
        .await
        .unwrap();

    // ---- Webhooks for the same events ----
    let url = format!("{}/hook", e.app.config.stripe.api_url);
    let (status, _) = e
        .request(
            "POST",
            "/api/hooks",
            json!({"topics":["channel:evfan:subs"],"url":url}),
            true,
            true,
            false,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "another channel's private topic"
    );
    let mine = e
        .call(
            "POST",
            "/api/hooks",
            json!({"topics":["channel:Streamer:follows","channel:streamer:follows:detail"],"url":url}),
        )
        .await;
    let secret = mine["created"]["secret"].as_str().unwrap().to_string();
    // An app registers its own with the person's token, server to server (no Origin, no cookie).
    let http = reqwest::Client::new();
    let api = format!("http://{address}/api/hooks");
    let denied = http
        .post(&api)
        .bearer_auth("ev-owner-token")
        .json(&json!({"topics":["channel:streamer:subs"],"url":url}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        denied.status().as_u16(),
        401,
        "a token needs its app's client ID"
    );
    let by_app = http
        .post(&api)
        .bearer_auth("ev-owner-token")
        .header("sver-client-id", &client)
        .json(&json!({"topics":["channel:streamer:subs"],"url":url}))
        .send()
        .await
        .unwrap();
    assert_eq!(by_app.status().as_u16(), 200);
    let listed: Value = http
        .get(&api)
        .bearer_auth("ev-owner-token")
        .header("sver-client-id", &client)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        listed["hooks"].as_array().unwrap().len(),
        1,
        "an app sees only its own hooks"
    );

    // A follow reaches the person's hook on both topics, signed.
    e.fake.lock().unwrap().hooks.clear();
    let fan2 = person(e, "ev-fan2", "EvFanTwo", true).await;
    e.watched_all().await;
    call(e, "PUT", "/api/follows/Streamer", Some(&fan2), Value::Null).await;
    // Two passes at once still send each delivery once.
    let (one, two) = tokio::join!(
        sver::events::deliver_hooks(&e.app),
        sver::events::deliver_hooks(&e.app)
    );
    one.and(two).unwrap();
    {
        let fake = e.fake.lock().unwrap();
        let now = chrono::Utc::now().timestamp();
        let mut topics: Vec<String> = fake
            .hooks
            .iter()
            .map(|(signature, body)| {
                assert!(sver::stripe::verify(
                    &secret,
                    signature,
                    body.as_bytes(),
                    now
                ));
                serde_json::from_str::<Value>(body).unwrap()["topic"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        topics.sort();
        assert_eq!(
            topics,
            [
                "channel:streamer:follows",
                "channel:streamer:follows:detail"
            ]
        );
    }
    // The owner's private events never show someone they blocked.
    e.sql("INSERT INTO user_blocks(blocker_id,blocked_id) VALUES('stream-owner','ev-fan2')")
        .await;
    let mut db = e.app.db.acquire().await.unwrap();
    sver::events::emit(
        &mut db,
        "stream-owner",
        "follows:detail",
        json!({"user":"EvFanTwo"}),
    )
    .await
    .unwrap();
    let shown: i64 = sqlx::query_scalar("SELECT count(*) FROM events WHERE topic='channel:streamer:follows:detail' AND data->>'user'='EvFanTwo'")
        .fetch_one(&e.app.db).await.unwrap();
    assert_eq!(shown, 1, "only the follow from before the block");
    e.sql("DELETE FROM user_blocks WHERE blocker_id='stream-owner'")
        .await;
    // Revoking the app removes its hook before anything more is sent.
    e.sql("UPDATE oauth_grants SET revoked_at=now() WHERE id='ev-grant'")
        .await;
    sver::events::emit(
        &mut db,
        "stream-owner",
        "subs",
        json!({"user":"EvFan","tier":1,"months":1}),
    )
    .await
    .unwrap();
    e.fake.lock().unwrap().hooks.clear();
    sver::events::deliver_hooks(&e.app).await.unwrap();
    assert!(e.fake.lock().unwrap().hooks.is_empty());
    let (app_hooks, all_hooks): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE app_id IS NOT NULL), count(*) FROM event_hooks",
    )
    .fetch_one(&e.app.db)
    .await
    .unwrap();
    assert_eq!((app_hooks, all_hooks), (0, 1));
    // The open socket is told and closed too (access is checked again every 5 seconds).
    let ended = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        let mut told = false;
        while let Some(Ok(message)) = futures_util::StreamExt::next(&mut owner).await {
            if let tungstenite::Message::Text(text) = message {
                told |= serde_json::from_str::<Value>(&text).unwrap()["type"] == "revoked";
            }
        }
        told
    })
    .await;
    assert_eq!(ended, Ok(true), "a revoked app's socket ends");
    // The 50th failure in a row turns the hook off and tells its owner.
    e.sql("UPDATE event_hooks SET failures=49").await;
    e.fake.lock().unwrap().hook_fail = true;
    sver::events::emit(&mut db, "stream-owner", "follows", json!({"followers":2}))
        .await
        .unwrap();
    sver::events::deliver_hooks(&e.app).await.unwrap();
    e.fake.lock().unwrap().hook_fail = false;
    let (off, told): (bool, bool) = sqlx::query_as("SELECT disabled_at IS NOT NULL, EXISTS(SELECT 1 FROM notifications WHERE kind='hook_disabled' AND user_id='stream-owner') FROM event_hooks")
        .fetch_one(&e.app.db).await.unwrap();
    assert!(off && told);
    drop(db);
    long_backlogs(e).await;
    server.abort();
    for statement in [
        "DELETE FROM notifications WHERE kind='hook_disabled'",
        "DELETE FROM event_hooks",
        "DELETE FROM dev_apps WHERE owner_id IS NOT NULL",
        "DELETE FROM follows WHERE follower_id IN ('ev-fan','ev-fan2')",
    ] {
        e.sql(statement).await;
    }
}

/// A webhook pass, event or board, reads the front of a long backlog, never all of it.
async fn long_backlogs(e: &Env) {
    let mut tx = e.app.db.begin().await.unwrap();
    for statement in [
        // Postgres reads a table this small whole by choice; a real backlog isn't small.
        "SET LOCAL enable_seqscan=off",
        "DELETE FROM hook_deliveries",
        "DELETE FROM outbox",
        "INSERT INTO event_hooks(id,user_id,topics,url,secret) VALUES('ev-long','stream-owner','{a}','https://example.test/hook','sealed')",
        "INSERT INTO boards(channel_id,draft) VALUES('stream-owner','{}') ON CONFLICT DO NOTHING",
        "INSERT INTO hook_deliveries(hook_id,payload,created_at) SELECT 'ev-long','{}',CASE WHEN n=1 THEN now()-interval '8 days' ELSE now() END FROM generate_series(1,30000) n",
        "INSERT INTO outbox(channel_id,kind,payload,created_at) SELECT 'stream-owner','webhook','{}',CASE WHEN n=1 THEN now()-interval '8 days' ELSE now() END FROM generate_series(1,30000) n",
        "ANALYZE event_hooks,boards,hook_deliveries,outbox",
    ] {
        sqlx::query(statement).execute(&mut *tx).await.unwrap();
    }
    for (table, due, expire) in [
        ("hook_deliveries", sver::events::DUE, sver::events::EXPIRE),
        ("outbox", sver::boards::DUE, sver::boards::EXPIRE),
    ] {
        for (sql, rows, most) in [(due, 100, 1_000), (expire, 1, 15_000)] {
            let read = "SELECT seq_tup_read+coalesce(idx_tup_fetch,0) FROM pg_stat_xact_user_tables WHERE relid=$1::regclass";
            let before: i64 = sqlx::query_scalar(read)
                .bind(table)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            let done = sqlx::query(sql).execute(&mut *tx).await.unwrap();
            assert_eq!(done.rows_affected(), rows, "{table}");
            let after: i64 = sqlx::query_scalar(read)
                .bind(table)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert!(after - before <= most, "{table} read {}", after - before);
        }
    }
    tx.rollback().await.unwrap();
}

/// Saving tags in Studio: folded, deduplicated, filtered, at most 5; left out, they stay.
async fn stream_tags(e: &Env) {
    let category =
        e.call("GET", "/api/categories", Value::Null).await["categories"][0]["id"].clone();
    let save = |tags: Value| {
        let category = category.clone();
        async move {
            let revision = e.mine().await["settings"]["revision"].clone();
            let mut body =
                json!({"title":"Tagged stream","category_id":category,"revision":revision});
            if !tags.is_null() {
                body["tags"] = tags;
            }
            e.request("PATCH", "/api/me/stream", body, true, true, false)
                .await
        }
    };
    let (status, _) = save(json!(["Speedrun", " First  Playthrough ", "speedrun", ""])).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        e.mine().await["settings"]["tags"],
        json!(["speedrun", "first playthrough"])
    );
    let (status, _) = save(Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        e.mine().await["settings"]["tags"],
        json!(["speedrun", "first playthrough"]),
        "an older client keeps them"
    );
    for bad in [
        json!(["cozy!"]),
        json!(["sver.tv"]),
        json!(["a", "b"]),
        json!(["one", "two", "three", "four", "five", "six"]),
        json!(["r3tard"]),
    ] {
        let (status, body) = save(bad.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
    }
    let (status, _) = save(json!(["tycoon"])).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "short blocked words only as whole words"
    );
    let (status, _) = save(json!([])).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(e.mine().await["settings"]["tags"], json!([]));
}
