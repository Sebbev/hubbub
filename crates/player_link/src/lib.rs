//! What the chat app and the player say to each other, and how the player works
//! whichever window it is in.
//!
//! A player in a process of its own gets one JSON object per line over its
//! standard input and output. It quits when its input closes, so it never
//! outlives the app.

pub mod flow;
pub mod session;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{self, BufRead, Write},
    path::Path,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum ToPlayer {
    /// Show this channel and bring the window forward.
    Watch { channel: String },
    /// Show this channel without taking focus.
    Follow { channel: String },
    /// Open Twitch's sign-in page.
    SignIn,
    /// Open the page where the user approves the chat app.
    Approve { url: String },
    /// The approval page is no longer needed.
    ApproveDone,
    /// Forget the Twitch sign-in and everything else Twitch saved.
    SignOut,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum FromPlayer {
    Showing {
        channel: String,
    },
    SignedIn {
        yes: bool,
    },
    /// A link that belongs in the user's own browser.
    Link {
        url: String,
    },
}

/// Kept between runs. Never holds anything that could sign someone in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub signed_in: bool,
    pub keep_on_top: bool,
    /// Left, top, width and height, in points.
    pub window: Option<[f64; 4]>,
}

impl Saved {
    /// A missing or broken file only means starting from the defaults.
    pub fn load(path: &Path) -> Self {
        fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = path.with_extension("new");
        fs::write(&new, serde_json::to_vec_pretty(self)?)?;
        fs::rename(new, path)
    }
}

pub fn send(out: &mut (impl Write + ?Sized), message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    out.write_all(&line)?;
    out.flush()
}

/// Every message until the other side goes away. Lines that make no sense are
/// skipped, so an app and a player from different versions still get along.
pub fn receive<T: DeserializeOwned>(input: impl BufRead) -> impl Iterator<Item = T> {
    input.lines().map_while(Result::ok).filter_map(|line| serde_json::from_str(&line).ok())
}

/// Twitch names are letters, digits and underscores; anything else must not
/// end up in an address.
pub fn valid_channel(name: &str) -> bool {
    (1..=25).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_the_trip_and_junk_is_skipped() {
        let sent = [
            ToPlayer::Watch { channel: "bobross".into() },
            ToPlayer::Approve { url: "https://id.twitch.tv/x?a=1\n".into() },
            ToPlayer::SignOut,
        ];
        let mut wire = Vec::new();
        send(&mut wire, &sent[0]).unwrap();
        wire.extend_from_slice(b"not json\n{\"do\":\"from_a_newer_version\"}\n\n");
        send(&mut wire, &sent[1]).unwrap();
        send(&mut wire, &sent[2]).unwrap();
        assert_eq!(receive::<ToPlayer>(&wire[..]).collect::<Vec<_>>(), sent);
    }

    #[test]
    fn saved_state_round_trips_and_survives_a_broken_file() {
        let path =
            std::env::temp_dir().join(format!("player-{}", std::process::id())).join("p.json");
        assert_eq!(Saved::load(&path), Saved::default());
        let saved =
            Saved { signed_in: true, keep_on_top: true, window: Some([1., 2., 960., 540.]) };
        saved.save(&path).unwrap();
        assert_eq!(Saved::load(&path), saved);
        fs::write(&path, "{").unwrap();
        assert_eq!(Saved::load(&path), Saved::default());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn channel_names() {
        assert!(valid_channel("Bob_Ross1"));
        for bad in ["", "a b", "x&parent=evil", "../x", "abcdefghijklmnopqrstuvwxyz"] {
            assert!(!valid_channel(bad), "{bad}");
        }
    }
}
