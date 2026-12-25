//! One open player: carries out what [`Flow`] decides, on whatever web view and
//! window it is given.

use crate::{
    FromPlayer, Saved, ToPlayer,
    flow::{Effect, Flow, Screen, host},
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

/// What the web view tells. Answers to questions come this way too.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Loading(String),
    Loaded,
    /// The page asked for a new window with this address.
    Popup(String),
    SignedIn(bool),
    /// Whether Twitch has nothing saved.
    Empty(bool),
    Crashed,
}

pub trait Browser {
    fn load(&self, url: &str);
    fn reload(&self);
    /// Answered with [`Page::SignedIn`], or not at all outside Twitch.
    fn ask_signed_in(&self);
    /// Removes everything saved by the pages.
    fn forget(&self);
    /// Answered with [`Page::Empty`].
    fn ask_empty(&self);
}

/// The place the web view is shown in.
pub trait Host {
    fn title(&mut self, title: &str);
    /// Make it visible, and also bring it forward if `front`.
    fn show(&mut self, front: bool);
    fn hide(&mut self);
    /// Returns whether the app got it.
    fn tell(&mut self, message: FromPlayer) -> bool;
    /// Where the window is, if that is worth remembering now.
    fn window(&self) -> Option<[f64; 4]> {
        None
    }
}

/// Every method that takes the host returns whether the player is finished.
pub struct Session {
    pub flow: Flow,
    pub saved: Saved,
    /// When [`Session::tick`] has something to do.
    pub next_check: Instant,
    browser: Box<dyn Browser>,
    path: PathBuf,
    /// Set when there is nothing left to show.
    quit_at: Option<Instant>,
    /// How many times to look for leftovers after signing out.
    forgetting: u8,
}

const ROUNDS: u8 = 6;

impl Session {
    pub fn new(browser: Box<dyn Browser>, path: PathBuf) -> Self {
        Self {
            flow: Flow::default(),
            saved: Saved::load(&path),
            next_check: Instant::now() + Duration::from_secs(5),
            browser,
            path,
            quit_at: None,
            forgetting: 0,
        }
    }

    pub fn command(&mut self, command: ToPlayer, host: &mut dyn Host) -> bool {
        let effects = self.flow.command(command);
        self.perform(effects, host)
    }

    pub fn page(&mut self, page: Page, to: &mut dyn Host) -> bool {
        let effects = match page {
            Page::Loading(url) => {
                to.title(&self.flow.title(&url));
                if self.flow.is_signing_in() {
                    // Twitch goes on to its front page, where a stream starts by itself.
                    self.next_check = Instant::now() + Duration::from_millis(100);
                }
                self.flow.moved_to(&url)
            }
            Page::Loaded => {
                if self.flow.screen != Screen::SigningOut {
                    self.next_check = Instant::now() + Duration::from_millis(700);
                }
                Vec::new()
            }
            Page::Popup(url) if host(&url).is_some() => {
                vec![Effect::Tell(FromPlayer::Link { url })]
            }
            Page::Popup(_) => Vec::new(),
            Page::SignedIn(yes) => {
                if self.flow.screen != Screen::SigningOut {
                    self.saved.signed_in = yes;
                }
                self.flow.signed_in(yes)
            }
            Page::Empty(yes) if self.flow.screen == Screen::SigningOut => {
                if yes {
                    self.saved.signed_in = false;
                    self.flow.forgotten()
                } else {
                    self.browser.forget();
                    Vec::new()
                }
            }
            Page::Empty(_) => Vec::new(),
            Page::Crashed => {
                self.browser.reload();
                Vec::new()
            }
        };
        self.perform(effects, to)
    }

    pub fn reload(&self) {
        self.browser.reload();
    }

    /// Back to the stream from a sign-in page, or away if there is none.
    pub fn back(&mut self, host: &mut dyn Host) -> bool {
        if self.flow.screen == Screen::SigningOut {
            return false;
        }
        let effects = self.flow.back();
        self.perform(effects, host)
    }

    fn perform(&mut self, effects: Vec<Effect>, host: &mut dyn Host) -> bool {
        for effect in effects {
            match effect {
                Effect::Load(url) => {
                    host.title(&self.flow.title(&url));
                    self.browser.load(&url);
                }
                Effect::Show(front) => {
                    self.quit_at = None;
                    host.show(front);
                }
                Effect::Forget => {
                    // An empty page can't put anything back while it is removed.
                    self.browser.load("about:blank");
                    self.forgetting = ROUNDS;
                    self.next_check = Instant::now() + Duration::from_millis(400);
                }
                Effect::Tell(message) => {
                    if !host.tell(message) {
                        return true;
                    }
                    self.save(host);
                }
                Effect::Quit => {
                    // Gives the web view time to write a new sign-in to disk.
                    self.save(host);
                    host.hide();
                    // Whatever the page is playing would go on without a window.
                    self.browser.load("about:blank");
                    self.quit_at = Some(Instant::now() + Duration::from_secs(2));
                    self.next_check = Instant::now() + Duration::from_secs(2);
                }
            }
        }
        false
    }

    pub fn tick(&mut self, host: &mut dyn Host) -> bool {
        let now = Instant::now();
        if self.quit_at.is_some_and(|at| now >= at) {
            return true;
        }
        if now < self.next_check {
            return false;
        }
        if self.flow.screen == Screen::SigningOut {
            return self.forget(host);
        }
        if let Some(at) = self.quit_at {
            // A page that finished loading late must not put this off.
            self.next_check = at;
            return false;
        }
        self.next_check = now + Duration::from_secs(if self.flow.is_signing_in() { 1 } else { 20 });
        self.browser.ask_signed_in();
        false
    }

    /// Removes everything Twitch saved, and only calls it done once it's gone.
    fn forget(&mut self, host: &mut dyn Host) -> bool {
        self.next_check = Instant::now() + Duration::from_millis(700);
        if self.forgetting == 0 {
            // Twitch's page will say who is still signed in.
            let effects = self.flow.back();
            return self.perform(effects, host);
        }
        // The first round only removes; the later ones look first.
        if self.forgetting == ROUNDS {
            self.browser.forget();
        } else {
            self.browser.ask_empty();
        }
        self.forgetting -= 1;
        false
    }

    pub fn save(&mut self, host: &dyn Host) {
        self.saved.window = host.window().or(self.saved.window);
        if let Err(error) = self.saved.save(&self.path) {
            eprintln!("The player's settings could not be saved: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    type Log = Rc<RefCell<Vec<String>>>;

    struct Fake(Log);

    impl Fake {
        fn did(&self, what: &str) {
            self.0.borrow_mut().push(what.into());
        }
    }

    impl Browser for Fake {
        fn load(&self, url: &str) {
            self.did(url);
        }
        fn reload(&self) {
            self.did("reload");
        }
        fn ask_signed_in(&self) {
            self.did("signed in?");
        }
        fn forget(&self) {
            self.did("forget");
        }
        fn ask_empty(&self) {
            self.did("empty?");
        }
    }

    #[derive(Default)]
    struct Shown {
        visible: bool,
        told: Vec<FromPlayer>,
    }

    impl Host for Shown {
        fn title(&mut self, _: &str) {}
        fn show(&mut self, _: bool) {
            self.visible = true;
        }
        fn hide(&mut self) {
            self.visible = false;
        }
        fn tell(&mut self, message: FromPlayer) -> bool {
            self.told.push(message);
            true
        }
    }

    fn start(name: &str) -> (Session, Log, Shown) {
        let path = std::env::temp_dir().join(format!("session-{name}-{}", std::process::id()));
        std::fs::remove_file(&path).ok();
        let log = Log::default();
        (Session::new(Box::new(Fake(log.clone())), path), log, Shown::default())
    }

    /// Runs what is waiting, without the wait.
    fn tick(session: &mut Session, host: &mut Shown) -> bool {
        session.next_check = Instant::now();
        session.quit_at = session.quit_at.map(|_| Instant::now());
        session.tick(host)
    }

    #[test]
    fn signing_out_looks_until_everything_is_gone() {
        let (mut session, log, mut host) = start("out");
        session.saved.signed_in = true;
        session.command(ToPlayer::SignOut, &mut host);
        tick(&mut session, &mut host);
        tick(&mut session, &mut host);
        session.page(Page::Empty(false), &mut host);
        tick(&mut session, &mut host);
        assert!(session.saved.signed_in, "not before it is certain");
        session.page(Page::Empty(true), &mut host);
        assert_eq!(
            *log.borrow(),
            ["about:blank", "forget", "empty?", "forget", "empty?", "about:blank"]
        );
        assert_eq!(host.told, [FromPlayer::SignedIn { yes: false }]);
        assert!(!session.saved.signed_in);
        // A late answer changes nothing.
        assert!(!session.page(Page::Empty(true), &mut host));
        assert_eq!(host.told.len(), 1);
        assert!(tick(&mut session, &mut host), "there was no stream to go back to");
    }

    #[test]
    fn signing_out_gives_up_when_it_never_empties() {
        let (mut session, _, mut host) = start("stuck");
        session.command(ToPlayer::Watch { channel: "a".into() }, &mut host);
        session.command(ToPlayer::SignOut, &mut host);
        for _ in 0..=ROUNDS {
            assert_eq!(session.flow.screen, Screen::SigningOut);
            tick(&mut session, &mut host);
        }
        assert_eq!(session.flow.screen, Screen::Stream);
        assert!(!host.told.contains(&FromPlayer::SignedIn { yes: false }));
    }

    #[test]
    fn a_sign_in_page_goes_away_when_done() {
        let (mut session, log, mut host) = start("in");
        session.command(ToPlayer::SignIn, &mut host);
        assert!(host.visible && session.flow.is_signing_in());
        tick(&mut session, &mut host);
        assert_eq!(log.borrow().last().unwrap(), "signed in?");
        session.page(Page::SignedIn(true), &mut host);
        assert!(!host.visible && session.saved.signed_in);
        assert_eq!(log.borrow().last().unwrap(), "about:blank", "nothing may keep playing");
        // Twitch's front page can finish loading after that.
        session.page(Page::Loaded, &mut host);
        session.next_check = Instant::now();
        assert!(!session.tick(&mut host));
        assert_eq!(Some(session.next_check), session.quit_at, "and still ends on time");
        // Asking for a stream in the last moment keeps it open.
        session.command(ToPlayer::Watch { channel: "a".into() }, &mut host);
        assert!(host.visible && !tick(&mut session, &mut host));
    }
}
