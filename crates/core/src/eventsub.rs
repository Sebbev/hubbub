//! Live moderation events (AutoMod holds and unban requests) for every channel
//! the user moderates, whispers, and what people do for the user's own channel.

use crate::{
    activity::{self, Activity},
    auth::WHISPERS,
    helix::{Channel, Helix, UnbanRequest, unban_request},
    message::User,
    vote::Vote,
};
use anyhow::{Result, bail};
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
    time::{sleep, timeout},
};
use tokio_tungstenite::tungstenite::Message as Ws;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub message_id: String,
    pub channel: Channel,
    pub user_id: String,
    pub login: String,
    pub name: String,
    pub text: String,
    /// Why it was held, e.g. "aggression, level 1".
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModEvent {
    /// (Re)connected; the queue is about to be filled from scratch.
    Reset {
        channels: Vec<Channel>,
    },
    /// The user became a moderator somewhere, or no longer is one.
    Moderates {
        channels: Vec<Channel>,
    },
    Held(Held),
    HeldResolved {
        message_id: String,
    },
    UnbanRequested(UnbanRequest),
    UnbanResolved {
        request_id: String,
    },
    Whisper {
        from: User,
        text: String,
    },
    Problem(String),
    Activity(Activity),
    /// The user's raid went out.
    RaidSent {
        to: String,
        viewers: u64,
    },
    /// A poll or prediction of the user's own started or changed.
    Vote(Vote),
    /// Viewers of the user's channel see ads for this many seconds.
    AdBreak {
        seconds: u32,
    },
    /// Whether new activity comes in; if not, why.
    Feed(std::result::Result<(), String>),
}

const SUBSCRIPTIONS: [(&str, &str); 4] = [
    ("automod.message.hold", "2"),
    ("automod.message.update", "2"),
    ("channel.unban_request.create", "1"),
    ("channel.unban_request.resolve", "1"),
];
/// About the user's own channel. The last ones need Affiliate or Partner.
const FEED: [(&str, &str, bool); 7] = [
    ("channel.follow", "2", false),
    ("channel.raid", "1", false),
    ("channel.subscribe", "1", true),
    ("channel.subscription.message", "1", true),
    ("channel.subscription.gift", "1", true),
    ("channel.cheer", "1", true),
    ("channel.channel_points_custom_reward_redemption.add", "1", true),
];
const VOTES: [&str; 7] = [
    "channel.poll.begin",
    "channel.poll.progress",
    "channel.poll.end",
    "channel.prediction.begin",
    "channel.prediction.progress",
    "channel.prediction.lock",
    "channel.prediction.end",
];
/// Twitch allows 300 subscriptions per connection. One each is for whispers,
/// raids that go out and ad breaks.
pub const MAX_CHANNELS: usize = (297 - FEED.len() - VOTES.len()) / SUBSCRIPTIONS.len();

/// How often to ask where the user moderates. Twitch only tells the streamer
/// when someone becomes a moderator.
pub const RECHECK: Duration = Duration::from_secs(30);

pub async fn run(
    url: String,
    helix: Helix,
    recheck: Duration,
    events: mpsc::UnboundedSender<ModEvent>,
) {
    let mut backoff = Duration::from_secs(2);
    while !events.is_closed() {
        let started = tokio::time::Instant::now();
        if let Err(error) = session(&url, &helix, recheck, &events).await {
            let _ = events.send(ModEvent::Problem(format!("Mod queue disconnected: {error:#}")));
            if helix.session.account.can_stream() {
                let text = format!("Disconnected, so activity may be missing: {error:#}");
                let _ = events.send(ModEvent::Feed(Err(text)));
            }
        }
        if started.elapsed() > Duration::from_secs(60) {
            backoff = Duration::from_secs(2);
        }
        sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(120));
    }
}

async fn session(
    url: &str,
    helix: &Helix,
    recheck: Duration,
    events: &mpsc::UnboundedSender<ModEvent>,
) -> Result<()> {
    let (mut socket, _) = tokio_tungstenite::connect_async(url).await?;
    let mut quiet_limit = Duration::from_secs(30);
    let (session_id, id) = watch::channel(String::new());
    // Stops with this connection.
    let mut background = JoinSet::new();
    loop {
        let Some(frame) = timeout(quiet_limit, socket.next()).await? else {
            bail!("closed by Twitch")
        };
        let text = match frame? {
            Ws::Text(text) => text,
            Ws::Close(_) => bail!("closed by Twitch"),
            _ => continue,
        };
        let json: Value = serde_json::from_str(&text)?;
        let payload = &json["payload"];
        match json["metadata"]["message_type"].as_str().unwrap_or_default() {
            "session_welcome" => {
                let keepalive =
                    payload["session"]["keepalive_timeout_seconds"].as_u64().unwrap_or(10);
                quiet_limit = Duration::from_secs(keepalive + 10);
                let new = payload["session"]["id"].as_str().unwrap_or_default().to_owned();
                // After a reconnect message the old subscriptions carry over.
                if session_id.send_replace(new).is_empty() {
                    let (helix, id, events) = (helix.clone(), id.clone(), events.clone());
                    // In the background, so keepalives are still read meanwhile.
                    background.spawn(async move {
                        // Only fails when nobody listens any more.
                        let _ = subscribe_all(&helix, id, recheck, &events).await;
                    });
                }
            }
            "session_reconnect" => {
                let Some(url) = payload["session"]["reconnect_url"].as_str() else {
                    bail!("asked to reconnect")
                };
                socket = tokio_tungstenite::connect_async(url).await?.0;
            }
            "notification" => {
                if let Some(event) = parse(&json) {
                    events.send(event)?;
                }
            }
            "revocation" => bail!("Twitch withdrew access"),
            _ => {}
        }
    }
}

async fn subscribe_all(
    helix: &Helix,
    session_id: watch::Receiver<String>,
    recheck: Duration,
    events: &mpsc::UnboundedSender<ModEvent>,
) -> Result<()> {
    let id = || session_id.borrow().clone();
    let account = &helix.session.account;
    let me = json!({"user_id": account.id});
    if account.can(WHISPERS)
        && let Err(error) = helix.subscribe(&id(), "user.whisper.message", "1", me).await
    {
        events.send(ModEvent::Problem(format!("No whispers: {error:#}")))?;
    }
    if account.can_stream() {
        events.send(ModEvent::Feed(follow_own(helix, &id()).await))?;
    }
    if !account.can_moderate() {
        return Ok(());
    }
    // What was heard last, and which of those the queue covers.
    let mut known: Option<Vec<Channel>> = None;
    let mut covered: Vec<Channel> = Vec::new();
    loop {
        match helix.moderated_channels().await {
            Ok(channels) if known.as_ref() != Some(&channels) => {
                events.send(match known {
                    None => ModEvent::Reset { channels: channels.clone() },
                    Some(_) => ModEvent::Moderates { channels: channels.clone() },
                })?;
                covered.retain(|c| channels.contains(c));
                let new: Vec<_> =
                    channels.iter().filter(|c| !covered.contains(c)).cloned().collect();
                let room = MAX_CHANNELS - covered.len();
                if new.len() > room {
                    let total = channels.len();
                    let text = format!("Mod queue covers {MAX_CHANNELS} of your {total} channels");
                    events.send(ModEvent::Problem(text))?;
                }
                let new = &new[..new.len().min(room)];
                cover(helix, &id, new, events).await?;
                covered.extend_from_slice(new);
                known = Some(channels);
            }
            Err(error) if known.is_none() => {
                events.send(ModEvent::Problem(format!("Mod queue: {error:#}")))?;
            }
            // The same as before, or no answer this time.
            _ => {}
        }
        sleep(recheck).await;
    }
}

/// Adds these channels to the mod queue.
async fn cover(
    helix: &Helix,
    session_id: &impl Fn() -> String,
    channels: &[Channel],
    events: &mpsc::UnboundedSender<ModEvent>,
) -> Result<()> {
    let me = &helix.session.account.id;
    let mut failed = Vec::new();
    for channel in channels {
        for (kind, version) in SUBSCRIPTIONS {
            let about = json!({"broadcaster_user_id": channel.id, "moderator_user_id": me});
            if let Err(error) = helix.subscribe(&session_id(), kind, version, about).await {
                failed.push(format!("#{} ({error})", channel.login));
                break;
            }
        }
        // Requests made while the app was closed.
        for request in helix.unban_requests(channel).await.unwrap_or_default() {
            events.send(ModEvent::UnbanRequested(request))?;
        }
    }
    if !failed.is_empty() {
        events.send(ModEvent::Problem(format!("No mod queue for {}", failed.join(", "))))?;
    }
    Ok(())
}

/// Asks for everything that shows up as activity.
async fn follow_own(helix: &Helix, session_id: &str) -> std::result::Result<(), String> {
    let me = &helix.session.account.id;
    // If Twitch doesn't say, it is better to try than to miss something.
    let earns = helix.earns().await.unwrap_or(true);
    let mut failed = Vec::new();
    for (kind, version, _) in FEED.iter().filter(|(_, _, earned)| earns || !earned) {
        let about = match *kind {
            "channel.raid" => json!({"to_broadcaster_user_id": me}),
            "channel.follow" => json!({"broadcaster_user_id": me, "moderator_user_id": me}),
            _ => json!({"broadcaster_user_id": me}),
        };
        if let Err(error) = helix.subscribe(session_id, kind, version, about).await {
            failed.push(format!("{kind} ({error:#})"));
        }
    }
    let mut more = vec![("channel.raid", json!({"from_broadcaster_user_id": me}))];
    if earns && helix.session.account.can_run_show() {
        more.push(("channel.ad_break.begin", json!({"broadcaster_user_id": me})));
    }
    if earns && helix.session.account.can_hold_votes() {
        more.extend(VOTES.map(|kind| (kind, json!({"broadcaster_user_id": me}))));
    }
    for (kind, about) in more {
        if let Err(error) = helix.subscribe(session_id, kind, "1", about).await {
            failed.push(format!("{kind} ({error:#})"));
        }
    }
    if failed.is_empty() { Ok(()) } else { Err(format!("Not reported: {}", failed.join(", "))) }
}

fn parse(json: &Value) -> Option<ModEvent> {
    let payload = &json["payload"];
    let event = &payload["event"];
    let get = |key: &str| event[key].as_str().unwrap_or_default().to_owned();
    let channel = Channel { id: get("broadcaster_user_id"), login: get("broadcaster_user_login") };
    Some(match payload["subscription"]["type"].as_str()? {
        // The same kind of event as a raid that comes in.
        "channel.raid"
            if payload["subscription"]["condition"]["from_broadcaster_user_id"]
                .as_str()
                .is_some_and(|id| !id.is_empty()) =>
        {
            ModEvent::RaidSent {
                to: get("to_broadcaster_user_name"),
                viewers: event["viewers"].as_u64().unwrap_or_default(),
            }
        }
        "channel.ad_break.begin" => {
            let seconds = event["duration_seconds"].as_u64().unwrap_or_default();
            ModEvent::AdBreak { seconds: seconds.try_into().unwrap_or_default() }
        }
        "automod.message.hold" => ModEvent::Held(Held {
            message_id: get("message_id"),
            channel,
            user_id: get("user_id"),
            login: get("user_login"),
            name: get("user_name"),
            text: event["message"]["text"].as_str().unwrap_or_default().to_owned(),
            reason: match (&event["automod"]["category"], event["reason"].as_str()) {
                (Value::String(category), _) => {
                    format!("{category}, level {}", event["automod"]["level"])
                }
                (_, Some("blocked_term")) => "blocked term".into(),
                (_, Some("blocked_link")) => "blocked link".into(),
                _ => "held by AutoMod".into(),
            },
        }),
        "automod.message.update" => ModEvent::HeldResolved { message_id: get("message_id") },
        "channel.unban_request.create" => ModEvent::UnbanRequested(unban_request(event, channel)),
        "user.whisper.message" => ModEvent::Whisper {
            from: User {
                id: get("from_user_id"),
                login: get("from_user_login"),
                name: get("from_user_name"),
            },
            text: event["whisper"]["text"].as_str().unwrap_or_default().to_owned(),
        },
        "channel.unban_request.resolve" => ModEvent::UnbanResolved { request_id: get("id") },
        kind if VOTES.contains(&kind) => ModEvent::Vote(Vote::from_event(kind, event)?),
        kind => {
            let id = json["metadata"]["message_id"].as_str().unwrap_or_default();
            ModEvent::Activity(activity::parse(kind, id, crate::now_ms(), event)?)
        }
    })
}
