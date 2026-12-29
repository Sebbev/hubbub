//! Opening and closing windows. Chats don't belong to windows, so none of this
//! affects connections.

use crate::{
    card::UserCard,
    hub::{Hub, HubEvent},
    keys::{CloseChat, SelectMessage, ShowSettings, UndoModeration, WatchStream},
    mentions::{Slot, title},
    mouse,
    pane::PaneEvent,
    panels::ShowUser,
    select::DRAG,
    ui,
    workspace::{TABS, Workspace},
};
use chat_core::settings::{MENTIONS, Tab};
use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, ClipboardItem, Context, DispatchPhase, Entity,
    FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, Styled, Subscription, Task, Window,
    WindowBounds, WindowOptions, deferred, div, point, px, size,
};
use gpui_component::{Root, TitleBar, input::Copy};
use std::{cell::Cell, collections::HashSet, rc::Rc, time::Duration};

fn options(width: f32, height: f32, title: &str, cx: &mut App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    let mut options = TitleBar::window_options();
    if let Some(titlebar) = &mut options.titlebar {
        titlebar.title = Some(title.to_owned().into());
        titlebar.traffic_light_position = Some(gpui::point(px(12.), px(13.)));
    }
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(300.), px(260.))),
        // Chat usually sits beside a game or stream, so it must not slow down
        // when another window has focus.
        inactive_frame_interval: None,
        // Ties the windows to the app's launcher and icon.
        app_id: cfg!(target_os = "linux")
            .then(|| crate::system::flatpak().unwrap_or_else(|| chat_core::APP_ID.to_owned())),
        ..options
    }
}

/// Puts the corner of a new window there, but all of it on one screen: the one
/// most of it is on, or else the one with `near`.
fn put(options: &mut WindowOptions, corner: Point<Pixels>, near: Point<Pixels>, cx: &App) {
    let Some(size) = options.window_bounds.map(|b| b.get_bounds().size) else { return };
    let mut bounds = Bounds::new(corner, size);
    let displays = cx.displays();
    let on = |spot: Point<Pixels>| displays.iter().find(|d| d.bounds().contains(&spot));
    if let Some(display) = on(bounds.center()).or_else(|| on(near)) {
        let area = display.bounds();
        let last = area.bottom_right() - point(size.width, size.height);
        bounds.origin = corner.min(&last).max(&area.origin);
        options.display_id = Some(display.id());
        options.window_bounds = Some(WindowBounds::Windowed(bounds));
    }
}

/// Whether the app stays when the main window closes; `None` until the user has chosen.
pub fn keeps_running(cx: &App) -> Option<bool> {
    let hub = Hub::global(cx).read(cx);
    // Without a tray, nothing would bring the window back.
    if hub.tray { hub.settings.keep_running_in_background } else { Some(false) }
}

/// Brings the main window forward, opening it if needed.
pub fn open_main(cx: &mut App) {
    let hub = Hub::global(cx);
    cx.activate(true);
    let existing = hub.read(cx).main_window;
    if let Some(window) = existing
        && window.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    let options = options(1080., 760., chat_core::APP_NAME, cx);
    let window = cx.open_window(options, |window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        if let Ok(show) = std::env::var("CHAT_SHOW")
            && std::env::var_os("CHAT_MOCK").is_some()
        {
            let view = view.downgrade();
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(std::time::Duration::from_secs(8)).await;
                    for what in show.split(',') {
                        view.update_in(cx, |view, window, cx| view.demo(what, window, cx)).ok();
                    }
                })
                .detach();
        }
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |view, cx| view.may_close(window, cx)).unwrap_or(true)
        });
        cx.new(|cx| Root::new(view, window, cx))
    });
    cx.spawn(async move |cx| {
        let window: AnyWindowHandle = window.await?.into();
        cx.update(|cx| hub.update(cx, |hub, _| hub.main_window = Some(window)));
        anyhow::Ok(())
    })
    .detach();
}

/// A user popup that was dragged out of its window.
struct CardWindow {
    card: Entity<UserCard>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl CardWindow {
    fn new(card: Entity<UserCard>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let own = window.window_handle();
        focus.focus(window, cx);
        card.update(cx, |card, cx| card.moved_out(focus.clone(), cx));
        let room = card.read(cx).channel().read(cx).login.clone();
        let subscriptions = vec![
            cx.observe_in(&Hub::global(cx), window, move |_, hub, window, cx| {
                // Nothing new comes in once the chat is closed.
                if !hub.read(cx).channels.contains_key(&room) {
                    window.remove_window();
                }
                cx.notify();
            }),
            cx.on_release(move |_, cx| {
                Hub::global(cx).update(cx, |hub, _| hub.cards.retain(|(_, w)| *w != own));
            }),
        ];
        Self { card, focus, _subscriptions: subscriptions }
    }
}

impl Render for CardWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let card = self.card.read(cx);
        let title = format!("{} in {}", card.user.name, card.channel().read(cx).login);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.surface)
            .text_color(p.text)
            .text_size(px(13.5))
            .key_context("Picking")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                match this.card.read(cx).selected_text(cx) {
                    Some(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
                    None => cx.propagate(),
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.card.update(cx, |card, cx| card.let_go(cx));
                }
            }))
            .on_action(|_: &UndoModeration, _, cx| {
                Hub::global(cx).update(cx, |hub, cx| hub.undo_last(cx));
            })
            .on_action(|_: &CloseChat, window, _| window.remove_window())
            .on_action(|_: &ShowSettings, _, cx| show_settings(cx))
            .child(
                ui::title_bar(window)
                    .h(CARD_BAR)
                    .child(div().text_size(px(12.5)).text_color(p.dim).truncate().child(title)),
            )
            .child(div().flex_1().min_h(px(0.)).child(self.card.clone()))
    }
}

const CARD_BAR: Pixels = px(38.);

/// A user popup whose new window follows the mouse.
pub struct Flight {
    pub card: Entity<UserCard>,
    /// Where the mouse holds it, from its corner.
    pub held: Point<Pixels>,
    window: Cell<Option<AnyWindowHandle>>,
    raw: Cell<Option<isize>>,
    /// It became a popup again.
    back: Cell<bool>,
    landed: Cell<bool>,
}

impl Flight {
    pub fn new(card: Entity<UserCard>, held: Point<Pixels>) -> Rc<Self> {
        Rc::new(Self {
            card,
            held,
            window: Cell::default(),
            raw: Cell::default(),
            back: Cell::default(),
            landed: Cell::default(),
        })
    }

    pub fn follow(&self, cx: &mut App) {
        // The popup is below the title bar.
        let corner = point(px(0.), px(0.)) - self.held - point(px(0.), CARD_BAR);
        mouse::bring(self.raw.get(), corner, cx);
    }

    /// The window stays where it is.
    pub fn land(&self, front: bool, cx: &mut App) {
        self.landed.set(front);
        if let Some(window) = self.window.get().filter(|_| front) {
            cx.defer(move |cx| {
                window.update(cx, |_, window, _| window.activate_window()).ok();
            });
        }
    }

    /// It becomes a popup again, so the window goes, even if it isn't open yet.
    pub fn take_back(&self, cx: &mut App) {
        self.back.set(true);
        if let Some(window) = self.window.get() {
            Hub::global(cx).update(cx, |hub, _| hub.cards.retain(|(_, w)| *w != window));
            cx.defer(move |cx| {
                window.update(cx, |_, window, _| window.remove_window()).ok();
            });
        }
    }
}

/// Gives a user popup its own window. `at` is where its corner was in the
/// window `from`, which may be past the edges of that.
pub fn open_card(
    card: Entity<UserCard>,
    from: AnyWindowHandle,
    at: Point<Pixels>,
    flight: Option<Rc<Flight>>,
    cx: &mut App,
) {
    // Both windows may be busy until then.
    cx.defer(move |cx| {
        let hub = Hub::global(cx);
        let who = |card: &Entity<UserCard>, cx: &App| {
            let card = card.read(cx);
            (card.user.login.clone(), card.channel().entity_id())
        };
        let new = who(&card, cx);
        let same = hub
            .read(cx)
            .cards
            .iter()
            .find(|(old, _)| old.upgrade().is_some_and(|old| who(&old, cx) == new));
        if let Some(window) = same.map(|(_, window)| *window) {
            let dragged = flight.is_some();
            let there = window.update(cx, |_, window, _| match dragged {
                // The one at the mouse takes its place.
                true => window.remove_window(),
                false => window.activate_window(),
            });
            if there.is_ok() && !dragged {
                return;
            }
        }
        let name = card.read(cx).user.name.clone();
        let mut options = options(370., 520. + f32::from(CARD_BAR), &name, cx);
        if let Ok(home) = from.update(cx, |_, window, _| window.bounds()) {
            // The popup itself stays where it was, below the new title bar.
            let corner = home.origin + at - point(px(0.), CARD_BAR);
            put(&mut options, corner, home.center(), cx);
        }
        // The mouse stays with the window it is dragged from until it is let go.
        options.focus = flight.is_none();
        let weak = card.downgrade();
        let opened = cx.open_window(options, move |window, cx| {
            if let Some(flight) = flight {
                if flight.back.get() {
                    window.remove_window();
                    let nothing = cx.new(|_| gpui::EmptyView);
                    return cx.new(|cx| Root::new(nothing, window, cx));
                }
                flight.window.set(Some(window.window_handle()));
                flight.raw.set(mouse::raw(window));
                flight.follow(cx);
                if flight.landed.get() {
                    window.activate_window();
                }
            }
            hub.update(cx, |hub, _| hub.cards.push((weak, window.window_handle())));
            let view = cx.new(|cx| CardWindow::new(card, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        });
        opened.detach();
    });
}

/// They go with the main window.
pub fn close_cards(cx: &mut App) {
    let cards = Hub::global(cx).update(cx, |hub, _| std::mem::take(&mut hub.cards));
    cx.defer(move |cx| {
        for (_, window) in cards {
            window.update(cx, |_, window, _| window.remove_window()).ok();
        }
    });
}

/// Puts a chat that has its own window back in the main one.
fn dock(login: String, cx: &mut App) {
    cx.defer(move |cx| {
        let hub = Hub::global(cx);
        let main = hub.read(cx).main_window;
        if main.is_some_and(|main| main.update(cx, |_, _, _| ()).is_ok()) {
            return hub.update(cx, |_, cx| cx.emit(HubEvent::Dock(login)));
        }
        let old = hub.update(cx, |hub, cx| {
            hub.change(cx, |s| {
                let layout = &mut s.workspace;
                layout.popouts.retain(|l| *l != login);
                layout.active = layout.tabs.len();
                layout.tabs.push(Tab { columns: vec![vec![login.clone()]] });
            });
            hub.popouts.remove(&login)
        });
        open_main(cx);
        old.map(|old| old.update(cx, |_, window, _| window.remove_window()).ok());
    });
}

/// A chat on its way back to the main window.
struct Returning {
    start: Point<Pixels>,
    moving: bool,
    /// The mouse is over the main window.
    over: bool,
}

struct PopOut {
    pane: Slot,
    carried: Option<Returning>,
    /// The window, for the system.
    raw: Option<isize>,
    /// Where the window was last.
    bounds: Bounds<Pixels>,
    /// Moved by its title bar, until the mouse button is let go.
    moving: Option<Task<()>>,
    /// The mouse is over the tabs of the main window meanwhile.
    over_tabs: bool,
    _subscriptions: Vec<Subscription>,
}

impl PopOut {
    fn new(pane: Slot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let login = pane.name(cx);
        let subscriptions = vec![
            cx.observe_window_activation(window, |this, window, cx| this.report(window, cx)),
            cx.subscribe_in(&Hub::global(cx), window, move |_, _, event, window, _| {
                if *event == HubEvent::Show(login.clone()) {
                    window.activate_window();
                }
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                this.raw = mouse::raw(window);
                let old = std::mem::replace(&mut this.bounds, window.bounds());
                // Not while the main window moves it.
                let free = Hub::global(cx).read(cx).carried.is_none();
                if free && old.size == this.bounds.size && old != this.bounds && mouse::held() {
                    this.moved(cx);
                }
            }),
            match &pane {
                Slot::Chat(pane) => cx.subscribe(pane, |this, _, event, cx| this.heard(event, cx)),
                Slot::Mentions(view) => {
                    cx.subscribe(view, |_, _, who: &ShowUser, cx| {
                        show_chat(who.channel.clone(), cx)
                    })
                    .detach();
                    cx.subscribe(view, |this, _, event, cx| this.heard(event, cx))
                }
            },
            cx.on_release({
                let id = cx.entity_id();
                move |_, cx| Hub::global(cx).update(cx, |hub, _| hub.remove_viewer(id))
            }),
        ];
        let mut this = Self {
            pane,
            carried: None,
            raw: mouse::raw(window),
            bounds: window.bounds(),
            moving: None,
            over_tabs: false,
            _subscriptions: subscriptions,
        };
        this.report(window, cx);
        this.pane.focus(window, cx);
        this
    }

    fn heard(&mut self, event: &PaneEvent, cx: &mut Context<Self>) {
        match event {
            PaneEvent::Dock => dock(self.pane.name(cx), cx),
            PaneEvent::Grabbed(at) => {
                self.carried = Some(Returning { start: *at, moving: false, over: false });
            }
            _ => {}
        }
    }

    /// The system moves the window, and tells nothing about the mouse.
    fn moved(&mut self, cx: &mut Context<Self>) {
        if self.moving.is_some() {
            return;
        }
        self.moving = Some(cx.spawn(async move |this, cx| {
            loop {
                let held = mouse::held();
                let more = this.update(cx, |this, cx| {
                    if held {
                        this.look_for_tabs(cx);
                    } else if this.over_tabs {
                        dock(this.pane.name(cx), cx);
                    }
                });
                if !held || more.is_err() {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(30)).await;
            }
            this.update(cx, |this, cx| {
                if !this.over_tabs {
                    mouse::veil(this.raw, false);
                }
                (this.moving, this.over_tabs) = (None, false);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Over the tabs of the main window, this one turns into one of them.
    fn look_for_tabs(&mut self, cx: &mut Context<Self>) {
        let (hub, own) = (Hub::global(cx), self.raw);
        let main = hub.read(cx).main_window;
        let spot = main.and_then(|main| {
            let spot = main.update(cx, |_, window, _| {
                let at = mouse::over(window, own)?;
                let bar = Bounds::new(Point::default(), size(window.viewport_size().width, TABS));
                bar.contains(&at).then(|| window.bounds().origin + at)
            });
            spot.ok().flatten()
        });
        if spot.is_some() || self.over_tabs {
            let chat = spot.map(|at| (title(&self.pane.name(cx)).to_owned(), at));
            hub.update(cx, |_, cx| cx.emit(HubEvent::Incoming(chat)));
        }
        if self.over_tabs != spot.is_some() {
            self.over_tabs = spot.is_some();
            mouse::veil(own, self.over_tabs);
        }
    }

    fn carry(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(carried) = &mut self.carried else { return };
        let (at, far) = (event.position, event.position - carried.start);
        carried.moving |= far.x.abs() > DRAG || far.y.abs() > DRAG;
        let held = event.pressed_button == Some(MouseButton::Left);
        // This window may well be on top of the main one.
        let inside = Bounds::new(Point::default(), window.viewport_size()).contains(&at);
        let spot = window.bounds().origin + at;
        let hub = Hub::global(cx);
        let main = hub.read(cx).main_window;
        let main = main.and_then(|main| main.update(cx, |_, window, _| window.bounds()).ok());
        let over = held && carried.moving && !inside && main.is_some_and(|m| m.contains(&spot));
        if over || carried.over {
            let chat = over.then(|| (title(&self.pane.name(cx)).to_owned(), spot));
            hub.update(cx, |_, cx| cx.emit(HubEvent::Incoming(chat)));
        }
        carried.over = over;
        if !held {
            self.carried = None;
        }
        cx.notify();
    }

    fn report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = HashSet::from([self.pane.name(cx)]);
        let (id, focused) = (cx.entity_id(), window.is_window_active());
        let login = self.pane.name(cx);
        Hub::global(cx).update(cx, |hub, cx| {
            hub.set_viewer(id, shown, focused, cx);
            if focused && login != MENTIONS {
                hub.follow(&login, cx);
            }
        });
    }
}

impl Render for PopOut {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let login = self.pane.name(cx);
        let (moved, released) = (cx.weak_entity(), cx.weak_entity());
        let mouse = move |_, _, window: &mut Window, _: &mut App| {
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    moved.update(cx, |this, cx| this.carry(event, window, cx)).ok();
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    released
                        .update(cx, |this, cx| {
                            if this.carried.take().is_some_and(|carried| carried.over) {
                                dock(this.pane.name(cx), cx);
                            }
                            cx.notify();
                        })
                        .ok();
                }
            });
        };
        let hint = self.carried.as_ref().filter(|c| c.moving && !c.over).map(|_| {
            let pill = div()
                .px(px(14.))
                .py(px(8.))
                .rounded(px(8.))
                .bg(p.accent)
                .text_color(p.background)
                .text_size(px(13.5))
                .child("Drop it on the main window to put it back");
            let line = div().absolute().inset_0().flex().items_center().justify_center();
            deferred(line.child(pill))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.background)
            .key_context("PopOut")
            .relative()
            .child(gpui::canvas(|_, _, _| (), mouse).absolute().size(px(0.)))
            .children(hint)
            .on_action(cx.listener(|this, _: &SelectMessage, window, cx| {
                if let Some(pane) = this.pane.chat() {
                    pane.update(cx, |pane, cx| pane.toggle_target(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &WatchStream, _, cx| {
                if let Some(pane) = this.pane.chat() {
                    pane.update(cx, |pane, cx| pane.watch(cx));
                }
            }))
            .on_action(|_: &UndoModeration, _, cx| {
                Hub::global(cx).update(cx, |hub, cx| hub.undo_last(cx));
            })
            .on_action(cx.listener({
                let login = login.clone();
                move |_, _: &CloseChat, window, cx| {
                    closed(&login, cx);
                    window.remove_window();
                }
            }))
            .on_action(|_: &ShowSettings, _, cx| show_settings(cx))
            // On Linux, its button doesn't ask `on_window_should_close`.
            .child(TitleBar::new().h(px(38.)).on_close_window(move |_, window, cx| {
                closed(&login, cx);
                window.remove_window();
            }))
            .child(div().flex_1().min_h(px(0.)).child(self.pane.draw()))
    }
}

/// Goes to a chat, in whichever window it is.
pub fn show_chat(channel: String, cx: &mut App) {
    // The window this comes from may be busy until then.
    cx.defer(move |cx| {
        let hub = Hub::global(cx);
        if !hub.read(cx).popouts.contains_key(&channel) {
            open_main(cx);
        }
        cx.defer(move |cx| hub.update(cx, |_, cx| cx.emit(HubEvent::Show(channel))));
    });
}

/// Settings live in the main window.
pub fn show_settings(cx: &mut App) {
    open_main(cx);
    cx.defer(|cx| {
        if let Some(window) = Hub::global(cx).read(cx).main_window {
            window
                .update(cx, |_, window, cx| window.dispatch_action(Box::new(ShowSettings), cx))
                .ok();
        }
    });
}

/// The user closed a pop-out, so it is no longer part of the layout.
fn closed(login: &str, cx: &mut App) {
    Hub::global(cx).update(cx, |hub, cx| {
        hub.popouts.remove(login);
        hub.change(cx, |s| s.workspace.popouts.retain(|l| l != login));
    });
}

/// From the mouse to the corner of a chat's window that follows it, which puts
/// the mouse on the title bar.
const HELD: Point<Pixels> = point(px(-60.), px(-18.));

/// Among several, so that all their title bars can be reached.
pub const APART: Point<Pixels> = point(px(36.), px(36.));

/// Takes the windows of the carried chats to the mouse, or off the screen while
/// they are `back` over the main window.
pub fn carry(back: bool, cx: &mut App) {
    Hub::global(cx).update(cx, |hub, cx| {
        let Some(carried) = &mut hub.carried else { return };
        let turned = std::mem::replace(&mut carried.back, back) != back;
        for (ix, login) in carried.chats().enumerate() {
            let raw = carried.raw.get(login).copied();
            if turned {
                mouse::veil(raw, back);
            }
            mouse::bring(raw, HELD + APART * ix as f32, cx);
        }
    });
}

/// `at` is where on the screen it was dragged to.
pub fn open_popout(login: String, at: Option<Point<Pixels>>, cx: &mut App) {
    let hub = Hub::global(cx);
    if let Some(window) = hub.read(cx).popouts.get(&login).copied()
        && window.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    let mut options = options(400., 640., title(&login), cx);
    if let Some(at) = at {
        put(&mut options, at + HELD, at, cx);
    }
    // The mouse stays with the main window until it is let go.
    options.focus = hub.read(cx).carried.is_none();
    let name = login.clone();
    let window = cx.open_window(options, move |window, cx| {
        let login = name.clone();
        window.on_window_should_close(cx, move |_, cx| {
            closed(&login, cx);
            true
        });
        Hub::global(cx).update(cx, |hub, cx| {
            let Some(carried) = &mut hub.carried else { return };
            let Some(ix) = carried.chats().position(|login| *login == name) else { return };
            let raw = mouse::raw(window);
            mouse::veil(raw, carried.back);
            mouse::bring(raw, HELD + APART * ix as f32, cx);
            carried.raw.extend(raw.map(|raw| (name.clone(), raw)));
        });
        let pane = Slot::open(&name, true, window, cx).expect("pop-outs are in the layout");
        let view = cx.new(|cx| PopOut::new(pane, window, cx));
        cx.new(|cx| Root::new(view, window, cx))
    });
    cx.spawn(async move |cx| {
        let window: AnyWindowHandle = window.await?.into();
        cx.update(|cx| {
            // It may have been put back in the meantime.
            if hub.read(cx).settings.workspace.popouts.contains(&login) {
                hub.update(cx, |hub, _| hub.popouts.insert(login, window));
            } else {
                window.update(cx, |_, window, _| window.remove_window()).ok();
            }
        });
        anyhow::Ok(())
    })
    .detach();
}

/// Opens and closes pop-outs to match the layout, after loading another one.
pub fn sync_popouts(cx: &mut App) {
    let hub = Hub::global(cx);
    let wanted = hub.read(cx).settings.workspace.popouts.clone();
    let extra: Vec<_> = hub.update(cx, |hub, _| {
        let extra: Vec<String> =
            hub.popouts.keys().filter(|l| !wanted.contains(l)).cloned().collect();
        extra.iter().filter_map(|l| hub.popouts.remove(l)).collect()
    });
    for window in extra {
        window.update(cx, |_, window, _| window.remove_window()).ok();
    }
    wanted.into_iter().for_each(|login| open_popout(login, None, cx));
}
