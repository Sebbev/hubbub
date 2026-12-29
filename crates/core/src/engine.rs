//! Owns every connection, independent of any window. The UI sends [`Command`]s
//! and receives [`Event`]s; closing a window changes nothing here.

use crate::{
    Emote, EmoteIndex, EmoteSet, Endpoints, Message, Settings,
    activity::Activity,
    auth::{
        Account, CLIENT_ID, REDIRECT_PORT, Session, SignIn, TokenStore, Tokens, Tools, WHISPERS,
    },
    badges::{self, BadgeIndex},
    emotes::{self, Loaded},
    eventsub::{self, ModEvent},
    helix::{Category, Helix, LiveList, ModAction, MyStream, Person, ShowAction, Shown, Stream},
    images::{self, Decoded},
    irc::{self, IrcEvent, Line},
    logs::{self, LogWriter},
    mentions::Matcher,
    message::User,
    rules::Rules,
    settings::Paths,
    tokenize,
    update::{self, Release},
};
use anyhow::{Result, anyhow};
use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::{
    runtime::Runtime,
    sync::{Notify, Semaphore, mpsc, watch},
    task::JoinHandle,
};

pub enum Command {
    /// The complete set of channels to stay connected to.
    SetChannels(BTreeSet<String>),
    /// Finds out right away whether the chat connection still works, and makes a new
    /// one if not. For after sleep or a change of network, when it can be dead
    /// without anyone having closed it.
    CheckConnection,
    Settings(Box<Settings>),
    Send {
        channel: String,
        text: String,
        reply_to: Option<String>,
    },
    /// `label` describes the action for the result message.
    Moderate {
        channel: String,
        channel_id: Option<String>,
        action: ModAction,
        label: String,
    },
    SignIn(Tools),
    CancelSignIn,
    /// Tries the saved sign-in again if it didn't work before, such as when the app
    /// was started without a network.
    ResumeSignIn,
    SignOut,
    LoadLive(LiveList),
    /// Asks which of these channels are live.
    CheckLive(Vec<String>),
    /// Asks how long a channel has been live.
    Uptime(String),
    Clip(String),
    Whisper {
        /// The chat it was written in, where the outcome shows up.
        channel: String,
        to: String,
        text: String,
    },
    /// Asks about the user's own channel.
    LoadMyStream,
    /// Changes what is given, and leaves the rest.
    EditStream {
        title: Option<String>,
        category: Option<Category>,
    },
    FindCategories(String),
    /// Marks this moment in the recording of the user's stream.
    AddMarker,
    Show(ShowAction),
    /// Asks who someone is, for their card in this channel.
    LoadPerson {
        login: String,
        channel: String,
        channel_id: Option<String>,
    },
    /// `key` comes back with the result.
    LoadImage {
        key: String,
        url: String,
        height: u32,
    },
    /// What a live channel shows now.
    LoadPreview {
        login: String,
        url: String,
        height: u32,
    },
    ReloadEmotes(String),
    CheckForUpdate,
    DownloadUpdate(Release),
}

pub enum Event {
    /// The newest release, if it is newer than this one.
    UpdateChecked(Result<Option<Release>>),
    /// In percent.
    UpdateProgress(u8),
    /// Where the checked installer is.
    UpdateDownloaded(Result<PathBuf>),
    Connection {
        connected: bool,
    },
    Messages {
        channel: String,
        messages: Vec<Message>,
    },
    /// What was logged before, oldest first, and whether each message was
    /// removed. Comes before any new messages.
    History {
        channel: String,
        messages: Vec<(Message, bool)>,
    },
    /// One message was removed by a moderator.
    MessageDeleted {
        channel: String,
        message_id: String,
    },
    /// A user was timed out (`seconds`) or banned (`None`).
    UserCleared {
        channel: String,
        user_id: String,
        login: String,
        seconds: Option<u32>,
    },
    ChatCleared {
        channel: String,
    },
    ChannelReady {
        channel: String,
        id: String,
    },
    ChannelProblem {
        channel: String,
        text: String,
    },
    Emotes {
        channel: String,
        index: Arc<EmoteIndex>,
    },
    /// Badge pictures for a channel.
    Badges {
        channel: String,
        index: Arc<BadgeIndex>,
    },
    UserEmotes(Vec<EmoteSet>),
    /// What the user may only send in this channel, because they follow it.
    FollowerEmotes {
        channel: String,
        emotes: Vec<Arc<Emote>>,
    },
    Image {
        key: String,
        height: u32,
        result: Result<Decoded>,
    },
    Preview {
        login: String,
        result: Result<Decoded>,
    },
    /// The answer to [`Command::LoadPerson`], if there is one, and their picture.
    Person {
        login: String,
        channel: String,
        person: Person,
        picture: Option<Decoded>,
    },
    OpenBrowser(String),
    /// The answer to [`Command::CheckLive`].
    OnAir {
        asked: Vec<String>,
        streams: Vec<Stream>,
    },
    /// When the stream started; `None` if the channel isn't live.
    Uptime {
        channel: String,
        since: Option<String>,
    },
    Clipped {
        channel: String,
        url: String,
    },
    Whispered {
        channel: String,
        to: String,
        text: String,
    },
    Whisper {
        from: User,
        text: String,
    },
    SignedIn(Account),
    SignedOut {
        reason: Option<String>,
    },
    ModQueue(ModEvent),
    MyStream(Result<MyStream>),
    /// The answer to [`Command::EditStream`], with what it asked for.
    StreamEdited {
        title: Option<String>,
        category: Option<Category>,
        result: Result<()>,
    },
    Categories {
        query: String,
        found: Vec<Category>,
    },
    /// The answer to [`Command::Show`].
    Shown {
        action: ShowAction,
        result: Result<Shown>,
    },
    /// How many seconds into the stream the marker is.
    Marked(Result<u64>),
    /// What happened in the user's channel before now, newest first.
    PastActivity(Vec<Activity>),
    Live {
        list: LiveList,
        result: Result<Vec<Stream>>,
    },
    Done {
        channel: String,
        action: ModAction,
        label: String,
    },
    /// `action` is set when a moderation action failed.
    Failed {
        channel: String,
        action: Option<ModAction>,
        text: String,
    },
}

pub struct Engine {
    commands: mpsc::UnboundedSender<Command>,
    logs: Option<LogWriter>,
    _runtime: Runtime,
}

impl Engine {
    pub fn start(
        paths: Paths,
        settings: Settings,
        ends: Endpoints,
        store: Arc<dyn TokenStore>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>)> {
        #[cfg(not(target_os = "ios"))]
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(4)
            .thread_name("chat-engine")
            .enable_all()
            .build()?;
        let logs = LogWriter::open(&paths.logs, settings.logs.keep_days)
            .inspect_err(|e| eprintln!("chat logs are off: {e:#}"))
            .ok();
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (events, event_rx) = mpsc::unbounded_channel();
        let images = paths.images.clone();
        runtime.spawn_blocking(move || images::prune_disk(&images, 512 * 1024 * 1024));
        let state = State::new(paths, settings, ends, store, events, logs.clone());
        runtime.spawn(state.run(command_rx));
        Ok((Self { commands, logs, _runtime: runtime }, event_rx))
    }

    pub fn sender(&self) -> mpsc::UnboundedSender<Command> {
        self.commands.clone()
    }

    pub fn send(&self, command: Command) {
        self.commands.send(command).ok();
    }

    /// Call before quitting, so the last messages reach the log.
    pub fn flush_logs(&self) {
        if let Some(logs) = &self.logs {
            logs.flush();
        }
    }
}

#[derive(Default)]
struct Channel {
    id: Option<String>,
    emotes: Arc<EmoteIndex>,
    badges: BadgeIndex,
    rules: Rules,
}

enum Internal {
    Global(Loaded),
    Channel(String, Loaded),
    /// For one channel, or for all of Twitch.
    Badges(Option<String>, Result<BadgeIndex>),
    Session(Result<Arc<Session>>),
    Activity(Activity),
}

struct State {
    paths: Paths,
    settings: Settings,
    ends: Endpoints,
    store: Arc<dyn TokenStore>,
    events: mpsc::UnboundedSender<Event>,
    logs: Option<LogWriter>,
    http: reqwest::Client,
    wanted: watch::Sender<BTreeSet<String>>,
    check: Arc<Notify>,
    channels: HashMap<String, Channel>,
    global: Arc<EmoteIndex>,
    global_badges: BadgeIndex,
    matcher: Matcher,
    helix: Option<Helix>,
    sign_in: Option<JoinHandle<()>>,
    /// Signing in again with saved tokens at start.
    resuming: bool,
    /// Tasks that belong to the signed-in account.
    account_tasks: Vec<JoinHandle<()>>,
    image_slots: Arc<Semaphore>,
    internal: mpsc::UnboundedSender<Internal>,
    internal_rx: Option<mpsc::UnboundedReceiver<Internal>>,
}

impl State {
    fn new(
        paths: Paths,
        settings: Settings,
        ends: Endpoints,
        store: Arc<dyn TokenStore>,
        events: mpsc::UnboundedSender<Event>,
        logs: Option<LogWriter>,
    ) -> Self {
        let (internal, internal_rx) = mpsc::unbounded_channel();
        Self {
            matcher: Matcher::new(None, &settings.notify),
            paths,
            settings,
            ends,
            store,
            events,
            logs,
            http: crate::http_client(),
            wanted: watch::channel(BTreeSet::new()).0,
            check: Arc::default(),
            channels: HashMap::new(),
            global: Arc::default(),
            global_badges: BadgeIndex::default(),
            helix: None,
            sign_in: None,
            resuming: false,
            account_tasks: Vec::new(),
            image_slots: Arc::new(Semaphore::new(8)),
            internal,
            internal_rx: Some(internal_rx),
        }
    }

    fn emit(&self, event: Event) {
        self.events.send(event).ok();
    }

    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>) {
        let (irc_tx, mut irc_rx) = mpsc::unbounded_channel();
        let (wanted, check) = (self.wanted.subscribe(), self.check.clone());
        tokio::spawn(irc::run(self.ends.irc.clone(), wanted, check, irc_tx));
        self.load_global();
        self.resume_session();
        if !self.resuming {
            self.load_badges(None);
        }
        let mut internal = self.internal_rx.take().expect("run is called once");
        let mut lines = Vec::new();
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(command) => self.command(command),
                    None => return,
                },
                Some(update) = internal.recv() => self.internal(update),
                n = irc_rx.recv_many(&mut lines, 512) => {
                    if n == 0 {
                        return;
                    }
                    self.irc(lines.drain(..));
                }
            }
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::SetChannels(channels) => {
                self.channels.retain(|name, _| channels.contains(name));
                let new: Vec<_> =
                    channels.iter().filter(|c| !self.channels.contains_key(*c)).cloned().collect();
                // Before joining, so nothing new can arrive first.
                tokio::task::block_in_place(|| self.load_history(&new));
                self.channels.extend(new.into_iter().map(|name| (name, Channel::default())));
                self.wanted.send_replace(channels);
            }
            Command::CheckConnection => self.check.notify_one(),
            Command::Settings(settings) => {
                if settings.logs.keep_days != self.settings.logs.keep_days
                    && let Some(logs) = &self.logs
                {
                    logs.keep_days(settings.logs.keep_days);
                }
                let sources = settings.emotes != self.settings.emotes;
                self.settings = *settings;
                self.update_matcher();
                if sources {
                    self.change_sources();
                }
            }
            Command::Send { channel, text, reply_to } => {
                let known = self.channels.get(&channel);
                let id = known.and_then(|c| c.id.clone());
                let rules = known.map(|c| c.rules.clone()).unwrap_or_default();
                self.with_helix(channel, None, move |helix, _| async move {
                    let id = id.ok_or_else(|| anyhow!("Still connecting to this channel"))?;
                    helix.send_message(&id, &text, reply_to.as_deref(), &rules).await?;
                    Ok(None)
                });
            }
            Command::Moderate { channel, channel_id, action, label } => {
                let id = channel_id.or_else(|| self.channels.get(&channel)?.id.clone());
                self.with_helix(channel, Some(action.clone()), move |helix, channel| async move {
                    let id = id.ok_or_else(|| anyhow!("Still connecting to this channel"))?;
                    helix.moderate(&id, &action).await?;
                    Ok(Some(Event::Done { channel, action, label }))
                });
            }
            Command::SignIn(tools) => self.start_sign_in(tools),
            Command::CancelSignIn => {
                self.stop_resuming();
                self.sign_in.take().inspect(JoinHandle::abort);
            }
            Command::ResumeSignIn => {
                if self.helix.is_none() && self.sign_in.is_none() {
                    self.resume_session();
                }
            }
            Command::SignOut => {
                if let Some(helix) = self.helix.take() {
                    // Without a connection the token stays valid until it runs out, but
                    // the user is signed out here either way.
                    tokio::spawn(async move { helix.session.revoke().await.ok() });
                }
                self.sign_out(None);
            }
            Command::LoadLive(list) => {
                if let Some(helix) = self.helix.clone() {
                    let events = self.events.clone();
                    tokio::spawn(async move {
                        let result = helix.live(list).await;
                        events.send(Event::Live { list, result }).ok();
                    });
                }
            }
            Command::CheckLive(asked) => {
                if let Some(helix) = self.helix.clone() {
                    let events = self.events.clone();
                    tokio::spawn(async move {
                        // It is asked again soon, so a failure doesn't matter.
                        if let Ok(streams) = helix.on_air(&asked).await {
                            events.send(Event::OnAir { asked, streams }).ok();
                        }
                    });
                }
            }
            Command::Uptime(channel) => {
                self.with_helix(channel, None, |helix, channel| async move {
                    let since = helix.live_since(&channel).await?;
                    Ok(Some(Event::Uptime { channel, since }))
                });
            }
            Command::Clip(channel) => {
                let id = self.channels.get(&channel).and_then(|c| c.id.clone());
                self.with_helix(channel, None, |helix, channel| async move {
                    let id = id.ok_or_else(|| anyhow!("Still connecting to this channel"))?;
                    let url = helix.clip(&id).await?;
                    Ok(Some(Event::Clipped { channel, url }))
                });
            }
            Command::Whisper { channel, to, text } => {
                self.with_helix(channel, None, |helix, channel| async move {
                    let to = helix.whisper(&to, &text).await?;
                    Ok(Some(Event::Whispered { channel, to, text }))
                });
            }
            Command::LoadMyStream => {
                self.ask(|helix| async move { Event::MyStream(helix.my_stream().await) });
            }
            Command::EditStream { title, category } => self.ask(|helix| async move {
                let result = helix.edit_stream(title.as_deref(), category.as_ref()).await;
                Event::StreamEdited { title, category, result }
            }),
            Command::FindCategories(query) => self.ask(|helix| async move {
                // Typing on asks again, so a failure doesn't matter.
                let found = helix.categories(&query).await.unwrap_or_default();
                Event::Categories { query, found }
            }),
            Command::Show(action) => self.ask(|helix| async move {
                let result = helix.show(&action).await;
                Event::Shown { action, result }
            }),
            Command::CheckForUpdate => {
                let (http, url) = (self.http.clone(), self.ends.updates.clone());
                let events = self.events.clone();
                tokio::spawn(async move {
                    let result = update::check(&http, &url, update::CURRENT).await;
                    events.send(Event::UpdateChecked(result)).ok();
                });
            }
            Command::DownloadUpdate(release) => {
                let (http, folder) = (self.http.clone(), self.paths.updates.clone());
                let key = self.ends.update_key.clone().unwrap_or_default();
                let events = self.events.clone();
                tokio::spawn(async move {
                    let progress = |percent| drop(events.send(Event::UpdateProgress(percent)));
                    let result = update::download(&http, &release, &key, &folder, progress).await;
                    events.send(Event::UpdateDownloaded(result)).ok();
                });
            }
            Command::AddMarker => {
                self.ask(|helix| async move { Event::Marked(helix.marker().await) });
            }
            Command::LoadImage { key, url, height } => {
                let (http, dir) = (self.http.clone(), self.paths.images.clone());
                let (events, slots) = (self.events.clone(), self.image_slots.clone());
                tokio::spawn(async move {
                    let _slot = slots.acquire().await;
                    let result = images::load(&http, &dir, &url, height).await;
                    events.send(Event::Image { key, height, result }).ok();
                });
            }
            Command::LoadPerson { login, channel, channel_id } => {
                // The card also works without this, so nothing is said when it fails.
                let Some(helix) = self.helix.clone() else { return };
                let (http, dir) = (self.http.clone(), self.paths.images.clone());
                let events = self.events.clone();
                tokio::spawn(async move {
                    let Ok(person) = helix.person(&login, channel_id.as_deref()).await else {
                        return;
                    };
                    let picture = images::load(&http, &dir, &person.picture, 96).await.ok();
                    events.send(Event::Person { login, channel, person, picture }).ok();
                });
            }
            Command::LoadPreview { login, url, height } => {
                let (http, events) = (self.http.clone(), self.events.clone());
                let slots = self.image_slots.clone();
                tokio::spawn(async move {
                    let _slot = slots.acquire().await;
                    let result = images::load_fresh(&http, &url, height).await;
                    events.send(Event::Preview { login, result }).ok();
                });
            }
            Command::ReloadEmotes(channel) => {
                self.load_global();
                self.load_badges(None);
                if let Some(id) = self.channels.get(&channel).and_then(|c| c.id.clone()) {
                    self.load_badges(Some((channel.clone(), id.clone())));
                    self.load_channel(channel, id);
                }
            }
        }
    }

    fn load_history(&self, channels: &[String]) {
        let Some(logs) = &self.logs else { return };
        if !channels.is_empty() {
            logs.flush(); // A chat closed a moment ago may still be on its way to the disk.
        }
        for channel in channels.iter().filter(|c| self.settings.logs_channel(c)) {
            let limit = self.settings.performance.history;
            match logs::history(&self.paths.logs, channel, limit, |word| self.global.get(word)) {
                Ok(messages) if messages.is_empty() => {}
                Ok(messages) => self.emit(Event::History { channel: channel.clone(), messages }),
                Err(error) => eprintln!("could not read the log of {channel}: {error:#}"),
            }
        }
    }

    /// Runs an API call in the background, if anyone is signed in.
    fn ask<F>(&self, call: impl FnOnce(Helix) -> F)
    where
        F: Future<Output = Event> + Send + 'static,
    {
        if let Some(helix) = self.helix.clone() {
            let (events, task) = (self.events.clone(), call(helix));
            tokio::spawn(async move { events.send(task.await) });
        }
    }

    /// Runs an API call in the background and reports how it went.
    fn with_helix<F>(
        &self,
        channel: String,
        action: Option<ModAction>,
        call: impl FnOnce(Helix, String) -> F,
    ) where
        F: Future<Output = Result<Option<Event>>> + Send + 'static,
    {
        let events = self.events.clone();
        let Some(helix) = self.helix.clone() else {
            self.emit(Event::Failed { channel, action, text: "Sign in to do that".into() });
            return;
        };
        let task = call(helix, channel.clone());
        tokio::spawn(async move {
            let event = match task.await {
                Ok(event) => event,
                Err(error) => Some(Event::Failed { channel, action, text: format!("{error:#}") }),
            };
            if let Some(event) = event {
                events.send(event).ok();
            }
        });
    }

    fn load_global(&self) {
        let (http, tx) = (self.http.clone(), self.internal.clone());
        let sources = self.settings.emotes;
        tokio::spawn(async move {
            tx.send(Internal::Global(emotes::load_global(&http, sources).await))
        });
    }

    /// An emote provider was turned on or off.
    fn change_sources(&mut self) {
        let sources = self.settings.emotes;
        // Those that are off go away at once, also without a connection.
        self.global = Arc::new((*self.global).clone().only_from(sources));
        for channel in self.channels.values_mut() {
            channel.emotes = Arc::new((*channel.emotes).clone().only_from(sources));
        }
        self.channels.keys().for_each(|name| self.publish_emotes(name.clone()));
        // The rest may have had emotes with the same names.
        self.load_global();
        for (name, channel) in &self.channels {
            if let Some(id) = &channel.id {
                self.load_channel(name.clone(), id.clone());
            }
        }
    }

    fn load_channel(&self, channel: String, id: String) {
        let (http, tx) = (self.http.clone(), self.internal.clone());
        let sources = self.settings.emotes;
        tokio::spawn(async move {
            let loaded = emotes::load_channel(&http, sources, &id).await;
            tx.send(Internal::Channel(channel, loaded))
        });
    }

    /// Gets one channel's own badges and follower emotes, or Twitch's shared badges.
    fn load_badges(&self, channel: Option<(String, String)>) {
        if self.resuming {
            return; // All are loaded once it is clear who is signed in.
        }
        let (helix, tx) = (self.helix.clone(), self.internal.clone());
        let (http, public) = (self.http.clone(), self.ends.public_badges.clone());
        let events = self.events.clone();
        tokio::spawn(async move {
            let id = channel.as_ref().map(|(_, id)| id.as_str());
            let result = match &helix {
                Some(helix) => helix.badges(id).await,
                None => badges::load_public(&http, &public, id).await,
            };
            tx.send(Internal::Badges(channel.as_ref().map(|(name, _)| name.clone()), result)).ok();
            // These also depend on who is signed in.
            let Some((channel, id)) = channel else { return };
            let emotes = match &helix {
                Some(helix) => helix.follower_emotes(&id).await,
                None => Ok(Vec::new()),
            };
            if let Ok(emotes) = emotes {
                events.send(Event::FollowerEmotes { channel, emotes }).ok();
            }
        });
    }

    /// For when the user acts before the saved sign-in is done.
    fn stop_resuming(&mut self) {
        if std::mem::take(&mut self.resuming) {
            self.load_all_badges();
        }
    }

    fn load_all_badges(&self) {
        self.load_badges(None);
        for (name, channel) in &self.channels {
            if let Some(id) = &channel.id {
                self.load_badges(Some((name.clone(), id.clone())));
            }
        }
    }

    fn publish_badges(&self, channel: String) {
        let Some(state) = self.channels.get(&channel) else { return };
        let index = Arc::new(self.global_badges.with(&state.badges));
        self.emit(Event::Badges { channel, index });
    }

    fn internal(&mut self, update: Internal) {
        match update {
            // Asked for before a provider was turned on or off.
            Internal::Global(loaded) | Internal::Channel(_, loaded)
                if loaded.index.sources != self.settings.emotes => {}
            Internal::Global(loaded) => {
                if !loaded.index.is_empty() || loaded.failed.is_empty() {
                    self.global = Arc::new(loaded.index);
                }
                let names: Vec<_> = self.channels.keys().cloned().collect();
                names.into_iter().for_each(|name| self.publish_emotes(name));
            }
            Internal::Channel(name, loaded) => {
                let Some(channel) = self.channels.get_mut(&name) else { return };
                // Keep the old set if every provider failed at once.
                if !loaded.index.is_empty() || loaded.failed.is_empty() {
                    channel.emotes = Arc::new(loaded.index);
                }
                if !loaded.failed.is_empty() {
                    let names: Vec<_> = loaded.failed.iter().map(|(p, _)| p.label()).collect();
                    let text = format!("Could not load emotes from {}", names.join(", "));
                    self.emit(Event::ChannelProblem { channel: name.clone(), text });
                }
                self.publish_emotes(name);
            }
            Internal::Badges(None, Ok(index)) => {
                self.global_badges = index;
                let names: Vec<_> = self.channels.keys().cloned().collect();
                names.into_iter().for_each(|name| self.publish_badges(name));
            }
            Internal::Badges(Some(name), Ok(index)) => {
                let Some(channel) = self.channels.get_mut(&name) else { return };
                channel.badges = index;
                self.publish_badges(name);
            }
            // Badges stay as text labels.
            Internal::Badges(Some(channel), Err(error)) => {
                let text = format!("Could not load this channel's badges: {error:#}");
                self.emit(Event::ChannelProblem { channel, text });
            }
            Internal::Badges(None, Err(error)) => {
                for channel in self.channels.keys().cloned() {
                    let text = format!("Could not load Twitch's badges: {error:#}");
                    self.emit(Event::ChannelProblem { channel, text });
                }
            }
            Internal::Session(Ok(session)) => {
                self.sign_in = None;
                self.resuming = false;
                self.stop_account_tasks();
                let helix = Helix::new(self.http.clone(), self.ends.helix.clone(), session.clone());
                self.helix = Some(helix.clone());
                self.update_matcher();
                self.emit(Event::SignedIn(session.account.clone()));
                self.start_account_tasks(helix);
                self.load_all_badges();
            }
            Internal::Activity(activity) => {
                if let (Some(logs), Some(helix)) = (&self.logs, &self.helix) {
                    let me = &helix.session.account;
                    if self.settings.logs_channel(&me.login) {
                        logs.activity(&me.id, &activity);
                    }
                }
                self.emit(Event::ModQueue(ModEvent::Activity(activity)));
            }
            Internal::Session(Err(error)) => {
                self.sign_in = None;
                self.stop_resuming();
                self.emit(Event::SignedOut { reason: Some(format!("{error:#}")) });
            }
        }
    }

    fn publish_emotes(&self, channel: String) {
        let Some(state) = self.channels.get(&channel) else { return };
        let index = (*self.global).clone().with_own(&state.emotes);
        self.emit(Event::Emotes { channel, index: Arc::new(index) });
    }

    fn update_matcher(&mut self) {
        let login = self.helix.as_ref().map(|h| h.session.account.login.as_str());
        self.matcher = Matcher::new(login, &self.settings.notify);
    }

    fn irc(&mut self, batch: impl Iterator<Item = IrcEvent>) {
        let mut messages: Vec<(String, Vec<Message>)> = Vec::new();
        for event in batch {
            match event {
                IrcEvent::Connected { again } => {
                    self.emit(Event::Connection { connected: true });
                    if again {
                        for name in self.channels.keys() {
                            let text = "Reconnected. Messages sent meanwhile are missing here.";
                            push(&mut messages, name, Message::local(text));
                        }
                    }
                }
                IrcEvent::Disconnected => self.emit(Event::Connection { connected: false }),
                IrcEvent::Line(line) => self.line(*line, &mut messages),
            }
        }
        self.publish(&mut messages);
    }

    fn publish(&self, messages: &mut Vec<(String, Vec<Message>)>) {
        for (channel, messages) in messages.drain(..) {
            self.emit(Event::Messages { channel, messages });
        }
    }

    fn line(&mut self, line: Line, messages: &mut Vec<(String, Vec<Message>)>) {
        let Some(name) = line.channel().map(str::to_owned) else { return };
        if !self.channels.contains_key(&name) {
            return;
        }
        let logs = self.logs.as_ref().filter(|_| self.settings.logs_channel(&name));
        match line.command.as_str() {
            "PRIVMSG" | "USERNOTICE" => {
                let mut message = line.to_message();
                let channel = &self.channels[&name];
                message.tokens = tokenize(&message.text, &line.emote_ranges(), |word| {
                    let emote = channel.emotes.get(word).or_else(|| self.global.get(word));
                    emote.filter(|e| e.works_for(&message.user.login))
                });
                let own = self
                    .helix
                    .as_ref()
                    .is_some_and(|h| h.session.account.login == message.user.login);
                let reply_to_me = self.helix.as_ref().is_some_and(|h| {
                    message
                        .reply
                        .as_ref()
                        .is_some_and(|r| r.user.eq_ignore_ascii_case(&h.session.account.login))
                });
                message.highlight = !own && (reply_to_me || self.matcher.matches(&message.text));
                if let Some(logs) = logs {
                    logs.message(&name, &message);
                }
                push(messages, &name, message);
            }
            "ROOMSTATE" => {
                let Some(id) = line.tag("room-id").map(str::to_owned) else { return };
                let channel = self.channels.get_mut(&name).expect("checked above");
                channel.rules.update(&line);
                if channel.id.is_none() {
                    channel.id = Some(id.clone());
                    self.emit(Event::ChannelReady { channel: name.clone(), id: id.clone() });
                    self.load_badges(Some((name.clone(), id.clone())));
                    self.load_channel(name, id);
                }
            }
            "CLEARMSG" => {
                let Some(message_id) = line.tag("target-msg-id").map(str::to_owned) else { return };
                if let Some(logs) = logs {
                    logs.deleted(&message_id);
                }
                // Keep the order: the message may still be in this batch.
                self.publish(messages);
                self.emit(Event::MessageDeleted { channel: name, message_id });
            }
            "CLEARCHAT" => {
                self.publish(messages);
                let Some(user_id) = line.tag("target-user-id").map(str::to_owned) else {
                    if let Some(logs) = logs {
                        logs.chat_cleared(&name);
                    }
                    self.emit(Event::ChatCleared { channel: name });
                    return;
                };
                let login = line.text().to_owned();
                let seconds = line.tag("ban-duration").and_then(|s| s.parse().ok());
                if let Some(logs) = logs {
                    logs.user_cleared(&name, &user_id, &login, seconds);
                }
                self.emit(Event::UserCleared { channel: name, user_id, login, seconds });
            }
            "NOTICE" => {
                let text = line.text().to_owned();
                self.emit(Event::ChannelProblem { channel: name, text });
            }
            _ => {}
        }
    }

    fn resume_session(&mut self) {
        if let Some(tokens) = self.store.load() {
            self.resuming = true;
            let open = self.open_session();
            let tx = self.internal.clone();
            self.sign_in =
                Some(tokio::spawn(
                    async move { drop(tx.send(Internal::Session(open(tokens).await))) },
                ));
        }
    }

    fn open_session(
        &self,
    ) -> impl FnOnce(Tokens) -> futures_util::future::BoxFuture<'static, Result<Arc<Session>>> + use<>
    {
        let (http, ends, store) = (self.http.clone(), self.ends.clone(), self.store.clone());
        let client_id = CLIENT_ID.to_owned();
        move |tokens| {
            Box::pin(async move {
                Ok(Arc::new(Session::open(http, ends, client_id, tokens, store).await?))
            })
        }
    }

    fn start_sign_in(&mut self, tools: Tools) {
        self.stop_resuming();
        self.sign_in.take().inspect(JoinHandle::abort);
        let scopes = tools.scopes();
        let (http, ends) = (self.http.clone(), self.ends.clone());
        let (events, tx, open) = (self.events.clone(), self.internal.clone(), self.open_session());
        self.sign_in = Some(tokio::spawn(async move {
            let result = async {
                let sign_in = SignIn::start(&ends, CLIENT_ID, &scopes, REDIRECT_PORT).await?;
                events.send(Event::OpenBrowser(sign_in.url.clone())).ok();
                open(sign_in.finish(&http, &ends, CLIENT_ID).await?).await
            };
            tx.send(Internal::Session(result.await)).ok();
        }));
    }

    fn sign_out(&mut self, reason: Option<String>) {
        self.stop_resuming();
        self.sign_in.take().inspect(JoinHandle::abort);
        self.stop_account_tasks();
        self.helix = None;
        self.update_matcher();
        let reason = self.store.save(None).err().map(|e| format!("{e:#}")).or(reason);
        self.emit(Event::SignedOut { reason });
    }

    fn stop_account_tasks(&mut self) {
        self.account_tasks.drain(..).for_each(|task| task.abort());
    }

    fn start_account_tasks(&mut self, helix: Helix) {
        let (events, for_emotes) = (self.events.clone(), helix.clone());
        self.account_tasks.push(tokio::spawn(async move {
            if let Ok(emotes) = for_emotes.user_emotes().await {
                events.send(Event::UserEmotes(emotes)).ok();
            }
        }));
        let (session, tx) = (helix.session.clone(), self.internal.clone());
        self.account_tasks.push(tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(3600)).await;
                if let Err(error) = session.check().await
                    && !error.is::<reqwest::Error>()
                {
                    tx.send(Internal::Session(Err(error))).ok();
                    return;
                }
            }
        }));
        let account = &helix.session.account;
        if account.can_stream()
            && let Some(logs) = &self.logs
        {
            logs.flush();
            match tokio::task::block_in_place(|| logs::activity(&self.paths.logs, &account.id)) {
                Ok(past) => self.emit(Event::PastActivity(past)),
                Err(error) => eprintln!("could not read earlier activity: {error:#}"),
            }
        }
        if account.can_moderate() || account.can_stream() || account.can(WHISPERS) {
            let internal = self.internal.clone();
            let (tx, mut rx) = mpsc::unbounded_channel();
            self.account_tasks.push(tokio::spawn(eventsub::run(
                self.ends.eventsub.clone(),
                helix,
                eventsub::RECHECK,
                tx,
            )));
            let events = self.events.clone();
            self.account_tasks.push(tokio::spawn(async move {
                while let Some(event) = rx.recv().await {
                    let event = match event {
                        ModEvent::Whisper { from, text } => Event::Whisper { from, text },
                        // By way of the engine, which knows whether to log it.
                        ModEvent::Activity(activity) => {
                            internal.send(Internal::Activity(activity)).ok();
                            continue;
                        }
                        other => Event::ModQueue(other),
                    };
                    events.send(event).ok();
                }
            }));
        }
    }
}

fn push(messages: &mut Vec<(String, Vec<Message>)>, channel: &str, message: Message) {
    match messages.iter_mut().find(|(name, _)| name == channel) {
        Some((_, list)) => list.push(message),
        None => messages.push((channel.to_owned(), vec![message])),
    }
}

/// Channel names as typed: `#Name`, `@name` or a twitch.tv link.
pub fn parse_channel(input: &str) -> Option<String> {
    let input = input.trim().trim_end_matches('/');
    let name = input
        .rsplit_once("twitch.tv/")
        .map_or(input, |(_, rest)| rest.split(['/', '?']).next().unwrap_or_default());
    let name = name.trim_start_matches(['#', '@']).to_lowercase();
    let ok = (1..=25).contains(&name.len())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    ok.then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_usual_ways_to_write_a_channel() {
        for input in
            ["xQc", " #xqc ", "@XQC", "https://www.twitch.tv/xqc", "twitch.tv/xqc/videos?a=1"]
        {
            assert_eq!(parse_channel(input).as_deref(), Some("xqc"), "{input}");
        }
        for input in ["", "two words", "a;b", &"x".repeat(26)] {
            assert_eq!(parse_channel(input), None, "{input}");
        }
    }
}
