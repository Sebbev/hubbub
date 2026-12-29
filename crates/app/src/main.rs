#![cfg_attr(windows, windows_subsystem = "windows")]

mod card;
mod commands;
mod complete;
mod effects;
#[cfg(target_os = "linux")]
mod front;
mod hub;
mod images;
#[cfg(windows)]
mod inside;
#[cfg(any(windows, target_os = "linux"))]
#[cfg_attr(target_os = "linux", path = "instance_linux.rs")]
mod instance;
mod keys;
mod live;
mod mentions;
mod mouse;
mod my_stream;
mod pane;
mod panels;
mod picker;
mod player;
mod previews;
mod row;
mod select;
mod settings_view;
mod stage;
mod streaming;
mod system;
#[cfg(test)]
mod tests;
mod theme;
mod tray;
mod ui;
mod updates;
mod votes;
mod windows;
mod workspace;

use chat_core::{
    APP_ID, APP_NAME, Endpoints, Engine, Settings,
    auth::{InMemory, Keychain, TokenStore, Tokens},
    settings::Paths,
};
use gpui::{App, AssetSource, Menu, MenuItem, QuitMode, SharedString};
use hub::Hub;
use std::{
    borrow::Cow,
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime},
};

macro_rules! icons {
    ($($name:literal)*) => {
        &[$((concat!("icons/", $name, ".svg"), include_bytes!(concat!("../assets/icons/", $name, ".svg")))),*]
    };
}

const ICONS: &[(&str, &[u8])] = icons!(
    "clapperboard" "bookmark" "heart" "star" "gift" "gem" "users" "sparkles" "megaphone"
    "plus" "x" "settings" "search" "at-sign" "shield" "columns-2" "external-link" "ellipsis"
    "reply" "check" "copy" "user" "bell-off" "undo-2" "circle-x" "circle-alert" "trash" "tv" "rotate-cw"
    "radio" "bell" "eye-off" "download" "smile" "sticky-note" "move-vertical" "log-in" "arrow-left-right"
    // The title bar asks for these by name, everywhere but on macOS.
    "window-minimize" "window-maximize" "window-restore" "window-close"
);

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS.iter().find(|(name, _)| *name == path).map(|(_, data)| Cow::Borrowed(*data)))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(ICONS.iter().filter(|(n, _)| n.starts_with(path)).map(|(n, _)| (*n).into()).collect())
    }
}

/// `CHAT_HOME` keeps everything in one folder and signs nobody in for good.
/// `CHAT_MOCK` talks to a stand-in for Twitch on this computer.
fn environment() -> (Paths, Endpoints, Arc<dyn TokenStore>) {
    let paths = Paths::from_env();
    if let Some(port) = std::env::var("CHAT_MOCK").ok().and_then(|p| p.parse().ok()) {
        let tokens = Tokens { access: "good".into(), refresh: "once".into() };
        let mut ends = Endpoints::local_mock(port);
        // The stand-in signs its release with a key of its own. Never in a copy
        // that people get.
        if cfg!(debug_assertions) {
            ends.update_key = std::env::var("CHAT_UPDATE_KEY").ok();
        }
        return (paths, ends, Arc::new(InMemory::with(tokens)));
    }
    let store: Arc<dyn TokenStore> = if std::env::var_os("CHAT_HOME").is_some() {
        Arc::new(InMemory::default())
    } else {
        Arc::new(Keychain)
    };
    (paths, Endpoints::default(), store)
}

fn main() {
    let (paths, ends, store) = environment();
    #[cfg(any(windows, target_os = "linux"))]
    let Some(mut opened_again) = instance::only(&paths.settings) else { return };
    let has_key = ends.update_key.is_some();
    let loaded = Settings::load(&paths.settings);
    let settings = loaded.as_ref().ok().cloned().unwrap_or_default();
    let (engine, mut events) =
        Engine::start(paths.clone(), settings, ends, store).expect("the chat engine starts");
    let engine = Rc::new(engine);

    let app = gpui_platform::application().with_assets(Assets).with_quit_mode(QuitMode::Explicit);
    app.on_reopen(windows::open_main);
    app.run(move |cx: &mut App| {
        cx.set_app_identity(APP_ID, APP_NAME);
        gpui_component::init(cx);
        let commands = engine.clone();
        let hub = Hub::install(paths, loaded, Rc::new(move |c| commands.send(c)), cx);
        hub.update(cx, |hub, _| hub.can_install = has_key && updates::installed());

        cx.spawn({
            let hub = hub.clone();
            async move |cx| {
                while let Some(first) = events.recv().await {
                    let mut batch = vec![first];
                    while let Ok(event) = events.try_recv() {
                        batch.push(event);
                    }
                    hub.update(cx, |hub, cx| hub.handle(batch, cx));
                    // However fast chat is, one update per frame is enough.
                    cx.background_executor().timer(Duration::from_millis(16)).await;
                }
            }
        })
        .detach();
        cx.spawn({
            let hub = hub.clone();
            async move |cx| {
                let mut naps = system::Naps::new(SystemTime::now());
                loop {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    if naps.woke(SystemTime::now()) {
                        hub.read_with(cx, |hub, _| hub.check_connection());
                    }
                    hub.update(cx, |hub, cx| hub.reload_if_changed(cx));
                }
            }
        })
        .detach();

        cx.spawn({
            let hub = hub.clone();
            async move |cx| {
                loop {
                    let auto = hub.read_with(cx, |hub, _| {
                        hub.settings.streamer_mode == chat_core::settings::StreamerMode::Auto
                    });
                    if auto {
                        let on =
                            cx.background_executor().spawn(async { streaming::running() }).await;
                        hub.update(cx, |hub, cx| hub.set_broadcasting(on, cx));
                    }
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                }
            }
        })
        .detach();
        cx.spawn({
            let hub = hub.clone();
            async move |cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(60)).await;
                    hub.read_with(cx, |hub, _| hub.check_live());
                }
            }
        })
        .detach();

        cx.spawn({
            let hub = hub.clone();
            async move |cx| {
                loop {
                    hub.update(cx, |hub, cx| hub.check_for_update(false, cx));
                    cx.background_executor().timer(Duration::from_secs(24 * 60 * 60)).await;
                }
            }
        })
        .detach();

        cx.on_system_notification_response(|response, cx| {
            let channel = response.tag.to_string();
            // Whispers belong to no chat.
            if channel.starts_with(hub::WHISPER_TAG) {
                return windows::open_main(cx);
            }
            windows::show_chat(channel, cx);
        });
        cx.on_action(|_: &keys::Quit, cx| cx.quit());
        cx.on_action(|_: &keys::OpenMain, cx| windows::open_main(cx));
        cx.on_action(|_: &keys::ShowSettings, cx| windows::show_settings(cx));
        cx.on_app_quit(move |_| {
            engine.flush_logs();
            async {}
        })
        .detach();
        menus(cx);
        tray::install(cx);
        #[cfg(windows)]
        cx.spawn(async move |cx| {
            while opened_again.recv().await.is_some() {
                cx.update(windows::open_main);
            }
        })
        .detach();
        #[cfg(target_os = "linux")]
        cx.spawn(async move |cx| {
            while let Some(token) = opened_again.recv().await {
                cx.update(|cx| {
                    windows::open_main(cx);
                    let main = Hub::global(cx).read(cx).main_window;
                    if let Some(main) = main.filter(|_| !token.is_empty()) {
                        main.update(cx, |_, window, _| front::bring(window, &token)).ok();
                    }
                });
            }
        })
        .detach();
        windows::open_main(cx);
        windows::sync_popouts(cx);
    });
}

fn menus(cx: &mut App) {
    use gpui_component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
    let edit = [
        MenuItem::os_action("Undo", Undo, gpui::OsAction::Undo),
        MenuItem::os_action("Redo", Redo, gpui::OsAction::Redo),
        MenuItem::separator(),
        MenuItem::os_action("Cut", Cut, gpui::OsAction::Cut),
        MenuItem::os_action("Copy", Copy, gpui::OsAction::Copy),
        MenuItem::os_action("Paste", Paste, gpui::OsAction::Paste),
        MenuItem::os_action("Select All", SelectAll, gpui::OsAction::SelectAll),
    ];
    cx.set_menus([
        Menu::new(APP_NAME).items([
            MenuItem::action("Settings…", keys::ShowSettings),
            MenuItem::separator(),
            MenuItem::action("Quit", keys::Quit),
        ]),
        Menu::new("Chat").items([
            MenuItem::action("New Tab", keys::NewTab),
            MenuItem::action("Split Right", keys::SplitRight),
            MenuItem::action("Split Down", keys::SplitDown),
            MenuItem::action("Move to Its Own Window", keys::PopOut),
            MenuItem::action("Watch Stream", keys::WatchStream),
            MenuItem::action("Pick an Emote", keys::ShowEmotes),
            MenuItem::separator(),
            MenuItem::action("Close Chat", keys::CloseChat),
        ]),
        Menu::new("Edit").items(edit),
        Menu::new("View").items([
            MenuItem::action("Main Window", keys::OpenMain),
            MenuItem::action("Live Channels", keys::ShowLive),
            MenuItem::action("Mentions", keys::ShowMentions),
            MenuItem::action("Chat Logs", keys::ShowSearch),
            MenuItem::action("Mod Queue", keys::ShowQueue),
            MenuItem::action("Your Notes", keys::ShowNotes),
        ]),
        Menu::new("Moderate").items([
            MenuItem::action("Pick a Message", keys::SelectMessage),
            MenuItem::action("Undo Last Timeout or Ban", keys::UndoModeration),
        ]),
    ]);
}
