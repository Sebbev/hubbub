//! Drives the real interface with key presses, and checks what it asks the
//! chat engine to do.

use crate::{
    Assets,
    hub::{Hub, HubEvent, QueueItem, SignIn},
    pane::ChatPane,
    updates::Step,
    workspace::Workspace,
};
use chat_core::{
    Command, Event, Message, Settings,
    activity::{Activity, What},
    auth::{
        Account, CHAT_MODES, CHAT_SCOPES, CLIPS, MOD_SCOPES, SHOW_SCOPES, Tools, VOTE_SCOPES,
        WHISPERS,
    },
    badges::{Badge, BadgeIndex},
    eventsub::{Held, ModEvent},
    helix::{
        Ads, Category, Channel, ChatMode, LiveList, ModAction, Modes, MyStream, OnAir, ShowAction,
        Shown, Stream,
    },
    message::User,
    settings::{Paths, StreamerMode, Tab},
    vote::{Choice, Ending, NewVote, Vote, VoteKind, VoteState},
};
use gpui::{
    AppContext, Bounds, Entity, KeyDownEvent, Keystroke, Modifiers, MouseButton, Pixels, Point,
    TestAppContext, VisualTestContext, point, px, size,
};
use gpui_component::Root;
use player_link::{
    FromPlayer, ToPlayer,
    flow::{SIGN_IN, stream_url},
    session::{Browser, Page},
};
use std::{cell::RefCell, collections::BTreeSet, fs, path::PathBuf, rc::Rc};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

fn did(id: &str, login: &str, what: What) -> Event {
    let user = User { id: format!("id-{login}"), login: login.into(), name: login.into() };
    let activity = Activity { id: id.into(), user, at_ms: chat_core::now_ms(), what };
    Event::ModQueue(ModEvent::Activity(activity))
}

struct App<'a> {
    cx: &'a mut VisualTestContext,
    hub: Entity<Hub>,
    view: Entity<Workspace>,
    sent: Rc<RefCell<Vec<Command>>>,
    home: PathBuf,
    /// How many notifications were looked at.
    read: usize,
}

/// The key the platform uses for shortcuts.
const MAIN: &str = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };

fn start<'a>(name: &str, tabs: &[&[&str]], cx: &'a mut TestAppContext) -> App<'a> {
    let home = std::env::temp_dir().join(format!("chat-ui-{name}-{}", std::process::id()));
    fs::remove_dir_all(&home).ok();
    let mut settings = Settings::default();
    settings.workspace.tabs = tabs
        .iter()
        .map(|t| Tab { columns: t.iter().map(|c| vec![c.to_string()]).collect() })
        .collect();
    let sent = Rc::new(RefCell::new(Vec::new()));
    let log = sent.clone();
    let paths = Paths::under(&home);
    let hub = cx.update(|cx| {
        let _ = Assets;
        gpui_component::init(cx);
        // Without one, no notification is shown.
        cx.set_app_identity("test", "Test");
        Hub::install(paths, Ok(settings), Rc::new(move |c| log.borrow_mut().push(c)), cx)
    });
    let slot = Rc::new(RefCell::new(None));
    let out = slot.clone();
    let (_, cx) = cx.add_window_view(move |window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        *out.borrow_mut() = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let view = slot.borrow_mut().take().unwrap();
    App { cx, hub, view, sent, home, read: 0 }
}

impl App<'_> {
    fn event(&mut self, event: Event) {
        self.hub.update(self.cx, |hub, cx| hub.handle(vec![event], cx));
        self.cx.run_until_parked();
    }

    fn sign_in(&mut self) {
        let scopes = CHAT_SCOPES.iter().chain(MOD_SCOPES).map(|s| s.to_string()).collect();
        self.event(Event::SignedIn(Account { id: "me".into(), login: "me".into(), scopes }));
        let channels = vec![Channel { id: "77".into(), login: "ann".into() }];
        self.event(Event::ModQueue(ModEvent::Reset { channels }));
    }

    fn say(&mut self, channel: &str, id: &str, login: &str, text: &str) {
        let highlight = text.contains("@me");
        let user = User { id: format!("id-{login}"), login: login.into(), name: login.into() };
        let tokens = chat_core::tokenize(text, &[], |_| None);
        let (id, text) = (id.to_owned(), text.to_owned());
        let message = Message { id, user, text, tokens, highlight, ..Default::default() };
        self.event(Event::Messages { channel: channel.into(), messages: vec![message] });
    }

    fn keys(&mut self, keys: &str) {
        for key in keys.split(' ') {
            self.draw();
            self.cx.simulate_keystrokes(&key.replace("main", MAIN));
            self.cx.run_until_parked();
        }
    }

    /// A real window keeps drawing frames; a test window has to be told.
    fn draw(&mut self) {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
    }

    fn write(&mut self, text: &str) {
        self.draw();
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    fn moderated(&self) -> Vec<(String, ModAction)> {
        let action = |c: &Command| match c {
            Command::Moderate { channel, action, .. } => Some((channel.clone(), action.clone())),
            _ => None,
        };
        self.sent.borrow_mut().drain(..).filter_map(|c| action(&c)).collect()
    }

    /// Titles of the notifications since the last look.
    fn news(&mut self) -> Vec<String> {
        let all = self.cx.shown_system_notifications();
        let new = all.iter().skip(self.read).map(|n| n.title.to_string()).collect();
        self.read = all.len();
        new
    }

    fn joined(&self) -> Vec<BTreeSet<String>> {
        let set = |c: &Command| match c {
            Command::SetChannels(set) => Some(set.clone()),
            _ => None,
        };
        self.sent.borrow_mut().drain(..).filter_map(|c| set(&c)).collect()
    }

    fn pane(&mut self) -> Entity<ChatPane> {
        self.view.read_with(self.cx, |v, _| v.focused_pane().cloned()).expect("a chat is open")
    }

    fn typed(&mut self) -> String {
        let pane = self.pane();
        pane.read_with(self.cx, |p, cx| p.input.read(cx).value().to_string())
    }

    fn tabs(&mut self) -> Vec<Vec<Vec<String>>> {
        let tabs = self.hub.read_with(self.cx, |h, _| h.settings.workspace.tabs.clone());
        tabs.into_iter().map(|t| t.columns).collect()
    }

    fn counts(&mut self, channel: &str) -> (usize, usize) {
        self.hub.read_with(self.cx, |h, cx| {
            let channel = h.channels[channel].read(cx);
            (channel.unread, channel.mentions)
        })
    }
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| n.to_string()).collect()
}

fn ban(login: &str) -> ModAction {
    ModAction::Ban { user_id: format!("id-{login}"), reason: String::new() }
}

fn timeout(login: &str, seconds: u32) -> ModAction {
    ModAction::Timeout { user_id: format!("id-{login}"), seconds, reason: String::new() }
}

#[gpui::test]
fn tabs_and_splits_open_move_and_close(cx: &mut TestAppContext) {
    let mut app = start("tabs", &[], cx);
    app.keys("main-t");
    app.write("two words");
    app.keys("enter");
    assert!(app.tabs().is_empty(), "not a channel name");
    app.keys("escape");

    app.keys("main-t");
    app.write("https://twitch.tv/Ann");
    app.keys("enter");
    assert_eq!(app.joined().last(), Some(&set(&["ann"])));
    app.keys("main-d");
    app.write("bob");
    app.keys("enter");
    app.keys("main-shift-d");
    app.write("cid");
    app.keys("enter");
    assert_eq!(app.tabs(), [[vec!["ann".to_string()], vec!["bob".into(), "cid".into()]]]);

    app.keys("main-t");
    app.write("dee");
    app.keys("enter");
    assert_eq!(app.pane().read_with(app.cx, |p, _| p.login.clone()), "dee");
    app.keys("main-1");
    assert_ne!(app.pane().read_with(app.cx, |p, _| p.login.clone()), "dee");
    app.keys("ctrl-tab");
    assert_eq!(app.pane().read_with(app.cx, |p, _| p.login.clone()), "dee");

    app.joined();
    app.keys("main-w");
    assert_eq!(app.joined(), [set(&["ann", "bob", "cid"])], "closing a chat leaves it");

    // What was open comes back at the next start.
    let saved = Settings::load(&Paths::under(&app.home).settings).unwrap();
    assert_eq!(saved.workspace.tabs.len(), 1);
    assert_eq!(saved.workspace.channels(), set(&["ann", "bob", "cid"]));
}

#[gpui::test]
fn background_chats_count_and_mentions_wait(cx: &mut TestAppContext) {
    let mut app = start("mentions", &[&["ann"], &["bob"], &["cid"]], cx);
    app.hub.update(app.cx, |hub, cx| {
        hub.change(cx, |s| s.channels.entry("cid".into()).or_default().muted = true);
    });
    app.say("ann", "1", "eve", "hi @me");
    app.say("bob", "2", "eve", "hello");
    app.say("bob", "3", "eve", "@me look");
    app.say("cid", "4", "eve", "@me quiet please");
    assert_eq!(app.counts("ann"), (0, 0), "it is on screen");
    assert_eq!(app.counts("bob"), (2, 1));
    assert_eq!(app.counts("cid"), (1, 0), "muted");
    let inbox = app.hub.read_with(app.cx, |h, _| h.mentions.len());
    assert_eq!(inbox, 3, "the inbox has them all");

    // What a click on the notification does.
    app.hub.update(app.cx, |_, cx| cx.emit(HubEvent::Show("bob".into())));
    app.cx.run_until_parked();
    assert_eq!(app.pane().read_with(app.cx, |p, _| p.login.clone()), "bob");
    assert_eq!(app.counts("bob"), (0, 0));
    app.say("ann", "5", "eve", "still here");
    assert_eq!(app.counts("ann"), (1, 0));
}

#[gpui::test]
fn mentions_are_answered_from_where_a_chat_can_be(cx: &mut TestAppContext) {
    let mut app = start("answers", &[&["ann"], &["bob"]], cx);
    app.sign_in();
    let main = app.cx.update(|window, _| window.window_handle());
    app.hub.update(app.cx, |hub, _| hub.main_window = Some(main));
    app.resize(1200., 800.);
    let click = |app: &mut App, what: &'static str| {
        let at = app.at(what).unwrap_or_else(|| panic!("{what}")).center();
        app.cx.simulate_click(at, Modifiers::default());
        app.cx.run_until_parked();
    };
    app.say("bob", "1", "eve", "@me first");
    assert_eq!(app.counts("bob"), (1, 1));

    // Beside the chat, with one click.
    app.keys("main-d");
    click(&mut app, "preset-0");
    assert_eq!(app.tabs(), [vec![vec!["ann"], vec!["/mentions"]], vec![vec!["bob"]]]);
    assert_eq!(app.joined().last(), Some(&set(&["ann", "bob"])), "it is no channel");
    // Seen here is seen, but the rest of that chat isn't.
    assert_eq!(app.counts("bob"), (1, 0));
    app.say("bob", "2", "zed", "@me second");
    assert_eq!(app.counts("bob"), (2, 0));

    let replies = |app: &App| -> Vec<(String, String, Option<String>)> {
        let sent = app.sent.borrow_mut().drain(..).collect::<Vec<_>>();
        let reply = |c| match c {
            Command::Send { channel, text, reply_to } => Some((channel, text, reply_to)),
            _ => None,
        };
        sent.into_iter().filter_map(reply).collect()
    };
    // The newest is first.
    click(&mut app, "mention-reply-1");
    app.write("/ban eve");
    app.keys("enter");
    assert!(app.at("mentions-problem").is_some());
    assert!(replies(&app).is_empty(), "it is not a chat");
    app.keys("escape");
    click(&mut app, "mention-reply-1");
    app.write("hello");
    app.keys("enter");
    assert_eq!(replies(&app), [("bob".into(), "hello".into(), Some("1".into()))]);
    assert!(app.at("answered-1").is_some() && app.at("answered-0").is_none());

    // Twitch didn't take it, so it is there to try again.
    let text = "You are timed out".to_owned();
    app.event(Event::Failed { channel: "bob".into(), action: None, text });
    assert!(app.at("answered-1").is_none() && app.at("mentions-problem").is_some());
    app.keys("enter");
    assert_eq!(replies(&app), [("bob".into(), "hello".into(), Some("1".into()))]);
    assert!(app.at("answered-1").is_some() && app.at("mentions-problem").is_none());

    // It is dragged like a chat, also to its own window and back.
    let name = app.at("grab-mentions").unwrap().center();
    app.drag(name, point(px(1300.), px(400.)));
    assert_eq!(app.tabs(), [[["ann"]], [["bob"]]]);
    let own = app.hub.read_with(app.cx, |hub, _| hub.popouts["/mentions"]);
    let mut own = gpui::VisualTestContext::from_window(own, app.cx);
    own.run_until_parked();
    let dock = own.debug_bounds("dock").unwrap().center();
    own.simulate_click(dock, Modifiers::default());
    own.run_until_parked();
    assert_eq!(app.tabs(), [[["ann"]], [["bob"]], [["/mentions"]]]);

    // There is only one, and it closes like a chat.
    app.keys("main-1 main-shift-m");
    let active = |app: &App| app.hub.read_with(app.cx, |hub, _| hub.settings.workspace.active);
    assert_eq!(active(&app), 2);
    click(&mut app, "mention-in-0");
    assert_eq!(active(&app), 1, "goes to the chat");
    app.keys("main-3 main-w");
    assert_eq!(app.tabs(), [[["ann"]], [["bob"]]]);
    app.keys("main-shift-m");
    click(&mut app, "as-tab");
    assert_eq!(app.tabs(), [[["ann"]], [["bob"]], [["/mentions"]]]);
}

#[gpui::test]
fn moderating_with_the_keyboard(cx: &mut TestAppContext) {
    let mut app = start("target", &[&["ann"]], cx);
    app.sign_in();
    for (id, who) in [("1", "eve"), ("2", "rude"), ("3", "zed")] {
        app.say("ann", id, who, "hello");
    }
    app.keys("main-j");
    app.keys("up");
    // New messages must not move the pick onto somebody else.
    for i in 10..60 {
        app.say("ann", &i.to_string(), "flood", "spam spam");
    }
    app.keys("3");
    assert_eq!(app.moderated(), [("ann".into(), timeout("rude", 600))]);

    app.keys("b x");
    assert!(app.moderated().is_empty(), "any other key cancels a ban");
    app.keys("b enter");
    assert_eq!(app.moderated(), [("ann".into(), ban("rude"))]);
    app.keys("d");
    assert_eq!(app.moderated(), [("ann".into(), ModAction::Delete { message_id: "2".into() })]);

    // A key that is held down repeats, but must act only once.
    let keystroke = Keystroke::parse("1").unwrap();
    app.cx.simulate_event(KeyDownEvent { keystroke, is_held: true, prefer_character_input: false });
    assert!(app.moderated().is_empty());

    // Undo needs Twitch to have confirmed the action.
    app.event(Event::Done { channel: "ann".into(), action: ban("rude"), label: "Banned".into() });
    app.keys("z");
    assert_eq!(app.moderated(), [("ann".into(), ModAction::Unban { user_id: "id-rude".into() })]);
    app.keys("z");
    assert!(app.moderated().is_empty(), "nothing left to undo");

    app.keys("down down up 1");
    assert_eq!(app.moderated(), [("ann".into(), timeout("zed", 1))]);

    app.keys("escape");
    app.write("3b");
    assert!(app.moderated().is_empty());
    assert_eq!(app.typed(), "3b", "back to writing");
}

#[gpui::test]
fn only_moderators_can_moderate(cx: &mut TestAppContext) {
    let mut app = start("nomod", &[&["bob"]], cx);
    app.sign_in();
    app.say("bob", "1", "eve", "hello");
    app.keys("main-j 1 b enter d");
    assert!(app.moderated().is_empty());
    app.keys("escape");
    app.write("/ban eve");
    app.keys("enter");
    assert!(app.moderated().is_empty());
    let why = |app: &mut App| app.hub.read_with(app.cx, |hub, _| hub.no_moderating());
    assert_eq!(why(&mut app), "You don't moderate this channel");

    // The streamer makes the user a moderator while the app is open.
    let bob = Channel { id: "78".into(), login: "bob".into() };
    app.event(Event::ModQueue(ModEvent::Moderates { channels: vec![bob] }));
    app.keys("enter");
    assert_eq!(app.moderated().len(), 1);
    app.event(Event::ModQueue(ModEvent::Moderates { channels: Vec::new() }));
    app.write("/ban eve");
    app.keys("enter");
    assert!(app.moderated().is_empty());

    // Without mod tools it is not the streamer's doing.
    let scopes = CHAT_SCOPES.iter().map(|s| s.to_string()).collect();
    app.event(Event::SignedIn(Account { id: "me".into(), login: "me".into(), scopes }));
    assert_eq!(why(&mut app), "Turn on mod tools in Settings, Account first");
}

#[gpui::test]
fn writing_replying_and_commands(cx: &mut TestAppContext) {
    let mut app = start("writing", &[&["ann"]], cx);
    app.sign_in();
    app.say("ann", "1", "eve", "hello");
    app.sent.borrow_mut().clear();
    app.write("hi @ev");
    app.keys("tab");
    assert_eq!(app.typed(), "hi @eve ");
    app.keys("enter");
    app.keys("main-j r");
    app.write("sure");
    app.keys("enter");
    let sent: Vec<_> = app
        .sent
        .borrow_mut()
        .drain(..)
        .filter_map(|c| match c {
            Command::Send { channel, text, reply_to } => Some((channel, text, reply_to)),
            _ => None,
        })
        .collect();
    let expected = [
        ("ann".to_string(), "hi @eve".to_string(), None),
        ("ann".into(), "sure".into(), Some("1".to_string())),
    ];
    assert_eq!(sent, expected);
    app.keys("up up");
    assert_eq!(app.typed(), "hi @eve", "earlier messages come back");
    app.keys("down down");
    assert_eq!(app.typed(), "");

    app.write("/timeout @Eve 2h being rude");
    app.keys("enter");
    let ModAction::Timeout { user_id, seconds, reason } = app.moderated().remove(0).1 else {
        panic!("not a timeout")
    };
    assert_eq!((user_id.as_str(), seconds, reason.as_str()), ("id-eve", 7200, "being rude"));
    for bad in ["/timeout eve 2x", "/ban nobody", "/nonsense", "/ban"] {
        app.write(bad);
        app.keys("enter");
        assert!(app.sent.borrow().is_empty(), "{bad}");
        assert_eq!(app.typed(), bad, "what was written stays");
        let pane = app.pane();
        pane.update_in(app.cx, |p, window, cx| {
            p.input.update(cx, |i, cx| i.set_value("", window, cx));
        });
    }
}

#[gpui::test]
fn the_mod_queue_works_across_channels(cx: &mut TestAppContext) {
    let mut app = start("queue", &[&["ann"]], cx);
    app.sign_in();
    for (id, channel) in [("h1", "ann"), ("h2", "zoe"), ("h2", "zoe")] {
        app.event(Event::ModQueue(ModEvent::Held(Held {
            message_id: id.into(),
            channel: Channel { id: format!("id-{channel}"), login: channel.into() },
            user_id: "9".into(),
            login: "eve".into(),
            name: "Eve".into(),
            text: "bad".into(),
            reason: "spam".into(),
        })));
    }
    app.sent.borrow_mut().clear();
    let queue = |app: &mut App| -> Vec<String> {
        app.hub
            .read_with(app.cx, |h, _| h.queue.iter().map(|i: &QueueItem| i.id().into()).collect())
    };
    assert_eq!(queue(&mut app), ["h1", "h2"]);
    app.keys("main-shift-u");
    app.keys("down d");
    let deny = ModAction::AutoMod { message_id: "h2".into(), allow: false };
    // A channel that isn't open here still gets the action, by its ID.
    let to = match app.sent.borrow().last() {
        Some(Command::Moderate { channel_id, action, .. }) if *action == deny => channel_id.clone(),
        _ => panic!("no decision was sent"),
    };
    assert_eq!(to.as_deref(), Some("id-zoe"));
    assert_eq!(queue(&mut app), ["h1"]);

    // Twitch refused: it must not silently vanish.
    let (channel, text) = ("zoe".into(), "nope".into());
    app.event(Event::Failed { channel, action: Some(deny), text });
    assert_eq!(queue(&mut app), ["h1", "h2"]);
    // Another moderator was faster.
    app.event(Event::ModQueue(ModEvent::HeldResolved { message_id: "h1".into() }));
    assert_eq!(queue(&mut app), ["h2"]);
}

#[gpui::test]
fn settings_apply_save_and_survive_a_broken_file(cx: &mut TestAppContext) {
    let mut app = start("settings", &[&["ann"], &["bob"]], cx);
    let file = Paths::under(&app.home).settings;
    app.hub.update(app.cx, |hub, cx| {
        hub.change(cx, |s| {
            s.appearance.theme = "Light".into();
            s.shortcuts.insert("next_tab".into(), "f6".into());
        });
    });
    assert!(!app.hub.read_with(app.cx, |h, _| h.palette.dark));
    app.keys("f6");
    assert_eq!(app.pane().read_with(app.cx, |p, _| p.login.clone()), "bob");
    app.keys("ctrl-tab");
    assert_eq!(app.pane().read_with(app.cx, |p, _| p.login.clone()), "bob", "the old key is off");

    // Edited by hand, first badly and then well.
    let later = |n| std::time::SystemTime::now() + std::time::Duration::from_secs(n);
    let edit = |text: &str, n| {
        fs::write(&file, text).unwrap();
        fs::File::options().write(true).open(&file).unwrap().set_modified(later(n)).unwrap();
    };
    edit("this is [not toml", 5);
    app.hub.update(app.cx, |hub, cx| hub.reload_if_changed(cx));
    app.hub.update(app.cx, |hub, cx| hub.change(cx, |s| s.logs.enabled = false));
    assert_eq!(fs::read_to_string(&file).unwrap(), "this is [not toml", "never overwritten");
    assert!(!app.hub.read_with(app.cx, |h, _| h.problems.is_empty()));
    edit("[appearance]\ntheme = \"Dusk\"\nfont_size = 20.0", 10);
    app.hub.update(app.cx, |hub, cx| hub.reload_if_changed(cx));
    let (theme, tabs) =
        app.hub.read_with(app.cx, |h, _| (h.palette.name.clone(), h.settings.workspace.tabs.len()));
    assert_eq!((theme.as_str(), tabs), ("Dusk", 2), "open chats stay open");
}

#[gpui::test]
fn badge_pictures_replace_the_labels(cx: &mut TestAppContext) {
    let mut app = start("badges", &[&["ann"]], cx);
    app.sign_in();
    let user = User { id: "9".into(), login: "eve".into(), name: "Eve".into() };
    let badges = vec![Badge("moderator/1".into()), Badge("bits/100".into())];
    let message = Message { id: "1".into(), user, badges, text: "hi".into(), ..Default::default() };
    app.event(Event::Messages { channel: "ann".into(), messages: vec![message] });
    app.draw();
    let asked = |app: &App| -> Vec<String> {
        app.sent
            .borrow()
            .iter()
            .filter_map(|c| match c {
                Command::LoadImage { url, .. } => Some(url.clone()),
                _ => None,
            })
            .collect()
    };
    assert!(asked(&app).is_empty(), "only text labels so far");

    let version = |id: &str, picture: &str| serde_json::json!([{"id": id, "title": id, "image_url_2x": picture, "image_url_4x": picture}]);
    let answer = serde_json::json!({"data": [
        {"set_id": "moderator", "versions": version("1", "sword")},
        {"set_id": "bits", "versions": version("100", "gem")},
    ]});
    let index = std::sync::Arc::new(BadgeIndex::parse(&answer));
    app.event(Event::Badges { channel: "ann".into(), index });
    app.draw();
    assert_eq!(asked(&app), ["sword", "gem"], "a message already on screen gets its pictures");
}

#[gpui::test]
fn dialogs_take_the_keyboard(cx: &mut TestAppContext) {
    let mut app = start("dialogs", &[&["ann"]], cx);
    app.sign_in();
    app.keys("main-,");
    app.write("secret");
    assert_eq!(app.typed(), "", "typing in settings must not end up in chat");
    app.keys("escape");
    app.write("hello");
    assert_eq!(app.typed(), "hello");
    app.event(Event::SignedOut { reason: None });
    assert!(app.hub.read_with(app.cx, |h, _| h.sign_in == SignIn::Out));
    app.keys("main-t");
    app.write("bob");
    app.keys("enter");
    assert_eq!(app.tabs().len(), 2, "shortcuts work signed out too");
}

#[gpui::test]
fn popping_out_never_disconnects(cx: &mut TestAppContext) {
    let mut app = start("popout", &[&["ann", "bob"]], cx);
    app.joined();
    app.keys("main-shift-o");
    assert!(app.joined().is_empty(), "the set of channels did not change");
    let layout = app.hub.read_with(app.cx, |h, _| h.settings.workspace.clone());
    assert_eq!((layout.popouts.len(), layout.tabs[0].columns.len()), (1, 1));
    let windows = app.cx.update(|_, cx| cx.windows().len());
    assert_eq!(windows, 2);
}

#[gpui::test]
fn the_connection_is_only_checked_with_a_chat_open(cx: &mut TestAppContext) {
    let app = start("checks", &[], cx);
    for (chats, checks) in [(vec![], 0), (vec!["ann".to_owned()], 1)] {
        app.hub.update(app.cx, |hub, cx| {
            hub.change(cx, |s| s.workspace.tabs = vec![Tab { columns: vec![chats] }]);
            hub.check_connection();
        });
        let sent = app.sent.borrow_mut().drain(..).collect::<Vec<_>>();
        let asked = sent.iter().filter(|c| matches!(c, Command::CheckConnection)).count();
        assert_eq!(asked, checks);
    }
}

#[gpui::test]
fn chats_keep_running_with_the_window_closed(cx: &mut TestAppContext) {
    let mut app = start("background", &[&["ann"]], cx);
    app.sign_in();
    app.hub.update(app.cx, |hub, cx| {
        hub.change(cx, |s| s.keep_running_in_background = Some(true));
    });
    app.joined();
    let App { cx, hub, view, sent, .. } = app;
    drop(view);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(cx.cx.update(|cx| cx.windows().is_empty()));
    let left = sent.borrow().iter().any(|c| matches!(c, Command::SetChannels(_)));
    assert!(!left, "still in the chat");

    let user = User { id: "9".into(), login: "eve".into(), name: "Eve".into() };
    let message =
        Message { id: "1".into(), user, text: "@me".into(), highlight: true, ..Default::default() };
    let event = Event::Messages { channel: "ann".into(), messages: vec![message] };
    cx.cx.update(|cx| hub.update(cx, |hub, cx| hub.handle(vec![event], cx)));
    let counts = cx.cx.update(|cx| {
        let channel = hub.read(cx).channels["ann"].read(cx);
        (channel.unread, channel.mentions)
    });
    assert_eq!(counts, (1, 1), "nobody is looking, so it counts");

    cx.cx.update(crate::windows::open_main);
    cx.run_until_parked();
    assert_eq!(cx.cx.update(|cx| cx.windows().len()), 1, "and it opens again");
}

/// Many desktops have no tray to get the window back with. The button in the title bar
/// is drawn by the app here, and closes the window without the system asking.
#[cfg(target_os = "linux")]
#[gpui::test]
fn never_runs_without_a_window_on_linux(cx: &mut TestAppContext) {
    let mut app = start("no-tray", &[&["ann"], &["bob"]], cx);
    app.resize(1200., 800.);
    app.keys("main-shift-o");
    let bob = app.hub.read_with(app.cx, |hub, _| hub.popouts.values().next().copied());
    let mut own = gpui::VisualTestContext::from_window(bob.unwrap(), app.cx);
    own.run_until_parked();
    let ours = gpui::Decorations::Client { tiling: gpui::Tiling::tiled() };
    own.simulate_window_decorations_change(bob.unwrap(), ours);
    own.update(|window, _| window.refresh());
    own.run_until_parked();
    let corner = own.update(|window, _| window.viewport_size().width);
    own.simulate_click(point(corner - px(17.), px(17.)), Modifiers::default());
    own.run_until_parked();
    let left = app.hub.read_with(app.cx, |hub, _| hub.settings.workspace.popouts.len());
    assert_eq!(left, 0, "a chat whose window was closed doesn't come back");

    // Such as with the settings of another computer.
    for chosen in [None, Some(true), Some(false)] {
        app.hub.update(app.cx, |hub, cx| {
            hub.change(cx, |s| s.keep_running_in_background = chosen);
        });
        let keeps = |app: &mut App| app.cx.update(|_, cx| crate::windows::keeps_running(cx));
        assert_eq!(keeps(&mut app), Some(false));
        app.hub.update(app.cx, |hub, _| hub.tray = true);
        assert_eq!(keeps(&mut app), chosen, "a tray icon brings it back");
        app.hub.update(app.cx, |hub, _| hub.tray = false);
    }
    let main = app.cx.update(|window, _| window.window_handle());
    app.cx.simulate_window_decorations_change(main, ours);
    app.draw();
    let App { cx, hub, view, .. } = app;
    drop(view);
    cx.simulate_click(point(px(1200. - 17.), px(17.)), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.cx.update(|cx| cx.windows().is_empty()));

    // The tray went away while the app was only there.
    let mut wait = |tray: bool| {
        hub.update(cx, |hub, _| hub.tray = tray);
        let hub = hub.clone();
        let task =
            cx.cx.update(|cx| cx.spawn(async move |cx| crate::tray::stay_in_reach(hub, cx).await));
        task.detach();
        cx.executor().advance_clock(std::time::Duration::from_secs(11));
        cx.run_until_parked();
        cx.cx.update(|cx| cx.windows().len())
    };
    assert_eq!(wait(true), 0, "it came back in time");
    assert_eq!(wait(false), 1);
}

/// Stands in for the player's process: what it was told, and a way to answer.
#[derive(Clone, Default)]
struct FakePlayer {
    told: Rc<RefCell<Vec<ToPlayer>>>,
    says: Rc<RefCell<Option<UnboundedSender<FromPlayer>>>>,
    starts: Rc<RefCell<u32>>,
}

impl FakePlayer {
    fn install(app: &mut App) -> Self {
        let player = Self::default();
        let fake = player.clone();
        app.hub.update(app.cx, |hub, _| {
            hub.player.docked = false;
            hub.player.start = Rc::new(move || {
                let (tx, rx) = unbounded_channel();
                *fake.says.borrow_mut() = Some(tx);
                *fake.starts.borrow_mut() += 1;
                let told = fake.told.clone();
                let send = move |message: &ToPlayer| {
                    told.borrow_mut().push(message.clone());
                    true
                };
                Ok((Box::new(send), rx))
            });
        });
        player
    }

    fn told(&self) -> Vec<ToPlayer> {
        std::mem::take(&mut *self.told.borrow_mut())
    }

    fn says(&self, app: &mut App, message: FromPlayer) {
        self.says.borrow().as_ref().unwrap().send(message).unwrap();
        app.cx.run_until_parked();
    }

    fn closes(&self, app: &mut App) {
        self.says.borrow_mut().take();
        app.cx.run_until_parked();
    }
}

fn watch(channel: &str) -> ToPlayer {
    ToPlayer::Watch { channel: channel.into() }
}

fn showing(channel: &str) -> FromPlayer {
    FromPlayer::Showing { channel: channel.into() }
}

#[gpui::test]
fn the_player_opens_follows_and_closes(cx: &mut TestAppContext) {
    let mut app = start("player", &[&["ann"], &["bob"]], cx);
    let player = FakePlayer::install(&mut app);
    app.keys("main-shift-p");
    assert_eq!(player.told(), [watch("ann")]);
    player.says(&mut app, showing("ann"));

    // Going to another chat leaves the stream alone unless asked to follow.
    app.keys("main-2");
    assert!(player.told().is_empty());
    app.hub.update(app.cx, |hub, cx| hub.change(cx, |s| s.player.follow = true));
    app.keys("main-1");
    assert!(player.told().is_empty(), "ann is already showing");
    app.keys("main-2");
    assert_eq!(player.told(), [ToPlayer::Follow { channel: "bob".into() }]);
    player.says(&mut app, showing("bob"));

    player.closes(&mut app);
    assert!(app.hub.read_with(app.cx, |h, _| !h.player.is_open() && h.player.channel.is_none()));
    app.keys("main-1");
    assert!(player.told().is_empty(), "following never opens a closed player");
    app.keys("main-shift-p");
    assert_eq!(player.told(), [watch("ann")]);
    assert_eq!(*player.starts.borrow(), 2);
}

#[gpui::test]
fn one_sign_in_covers_chat_and_player(cx: &mut TestAppContext) {
    let mut app = start("approve", &[&["ann"]], cx);
    let player = FakePlayer::install(&mut app);
    let url = "https://id.twitch.tv/oauth2/authorize?x=1".to_owned();
    let ask = |app: &mut App| {
        app.hub.update(app.cx, |hub, cx| hub.start_sign_in(Tools::default(), cx));
        app.sent.borrow_mut().clear();
        app.event(Event::OpenBrowser(url.clone()));
    };

    ask(&mut app);
    assert_eq!(player.told(), [ToPlayer::Approve { url: url.clone() }]);
    player.says(&mut app, FromPlayer::SignedIn { yes: true });
    app.sign_in();
    assert_eq!(player.told(), [ToPlayer::ApproveDone]);
    assert!(app.hub.read_with(app.cx, |h, _| h.player.signed_in));
    player.closes(&mut app);
    assert!(app.hub.read_with(app.cx, |h, _| h.account().is_some()), "closing later is harmless");

    // Closing the window instead of approving gives up on signing in.
    app.event(Event::SignedOut { reason: None });
    ask(&mut app);
    player.told();
    player.closes(&mut app);
    assert!(matches!(app.sent.borrow().last(), Some(Command::CancelSignIn)));
    assert!(app.hub.read_with(app.cx, |h, _| h.sign_in == SignIn::Out));

    // The user's own browser, by choice or because the player is missing.
    app.hub.update(app.cx, |hub, cx| hub.change(cx, |s| s.player.approve_here = false));
    ask(&mut app);
    assert!(player.told().is_empty());
    assert_eq!(app.cx.opened_url(), Some(url.clone()));
    app.hub.update(app.cx, |hub, cx| {
        hub.change(cx, |s| s.player.approve_here = true);
        hub.player.start = Rc::new(|| anyhow::bail!("missing"));
    });
    ask(&mut app);
    assert!(!app.hub.read_with(app.cx, |h, _| h.is_approving()));
    app.hub.update(app.cx, |hub, cx| hub.watch("ann", cx));
    assert_eq!(app.hub.read_with(app.cx, |h, _| h.player.problem.clone()), Some("missing".into()));
}

#[gpui::test]
fn the_player_remembers_its_own_sign_in(cx: &mut TestAppContext) {
    let mut app = start("player-account", &[&["ann"]], cx);
    let player = FakePlayer::install(&mut app);
    app.hub.update(app.cx, |hub, cx| hub.player_sign_in(cx));
    assert_eq!(player.told(), [ToPlayer::SignIn]);
    assert!(app.hub.read_with(app.cx, |h, _| h.player.signing_in));
    player.says(&mut app, FromPlayer::SignedIn { yes: true });
    player.closes(&mut app);
    assert!(app.hub.read_with(app.cx, |h, _| h.player.signed_in && !h.player.signing_in));
    app.hub.update(app.cx, |hub, cx| hub.player_sign_out(cx));
    assert_eq!(player.told(), [ToPlayer::SignOut]);
    player.says(&mut app, FromPlayer::SignedIn { yes: false });
    assert!(app.hub.read_with(app.cx, |h, _| !h.player.signed_in));
    // Only web links leave the player, whatever a page asks for.
    player.says(&mut app, FromPlayer::Link { url: "file:///etc/passwd".into() });
    assert_eq!(app.cx.opened_url(), None);
}

/// Stands in for the web view of a docked player.
#[derive(Clone, Default)]
struct FakePage {
    loaded: Rc<RefCell<Vec<String>>>,
    tell: Rc<RefCell<Option<UnboundedSender<Page>>>>,
}

impl Browser for FakePage {
    fn load(&self, url: &str) {
        self.loaded.borrow_mut().push(url.into());
    }
    fn reload(&self) {}
    fn ask_signed_in(&self) {}
    fn forget(&self) {}
    fn ask_empty(&self) {}
}

impl FakePage {
    fn install(app: &mut App) -> Self {
        let page = Self::default();
        let fake = page.clone();
        let window = app.cx.update(|window, _| window.window_handle());
        app.hub.update(app.cx, |hub, _| {
            hub.main_window = Some(window);
            hub.player.docked = true;
            hub.player.open_page = Rc::new(move |_, tell, _, _| {
                *fake.tell.borrow_mut() = Some(tell);
                Ok((Box::new(fake.clone()), None))
            });
        });
        page
    }

    fn loaded(&self) -> Vec<String> {
        std::mem::take(&mut *self.loaded.borrow_mut())
    }

    fn says(&self, app: &mut App, page: Page) {
        self.tell.borrow().as_ref().unwrap().send(page).unwrap();
        app.cx.run_until_parked();
    }
}

impl App<'_> {
    fn resize(&mut self, width: f32, height: f32) {
        self.cx.simulate_resize(size(px(width), px(height)));
        self.draw();
    }

    fn at(&mut self, what: &'static str) -> Option<Bounds<Pixels>> {
        self.draw();
        self.cx.debug_bounds(what)
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        let (left, none) = (MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_down(from, left, none);
        let halfway = point((from.x + to.x) / 2., (from.y + to.y) / 2.);
        for at in [halfway, to] {
            self.cx.simulate_mouse_move(at, left, none);
            self.draw();
        }
        self.cx.simulate_mouse_up(to, left, none);
        self.cx.run_until_parked();
    }
}

/// A test window panics when it is asked to move, so this also shows that
/// presses on a tab never reach the title bar behind it.
#[gpui::test]
fn dragging_a_tab_moves_the_tab(cx: &mut TestAppContext) {
    let mut app = start("drag-tab", &[&["ann"], &["bob"], &["cid"]], cx);
    let (first, last) = (app.at("tab-0").unwrap(), app.at("tab-2").unwrap());
    app.drag(first.center(), last.center());
    let names: Vec<_> = app.tabs().into_iter().flatten().flatten().collect();
    assert_eq!(names, ["bob", "cid", "ann"]);
}

#[gpui::test]
fn dragged_chats_split_the_one_they_land_on(cx: &mut TestAppContext) {
    let mut app = start("drag-split", &[&["ann"], &["bob", "cid"], &["dee"], &["eve"]], cx);
    app.resize(1200., 800.);
    let joined = set(&["ann", "bob", "cid", "dee", "eve"]);
    let side = |b: Bounds<Pixels>, x: f32, y: f32| {
        point(b.left() + b.size.width * x, b.top() + b.size.height * y)
    };
    let area = |app: &mut App| {
        let bar = app.at("bar").unwrap();
        Bounds::from_corners(point(px(0.), bar.bottom()), point(px(1200.), px(800.)))
    };

    // A tab next to the chat that is open, which itself has nowhere to go.
    let chats = area(&mut app);
    let own = app.at("tab-0").unwrap().center();
    app.drag(own, side(chats, 0.9, 0.5));
    assert_eq!(app.tabs().len(), 4, "not beside itself");
    let tab = app.at("tab-2").unwrap().center();
    app.drag(tab, side(chats, 0.1, 0.5));
    assert_eq!(
        app.tabs(),
        [vec![vec!["dee"], vec!["ann"]], vec![vec!["bob"], vec!["cid"]], vec![vec!["eve"]]]
    );
    assert_eq!(app.pane().read_with(app.cx, |p, _| p.login.clone()), "dee");

    // Below the one on the right. Only the half it will take lights up.
    let (left, none) = (MouseButton::Left, Modifiers::default());
    let tab = app.at("tab-2").unwrap().center();
    app.cx.simulate_mouse_down(tab, left, none);
    for at in [side(chats, 0.4, 0.5), side(chats, 0.75, 0.9)] {
        app.cx.simulate_mouse_move(at, left, none);
        app.draw();
    }
    let half = app.at("landing").expect("it shows where");
    assert!(
        half.left() > px(590.) && half.top() > px(400.) && half.right() > px(1190.),
        "{half:?}"
    );
    // Back out of the chats, nothing is shown and nothing happens.
    app.cx.simulate_mouse_move(point(px(600.), px(5.)), left, none);
    assert_eq!(app.at("landing"), None);
    app.cx.simulate_mouse_move(side(chats, 0.75, 0.9), left, none);
    app.draw();
    app.cx.simulate_mouse_up(side(chats, 0.75, 0.9), left, none);
    app.cx.run_until_parked();
    assert_eq!(app.at("landing"), None);
    assert_eq!(app.tabs(), [vec![vec!["dee"], vec!["ann", "eve"]], vec![vec!["bob"], vec!["cid"]]]);

    // A tab with several chats brings them all, stacked when it lands on top.
    let tab = app.at("tab-1").unwrap().center();
    app.drag(tab, side(chats, 0.25, 0.1));
    assert_eq!(app.tabs(), [[vec!["bob", "cid", "dee"], vec!["ann", "eve"]]]);

    // One chat moves by its name, within the tab and out of it.
    let name = app.at("grab-cid").unwrap().center();
    app.drag(name, side(chats, 0.98, 0.25));
    assert_eq!(app.tabs(), [[vec!["bob", "dee"], vec!["ann", "eve"], vec!["cid"]]]);
    let (name, bar) = (app.at("grab-ann").unwrap().center(), app.at("bar").unwrap().center());
    app.drag(name, bar);
    let name = app.at("grab-ann").unwrap().center();
    app.drag(name, bar);
    assert_eq!(app.tabs(), [vec![vec!["bob", "dee"], vec!["eve"], vec!["cid"]], vec![vec!["ann"]]]);
    assert_eq!(app.pane().read_with(app.cx, |p, _| p.login.clone()), "ann");
    app.keys("main-1");
    let (name, tab) = (app.at("grab-dee").unwrap().center(), app.at("tab-0").unwrap().center());
    app.drag(name, tab);
    assert_eq!(app.tabs()[0], [["dee"]], "a tab of its own, in that place");

    // Moved chats still work, and none of them ever left.
    assert!(app.joined().iter().all(|j| *j == joined), "never disconnects");
    app.keys("main-w");
    assert_eq!(app.joined().last(), Some(&set(&["ann", "bob", "cid", "eve"])));
}

#[gpui::test]
fn many_tabs_leave_room_to_move_the_window(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..30).map(|i| format!("channel{i}")).collect();
    let names: Vec<[&str; 1]> = names.iter().map(|n| [n.as_str()]).collect();
    let tabs: Vec<&[&str]> = names.iter().map(|n| n.as_slice()).collect();
    let mut app = start("many-tabs", &tabs, cx);
    app.resize(700., 500.);
    let bar = app.at("bar").unwrap();
    assert!(bar.size.width >= px(40.) && bar.size.height > px(30.), "{bar:?}");
    assert!(bar.right() < px(700.), "{bar:?}");
}

#[test]
fn the_title_bar_has_its_pictures() {
    use gpui::AssetSource;
    use gpui_component::{IconName, IconNamed};
    let buttons = [
        IconName::WindowMinimize,
        IconName::WindowMaximize,
        IconName::WindowRestore,
        IconName::WindowClose,
    ];
    for button in buttons {
        let path = button.path();
        assert!(Assets.load(&path).unwrap().is_some(), "{path}");
    }
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn the_tabs_use_the_room_of_the_hidden_window_buttons(cx: &mut TestAppContext) {
    let mut app = start("full-screen", &[&["ann"]], cx);
    let mut switch = |width, height| {
        app.cx.update(|window, _| window.toggle_fullscreen());
        app.resize(width, height);
        f32::from(app.at("tab-0").unwrap().left())
    };
    assert_eq!(switch(1440., 900.), 12.);
    assert!(switch(1100., 760.) >= 80., "the window buttons are back");
}

/// Windows shows the web view above everything, so it has to know what to leave free.
#[cfg(windows)]
#[gpui::test]
fn what_is_above_the_stream_is_left_free(cx: &mut TestAppContext) {
    let mut app = start("above", &[&["ann"]], cx);
    let page = FakePage::install(&mut app);
    let (picture, mut place) = crate::inside::Picture::fake();
    app.hub.update(app.cx, |hub, _| {
        hub.player.open_page =
            Rc::new(move |_, _, _, _| Ok((Box::new(page.clone()), Some(picture.clone()))));
    });
    app.resize(1200., 800.);
    app.keys("main-shift-p");
    let alone = place().unwrap();
    assert!(alone.above.is_empty() && !alone.blocked);

    app.keys("main-,");
    let dialog = app.at("dialog").unwrap();
    let now = place().unwrap();
    assert_eq!(now.area, alone.area);
    assert!(now.blocked, "clicks beside a dialog close it");
    let [above] = now.above[..] else { panic!("one dialog is open") };
    let scale = app.cx.update(|window, _| window.scale_factor());
    assert_eq!(above.width, (f32::from(dialog.size.width) * scale).round() as i32);

    app.keys("escape");
    app.draw();
    assert_eq!(place().unwrap(), alone);
}

#[gpui::test]
fn the_stream_sits_beside_the_chats(cx: &mut TestAppContext) {
    let mut app = start("docked", &[&["ann"], &["bob"]], cx);
    let page = FakePage::install(&mut app);
    app.sign_in();
    app.resize(1200., 800.);
    assert!(app.at("divider").is_none());
    app.keys("main-shift-p");
    assert_eq!(page.loaded(), [stream_url("ann")]);
    app.write("hi");
    assert_eq!(app.typed(), "hi", "the keyboard stays with the chat");

    // The line between them can be dragged, within limits, and stays put.
    let divider = app.at("divider").unwrap().center();
    assert_eq!(app.at("chats").unwrap().size.width, px(340.));
    app.drag(divider, point(px(700.), px(400.)));
    assert_eq!(app.at("chats").unwrap().size.width, px(500.));
    app.cx.executor().advance_clock(std::time::Duration::from_secs(1));
    app.cx.run_until_parked();
    let saved = Settings::load(&Paths::under(&app.home).settings).unwrap();
    assert_eq!(saved.player.chat_width, 500.);
    let divider = app.at("divider").unwrap().center();
    app.drag(divider, point(px(20.), px(400.)));
    assert_eq!(app.at("chats").unwrap().size.width, px(800.), "the stream keeps its 400");

    // The chats can be on the other side too, where the line works the other way.
    let click = |app: &mut App, what: &'static str| {
        let at = app.at(what).unwrap().center();
        app.cx.simulate_click(at, Modifiers::default());
    };
    assert_eq!(app.at("stage").unwrap().left(), px(0.));
    click(&mut app, "switch-sides");
    app.write("?");
    assert_eq!(app.typed(), "hi?", "after the button");
    assert_eq!(app.at("chats").unwrap().left(), px(0.));
    assert_eq!(app.at("chats").unwrap().size.width, px(800.), "as wide as before");
    assert_eq!(app.at("stage").unwrap().right(), px(1200.));
    let divider = app.at("divider").unwrap().center();
    app.drag(divider, point(px(450.), px(400.)));
    assert_eq!(app.at("chats").unwrap().size.width, px(450.));
    app.write("!");
    assert_eq!(app.typed(), "hi?!", "the keyboard stays with the chat");
    app.cx.executor().advance_clock(std::time::Duration::from_secs(1));
    app.cx.run_until_parked();
    let saved = Settings::load(&Paths::under(&app.home).settings).unwrap();
    assert!(saved.player.chat_left);
    click(&mut app, "switch-sides");
    assert_eq!(app.at("stage").unwrap().left(), px(0.));
    click(&mut app, "switch-sides");

    // Above the chats when there is no room beside them.
    app.resize(500., 800.);
    assert!(app.at("switch-sides").is_none(), "nothing to switch");
    assert!(app.at("divider").is_none());
    assert!(app.at("stage").unwrap().size.height >= px(300.));
    app.resize(1200., 800.);

    // The other tab, dialogs and other chats leave it alone; asking again closes it.
    app.keys("main-2 main-, escape");
    assert!(page.loaded().is_empty());
    assert!(app.at("stage").is_some());
    app.keys("main-1 main-shift-p");
    assert!(app.at("stage").is_none());
    assert!(app.hub.read_with(app.cx, |h, _| !h.player.is_open() && h.player.channel.is_none()));
    app.keys("main-shift-p");
    assert_eq!(page.loaded(), [stream_url("ann")]);
    assert!(app.at("stage").is_some());
}

#[gpui::test]
fn signing_in_takes_over_the_window_and_gives_it_back(cx: &mut TestAppContext) {
    let mut app = start("docked-in", &[&["ann"]], cx);
    let page = FakePage::install(&mut app);
    app.resize(1200., 800.);
    app.keys("main-shift-p main-,");
    page.loaded();
    app.hub.update(app.cx, |hub, cx| hub.player_sign_in(cx));
    app.cx.run_until_parked();
    assert_eq!(page.loaded(), [SIGN_IN]);
    assert!(app.at("chats").is_none() && app.at("dialog").is_none(), "nothing is in the way");
    page.says(&mut app, Page::SignedIn(true));
    assert_eq!(page.loaded(), [stream_url("ann")]);
    assert!(app.at("chats").is_some());
    assert!(app.hub.read_with(app.cx, |h, _| h.player.signed_in && !h.player.signing_in));

    // Going back to the stream instead of approving gives up on that.
    app.hub.update(app.cx, |hub, cx| hub.start_sign_in(Tools::default(), cx));
    app.event(Event::OpenBrowser("https://id.twitch.tv/x".into()));
    assert_eq!(page.loaded(), ["https://id.twitch.tv/x"]);
    app.view.update(app.cx, |view, cx| view.leave_stage(cx));
    app.cx.run_until_parked();
    assert_eq!(page.loaded(), [stream_url("ann")]);
    assert!(app.hub.read_with(app.cx, |h, _| h.sign_in == SignIn::Out && !h.is_approving()));

    // A page that can't be made is reported, and doesn't count as open.
    app.keys("main-shift-p");
    app.hub.update(app.cx, |hub, _| {
        hub.player.open_page = Rc::new(|_, _, _, _| anyhow::bail!("no web view"));
    });
    app.keys("main-shift-p");
    let problem = app.hub.read_with(app.cx, |h, _| h.player.problem.clone()).unwrap();
    assert!(problem.contains("no web view"));
    assert!(app.hub.read_with(app.cx, |h, _| !h.player.is_open()));
}

#[gpui::test]
fn a_reopened_chat_shows_what_was_said_before(cx: &mut TestAppContext) {
    let mut app = start("history", &[&["ann"]], cx);
    let old = |id: &str, login: &str| {
        let user = User { id: format!("id-{login}"), login: login.into(), name: login.into() };
        let text = "hey @me".to_string();
        Message { id: id.into(), user, text, highlight: true, at_ms: 1, ..Default::default() }
    };
    let messages = vec![(old("1", "eve"), true), (old("2", "bob"), false)];
    app.event(Event::History { channel: "ann".into(), messages });
    app.say("ann", "3", "zoe", "new");
    let channel = app.hub.read_with(app.cx, |hub, _| hub.channels["ann"].clone());
    channel.read_with(app.cx, |c, _| {
        let rows: Vec<_> = c.log.iter().collect();
        let ids: Vec<_> = rows.iter().map(|r| r.message.borrow().id.clone()).collect();
        assert_eq!(ids, ["1", "2", "", "3"], "a line parts old from new");
        let removed: Vec<_> = rows.iter().map(|r| r.deleted.get()).collect();
        assert_eq!(removed, [true, false, false, false]);
        assert!(c.people.contains_key("bob"), "names can be completed");
        assert_eq!(c.mentions, 0, "old mentions are not news");
    });
    app.hub.read_with(app.cx, |hub, _| assert!(hub.mentions.is_empty()));
}

fn live(login: &str, game: &str) -> Stream {
    let (login, game) = (login.to_owned(), game.to_owned());
    Stream {
        name: login.clone(),
        login,
        game,
        title: String::new(),
        viewers: 5,
        since: String::new(),
        preview: "p".into(),
    }
}

/// Which lists of live channels were asked for.
fn asked(app: &App) -> Vec<LiveList> {
    let list = |c| if let Command::LoadLive(list) = c { Some(list) } else { None };
    app.sent.borrow_mut().drain(..).filter_map(list).collect()
}

#[gpui::test]
fn live_channels_open_from_the_panel(cx: &mut TestAppContext) {
    let mut app = start("live", &[&["ann"]], cx);
    let player = FakePlayer::install(&mut app);
    app.keys("main-shift-l");
    assert!(asked(&app).is_empty(), "nobody is signed in");
    app.sign_in();
    assert_eq!(asked(&app), [LiveList::Followed], "signing in is enough");
    // Signing in moved the keyboard to the chat. Opening the panel takes it back.
    app.keys("main-shift-l main-shift-l");

    let streams = vec![live("ann", "Chess"), live("bob", "Factorio"), live("cid", "Chess")];
    app.event(Event::Live { list: LiveList::Followed, result: Ok(streams) });
    app.write("facto");
    app.keys("enter");
    assert_eq!(app.tabs(), [[["ann"]], [["bob"]]], "the one that matches");

    // The filter still says "facto", so bob is the only row.
    app.draw();
    let at = app.cx.debug_bounds("live-watch-0").expect("a button for the stream").center();
    app.cx.simulate_click(at, Modifiers::default());
    app.cx.run_until_parked();
    assert_eq!(player.told(), [watch("bob")]);
    assert_eq!(app.tabs().len(), 2, "the chat is open already");

    app.event(Event::Live { list: LiveList::Followed, result: Err(anyhow::anyhow!("no")) });
    app.hub.read_with(app.cx, |h, _| {
        assert_eq!(h.live[&LiveList::Followed].len(), 3, "the old list stays");
        assert!(h.live_problem.is_some());
    });
    app.event(Event::SignedOut { reason: None });
    assert!(app.hub.read_with(app.cx, |h, _| h.live.is_empty() && h.live_problem.is_none()));
}

#[gpui::test]
fn followed_channels_need_their_permission(cx: &mut TestAppContext) {
    let mut app = start("follows", &[&["ann"]], cx);
    let scopes = MOD_SCOPES.iter().map(|s| s.to_string()).collect();
    app.event(Event::SignedIn(Account { id: "me".into(), login: "me".into(), scopes }));
    app.keys("main-shift-l");
    assert!(asked(&app).is_empty(), "Twitch would say no");
    app.draw();
    let at = app.cx.debug_bounds("live-sign-in").expect("a way to allow it").center();
    app.cx.simulate_click(at, Modifiers::default());
    let sent = app.sent.borrow();
    assert!(
        matches!(sent.last(), Some(Command::SignIn(Tools { moderator: true, .. }))),
        "keeps mod tools"
    );
}

#[gpui::test]
fn only_visible_live_channels_load_a_picture(cx: &mut TestAppContext) {
    let mut app = start("previews", &[&["ann"]], cx);
    app.sign_in();
    app.keys("main-shift-l");
    let streams = (0..100).map(|n| live(&format!("c{n}"), "Chess")).collect();
    app.event(Event::Live { list: LiveList::Followed, result: Ok(streams) });
    app.draw();
    let asked: Vec<_> = app
        .sent
        .borrow_mut()
        .drain(..)
        .filter_map(|c| if let Command::LoadPreview { login, .. } = c { Some(login) } else { None })
        .collect();
    assert!(asked.contains(&"c0".to_owned()) && asked.len() < 30, "{asked:?}");
}

#[gpui::test]
fn hidden_people_and_words_disappear_and_come_back(cx: &mut TestAppContext) {
    let mut app = start("hiding", &[&["ann"], &["bob"]], cx);
    app.sign_in();
    app.say("ann", "1", "bot", "buy this");
    app.say("ann", "2", "eve", "hello");
    // The first Enter picks the suggested name.
    app.write("/hide @Bot");
    app.keys("enter enter");
    let hidden = |app: &mut App| -> Vec<bool> {
        app.hub.read_with(app.cx, |h, cx| {
            h.channels["ann"].read(cx).log.iter().map(|r| r.hidden.get()).collect()
        })
    };
    assert_eq!(hidden(&mut app), [true, false], "also what is there already");
    app.hub.update(app.cx, |h, cx| h.change(cx, |s| s.hide.words = vec!["free skins".into()]));
    app.say("ann", "3", "bot", "again");
    app.say("ann", "4", "eve", "FREE skins!");
    app.say("ann", "5", "me", "free skins, really?");
    assert_eq!(hidden(&mut app), [true, false, true, true, false], "but never my own");

    app.say("bob", "6", "bot", "@me look");
    assert_eq!(app.counts("bob"), (0, 0), "nothing to come back for");
    assert!(app.hub.read_with(app.cx, |h, _| h.mentions.is_empty()));

    // Picking with the keyboard skips them.
    app.keys("main-j up d");
    let removed = app.moderated();
    assert_eq!(removed[0].1, ModAction::Delete { message_id: "2".into() });
    app.keys("escape");
    app.write("/unhide bot");
    app.keys("enter");
    assert_eq!(hidden(&mut app), [false, false, false, true, false]);
    let saved = fs::read_to_string(Paths::under(&app.home).settings).unwrap();
    assert!(saved.contains("free skins"));
}

#[gpui::test]
fn channels_that_go_live_are_announced_once(cx: &mut TestAppContext) {
    let mut app = start("onair", &[&["ann"]], cx);
    app.sign_in();
    app.keys("main-shift-l");
    let streams = vec![live("bob", "Chess")];
    app.event(Event::Live { list: LiveList::Followed, result: Ok(streams) });
    app.draw();
    let at = app.cx.debug_bounds("live-bell-0").expect("a bell").center();
    app.cx.simulate_click(at, Modifiers::default());
    app.cx.run_until_parked();
    app.hub.read_with(app.cx, |h, _| assert_eq!(h.settings.notify.live, ["bob"]));
    assert_eq!(app.tabs().len(), 1, "the bell doesn't open the chat");

    app.sent.borrow_mut().clear();
    app.hub.read_with(app.cx, |h, _| h.check_live());
    let asked = app.sent.borrow_mut().pop();
    assert!(matches!(asked, Some(Command::CheckLive(who)) if who == ["bob"]));
    let mut news = |on: bool| {
        let streams = if on { vec![live("bob", "Chess")] } else { vec![] };
        app.event(Event::OnAir { asked: vec!["bob".into()], streams });
        app.news()
    };
    assert!(news(true).is_empty(), "live since before we asked");
    assert!(news(false).is_empty() && news(true).is_empty(), "a hiccup, not a new stream");
    app.event(Event::SignedOut { reason: None });
    app.sign_in();
    let mut news = |on: bool| {
        let streams = if on { vec![live("bob", "Chess")] } else { vec![] };
        app.event(Event::OnAir { asked: vec!["bob".into()], streams });
        app.news()
    };
    assert!(news(false).is_empty());
    assert_eq!(news(true), ["bob is live"]);
    assert!(news(true).is_empty(), "once is enough");
}

#[gpui::test]
fn own_commands_and_the_newer_built_in_ones(cx: &mut TestAppContext) {
    let mut app = start("commands", &[&["ann"]], cx);
    app.sign_in();
    app.hub.update(app.cx, |h, cx| {
        h.change(cx, |s| {
            s.commands.insert("hello".into(), "Welcome to {channel}, {1}!".into());
            s.commands.insert("nap".into(), "/slow {1}".into());
        });
    });
    let mut run = |text: &str| {
        app.sent.borrow_mut().clear();
        app.write(text);
        app.keys("enter");
        app.sent.borrow_mut().pop()
    };
    let said = run("/hello bob");
    assert!(matches!(said, Some(Command::Send { text, .. }) if text == "Welcome to ann, bob!"));
    let mode = |c| match c {
        Some(Command::Moderate { action: ModAction::Mode(mode), .. }) => mode,
        _ => panic!("no chat mode"),
    };
    assert_eq!(mode(run("/nap 1m")), ChatMode::Slow(Some(60)));
    assert_eq!(mode(run("/followers 10")), ChatMode::Followers(Some(10)));
    assert_eq!(mode(run("/followers 2h")), ChatMode::Followers(Some(120)));
    assert_eq!(mode(run("/emoteonlyoff")), ChatMode::Emotes(false));
    assert!(matches!(run("/clip"), Some(Command::Clip(c)) if c == "ann"));
    assert!(matches!(run("/uptime"), Some(Command::Uptime(c)) if c == "ann"));
    let whisper = run("/w @Eve hi there");
    assert!(
        matches!(whisper, Some(Command::Whisper { to, text, .. }) if to == "eve" && text == "hi there")
    );
    let from = User { id: "9".into(), login: "pia".into(), name: "Pia".into() };
    app.event(Event::Whisper { from, text: "psst".into() });
    app.sent.borrow_mut().clear();
    app.write("/r yes?");
    app.keys("enter");
    let answer = app.sent.borrow_mut().pop();
    assert!(matches!(answer, Some(Command::Whisper { to, .. }) if to == "pia"));

    // Enter finishes a name first, and runs it the second time.
    app.write("/upt");
    app.keys("enter");
    assert_eq!(app.typed(), "/uptime ");
    app.keys("enter");
    assert!(matches!(app.sent.borrow_mut().pop(), Some(Command::Uptime(_))));
}

#[gpui::test]
fn older_sign_ins_keep_working_and_say_what_is_missing(cx: &mut TestAppContext) {
    let mut app = start("scopes", &[&["ann"]], cx);
    let new = [CLIPS, WHISPERS, CHAT_MODES];
    let scopes = CHAT_SCOPES.iter().chain(MOD_SCOPES).filter(|s| !new.contains(s));
    let scopes = scopes.map(|s| s.to_string()).collect();
    let account = Account { id: "me".into(), login: "me".into(), scopes };
    assert!(account.can_moderate() && !account.up_to_date());
    app.event(Event::SignedIn(account));
    let channels = vec![Channel { id: "77".into(), login: "ann".into() }];
    app.event(Event::ModQueue(ModEvent::Reset { channels }));
    app.sent.borrow_mut().clear();
    for text in ["/clip", "/w eve hi", "/slow"] {
        app.write(text);
        app.keys("enter");
        assert!(app.sent.borrow().is_empty() && app.typed() == text, "{text}");
        let pane = app.pane();
        pane.update_in(app.cx, |p, window, cx| {
            p.input.update(cx, |i, cx| i.set_value("", window, cx));
        });
    }
}

#[gpui::test]
fn streamer_mode_keeps_things_private(cx: &mut TestAppContext) {
    let mut app = start("streamer", &[&["ann"], &["bob"]], cx);
    app.sign_in();
    let lines =
        |app: &mut App| app.hub.read_with(app.cx, |h, cx| h.channels["ann"].read(cx).log.len());
    app.say("bob", "1", "eve", "@me hi");
    assert_eq!(app.news().len(), 1);

    app.hub.update(app.cx, |h, cx| h.set_broadcasting(true, cx));
    let from = User { id: "9".into(), login: "pia".into(), name: "Pia".into() };
    app.event(Event::Whisper { from, text: "a secret".into() });
    app.say("ann", "2", "eve", "@me hi");
    assert_eq!(lines(&mut app), 1, "the whisper waits");
    assert!(app.news().is_empty());

    let held = Held {
        message_id: "h".into(),
        channel: Channel { id: "77".into(), login: "ann".into() },
        user_id: "8".into(),
        login: "rude".into(),
        name: "Rude".into(),
        text: "bad".into(),
        reason: String::new(),
    };
    app.event(Event::ModQueue(ModEvent::Held(held)));
    app.keys("main-shift-u a");
    assert!(app.moderated().is_empty(), "nobody decides on what they can't see");

    app.hub.update(app.cx, |h, cx| h.set_broadcasting(false, cx));
    assert_eq!(lines(&mut app), 2, "now it shows");
    app.hub.update(app.cx, |h, cx| h.change(cx, |s| s.streamer_mode = StreamerMode::Off));
    app.hub.update(app.cx, |h, cx| h.set_broadcasting(true, cx));
    assert!(!app.hub.read_with(app.cx, |h, _| h.streaming()));
}

#[gpui::test]
fn streamers_run_their_stream_from_a_panel(cx: &mut TestAppContext) {
    let mut app = start("stream", &[&["ann"]], cx);
    let click = |app: &mut App, what: &'static str| {
        app.draw();
        let at = app.cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}")).center();
        app.cx.simulate_click(at, Modifiers::default());
        app.cx.run_until_parked();
    };
    app.sign_in();
    app.keys("main-shift-s");
    app.sent.borrow_mut().clear();
    click(&mut app, "stream-tools");
    let both = Tools { moderator: true, streamer: true };
    assert!(matches!(app.sent.borrow().last(), Some(Command::SignIn(t)) if *t == both));

    let scopes = both.scopes().iter().map(|s| s.to_string()).collect();
    app.event(Event::SignedIn(Account { id: "me".into(), login: "me".into(), scopes }));
    let asked =
        |app: &App| app.sent.borrow().iter().filter(|c| matches!(c, Command::LoadMyStream)).count();
    assert_eq!(asked(&app), 1, "the open panel goes on by itself");
    let stream = MyStream {
        title: "Old".into(),
        category: Category { id: "7".into(), name: "Chess".into() },
        on_air: Some(OnAir { since: "2026-01-02T03:04:05Z".into(), viewers: 3 }),
        modes: Modes { slow: Some(30), ..Default::default() },
        ads: None,
        votes: None,
    };
    app.event(Event::MyStream(Ok(stream.clone())));

    // A new title and category. A refresh meanwhile leaves the writing alone.
    let edits = |app: &App| {
        let edit = |c| match c {
            Command::EditStream { title, category } => Some((title, category.map(|c| c.id))),
            _ => None,
        };
        app.sent.borrow_mut().drain(..).filter_map(edit).collect::<Vec<_>>()
    };
    click(&mut app, "stream-title");
    app.keys("main-a");
    app.write("New");
    app.event(Event::MyStream(Ok(stream.clone())));
    click(&mut app, "stream-category");
    app.keys("main-a");
    app.write("fact");
    app.keys("enter");
    assert!(edits(&app).is_empty(), "not a category yet");
    let found = vec![Category { id: "8".into(), name: "Factorio".into() }];
    app.event(Event::Categories { query: "fact".into(), found });
    app.keys("enter enter");
    let edit = (Some("New".to_owned()), Some("8".to_owned()));
    assert_eq!(edits(&app), [edit]);
    app.keys("enter");
    assert!(edits(&app).is_empty(), "one at a time");
    app.event(Event::StreamEdited {
        title: Some("New".into()),
        category: Some(Category { id: "8".into(), name: "Factorio".into() }),
        result: Ok(()),
    });
    app.keys("enter");
    assert!(edits(&app).is_empty(), "nothing left to save");

    // Chat modes are switches, and follow Twitch's answer.
    click(&mut app, "mode-Slow");
    let off = ModAction::Mode(ChatMode::Slow(None));
    assert_eq!(app.moderated(), [("me".into(), off.clone())]);
    app.event(Event::Done { channel: "me".into(), action: off, label: "x".into() });
    click(&mut app, "mode-Slow");
    let on = ModAction::Mode(ChatMode::Slow(Some(30)));
    assert_eq!(app.moderated(), [("me".into(), on.clone())]);
    let no = Event::Failed { channel: "me".into(), action: Some(on), text: "No".into() };
    app.event(no);
    assert_eq!(app.hub.read_with(app.cx, |h, _| h.own.problem.clone()), Some("No".into()));
}

#[gpui::test]
fn activity_waits_until_it_is_seen(cx: &mut TestAppContext) {
    let mut app = start("activity", &[&["ann"]], cx);
    let scopes = Tools { moderator: false, streamer: true }.scopes();
    let scopes: Vec<_> = scopes.iter().map(|s| s.to_string()).collect();
    let account = |id: &str| Account { id: id.into(), login: id.into(), scopes: scopes.clone() };
    app.event(Event::SignedIn(account("me")));
    app.hub.update(app.cx, |hub, cx| hub.hide("troll", true, cx));
    let state = |app: &App| app.hub.read_with(app.cx, |h, _| (h.own.unseen, h.own.feed.len()));

    let past = Activity {
        id: "0".into(),
        user: User::default(),
        at_ms: 5,
        what: What::Raided { viewers: 2 },
    };
    app.event(Event::PastActivity(vec![past]));
    app.event(did("1", "eve", What::Followed));
    app.event(did("1", "eve", What::Followed));
    app.event(did("2", "troll", What::Followed));
    assert_eq!(state(&app), (1, 3), "only what is new, once, and nobody hidden");

    app.keys("main-shift-s");
    app.event(did("3", "bob", What::Cheered { bits: 5, text: "gg".into() }));
    assert_eq!(state(&app), (0, 4), "it is on screen");
    app.draw();
    let at = app.cx.debug_bounds("activity-0").expect("the newest").center();
    app.cx.simulate_click(at, Modifiers::default());
    app.cx.run_until_parked();
    assert_eq!(app.pane().read_with(app.cx, |p, _| p.login.clone()), "me", "their card is there");
    app.keys("main-shift-s");
    app.event(did("4", "bob", What::Followed));
    assert_eq!(state(&app), (1, 5), "closed again");

    app.event(Event::SignedIn(account("me")));
    assert_eq!(state(&app), (1, 5), "the same person signed in again");
    app.event(Event::SignedIn(account("other")));
    assert_eq!(state(&app), (0, 0));
}

#[gpui::test]
fn ads_raids_and_shoutouts_need_a_clear_yes(cx: &mut TestAppContext) {
    let mut app = start("show", &[&["me"], &["ann"]], cx);
    let click = |app: &mut App, what: &'static str| {
        app.draw();
        let at = app.cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}")).center();
        app.cx.simulate_click(at, Modifiers::default());
        app.cx.run_until_parked();
    };
    let shown = |app: &App| {
        let action = |c| if let Command::Show(action) = c { Some(action) } else { None };
        app.sent.borrow_mut().drain(..).filter_map(action).collect::<Vec<_>>()
    };
    let account = |scopes: Vec<&str>| {
        let scopes = scopes.iter().map(|s| s.to_string()).collect();
        Event::SignedIn(Account { id: "me".into(), login: "me".into(), scopes })
    };
    let next_at = chat_core::now_ms() / 1000 + 600;
    let stream = MyStream {
        on_air: Some(OnAir { since: "2026-01-02T03:04:05Z".into(), viewers: 3 }),
        ads: Some(Ads { next_at, length: 60, snoozes: 1 }),
        ..Default::default()
    };

    // Streamer tools from before these came along.
    let tools = Tools { moderator: false, streamer: true };
    let old = tools.scopes().into_iter().filter(|s| !SHOW_SCOPES.contains(s)).collect();
    app.event(account(old));
    app.keys("main-1");
    app.write("/raid bob");
    app.keys("enter");
    assert!(shown(&app).is_empty());
    app.keys("main-a backspace main-shift-s");
    app.event(Event::MyStream(Ok(stream.clone())));
    click(&mut app, "show-tools");
    assert!(matches!(app.sent.borrow().last(), Some(Command::SignIn(t)) if *t == tools));

    app.event(account(tools.scopes()));
    app.event(Event::MyStream(Ok(stream.clone())));
    shown(&app);
    click(&mut app, "run-ad");
    assert!(shown(&app).is_empty(), "first it asks for how long");
    click(&mut app, "ad-60");
    assert_eq!(shown(&app), [ShowAction::Ad(60)]);
    click(&mut app, "snooze");
    assert_eq!(shown(&app), [ShowAction::SnoozeAd]);
    let ran = Shown { seconds: 60, again: 480, ..Default::default() };
    app.event(Event::Shown { action: ShowAction::Ad(60), result: Ok(ran) });
    app.draw();
    assert!(app.cx.debug_bounds("run-ad").is_none(), "not while one runs");

    app.event(Event::Live {
        list: LiveList::Followed,
        result: Ok(vec![live("me", "Chess"), live("ann", "Chess"), live("bob", "Chess")]),
    });
    click(&mut app, "raid");
    app.write("bo");
    assert!(shown(&app).is_empty());
    click(&mut app, "raid-target-0");
    assert_eq!(shown(&app), [ShowAction::Raid("bob".into())]);
    let raid = |name: &str| Event::Shown {
        action: ShowAction::Raid("bob".into()),
        result: Ok(Shown { name: name.into(), ..Default::default() }),
    };
    app.event(raid("Bob"));
    click(&mut app, "cancel-raid");
    assert_eq!(shown(&app), [ShowAction::CancelRaid]);
    app.event(Event::ModQueue(ModEvent::RaidSent { to: "Bob".into(), viewers: 1 }));
    app.hub.read_with(app.cx, |h, _| {
        assert_eq!(
            (h.own.raid.is_none(), h.own.note.as_deref()),
            (true, Some("Raided Bob with 1 viewer."))
        );
    });

    app.event(did("1", "eve", What::Raided { viewers: 9 }));
    click(&mut app, "shoutout-0");
    assert_eq!(shown(&app), [ShowAction::Shoutout("eve".into())], "and no user card");

    // The same from the chat, but only from one's own.
    app.keys("main-shift-s main-1");
    for (text, action) in [
        ("/commercial 1m", Some(ShowAction::Ad(60))),
        ("/commercial 9m", None),
        ("/raid @Bob", Some(ShowAction::Raid("bob".into()))),
        ("/unraid", Some(ShowAction::CancelRaid)),
        ("/shoutout bob", Some(ShowAction::Shoutout("bob".into()))),
    ] {
        app.keys("main-a backspace");
        app.write(text);
        app.keys("enter");
        assert_eq!(shown(&app), action.into_iter().collect::<Vec<_>>(), "{text}");
    }
    app.keys("main-2");
    app.write("/raid bob");
    app.keys("enter");
    assert!(shown(&app).is_empty(), "someone else's chat");
}

#[gpui::test]
fn polls_and_predictions_run_from_the_panel(cx: &mut TestAppContext) {
    let mut app = start("votes", &[&["me"]], cx);
    let click = |app: &mut App, what: &'static str| {
        app.draw();
        let at = app.cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}")).center();
        app.cx.simulate_click(at, Modifiers::default());
        app.cx.run_until_parked();
    };
    let shown = |app: &App| {
        let action = |c| if let Command::Show(action) = c { Some(action) } else { None };
        app.sent.borrow_mut().drain(..).filter_map(action).collect::<Vec<_>>()
    };
    let there = |app: &mut App, what: &'static str| {
        app.draw();
        app.cx.debug_bounds(what).is_some()
    };
    let account = |scopes: Vec<&str>| {
        let scopes = scopes.iter().map(|s| s.to_string()).collect();
        Event::SignedIn(Account { id: "me".into(), login: "me".into(), scopes })
    };
    let vote = |kind, id: &str, state, counts: [u64; 2]| Vote {
        kind,
        id: id.into(),
        title: "Do I win?".into(),
        choices: [("a", "Yes"), ("b", "No")]
            .into_iter()
            .zip(counts)
            .map(|((id, title), count)| Choice {
                id: id.into(),
                title: title.into(),
                count,
                people: 1,
            })
            .collect(),
        state,
        ends_at_ms: chat_core::now_ms() + 60_000,
        winner: None,
    };
    let stream = |votes| Event::MyStream(Ok(MyStream { votes, ..Default::default() }));
    let changed = |vote| Event::ModQueue(ModEvent::Vote(vote));

    // Signed in before these came along.
    let tools = Tools { moderator: false, streamer: true };
    let old = tools.scopes().into_iter().filter(|s| !VOTE_SCOPES.contains(s)).collect();
    app.event(account(old));
    app.keys("main-shift-s");
    app.event(stream(None));
    assert!(!there(&mut app, "new-poll"));
    click(&mut app, "show-tools");
    assert!(matches!(app.sent.borrow().last(), Some(Command::SignIn(t)) if *t == tools));

    // An old poll isn't news.
    app.event(account(tools.scopes()));
    app.event(stream(Some(vec![vote(VoteKind::Poll, "old", VoteState::Over, [1, 2])])));
    assert!(!there(&mut app, "poll-0") && !there(&mut app, "show-tools"));
    shown(&app);

    click(&mut app, "new-poll");
    app.write("Do I win?");
    click(&mut app, "choice-0");
    app.write("Yes");
    click(&mut app, "start-vote");
    assert!(shown(&app).is_empty(), "one choice is no choice");
    click(&mut app, "choice-1");
    app.write("No, and this is far too long");
    click(&mut app, "start-vote");
    assert!(shown(&app).is_empty(), "too long for Twitch");
    click(&mut app, "choice-1");
    app.keys("main-a backspace");
    app.write("No");
    assert!(there(&mut app, "choice-2"), "room for one more");
    click(&mut app, "length-60");
    click(&mut app, "start-vote");
    click(&mut app, "start-vote");
    let new = NewVote {
        kind: VoteKind::Poll,
        title: "Do I win?".into(),
        choices: vec!["Yes".into(), "No".into()],
        seconds: 60,
    };
    let start_poll = ShowAction::StartVote(new);
    assert_eq!(shown(&app), std::slice::from_ref(&start_poll), "only once");
    let refused = Err(anyhow::anyhow!("no"));
    app.event(Event::Shown { action: start_poll.clone(), result: refused });
    click(&mut app, "start-vote");
    assert_eq!(shown(&app), std::slice::from_ref(&start_poll), "what was written is still there");
    let poll = vote(VoteKind::Poll, "p", VoteState::Open, [0, 0]);
    let started = Shown { vote: Some(poll), ..Default::default() };
    app.event(Event::Shown { action: start_poll, result: Ok(started) });
    assert!(!there(&mut app, "question") && !there(&mut app, "new-poll"));

    app.event(changed(vote(VoteKind::Poll, "p", VoteState::Open, [3, 1])));
    click(&mut app, "poll-0");
    click(&mut app, "end-poll");
    let end = ShowAction::EndVote { id: "p".into(), how: Ending::EndPoll };
    assert_eq!(shown(&app), [end]);
    app.event(changed(vote(VoteKind::Poll, "p", VoteState::Over, [4, 1])));
    app.event(changed(vote(VoteKind::Poll, "p", VoteState::Open, [3, 1])));
    app.hub.read_with(app.cx, |h, _| assert_eq!(h.own.votes[0].total(), 5, "it stays over"));
    click(&mut app, "close-poll");
    // Twitch says it a second time when it puts the poll away.
    app.event(changed(vote(VoteKind::Poll, "p", VoteState::Over, [4, 1])));
    assert!(!there(&mut app, "poll-0"));

    // Points are only paid out after a second click.
    app.event(changed(vote(VoteKind::Prediction, "q", VoteState::Open, [500, 20])));
    click(&mut app, "prediction-1");
    assert!(!there(&mut app, "pay-out"), "still open");
    click(&mut app, "lock");
    app.event(changed(vote(VoteKind::Prediction, "q", VoteState::Locked, [500, 20])));
    assert!(!there(&mut app, "pay-out") && !there(&mut app, "lock"));
    click(&mut app, "prediction-1");
    let end = |how| ShowAction::EndVote { id: "q".into(), how };
    assert_eq!(shown(&app), [end(Ending::Lock)]);
    click(&mut app, "pay-out");
    click(&mut app, "cancel-vote");
    assert_eq!(shown(&app), [end(Ending::Won("b".into())), end(Ending::Cancel)]);
    // Seen by asking, in case the news of it got lost.
    let over = vote(VoteKind::Prediction, "q", VoteState::Canceled, [500, 20]);
    app.event(stream(Some(vec![over])));
    assert!(!there(&mut app, "cancel-vote") && there(&mut app, "new-prediction"));
}

#[gpui::test]
fn updates_wait_for_a_click(cx: &mut TestAppContext) {
    use chat_core::update::Release;
    let mut app = start("updates", &[&["ann"]], cx);
    let there = |app: &mut App, what: &'static str| {
        app.draw();
        app.cx.debug_bounds(what).is_some()
    };
    let click = |app: &mut App, what: &'static str| {
        app.draw();
        let at = app.cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}")).center();
        app.cx.simulate_click(at, Modifiers::default());
    };
    let sent = |app: &App, wanted: fn(&Command) -> bool| {
        let mut sent = app.sent.borrow_mut();
        let count = sent.iter().filter(|c| wanted(c)).count();
        sent.clear();
        count
    };
    let checks = |app: &App| sent(app, |c| matches!(c, Command::CheckForUpdate));
    let downloads = |app: &App| sent(app, |c| matches!(c, Command::DownloadUpdate(_)));
    let release = |installer: Option<(String, String)>| {
        let (version, page) = ("9.0.0".into(), "https://example.com/9".into());
        let notes = "[**What** is new](https://example.com/new)".into();
        Event::UpdateChecked(Ok(Some(Release { version, notes, page, installer })))
    };

    app.hub.update(app.cx, |h, cx| h.check_for_update(false, cx));
    assert_eq!(checks(&app), 1);
    app.event(Event::UpdateChecked(Err(anyhow::anyhow!("offline"))));
    assert!(!there(&mut app, "update"));
    app.hub.read_with(app.cx, |h, _| assert_eq!(h.updates.step, Step::Idle, "nobody asked"));

    app.event(release(Some(("exe".into(), "sig".into()))));
    assert_eq!(downloads(&app), 0);
    click(&mut app, "update");
    app.draw();
    let notes = app.at("update-notes").unwrap();
    app.cx.simulate_click(notes.bottom_left() + point(px(6.), px(-8.)), Modifiers::default());
    assert_eq!(app.cx.opened_url().as_deref(), Some("https://example.com/new"), "a real link");
    // Not put here by the installer: only the page opens.
    click(&mut app, "update-now");
    assert_eq!(downloads(&app), 0);
    assert_eq!(app.cx.opened_url().as_deref(), Some("https://example.com/9"));

    app.hub.update(app.cx, |h, _| h.can_install = true);
    app.cx.run_until_parked();
    click(&mut app, "update-now");
    assert_eq!(downloads(&app), 1);
    app.event(Event::UpdateProgress(40));
    assert!(!there(&mut app, "update-now") && !there(&mut app, "check-updates"), "only once");
    app.event(Event::UpdateDownloaded(Err(anyhow::anyhow!("it isn't signed"))));
    app.hub.read_with(app.cx, |h, _| {
        assert_eq!(h.updates.step, Step::Failed("it isn't signed".into()));
    });
    assert!(there(&mut app, "update-now"), "it can be tried again");

    app.hub.update(app.cx, |h, cx| h.change(cx, |s| s.check_for_updates = false));
    app.sent.borrow_mut().clear();
    app.hub.update(app.cx, |h, cx| h.check_for_update(false, cx));
    assert_eq!(checks(&app), 0);
    click(&mut app, "check-updates");
    assert_eq!(checks(&app), 1);
    app.event(Event::UpdateChecked(Ok(None)));
    assert!(!there(&mut app, "update"));
}

#[gpui::test]
fn emotes_can_be_picked(cx: &mut TestAppContext) {
    use chat_core::{Emote, EmoteIndex, Provider};
    let mut app = start("picker", &[&["ann"]], cx);
    app.sign_in();
    let mut index = EmoteIndex::default();
    for name in ["Clap", "catJAM", "KEKW"] {
        index.insert(Emote::new(Provider::Bttv, name, name, name, name));
    }
    app.event(Event::Emotes { channel: "ann".into(), index: std::sync::Arc::new(index) });
    let there = |app: &mut App, what: &'static str| {
        app.draw();
        app.cx.debug_bounds(what).is_some()
    };
    let click = |app: &mut App, what: &'static str| {
        app.draw();
        let at = app.cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}")).center();
        app.cx.simulate_click(at, Modifiers::default());
    };
    let written = |app: &mut App| {
        let pane = app.pane();
        pane.read_with(app.cx, |pane, cx| pane.input.read(cx).value().to_string())
    };

    // Found by name, from the keyboard only.
    app.cx.simulate_input("hi");
    app.cx.simulate_keystrokes(&format!("{MAIN}-e"));
    assert!(there(&mut app, "emote-8"));
    app.cx.simulate_input("kek");
    app.cx.simulate_keystrokes("enter");
    assert_eq!(written(&mut app), "hi KEKW ");
    assert!(!there(&mut app, "emote-8"));

    // Several with the mouse. The first line is what was used recently.
    click(&mut app, "emotes");
    click(&mut app, "emote-8");
    click(&mut app, "emote-24");
    assert_eq!(written(&mut app), "hi KEKW KEKW catJAM ");
    app.hub.read_with(app.cx, |h, _| assert_eq!(h.settings.recent_emotes, ["catJAM", "KEKW"]));
    app.cx.simulate_keystrokes("escape");
    assert!(!there(&mut app, "emote-8"));
    assert_eq!(written(&mut app), "hi KEKW KEKW catJAM ", "only the picker closes");

    app.cx.simulate_keystrokes(&format!("{MAIN}-e"));
    app.cx.simulate_keystrokes("escape");
    app.cx.simulate_input("!");
    assert_eq!(written(&mut app), "hi KEKW KEKW catJAM !", "back to writing");
    click(&mut app, "emotes");
    click(&mut app, "emote-8");
    app.cx.simulate_keystrokes("enter");
    let sent = app.sent.borrow_mut().drain(..).find_map(|c| match c {
        Command::Send { text, .. } => Some(text),
        _ => None,
    });
    assert_eq!(sent.as_deref(), Some("hi KEKW KEKW catJAM ! catJAM"));
    assert!(!there(&mut app, "emote-8"), "sending closes it");

    // One tab for each source there is.
    let kappa = std::sync::Arc::new(Emote::twitch("25", "Kappa"));
    let set = chat_core::EmoteSet { emotes: vec![kappa], ..Default::default() };
    app.event(Event::UserEmotes(vec![set]));
    click(&mut app, "emotes");
    assert!(there(&mut app, "emote-tab-2") && !there(&mut app, "emote-tab-3"));
    click(&mut app, "emote-tab-1");
    assert!(!there(&mut app, "emote-24"), "only Twitch");
    app.cx.simulate_keystrokes("enter");
    assert_eq!(written(&mut app), "Kappa ");
}

#[gpui::test]
fn feedback_opens_a_page(cx: &mut TestAppContext) {
    let mut app = start("feedback", &[&["ann"]], cx);
    app.cx.simulate_keystrokes(&format!("{MAIN}-,"));
    app.draw();
    let at = app.cx.debug_bounds("feedback").expect("always there").center();
    app.cx.simulate_click(at, Modifiers::default());
    let url = app.cx.opened_url().expect("a page");
    assert!(url.starts_with("https://github.com/Sebbev/hubbub/issues/new?body="));
}

#[gpui::test]
fn a_user_card_keeps_up_and_helps_to_write(cx: &mut TestAppContext) {
    use chat_core::helix::Person;
    let mut app = start("card", &[&["ann"]], cx);
    app.sign_in();
    app.say("ann", "1", "bob", "hello");
    let there = |app: &mut App, what: &'static str| {
        app.draw();
        app.cx.debug_bounds(what).is_some()
    };
    let click = |app: &mut App, what: &'static str| {
        app.draw();
        let at = app.cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}")).center();
        app.cx.simulate_click(at, Modifiers::default());
    };
    let open = |app: &mut App, login: &str| {
        app.sent.borrow_mut().clear();
        let id = format!("id-{login}");
        let user = User { id, login: login.into(), name: login.into() };
        let pane = app.pane();
        pane.update(app.cx, |pane, cx| pane.open_card(user, cx));
        app.cx.run_until_parked();
        app.pane().read_with(app.cx, |pane, _| pane.user_card().expect("open").clone())
    };

    let card = open(&mut app, "bob");
    let asked = app.sent.borrow().iter().any(
        |c| matches!(c, Command::LoadPerson { login, channel, .. } if login == "bob" && channel == "ann"),
    );
    assert!(asked, "asks Twitch who it is");
    app.say("ann", "2", "eve", "not this one");
    app.say("ann", "3", "bob", "and more");
    let texts = card.read_with(app.cx, |card, _| card.texts());
    assert_eq!(texts, ["and more", "hello"], "without opening it again");

    let person =
        |name: &str| Person { created_ms: Some(1), name: name.into(), ..Default::default() };
    for (login, channel) in [("eve", "ann"), ("bob", "zed"), ("bob", "ann")] {
        let known = card.read_with(app.cx, |card, _| card.knows_age());
        assert!(!known, "that was about someone or somewhere else");
        let (login, channel) = (login.to_owned(), channel.to_owned());
        app.event(Event::Person { person: person(&login), login, channel, picture: None });
    }
    assert!(card.read_with(app.cx, |card, _| card.knows_age()));

    assert!(there(&mut app, "card-mod"));
    app.cx.simulate_input("hey");
    click(&mut app, "card-mention");
    assert_eq!(app.typed(), "hey @bob ");
    click(&mut app, "card-whisper");
    assert_eq!(app.typed(), "/w bob hey @bob ");

    // A note is saved by Enter and by closing, and not by Escape.
    let saved = |app: &mut App| {
        app.cx.run_until_parked();
        let text = fs::read_to_string(Paths::under(&app.home).notes).unwrap_or_default();
        text.lines().find_map(|l| l.strip_prefix("text = ")).unwrap_or_default().to_owned()
    };
    click(&mut app, "card-note");
    app.cx.simulate_input("plays bass");
    app.keys("enter");
    assert_eq!(saved(&mut app), "\"plays bass\"");
    app.cx.simulate_input("x");
    assert_eq!(app.typed(), "/w bob hey @bob x", "back to the chat");
    click(&mut app, "card-note");
    app.cx.simulate_input(" badly");
    app.keys("escape");
    assert!(there(&mut app, "card-note"), "the popup stays");
    assert_eq!(saved(&mut app), "\"plays bass\"");
    click(&mut app, "card-note");
    app.keys("end");
    app.cx.simulate_input(" well");
    drop(card);
    open(&mut app, "eve");
    app.draw();
    assert_eq!(saved(&mut app), "\"plays bass well\"");
    app.hub.update(app.cx, |hub, cx| hub.change(cx, |s| s.streamer_mode = StreamerMode::On));
    assert!(!there(&mut app, "card-note"), "viewers would see it");
    app.hub.update(app.cx, |hub, cx| hub.change(cx, |s| s.streamer_mode = StreamerMode::Off));

    open(&mut app, "ann");
    assert!(there(&mut app, "card-mention"));
    assert!(!there(&mut app, "card-mod"), "nobody can ban the streamer");
    open(&mut app, "me");
    assert!(!there(&mut app, "card-mention") && !there(&mut app, "card-mod"));
}

#[gpui::test]
fn a_user_card_moves_and_gets_its_own_window(cx: &mut TestAppContext) {
    let mut app = start("move-card", &[&["ann", "cid"], &["bob"]], cx);
    app.sign_in();
    app.resize(1200., 800.);
    app.say("ann", "1", "eve", "hello");
    let user =
        |login: &str| User { id: format!("id-{login}"), login: login.into(), name: login.into() };
    let ann = app.pane();
    assert_eq!(ann.read_with(app.cx, |p, _| p.login.clone()), "ann");
    let open = |app: &mut App, login: &str| {
        ann.update(app.cx, |pane, cx| pane.open_card(user(login), cx));
        app.at("card-grip").expect("open")
    };

    // Over the chat next to it, and the next one opens there too.
    let grip = open(&mut app, "eve");
    let by = point(px(400.), px(100.));
    app.drag(grip.center(), grip.center() + by);
    let moved = app.at("card-grip").unwrap();
    assert!((moved.left() - grip.left() - by.x).abs() < px(3.), "{grip:?} {moved:?}");
    assert!((moved.top() - grip.top() - by.y).abs() < px(3.), "{grip:?} {moved:?}");
    let mention = app.at("card-mention").unwrap().center();
    app.cx.simulate_click(mention, Modifiers::default());
    assert_eq!(app.typed(), "@eve ", "it still works there");
    assert_eq!(open(&mut app, "zed"), moved);
    // It never ends up where it can't be reached.
    app.resize(700., 500.);
    let grip = app.at("card-grip").unwrap();
    assert!(grip.right() < px(700.) && grip.bottom() < px(500.), "{grip:?}");
    app.resize(1200., 800.);

    // A dialog is above it.
    app.keys("main-t");
    assert!(app.at("dialog").is_some());
    let over = app.at("card-grip").unwrap().center();
    app.cx.simulate_click(over, Modifiers::default());
    assert!(app.at("dialog").is_none(), "a click beside the dialog closes that");

    // Outside the window it is one at once, and back in again a popup.
    let cards = |app: &App| app.hub.read_with(app.cx, |hub, _| hub.cards.clone());
    let grip = open(&mut app, "eve");
    let (left, none) = (MouseButton::Left, Modifiers::default());
    app.cx.simulate_mouse_down(grip.center(), left, none);
    app.cx.simulate_mouse_move(grip.center() + point(px(20.), px(0.)), left, none);
    for _ in 0..2 {
        app.cx.simulate_mouse_move(point(px(1300.), px(300.)), left, none);
        app.cx.run_until_parked();
        assert_eq!(cards(&app).len(), 1);
        assert!(app.at("card-grip").is_none());
        app.cx.simulate_mouse_move(grip.center(), left, none);
        app.cx.run_until_parked();
        assert_eq!(cards(&app).len(), 0);
        let back = app.at("card-grip").unwrap();
        assert!((back.left() - grip.left()).abs() < px(3.), "{grip:?} {back:?}");
    }
    // It is still held.
    app.cx.simulate_mouse_move(grip.center() + point(px(-50.), px(0.)), left, none);
    app.cx.simulate_mouse_up(grip.center() + point(px(-50.), px(0.)), left, none);
    app.cx.run_until_parked();
    let back = app.at("card-grip").unwrap();
    assert!((grip.left() - back.left() - px(50.)).abs() < px(3.), "{grip:?} {back:?}");
    // Let go out there. The mouse only has to leave, not the popup.
    let grip = back;
    app.drag(grip.center(), point(px(1300.), px(300.)));
    assert!(ann.read_with(app.cx, |pane, _| pane.user_card().is_none()));
    assert_eq!(cards(&app).len(), 1);
    let (card, window) = cards(&app)[0].clone();
    let card = card.upgrade().unwrap();
    app.say("ann", "2", "eve", "still here");
    assert_eq!(card.read_with(app.cx, |card, _| card.texts()), ["still here", "hello"]);

    // It writes in its chat, and brings that to the front.
    app.keys("main-2");
    assert_eq!(app.pane().read_with(app.cx, |p, _| p.login.clone()), "bob");
    let mut own = gpui::VisualTestContext::from_window(window, app.cx);
    own.run_until_parked();
    assert!(own.debug_bounds("card-window").is_none(), "it already has one");
    let mention = own.debug_bounds("card-mention").unwrap().center();
    own.simulate_click(mention, Modifiers::default());
    own.run_until_parked();
    assert_eq!(app.pane().read_with(app.cx, |p, _| p.login.clone()), "ann");
    assert_eq!(app.typed(), "@eve @eve ");

    // Several people at once, but nobody twice. The button does the same.
    for login in ["eve", "zed"] {
        open(&mut app, login);
        let button = app.at("card-window").unwrap().center();
        app.cx.simulate_click(button, Modifiers::default());
        app.cx.run_until_parked();
    }
    assert_eq!(cards(&app).len(), 2);

    // They go when their chat does.
    ann.update(app.cx, |_, cx| cx.emit(crate::pane::PaneEvent::Close));
    app.cx.run_until_parked();
    assert_eq!(cards(&app).len(), 0);
}

#[gpui::test]
fn text_in_the_chat_can_be_selected(cx: &mut TestAppContext) {
    let mut app = start("select", &[&["ann"]], cx);
    app.sign_in();
    for (id, login, text) in [("1", "bob", "hello there"), ("2", "eve", "hi"), ("3", "zed", "last")]
    {
        app.say("ann", id, login, text);
    }
    let (left, none) = (MouseButton::Left, Modifiers::default());
    let at = |app: &mut App, number: u64, x: f32| {
        app.draw();
        let row = app.pane().read_with(app.cx, |pane, _| pane.drawn(number));
        gpui::point((row.left() + px(x)).min(row.right() - px(1.)), row.center().y)
    };
    let drag = |app: &mut App, from: (u64, f32), to: (u64, f32)| {
        let (from, to) = (at(app, from.0, from.1), at(app, to.0, to.1));
        app.cx.simulate_mouse_down(from, left, none);
        app.cx.simulate_mouse_move(from + (to - from) / 2., left, none);
        app.cx.simulate_mouse_move(to, left, none);
        app.cx.simulate_mouse_up(to, left, none);
        app.draw();
    };
    let copied = |app: &mut App| {
        app.cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
        app.keys("main-c");
        app.cx.read_from_clipboard().and_then(|item| item.text()).unwrap()
    };
    let still = |app: &mut App| app.pane().read_with(app.cx, |pane, _| pane.stands_still());
    const END: f32 = 5000.;

    app.write("draft");
    app.keys("main-a");
    drag(&mut app, (0, 1.), (2, END));
    assert_eq!(copied(&mut app), "bob: hello there\neve: hi\nzed: last");
    assert!(still(&mut app));
    app.say("ann", "4", "eve", "more");
    drag(&mut app, (1, END), (1, 1.));
    assert_eq!(copied(&mut app), "eve: hi", "backwards, and only this one");
    assert!(app.pane().read_with(app.cx, |pane, _| pane.user_card().is_none()));
    app.write("!");
    assert_eq!(app.typed(), "draft!", "goes on writing, and nothing was replaced");

    app.keys("escape");
    assert!(!still(&mut app));
    assert_eq!(copied(&mut app), "before", "nothing is selected any more");
    app.keys("main-a");
    assert_eq!(copied(&mut app), "draft!", "the text field still copies");

    // Two clicks take a word, three the message, and one more lets go.
    let click = |app: &mut App, place: (u64, f32), click_count: usize| {
        let position = at(app, place.0, place.1);
        let down = gpui::MouseDownEvent {
            button: left,
            position,
            modifiers: none,
            click_count,
            first_mouse: false,
        };
        app.cx.simulate_event(down);
        app.cx.simulate_mouse_up(position, left, none);
        app.draw();
    };
    click(&mut app, (0, END), 1);
    click(&mut app, (0, END), 2);
    assert_eq!(copied(&mut app), "there");
    click(&mut app, (0, END), 3);
    assert_eq!(copied(&mut app), "bob: hello there");
    app.keys("main-j");
    app.keys("escape");
    click(&mut app, (0, END), 1);
    assert_eq!(copied(&mut app), "before");

    app.keys("escape");

    // With more messages than fit, the ones that come don't move the text.
    for n in 5..100 {
        app.say("ann", &n.to_string(), "bob", &format!("number {n}"));
    }
    let newest = 98;
    let place = at(&mut app, newest, 0.).y;
    drag(&mut app, (newest, 1.), (newest - 1, 1.));
    app.draw();
    app.say("ann", "100", "eve", "one more");
    app.say("ann", "101", "eve", "and more");
    assert_eq!(at(&mut app, newest, 0.).y, place);
    assert_eq!(copied(&mut app), "bob: number 98");
    app.keys("escape");
    assert!(at(&mut app, newest, 0.).y < place, "follows the chat again");

    // The same goes for a message that is picked.
    app.keys("main-j");
    let place = at(&mut app, newest + 2, 0.).y;
    app.say("ann", "102", "eve", "even more");
    assert_eq!(at(&mut app, newest + 2, 0.).y, place);

    // Holding the mouse above the chat scrolls to older messages.
    app.keys("escape");
    let from = at(&mut app, newest, 1.);
    app.cx.simulate_mouse_down(from, left, none);
    app.cx.simulate_mouse_move(gpui::point(from.x, px(-60.)), left, none);
    for _ in 0..200 {
        app.cx.executor().advance_clock(std::time::Duration::from_millis(30));
        app.draw();
    }
    app.cx.simulate_mouse_up(gpui::point(from.x, px(-60.)), left, none);
    let text = copied(&mut app);
    assert!(text.starts_with("bob: hello there\neve: hi\n"), "{text}");
    assert_eq!(text.lines().count(), newest as usize);
}

#[gpui::test]
fn chats_dragged_out_get_their_own_windows(cx: &mut TestAppContext) {
    let mut app = start("drag-out", &[&["ann", "bob"], &["cid", "dee"], &["eve"]], cx);
    app.resize(1200., 800.);
    let main = app.cx.update(|window, _| window.window_handle());
    app.hub.update(app.cx, |hub, cx| {
        hub.main_window = Some(main);
        cx.notify();
    });
    app.cx.run_until_parked();
    let joined = app.joined().last().cloned().unwrap();
    let out = |app: &App| -> BTreeSet<String> {
        app.hub.read_with(app.cx, |hub, _| hub.popouts.keys().cloned().collect())
    };
    let (left, none) = (MouseButton::Left, Modifiers::default());

    // Outside it is a window at once, and back in again a split.
    let name = app.at("grab-bob").unwrap().center();
    app.cx.simulate_mouse_down(name, left, none);
    app.cx.simulate_mouse_move(point(px(700.), px(400.)), left, none);
    app.cx.simulate_mouse_move(point(px(1300.), px(400.)), left, none);
    app.cx.run_until_parked();
    let back = |app: &App| {
        app.hub.read_with(app.cx, |hub, _| hub.carried.as_ref().map(|carried| carried.back))
    };
    assert_eq!((out(&app), back(&app)), (set(&["bob"]), Some(false)));
    assert_eq!(app.tabs()[0], [["ann"]]);
    assert!(app.at("landing").is_none());
    let side = point(px(1150.), px(400.));
    app.cx.simulate_mouse_move(side, left, none);
    assert!(app.at("landing").is_some_and(|half| half.left() > px(500.)));
    assert_eq!(back(&app), Some(true));
    app.cx.simulate_mouse_up(side, left, none);
    app.cx.run_until_parked();
    assert_eq!((out(&app), back(&app)), (set(&[]), None));
    assert_eq!(app.tabs()[0], [["ann"], ["bob"]]);
    assert!(app.at("landing").is_none());

    // Or a tab, in one go.
    let name = app.at("grab-bob").unwrap().center();
    let bar = app.at("tab-1").unwrap();
    app.cx.simulate_mouse_down(name, left, none);
    app.cx.simulate_mouse_move(point(px(700.), px(400.)), left, none);
    app.cx.simulate_mouse_move(point(px(1300.), px(400.)), left, none);
    app.cx.run_until_parked();
    app.cx.simulate_mouse_move(point(px(2.), bar.center().y), left, none);
    assert!(app.at("spot").is_some());
    app.cx.simulate_mouse_up(point(px(2.), bar.center().y), left, none);
    app.cx.run_until_parked();
    assert_eq!(app.tabs()[..2], [vec![vec!["bob"]], vec![vec!["ann"]]]);
    assert!(app.at("spot").is_none() && out(&app).is_empty());
    let name = app.at("grab-bob").unwrap().center();

    // Let go out there.
    app.drag(name, point(px(1300.), px(400.)));
    assert_eq!(out(&app), set(&["bob"]));
    assert_eq!(app.tabs()[0], [["ann"]]);
    assert_eq!(back(&app), None);
    app.keys("main-1");

    // A tab takes all its chats along.
    let before = app.tabs();
    let tab = app.at("tab-1").unwrap().center();
    app.cx.simulate_mouse_down(tab, left, none);
    app.cx.simulate_mouse_move(point(px(700.), px(400.)), left, none);
    app.cx.simulate_mouse_move(point(px(300.), px(-80.)), left, none);
    app.cx.run_until_parked();
    assert_eq!(out(&app), set(&["bob", "cid", "dee"]));
    // Back in again they are beside each other, as they were.
    let between = point(app.at("tab-1").unwrap().left() + px(3.), tab.y);
    app.cx.simulate_mouse_move(between, left, none);
    assert!(app.at("spot").is_some());
    app.cx.simulate_mouse_up(between, left, none);
    app.cx.run_until_parked();
    assert_eq!(out(&app), set(&["bob"]));
    assert_eq!(app.tabs(), before);
    let tab = app.at("tab-1").unwrap().center();
    app.drag(tab, point(px(300.), px(-80.)));
    assert_eq!(out(&app), set(&["bob", "cid", "dee"]));
    assert_eq!(app.tabs(), [[["ann"]], [["eve"]]]);

    // Back again with the button, into a tab.
    let window = |app: &App, login: &str| app.hub.read_with(app.cx, |hub, _| hub.popouts[login]);
    let bob = window(&app, "bob");
    let mut own = gpui::VisualTestContext::from_window(bob, app.cx);
    own.run_until_parked();
    let button = own.debug_bounds("dock").unwrap().center();
    own.simulate_click(button, none);
    own.run_until_parked();
    assert_eq!(out(&app), set(&["cid", "dee"]));
    assert_eq!(app.tabs(), [[["ann"]], [["eve"]], [["bob"]]]);
    assert!(bob.update(app.cx, |_, _, _| ()).is_err(), "its window is gone");

    // Or by dragging it there, below the chat it is dropped on.
    let origin = |cx: &mut gpui::VisualTestContext| cx.update(|window, _| window.bounds().origin);
    let main_at = origin(app.cx);
    let mut own = gpui::VisualTestContext::from_window(window(&app, "cid"), app.cx);
    own.run_until_parked();
    let name = own.debug_bounds("grab-cid").unwrap().center();
    // Far enough down in the main window to be below the smaller one.
    let to = main_at + point(px(1100.), px(740.)) - origin(&mut own);
    own.simulate_mouse_down(name, left, none);
    own.simulate_mouse_move(name + point(px(20.), px(0.)), left, none);
    own.simulate_mouse_move(to, left, none);
    own.run_until_parked();
    assert!(app.at("landing").is_some(), "{main_at:?} {to:?}");
    own.simulate_mouse_up(to, left, none);
    own.run_until_parked();
    assert_eq!(out(&app), set(&["dee"]));
    assert_eq!(app.tabs(), [vec![vec!["ann"]], vec![vec!["eve"]], vec![vec!["bob", "cid"]]]);
    assert!(app.at("landing").is_none());
    assert!(app.joined().iter().all(|j| *j == joined), "never disconnects");

    // Over the tabs it goes in between those.
    app.keys("main-1");
    let button = app.at("grab-ann").unwrap().center();
    app.drag(button, point(px(1300.), px(400.)));
    assert_eq!(out(&app), set(&["ann", "dee"]));
    assert_eq!(app.tabs(), [vec![vec!["eve"]], vec![vec!["bob", "cid"]]]);
    let second = app.at("tab-1").unwrap();
    let mut own = gpui::VisualTestContext::from_window(window(&app, "ann"), app.cx);
    own.run_until_parked();
    let name = own.debug_bounds("grab-ann").unwrap().center();
    let to = main_at + point(second.left() + px(3.), px(20.)) - origin(&mut own);
    own.simulate_mouse_down(name, left, none);
    own.simulate_mouse_move(name + point(px(20.), px(0.)), left, none);
    own.simulate_mouse_move(to, left, none);
    own.run_until_parked();
    assert!(app.at("spot").is_some_and(|spot| spot.right() < app.at("tab-1").unwrap().left()));
    own.simulate_mouse_up(to, left, none);
    own.run_until_parked();
    assert_eq!(app.tabs(), [vec![vec!["eve"]], vec![vec!["ann"]], vec![vec!["bob", "cid"]]]);
    assert!(app.at("spot").is_none());

    // With the main window closed, it opens again with the chat in it.
    app.hub.update(app.cx, |hub, _| hub.main_window = None);
    let mut own = gpui::VisualTestContext::from_window(window(&app, "dee"), app.cx);
    own.run_until_parked();
    let button = own.debug_bounds("dock").unwrap().center();
    own.simulate_click(button, none);
    own.run_until_parked();
    assert!(app.hub.read_with(app.cx, |hub, _| hub.main_window.is_some()));
    assert!(out(&app).is_empty());
    assert_eq!(app.tabs().last(), Some(&vec![vec!["dee".to_owned()]]));
}

#[gpui::test]
fn the_middle_button_scrolls(cx: &mut TestAppContext) {
    let mut app = start("glide", &[&["ann"]], cx);
    app.sign_in();
    for n in 0..150 {
        app.say("ann", &n.to_string(), "bob", &format!("number {n}"));
    }
    app.draw();
    let (middle, none) = (MouseButton::Middle, Modifiers::default());
    let pane = app.pane();
    let first = |app: &mut App| {
        app.draw();
        pane.read_with(app.cx, |pane, _| pane.first_drawn())
    };
    let wait = |app: &mut App| {
        for _ in 0..30 {
            app.cx.executor().advance_clock(std::time::Duration::from_millis(16));
            app.draw();
        }
    };
    let row = pane.read_with(app.cx, |pane, _| pane.drawn(140));
    let from = row.center();
    let (up, down) = (from - point(px(0.), px(100.)), from + point(px(0.), px(300.)));
    let end = first(&mut app);

    // A click, and it goes on until the next one.
    app.cx.simulate_mouse_down(from, middle, none);
    app.cx.simulate_mouse_up(from, middle, none);
    assert!(app.at("glide").is_some());
    wait(&mut app);
    assert_eq!(first(&mut app), end, "nothing moves before the mouse does");
    app.cx.simulate_mouse_move(up, None, none);
    wait(&mut app);
    let higher = first(&mut app);
    assert!(higher < end, "{higher} {end}");
    app.cx.simulate_click(up, none);
    assert!(app.at("glide").is_none());
    wait(&mut app);
    let still = first(&mut app);
    app.say("ann", "150", "bob", "one more");
    wait(&mut app);
    assert_eq!(first(&mut app), still, "stays while reading");

    // Held down it ends with the button, and at the bottom the chat goes on.
    app.cx.simulate_mouse_down(from, middle, none);
    app.cx.simulate_mouse_move(down, middle, none);
    for _ in 0..5 {
        wait(&mut app);
    }
    app.cx.simulate_mouse_up(down, middle, none);
    assert!(app.at("glide").is_none());
    assert!(!pane.read_with(app.cx, |pane, _| pane.stands_still()), "follows again");

    // Escape ends it too.
    app.cx.simulate_mouse_down(from, middle, none);
    app.cx.simulate_mouse_up(from, middle, none);
    app.keys("escape");
    assert!(app.at("glide").is_none());
}

#[gpui::test]
fn buttons_in_the_title_bar_can_be_hidden(cx: &mut TestAppContext) {
    let mut app = start("buttons", &[&["ann"]], cx);
    app.sign_in();
    app.draw();
    assert!(app.at("live").is_some() && app.at("queue").is_some());
    app.hub.update(app.cx, |hub, cx| {
        hub.change(cx, |s| s.appearance.hidden_buttons = set(&["live", "mod_queue"]));
    });
    assert!(app.at("live").is_none() && app.at("queue").is_none());
    let saved = fs::read_to_string(Paths::under(&app.home).settings).unwrap();
    assert!(saved.contains("mod_queue"), "{saved}");
    // The shortcut still works.
    let wide = app.at("grab-ann").unwrap().size.width;
    app.keys("main-shift-u");
    assert!(app.at("grab-ann").unwrap().size.width < wide, "the queue is beside them");
    app.hub.update(app.cx, |hub, cx| hub.change(cx, |s| s.appearance.hidden_buttons = set(&[])));
    assert!(app.at("live").is_some() && app.at("queue").is_some());
}

#[gpui::test]
fn people_with_a_note_are_marked(cx: &mut TestAppContext) {
    let mut app = start("noted", &[&["ann"]], cx);
    app.sign_in();
    app.say("ann", "1", "bob", "hello");
    app.say("ann", "2", "eve", "hi");
    app.hub.update(app.cx, |hub, cx| hub.change(cx, |s| s.appearance.timestamps = false));
    // The mark is the first thing in the row then, where the name is otherwise.
    let hover = |app: &mut App, number: u64| {
        app.draw();
        let row = app.pane().read_with(app.cx, |pane, _| pane.drawn(number));
        let at = gpui::point(row.left() + px(18.), row.center().y);
        app.cx.simulate_mouse_move(at + gpui::point(px(300.), px(0.)), None, Modifiers::default());
        app.cx.simulate_mouse_move(at, None, Modifiers::default());
        app.draw();
        (app.pane().read_with(app.cx, |pane, _| pane.hover_text()), at)
    };
    assert_eq!(hover(&mut app, 0).0, None);
    let user = User { id: "id-bob".into(), login: "bob".into(), name: "bob".into() };
    app.hub.update(app.cx, |hub, cx| hub.set_note(&user, "plays bass", cx));
    assert_eq!(hover(&mut app, 1).0, None, "only bob has one");
    let (text, at) = hover(&mut app, 0);
    assert_eq!(text.as_deref(), Some("plays bass"));

    app.hub.update(app.cx, |hub, cx| hub.change(cx, |s| s.streamer_mode = StreamerMode::On));
    app.draw();
    let shown = app.pane().read_with(app.cx, |pane, _| pane.hover_text());
    assert_eq!(shown, None, "goes away without moving the mouse");
    assert_eq!(hover(&mut app, 0).0, None);

    app.hub.update(app.cx, |hub, cx| hub.change(cx, |s| s.streamer_mode = StreamerMode::Off));
    app.draw();
    app.cx.simulate_click(at, Modifiers::default());
    assert!(app.pane().read_with(app.cx, |pane, _| pane.user_card().is_some()));
    app.hub.update(app.cx, |hub, cx| hub.set_note(&user, "", cx));
    assert_eq!(hover(&mut app, 0).0, None);
}

#[gpui::test]
fn notes_are_listed_and_searched(cx: &mut TestAppContext) {
    let mut app = start("notes", &[&["ann"]], cx);
    app.sign_in();
    let there = |app: &mut App, what: &'static str| {
        app.draw();
        app.cx.debug_bounds(what).is_some()
    };
    let click = |app: &mut App, what: &'static str| {
        app.draw();
        let at = app.cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}")).center();
        app.cx.simulate_click(at, Modifiers::default());
        app.draw();
    };
    assert!(!there(&mut app, "notes"), "no button without any");
    for (name, text) in [("Zed", "plays bass"), ("bob", "Bass teacher"), ("Eve", "asks for VIP")] {
        let user = User { id: format!("id-{name}"), login: name.to_lowercase(), name: name.into() };
        app.hub.update(app.cx, |hub, cx| hub.set_note(&user, text, cx));
    }
    click(&mut app, "notes");
    assert!(there(&mut app, "note-2") && !there(&mut app, "note-3"));
    app.write("bass z");
    assert!(there(&mut app, "note-0") && !there(&mut app, "note-1"));
    click(&mut app, "note-0");
    let card = app.pane().read_with(app.cx, |pane, _| pane.user_card().expect("open").clone());
    assert_eq!(card.read_with(app.cx, |card, _| card.user.login.clone()), "zed");

    let noted = |app: &mut App| app.hub.read_with(app.cx, |hub, _| hub.noted().len());
    click(&mut app, "forget-0");
    assert_eq!(noted(&mut app), 3, "asks first");
    click(&mut app, "forget-0");
    assert_eq!(noted(&mut app), 2);
    assert!(!there(&mut app, "note-0"), "still searching");

    app.keys("main-shift-n main-shift-n");
    assert!(there(&mut app, "note-1"));
    app.hub.update(app.cx, |hub, cx| hub.change(cx, |s| s.streamer_mode = StreamerMode::On));
    assert!(!there(&mut app, "note-0") && !there(&mut app, "notes"), "viewers would see them");
}

#[gpui::test]
fn text_in_the_user_card_can_be_selected(cx: &mut TestAppContext) {
    let mut app = start("select-card", &[&["ann"]], cx);
    app.sign_in();
    app.say("ann", "1", "bob", "hello there");
    app.say("ann", "2", "bob", "see https://example.com/x");
    app.say("ann", "3", "eve", "hi");
    let user = User { id: "id-bob".into(), login: "bob".into(), name: "bob".into() };
    app.pane().update(app.cx, |pane, cx| pane.open_card(user, cx));
    app.draw();
    let card = app.pane().read_with(app.cx, |pane, _| pane.user_card().expect("open").clone());
    let (left, none) = (MouseButton::Left, Modifiers::default());
    let drag = |app: &mut App, from: (usize, bool), to: (usize, bool)| {
        app.draw();
        let at = |(ix, end): (usize, bool)| {
            let row = card.read_with(app.cx, |card, _| card.drawn(ix));
            let x = if end { row.right() - px(2.) } else { row.left() + px(2.) };
            gpui::point(x, row.center().y)
        };
        let (from, to) = (at(from), at(to));
        app.cx.simulate_mouse_down(from, left, none);
        app.cx.simulate_mouse_move(to, left, none);
        app.cx.simulate_mouse_up(to, left, none);
        app.draw();
    };
    let copied = |app: &mut App| {
        app.cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
        app.keys("main-c");
        app.cx.read_from_clipboard().and_then(|item| item.text()).unwrap()
    };
    drag(&mut app, (1, false), (1, true));
    assert_eq!(copied(&mut app), "hello there", "without the name, which isn't there");
    drag(&mut app, (0, false), (1, true));
    let both = "bob: see https://example.com/x\nbob: hello there";
    assert_eq!(copied(&mut app), both);
    app.say("ann", "4", "bob", "newer");
    assert_eq!(copied(&mut app), both, "the same ones as before");
    assert!(app.cx.opened_url().is_none(), "that was no click");

    // Only what was selected last is copied.
    let row = app.pane().read_with(app.cx, |pane, _| pane.drawn(2));
    let y = row.center().y;
    app.cx.simulate_mouse_down(gpui::point(row.left() + px(1.), y), left, none);
    app.cx.simulate_mouse_move(gpui::point(row.left() + px(200.), y), left, none);
    app.cx.simulate_mouse_up(gpui::point(row.left() + px(200.), y), left, none);
    assert_eq!(copied(&mut app), "eve: hi");
    drag(&mut app, (2, false), (2, true));
    assert_eq!(copied(&mut app), "hello there");

    app.keys("escape");
    assert_eq!(copied(&mut app), "before");
    let open = |app: &mut App| app.pane().read_with(app.cx, |pane, _| pane.user_card().is_some());
    assert!(open(&mut app), "only lets go of the text");
    drag(&mut app, (2, false), (2, true));
    app.hub.update(app.cx, |hub, cx| hub.change(cx, |s| s.streamer_mode = StreamerMode::On));
    assert_eq!(copied(&mut app), "before", "nothing that isn't shown");
    app.keys("escape escape");
    assert!(!open(&mut app));
}
