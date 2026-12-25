//! UI-free chat core. Nothing in this crate may depend on a UI framework, so
//! that desktop and (later) mobile front ends can share it.

pub mod auth;
pub mod badges;
pub mod cache;
pub mod emotes;
pub mod engine;
pub mod eventsub;
pub mod helix;
pub mod images;
pub mod irc;
pub mod log;
pub mod logs;
pub mod mentions;
pub mod message;
pub mod settings;
pub mod sim;

pub use emotes::{Emote, EmoteIndex, Provider};
pub use engine::{Command, Engine, Event};
pub use log::MessageLog;
pub use message::{Message, Token, tokenize};
pub use settings::Settings;

/// Working title. Change these two to rename the app.
pub const APP_NAME: &str = "Chat (working title)";
/// Used for folders and the system password store.
pub const APP_ID: &str = "chat-working-title";

/// Service addresses, replaceable so tests can run against a local mock.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub irc: String,
    pub helix: String,
    pub id: String,
    pub eventsub: String,
    /// A public copy of Twitch's badge lists, for when nobody is signed in.
    pub public_badges: String,
}

impl Endpoints {
    /// A stand-in for Twitch on this computer. Never reaches another host.
    pub fn local_mock(port: u16) -> Self {
        let http = format!("http://127.0.0.1:{port}");
        Self {
            irc: format!("ws://127.0.0.1:{port}/irc"),
            helix: format!("{http}/helix"),
            id: format!("{http}/oauth2"),
            eventsub: format!("ws://127.0.0.1:{port}/eventsub"),
            public_badges: format!("{http}/chat/badges"),
        }
    }
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            irc: "wss://irc-ws.chat.twitch.tv:443".into(),
            helix: "https://api.twitch.tv/helix".into(),
            id: "https://id.twitch.tv/oauth2".into(),
            eventsub: "wss://eventsub.wss.twitch.tv/ws".into(),
            public_badges: "https://api.ivr.fi/v2/twitch/badges".into(),
        }
    }
}

/// Generic on purpose: nothing about the user or their machine is sent.
pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("desktop-chat-client")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("http client")
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}
