//! Keyboard shortcuts, all of which can be changed in the settings.

use chat_core::Settings;
use gpui::{Action, App, KeyBinding, NoAction, actions};
use gpui_component::input::Copy;

actions!(
    chat,
    [
        NewTab,
        SplitRight,
        SplitDown,
        CloseChat,
        NextTab,
        PreviousTab,
        PopOut,
        WatchStream,
        ShowLive,
        ShowStream,
        ShowSearch,
        ShowMentions,
        ShowQueue,
        ShowNotes,
        ShowSettings,
        SelectMessage,
        ShowEmotes,
        UndoModeration,
        Complete,
        Dismiss,
        OpenMain,
        Quit,
    ]
);

/// Zero-based.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = chat, no_json)]
pub struct GoToTab(pub usize);

pub struct Shortcut {
    /// Name used in the settings file.
    pub id: &'static str,
    pub label: &'static str,
    /// `secondary` is Command on macOS and Ctrl elsewhere.
    pub default: &'static str,
    action: fn() -> Box<dyn Action>,
}

macro_rules! shortcuts {
    ($($id:literal, $label:literal, $key:literal, $action:ident;)*) => {
        &[$(Shortcut { id: $id, label: $label, default: $key, action: || Box::new($action) }),*]
    };
}

pub const SHORTCUTS: &[Shortcut] = shortcuts! {
    "new_tab", "New tab", "secondary-t", NewTab;
    "split_right", "Split right", "secondary-d", SplitRight;
    "split_down", "Split down", "secondary-shift-d", SplitDown;
    "close_chat", "Close chat", "secondary-w", CloseChat;
    "next_tab", "Next tab", "ctrl-tab", NextTab;
    "previous_tab", "Previous tab", "ctrl-shift-tab", PreviousTab;
    "pop_out", "Move chat to its own window", "secondary-shift-o", PopOut;
    "watch", "Watch stream", "secondary-shift-p", WatchStream;
    "live", "Live channels", "secondary-shift-l", ShowLive;
    "stream", "Your stream", "secondary-shift-s", ShowStream;
    "search", "Search chat logs", "secondary-f", ShowSearch;
    "mentions", "Mentions", "secondary-shift-m", ShowMentions;
    "mod_queue", "Mod queue", "secondary-shift-u", ShowQueue;
    "notes", "Your notes", "secondary-shift-n", ShowNotes;
    "select_message", "Pick a message with the keyboard", "secondary-j", SelectMessage;
    "emotes", "Pick an emote", "secondary-e", ShowEmotes;
    "undo_moderation", "Undo last timeout or ban", "secondary-alt-z", UndoModeration;
    "settings", "Settings", "secondary-,", ShowSettings;
};

pub fn current<'a>(settings: &'a Settings, shortcut: &'a Shortcut) -> &'a str {
    settings.shortcuts.get(shortcut.id).map_or(shortcut.default, String::as_str)
}

fn bind(keys: &str, action: Box<dyn Action>, cx: &App) -> Option<KeyBinding> {
    let main = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    KeyBinding::load(&keys.replace("secondary", main), action, None, false, None, cx).ok()
}

/// Binds everything, first switching off whatever `before` had bound. Returns
/// the shortcuts whose keys make no sense.
pub fn apply(before: Option<&Settings>, now: &Settings, cx: &mut App) -> Vec<String> {
    let mut bindings = Vec::new();
    for shortcut in before.into_iter().flat_map(|s| SHORTCUTS.iter().map(move |k| current(s, k))) {
        bindings.extend(bind(shortcut, Box::new(NoAction), cx));
    }
    let mut bad = Vec::new();
    for shortcut in SHORTCUTS {
        let keys = current(now, shortcut);
        match bind(keys, (shortcut.action)(), cx) {
            Some(binding) => bindings.push(binding),
            None => bad.push(format!("Shortcut {}: \"{keys}\" is not a key", shortcut.id)),
        }
    }
    cx.bind_keys(bindings);
    if before.is_none() {
        cx.bind_keys([
            KeyBinding::new("tab", Complete, Some("Composer > Input")),
            KeyBinding::new("escape", Dismiss, Some("Dialog")),
            KeyBinding::new("escape", Dismiss, Some("Dialog > Input")),
        ]);
        let main = if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-c" };
        cx.bind_keys([KeyBinding::new(main, Copy, Some("Picking"))]);
        let quit = bind("secondary-q", Box::new(Quit), cx);
        cx.bind_keys(quit);
        for n in 0..9 {
            let keys = format!("secondary-{}", n + 1);
            let binding = bind(&keys, Box::new(GoToTab(n)), cx);
            cx.bind_keys(binding);
        }
    }
    bad
}

/// `secondary-shift-d` the way it is printed on this computer's keyboard.
pub fn pretty(keys: &str) -> String {
    let mac = cfg!(target_os = "macos");
    let (modifiers, key) = match keys.strip_suffix("--") {
        Some(rest) => (rest, "-"),
        None => keys.rsplit_once('-').unwrap_or(("", keys)),
    };
    let mut out = String::new();
    for modifier in modifiers.split('-').filter(|m| !m.is_empty()) {
        out += match (modifier, mac) {
            ("secondary" | "cmd", true) => "⌘",
            ("ctrl", true) => "⌃",
            ("alt", true) => "⌥",
            ("shift", true) => "⇧",
            ("secondary" | "ctrl", false) => "Ctrl+",
            ("alt", false) => "Alt+",
            ("shift", false) => "Shift+",
            (_, _) => "Win+",
        };
    }
    out + &key.to_uppercase()
}
