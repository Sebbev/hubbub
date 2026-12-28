//! The app's side of the player. It is docked in the main window (see `stage.rs`),
//! or a window and process of its own: always on Linux, and on Windows if the user
//! wants that.

use crate::stage::OpenPage;
use crate::{
    hub::{Hub, SignIn},
    windows,
};
use anyhow::{Context as _, Result};
use chat_core::Command;
use gpui::{Context, Task};
use player_link::{FromPlayer, Saved, ToPlayer};
use std::{
    io::BufReader,
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
    rc::Rc,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// Passes a message on, and returns whether it got there.
pub type Sender = Box<dyn FnMut(&ToPlayer) -> bool>;

/// A running player: how to reach it, and what it says until it closes.
pub type Running = (Sender, UnboundedReceiver<FromPlayer>);

/// The player's end of a docked one, waiting for the main window to take it.
pub struct Dock {
    pub commands: UnboundedReceiver<ToPlayer>,
    pub says: UnboundedSender<FromPlayer>,
}

pub struct Player {
    /// Whether the player is part of the main window.
    pub docked: bool,
    pub dock: Option<Dock>,
    /// Makes the web view of a docked player.
    pub open_page: Rc<OpenPage>,
    /// What the player remembers. Its web profile goes with this file.
    pub saved: PathBuf,
    /// Starts a player that isn't docked.
    pub start: Rc<dyn Fn() -> Result<Running>>,
    running: Option<(Sender, Task<()>)>,
    /// The channel in the player.
    pub channel: Option<String>,
    /// As of the last time the player looked.
    pub signed_in: bool,
    pub signing_in: bool,
    /// The app's own sign-in is waiting for an answer in the player.
    approving: bool,
    pub problem: Option<String>,
}

impl Player {
    /// `inside` is whether the user wants it in the main window on Windows.
    pub fn new(saved: PathBuf, inside: bool) -> Self {
        // Only macOS lets GPUI show a web view among its own drawing. On Windows
        // it lies on top, see `inside.rs`.
        let docked = cfg!(target_os = "macos") || cfg!(windows) && inside;
        // Each kind has its own web profile on macOS, so also its own sign-in.
        let mac = cfg!(target_os = "macos");
        let saved = if mac { saved.with_file_name("docked.json") } else { saved };
        Self {
            docked,
            dock: None,
            open_page: Rc::new(crate::stage::open_page),
            signed_in: Saved::load(&saved).signed_in,
            saved: saved.clone(),
            start: Rc::new(move || start(&saved)),
            running: None,
            channel: None,
            signing_in: false,
            approving: false,
            problem: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.running.is_some()
    }
}

/// Next to the app itself, or in its own bundle inside the app's on macOS.
fn program() -> Result<PathBuf> {
    let folder = std::env::current_exe()?.parent().context("no folder")?.to_owned();
    let name = format!("player{}", std::env::consts::EXE_SUFFIX);
    let bundled = folder.join("../Helpers/Hubbub Player.app/Contents/MacOS").join(&name);
    [bundled, folder.join(name)]
        .into_iter()
        .find(|p| p.is_file())
        .context("The player is missing from this installation")
}

fn start(saved: &Path) -> Result<Running> {
    let mut child = Process::new(program()?)
        .arg(saved)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("The player could not be started")?;
    let (mut input, output) = child.stdin.take().zip(child.stdout.take()).context("no pipes")?;
    let (tx, rx) = unbounded_channel();
    std::thread::spawn(move || {
        for message in player_link::receive(BufReader::new(output)) {
            if tx.send(message).is_err() {
                break;
            }
        }
        child.wait().ok();
    });
    Ok((Box::new(move |message| player_link::send(&mut input, message).is_ok()), rx))
}

impl Hub {
    /// Opens the player on this channel. If it already shows it, a docked player
    /// closes and a window comes forward.
    pub fn watch(&mut self, channel: &str, cx: &mut Context<Self>) {
        let player = &self.player;
        let same = player.channel.as_deref() == Some(channel);
        if player.docked && same && !player.signing_in && !player.approving {
            return self.player_closed(cx);
        }
        self.to_player(ToPlayer::Watch { channel: channel.into() }, cx);
    }

    /// Whether the next stream is in the main window, on Windows.
    #[cfg(windows)]
    pub fn put_player_inside(&mut self, inside: bool, cx: &mut Context<Self>) {
        self.player_closed(cx);
        self.player.docked = inside;
        self.change(cx, |s| s.player.inside = inside);
    }

    /// The user went to another chat.
    pub fn follow(&mut self, channel: &str, cx: &mut Context<Self>) {
        let other = self.player.channel.as_deref().is_some_and(|c| c != channel);
        if self.settings.player.follow && self.player.is_open() && other {
            self.to_player(ToPlayer::Follow { channel: channel.into() }, cx);
        }
    }

    pub fn player_sign_in(&mut self, cx: &mut Context<Self>) {
        self.player.signing_in = self.to_player(ToPlayer::SignIn, cx);
    }

    pub fn player_sign_out(&mut self, cx: &mut Context<Self>) {
        self.to_player(ToPlayer::SignOut, cx);
    }

    /// Twitch asks the user to approve this app. In the player that also
    /// signs the player in, so it only has to be done once.
    pub fn open_approval(&mut self, url: String, cx: &mut Context<Self>) {
        self.player.approving = self.settings.player.approve_here
            && self.to_player(ToPlayer::Approve { url: url.clone() }, cx);
        if !self.player.approving {
            cx.open_url(&url);
        }
    }

    /// The app's own sign-in ended, one way or another.
    pub fn approval_done(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.player.approving) && self.player.is_open() {
            self.to_player(ToPlayer::ApproveDone, cx);
        }
    }

    pub fn is_approving(&self) -> bool {
        self.player.approving
    }

    /// Starts the player if needed. Returns whether it got the message.
    fn to_player(&mut self, message: ToPlayer, cx: &mut Context<Self>) -> bool {
        self.player.problem = None;
        cx.notify();
        let sent = self.pass_on(&message, cx);
        // Counts from now, or the same stream could be asked for twice.
        if sent && let ToPlayer::Watch { channel } | ToPlayer::Follow { channel } = message {
            self.player.channel = Some(channel);
        }
        sent
    }

    fn pass_on(&mut self, message: &ToPlayer, cx: &mut Context<Self>) -> bool {
        if let Some((send, _)) = &mut self.player.running
            && send(message)
        {
            return true;
        }
        // Not running, or it just closed and that hasn't been noticed yet.
        self.player_closed(cx);
        let started = if self.player.docked { Ok(self.dock(cx)) } else { (self.player.start)() };
        let result = started.and_then(|(mut send, events)| {
            anyhow::ensure!(send(message), "The player closed right away");
            Ok((send, listen(events, cx)))
        });
        match result {
            Ok(running) => self.player.running = Some(running),
            Err(error) => {
                let channel = match message {
                    ToPlayer::Watch { channel } => Some(channel.clone()),
                    _ => None,
                };
                self.player_failed(channel, format!("{error:#}"), cx);
            }
        }
        self.player.is_open()
    }

    pub fn player_failed(&mut self, channel: Option<String>, why: String, cx: &mut Context<Self>) {
        if let Some(channel) = channel {
            self.notice(channel, why.clone(), true, cx);
        }
        self.player.problem = Some(why);
        cx.notify();
    }

    /// Leaves the player for the main window to pick up, once there is one.
    fn dock(&mut self, cx: &mut Context<Self>) -> Running {
        let ((to_player, commands), (says, events)) = (unbounded_channel(), unbounded_channel());
        self.player.dock = Some(Dock { commands, says });
        cx.defer(windows::open_main);
        (Box::new(move |message| to_player.send(message.clone()).is_ok()), events)
    }

    fn from_player(&mut self, message: FromPlayer, cx: &mut Context<Self>) {
        match message {
            FromPlayer::Showing { channel } => {
                self.player.channel = Some(channel);
                self.player.signing_in = false;
                self.gave_up_approving();
            }
            FromPlayer::SignedIn { yes } => {
                self.player.signed_in = yes;
                self.player.signing_in &= !yes;
            }
            FromPlayer::Link { url } => {
                if url.starts_with("https://") {
                    cx.open_url(&url);
                }
            }
        }
        cx.notify();
    }

    /// Also closes it, if it is still there.
    pub fn player_closed(&mut self, cx: &mut Context<Self>) {
        self.player.running = None;
        self.player.dock = None;
        self.player.channel = None;
        self.player.signing_in = false;
        self.gave_up_approving();
        cx.notify();
    }

    /// Leaving the page is how the user says no to approving.
    fn gave_up_approving(&mut self) {
        if std::mem::take(&mut self.player.approving) && self.sign_in == SignIn::Waiting {
            self.command(Command::CancelSignIn);
            self.sign_in = SignIn::Out;
        }
    }
}

fn listen(mut events: UnboundedReceiver<FromPlayer>, cx: &mut Context<Hub>) -> Task<()> {
    cx.spawn(async move |hub, cx| {
        while let Some(message) = events.recv().await {
            if hub.update(cx, |hub, cx| hub.from_player(message, cx)).is_err() {
                return;
            }
        }
        hub.update(cx, |hub, cx| hub.player_closed(cx)).ok();
    })
}
