//! Live moderation events (AutoMod holds and unban requests) for every channel
//! the user moderates, and whispers.

use crate::{
    auth::WHISPERS,
    helix::{Channel, Helix, UnbanRequest, unban_request},
    message::User,
};
use anyhow::{Result, bail};
use futures_util::StreamExt;
use serde_json::Value;
use std::time::Duration;
use tokio::{
    sync::mpsc,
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
}

const SUBSCRIPTIONS: [(&str, &str); 4] = [
    ("automod.message.hold", "2"),
    ("automod.message.update", "2"),
    ("channel.unban_request.create", "1"),
    ("channel.unban_request.resolve", "1"),
];
/// Twitch allows 300 subscriptions per connection. One is for whispers.
const MAX_CHANNELS: usize = 299 / SUBSCRIPTIONS.len();

pub async fn run(url: String, helix: Helix, events: mpsc::UnboundedSender<ModEvent>) {
    let mut backoff = Duration::from_secs(2);
    while !events.is_closed() {
        let started = tokio::time::Instant::now();
        if let Err(error) = session(&url, &helix, &events).await {
            let _ = events.send(ModEvent::Problem(format!("Mod queue disconnected: {error:#}")));
        }
        if started.elapsed() > Duration::from_secs(60) {
            backoff = Duration::from_secs(2);
        }
        sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(120));
    }
}

async fn session(url: &str, helix: &Helix, events: &mpsc::UnboundedSender<ModEvent>) -> Result<()> {
    let (mut socket, _) = tokio_tungstenite::connect_async(url).await?;
    let mut quiet_limit = Duration::from_secs(30);
    let mut subscribed = false;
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
                // After a reconnect message the old subscriptions carry over.
                if !subscribed {
                    subscribed = true;
                    let id = payload["session"]["id"].as_str().unwrap_or_default().to_owned();
                    let (helix, events) = (helix.clone(), events.clone());
                    // In the background, so keepalives are still read meanwhile.
                    tokio::spawn(async move {
                        if let Err(error) = subscribe_all(&helix, &id, &events).await {
                            let _ = events.send(ModEvent::Problem(format!("Mod queue: {error:#}")));
                        }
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
                if let Some(event) = parse(payload) {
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
    session_id: &str,
    events: &mpsc::UnboundedSender<ModEvent>,
) -> Result<()> {
    let account = &helix.session.account;
    if account.can(WHISPERS)
        && let Err(error) = helix.subscribe(session_id, "user.whisper.message", "1", None).await
    {
        events.send(ModEvent::Problem(format!("No whispers: {error:#}")))?;
    }
    if !account.can_moderate() {
        return Ok(());
    }
    let mut channels = helix.moderated_channels().await?;
    let total = channels.len();
    channels.truncate(MAX_CHANNELS);
    events.send(ModEvent::Reset { channels: channels.clone() })?;
    if total > MAX_CHANNELS {
        let text = format!("Mod queue covers {MAX_CHANNELS} of your {total} channels");
        events.send(ModEvent::Problem(text))?;
    }
    let mut failed = Vec::new();
    for channel in &channels {
        for (kind, version) in SUBSCRIPTIONS {
            if let Err(error) = helix.subscribe(session_id, kind, version, Some(&channel.id)).await
            {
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

fn parse(payload: &Value) -> Option<ModEvent> {
    let event = &payload["event"];
    let get = |key: &str| event[key].as_str().unwrap_or_default().to_owned();
    let channel = Channel { id: get("broadcaster_user_id"), login: get("broadcaster_user_login") };
    Some(match payload["subscription"]["type"].as_str()? {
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
        _ => return None,
    })
}
