//! Everything the user can change, kept in one readable TOML file.

use crate::Provider;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

/// Two lines in the picker.
const RECENT_EMOTES: usize = 16;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// What closing the last window does; `None` until the user has chosen.
    pub keep_running_in_background: Option<bool>,
    pub check_for_updates: bool,
    pub appearance: Appearance,
    pub emotes: Emotes,
    pub notify: Notify,
    pub hide: Hide,
    pub streamer_mode: StreamerMode,
    /// The user's own commands: name without the slash, to what it writes.
    pub commands: BTreeMap<String, String>,
    pub logs: Logs,
    pub moderation: Moderation,
    pub performance: Performance,
    pub player: Player,
    /// Action name to key, e.g. `next_tab = "cmd-}"`. Overrides the defaults.
    pub shortcuts: BTreeMap<String, String>,
    /// The last ones chosen in the emote picker, newest first.
    pub recent_emotes: Vec<String>,
    pub channels: BTreeMap<String, ChannelSettings>,
    pub workspace: Workspace,
    /// Named layouts the user can switch between.
    pub layouts: BTreeMap<String, Workspace>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            keep_running_in_background: None,
            check_for_updates: true,
            appearance: Appearance::default(),
            emotes: Emotes::default(),
            notify: Notify::default(),
            hide: Hide::default(),
            streamer_mode: StreamerMode::default(),
            commands: BTreeMap::new(),
            logs: Logs::default(),
            moderation: Moderation::default(),
            performance: Performance::default(),
            player: Player::default(),
            shortcuts: BTreeMap::new(),
            recent_emotes: Vec::new(),
            channels: BTreeMap::new(),
            workspace: Workspace::default(),
            layouts: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Animation {
    #[default]
    Always,
    OnHover,
    Never,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub theme: String,
    /// Empty means the system font.
    pub font: String,
    pub font_size: f32,
    /// Emote height relative to the text size.
    pub emote_scale: f32,
    pub message_spacing: f32,
    pub timestamps: bool,
    pub badges: bool,
    pub alternate_rows: bool,
    pub animation: Animation,
    /// Buttons left out of the title bar, by the name of their shortcut.
    pub hidden_buttons: BTreeSet<String>,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "Dark".into(),
            font: String::new(),
            font_size: 14.,
            emote_scale: 2.,
            message_spacing: 4.,
            timestamps: true,
            badges: true,
            alternate_rows: false,
            animation: Animation::Always,
            hidden_buttons: BTreeSet::new(),
        }
    }
}

/// Where emotes come from, besides Twitch. Those that are off aren't even asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Emotes {
    pub seven_tv: bool,
    pub bttv: bool,
    pub ffz: bool,
}

impl Default for Emotes {
    fn default() -> Self {
        Self { seven_tv: true, bttv: true, ffz: true }
    }
}

impl Emotes {
    pub fn from(&self, provider: Provider) -> bool {
        match provider {
            Provider::Twitch => true,
            Provider::SevenTv => self.seven_tv,
            Provider::Bttv => self.bttv,
            Provider::Ffz => self.ffz,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notify {
    pub desktop: bool,
    /// Extra words that count as a mention, besides the signed-in name.
    pub keywords: Vec<String>,
    /// Channels to tell about when they go live.
    pub live: Vec<String>,
    pub quiet_hours: bool,
    /// Minutes after midnight, local time.
    pub quiet_from: u32,
    pub quiet_to: u32,
}

impl Default for Notify {
    fn default() -> Self {
        Self {
            desktop: true,
            keywords: Vec::new(),
            live: Vec::new(),
            quiet_hours: false,
            quiet_from: 22 * 60,
            quiet_to: 8 * 60,
        }
    }
}

/// Messages that are left out of the chats. They are still logged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hide {
    pub users: Vec<String>,
    /// Whole words or phrases.
    pub words: Vec<String>,
}

/// Keeps what viewers shouldn't see off the screen, and notifications quiet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamerMode {
    /// While a program for streaming runs.
    #[default]
    Auto,
    On,
    Off,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Logs {
    pub enabled: bool,
    /// 0 keeps logs forever.
    pub keep_days: u32,
}

impl Default for Logs {
    fn default() -> Self {
        Self { enabled: true, keep_days: 90 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Player {
    /// Change the stream along with the chat. Off, since each change can start ads.
    pub follow: bool,
    /// Approve the app on a page in the player, which signs both in at once.
    pub approve_here: bool,
    /// How much room the chats keep beside the stream, in points.
    pub chat_width: f32,
    /// The chats are to the left of the stream.
    pub chat_left: bool,
    /// Windows: in the main window instead of one of its own.
    pub inside: bool,
}

impl Default for Player {
    fn default() -> Self {
        Self { follow: false, approve_here: true, chat_width: 340., chat_left: false, inside: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Moderation {
    /// Seconds for the keys 1, 2, 3 and so on.
    pub timeouts: Vec<u32>,
    pub confirm_bans: bool,
}

impl Default for Moderation {
    fn default() -> Self {
        Self { timeouts: vec![1, 60, 600, 3600, 86_400], confirm_bans: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Performance {
    /// Messages kept in memory per channel; older ones stay in the logs.
    pub history: usize,
    pub emote_memory_mb: usize,
}

impl Default for Performance {
    fn default() -> Self {
        Self { history: 1000, emote_memory_mb: 256 }
    }
}

/// Per-channel overrides; `None` follows the general setting.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelSettings {
    pub muted: bool,
    pub log: Option<bool>,
    pub font_size: Option<f32>,
    pub animation: Option<Animation>,
}

/// Stands for the mentions from all chats where a layout has a channel. No
/// channel can be called that.
pub const MENTIONS: &str = "/mentions";

/// Tabs hold columns, and columns hold chats stacked on top of each other.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub active: usize,
    pub tabs: Vec<Tab>,
    pub popouts: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tab {
    pub columns: Vec<Vec<String>>,
}

impl Workspace {
    pub fn channels(&self) -> BTreeSet<String> {
        let tabbed = self.tabs.iter().flat_map(|t| t.columns.iter().flatten());
        tabbed.chain(&self.popouts).filter(|name| *name != MENTIONS).cloned().collect()
    }
}

impl Settings {
    /// Brings hand-edited values back into a usable range.
    pub fn sanitize(&mut self) {
        let clamp = |v: f32, lo: f32, hi: f32, default: f32| {
            if v.is_finite() { v.clamp(lo, hi) } else { default }
        };
        let a = &mut self.appearance;
        a.font_size = clamp(a.font_size, 9., 32., 14.);
        a.emote_scale = clamp(a.emote_scale, 1., 4., 2.);
        a.message_spacing = clamp(a.message_spacing, 0., 24., 4.);
        for channel in self.channels.values_mut() {
            channel.font_size = channel.font_size.map(|size| clamp(size, 9., 32., 14.));
        }
        self.performance.history = self.performance.history.clamp(100, 10_000);
        self.performance.emote_memory_mb = self.performance.emote_memory_mb.clamp(32, 4096);
        for logins in [&mut self.hide.users, &mut self.notify.live] {
            for login in logins.iter_mut() {
                *login = login.trim().trim_start_matches(['@', '#']).to_lowercase();
            }
            let mut seen = std::collections::HashSet::new();
            logins.retain(|login| !login.is_empty() && seen.insert(login.clone()));
        }
        self.notify.quiet_from %= 24 * 60;
        self.notify.quiet_to %= 24 * 60;
        // Twitch caps timeouts at two weeks.
        self.moderation.timeouts.iter_mut().for_each(|t| *t = (*t).clamp(1, 1_209_600));
        self.moderation.timeouts.truncate(9);
        self.workspace.tabs.retain_mut(|tab| {
            tab.columns.retain(|column| !column.is_empty());
            !tab.columns.is_empty()
        });
        self.workspace.active =
            self.workspace.active.min(self.workspace.tabs.len().saturating_sub(1));
    }

    pub fn used_emote(&mut self, name: &str) {
        self.recent_emotes.retain(|n| n != name);
        self.recent_emotes.insert(0, name.into());
        self.recent_emotes.truncate(RECENT_EMOTES);
    }

    pub fn channel(&self, login: &str) -> ChannelSettings {
        self.channels.get(login).cloned().unwrap_or_default()
    }

    pub fn logs_channel(&self, login: &str) -> bool {
        self.channel(login).log.unwrap_or(self.logs.enabled)
    }

    /// A missing file gives the defaults. A broken one is an error, so the
    /// user's file is never silently replaced.
    pub fn load(path: &Path) -> Result<Self> {
        let mut settings: Self = match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .with_context(|| format!("{} could not be read", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e).context("settings file could not be opened"),
        };
        settings.sanitize();
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("toml.tmp");
        fs::write(&temp, toml::to_string_pretty(self)?)?;
        fs::rename(temp, path)?;
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Paths {
    pub settings: PathBuf,
    pub themes: PathBuf,
    pub logs: PathBuf,
    pub notes: PathBuf,
    pub images: PathBuf,
    /// Emptied before each download.
    pub updates: PathBuf,
    /// What the player remembers, apart from Twitch's own cookies.
    pub player: PathBuf,
}

impl Paths {
    /// `CHAT_HOME` moves everything into one folder, for testing or portable use.
    pub fn from_env() -> Self {
        if let Some(home) = std::env::var_os("CHAT_HOME") {
            return Self::under(Path::new(&home));
        }
        const APP: &str = crate::APP_ID;
        let config = dirs::config_dir().unwrap_or_else(|| ".".into()).join(APP);
        let data = dirs::data_dir().unwrap_or_else(|| ".".into()).join(APP);
        let cache = dirs::cache_dir().unwrap_or_else(|| ".".into()).join(APP);
        Self {
            settings: config.join("settings.toml"),
            themes: config.join("themes"),
            logs: data.join("logs.sqlite"),
            notes: data.join("notes.toml"),
            images: cache.join("images"),
            updates: cache.join("updates"),
            player: data.join("player/player.json"),
        }
    }

    pub fn under(home: &Path) -> Self {
        Self {
            settings: home.join("settings.toml"),
            themes: home.join("themes"),
            logs: home.join("logs.sqlite"),
            notes: home.join("notes.toml"),
            images: home.join("images"),
            updates: home.join("updates"),
            player: home.join("player/player.json"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_survives_odd_files() {
        let dir = std::env::temp_dir().join(format!("chat-settings-{}", std::process::id()));
        let path = dir.join("settings.toml");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());

        let mut settings = Settings::default();
        settings
            .channels
            .insert("xqc".into(), ChannelSettings { muted: true, ..Default::default() });
        settings.workspace.tabs.push(Tab {
            columns: vec![vec!["a".into(), "b".into()], vec!["c".into(), MENTIONS.into()]],
        });
        (0..20).for_each(|n| settings.used_emote(&format!("e{}", n % 18)));
        assert_eq!(settings.recent_emotes.len(), 16);
        assert_eq!(settings.recent_emotes[..3], ["e1", "e0", "e17"]);
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        assert_eq!(settings.workspace.channels().len(), 3);

        fs::write(
            &path,
            "[appearance]\nfont_size = 900\n[workspace]\nactive = 7\ntabs = [{columns = [[]]}]",
        )
        .unwrap();
        let odd = Settings::load(&path).unwrap();
        assert_eq!(
            (odd.appearance.font_size, odd.workspace.tabs.len(), odd.workspace.active),
            (32., 0, 0)
        );
        assert!(odd.emotes.seven_tv && odd.emotes.bttv && odd.emotes.ffz);
        assert!(odd.appearance.timestamps, "missing keys use defaults");

        fs::write(&path, "nonsense [").unwrap();
        assert!(Settings::load(&path).is_err());
        fs::remove_dir_all(dir).ok();
    }
}
