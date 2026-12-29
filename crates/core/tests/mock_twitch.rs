//! Runs the whole engine against a local stand-in for Twitch.

use chat_core::{
    Command, Endpoints, Engine, Event, Settings,
    activity::What,
    auth::{InMemory, Session, SignIn, TokenStore, Tokens, Tools},
    badges::Badge,
    eventsub::{self, ModEvent},
    helix::{Ads, Category, ChatMode, Helix, LiveList, ModAction, ShowAction},
    irc::{self, IrcEvent},
    logs,
    settings::Paths,
    vote::{Ending, NewVote, VoteKind, VoteState},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    collections::BTreeSet,
    panic::Location,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::mpsc::UnboundedReceiver,
    time::timeout,
};
use tokio_tungstenite::tungstenite::Message as Ws;

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// Answers the few API calls the app makes. Only the token "good" is valid.
async fn http_mock(seen: Seen) -> String {
    http_mock_at("127.0.0.1:0", seen).await
}

async fn http_mock_at(address: &str, seen: Seen) -> String {
    let listener = TcpListener::bind(address).await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut data = Vec::new();
                let mut chunk = [0; 4096];
                let (head, body) = loop {
                    let n = stream.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    data.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&data).into_owned();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
                    let length = head
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase().strip_prefix("content-length: ")?.parse().ok()
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.to_owned(), body.to_owned());
                    }
                };
                let mut words = head.split_whitespace();
                let call = format!("{} {}", words.next().unwrap(), words.next().unwrap());
                let authorized = head.to_lowercase().contains("authorization: bearer good")
                    || head.to_lowercase().contains("authorization: oauth good");
                let (status, mut answer) = answer(&call, &body, authorized);
                // Here the user becomes a moderator for bob, and later stops being one for ann.
                if call.contains("/changing/helix/moderation/channels") {
                    let asked = |(c, _): &&(String, Value)| c.contains("/moderation/channels");
                    let logins = match seen.lock().unwrap().iter().filter(asked).count() {
                        0 | 1 => vec!["ann"],
                        2 | 3 => vec!["bob", "ann"],
                        _ => vec!["bob"],
                    };
                    let channel =
                        |l| json!({"broadcaster_id": format!("id-{l}"), "broadcaster_login": l});
                    answer = json!({"data": logins.into_iter().map(channel).collect::<Vec<_>>()});
                }
                let body = serde_json::from_str(&body).unwrap_or(Value::String(body));
                seen.lock().unwrap().push((format!("{status} {call}"), body));
                let answer = answer.to_string();
                let response = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                stream.write_all(response.as_bytes()).await.ok();
            });
        }
    });
    base
}

fn answer(call: &str, body: &str, authorized: bool) -> (u16, Value) {
    if call.starts_with("POST /oauth2/token") {
        let ok = body.contains("refresh_token=once") || body.contains("code=the-code");
        let tokens = json!({"access_token": "good", "refresh_token": "next"});
        return if ok { (200, tokens) } else { (400, json!({"message": "Invalid refresh token"})) };
    }
    if call.starts_with("POST /oauth2/revoke") {
        return (200, json!({}));
    }
    if call.contains("/public/") {
        let title = match (call.ends_with("/global"), call.ends_with("/channel?id=77")) {
            (true, _) => "Subscriber",
            (_, true) => "Public Frog",
            _ => return (404, json!({"error": "none"})),
        };
        let version = json!({"id": "12", "title": title, "image_url_2x": "2", "image_url_4x": "4"});
        return (200, json!([{"set_id": "subscriber", "versions": [version]}]));
    }
    if !authorized {
        return (401, json!({"message": "invalid access token"}));
    }
    if call.starts_with("GET /oauth2/validate") {
        let scopes = Tools { moderator: true, streamer: true }.scopes();
        return (200, json!({"login": "me", "user_id": "1", "scopes": scopes}));
    }
    if call.contains("/chat/badges") {
        let title = match (call.contains("/global"), call.contains("broadcaster_id=77")) {
            (true, _) => "Subscriber",
            (_, true) => "Frog Club",
            _ => panic!("unknown channel: {call}"),
        };
        let version = json!({"id": "12", "title": title, "image_url_2x": "2", "image_url_4x": "4"});
        return (200, json!({"data": [{"set_id": "subscriber", "versions": [version]}]}));
    }
    if call.contains("/streams?user_login=ann") {
        let stream = json!({"user_login": "ann", "started_at": "2026-01-02T03:04:05Z"});
        return (200, json!({"data": [stream]}));
    }
    if call.starts_with("POST /helix/clips") {
        return (200, json!({"data": [{"id": "x", "edit_url": "https://clips.twitch.tv/x/edit"}]}));
    }
    if call.starts_with("GET /helix/channels?broadcaster_id=1") {
        let mine = json!({"title": "Mine", "game_id": "7", "game_name": "Chess"});
        return (200, json!({"data": [mine]}));
    }
    if call.starts_with("GET /helix/chat/settings?broadcaster_id=1") {
        let rules = json!({"slow_mode": true, "slow_mode_wait_time": 30, "follower_mode": true,
                           "follower_mode_duration": 0, "emote_mode": false});
        return (200, json!({"data": [rules]}));
    }
    if call.contains("/streams?user_id=1") {
        let live = json!({"viewer_count": 3, "started_at": "2026-01-02T03:04:05Z"});
        return (200, json!({"data": [live]}));
    }
    if call.starts_with("GET /helix/channels/ads?broadcaster_id=1") {
        let ads = json!({"next_ad_at": 1_700_000_000, "duration": 60, "snooze_count": 2});
        return (200, json!({"data": [ads]}));
    }
    if call.starts_with("POST /helix/channels/commercial") {
        return (200, json!({"data": [{"length": 30, "message": "", "retry_after": 480}]}));
    }
    if call.contains("/helix/polls") || call.starts_with("GET /helix/predictions") {
        let choices = json!([{"id": "a", "title": "Yes", "votes": 2}, {"id": "b", "title": "No"}]);
        let status = if call.starts_with("PATCH") { "TERMINATED" } else { "ACTIVE" };
        let poll = json!({"id": "p", "title": "Shoes?", "choices": choices, "status": status,
                          "duration": 60, "started_at": "2026-01-02T03:04:05Z"});
        let none = call.contains("/predictions");
        return (200, json!({"data": if none { json!([]) } else { json!([poll]) }}));
    }
    if call.contains("/helix/predictions") {
        return (400, json!({"message": "The title is too long"}));
    }
    if call.contains("/chat/shoutouts") {
        return (429, json!({"message": "Wait for the cooldown"}));
    }
    if call.starts_with("DELETE /helix/raids") {
        return (429, json!({"message": "Too Many Requests"}));
    }
    if call.contains("/search/categories?query=che+ss") || call.contains("query=che%20ss") {
        return (200, json!({"data": [{"id": "7", "name": "Chess"}]}));
    }
    if call.starts_with("POST /helix/streams/markers") {
        return (404, json!({"message": "Turn on VODs first"}));
    }
    if call.contains("/users?id=1") {
        return (200, json!({"data": [{"id": "1", "broadcaster_type": "affiliate"}]}));
    }
    if call.contains("/users?login=") {
        let data = if call.ends_with("=eve") {
            json!([{"id": "9", "display_name": "Eve"}])
        } else {
            json!([])
        };
        return (200, json!({"data": data}));
    }
    if call.contains("/streams") {
        let stream = |login: &str| {
            json!({"user_login": login, "user_name": login.to_uppercase(), "title": "Hi",
                   "game_name": "Chess", "viewer_count": 12})
        };
        return match (call.contains("/followed?user_id=1&"), call.contains("after=more")) {
            (true, false) => {
                (200, json!({"data": [stream("ann")], "pagination": {"cursor": "more"}}))
            }
            // Someone who moved down the list in the meantime.
            (true, true) => (200, json!({"data": [stream("ann"), stream("bob")]})),
            (false, _) => (200, json!({"data": [stream("big")], "pagination": {"cursor": "more"}})),
        };
    }
    if call.contains("/moderation/channels") {
        return (200, json!({"data": [{"broadcaster_id": "77", "broadcaster_login": "ann"}]}));
    }
    if call.starts_with("GET") && call.contains("/moderation/unban_requests") {
        let data = if call.contains("broadcaster_id=77") {
            json!([{"id": "u1", "user_id": "5", "user_login": "sorry", "user_name": "Sorry", "text": "please"}])
        } else {
            json!([])
        };
        return (200, json!({"data": data}));
    }
    if call.starts_with("POST /helix/chat/messages") && body.contains("dropped") {
        let reason = json!({"code": "followers_only_mode", "message": "Not yet."});
        return (200, json!({"data": [{"is_sent": false, "drop_reason": reason}]}));
    }
    (200, json!({"data": [{"is_sent": true}]}))
}

/// Accepts one WebSocket at a time and lets `script` drive it.
async fn ws_mock<F>(script: impl Fn(usize, WsServer) -> F + Send + 'static) -> String
where
    F: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        for n in 0..100 {
            let (stream, _) = listener.accept().await.unwrap();
            if let Ok(socket) = tokio_tungstenite::accept_async(stream).await {
                script(n, socket).await;
            }
        }
    });
    url
}
type WsServer = tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>;

/// Waits for an event, skipping others. Says which wait it was when none comes.
#[track_caller]
fn until<T>(
    rx: &mut UnboundedReceiver<Event>,
    mut pick: impl FnMut(Event) -> Option<T>,
) -> impl Future<Output = T> {
    let place = Location::caller();
    async move {
        let found = timeout(Duration::from_secs(10), async {
            loop {
                if let Some(found) = pick(rx.recv().await.expect("engine stopped")) {
                    return found;
                }
            }
        });
        found.await.unwrap_or_else(|_| panic!("the event awaited at {place} never came"))
    }
}

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("chat-{name}-{}", std::process::id()))
}

#[test]
fn the_engine_reads_sends_moderates_and_reconnects() {
    let outside = tokio::runtime::Runtime::new().unwrap();
    let seen = Seen::default();
    let http = outside.block_on(http_mock(seen.clone()));
    let irc = outside.block_on(ws_mock(|n, mut ws| async move {
        while let Some(Ok(Ws::Text(text))) = ws.next().await {
            if text.starts_with("NICK justinfan") {
                ws.send(Ws::text(":tmi 001 x :Welcome\r\n")).await.unwrap();
            } else if text.starts_with("JOIN") {
                assert_eq!(text.as_str(), "JOIN #ann");
                ws.send(Ws::text("@followers-only=1440;room-id=77 :tmi ROOMSTATE #ann\r\n")).await.unwrap();
                if n == 0 {
                    let chat = "@id=m1;user-id=9;display-name=Eve :eve!e@e PRIVMSG #ann :hey @me look\r\n\
                                @id=m2;user-id=9;display-name=Eve :eve!e@e PRIVMSG #ann :spam\r\n\
                                @target-msg-id=m2;login=eve :tmi CLEARMSG #ann :spam\r\n\
                                @target-user-id=9;ban-duration=60 :tmi CLEARCHAT #ann :eve\r\n";
                    ws.send(Ws::text(chat)).await.unwrap();
                    // Wait a little, then drop the connection.
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    return;
                }
            }
        }
    }));
    let eventsub = outside.block_on(ws_mock(|_, mut ws| async move {
        let send = |kind: &str, payload: Value| {
            Ws::text(json!({"metadata": {"message_type": kind}, "payload": payload}).to_string())
        };
        let session = json!({"session": {"id": "s1", "keepalive_timeout_seconds": 10}});
        ws.send(send("session_welcome", session)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let event = json!({
            "broadcaster_user_id": "77", "broadcaster_user_login": "ann", "message_id": "h1",
            "user_id": "8", "user_login": "rude", "user_name": "Rude", "reason": "automod",
            "message": {"text": "bad words"}, "automod": {"category": "aggression", "level": 2}
        });
        let held = json!({"subscription": {"type": "automod.message.hold"}, "event": event});
        ws.send(send("notification", held)).await.unwrap();
        let event = json!({"from_user_id": "9", "from_user_login": "eve", "from_user_name": "Eve",
                           "whisper_id": "w", "whisper": {"text": "psst"}});
        let whisper = json!({"subscription": {"type": "user.whisper.message"}, "event": event});
        ws.send(send("notification", whisper)).await.unwrap();
        let event = json!({"user_id": "9", "user_login": "eve", "user_name": "Eve"});
        let mut follow = json!({"subscription": {"type": "channel.follow"}, "event": event});
        follow = json!({"metadata": {"message_type": "notification", "message_id": "f1"},
                        "payload": follow});
        // Raids that come in and go out only differ in what was asked for.
        let raid = |id: &str, from: &str| {
            let event = json!({
                "from_broadcaster_user_id": from, "from_broadcaster_user_login": "x",
                "from_broadcaster_user_name": "X", "to_broadcaster_user_name": "Eve", "viewers": 4
            });
            let side = if from == "1" { "from" } else { "to" };
            let other = if from == "1" { "to" } else { "from" };
            let condition = json!({format!("{side}_broadcaster_user_id"): "1",
                                   format!("{other}_broadcaster_user_id"): ""});
            json!({"metadata": {"message_type": "notification", "message_id": id},
                   "payload": {"subscription": {"type": "channel.raid", "condition": condition},
                               "event": event}})
        };
        ws.send(Ws::text(raid("r1", "1").to_string())).await.unwrap();
        ws.send(Ws::text(raid("r2", "8").to_string())).await.unwrap();
        let vote = json!({"id": "p", "title": "Shoes?", "status": "completed",
                          "choices": [{"id": "a", "title": "Yes", "votes": 5}]});
        let vote = json!({"subscription": {"type": "channel.poll.end"}, "event": vote});
        ws.send(send("notification", vote)).await.unwrap();
        // Twitch may send the same one twice.
        for _ in 0..2 {
            ws.send(Ws::text(follow.to_string())).await.unwrap();
        }
        while ws.next().await.is_some() {}
    }));

    let home = temp("engine");
    let paths = Paths::under(&home);
    let mut settings = Settings::default();
    settings.notify.keywords = vec!["lookout".into()];
    let ends = Endpoints {
        irc,
        helix: format!("{http}/helix"),
        id: format!("{http}/oauth2"),
        eventsub,
        public_badges: format!("{http}/public"),
        ..Default::default()
    };
    // An expired access token, so start-up has to renew it.
    let store = Arc::new(InMemory::with(Tokens { access: "old".into(), refresh: "once".into() }));
    let (engine, mut rx) = Engine::start(paths.clone(), settings, ends, store.clone()).unwrap();

    outside.block_on(async {
        let account = until(&mut rx, |e| match e {
            Event::SignedIn(account) => Some(account),
            Event::SignedOut { reason } => panic!("{reason:?}"),
            _ => None,
        })
        .await;
        assert_eq!((account.login.as_str(), account.can_moderate()), ("me", true));
        assert_eq!(store.load().unwrap(), Tokens { access: "good".into(), refresh: "next".into() });

        // The mod queue: a request from while we were away, and a live hold.
        // The request takes as long as all subscriptions do, so it can come at any point
        // among the others.
        let (mut news, mut whisper) = (Vec::new(), None);
        until(&mut rx, |e| {
            match e {
                Event::ModQueue(event) => news.push(event),
                Event::Whisper { from, text } => whisper = Some((from.name, text)),
                _ => {}
            }
            let last =
                |e: &ModEvent| matches!(e, ModEvent::Activity(a) if a.what == What::Followed);
            let asked = |e: &ModEvent| matches!(e, ModEvent::UnbanRequested(_));
            (news.iter().any(last) && news.iter().any(asked)).then_some(())
        })
        .await;
        let (mut held, mut request) = (None, None);
        let (mut sent, mut vote, mut came) = (None, None, Vec::new());
        for event in news {
            match event {
                ModEvent::Held(h) => held = Some(h),
                ModEvent::UnbanRequested(r) => request = Some(r),
                ModEvent::RaidSent { to, viewers } => sent = Some((to, viewers)),
                ModEvent::Vote(v) => vote = Some((v.state, v.total())),
                ModEvent::Activity(a) => came.push((a.user.name, a.what)),
                _ => {}
            }
        }
        assert_eq!(whisper, Some(("Eve".into(), "psst".into())));
        assert_eq!(sent, Some(("Eve".into(), 4)));
        assert_eq!(vote, Some((VoteState::Over, 5)));
        assert_eq!(came[0], ("X".into(), What::Raided { viewers: 4 }));
        assert_eq!(came[1], ("Eve".into(), What::Followed));

        for (list, expected) in
            [(LiveList::Followed, vec!["ann", "bob"]), (LiveList::Popular, vec!["big"])]
        {
            engine.send(Command::LoadLive(list));
            let streams = until(&mut rx, |e| match e {
                Event::Live { list: which, result } if which == list => Some(result.unwrap()),
                _ => None,
            })
            .await;
            let logins: Vec<_> = streams.iter().map(|s| s.login.as_str()).collect();
            assert_eq!(logins, expected);
            assert_eq!((streams[0].game.as_str(), streams[0].viewers), ("Chess", 12));
        }

        engine.send(Command::LoadMyStream);
        let mine = until(&mut rx, |e| match e {
            Event::MyStream(stream) => Some(stream.unwrap()),
            _ => None,
        })
        .await;
        assert_eq!((mine.title.as_str(), mine.category.name.as_str()), ("Mine", "Chess"));
        assert_eq!(mine.on_air.unwrap().viewers, 3);
        assert_eq!((mine.modes.slow, mine.modes.followers), (Some(30), Some(0)));
        assert!(!mine.modes.emotes);
        let votes = mine.votes.unwrap();
        assert_eq!((votes.len(), votes[0].kind, votes[0].total()), (1, VoteKind::Poll, 2));
        assert_eq!(mine.ads, Some(Ads { next_at: 1_700_000_000, length: 60, snoozes: 2 }));

        engine.send(Command::FindCategories("che ss".into()));
        let found = until(&mut rx, |e| match e {
            Event::Categories { found, .. } => Some(found),
            _ => None,
        })
        .await;
        assert_eq!(found, [Category { id: "7".into(), name: "Chess".into() }]);
        engine.send(Command::EditStream { title: Some("New".into()), category: None });
        until(&mut rx, |e| match e {
            Event::StreamEdited { result, .. } => result.ok(),
            _ => None,
        })
        .await;
        for (action, outcome) in [
            (ShowAction::Ad(30), Ok(("", 30, 480))),
            (ShowAction::SnoozeAd, Ok(("", 0, 0))),
            (ShowAction::Raid("eve".into()), Ok(("Eve", 0, 0))),
            (ShowAction::Raid("nobody".into()), Err("There is nobody called nobody")),
            (ShowAction::Shoutout("eve".into()), Err("Wait for the cooldown")),
            (
                ShowAction::CancelRaid,
                Err("Twitch is asking us to slow down. Try again in a moment"),
            ),
        ] {
            engine.send(Command::Show(action.clone()));
            let (which, result) = until(&mut rx, |e| match e {
                Event::Shown { action, result } => Some((action, result)),
                _ => None,
            })
            .await;
            assert_eq!(which, action);
            let result = result.map_err(|e| e.to_string());
            let result = result.as_ref().map(|s| (s.name.as_str(), s.seconds, s.again));
            assert_eq!(result.map_err(|e| e.as_str()), outcome);
        }
        let new = |kind| NewVote {
            kind,
            title: "Shoes?".into(),
            choices: vec!["Yes".into(), "No".into()],
            seconds: 60,
        };
        for (action, state) in [
            (ShowAction::StartVote(new(VoteKind::Poll)), Ok(VoteState::Open)),
            (ShowAction::EndVote { id: "p".into(), how: Ending::EndPoll }, Ok(VoteState::Over)),
            (ShowAction::StartVote(new(VoteKind::Prediction)), Err("The title is too long")),
            (
                ShowAction::EndVote { id: "q".into(), how: Ending::Won("b".into()) },
                Err("The title is too long"),
            ),
        ] {
            engine.send(Command::Show(action.clone()));
            let result = until(&mut rx, |e| match e {
                Event::Shown { action: a, result } if a == action => Some(result),
                _ => None,
            })
            .await;
            match (result, state) {
                (Ok(shown), Ok(state)) => assert_eq!(shown.vote.unwrap().state, state),
                (Err(error), Err(text)) => assert_eq!(error.to_string(), text),
                (result, _) => panic!("{action:?}: {result:?}"),
            }
        }
        engine.send(Command::AddMarker);
        let refused = until(&mut rx, |e| match e {
            Event::Marked(result) => Some(result.unwrap_err().to_string()),
            _ => None,
        })
        .await;
        assert_eq!(refused, "Turn on VODs first");
        assert_eq!(held.unwrap().reason, "aggression, level 2");
        assert_eq!(request.unwrap().channel.login, "ann");

        // The channel's own badge replaces Twitch's, whichever answer comes first. It can
        // also come before, between or after the messages.
        let badge = Badge("subscriber/12".into());
        let own_badge = Cell::new(false);
        let look = |e: &Event| {
            if let Event::Badges { channel, index } = e
                && channel == "ann"
            {
                own_badge.set(index.get(&badge).is_some_and(|art| art.title == "Frog Club"));
            }
        };
        engine.send(Command::SetChannels(BTreeSet::from(["ann".into()])));
        let messages = until(&mut rx, |e| {
            look(&e);
            match e {
                Event::Messages { messages, .. } => Some(messages),
                _ => None,
            }
        })
        .await;
        assert_eq!(messages.len(), 2, "messages arrive before the deletion that follows them");
        assert!(messages[0].highlight && !messages[1].highlight);
        until(&mut rx, |e| {
            look(&e);
            matches!(e, Event::MessageDeleted { message_id, .. } if message_id == "m2")
                .then_some(())
        })
        .await;
        until(&mut rx, |e| {
            look(&e);
            matches!(e, Event::UserCleared { seconds: Some(60), .. }).then_some(())
        })
        .await;
        if !own_badge.get() {
            until(&mut rx, |e| {
                look(&e);
                own_badge.get().then_some(())
            })
            .await;
        }

        // The mock hangs up; the engine must come back and say there is a gap.
        until(&mut rx, |e| matches!(e, Event::Connection { connected: false }).then_some(())).await;
        let gap = until(&mut rx, |e| match e {
            Event::Messages { mut messages, .. } => messages.pop()?.system,
            _ => None,
        })
        .await;
        assert!(gap.contains("missing"));

        let say = |text: &str| Command::Send {
            channel: "ann".into(),
            text: text.into(),
            reply_to: Some("m1".into()),
        };
        engine.send(say("hello"));
        engine.send(say("dropped"));
        let failure = until(&mut rx, |e| match e {
            Event::Failed { text, .. } => Some(text),
            _ => None,
        })
        .await;
        assert_eq!(
            failure,
            "Not yet. Only people who have followed for 1 day can write here. (followers_only_mode)"
        );

        let action =
            ModAction::Timeout { user_id: "9".into(), seconds: 600, reason: "spam".into() };
        engine.send(Command::Moderate {
            channel: "ann".into(),
            channel_id: None,
            action,
            label: "x".into(),
        });
        until(&mut rx, |e| matches!(e, Event::Done { .. }).then_some(())).await;

        let mode = ModAction::Mode(ChatMode::Slow(Some(30)));
        engine.send(Command::Moderate {
            channel: "ann".into(),
            channel_id: None,
            action: mode,
            label: "x".into(),
        });
        until(&mut rx, |e| matches!(e, Event::Done { .. }).then_some(())).await;

        engine.send(Command::Uptime("ann".into()));
        engine.send(Command::Clip("ann".into()));
        engine.send(Command::CheckLive(vec!["ann".into(), "not a name".into()]));
        let whisper =
            |to: &str| Command::Whisper { channel: "ann".into(), to: to.into(), text: "hi".into() };
        engine.send(whisper("eve"));
        engine.send(whisper("nobody"));
        let (mut left, mut failure) = (4, None);
        while left > 0 || failure.is_none() {
            until(&mut rx, |e| {
                match e {
                    Event::Uptime { since, .. } => {
                        assert_eq!(since.unwrap(), "2026-01-02T03:04:05Z");
                    }
                    Event::Clipped { url, .. } => assert_eq!(url, "https://clips.twitch.tv/x/edit"),
                    Event::OnAir { asked, streams } => {
                        assert_eq!((asked.len(), streams[0].login.as_str()), (2, "ann"));
                        assert_eq!(streams[0].since, "2026-01-02T03:04:05Z");
                    }
                    Event::Whispered { to, .. } => assert_eq!(to, "Eve"),
                    Event::Failed { text, .. } => {
                        failure = Some(text);
                        return Some(());
                    }
                    _ => return None,
                }
                left -= 1;
                Some(())
            })
            .await;
        }
        assert_eq!(failure.unwrap(), "There is nobody called nobody");

        // Opening a chat again brings back what was said, before anything new.
        engine.send(Command::SetChannels(BTreeSet::new()));
        engine.send(Command::SetChannels(BTreeSet::from(["ann".into()])));
        let old = until(&mut rx, |e| match e {
            Event::History { messages, .. } => Some(messages),
            Event::Messages { .. } => panic!("history comes first"),
            _ => None,
        })
        .await;
        let old: Vec<_> = old.iter().map(|(m, gone)| (m.id.as_str(), m.highlight, *gone)).collect();
        assert_eq!(old, [("m1", true, true), ("m2", false, true)]);

        engine.send(Command::SignOut);
        until(&mut rx, |e| matches!(e, Event::SignedOut { reason: None }).then_some(())).await;
        assert!(store.load().is_none());
        engine.send(say("signed out"));
        until(&mut rx, |e| {
            matches!(e, Event::Failed { text, .. } if text == "Sign in to do that").then_some(())
        })
        .await;
        // Goes on by itself after the sign-out.
        while !seen.lock().unwrap().iter().any(|(c, _)| c.contains("/oauth2/revoke")) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });

    let seen = seen.lock().unwrap().clone();
    let body = |call: &str| {
        &seen.iter().find(|(c, _)| c.contains(call)).unwrap_or_else(|| panic!("no {call}")).1
    };
    assert!(body("POST /oauth2/revoke").as_str().unwrap().ends_with("&token=good"));
    let sent = body("POST /helix/chat/messages");
    assert_eq!((&sent["broadcaster_id"], &sent["sender_id"]), (&json!("77"), &json!("1")));
    assert_eq!(sent["reply_parent_message_id"], "m1");
    let ban = body("POST /helix/moderation/bans?broadcaster_id=77&moderator_id=1");
    assert_eq!(ban["data"], json!({"user_id": "9", "duration": 600, "reason": "spam"}));
    let slow = body("PATCH /helix/chat/settings?broadcaster_id=77&moderator_id=1");
    assert_eq!(*slow, json!({"slow_mode": true, "slow_mode_wait_time": 30}));
    assert_eq!(body("POST /helix/whispers?from_user_id=1&to_user_id=9")["message"], "hi");
    assert!(!seen.iter().any(|(c, _)| c.contains("/public/")), "signed in, so Twitch is asked");
    let edit = body("PATCH /helix/channels?broadcaster_id=1");
    assert_eq!(*edit, json!({"title": "New"}), "the category stays as it is");
    let poll = body("POST /helix/polls");
    assert_eq!((&poll["choices"][1], &poll["duration"]), (&json!({"title": "No"}), &json!(60)));
    let guess = body("POST /helix/predictions");
    assert_eq!(
        (&guess["outcomes"][0], &guess["prediction_window"]),
        (&json!({"title": "Yes"}), &json!(60))
    );
    let paid = json!({"broadcaster_id": "1", "id": "q", "status": "RESOLVED",
                      "winning_outcome_id": "b"});
    assert_eq!(*body("PATCH /helix/predictions"), paid);
    // Four event types for my own channel and for ann, seven kinds of activity, seven for
    // polls and predictions, and one each for whispers, raids that go out and ad breaks.
    let asked: Vec<_> =
        seen.iter().filter(|(c, _)| c.contains("eventsub/subscriptions")).map(|(_, b)| b).collect();
    assert_eq!(asked.len(), 25);
    let raid = asked.iter().find(|b| b["type"] == "channel.raid").unwrap();
    assert_eq!(raid["condition"], json!({"to_broadcaster_user_id": "1"}));

    engine.flush_logs();
    let past = logs::activity(&paths.logs, "1").unwrap();
    assert_eq!(past.len(), 2, "sent twice, kept once");
    assert_eq!(past[0].what, What::Followed);
    assert!(logs::activity(&paths.logs, "2").unwrap().is_empty(), "someone else's channel");
    let logged =
        logs::search(&paths.logs, &logs::Query { limit: 10, ..Default::default() }).unwrap();
    assert_eq!(logged.len(), 2);
    assert!(logged.iter().all(|entry| entry.deleted), "both were removed by the timeout");
    drop(engine);
    std::fs::remove_dir_all(home).ok();
}

#[tokio::test]
async fn a_dead_connection_is_replaced_as_soon_as_it_is_checked() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    let url = ws_mock(move |n, mut ws| {
        let seen = seen.clone();
        async move {
            let mut checks = 0;
            while let Some(Ok(Ws::Text(text))) = ws.next().await {
                if text.starts_with("NICK") {
                    ws.send(Ws::text(":tmi 001 x :Welcome\r\n")).await.unwrap();
                } else if let Some(token) = text.strip_prefix("PING :").filter(|t| *t == "check") {
                    seen.lock().unwrap().push(n);
                    checks += 1;
                    // The first connection dies after one answer. What was sent
                    // before that can still arrive.
                    let line = if n == 0 && checks > 1 {
                        ":eve!e@e PRIVMSG #ann :late\r\n".into()
                    } else {
                        format!(":tmi PONG tmi :{token}\r\n")
                    };
                    ws.send(Ws::text(line)).await.unwrap();
                }
            }
        }
    })
    .await;
    let (_wanted, wanted) = tokio::sync::watch::channel(BTreeSet::from(["ann".to_owned()]));
    let check = Arc::new(tokio::sync::Notify::new());
    let (events, mut rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(irc::run(url, wanted, check.clone(), events));
    let mut next = async |within: u64| {
        timeout(Duration::from_millis(within), async {
            loop {
                match rx.recv().await.expect("still running") {
                    IrcEvent::Connected { .. } => return "connected",
                    IrcEvent::Disconnected => return "disconnected",
                    IrcEvent::Line(_) => {}
                }
            }
        })
        .await
        .unwrap_or("nothing")
    };
    assert_eq!(next(5000).await, "connected");
    check.notify_one();
    assert_eq!(next(3000).await, "nothing", "one that answers is kept");
    check.notify_one();
    assert_eq!(next(5000).await, "disconnected");
    assert_eq!(next(900).await, "connected", "without waiting first");
    assert_eq!(*asked.lock().unwrap(), [0, 0]);
}

#[test]
fn badges_have_pictures_without_signing_in() {
    let outside = tokio::runtime::Runtime::new().unwrap();
    let seen = Seen::default();
    let http = outside.block_on(http_mock(seen.clone()));
    let irc = outside.block_on(ws_mock(|_, mut ws| async move {
        while let Some(Ok(Ws::Text(text))) = ws.next().await {
            if text.starts_with("NICK") {
                ws.send(Ws::text(":tmi 001 x :Welcome\r\n")).await.unwrap();
            } else if text.starts_with("JOIN") {
                let rooms = "@room-id=77 :tmi ROOMSTATE #ann\r\n@room-id=5 :tmi ROOMSTATE #bob\r\n";
                ws.send(Ws::text(rooms)).await.unwrap();
            }
        }
    }));
    let ends = Endpoints {
        irc,
        helix: format!("{http}/helix"),
        id: format!("{http}/oauth2"),
        eventsub: "ws://127.0.0.1:1".into(),
        public_badges: format!("{http}/public"),
        ..Default::default()
    };
    let home = temp("public-badges");
    let store = Arc::new(InMemory::default());
    let (engine, mut rx) =
        Engine::start(Paths::under(&home), Settings::default(), ends, store).unwrap();
    engine.send(Command::SetChannels(BTreeSet::from(["ann".into(), "bob".into()])));
    let badge = Badge("subscriber/12".into());
    // Bob has none of his own, so Twitch's shared one stays.
    let mut missing = vec![("ann", "Public Frog"), ("bob", "Subscriber")];
    outside.block_on(async {
        while !missing.is_empty() {
            let (channel, title) = until(&mut rx, |e| match e {
                Event::Badges { channel, index } => {
                    Some((channel, index.get(&badge)?.title.clone()))
                }
                Event::ChannelProblem { text, .. } if text.contains("badges") => panic!("{text}"),
                _ => None,
            })
            .await;
            missing.retain(|m| *m != (channel.as_str(), title.as_str()));
        }
    });
    assert!(!seen.lock().unwrap().iter().any(|(c, _)| c.contains("/helix/")));
    drop(engine);
    std::fs::remove_dir_all(home).ok();
}

#[test]
fn a_saved_sign_in_can_be_tried_again() {
    let outside = tokio::runtime::Runtime::new().unwrap();
    // Nothing answers there yet, as without a network.
    let address = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let home = temp("resume");
    let nowhere = "ws://127.0.0.1:1".to_owned();
    let ends = Endpoints {
        irc: nowhere.clone(),
        eventsub: nowhere,
        helix: format!("http://{address}/helix"),
        id: format!("http://{address}/oauth2"),
        public_badges: format!("http://{address}/public"),
        ..Default::default()
    };
    let saved = Tokens { access: "good".into(), refresh: "once".into() };
    let store = Arc::new(InMemory::with(saved.clone()));
    let (engine, mut rx) =
        Engine::start(Paths::under(&home), Settings::default(), ends, store.clone()).unwrap();
    outside.block_on(async {
        let failed = |e| matches!(e, Event::SignedOut { reason: Some(_) }).then_some(());
        until(&mut rx, failed).await;
        assert_eq!(store.load(), Some(saved));

        http_mock_at(&address.to_string(), Seen::default()).await;
        engine.send(Command::ResumeSignIn);
        let signed_in = |e| match e {
            Event::SignedIn(account) => Some(account.login),
            _ => None,
        };
        assert_eq!(until(&mut rx, signed_in).await, "me");
    });
    drop(engine);
    std::fs::remove_dir_all(home).ok();
}

#[tokio::test]
async fn sign_in_only_accepts_the_answer_to_its_own_request() {
    #[cfg(not(target_os = "ios"))]
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let seen = Seen::default();
    let base = http_mock(seen.clone()).await;
    let ends = Endpoints { id: format!("{base}/oauth2"), ..Default::default() };
    let http = chat_core::http_client();

    let sign_in = SignIn::start(&ends, "cid", &["a", "b"], 0).await.unwrap();
    let url = reqwest::Url::parse(&sign_in.url).unwrap();
    let get = |key: &str| url.query_pairs().find(|(k, _)| k == key).unwrap().1.into_owned();
    assert_eq!((get("scope").as_str(), get("code_challenge_method").as_str()), ("a b", "S256"));
    let (redirect, state) = (get("redirect_uri").replace("localhost", "127.0.0.1"), get("state"));

    let ends2 = ends.clone();
    let http2 = http.clone();
    let waiting = tokio::spawn(async move { sign_in.finish(&http2, &ends2, "cid").await });
    let forged = http.get(format!("{redirect}/?code=evil&state=wrong")).send().await.unwrap();
    assert_eq!(forged.status(), 404);
    let page = http.get(format!("{redirect}/?code=the-code&state={state}")).send().await.unwrap();
    assert!(page.text().await.unwrap().contains("Signed in"));
    let tokens = waiting.await.unwrap().unwrap();
    assert_eq!(tokens.access, "good");

    let form = seen.lock().unwrap()[0].1.as_str().unwrap().to_owned();
    assert!(form.contains("code_verifier=") && !form.contains("secret") && !form.contains("evil"));

    // Expired for good: a clear message, not a loop.
    let store = Arc::new(InMemory::default());
    let dead = Tokens { access: "old".into(), refresh: "used".into() };
    let error = Session::open(http.clone(), ends.clone(), "cid".into(), dead, store.clone())
        .await
        .err()
        .unwrap();
    assert!(format!("{error}").contains("sign in again"));

    // A token that expires mid-session is renewed once and the call repeated.
    let session = Session::open(http.clone(), ends, "cid".into(), tokens, store).await.unwrap();
    let helix = Helix::new(http, format!("{base}/helix"), Arc::new(session));
    assert_eq!(helix.moderated_channels().await.unwrap().len(), 2);
}

#[tokio::test]
async fn a_new_moderator_is_noticed_without_reconnecting() {
    let seen = Seen::default();
    let base = http_mock(seen.clone()).await;
    let socket = ws_mock(|_, mut ws| async move {
        let welcome = json!({"metadata": {"message_type": "session_welcome"},
                             "payload": {"session": {"id": "s1"}}});
        ws.send(Ws::text(welcome.to_string())).await.unwrap();
        while ws.next().await.is_some() {}
    });
    let socket = socket.await;
    let ends = Endpoints { id: format!("{base}/oauth2"), ..Default::default() };
    let tokens = Tokens { access: "good".into(), refresh: "next".into() };
    let store = Arc::new(InMemory::with(tokens.clone()));
    let http = reqwest::Client::new();
    let session = Session::open(http.clone(), ends, "cid".into(), tokens, store).await.unwrap();
    let helix = Helix::new(http, format!("{base}/changing/helix"), Arc::new(session));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let running = tokio::spawn(eventsub::run(socket, helix, Duration::from_millis(50), tx));

    let mut lists = Vec::new();
    timeout(Duration::from_secs(10), async {
        while lists.len() < 3 {
            let (first, channels) = match rx.recv().await.unwrap() {
                ModEvent::Reset { channels } => (true, channels),
                ModEvent::Moderates { channels } => (false, channels),
                ModEvent::Problem(text) => panic!("{text}"),
                _ => continue,
            };
            lists.push((first, channels.into_iter().map(|c| c.login).collect::<Vec<_>>()));
        }
    })
    .await
    .unwrap();
    let list = |logins: &[&str]| logins.iter().map(|l| l.to_string()).collect::<Vec<_>>();
    let expected = [
        (true, list(&["me", "ann"])),
        (false, list(&["me", "bob", "ann"])),
        (false, list(&["me", "bob"])),
    ];
    assert_eq!(lists, expected, "said only when it changes");
    let held = |id: &str| {
        let seen = seen.lock().unwrap();
        let about = |b: &Value| {
            b["type"] == "automod.message.hold" && b["condition"]["broadcaster_user_id"] == id
        };
        seen.iter().filter(|(_, body)| about(body)).count()
    };
    assert_eq!([held("1"), held("id-ann"), held("id-bob")], [1, 1, 1], "each asked for once");
    running.abort();
}
