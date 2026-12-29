//! The state every window shares. It lives as long as the app does, so chats
//! keep running with all windows closed.

use crate::{
    card::UserCard,
    images::ImageStore,
    keys,
    my_stream::Own,
    player::Player,
    previews::Previews,
    row::{self, Row, RowStyle},
    theme::{self, Palette},
    updates::Updates,
};
use chat_core::{
    Command, Emote, EmoteIndex, EmoteSet, Event, Message, MessageLog, Settings,
    auth::{Account, Tools},
    badges::BadgeIndex,
    eventsub::{Held, ModEvent},
    helix::{Channel as TwitchChannel, LiveList, ModAction, Person, Stream, UnbanRequest},
    mentions::{Hidden, in_quiet_hours},
    message::{Kind, User},
    notes::Notes,
    settings::{Animation, Appearance, MENTIONS, Paths, StreamerMode, Workspace},
};
use gpui::{
    AnyWindowHandle, App, AppContext, Context, Entity, EntityId, EventEmitter, Global, Pixels,
    Point, RenderImage, SystemNotification, WeakEntity, px,
};
use image::Frame;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    fs,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

pub struct Channel {
    pub login: String,
    pub id: Option<String>,
    pub log: MessageLog<Rc<Row>>,
    /// Totals since start, so each view can catch up with what it missed.
    pub added: u64,
    pub dropped: u64,
    pub emotes: Arc<EmoteIndex>,
    /// Twitch emotes the user may only send here, because they follow the channel.
    pub follower_emotes: Vec<Arc<Emote>>,
    pub badges: Arc<BadgeIndex>,
    /// Everyone seen here, by login.
    pub people: HashMap<String, User>,
    pub unread: usize,
    pub mentions: usize,
    pub style: Rc<RowStyle>,
    hidden: Rc<Hidden>,
}

/// Only rows near the end keep their shaped text once they scroll by.
const KEEP_LAYOUTS: usize = 150;
const MAX_PEOPLE: usize = 5_000;

impl Channel {
    pub fn row(&self, id: &str) -> Option<(usize, &Rc<Row>)> {
        let len = self.log.len();
        let found = self.log.iter().rev().position(|r| r.message.borrow().id == id)?;
        let ix = len - 1 - found;
        Some((ix, self.log.get(ix)?))
    }

    fn push(&mut self, messages: Vec<Message>) {
        let before = self.log.len();
        for message in &messages {
            if !message.user.login.is_empty() {
                if self.people.len() >= MAX_PEOPLE {
                    self.people.clear();
                }
                self.people.insert(message.user.login.clone(), message.user.clone());
            }
        }
        let count = messages.len() as u64;
        let first = self.added;
        let rows: Vec<_> = messages
            .into_iter()
            .enumerate()
            .map(|(i, m)| {
                let hide = self.hidden.covers(&m);
                let row = Row::new(m, (first + i as u64) % 2 == 1);
                row.hidden.set(hide);
                row
            })
            .collect();
        self.dropped += self.log.extend(rows) as u64;
        self.added += count;
        let passed = self.log.len().saturating_sub(KEEP_LAYOUTS);
        for ix in before.saturating_sub(KEEP_LAYOUTS + count as usize)..passed {
            if let Some(row) = self.log.get(ix) {
                row.forget_layout();
            }
        }
    }
}

#[derive(Clone)]
pub struct Mention {
    pub channel: String,
    pub row: Rc<Row>,
    /// What the user replied.
    pub answer: Option<String>,
}

impl Mention {
    pub fn id(&self) -> String {
        self.row.message.borrow().id.clone()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum QueueItem {
    Held(Held),
    Unban(UnbanRequest),
}

impl QueueItem {
    pub fn id(&self) -> &str {
        match self {
            Self::Held(h) => &h.message_id,
            Self::Unban(r) => &r.id,
        }
    }

    pub fn channel(&self) -> &TwitchChannel {
        match self {
            Self::Held(h) => &h.channel,
            Self::Unban(r) => &r.channel,
        }
    }

    pub fn user(&self) -> User {
        let (id, login, name) = match self {
            Self::Held(h) => (&h.user_id, &h.login, &h.name),
            Self::Unban(r) => (&r.user_id, &r.login, &r.name),
        };
        User { id: id.clone(), login: login.clone(), name: name.clone() }
    }
}

#[derive(Clone)]
struct Undo {
    channel: String,
    channel_id: Option<String>,
    user_id: String,
    label: String,
}

/// Chats whose new windows follow the mouse.
pub struct Carried {
    /// Beside and below each other, as they were in their tab.
    pub columns: Vec<Vec<String>>,
    /// Their windows, for the system, once those are open.
    pub raw: HashMap<String, isize>,
    /// They are back over the main window, so that shows where they will go instead.
    pub back: bool,
}

impl Carried {
    pub fn chats(&self) -> impl Iterator<Item = &String> {
        self.columns.iter().flatten()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum HubEvent {
    /// Bring this chat to the front, e.g. after a notification click.
    Show(String),
    /// This chat with its own window is dragged to there on the screen, if that
    /// is over the main window.
    Incoming(Option<(String, Point<Pixels>)>),
    /// Put it back in the main window, where it was dragged to or in a new tab.
    Dock(String),
    Notice {
        channel: String,
        text: String,
        failed: bool,
        can_undo: bool,
    },
    Person {
        login: String,
        channel: String,
        person: Person,
        picture: Option<Arc<RenderImage>>,
    },
    /// The note about the user with this ID changed.
    Noted(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum SignIn {
    #[default]
    Out,
    Waiting,
    Failed(String),
    In(Account),
}

struct GlobalHub(Entity<Hub>);
impl Global for GlobalHub {}

/// A channel whose streams the user wants to hear about.
struct Air {
    live: bool,
    seen: Option<Instant>,
}

/// A stream that drops out for less than this didn't start anew.
const SAME_STREAM: Duration = Duration::from_secs(600);
/// Starts the tag of notifications about whispers. No channel has a colon.
pub const WHISPER_TAG: &str = "whisper:";

pub struct Hub {
    pub settings: Settings,
    pub paths: Paths,
    /// What the user wrote about people. `None` when the file could not be read.
    notes: Option<Notes>,
    send: Rc<dyn Fn(Command)>,
    pub channels: BTreeMap<String, Entity<Channel>>,
    pub sign_in: SignIn,
    pub connected: bool,
    pub updates: Updates,
    /// Whether this copy can replace itself with a newer one.
    pub can_install: bool,
    pub images: Rc<RefCell<ImageStore>>,
    pub themes: Vec<Palette>,
    pub palette: Palette,
    /// Newest first.
    pub mentions: VecDeque<Mention>,
    /// The channel and ID of the mention that was replied to last.
    answering: Option<(String, String, Instant)>,
    pub queue: Vec<QueueItem>,
    pub moderated: Vec<TwitchChannel>,
    pub queue_problem: Option<String>,
    /// The Twitch emotes the user may send everywhere, by channel.
    pub emote_sets: Vec<EmoteSet>,
    /// The same, all together.
    pub user_emotes: Vec<Arc<Emote>>,
    /// Who is live, as far as anyone asked.
    pub live: BTreeMap<LiveList, Vec<Stream>>,
    pub live_problem: Option<String>,
    pub previews: Rc<RefCell<Previews>>,
    air: HashMap<String, Air>,
    pub hidden: Rc<Hidden>,
    /// Whether a program for streaming runs.
    broadcasting: bool,
    was_streaming: bool,
    /// Who whispered last, by login.
    pub whispered: Option<String>,
    /// Whispers that wait for the stream to end.
    held_whispers: Vec<String>,
    undo: Vec<Undo>,
    /// Queue items decided here that Twitch hasn't confirmed yet.
    resolving: Vec<QueueItem>,
    /// Which chats each window shows, and whether that window has focus.
    viewers: HashMap<EntityId, (HashSet<String>, bool)>,
    notified: HashMap<String, Instant>,
    /// Problems worth a banner, such as a broken settings file.
    pub problems: Vec<String>,
    /// A settings file that could not be read must not be overwritten.
    keep_file: bool,
    saved_at: Option<SystemTime>,
    style_revision: u64,
    animating: bool,
    pub main_window: Option<AnyWindowHandle>,
    /// Whether there is a tray icon, or on macOS one in the menu bar.
    pub tray: bool,
    pub popouts: HashMap<String, AnyWindowHandle>,
    /// User popups with a window of their own.
    pub cards: Vec<(WeakEntity<UserCard>, AnyWindowHandle)>,
    /// The chats that were dragged out of the main window, until they are let go.
    pub carried: Option<Carried>,
    pub player: Player,
    pub own: Own,
}

impl EventEmitter<HubEvent> for Hub {}

impl Hub {
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalHub>().0.clone()
    }

    /// `loaded` is the settings file, or why it could not be read.
    pub fn install(
        paths: Paths,
        loaded: anyhow::Result<Settings>,
        send: Rc<dyn Fn(Command)>,
        cx: &mut App,
    ) -> Entity<Self> {
        let mut problems = Vec::new();
        let keep_file = loaded.is_err();
        let settings = loaded.unwrap_or_else(|error| {
            problems.push(format!("{error:#}. Using default settings until it is fixed."));
            Settings::default()
        });
        let (themes, bad) = theme::all(&paths.themes);
        problems.extend(bad);
        problems.extend(keys::apply(None, &settings, cx));
        let notes = Notes::load(&paths.notes)
            .inspect_err(|error| problems.push(format!("{error:#}. They are left as they are.")))
            .ok();
        let inside = settings.player.inside;
        let hub = cx.new(|cx| {
            let mut hub = Self {
                images: Rc::new(
                    ImageStore::new(settings.performance.emote_memory_mb, send.clone()).into(),
                ),
                previews: Rc::new(Previews::new(send.clone()).into()),
                saved_at: modified(&paths),
                palette: pick(&themes, &settings.appearance),
                settings,
                player: Player::new(paths.player.clone(), inside),
                paths,
                notes,
                send,
                channels: BTreeMap::new(),
                sign_in: SignIn::Out,
                connected: false,
                updates: Updates::default(),
                can_install: false,
                themes,
                mentions: VecDeque::new(),
                answering: None,
                queue: Vec::new(),
                moderated: Vec::new(),
                queue_problem: None,
                emote_sets: Vec::new(),
                user_emotes: Vec::new(),
                live: BTreeMap::new(),
                live_problem: None,
                air: HashMap::new(),
                hidden: Rc::default(),
                broadcasting: false,
                was_streaming: false,
                whispered: None,
                held_whispers: Vec::new(),
                undo: Vec::new(),
                resolving: Vec::new(),
                viewers: HashMap::new(),
                notified: HashMap::new(),
                problems,
                keep_file,
                style_revision: 0,
                animating: false,
                main_window: None,
                // Linux finds out later.
                tray: cfg!(any(target_os = "macos", windows)),
                popouts: HashMap::new(),
                cards: Vec::new(),
                carried: None,
                own: Own::default(),
            };
            hub.was_streaming = hub.streaming();
            hub.update_hidden(cx);
            hub.sync_channels(cx);
            hub
        });
        let palette = hub.read(cx).palette.clone();
        theme::apply(&palette, cx);
        cx.set_global(GlobalHub(hub.clone()));
        hub
    }

    pub fn command(&self, command: Command) {
        (self.send)(command);
    }

    pub fn account(&self) -> Option<&Account> {
        match &self.sign_in {
            SignIn::In(account) => Some(account),
            _ => None,
        }
    }

    pub fn start_sign_in(&mut self, tools: Tools, cx: &mut Context<Self>) {
        self.sign_in = SignIn::Waiting;
        self.command(Command::SignIn(tools));
        cx.notify();
    }

    pub fn cancel_sign_in(&mut self, cx: &mut Context<Self>) {
        self.command(Command::CancelSignIn);
        self.sign_in = SignIn::Out;
        self.approval_done(cx);
        cx.notify();
    }

    // Notes

    /// What the user wrote about someone. `None` if notes don't work at all.
    pub fn note(&self, user_id: &str) -> Option<&str> {
        self.notes.as_ref().map(|notes| notes.get(user_id).unwrap_or_default())
    }

    /// Everyone there is a note about, and the note.
    pub fn noted(&self) -> Vec<(User, &str)> {
        self.notes.as_ref().map(Notes::people).unwrap_or_default()
    }

    /// By the ID of who they are about. None while viewers could see them.
    fn shown_notes(&self) -> HashMap<String, String> {
        let notes = self.notes.as_ref().filter(|_| !self.streaming());
        let all = notes.into_iter().flat_map(Notes::all);
        all.map(|(id, text)| (id.to_owned(), text.to_owned())).collect()
    }

    pub fn set_note(&mut self, user: &User, text: &str, cx: &mut Context<Self>) {
        let Some(notes) = &mut self.notes else { return };
        let before = notes.get(&user.id).map(str::to_owned);
        if let Err(error) = notes.set(user, text) {
            self.problems.push(format!("The note could not be saved: {error:#}"));
            cx.notify();
        }
        if before.as_deref() != self.notes.as_ref().and_then(|notes| notes.get(&user.id)) {
            // The chat marks who has one.
            self.restyle(cx);
            cx.notify();
        }
        cx.emit(HubEvent::Noted(user.id.clone()));
    }

    // Settings

    /// The only way settings change: takes effect everywhere at once, then saves.
    pub fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Settings)) {
        let before = self.settings.clone();
        edit(&mut self.settings);
        self.settings.sanitize();
        if self.settings == before {
            return;
        }
        self.apply(before, cx);
        if !self.keep_file {
            if let Err(error) = self.settings.save(&self.paths.settings) {
                self.problems = vec![format!("Settings could not be saved: {error:#}")];
            }
            self.saved_at = modified(&self.paths);
        }
    }

    fn apply(&mut self, before: Settings, cx: &mut Context<Self>) {
        let now = &self.settings;
        if now.appearance != before.appearance {
            self.palette = pick(&self.themes, &now.appearance);
            let palette = self.palette.clone();
            theme::apply(&palette, cx);
        }
        if now.shortcuts != before.shortcuts {
            let bad = keys::apply(Some(&before), now, cx);
            self.problems.extend(bad);
        }
        if now.performance != before.performance {
            self.images.borrow_mut().set_cap_mb(now.performance.emote_memory_mb);
            for channel in self.channels.values() {
                let cap = now.performance.history;
                channel.update(cx, |c, _| c.log.set_cap(cap));
            }
        }
        if now.appearance != before.appearance || now.channels != before.channels {
            self.restyle(cx);
        }
        self.update_hidden(cx);
        self.update_streaming(cx);
        self.command(Command::Settings(Box::new(self.settings.clone())));
        self.sync_channels(cx);
        cx.notify();
        cx.refresh_windows();
    }

    /// Picks up edits made to the file in a text editor.
    pub fn reload_if_changed(&mut self, cx: &mut Context<Self>) {
        let modified = modified(&self.paths);
        if modified == self.saved_at {
            return;
        }
        self.saved_at = modified;
        let (themes, mut problems) = theme::all(&self.paths.themes);
        self.themes = themes;
        match Settings::load(&self.paths.settings) {
            Ok(mut settings) => {
                self.keep_file = false;
                // Open windows own the layout while the app runs.
                settings.workspace = self.settings.workspace.clone();
                let before = std::mem::replace(&mut self.settings, settings);
                self.problems.clear();
                self.apply(before, cx);
            }
            Err(error) => {
                self.keep_file = true;
                problems
                    .push(format!("{error:#}. Keeping the current settings until it is fixed."));
            }
        }
        self.problems.append(&mut problems);
        cx.notify();
    }

    /// Makes every row lay itself out again with the current look.
    fn restyle(&mut self, cx: &mut Context<Self>) {
        self.style_revision += 1;
        for channel in self.channels.values() {
            let (login, badges) = channel.read_with(cx, |c, _| (c.login.clone(), c.badges.clone()));
            let style = Rc::new(self.style(&login, badges));
            channel.update(cx, |c, cx| {
                c.style = style;
                cx.notify();
            });
        }
    }

    fn style(&self, login: &str, badge_art: Arc<BadgeIndex>) -> RowStyle {
        let a = &self.settings.appearance;
        let channel = self.settings.channel(login);
        let font_size = px(channel.font_size.unwrap_or(a.font_size));
        RowStyle {
            revision: self.style_revision,
            palette: self.palette.clone(),
            font: if a.font.is_empty() { ".SystemUIFont".into() } else { a.font.clone().into() },
            font_size,
            emote_height: (font_size * a.emote_scale).round(),
            spacing: px(a.message_spacing),
            timestamps: a.timestamps,
            badges: a.badges,
            badge_art,
            alternate: a.alternate_rows,
            animation: channel.animation.unwrap_or(a.animation),
            hide_removed: self.streaming(),
            notes: self.shown_notes(),
            one_person: false,
        }
    }

    // Hiding

    pub fn hides(&self, login: &str) -> bool {
        self.settings.hide.users.iter().any(|l| l == login)
    }

    pub fn hide(&mut self, login: &str, on: bool, cx: &mut Context<Self>) {
        self.change(cx, |s| {
            s.hide.users.retain(|l| l != login);
            if on {
                s.hide.users.push(login.into());
            }
        });
    }

    fn update_hidden(&mut self, cx: &mut Context<Self>) {
        let me = self.account().map(|a| a.login.as_str());
        let hidden = Hidden::new(&self.settings.hide, me);
        if hidden == *self.hidden {
            return;
        }
        self.hidden = Rc::new(hidden);
        for channel in self.channels.values() {
            channel.update(cx, |c, _| {
                c.hidden = self.hidden.clone();
                c.log.iter().for_each(|r| r.hidden.set(c.hidden.covers(&r.message.borrow())));
            });
        }
        for Mention { row, .. } in &self.mentions {
            row.hidden.set(self.hidden.covers(&row.message.borrow()));
        }
        self.restyle(cx);
    }

    // Streamer mode

    pub fn streaming(&self) -> bool {
        match self.settings.streamer_mode {
            StreamerMode::Auto => self.broadcasting,
            StreamerMode::On => true,
            StreamerMode::Off => false,
        }
    }

    pub fn set_broadcasting(&mut self, on: bool, cx: &mut Context<Self>) {
        self.broadcasting = on;
        self.update_streaming(cx);
    }

    fn update_streaming(&mut self, cx: &mut Context<Self>) {
        let on = self.streaming();
        if on == self.was_streaming {
            return;
        }
        self.was_streaming = on;
        self.restyle(cx);
        if !on {
            for text in std::mem::take(&mut self.held_whispers) {
                self.show_whisper(&text, cx);
            }
        }
        cx.notify();
        cx.refresh_windows();
    }

    /// After sleep the connection to chat is often dead without anyone having closed it.
    pub fn check_connection(&self) {
        // Without a chat there is no connection, and the check would hit the next one.
        if !self.channels.is_empty() {
            self.command(Command::CheckConnection);
        }
    }

    // Channels going live

    pub fn check_live(&self) {
        let wanted = &self.settings.notify.live;
        if !wanted.is_empty() && self.account().is_some() {
            self.command(Command::CheckLive(wanted.clone()));
        }
    }

    pub fn tell_when_live(&mut self, login: &str, on: bool, cx: &mut Context<Self>) {
        self.change(cx, |s| {
            s.notify.live.retain(|l| l != login);
            if on {
                s.notify.live.push(login.into());
            }
        });
    }

    fn on_air(&mut self, asked: Vec<String>, streams: Vec<Stream>, cx: &mut Context<Self>) {
        self.air.retain(|login, _| self.settings.notify.live.contains(login));
        for login in asked {
            let stream = streams.iter().find(|s| s.login == login);
            let seen = stream.map(|_| Instant::now());
            let before = self.air.insert(login.clone(), Air { live: stream.is_some(), seen });
            // The first answer only says how things already were.
            let Some(before) = before else { continue };
            let Some(stream) = stream else {
                self.air.insert(login, Air { live: false, seen: before.seen });
                continue;
            };
            if !before.live && before.seen.is_none_or(|t| t.elapsed() > SAME_STREAM) {
                let about = [stream.title.as_str(), stream.game.as_str()];
                let about: Vec<_> = about.into_iter().filter(|t| !t.is_empty()).collect();
                self.show_notification(
                    login,
                    format!("{} is live", stream.name),
                    about.join(" · "),
                    cx,
                );
            }
        }
    }

    pub fn set_workspace(&mut self, workspace: Workspace, cx: &mut Context<Self>) {
        self.change(cx, |s| s.workspace = workspace);
    }

    fn sync_channels(&mut self, cx: &mut Context<Self>) {
        let wanted: BTreeSet<String> = self.settings.workspace.channels();
        let have: BTreeSet<String> = self.channels.keys().cloned().collect();
        if wanted == have {
            return;
        }
        self.channels.retain(|login, _| wanted.contains(login));
        for login in wanted.difference(&have) {
            let channel = Channel {
                login: login.clone(),
                id: None,
                log: MessageLog::new(self.settings.performance.history),
                added: 0,
                dropped: 0,
                emotes: Arc::default(),
                follower_emotes: Vec::new(),
                badges: Arc::default(),
                people: HashMap::new(),
                unread: 0,
                mentions: 0,
                style: Rc::new(self.style(login, Arc::default())),
                hidden: self.hidden.clone(),
            };
            self.channels.insert(login.clone(), cx.new(|_| channel));
        }
        self.command(Command::SetChannels(wanted));
    }

    // Writing

    pub fn say(
        &mut self,
        channel: &str,
        text: String,
        reply_to: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.answering = None;
        if let Some(id) = &reply_to
            && let Some(mention) = self.mentions.iter_mut().find(|m| m.id() == *id)
        {
            mention.answer = Some(text.clone());
            self.answering = Some((channel.to_owned(), id.clone(), Instant::now()));
            cx.notify();
        }
        self.command(Command::Send { channel: channel.into(), text, reply_to });
    }

    /// What the user replied to the mention with this ID.
    pub fn answer_to(&self, id: &str) -> Option<&String> {
        self.mentions.iter().find(|m| m.id() == id)?.answer.as_ref()
    }

    /// Like in its chat, without what would make them all look alike.
    pub fn style_for_mentions(&self, login: &str, cx: &App) -> RowStyle {
        let style = match self.channels.get(login) {
            Some(channel) => (*channel.read(cx).style).clone(),
            None => self.style(login, Arc::default()),
        };
        RowStyle { alternate: false, animation: Animation::Never, ..style }
    }

    // Who sees what

    pub fn set_viewer(
        &mut self,
        view: EntityId,
        channels: HashSet<String>,
        focused: bool,
        cx: &mut Context<Self>,
    ) {
        for login in &channels {
            if let Some(channel) = self.channels.get(login) {
                let seen = channel.read(cx);
                if seen.unread > 0 || (focused && seen.mentions > 0) {
                    channel.update(cx, |c, _| {
                        c.unread = 0;
                        if focused {
                            c.mentions = 0;
                        }
                    });
                    cx.notify();
                }
            }
        }
        // Whoever sees the mentions has seen those of all chats.
        if focused && channels.contains(MENTIONS) && self.unread_mentions(cx) > 0 {
            for channel in self.channels.values() {
                channel.update(cx, |c, _| c.mentions = 0);
            }
            cx.notify();
        }
        self.viewers.insert(view, (channels, focused));
    }

    pub fn remove_viewer(&mut self, view: EntityId) {
        self.viewers.remove(&view);
    }

    fn visible(&self, login: &str) -> bool {
        self.viewers.values().any(|(channels, _)| channels.contains(login))
    }

    fn being_read(&self, login: &str) -> bool {
        self.viewers.values().any(|(channels, focused)| *focused && channels.contains(login))
    }

    pub fn unread_mentions(&self, cx: &App) -> usize {
        self.channels.values().map(|c| c.read(cx).mentions).sum()
    }

    /// At most one redraw every 33 ms for all animated emotes together.
    pub fn animate(this: &Entity<Self>, cx: &mut App) {
        if this.update(cx, |hub, _| std::mem::replace(&mut hub.animating, true)) {
            return;
        }
        let hub = this.clone();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(33)).await;
            cx.update(|cx| {
                hub.update(cx, |hub, _| hub.animating = false);
                cx.refresh_windows();
            });
        })
        .detach();
    }

    // Moderation

    pub fn can_moderate(&self, login: &str) -> bool {
        self.account().is_some_and(|a| {
            a.can_moderate()
                && (a.login == login || self.moderated.iter().any(|c| c.login == login))
        })
    }

    /// Why the user can't moderate here.
    pub fn no_moderating(&self) -> &'static str {
        match self.account() {
            Some(account) if account.can_moderate() => "You don't moderate this channel",
            Some(_) => "Turn on mod tools in Settings, Account first",
            None => "Sign in to moderate",
        }
    }

    pub fn moderate(
        &mut self,
        channel: &str,
        channel_id: Option<String>,
        action: ModAction,
        label: String,
    ) {
        self.command(Command::Moderate { channel: channel.into(), channel_id, action, label });
    }

    /// Removes the item at once; it comes back if Twitch says no.
    pub fn resolve(&mut self, item: &QueueItem, approve: bool, cx: &mut Context<Self>) {
        let (action, label) = match item {
            QueueItem::Held(held) => (
                ModAction::AutoMod { message_id: held.message_id.clone(), allow: approve },
                format!(
                    "{} message from {}",
                    if approve { "Allowed" } else { "Denied" },
                    held.name
                ),
            ),
            QueueItem::Unban(request) => (
                ModAction::UnbanRequest {
                    request_id: request.id.clone(),
                    approve,
                    note: String::new(),
                },
                format!(
                    "{} {}",
                    if approve { "Unbanned" } else { "Kept the ban on" },
                    request.name
                ),
            ),
        };
        let channel = item.channel().clone();
        self.queue.retain(|i| i.id() != item.id());
        self.resolving.push(item.clone());
        self.moderate(&channel.login, Some(channel.id), action, label);
        cx.notify();
    }

    pub fn undo_last(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(undo) = self.undo.pop() else { return false };
        let action = ModAction::Unban { user_id: undo.user_id };
        self.moderate(&undo.channel, undo.channel_id, action, format!("Undone: {}", undo.label));
        cx.notify();
        true
    }

    // Events from the core

    pub fn handle(&mut self, events: Vec<Event>, cx: &mut Context<Self>) {
        for event in events {
            self.event(event, cx);
        }
        cx.notify();
    }

    fn update_channel(
        &self,
        login: &str,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut Channel),
    ) {
        if let Some(channel) = self.channels.get(login) {
            channel.update(cx, |channel, cx| {
                update(channel);
                cx.notify();
            });
        }
    }

    pub fn notice(&self, channel: String, text: String, failed: bool, cx: &mut Context<Self>) {
        cx.emit(HubEvent::Notice { channel, text, failed, can_undo: false });
    }

    fn event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Connection { connected } => self.connected = connected,
            Event::Messages { channel, messages } => self.messages(channel, messages, cx),
            Event::History { channel, messages } => self.history(channel, messages, cx),
            Event::MessageDeleted { channel, message_id } => {
                self.update_channel(&channel, cx, |c| {
                    if let Some((_, row)) = c.row(&message_id) {
                        row.deleted.set(true);
                    }
                });
            }
            Event::UserCleared { channel, user_id, login, seconds } => {
                self.update_channel(&channel, cx, |c| {
                    for row in c.log.iter().filter(|r| r.message.borrow().user.id == user_id) {
                        row.deleted.set(true);
                    }
                    let name = c.people.get(&login).map_or(login, |u| u.name.clone());
                    let text = match seconds {
                        Some(s) => format!("{name} was timed out for {}", human(s)),
                        None => format!("{name} was banned"),
                    };
                    c.push(vec![Message::local(text)]);
                });
            }
            Event::ChatCleared { channel } => self.update_channel(&channel, cx, |c| {
                c.log.iter().for_each(|row| row.deleted.set(true));
                c.push(vec![Message::local("A moderator cleared the chat")]);
            }),
            Event::ChannelReady { channel, id } => {
                self.update_channel(&channel, cx, |c| c.id = Some(id));
            }
            Event::ChannelProblem { channel, text } => {
                self.update_channel(&channel, cx, |c| c.push(vec![Message::local(text)]));
            }
            Event::Emotes { channel, index } => self.update_channel(&channel, cx, |c| {
                c.log.iter().for_each(|row| row.apply_emotes(&index));
                c.emotes = index;
            }),
            Event::Badges { channel, index } => {
                let Some(entity) = self.channels.get(&channel).cloned() else { return };
                entity.update(cx, |c, _| c.badges = index);
                self.restyle(cx);
                cx.refresh_windows();
            }
            Event::UserEmotes(sets) => {
                self.user_emotes = sets.iter().flat_map(|s| s.emotes.iter().cloned()).collect();
                self.emote_sets = sets;
            }
            Event::FollowerEmotes { channel, emotes } => {
                self.update_channel(&channel, cx, |c| c.follower_emotes = emotes);
            }
            Event::Image { key, height, result } => {
                self.images.borrow_mut().loaded(key, height, result);
                cx.refresh_windows();
            }
            Event::Preview { login, result } => {
                let old = self.previews.borrow_mut().loaded(&login, result);
                old.into_iter().for_each(|image| cx.drop_image(image, None));
            }
            Event::Person { login, channel, person, picture } => {
                let frame = picture.and_then(|p| p.frames.into_iter().next());
                let picture = frame.map(|f| Arc::new(RenderImage::new(vec![Frame::new(f.bgra)])));
                cx.emit(HubEvent::Person { login, channel, person, picture });
            }
            Event::OpenBrowser(url) => self.open_approval(url, cx),
            Event::SignedIn(account) => {
                // Signing in again as the same person keeps what is known.
                if self.own.whose != account.id {
                    self.own.restart(account.id.clone());
                }
                self.sign_in = SignIn::In(account);
                self.update_hidden(cx);
                self.check_live();
                self.approval_done(cx);
            }
            Event::SignedOut { reason } => {
                self.sign_in = reason.map_or(SignIn::Out, SignIn::Failed);
                self.approval_done(cx);
                self.queue.clear();
                self.moderated.clear();
                self.undo.clear();
                self.user_emotes.clear();
                self.emote_sets.clear();
                self.live.clear();
                self.live_problem = None;
                self.prune_previews(cx);
                self.air.clear();
                self.whispered = None;
                self.held_whispers.clear();
                self.own.restart(String::new());
                self.update_hidden(cx);
            }
            Event::OnAir { asked, streams } => self.on_air(asked, streams, cx),
            Event::Uptime { channel, since } => {
                let since = since.and_then(|s| chrono::DateTime::parse_from_rfc3339(&s).ok());
                let text = match since {
                    Some(since) => {
                        let seconds = chrono::Utc::now().signed_duration_since(since).num_seconds();
                        format!("{channel} has been live for {}", human(seconds.max(0) as u32))
                    }
                    None => format!("{channel} isn't live"),
                };
                self.update_channel(&channel, cx, |c| c.push(vec![Message::local(text)]));
            }
            Event::Clipped { channel, url } => {
                let text = "Clip made. You can trim it on the page that opened in your browser.";
                self.update_channel(&channel, cx, |c| c.push(vec![Message::local(text)]));
                cx.open_url(&url);
            }
            Event::Whispered { channel, to, text } => {
                let text = format!("Whisper to {to}: {text}");
                self.update_channel(&channel, cx, |c| c.push(vec![Message::local(text)]));
            }
            Event::Whisper { from, text } => self.whisper(from, text, cx),
            // An answer can come after signing out.
            Event::Live { .. } if self.account().is_none() => {}
            Event::Live { list, result } => match result {
                Ok(streams) => {
                    self.live.insert(list, streams);
                    self.live_problem = None;
                    self.prune_previews(cx);
                }
                Err(error) => {
                    self.live_problem = Some(format!("Could not see who is live: {error:#}"));
                }
            },
            Event::ModQueue(event) => self.mod_event(event),
            event @ (Event::MyStream(_)
            | Event::StreamEdited { .. }
            | Event::Categories { .. }
            | Event::Marked(_)
            | Event::PastActivity(_)) => self.own_event(event),
            event @ (Event::UpdateChecked(_)
            | Event::UpdateProgress(_)
            | Event::UpdateDownloaded(_)) => self.update_event(event, cx),
            Event::Shown { action, result } => self.shown(action, result, cx),
            Event::Done { channel, action, label } => self.done(channel, action, label, cx),
            Event::Failed { channel, action, text } => {
                // Not answered after all.
                if action.is_none()
                    && let Some((_, id, at)) = self.answering.take_if(|(to, ..)| *to == channel)
                    && at.elapsed() < Duration::from_secs(30)
                    && let Some(mention) = self.mentions.iter_mut().find(|m| m.id() == id)
                {
                    mention.answer = None;
                }
                // Put a queue item back if deciding on it failed.
                if let Some(
                    ModAction::AutoMod { message_id: id, .. }
                    | ModAction::UnbanRequest { request_id: id, .. },
                ) = &action
                    && let Some(at) = self.resolving.iter().position(|i| i.id() == id)
                {
                    self.queue.push(self.resolving.remove(at));
                    self.queue_problem = Some(text.clone());
                }
                // The panel shows it, as that chat may not even be open.
                if action.is_some_and(|a| self.own_mode(&channel, &a).is_some()) {
                    self.own.problem = Some(text.clone());
                }
                self.notice(channel, text, true, cx);
            }
        }
    }

    /// Forgets the pictures of channels that are no longer listed.
    fn prune_previews(&self, cx: &mut Context<Self>) {
        let listed: HashSet<&str> = self.live.values().flatten().map(|s| &*s.login).collect();
        let gone = self.previews.borrow_mut().keep(|login| listed.contains(login));
        gone.into_iter().for_each(|image| cx.drop_image(image, None));
    }

    fn whisper(&mut self, from: User, text: String, cx: &mut Context<Self>) {
        if self.hidden.covers_text(&from.login, &text) {
            return;
        }
        let line = format!("Whisper from {}: {text}", from.name);
        if self.streaming() {
            self.held_whispers.push(line);
        } else {
            self.show_whisper(&line, cx);
            let tag = format!("{WHISPER_TAG}{}", from.login);
            self.show_notification(tag, format!("{} whispered", from.name), text, cx);
        }
        self.whispered = Some(from.login);
    }

    /// Whispers belong to no chat, so they show in all of them.
    fn show_whisper(&self, text: &str, cx: &mut Context<Self>) {
        for login in self.channels.keys() {
            let message = Message { kind: Kind::Notice, ..Message::local(text) };
            self.update_channel(login, cx, |c| c.push(vec![message]));
        }
    }

    fn done(&mut self, channel: String, action: ModAction, label: String, cx: &mut Context<Self>) {
        let mut can_undo = false;
        if let Some(mode) = self.own_mode(&channel, &action) {
            self.own.problem = None;
            self.own.stream.iter_mut().for_each(|s| s.modes.set(mode));
        }
        match action {
            ModAction::Timeout { user_id, .. } | ModAction::Ban { user_id, .. } => {
                let known = self.moderated.iter().find(|c| c.login == channel);
                let channel_id = known.map(|c| c.id.clone());
                let (channel, label) = (channel.clone(), label.clone());
                self.undo.push(Undo { channel, channel_id, user_id, label });
                can_undo = true;
            }
            ModAction::AutoMod { message_id: id, .. }
            | ModAction::UnbanRequest { request_id: id, .. } => {
                self.resolving.retain(|i| i.id() != id);
                self.queue_problem = None;
            }
            _ => {}
        }
        cx.emit(HubEvent::Notice { channel, text: label, failed: false, can_undo });
    }

    fn mod_event(&mut self, event: ModEvent) {
        match event {
            ModEvent::Reset { channels } => {
                self.moderated = channels;
                self.queue.clear();
                self.queue_problem = None;
            }
            ModEvent::Moderates { channels } => {
                self.queue.retain(|i| channels.iter().any(|c| c.id == i.channel().id));
                self.moderated = channels;
            }
            ModEvent::Held(held) => self.enqueue(QueueItem::Held(held)),
            ModEvent::UnbanRequested(request) => self.enqueue(QueueItem::Unban(request)),
            ModEvent::HeldResolved { message_id: id }
            | ModEvent::UnbanResolved { request_id: id } => {
                self.queue.retain(|i| i.id() != id);
            }
            ModEvent::Problem(text) => self.queue_problem = Some(text),
            ModEvent::Activity(activity) => self.new_activity(activity),
            ModEvent::RaidSent { to, viewers } => self.raid_sent(&to, viewers),
            ModEvent::Vote(vote) => self.own.new_vote(vote),
            ModEvent::AdBreak { seconds } => self.ad_break(seconds),
            ModEvent::Feed(state) => self.feed_works(state),
            // Comes as an event of its own.
            ModEvent::Whisper { .. } => {}
        }
    }

    fn enqueue(&mut self, item: QueueItem) {
        if self.queue.iter().all(|i| i.id() != item.id()) {
            self.queue.push(item);
        }
    }

    /// Fills a chat that was just opened with what was logged before.
    fn history(&self, login: String, messages: Vec<(Message, bool)>, cx: &mut Context<Self>) {
        let Some((last, _)) = messages.last() else { return };
        let line = format!(
            "Saved messages, up to {}. Anything sent after that is missing here.",
            row::local(last.at_ms, "%A %-d %B, %H:%M")
        );
        self.update_channel(&login, cx, |c| {
            let (messages, removed): (Vec<_>, Vec<_>) = messages.into_iter().unzip();
            c.push(messages);
            for (row, removed) in c.log.iter().rev().zip(removed.into_iter().rev()) {
                row.deleted.set(removed);
            }
            c.push(vec![Message::local(line)]);
        });
    }

    fn messages(&mut self, login: String, messages: Vec<Message>, cx: &mut Context<Self>) {
        let Some(channel) = self.channels.get(&login).cloned() else { return };
        let settings = self.settings.channel(&login);
        let (visible, being_read) = (self.visible(&login), self.being_read(&login));
        let told = being_read || self.being_read(MENTIONS);
        let hidden = self.hidden.clone();
        let seen = |m: &&Message| !hidden.covers(m);
        let count = messages.iter().filter(|m| m.system.is_none()).filter(seen).count();
        let highlights: Vec<usize> = messages
            .iter()
            .enumerate()
            .filter(|(_, m)| m.highlight && seen(m))
            .map(|(i, _)| i)
            .collect();
        let total = messages.len();
        let mentioned = channel.update(cx, |c, cx| {
            c.push(messages);
            if !visible {
                c.unread += count;
            }
            if !told && !settings.muted {
                c.mentions += highlights.len();
            }
            cx.notify();
            // A huge batch may already have pushed its first rows out.
            let start = (c.log.len() + 1).checked_sub(total + 1);
            let row = |i: &usize| c.log.get(start? + i).cloned();
            highlights.iter().filter_map(row).collect::<Vec<_>>()
        });
        for row in mentioned {
            if !told && !settings.muted {
                self.notify_user(&login, &row, cx);
            }
            self.mentions.push_front(Mention { channel: login.clone(), row, answer: None });
            self.mentions.truncate(200);
        }
    }

    fn notify_user(&mut self, login: &str, row: &Row, cx: &mut Context<Self>) {
        // One per channel every few seconds, however busy it gets.
        let recent = self.notified.get(login).is_some_and(|t| t.elapsed() < Duration::from_secs(5));
        if recent || self.quiet() {
            return;
        }
        self.notified.insert(login.into(), Instant::now());
        let message = row.message.borrow();
        let title = format!("{} in #{login}", message.user.name);
        self.show_notification(login.to_owned(), title, message.text.clone(), cx);
    }

    /// Whether notifications have to wait.
    fn quiet(&self) -> bool {
        use chrono::Timelike;
        let notify = &self.settings.notify;
        let now = chrono::Local::now();
        let minute = now.hour() * 60 + now.minute();
        let night =
            notify.quiet_hours && in_quiet_hours(minute, notify.quiet_from, notify.quiet_to);
        !notify.desktop || night || self.streaming()
    }

    /// `tag` is the channel that a click opens.
    fn show_notification(&self, tag: String, title: String, body: String, cx: &mut Context<Self>) {
        if !self.quiet() {
            let (tag, title, body) = (tag.into(), title.into(), body.into());
            let actions = Vec::new();
            cx.show_system_notification(SystemNotification { tag, title, body, actions });
        }
    }
}

fn modified(paths: &Paths) -> Option<SystemTime> {
    fs::metadata(&paths.settings).and_then(|m| m.modified()).ok()
}

fn pick(themes: &[Palette], appearance: &Appearance) -> Palette {
    themes.iter().find(|t| t.name == appearance.theme).unwrap_or(&themes[0]).clone()
}

/// 90 → "1m 30s"
pub fn human(seconds: u32) -> String {
    let parts = [(86_400, "d"), (3_600, "h"), (60, "m"), (1, "s")];
    let mut rest = seconds;
    let mut out = Vec::new();
    for (size, unit) in parts {
        if rest >= size {
            out.push(format!("{}{unit}", rest / size));
            rest %= size;
        }
    }
    out.truncate(2);
    if out.is_empty() { "0s".into() } else { out.join(" ") }
}

/// "10m", "1h", "90" or "2d" → seconds.
pub fn parse_duration(text: &str) -> Option<u32> {
    let text = text.trim().to_lowercase();
    let split = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let scale = match unit.trim() {
        "" | "s" => 1,
        "m" | "min" => 60,
        "h" => 3_600,
        "d" => 86_400,
        "w" => 604_800,
        _ => return None,
    };
    number.parse::<u32>().ok()?.checked_mul(scale).filter(|s| (1..=1_209_600).contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_both_ways() {
        for (seconds, text) in [(1, "1s"), (90, "1m 30s"), (600, "10m"), (86_400, "1d")] {
            assert_eq!(human(seconds), text);
        }
        for (text, seconds) in [("10m", Some(600)), ("90", Some(90)), ("1H", Some(3600))] {
            assert_eq!(parse_duration(text), seconds);
        }
        for bad in ["", "m", "0", "10x", "3w", "-5"] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
    }
}
