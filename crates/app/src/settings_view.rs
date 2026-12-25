//! The settings screen. Everything takes effect at once.

use crate::{
    hub::{Hub, SignIn, human, parse_duration},
    keys::{SHORTCUTS, current, pretty},
    ui::{self, Look},
};
use chat_core::{Command, Settings, auth::REDIRECT_PORT, settings::Animation};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, EventEmitter, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Sizable,
    input::{Input, InputEvent, InputState},
    switch::Switch,
};

#[derive(Clone, Copy, PartialEq)]
enum Section {
    Account,
    Appearance,
    Notifications,
    Chats,
    Moderation,
    Shortcuts,
}

const SECTIONS: [(Section, &str); 6] = [
    (Section::Account, "Account"),
    (Section::Appearance, "Appearance"),
    (Section::Notifications, "Mentions"),
    (Section::Chats, "Chats and logs"),
    (Section::Moderation, "Moderation"),
    (Section::Shortcuts, "Shortcuts"),
];

pub enum SettingsEvent {
    Close,
    LoadLayout(String),
}

pub struct SettingsView {
    hub: Entity<Hub>,
    section: Section,
    client_id: Entity<InputState>,
    font: Entity<InputState>,
    keywords: Entity<InputState>,
    quiet_from: Entity<InputState>,
    quiet_to: Entity<InputState>,
    timeouts: Entity<InputState>,
    layout_name: Entity<InputState>,
    /// The shortcut waiting for a key press.
    recording: Option<&'static str>,
    _recorder: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

fn this_computer() -> gpui::OperatingSystem {
    if cfg!(target_os = "macos") {
        gpui::OperatingSystem::Mac
    } else if cfg!(windows) {
        gpui::OperatingSystem::Windows
    } else {
        gpui::OperatingSystem::Linux
    }
}

fn time(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

pub fn parse_time(text: &str) -> Option<u32> {
    let (hours, minutes) = text.trim().split_once([':', '.'])?;
    let (hours, minutes) = (hours.parse::<u32>().ok()?, minutes.parse::<u32>().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

fn list(text: &str) -> impl Iterator<Item = &str> {
    text.split(',').map(str::trim).filter(|w| !w.is_empty())
}

impl SettingsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        let s = hub.read(cx).settings.clone();
        let mut subscriptions = vec![cx.observe(&hub, |_, _, cx| cx.notify())];
        let mut field = |value: String, hint: &'static str, save: fn(&mut Settings, &str)| {
            let input =
                cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(value));
            subscriptions.push(cx.subscribe(&input, move |this: &mut Self, input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = input.read(cx).value();
                    this.hub.update(cx, |hub, cx| hub.change(cx, |s| save(s, &value)));
                }
            }));
            input
        };
        let timeouts: Vec<_> =
            s.moderation.timeouts.iter().map(|t| human(*t).replace(' ', "")).collect();
        let client_id = field(s.client_id, "Paste your client ID", |s, v| {
            s.client_id = v.trim().into();
        });
        let font = field(s.appearance.font, "System font", |s, v| {
            s.appearance.font = v.trim().into();
        });
        let keywords = field(s.notify.keywords.join(", "), "giveaway, my nickname", |s, v| {
            s.notify.keywords = list(v).map(Into::into).collect();
        });
        let quiet_from = field(time(s.notify.quiet_from), "22:00", |s, v| {
            s.notify.quiet_from = parse_time(v).unwrap_or(s.notify.quiet_from);
        });
        let quiet_to = field(time(s.notify.quiet_to), "08:00", |s, v| {
            s.notify.quiet_to = parse_time(v).unwrap_or(s.notify.quiet_to);
        });
        let timeouts = field(timeouts.join(", "), "1s, 1m, 10m, 1h, 1d", |s, v| {
            let parsed: Option<Vec<u32>> = list(v).map(parse_duration).collect();
            // Ignore half-typed lists.
            if let Some(parsed) = parsed.filter(|p| !p.is_empty()) {
                s.moderation.timeouts = parsed;
            }
        });
        let layout_name = cx.new(|cx| InputState::new(window, cx).placeholder("Name this layout"));
        Self {
            hub,
            section: Section::Account,
            client_id,
            font,
            keywords,
            quiet_from,
            quiet_to,
            timeouts,
            layout_name,
            recording: None,
            _recorder: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn demo(&mut self, section: usize) {
        self.section = SECTIONS[section.min(SECTIONS.len() - 1)].0;
    }

    fn record(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.recording = Some(id);
        let this = cx.weak_entity();
        // Sees keys before any shortcut does, so ⌘W can be assigned without closing.
        self._recorder = Some(cx.intercept_keystrokes(move |event, _, cx| {
            let keystroke = event.keystroke.clone();
            if matches!(
                keystroke.key.as_str(),
                "" | "shift" | "control" | "alt" | "platform" | "fn"
            ) {
                return;
            }
            cx.stop_propagation();
            this.update(cx, |this, cx| {
                this.recording = None;
                this._recorder = None;
                if keystroke.key != "escape" {
                    let keys = keystroke.unparse(this_computer());
                    this.hub.update(cx, |hub, cx| {
                        hub.change(cx, |s| drop(s.shortcuts.insert(id.into(), keys)));
                    });
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn toggle(
        &self,
        id: &'static str,
        on: bool,
        set: fn(&mut Settings, bool),
    ) -> impl IntoElement + use<> {
        let hub = self.hub.clone();
        Switch::new(id).small().checked(on).on_click(move |on, _, cx| {
            hub.update(cx, |hub, cx| hub.change(cx, |s| set(s, *on)));
        })
    }

    fn setter<T: 'static>(
        &self,
        set: fn(&mut Settings, T),
    ) -> impl Fn(T, &mut App) + Clone + 'static + use<T> {
        let hub = self.hub.clone();
        move |value, cx| hub.update(cx, |hub, cx| hub.change(cx, |s| set(s, value)))
    }

    fn account(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let hub = self.hub.read(cx);
        let ready = !hub.settings.client_id.is_empty();
        let sign_in = |id: &'static str, label: &'static str, moderator: bool| {
            let hub = self.hub.clone();
            ui::button(id, label, if moderator { Look::Plain } else { Look::Primary }, &p)
                .when(!ready, |b| b.opacity(0.4))
                .on_click(move |_, _, cx| {
                    if ready {
                        hub.update(cx, |hub, cx| hub.start_sign_in(moderator, cx));
                    }
                })
        };
        let state =
            match &hub.sign_in {
                SignIn::In(account) => {
                    let hub = self.hub.clone();
                    let mods = account.can_moderate();
                    div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(format!("Signed in as {}", account.login))
                    .child(div().text_size(px(12.5)).text_color(p.dim).child(if mods {
                        "Mod tools are on."
                    } else {
                        "Mod tools need a few more permissions, so they are asked for separately."
                    }))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .when(!mods, |d| d.child(sign_in("mods", "Turn on mod tools", true)))
                            .child(ui::button("out", "Sign out", Look::Plain, &p).on_click(
                                move |_, _, cx| hub.read(cx).command(Command::SignOut),
                            )),
                    )
                }
                SignIn::Waiting => {
                    let hub = self.hub.clone();
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(if hub.read(cx).is_approving() {
                            "Finish signing in in the player window"
                        } else {
                            "Finish signing in with your browser"
                        })
                        .child(ui::button("cancel", "Cancel", Look::Plain, &p).on_click(
                            move |_, _, cx| {
                                hub.update(cx, |hub, cx| hub.cancel_sign_in(cx));
                            },
                        ))
                }
                other => div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .when_some(
                        match other {
                            SignIn::Failed(why) => Some(why.clone()),
                            _ => None,
                        },
                        |d, why| d.child(div().text_color(p.danger).child(why)),
                    )
                    .child("Reading chats works without signing in. Sign in to write.")
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(sign_in("in", "Sign in with Twitch", false))
                            .child(sign_in("in-mods", "Sign in with mod tools", true)),
                    ),
            };
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(state)
            .child(ui::setting(
                "Twitch client ID",
                format!(
                    "From your app at dev.twitch.tv/console. Client type Public, redirect http://localhost:{REDIRECT_PORT}."
                ),
                Input::new(&self.client_id).small().w(px(290.)),
                &p,
            ))
            .child(self.player(cx))
            .into_any_element()
    }

    fn player(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let hub = self.hub.read(cx);
        let (player, options) = (&hub.player, hub.settings.player.clone());
        let status = match player {
            _ if player.signing_in => "Finish signing in in the player window.",
            _ if player.signed_in => "Signed in to Twitch. Turbo and your subscriptions apply.",
            _ => {
                "Not signed in, so ads play even with Turbo or a subscription. \
                 Use your Twitch username and password; Google often refuses windows like this one."
            }
        };
        let button = if player.signed_in {
            let hub = self.hub.clone();
            ui::button("player-out", "Sign out", Look::Plain, &p)
                .on_click(move |_, _, cx| hub.update(cx, |hub, cx| hub.player_sign_out(cx)))
        } else {
            let hub = self.hub.clone();
            ui::button("player-in", "Sign in", Look::Plain, &p)
                .on_click(move |_, _, cx| hub.update(cx, |hub, cx| hub.player_sign_in(cx)))
        };
        div()
            .child(ui::setting("Player", status, button, &p))
            .children(player.problem.clone().map(|why| div().text_color(p.danger).child(why)))
            .child(ui::setting(
                "Sign in to chat in the player window",
                "One sign-in covers both. Off uses your own browser.",
                self.toggle("approve-here", options.approve_here, |s, on| {
                    s.player.approve_here = on
                }),
                &p,
            ))
            .child(ui::setting(
                "Player follows the chat you're in",
                "Every change of stream can start new ads.",
                self.toggle("follow", options.follow, |s, on| s.player.follow = on),
                &p,
            ))
    }

    fn appearance(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let hub = self.hub.read(cx);
        let a = hub.settings.appearance.clone();
        let themes: Vec<_> = hub
            .themes
            .iter()
            .map(|t| (t.name.clone(), SharedString::from(t.name.clone())))
            .collect();
        let folder = hub.paths.themes.display().to_string();
        let animation = [
            (Animation::Always, "On".into()),
            (Animation::OnHover, "On hover".into()),
            (Animation::Never, "Off".into()),
        ];
        let font_known = a.font.is_empty() || cx.text_system().all_font_names().contains(&a.font);
        let font_hint = if font_known { "" } else { "Not installed, so a similar font is used" };
        div()
            .child(ui::setting(
                "Theme",
                "",
                ui::choices("theme", themes, &a.theme, &p, self.setter(|s, v| s.appearance.theme = v)),
                &p,
            ))
            .child(ui::setting(
                "Font",
                font_hint,
                Input::new(&self.font).small().cleanable(true).w(px(220.)),
                &p,
            ))
            .child(ui::setting(
                "Text size",
                "",
                ui::stepper("text", format!("{}", a.font_size), &p, self.setter(|s, by| s.appearance.font_size += by)),
                &p,
            ))
            .child(ui::setting(
                "Emote size",
                "Compared with the text",
                ui::stepper("emote", format!("{:.0}%", a.emote_scale * 100.), &p, self.setter(|s, by: f32| s.appearance.emote_scale += by * 0.25)),
                &p,
            ))
            .child(ui::setting(
                "Space between messages",
                "",
                ui::stepper("space", format!("{}", a.message_spacing), &p, self.setter(|s, by| s.appearance.message_spacing += by)),
                &p,
            ))
            .child(ui::setting(
                "Moving emotes",
                "",
                ui::choices("moving", animation, &a.animation, &p, self.setter(|s, v| s.appearance.animation = v)),
                &p,
            ))
            .child(ui::setting("Timestamps", "", self.toggle("stamps", a.timestamps, |s, on| s.appearance.timestamps = on), &p))
            .child(ui::setting("Badges", "", self.toggle("badges", a.badges, |s, on| s.appearance.badges = on), &p))
            .child(ui::setting("Striped rows", "", self.toggle("stripes", a.alternate_rows, |s, on| s.appearance.alternate_rows = on), &p))
            .child(div().pt(px(12.)).text_size(px(12.)).text_color(p.dim).child(format!(
                "Make your own theme: put a file such as mine.toml in {folder}. Example: accent = \"#ff8800\""
            )))
            .into_any_element()
    }

    fn notifications(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let n = self.hub.read(cx).settings.notify.clone();
        div()
            .child(ui::setting(
                "Desktop notifications",
                "For mentions in chats you aren't looking at",
                self.toggle("desktop", n.desktop, |s, on| s.notify.desktop = on),
                &p,
            ))
            .child(ui::setting(
                "Keywords",
                "Count as mentions, like your name. Separate with commas.",
                Input::new(&self.keywords).small().w(px(260.)),
                &p,
            ))
            .child(ui::setting(
                "Quiet hours",
                "No notifications during these hours",
                self.toggle("quiet", n.quiet_hours, |s, on| s.notify.quiet_hours = on),
                &p,
            ))
            .when(n.quiet_hours, |d| {
                d.child(ui::setting(
                    "From and to",
                    "",
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(Input::new(&self.quiet_from).small().w(px(76.)))
                        .child(Input::new(&self.quiet_to).small().w(px(76.))),
                    &p,
                ))
            })
            .into_any_element()
    }

    fn chats(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let hub = self.hub.read(cx);
        let s = hub.settings.clone();
        let (used, count) = (hub.images.borrow().megabytes(), hub.images.borrow().count());
        let keep = [30, 90, 365, 0].map(|days| {
            let label = if days == 0 { "Forever".into() } else { format!("{days} days").into() };
            (days, label)
        });
        let layouts =
            s.layouts.keys().enumerate().map(|(ix, name)| {
                let (load, remove, hub) = (name.clone(), name.clone(), self.hub.clone());
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .py(px(4.))
                    .child(div().flex_1().child(name.clone()))
                    .child(ui::button(("load", ix), "Open", Look::Plain, &p).on_click(cx.listener(
                        move |_, _, _, cx| cx.emit(SettingsEvent::LoadLayout(load.clone())),
                    )))
                    .child(ui::icon_button(("forget", ix), "trash", "Remove layout", &p).on_click(
                        move |_, _, cx| {
                            hub.update(cx, |hub, cx| {
                                hub.change(cx, |s| drop(s.layouts.remove(&remove)))
                            });
                        },
                    ))
            });
        let layouts: Vec<_> = layouts.collect();
        let save = cx.listener(|this, _, window, cx| {
            let name = this.layout_name.read(cx).value().trim().to_owned();
            if !name.is_empty() {
                this.hub.update(cx, |hub, cx| {
                    hub.change(cx, |s| drop(s.layouts.insert(name, s.workspace.clone())));
                });
                this.layout_name.update(cx, |input, cx| input.set_value("", window, cx));
            }
        });
        div()
            .child(ui::setting(
                "Keep chats running with the window closed",
                "Mentions still notify you, and logs stay complete",
                self.toggle("background", s.keep_running_in_background == Some(true), |s, on| {
                    s.keep_running_in_background = Some(on);
                }),
                &p,
            ))
            .child(ui::setting(
                "Keep chat logs",
                "Saved on this computer only. Can be changed per channel.",
                self.toggle("logs", s.logs.enabled, |s, on| s.logs.enabled = on),
                &p,
            ))
            .child(ui::setting(
                "Delete logs after",
                "Shortening this deletes older messages at once",
                ui::choices(
                    "keep",
                    keep,
                    &s.logs.keep_days,
                    &p,
                    self.setter(|s, v| s.logs.keep_days = v),
                ),
                &p,
            ))
            .child(ui::setting(
                "Messages kept on screen",
                "Per chat. Older ones are still in the logs.",
                ui::stepper(
                    "history",
                    format!("{}", s.performance.history),
                    &p,
                    self.setter(|s, by: f32| {
                        s.performance.history =
                            s.performance.history.saturating_add_signed(by as isize * 250);
                    }),
                ),
                &p,
            ))
            .child(ui::setting(
                "Memory for emotes",
                format!("Using {used:.0} MB for {count} emotes"),
                ui::stepper(
                    "memory",
                    format!("{} MB", s.performance.emote_memory_mb),
                    &p,
                    self.setter(|s, by: f32| {
                        s.performance.emote_memory_mb =
                            s.performance.emote_memory_mb.saturating_add_signed(by as isize * 64);
                    }),
                ),
                &p,
            ))
            .child(
                div().pt(px(16.)).pb(px(6.)).font_weight(FontWeight::BOLD).child("Saved layouts"),
            )
            .children(layouts)
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .pt(px(6.))
                    .child(Input::new(&self.layout_name).small().w(px(240.)))
                    .child(ui::button("save", "Save current", Look::Plain, &p).on_click(save)),
            )
            .into_any_element()
    }

    fn moderation(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let m = self.hub.read(cx).settings.moderation.clone();
        let presets: Vec<_> = m.timeouts.iter().map(|t| human(*t)).collect();
        div()
            .child(ui::setting(
                "Timeout lengths",
                format!("Keys 1 to {}: {}", presets.len(), presets.join(", ")),
                Input::new(&self.timeouts).small().w(px(260.)),
                &p,
            ))
            .child(ui::setting(
                "Ask before banning",
                "",
                self.toggle("confirm", m.confirm_bans, |s, on| s.moderation.confirm_bans = on),
                &p,
            ))
            .into_any_element()
    }

    fn shortcuts(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let settings = self.hub.read(cx).settings.clone();
        let keys: Vec<_> = SHORTCUTS.iter().map(|s| current(&settings, s).to_owned()).collect();
        let rows = SHORTCUTS.iter().enumerate().map(|(ix, shortcut)| {
            let recording = self.recording == Some(shortcut.id);
            let taken = keys.iter().filter(|k| **k == keys[ix]).count() > 1;
            let changed = settings.shortcuts.contains_key(shortcut.id);
            let label = if recording { "Press keys…".into() } else { pretty(&keys[ix]) };
            let look = if recording { Look::Primary } else { Look::Plain };
            let hub = self.hub.clone();
            ui::setting(
                shortcut.label,
                if taken { "Also used by another shortcut" } else { "" },
                div()
                    .flex()
                    .gap(px(6.))
                    .when(changed, |d| {
                        d.child(
                            ui::icon_button(("default", ix), "undo-2", "Use the default", &p)
                                .on_click(move |_, _, cx| {
                                    hub.update(cx, |hub, cx| {
                                        hub.change(cx, |s| drop(s.shortcuts.remove(shortcut.id)));
                                    });
                                }),
                        )
                    })
                    .child(
                        ui::button(("key", ix), label, look, &p)
                            .min_w(px(90.))
                            .on_click(cx.listener(|this, _, _, cx| this.record(shortcut.id, cx))),
                    ),
                &p,
            )
        });
        let rows: Vec<_> = rows.collect();
        div()
            .children(rows)
            .child(
                div()
                    .pt(px(12.))
                    .text_size(px(12.))
                    .text_color(p.dim)
                    .child("Click a key, then press the new one. Esc cancels."),
            )
            .into_any_element()
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let hover = p.raised;
        let nav = SECTIONS.iter().enumerate().map(|(ix, (section, label))| {
            let on = *section == self.section;
            div()
                .id(("section", ix))
                .px(px(10.))
                .h(px(30.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .when(on, |d| d.bg(p.raised).font_weight(FontWeight::SEMIBOLD))
                .hover(move |s| s.bg(hover))
                .child(*label)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.section = *section;
                    this.recording = None;
                    this._recorder = None;
                    cx.notify();
                }))
        });
        let nav: Vec<_> = nav.collect();
        let body = match self.section {
            Section::Account => self.account(cx),
            Section::Appearance => self.appearance(cx),
            Section::Notifications => self.notifications(cx),
            Section::Chats => self.chats(cx),
            Section::Moderation => self.moderation(cx),
            Section::Shortcuts => self.shortcuts(cx),
        };
        div()
            .occlude()
            .flex()
            .w(px(820.))
            .max_w_full()
            .h(px(600.))
            .max_h_full()
            .bg(p.background)
            .text_color(p.text)
            .text_size(px(13.5))
            .border_1()
            .border_color(p.border)
            .rounded(px(12.))
            .shadow_lg()
            .overflow_hidden()
            .child(
                div()
                    .w(px(170.))
                    .flex_none()
                    .p(px(10.))
                    .bg(p.surface)
                    .border_r_1()
                    .border_color(p.border)
                    .children(nav),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .p(px(8.))
                            .child(ui::icon_button("close-settings", "x", "Close", &p).on_click(
                                cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Close)),
                            )),
                    )
                    .child(
                        div()
                            .id("settings-body")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .px(px(22.))
                            .pb(px(22.))
                            .child(body),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::parse_time;

    #[test]
    fn reads_times() {
        assert_eq!(parse_time("22:30"), Some(1350));
        assert_eq!(parse_time(" 7.05 "), Some(425));
        for bad in ["24:00", "7", "10:60", "x:y"] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
    }
}
