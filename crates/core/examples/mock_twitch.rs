//! A busy fake Twitch on this computer, for trying sending and mod tools:
//!   cargo run --example mock_twitch -- 7788 3     (port, messages per second)
//!   CHAT_MOCK=7788 CHAT_HOME=/tmp/chat cargo run -p app
//! With CHAT_RELEASE=<path to a HubbubSetup-x.y.z.exe> it also offers that as an
//! update, and prints the CHAT_UPDATE_KEY that a debug build needs to accept it.

use chat_core::sim::Rng;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::broadcast,
    time::{interval, sleep},
};
use tokio_tungstenite::tungstenite::Message as Ws;

/// Emotes are real ones, so pictures load from the providers.
const LINES: [&str; 17] = [
    "that was so clean Kappa",
    "KEKW KEKW KEKW",
    "@me did you see that play?",
    "catJAM catJAM catJAM",
    "anyone know the song name?",
    "GG well played everyone",
    "first time here, love the stream",
    "no way he survives that monkaS",
    "chat is this real",
    "https://example.com/clip/123 look at this",
    "LULW he actually did it",
    "can we get some hype in the chat? let's go, let's go, let's go, this is the last round!",
    "åh vad roligt, hej från Sverige",
    "PepeLaugh he doesn't know",
    "Kappa ffzW PepeLaugh ffzX PepeLaugh ffzY PepeLaugh ffzCursed",
    "PepeLaugh ffzHyper PepeLaugh ffzRainbow PepeLaugh ffzBounce PepeLaugh ffzJam catJAM ffzW ffzRainbow",
    "PepeLaugh ffzSlide PepeLaugh ffzLeave PepeLaugh ffzArrive PepeLaugh ffzSpin catJAM ffzSpin PepeLaugh",
];
/// FFZ lets this one use all of its effects, so it writes all lines with them.
const BOT: usize = 12;
const PEOPLE: [&str; 13] = [
    "NightOwl",
    "pixel_pia",
    "MrBiscuit",
    "sannaplays",
    "TurboToast",
    "quietfox",
    "Lagspike",
    "mod_maja",
    "ByteBard",
    "vip_viktor",
    "GrumpyCat99",
    "ZeroPing",
    "Nightbot",
];

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let port: u16 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(7788);
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    println!("mock Twitch on 127.0.0.1:{port}");
    if let Some(release) = release() {
        println!("CHAT_UPDATE_KEY={}", release.key);
    }
    let (chat, _) = broadcast::channel::<String>(4096);
    let chat = Arc::new(chat);
    loop {
        let (stream, _) = listener.accept().await?;
        let chat = chat.clone();
        tokio::spawn(async move {
            let mut head = [0; 2048];
            let n = stream.peek(&mut head).await.unwrap_or(0);
            let head = String::from_utf8_lossy(&head[..n]).to_string();
            if head.starts_with("GET /irc") {
                irc(stream, chat).await;
            } else if head.starts_with("GET /eventsub") {
                eventsub(stream).await;
            } else {
                http(stream, chat).await;
            }
        });
    }
}

struct Release {
    name: String,
    version: String,
    key: String,
    signature: String,
    installer: Vec<u8>,
}

fn release() -> Option<&'static Release> {
    static RELEASE: std::sync::OnceLock<Option<Release>> = std::sync::OnceLock::new();
    let make = || {
        let path = std::path::PathBuf::from(std::env::var_os("CHAT_RELEASE")?);
        let name = path.file_name()?.to_str()?.to_owned();
        let version = name.strip_prefix("HubbubSetup-")?.strip_suffix(".exe")?.to_owned();
        let installer = std::fs::read(&path).ok()?;
        let pair = minisign::KeyPair::generate_unencrypted_keypair(Default::default()).ok()?;
        let text = format!("hubbub {version}");
        let signature =
            minisign::sign(Some(&pair.pk), &pair.sk, &installer[..], Some(&text), None).ok()?;
        let key = pair.pk.to_base64();
        Some(Release { name, version, key, signature: signature.into_string(), installer })
    };
    RELEASE.get_or_init(make).as_ref()
}

/// What notes on GitHub look like.
const NOTES: &str = "**New**
- **Drag chats where you want them.** Drag a tab into another to split it, or drag it out into a window of its own.
- **Emote effects**, such as `ffzW` and `ffzX`.

**Fixed**
- Polls no longer lose what you wrote. See [the page of 0.5.0](https://example.com/0.5.0).
";

/// GitHub's part of an update: what the newest release is, and its files.
async fn update(call: &str, stream: &mut TcpStream) {
    let path = call.split_whitespace().nth(1).unwrap_or_default();
    let body = release().and_then(|r| {
        let port = std::env::args().nth(1).unwrap_or("7788".into());
        let asset = |name: &str| {
            let url = format!("http://127.0.0.1:{port}/releases/file/{name}");
            json!({"name": name, "browser_download_url": url})
        };
        let signature = format!("{}.minisig", r.name);
        match path.rsplit('/').next()? {
            "latest" => Some(
                json!({
                    "tag_name": format!("v{}", r.version),
                    "html_url": "https://example.com/release",
                    "body": NOTES,
                    "assets": [asset(&r.name), asset(&signature)],
                })
                .to_string()
                .into_bytes(),
            ),
            name if name == r.name => Some(r.installer.clone()),
            name if name == signature => Some(r.signature.clone().into_bytes()),
            _ => None,
        }
    });
    let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
    let body = body.unwrap_or_default();
    let head =
        format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all(head.as_bytes()).await.ok();
    stream.write_all(&body).await.ok();
}

fn chat_line(channel: &str, id: u64, who: usize, text: &str) -> String {
    let name = PEOPLE[who];
    let badges = match who {
        7 => "moderator/1",
        9 => "vip/1",
        n if n % 3 == 0 => "subscriber/6",
        _ => "",
    };
    let emotes = text.find("Kappa").map(|at| format!("25:{at}-{}", at + 4)).unwrap_or_default();
    let login = name.to_lowercase();
    format!(
        "@badges={badges};color=;display-name={name};emotes={emotes};id={channel}-{id};\
         tmi-sent-ts={};user-id={} :{login}!{login}@x PRIVMSG #{channel} :{text}\r\n",
        chat_core::now_ms(),
        100 + who
    )
}

async fn irc(stream: TcpStream, chat: Arc<broadcast::Sender<String>>) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else { return };
    let mut sent = chat.subscribe();
    let mut channels: Vec<String> = Vec::new();
    let mut rng = Rng::new(chat_core::now_ms() as u64);
    let mut id = 0;
    let rate: u64 = std::env::args().nth(2).and_then(|a| a.parse().ok()).unwrap_or(3);
    let mut tick = interval(Duration::from_micros(1_000_000 / rate.max(1)));
    loop {
        tokio::select! {
            frame = ws.next() => {
                let Some(Ok(frame)) = frame else { return };
                let Ws::Text(text) = frame else { continue };
                if text.starts_with("NICK") {
                    ws.send(Ws::text(":tmi 001 x :hi\r\n")).await.ok();
                } else if let Some(list) = text.strip_prefix("JOIN ") {
                    for name in list.split(',').map(|c| c.trim_start_matches('#').to_owned()) {
                        // A real channel ID, so third-party emotes load.
                        ws.send(Ws::text(format!("@room-id=71092938 :tmi ROOMSTATE #{name}\r\n"))).await.ok();
                        channels.push(name);
                    }
                } else if let Some(token) = text.strip_prefix("PING :") {
                    ws.send(Ws::text(format!(":tmi PONG tmi :{token}\r\n"))).await.ok();
                } else if let Some(list) = text.strip_prefix("PART #") {
                    channels.retain(|c| c != list.trim());
                }
            }
            Ok(line) = sent.recv() => { ws.send(Ws::text(line)).await.ok(); }
            _ = tick.tick() => {
                if channels.is_empty() { continue }
                id += 1;
                let channel = channels[rng.below(channels.len())].clone();
                let text = LINES[rng.below(LINES.len())];
                let who = if text.contains("ffz") { BOT } else { rng.below(BOT) };
                let line = chat_line(&channel, id, who, text);
                ws.send(Ws::text(line)).await.ok();
            }
        }
    }
}

async fn eventsub(stream: TcpStream) {
    let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else { return };
    let frame = |kind: &str, payload: Value| {
        Ws::text(json!({"metadata": {"message_type": kind}, "payload": payload}).to_string())
    };
    let who = |n: usize, more: Value| {
        let mut event = json!({"user_id": format!("{}", 100 + n), "user_name": PEOPLE[n],
                               "user_login": PEOPLE[n].to_lowercase()});
        event.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        event
    };
    // What people do for the user's own channel, one every few seconds.
    let feed = [
        ("channel.follow", who(1, json!({}))),
        ("channel.subscribe", who(3, json!({"tier": "1000", "is_gift": false}))),
        (
            "channel.cheer",
            who(9, json!({"bits": 500, "message": "Cheer500 what a run, well played!"})),
        ),
        ("channel.subscription.gift", who(6, json!({"tier": "1000", "total": 5}))),
        (
            "channel.raid",
            json!({"from_broadcaster_user_id": "ann", "from_broadcaster_user_login": "ann",
                   "from_broadcaster_user_name": "ann", "viewers": 1843}),
        ),
        (
            "channel.channel_points_custom_reward_redemption.add",
            who(
                10,
                json!({"user_input": "Play something from the nineties",
                           "reward": {"title": "Pick the next song", "cost": 2000}}),
            ),
        ),
        (
            "channel.subscription.message",
            who(
                4,
                json!({"tier": "2000", "cumulative_months": 15,
                          "message": {"text": "Fifteen months already!"}}),
            ),
        ),
        ("channel.cheer", json!({"is_anonymous": true, "bits": 100, "message": "Cheer100"})),
    ];
    let session = json!({"session": {"id": "s", "keepalive_timeout_seconds": 10}});
    ws.send(frame("session_welcome", session)).await.ok();
    sleep(Duration::from_secs(1)).await;
    let event = json!({"from_user_id": "101", "from_user_login": "pixel_pia",
                       "from_user_name": "pixel_pia", "whisper": {"text": "psst, are you there?"}});
    let whisper = json!({"subscription": {"type": "user.whisper.message"}, "event": event});
    ws.send(frame("notification", whisper)).await.ok();
    let held = [
        ("ann", "you are all so bad at this, uninstall", "aggression", 2),
        ("me", "buy cheap followers at my site", "spam", 3),
        ("ann", "what the f*** was that", "profanity", 1),
    ];
    for (i, (channel, text, category, level)) in held.into_iter().enumerate() {
        let event = json!({
            "broadcaster_user_id": channel, "broadcaster_user_login": channel,
            "message_id": format!("held-{i}"), "user_id": format!("{}", 100 + i),
            "user_login": PEOPLE[i].to_lowercase(), "user_name": PEOPLE[i], "reason": "automod",
            "message": {"text": text}, "automod": {"category": category, "level": level}
        });
        let payload = json!({"subscription": {"type": "automod.message.hold"}, "event": event});
        ws.send(frame("notification", payload)).await.ok();
    }
    for (n, (kind, event)) in feed.into_iter().enumerate() {
        sleep(Duration::from_secs(1)).await;
        let id = format!("activity-{}-{n}", chat_core::now_ms());
        let message = json!({
            "metadata": {"message_type": "notification", "message_id": id},
            "payload": {"subscription": {"type": kind}, "event": event}
        });
        ws.send(Ws::text(message.to_string())).await.ok();
    }
    loop {
        sleep(Duration::from_secs(8)).await;
        if ws.send(frame("session_keepalive", json!({}))).await.is_err() {
            return;
        }
    }
}

async fn http(mut stream: TcpStream, chat: Arc<broadcast::Sender<String>>) {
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
            .find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok())
            .unwrap_or(0);
        if body.len() >= length {
            break (head.to_owned(), body.to_owned());
        }
    };
    let call = head.lines().next().unwrap_or_default().to_owned();
    if !call.contains("/validate") {
        println!("{call} {body}");
    }
    let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let mut data = json!([]);
    let mut answer = None;
    if call.contains("/releases/") {
        return update(&call, &mut stream).await;
    }
    if call.contains("/oauth2/authorize") {
        // The approval page: a button that goes back to the app.
        let address = call.split_whitespace().nth(1).unwrap_or_default();
        let url = reqwest::Url::parse(&format!("http://localhost{address}")).unwrap();
        let get = |key: &str| {
            url.query_pairs()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default()
        };
        let page = format!(
            "<!doctype html><title>Approve</title><body style='background:white;color:black;font:20px system-ui;margin:4em'>\
             <p>Stand-in for Twitch's approval page.<p><a id=yes href='{}/?code=good&state={}'>\
             Authorize</a><script>setTimeout(() => document.getElementById('yes').click(), 4000)\
             </script>",
            get("redirect_uri"),
            get("state")
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{page}",
            page.len()
        );
        stream.write_all(response.as_bytes()).await.ok();
        return;
    }
    if call.contains("/oauth2/token") {
        answer = Some(json!({"access_token": "good", "refresh_token": "once"}));
    } else if call.contains("/oauth2/validate") {
        let scopes = chat_core::auth::Tools { moderator: true, streamer: true }.scopes();
        answer = Some(json!({"login": "me", "user_id": "me", "scopes": scopes}));
    } else if call.contains("/chat/badges/global") {
        let badge = |set: &str, id: &str, title: &str, picture: &str| {
            let url = |size| format!("https://static-cdn.jtvnw.net/badges/v1/{picture}/{size}");
            json!({"set_id": set, "versions": [
                {"id": id, "title": title, "image_url_2x": url(2), "image_url_4x": url(3)}]})
        };
        data = json!([
            badge("moderator", "1", "Moderator", "3267646d-33f0-4b17-b3df-f923a41db1d0"),
            badge("vip", "1", "VIP", "b817aba4-fad8-49e2-b88a-7cc744dfa6ec"),
            badge("subscriber", "6", "Subscriber", "5d9f2208-5dd8-11e7-8513-2ff4adfae661"),
            badge("broadcaster", "1", "Broadcaster", "5527c58c-fb7d-422d-b71b-f309dcb85cc1"),
        ]);
    } else if call.contains("/channels?broadcaster_id=me") && call.starts_with("GET") {
        data = json!([{"title": "Building a chat app, day 3", "game_id": "1469308723",
                       "game_name": "Software and Game Development"}]);
    } else if call.contains("/chat/settings") && call.starts_with("GET") {
        data = json!([{"slow_mode": true, "slow_mode_wait_time": 30, "follower_mode": false}]);
    } else if call.contains("/streams?user_id=me") {
        let since = chrono::Utc::now() - chrono::Duration::minutes(83);
        data = json!([{"viewer_count": 212, "started_at": since.to_rfc3339()}]);
    } else if call.starts_with("GET") && call.contains("/channels/ads") {
        let now = chat_core::now_ms() / 1000;
        data = json!([{"next_ad_at": now + 740, "duration": 60, "snooze_count": 3}]);
    } else if call.contains("/channels/commercial") {
        data = json!([{"length": body["length"], "message": "", "retry_after": 480}]);
    } else if call.contains("/helix/polls") || call.contains("/helix/predictions") {
        data = votes(&call, &body);
    } else if call.contains("/streams/markers") {
        data = json!([{"position_seconds": 4990}]);
    } else if call.contains("/search/categories") {
        let query = call.split("query=").nth(1).and_then(|s| s.split([' ', '&']).next());
        let query = query.unwrap_or_default().to_lowercase();
        let known =
            ["Chess", "Factorio", "Just Chatting", "Celeste", "Software and Game Development"];
        let found = known.iter().enumerate().filter(|(_, n)| n.to_lowercase().contains(&query));
        data = found.map(|(id, name)| json!({"id": format!("{id}"), "name": name})).collect();
    } else if call.contains("/chat/emotes/user?") {
        let emote = |(id, name, kind, owner): &(&str, &str, &str, &str)| json!({"id": id, "name": name, "emote_type": kind, "owner_id": owner});
        // Real pictures, whoever they are said to come from.
        let mut list = vec![
            ("25", "Kappa", "globals", "0"),
            ("425618", "LUL", "globals", "0"),
            ("354", "4Head", "globals", "0"),
            ("86", "BibleThump", "globals", "0"),
            ("41", "nightKreygasm", "subscriptions", "201"),
            ("88", "nightPog", "subscriptions", "201"),
            ("245", "nightSleeper", "bitstier", "201"),
            ("28", "sannaMrDestructoid", "subscriptions", "202"),
            ("30259", "sannaHey", "subscriptions", "202"),
        ];
        if call.contains("broadcaster_id=") {
            list.push(("1902", "annKeepo", "follower", "ann"));
        }
        data = list.iter().map(emote).collect();
    } else if call.contains("/users?id=20") {
        data = json!([{"id": "201", "display_name": "NightOwl"},
                      {"id": "202", "display_name": "sannaplays"}]);
    } else if call.contains("/users?id=me") {
        data = json!([{"id": "me", "broadcaster_type": "affiliate"}]);
    } else if call.contains("/streams") {
        let stream = |login: &str, game: &str, title: &str, viewers: u64| {
            // Any real picture will do.
            let art = if game == "Chess" { "743" } else { "509658" };
            let preview =
                format!("https://static-cdn.jtvnw.net/ttv-boxart/{art}-{{width}}x{{height}}.jpg");
            json!({"user_login": login, "user_name": login, "game_name": game, "title": title,
                   "viewer_count": viewers, "thumbnail_url": preview})
        };
        // Everyone else goes live a while after the start.
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let late = START.get_or_init(std::time::Instant::now).elapsed().as_secs() > 30;
        data = if call.contains("user_login=") {
            let address = call.split_whitespace().nth(1).unwrap_or_default();
            address
                .split(['?', '&'])
                .filter_map(|part| part.strip_prefix("user_login="))
                .filter(|login| late || matches!(*login, "ann" | "bob"))
                .map(|login| {
                    let mut live = stream(login, "Factorio", "The factory must grow", 1843);
                    live["started_at"] = "2026-01-01T00:00:00Z".into();
                    live
                })
                .collect()
        } else if call.contains("/streams/followed") {
            json!([
                stream("ann", "Factorio", "The factory must grow, day 12", 1843),
                stream("bob", "Just Chatting", "Morgonkaffe och åsikter", 212)
            ])
        } else {
            (1..=100)
                .map(|n| {
                    stream(
                        &format!("big{n}"),
                        "Chess",
                        "A very long title that says a lot about what is going on today",
                        200_000 / n,
                    )
                })
                .collect()
        };
    } else if call.contains("/users?login=") {
        let login = call.split("login=").nth(1).and_then(|s| s.split([' ', '&']).next());
        let picture = "https://static-cdn.jtvnw.net/ttv-boxart/743-144x144.jpg";
        data = json!([{"id": "101", "display_name": login, "profile_image_url": picture,
                       "created_at": "2019-03-03T10:00:00Z"}]);
    } else if call.contains("/channels/followers?") && call.contains("user_id=") {
        data = json!([{"user_id": "101", "followed_at": "2024-06-01T10:00:00Z"}]);
    } else if call.starts_with("POST") && call.contains("/clips") {
        data = json!([{"id": "x", "edit_url": "https://example.com/clip"}]);
    } else if call.contains("/moderation/channels") {
        data = json!([{"broadcaster_id": "ann", "broadcaster_login": "ann"},
                      {"broadcaster_id": "bob", "broadcaster_login": "bob"}]);
    } else if call.starts_with("GET") && call.contains("unban_requests") && call.contains("=ann") {
        data = json!([{"id": "u1", "user_id": "105", "user_login": "quietfox",
                       "user_name": "quietfox", "text": "I'm sorry about yesterday, can I come back?"}]);
    } else if call.starts_with("POST") && call.contains("/chat/messages") {
        let text = body["message"].as_str().unwrap_or_default();
        let now = chat_core::now_ms();
        for channel in ["ann", "bob", "me"] {
            let line = format!(
                "@badges=moderator/1;color=#8FB8FF;display-name=me;id=own-{now}-{channel};\
                 tmi-sent-ts={now};user-id=me :me!me@x PRIVMSG #{channel} :{text}\r\n"
            );
            chat.send(line).ok();
        }
        data = json!([{"is_sent": true}]);
    } else if call.starts_with("POST") && call.contains("/moderation/bans") {
        let user = &body["data"];
        let id = user["user_id"].as_str().unwrap_or_default();
        let login = id
            .parse::<usize>()
            .ok()
            .and_then(|n| PEOPLE.get(n.checked_sub(100)?))
            .map_or(id.to_owned(), |n| n.to_lowercase());
        let duration =
            user["duration"].as_u64().map(|d| format!("ban-duration={d};")).unwrap_or_default();
        for channel in ["ann", "bob", "me"] {
            let line =
                format!("@{duration}target-user-id={id} :tmi CLEARCHAT #{channel} :{login}\r\n");
            chat.send(line).ok();
        }
    } else if call.starts_with("DELETE") && call.contains("/moderation/chat") {
        let id =
            call.split("message_id=").nth(1).and_then(|s| s.split([' ', '&']).next()).unwrap_or("");
        for channel in ["ann", "bob", "me"] {
            chat.send(format!("@target-msg-id={id} :tmi CLEARMSG #{channel} :x\r\n")).ok();
        }
    }
    let answer = answer.unwrap_or(json!({"data": data})).to_string();
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
        answer.len()
    );
    stream.write_all(response.as_bytes()).await.ok();
}

/// Keeps one poll and one prediction, which gain a bit every time they are
/// looked at.
fn votes(call: &str, body: &Value) -> Value {
    use std::sync::Mutex;
    static NOW: Mutex<[Value; 2]> = Mutex::new([Value::Null, Value::Null]);
    let poll = call.contains("/polls");
    let mut now = NOW.lock().unwrap();
    let vote = &mut now[usize::from(!poll)];
    let list = if poll { "choices" } else { "outcomes" };
    if call.starts_with("POST") {
        *vote = body.clone();
        let since = chrono::Utc::now();
        vote["id"] = since.timestamp_millis().to_string().into();
        vote["status"] = "ACTIVE".into();
        vote[if poll { "started_at" } else { "created_at" }] = since.to_rfc3339().into();
        for (ix, choice) in vote[list].as_array_mut().into_iter().flatten().enumerate() {
            choice["id"] = format!("{ix}").into();
        }
    } else if call.starts_with("PATCH") {
        vote["status"] = body["status"].clone();
        vote["winning_outcome_id"] = body["winning_outcome_id"].clone();
    } else if vote["status"] == "ACTIVE" {
        for (ix, choice) in vote[list].as_array_mut().into_iter().flatten().enumerate() {
            let more = |key: &str, by: usize| {
                json!(choice[key].as_u64().unwrap_or_default() + (by * (7 + ix * 5)) as u64)
            };
            let (votes, users, points) =
                (more("votes", 1), more("users", 1), more("channel_points", 130));
            choice["votes"] = votes;
            choice["users"] = users;
            choice["channel_points"] = points;
        }
    }
    if vote.is_null() { json!([]) } else { json!([vote]) }
}
