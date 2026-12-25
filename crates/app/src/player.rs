//! The app's side of the player window, which is a process of its own.

use crate::hub::{Hub, SignIn};
use anyhow::{Context as _, Result};
use chat_core::Command;
use gpui::{Context, Task};
use player_link::{FromPlayer, Saved, ToPlayer};
use std::{
    io::{BufReader, Write},
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
    rc::Rc,
};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

/// A running player: where to write, and what it says until it closes.
pub type Running = (Box<dyn Write>, UnboundedReceiver<FromPlayer>);

pub struct Player {
    pub start: Rc<dyn Fn() -> Result<Running>>,
    running: Option<(Box<dyn Write>, Task<()>)>,
    /// The channel in the player window.
    pub channel: Option<String>,
    /// As of the last time the player looked.
    pub signed_in: bool,
    pub signing_in: bool,
    /// The app's own sign-in is waiting for an answer in the player window.
    approving: bool,
    pub problem: Option<String>,
}

impl Player {
    pub fn new(saved: PathBuf) -> Self {
        Self {
            signed_in: Saved::load(&saved).signed_in,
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
    let (input, output) = child.stdin.take().zip(child.stdout.take()).context("no pipes")?;
    let (tx, rx) = unbounded_channel();
    std::thread::spawn(move || {
        for message in player_link::receive(BufReader::new(output)) {
            if tx.send(message).is_err() {
                break;
            }
        }
        child.wait().ok();
    });
    Ok((Box::new(input), rx))
}

impl Hub {
    /// Opens the player on this channel, or brings it forward.
    pub fn watch(&mut self, channel: &str, cx: &mut Context<Self>) {
        self.to_player(ToPlayer::Watch { channel: channel.into() }, cx);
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

    /// Twitch asks the user to approve this app. In the player window that also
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
        if let Some((input, _)) = &mut self.player.running
            && player_link::send(input, message).is_ok()
        {
            return true;
        }
        // Not running, or it just closed and that hasn't been noticed yet.
        self.player_closed(cx);
        let result = (self.player.start)().and_then(|(mut input, events)| {
            player_link::send(&mut input, message)?;
            Ok((input, listen(events, cx)))
        });
        match result {
            Ok(running) => self.player.running = Some(running),
            Err(error) => {
                let text = format!("{error:#}");
                if let ToPlayer::Watch { channel } = message {
                    self.notice(channel.clone(), text.clone(), true, cx);
                }
                self.player.problem = Some(text);
            }
        }
        self.player.is_open()
    }

    fn from_player(&mut self, message: FromPlayer, cx: &mut Context<Self>) {
        match message {
            FromPlayer::Showing { channel } => {
                self.player.channel = Some(channel);
                self.player.signing_in = false;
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

    fn player_closed(&mut self, cx: &mut Context<Self>) {
        self.player.running = None;
        self.player.channel = None;
        self.player.signing_in = false;
        // Closing the window is how the user says no to approving.
        if std::mem::take(&mut self.player.approving) && self.sign_in == SignIn::Waiting {
            self.command(Command::CancelSignIn);
            self.sign_in = SignIn::Out;
        }
        cx.notify();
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
