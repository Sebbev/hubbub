//! UI-free chat core. Nothing in this crate may depend on a UI framework, so
//! that desktop and (later) mobile front ends can share it.

pub mod activity;
pub mod auth;
pub mod badges;
pub mod cache;
pub mod emotes;
pub mod engine;
pub mod eventsub;
pub mod feedback;
pub mod helix;
pub mod images;
pub mod irc;
pub mod log;
pub mod logs;
pub mod mentions;
pub mod message;
pub mod notes;
pub mod rules;
pub mod settings;
pub mod sim;
pub mod update;
pub mod vote;

pub use emotes::{Emote, EmoteIndex, EmoteSet, Provider};
pub use engine::{Command, Engine, Event};
pub use log::MessageLog;
pub use message::{Message, Token, tokenize};
pub use settings::Settings;

pub const APP_NAME: &str = "Hubbub";
/// Used for folders and the system password store, so changing it loses both.
pub const APP_ID: &str = "hubbub";

/// Service addresses, replaceable so tests can run against a local mock.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub irc: String,
    pub helix: String,
    pub id: String,
    pub eventsub: String,
    /// A public copy of Twitch's badge lists, for when nobody is signed in.
    pub public_badges: String,
    /// Where the newest release of this app is described.
    pub updates: String,
    /// What installers have to be signed with. Without it none is installed.
    pub update_key: Option<String>,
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
            updates: format!("{http}/releases/latest"),
            update_key: None,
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
            updates: "https://api.github.com/repos/Sebbev/hubbub/releases/latest".into(),
            update_key: update::release_key(),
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
