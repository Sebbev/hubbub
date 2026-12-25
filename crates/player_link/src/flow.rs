//! What the player shows and when, separate from the window so it can be tested.

use crate::{FromPlayer, ToPlayer, valid_channel};

pub const SIGN_IN: &str = "https://www.twitch.tv/login";

/// The address Twitch's own player uses when it is popped out of the site.
pub fn stream_url(channel: &str) -> String {
    format!(
        "https://player.twitch.tv/?channel={channel}&enableExtensions=true&muted=false\
         &parent=twitch.tv&player=popout"
    )
}

/// The host of a web address, if it is one.
pub fn host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = if host.starts_with('[') { host } else { host.split(':').next()? };
    (!host.is_empty()).then_some(host)
}

pub fn is_twitch(url: &str) -> bool {
    url.starts_with("https://")
        && host(url).is_some_and(|h| h == "twitch.tv" || h.ends_with(".twitch.tv"))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Nothing,
    Stream,
    SignIn,
    Approve,
    /// Waiting for Twitch's saved data to be gone.
    SigningOut,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Load(String),
    /// Make the window visible, and also bring it forward if `true`.
    Show(bool),
    Forget,
    Tell(FromPlayer),
    Quit,
}

#[derive(Default)]
pub struct Flow {
    pub screen: Screen,
    pub channel: Option<String>,
    pub signed_in: Option<bool>,
}

impl Flow {
    /// Twitch wants something from the user before anything else can happen.
    pub fn is_signing_in(&self) -> bool {
        matches!(self.screen, Screen::SignIn | Screen::Approve)
    }

    pub fn command(&mut self, command: ToPlayer) -> Vec<Effect> {
        match command {
            ToPlayer::Watch { channel } => self.watch(channel, true),
            ToPlayer::Follow { channel } => self.watch(channel, false),
            ToPlayer::SignIn => {
                self.screen = Screen::SignIn;
                vec![Effect::Load(SIGN_IN.into()), Effect::Show(true)]
            }
            ToPlayer::Approve { url } => {
                self.screen = Screen::Approve;
                vec![Effect::Load(url), Effect::Show(true)]
            }
            ToPlayer::ApproveDone if self.screen == Screen::Approve => self.back(),
            ToPlayer::ApproveDone => Vec::new(),
            ToPlayer::SignOut => {
                self.screen = Screen::SigningOut;
                vec![Effect::Forget]
            }
        }
    }

    fn watch(&mut self, channel: String, front: bool) -> Vec<Effect> {
        let channel = channel.to_lowercase();
        if !valid_channel(&channel) {
            return Vec::new();
        }
        let same = self.channel.as_ref() == Some(&channel);
        self.channel = Some(channel);
        match self.screen {
            // Loading a stream again could start another round of ads.
            Screen::Stream if same => {}
            // Signing in comes first; the stream follows when that is done.
            Screen::SigningOut => return Vec::new(),
            Screen::SignIn | Screen::Approve if !front => return Vec::new(),
            _ => return [self.back(), vec![Effect::Show(front)]].concat(),
        }
        if front { vec![Effect::Show(true)] } else { Vec::new() }
    }

    /// To the stream, or away entirely if there is none.
    pub fn back(&mut self) -> Vec<Effect> {
        let Some(channel) = self.channel.clone() else {
            self.screen = Screen::Nothing;
            return vec![Effect::Quit];
        };
        self.screen = Screen::Stream;
        let url = stream_url(&channel);
        vec![Effect::Load(url), Effect::Tell(FromPlayer::Showing { channel })]
    }

    /// Twitch's page says whether someone is signed in.
    pub fn signed_in(&mut self, yes: bool) -> Vec<Effect> {
        if self.screen == Screen::SigningOut {
            return Vec::new();
        }
        let mut effects = Vec::new();
        if self.signed_in.replace(yes) != Some(yes) {
            effects.push(Effect::Tell(FromPlayer::SignedIn { yes }));
        }
        if yes && self.screen == Screen::SignIn {
            effects.extend(self.back());
        }
        effects
    }

    pub fn forgotten(&mut self) -> Vec<Effect> {
        self.signed_in = Some(false);
        [vec![Effect::Tell(FromPlayer::SignedIn { yes: false })], self.back()].concat()
    }

    /// The page in the window is about to become `url`. The window has no
    /// address bar, so while watching it only ever shows Twitch.
    pub fn moved_to(&mut self, url: &str) -> Vec<Effect> {
        if self.screen != Screen::Stream || host(url).is_none() || is_twitch(url) {
            return Vec::new();
        }
        let link = Effect::Tell(FromPlayer::Link { url: url.into() });
        [vec![link], self.back()].concat()
    }

    pub fn title(&self, url: &str) -> String {
        match (self.screen, &self.channel) {
            (Screen::Stream, Some(channel)) => channel.clone(),
            // Whoever types a password here must be able to see whose page it is.
            (Screen::SignIn | Screen::Approve, _) => {
                format!("Sign in: {}", host(url).unwrap_or("loading…"))
            }
            _ => "Hubbub Player".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch(channel: &str) -> ToPlayer {
        ToPlayer::Watch { channel: channel.into() }
    }

    fn follow(channel: &str) -> ToPlayer {
        ToPlayer::Follow { channel: channel.into() }
    }

    fn loads(effects: &[Effect]) -> Vec<&str> {
        effects
            .iter()
            .filter_map(|e| if let Effect::Load(u) = e { Some(&**u) } else { None })
            .collect()
    }

    #[test]
    fn watching_loads_once_per_channel() {
        let mut flow = Flow::default();
        let first = flow.command(watch("BobRoss"));
        assert_eq!(loads(&first), [stream_url("bobross")]);
        assert!(first.contains(&Effect::Show(true)));
        assert_eq!(flow.command(watch("bobross")), [Effect::Show(true)]);
        assert!(flow.command(follow("bobross")).is_empty());
        let next = flow.command(follow("lirik"));
        assert_eq!(loads(&next), [stream_url("lirik")]);
        assert!(next.contains(&Effect::Show(false)));
        assert!(flow.command(watch("x&channel=y")).is_empty());
        assert_eq!(flow.channel.as_deref(), Some("lirik"));
    }

    #[test]
    fn signing_in_returns_to_the_stream() {
        let mut flow = Flow::default();
        flow.command(watch("a"));
        assert_eq!(loads(&flow.command(ToPlayer::SignIn)), [SIGN_IN]);
        // Switching chats must not throw away a half-typed password.
        assert!(flow.command(follow("b")).is_empty());
        assert_eq!(flow.signed_in(false), [Effect::Tell(FromPlayer::SignedIn { yes: false })]);
        assert!(flow.signed_in(false).is_empty());
        let done = flow.signed_in(true);
        assert_eq!(done[0], Effect::Tell(FromPlayer::SignedIn { yes: true }));
        assert_eq!(loads(&done), [stream_url("b")]);
        assert!(flow.signed_in(true).is_empty());
    }

    #[test]
    fn signing_in_without_a_stream_closes_the_window() {
        let mut flow = Flow::default();
        flow.command(ToPlayer::SignIn);
        assert_eq!(flow.signed_in(true).last(), Some(&Effect::Quit));
    }

    #[test]
    fn approving_waits_for_the_app() {
        let mut flow = Flow::default();
        flow.command(watch("a"));
        let url = "https://id.twitch.tv/oauth2/authorize?x=1";
        assert_eq!(loads(&flow.command(ToPlayer::Approve { url: url.into() })), [url]);
        assert_eq!(flow.title(url), "Sign in: id.twitch.tv");
        // Being signed in is only the first half of approving.
        assert_eq!(loads(&flow.signed_in(true)), [""; 0]);
        assert!(flow.moved_to("http://localhost:3000/?code=x").is_empty());
        assert_eq!(loads(&flow.command(ToPlayer::ApproveDone)), [stream_url("a")]);
        assert!(flow.command(ToPlayer::ApproveDone).is_empty());
    }

    #[test]
    fn signing_out_forgets_before_anything_else() {
        let mut flow = Flow::default();
        flow.command(watch("a"));
        flow.signed_in(true);
        assert_eq!(flow.command(ToPlayer::SignOut), [Effect::Forget]);
        assert!(flow.signed_in(true).is_empty());
        assert!(flow.command(watch("b")).is_empty());
        let done = flow.forgotten();
        assert_eq!(done[0], Effect::Tell(FromPlayer::SignedIn { yes: false }));
        assert_eq!(loads(&done), [stream_url("b")]);

        let mut flow = Flow::default();
        flow.command(ToPlayer::SignOut);
        assert_eq!(flow.forgotten().last(), Some(&Effect::Quit));
    }

    #[test]
    fn only_twitch_is_shown_while_watching() {
        let mut flow = Flow::default();
        flow.command(watch("a"));
        assert!(flow.moved_to("https://www.twitch.tv/a").is_empty());
        assert!(flow.moved_to("about:blank").is_empty());
        let away = flow.moved_to("https://twitch.tv.evil.example/a");
        assert!(matches!(&away[0], Effect::Tell(FromPlayer::Link { .. })));
        assert_eq!(loads(&away), [stream_url("a")]);
    }

    #[test]
    fn hosts() {
        assert!(is_twitch("https://twitch.tv/") && is_twitch("https://id.twitch.tv?x"));
        for bad in
            ["http://www.twitch.tv/", "https://nottwitch.tv/", "https://twitch.tv@evil.example/"]
        {
            assert!(!is_twitch(bad), "{bad}");
        }
        assert_eq!(host("http://localhost:3000/?a"), Some("localhost"));
        assert_eq!(host("data:text/html,x"), None);
    }
}
