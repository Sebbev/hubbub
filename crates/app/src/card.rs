//! Who is this? What Twitch knows about them, what they wrote here, and mod actions.

use crate::{
    hub::{Channel, Hub, HubEvent, human},
    mouse,
    pane::ChatPane,
    row::{Hit, Row, RowElement, RowEvents, local},
    select::{DRAG, Drawn, Place, Selection, place_at},
    theme::readable,
    ui::{self, Look},
};
use chat_core::{
    Command,
    auth::WHISPERS,
    badges::Badge,
    helix::{ModAction, Person},
    logs::{self, LogEntry, Query, UserStats},
    message::{Message, Token, User, tokenize},
    notes::MAX_NOTE,
};
use gpui::{
    AnyElement, App, AppContext, Bounds, Context, DispatchPhase, Entity, EventEmitter, FocusHandle,
    FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, RenderImage, ScrollHandle,
    StatefulInteractiveElement, Styled, Subscription, Task, WeakEntity, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    Sizable,
    input::{Escape, Input, InputEvent, InputState},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

/// How many messages are listed.
const LISTED: usize = 100;
/// The logs are written in batches, so what just happened takes a moment.
const LOGGED: Duration = Duration::from_millis(1500);
const PICTURE: f32 = 48.;
const DAY_MS: i64 = 86_400_000;
/// An account this young stands out.
const NEW_ACCOUNT_DAYS: i64 = 7;

pub enum CardEvent {
    Close,
    /// Dragged: where its corner goes, in the window.
    Moved(Point<Pixels>),
    /// Wants a window of its own, with its corner there.
    Leave(Point<Pixels>),
    /// Dragged out of the window, held there from its corner.
    Carry(Point<Pixels>),
}

/// The popup is being dragged.
struct Grab {
    start: Point<Pixels>,
    /// From the popup's corner.
    held: Point<Pixels>,
    moving: bool,
    /// The mouse is past the edge of the window.
    outside: bool,
}

/// The mouse button is down on a message.
struct Press {
    hit: Option<Hit>,
    start: Point<Pixels>,
    now: Point<Pixels>,
    place: Place,
    /// Selecting text, so letting go is no click.
    selects: bool,
}

struct Events {
    card: WeakEntity<UserCard>,
    drawn: Rc<RefCell<Vec<Drawn>>>,
}

impl RowEvents for Events {
    fn pressed(&self, _: &Rc<Row>, hit: Option<Hit>, event: &MouseDownEvent, cx: &mut App) {
        self.card.update(cx, |card, cx| card.pressed(hit, event, cx)).ok();
    }

    fn drawn(&self, row: &Rc<Row>, number: u64, bounds: Bounds<Pixels>) {
        self.drawn.borrow_mut().push(Drawn { number, row: row.clone(), bounds });
    }

    fn menu(&self, _: &Rc<Row>, _: Point<Pixels>, _: &mut Window, _: &mut App) {}
    fn hovered(&self, _: &Rc<Row>, _: Option<Hit>, _: Point<Pixels>, _: &mut App) {}
    fn animate(&self, _: &mut App) {}
}

/// Numbers that go up from the newest to the oldest, as they are listed, and
/// that stay the same when more is written or found in the logs.
fn number(rows: Vec<Rc<Row>>) -> Vec<(u64, Rc<Row>)> {
    let (mut before, mut same) = (None, 0);
    let mut numbered: Vec<_> = rows
        .into_iter()
        .rev()
        .map(|row| {
            let at = row.message.borrow().at_ms.max(0) as u64;
            same = if before == Some(at) { same + 1 } else { 0 };
            before = Some(at);
            ((u64::MAX / 2).saturating_sub(at.saturating_mul(LISTED as u64) + same), row)
        })
        .collect();
    numbered.reverse();
    numbered
}

pub struct UserCard {
    pub user: User,
    channel: Entity<Channel>,
    pane: WeakEntity<ChatPane>,
    /// What takes the keyboard when this has a window of its own.
    own_focus: Option<FocusHandle>,
    grab: Option<Grab>,
    /// Where it was drawn.
    frame: Rc<Cell<Bounds<Pixels>>>,
    color: Option<u32>,
    badges: Vec<Badge>,
    person: Option<Person>,
    picture: Option<Arc<RenderImage>>,
    /// From the logs.
    loaded: Option<(UserStats, Vec<LogEntry>)>,
    /// From the chat and the logs, newest first.
    written: Vec<(u64, Rc<Row>)>,
    press: Option<Press>,
    selection: Option<Selection>,
    drawn: Rc<RefCell<Vec<Drawn>>>,
    scroll: ScrollHandle,
    /// Scrolls while the mouse is held above or below the messages.
    _edge: Option<Task<()>>,
    /// How many of their messages are in the chat, and how many of those were removed.
    in_chat: (usize, usize),
    reloading: bool,
    confirm_ban: bool,
    /// While the note is being written.
    noting: Option<(Entity<InputState>, Subscription)>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<CardEvent> for UserCard {}

/// "3 years", "5 months" or "2 days".
fn age(ms: i64) -> String {
    let days = (ms / DAY_MS).max(0);
    let (n, unit) = match days {
        0 => return "less than a day".into(),
        1..=59 => (days, "day"),
        60..=729 => (days / 30, "month"),
        _ => (days * 100 / 36_525, "year"),
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

impl UserCard {
    pub fn new(
        user: User,
        channel: Entity<Channel>,
        pane: WeakEntity<ChatPane>,
        cx: &mut Context<Self>,
    ) -> Self {
        let hub = Hub::global(cx);
        let subscriptions = vec![
            cx.observe(&channel, |this, _, cx| this.chat_changed(cx)),
            cx.subscribe(&hub, |this, _, event, cx| {
                if matches!(event, HubEvent::Noted(id) if *id == this.user.id) {
                    cx.notify();
                }
                let HubEvent::Person { login, channel, person, picture } = event else { return };
                if *login != this.user.login || *channel != this.channel.read(cx).login {
                    return;
                }
                // People who haven't written here are only known by login.
                if this.user.id.is_empty() {
                    this.user.id = person.id.clone();
                    this.user.name = person.name.clone();
                }
                this.person = Some(person.clone());
                let old = std::mem::replace(&mut this.picture, picture.clone());
                old.into_iter().for_each(|image| cx.drop_image(image, None));
                cx.notify();
            }),
            cx.on_release(|this, cx| {
                this.save_note(cx);
                this.picture.take().into_iter().for_each(|image| cx.drop_image(image, None));
            }),
        ];
        let (login, id) = channel.read_with(cx, |c, _| (c.login.clone(), c.id.clone()));
        let ask = Command::LoadPerson { login: user.login.clone(), channel: login, channel_id: id };
        hub.read(cx).command(ask);
        let mut this = Self {
            user,
            channel,
            pane,
            own_focus: None,
            grab: None,
            frame: Rc::default(),
            color: None,
            badges: Vec::new(),
            person: None,
            picture: None,
            loaded: None,
            written: Vec::new(),
            press: None,
            selection: None,
            drawn: Rc::default(),
            scroll: ScrollHandle::new(),
            _edge: None,
            in_chat: (0, 0),
            reloading: false,
            confirm_ban: false,
            noting: None,
            _subscriptions: subscriptions,
        };
        this.read_logs(Duration::ZERO, cx);
        this.chat_changed(cx);
        this
    }

    pub fn channel(&self) -> &Entity<Channel> {
        &self.channel
    }

    /// From now on it is all there is in a window of its own.
    pub fn moved_out(&mut self, focus: FocusHandle, cx: &mut Context<Self>) {
        // The text field for it belongs to the old window.
        self.save_note(cx);
        self.own_focus = Some(focus);
        cx.notify();
    }

    /// Back from its own window, still held by the mouse.
    pub fn moved_in(&mut self, at: Point<Pixels>, held: Point<Pixels>, cx: &mut Context<Self>) {
        self.save_note(cx);
        self.own_focus = None;
        self.grab = Some(Grab { start: at, held, moving: true, outside: false });
        cx.notify();
    }

    /// The chat is somewhere else now.
    pub fn belongs_to(&mut self, pane: WeakEntity<ChatPane>) {
        self.pane = pane;
    }

    /// Does something in the chat this came from, also if that is in another window.
    fn in_chat(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut ChatPane, &mut Window, &mut Context<ChatPane>) + 'static,
    ) {
        if self.own_focus.is_none() {
            self.pane.update(cx, |pane, cx| act(pane, window, cx)).ok();
            return;
        }
        let Some(pane) = self.pane.upgrade() else { return };
        cx.defer(move |cx| {
            let (home, login) = pane.read_with(cx, |pane, _| (pane.window, pane.login.clone()));
            home.update(cx, |_, window, cx| {
                window.activate_window();
                Hub::global(cx).update(cx, |_, cx| cx.emit(HubEvent::Show(login)));
                // After its tab has come to the front.
                window.defer(cx, move |window, cx| {
                    pane.update(cx, |pane, cx| act(pane, window, cx));
                });
            })
            .ok();
        });
    }

    #[cfg(test)]
    pub fn texts(&self) -> Vec<String> {
        self.written.iter().map(|(_, row)| row.message.borrow().text.clone()).collect()
    }

    #[cfg(test)]
    pub fn drawn(&self, ix: usize) -> Bounds<Pixels> {
        self.drawn.borrow()[ix].bounds
    }

    #[cfg(test)]
    pub fn knows_age(&self) -> bool {
        self.person.as_ref().is_some_and(|p| p.created_ms.is_some())
    }

    fn read_logs(&mut self, wait: Duration, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.reloading, true) {
            return;
        }
        let path = Hub::global(cx).read(cx).paths.logs.clone();
        let (login, room) = (self.user.login.clone(), self.channel.read(cx).login.clone());
        cx.spawn(async move |this, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
                // Whatever happens from here on needs another look.
                this.update(cx, |this, _| this.reloading = false).ok();
            }
            let task = cx.background_executor().spawn(async move {
                let query = Query {
                    channel: Some(room.clone()),
                    user: Some(login.clone()),
                    limit: LISTED,
                    ..Default::default()
                };
                let stats = logs::user_stats(&path, &room, &login).unwrap_or_default();
                (stats, logs::search(&path, &query).unwrap_or_default())
            });
            let loaded = task.await;
            this.update(cx, |this, cx| {
                if wait.is_zero() {
                    this.reloading = false;
                }
                // People met only in the logs have their ID there.
                if this.user.id.is_empty()
                    && let Some(entry) = loaded.1.first()
                {
                    this.user.id = entry.user_id.clone();
                    this.user.name = entry.name.clone();
                }
                this.loaded = Some(loaded);
                this.list(cx);
            })
        })
        .detach();
    }

    fn chat_changed(&mut self, cx: &mut Context<Self>) {
        let theirs = {
            let channel = self.channel.read(cx);
            let mut theirs = (0, 0);
            for row in channel.log.iter() {
                if row.message.borrow().user.login == self.user.login {
                    theirs.0 += 1;
                    theirs.1 += usize::from(row.deleted.get());
                }
            }
            theirs
        };
        if theirs != self.in_chat {
            self.in_chat = theirs;
            self.list(cx);
            self.read_logs(LOGGED, cx);
        }
    }

    /// Puts together what is in the chat and what was logged before.
    fn list(&mut self, cx: &mut Context<Self>) {
        let channel = self.channel.read(cx);
        let mine = &Hub::global(cx).read(cx).user_emotes;
        let mut written: Vec<Rc<Row>> = Vec::new();
        let user = &self.user;
        let row = |at_ms: i64, text: &str, tokens: Vec<Token>, deleted: bool| {
            let (user, text) = (user.clone(), text.to_owned());
            let message = Message { user, at_ms, text, tokens, ..Default::default() };
            let row = Row::new(message, false);
            row.deleted.set(deleted);
            row
        };
        let mut newest = None;
        for theirs in channel.log.iter().rev() {
            let message = theirs.message.borrow();
            if message.user.login != self.user.login {
                continue;
            }
            newest.get_or_insert_with(|| (message.color, message.badges.clone()));
            if !message.text.is_empty() && written.len() < LISTED {
                let tokens = message.tokens.clone();
                written.push(row(message.at_ms, &message.text, tokens, theirs.deleted.get()));
            }
        }
        for entry in self.loaded.iter().flat_map(|(_, entries)| entries) {
            let same = |row: &Rc<Row>| {
                let message = row.message.borrow();
                message.at_ms == entry.at_ms && message.text == entry.text
            };
            if written.iter().any(same) {
                continue;
            }
            let find = |word: &str| {
                let mine = || {
                    mine.iter().chain(&channel.follower_emotes).find(|e| e.name == word).cloned()
                };
                channel.emotes.get(word).or_else(mine)
            };
            let tokens = tokenize(&entry.text, &[], find);
            written.push(row(entry.at_ms, &entry.text, tokens, entry.deleted));
        }
        written.sort_by_key(|row| std::cmp::Reverse(row.message.borrow().at_ms));
        written.truncate(LISTED);
        self.written = number(written);
        if let Some((color, badges)) = newest {
            (self.color, self.badges) = (Some(color), badges);
        }
        cx.notify();
    }

    /// Selects something for a screenshot. See `Workspace::demo`.
    pub fn demo(&mut self) {
        if let [first, .., last] = &self.written[..] {
            let mut selection = Selection::new((first.0, 0), 1, "");
            selection.extend((last.0, 18));
            self.selection = Some(selection);
        }
    }

    // Dragging

    fn grabbed(&mut self, event: &MouseDownEvent) {
        if self.own_focus.is_none() {
            let (start, held) = (event.position, event.position - self.frame.get().origin);
            self.grab = Some(Grab { start, held, moving: false, outside: false });
        }
    }

    /// Whether the mouse moves the popup.
    fn dragged(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(grab) = &mut self.grab else { return false };
        if event.pressed_button != Some(MouseButton::Left) {
            self.grab = None;
            cx.notify();
            return true;
        }
        let (at, far) = (event.position, event.position - grab.start);
        grab.moving |= far.x.abs() > DRAG || far.y.abs() > DRAG;
        grab.outside = !Bounds::new(Point::default(), window.viewport_size()).contains(&at);
        if grab.moving && grab.outside && mouse::FOLLOWS {
            cx.emit(CardEvent::Carry(grab.held));
            self.grab = None;
            cx.notify();
        } else if grab.moving {
            cx.emit(CardEvent::Moved(at - grab.held));
            cx.notify();
        }
        true
    }

    // Selecting

    fn pressed(&mut self, hit: Option<Hit>, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let at = event.position;
        let Some(place) = place_at(&self.drawn.borrow(), at) else { return };
        let extends = event.modifiers.shift && self.selection.is_some();
        if extends {
            self.selection.iter_mut().for_each(|s| s.extend(place));
        } else if event.click_count > 1 {
            self.select(place, event.click_count);
        } else {
            self.selection = None;
        }
        let selects = extends || event.click_count > 1;
        self.press = Some(Press { hit, start: at, now: at, place, selects });
        cx.notify();
    }

    fn select(&mut self, place: Place, clicks: usize) {
        let row = self.written.iter().find(|(number, _)| *number == place.0);
        let Some((_, row)) = row else { return };
        self.selection = Some(Selection::new(place, clicks, &row.plain(false).text));
    }

    fn moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.dragged(event, window, cx) {
            return;
        }
        let Some(press) = &mut self.press else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            // It was let go outside the window.
            press.selects = true;
            return self.released(window, cx);
        }
        press.now = event.position;
        let (far, place) = (press.now - press.start, press.place);
        if !press.selects && (far.x.abs() > DRAG || far.y.abs() > DRAG) {
            press.selects = true;
            self.select(place, 1);
        }
        if self.press.as_ref().is_some_and(|press| press.selects) {
            self.stretch(cx);
            self.scroll_at_edges(cx);
        }
    }

    /// Selects up to where the mouse is.
    fn stretch(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.press.as_ref().map(|press| press.now) else { return };
        let place = place_at(&self.drawn.borrow(), at);
        if let Some((selection, place)) = self.selection.as_mut().zip(place) {
            selection.extend(place);
            cx.notify();
        }
    }

    fn scroll_at_edges(&mut self, cx: &mut Context<Self>) {
        if self._edge.is_some() {
            return;
        }
        self._edge = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(30)).await;
                let more = this.update(cx, |this, cx| {
                    let Some(at) = this.press.as_ref().map(|press| press.now) else { return false };
                    let view = this.scroll.bounds();
                    let past = (at.y - view.top()).min(px(0.)) + (at.y - view.bottom()).max(px(0.));
                    if past == px(0.) {
                        return false;
                    }
                    let mut offset = this.scroll.offset();
                    offset.y -= (past / 2.).clamp(px(-40.), px(40.));
                    offset.y = offset.y.clamp(-this.scroll.max_offset().y, px(0.));
                    this.scroll.set_offset(offset);
                    this.stretch(cx);
                    true
                });
                if !more.unwrap_or(false) {
                    break;
                }
            }
            this.update(cx, |this, _| this._edge = None).ok();
        }));
    }

    fn released(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        self.selection.take_if(|selection| selection.is_empty());
        if self.selection.is_some() {
            match &self.own_focus {
                Some(focus) => focus.focus(window, cx),
                None => self.in_chat(window, cx, |pane, window, cx| {
                    pane.selected_in_card(window, cx);
                }),
            }
        } else if !press.selects {
            match press.hit {
                Some(Hit::Link(url)) => cx.open_url(&url),
                Some(Hit::Mention(name)) => {
                    self.in_chat(window, cx, |pane, _, cx| pane.open_mentioned(name, cx));
                }
                _ => {}
            }
        }
        cx.notify();
    }

    /// Whether there was anything selected.
    pub fn let_go(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.selection.take().is_some()
    }

    pub fn selected_text(&self, cx: &App) -> Option<String> {
        // Then they aren't shown.
        if Hub::global(cx).read(cx).streaming() {
            return None;
        }
        let rows = self.written.iter().map(|(number, row)| (*number, row));
        let text = self.selection.as_ref()?.text(rows, false);
        // The name isn't there to select, and only says something among several.
        let name = self.written.first().map(|(_, row)| {
            let plain = row.plain(false);
            plain.text[plain.name].to_owned()
        });
        let text = match name.and_then(|name| text.strip_prefix(&name).map(str::to_owned)) {
            Some(rest) if !text.contains('\n') => rest.trim().to_owned(),
            _ => text,
        };
        (!text.is_empty()).then_some(text)
    }

    /// Hears about the mouse everywhere, since a drag may leave the popup.
    fn mouse(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (moved, released) = (cx.weak_entity(), cx.weak_entity());
        let listen = move |_, _, window: &mut Window, _: &mut App| {
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    moved.update(cx, |card, cx| card.moved(event, window, cx)).ok();
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    released
                        .update(cx, |card, cx| {
                            if let Some(grab) = card.grab.take() {
                                if grab.moving && grab.outside {
                                    cx.emit(CardEvent::Leave(event.position - grab.held));
                                }
                                cx.notify();
                            }
                            card.released(window, cx);
                        })
                        .ok();
                }
            });
        };
        gpui::canvas(|_, _, _| (), listen).absolute().size(px(0.))
    }

    fn act(&mut self, action: ModAction, label: String, cx: &mut Context<Self>) {
        let (channel, id) = self.channel.read_with(cx, |c, _| (c.login.clone(), c.id.clone()));
        Hub::global(cx).update(cx, |hub, _| hub.moderate(&channel, id, action, label));
        self.confirm_ban = false;
        self.read_logs(LOGGED, cx);
        cx.notify();
    }

    fn write_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let note = Hub::global(cx).read(cx).note(&self.user.id).unwrap_or_default().to_owned();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Only you can see this")
                .validate(|text, _| text.chars().count() <= MAX_NOTE)
                .default_value(note)
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => {
                this.save_note(cx);
                this.focus_chat(window, cx);
            }
            InputEvent::Blur => this.save_note(cx),
            _ => {}
        });
        self.noting = Some((input, events));
        cx.notify();
    }

    /// Also when the popup goes away, so that nothing written is lost.
    fn save_note(&mut self, cx: &mut App) {
        let Some((input, _)) = self.noting.take() else { return };
        let text = input.read(cx).value();
        Hub::global(cx).update(cx, |hub, cx| hub.set_note(&self.user, &text, cx));
    }

    fn focus_chat(&self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.own_focus {
            Some(focus) => focus.focus(window, cx),
            None => {
                self.pane.update(cx, |pane, cx| pane.focus(window, cx)).ok();
            }
        }
        cx.notify();
    }

    /// The user's own note about them, for nobody else.
    fn note(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = ui::palette(cx);
        let hub = Hub::global(cx).read(cx);
        // Not even that there is one is for viewers to see.
        if hub.streaming() || self.user.id.is_empty() {
            return None;
        }
        let note = hub.note(&self.user.id)?.to_owned();
        if let Some((input, _)) = &self.noting {
            let line = div()
                .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                    this.noting = None;
                    this.focus_chat(window, cx);
                    cx.stop_propagation();
                }))
                .child(Input::new(input).small());
            return Some(line.into_any_element());
        }
        let empty = note.is_empty();
        let line = div()
            .id("card-note")
            .debug_selector(|| "card-note".into())
            .flex()
            .gap(px(8.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(6.))
            .cursor_pointer()
            .text_size(px(12.5))
            .when(!empty, |d| d.bg(p.raised))
            .when(empty, |d| d.text_color(p.dim))
            .hover(|s| s.bg(p.raised))
            .child(ui::icon("sticky-note", p.dim))
            .child(div().flex_1().min_w(px(0.)).child(if empty {
                "Add a private note".to_owned()
            } else {
                note
            }))
            .on_click(cx.listener(|this, _, window, cx| this.write_note(window, cx)));
        Some(line.into_any_element())
    }

    /// To time them out, and to ban them.
    fn actions(
        &self,
        cx: &mut Context<Self>,
    ) -> (impl IntoElement + use<>, impl IntoElement + use<>) {
        let p = ui::palette(cx);
        let settings = Hub::global(cx).read(cx).settings.moderation.clone();
        let (id, name) = (self.user.id.clone(), self.user.name.clone());
        let timeouts = settings.timeouts.into_iter().enumerate().map(|(ix, seconds)| {
            let (id, name) = (id.clone(), name.clone());
            ui::button(("timeout", ix), human(seconds), Look::Plain, &p).on_click(cx.listener(
                move |this, _, _, cx| {
                    let label = format!("Timed out {name} for {}", human(seconds));
                    let (user_id, reason) = (id.clone(), String::new());
                    this.act(ModAction::Timeout { user_id, seconds, reason }, label, cx);
                },
            ))
        });
        let timeouts: Vec<_> = timeouts.collect();
        let ban = {
            let (id, name) = (id.clone(), name.clone());
            let ask = settings.confirm_bans && !self.confirm_ban;
            let label = if self.confirm_ban { "Really ban?" } else { "Ban" };
            ui::button("ban", label, Look::Danger, &p).on_click(cx.listener(
                move |this, _, _, cx| {
                    if ask {
                        this.confirm_ban = true;
                        cx.notify();
                        return;
                    }
                    let action = ModAction::Ban { user_id: id.clone(), reason: String::new() };
                    this.act(action, format!("Banned {name}"), cx);
                },
            ))
        };
        let unban = ui::button("unban", "Unban", Look::Plain, &p).on_click(cx.listener(
            move |this, _, _, cx| {
                let action = ModAction::Unban { user_id: id.clone() };
                this.act(action, format!("Unbanned {name}"), cx);
            },
        ));
        let timeouts = div()
            .debug_selector(|| "card-mod".into())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(5.))
            .child(div().pr(px(4.)).text_size(px(12.)).text_color(p.dim).child("Time out"))
            .children(timeouts);
        (timeouts, div().flex().gap(px(5.)).child(ban).child(unban))
    }

    fn picture(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let color = self.color.map_or(p.dim, |color| readable(color, &p));
        let letter = self.user.name.chars().next().unwrap_or('?').to_uppercase().to_string();
        div()
            .flex_none()
            .size(px(PICTURE))
            .rounded_full()
            .bg(p.raised)
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match self.picture.clone() {
                Some(image) => d.child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let round = px(PICTURE / 2.).into();
                            window.paint_image(bounds, bounds, round, image, 0, false).ok();
                        },
                    )
                    .size_full(),
                ),
                None => d
                    .text_size(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(color)
                    .child(letter),
            })
    }

    /// Their name, badges, and what Twitch knows.
    fn about(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let color = self.color.map_or(p.text, |color| readable(color, &p));
        let images = Hub::global(cx).read(cx).images.clone();
        let art = self.channel.read(cx).badges.clone();
        let badges = self.badges.iter().filter_map(|b| art.get(b).cloned()).enumerate();
        let badges = badges.map(|(ix, art)| {
            let (images, title) = (images.clone(), art.title.clone());
            div()
                .id(("card-badge", ix))
                .flex_none()
                .size(px(18.))
                .tooltip(move |window, cx| ui::tip(title.clone().into(), window, cx))
                .child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let height = f32::from(bounds.size.height) * window.scale_factor();
                            let picture = images.borrow_mut().badge(&art, height.ceil() as u32);
                            if let Some(picture) = picture {
                                let image = picture.image.clone();
                                let round = px(2.).into();
                                window.paint_image(bounds, bounds, round, image, 0, false).ok();
                            }
                        },
                    )
                    .size_full(),
                )
        });
        let badges: Vec<_> = badges.collect();
        let now = chat_core::now_ms();
        let day = |ms| local(ms, "%-d %b %Y");
        let made = self.person.as_ref().and_then(|person| person.created_ms).map(|at| {
            let young = now - at < NEW_ACCOUNT_DAYS * DAY_MS;
            div()
                .when(young, |d| d.text_color(p.warning).font_weight(FontWeight::BOLD))
                .child(format!("Joined {}, {} ago", day(at), age(now - at)))
        });
        let follows = self.person.as_ref().and_then(|person| person.follows).map(|at| match at {
            Some(at) => format!("Follows since {}", day(at)),
            None => "Doesn't follow this channel".into(),
        });
        let name = self.user.name.clone();
        let other = !name.eq_ignore_ascii_case(&self.user.login);
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .text_size(px(12.))
            .text_color(p.dim)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color)
                            .child(name),
                    )
                    .children(badges),
            )
            .when(other, |d| d.child(self.user.login.clone()))
            .children(made)
            .children(follows)
    }

    /// Writing to them.
    fn contact(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let can_whisper = Hub::global(cx).read(cx).account().is_some_and(|a| a.can(WHISPERS));
        let write = |id: &'static str, label: &'static str, whisper: bool| {
            ui::button(id, label, Look::Plain, &p).debug_selector(move || id.into()).on_click(
                cx.listener(move |this, _, window, cx| {
                    let user = this.user.clone();
                    this.in_chat(window, cx, move |pane, window, cx| {
                        pane.write_to(&user, whisper, window, cx);
                    });
                }),
            )
        };
        div()
            .flex()
            .gap(px(5.))
            .child(write("card-mention", "Mention", false))
            .when(can_whisper, |d| d.child(write("card-whisper", "Whisper", true)))
    }

    fn messages(&self, cx: &Context<Self>) -> Vec<RowElement> {
        let images = Hub::global(cx).read(cx).images.clone();
        let style = Rc::new(self.channel.read(cx).style.for_one_person());
        let events = Rc::new(Events { card: cx.weak_entity(), drawn: self.drawn.clone() });
        let row = |(number, row): &(u64, Rc<Row>)| RowElement {
            row: row.clone(),
            style: style.clone(),
            images: images.clone(),
            events: events.clone(),
            number: *number,
            targeted: false,
            hovered: false,
            selected: self.selection.as_ref().and_then(|s| s.part(*number)),
        };
        self.written.iter().map(row).collect()
    }
}

impl Render for UserCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.drawn.borrow_mut().clear();
        let p = ui::palette(cx);
        let hub = Hub::global(cx);
        let (login, room) = (self.user.login.clone(), self.channel.read(cx).login.clone());
        let logging = hub.read(cx).settings.logs_channel(&room);
        let (hides, streaming) = (hub.read(cx).hides(&login), hub.read(cx).streaming());
        let signed_in = hub.read(cx).account().is_some();
        let me = hub.read(cx).account().is_some_and(|a| a.login == login);
        // Nobody can time out or ban the streamer.
        let can_moderate =
            hub.read(cx).can_moderate(&room) && !self.user.id.is_empty() && !me && login != room;
        let stat = |value: u64, label: &'static str| {
            div()
                .flex_1()
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .when(value == 0, |d| d.text_color(p.dim))
                        .child(value.to_string()),
                )
                .child(div().text_size(px(11.)).text_color(p.dim).child(label))
        };
        let body = match &self.loaded {
            _ if streaming => ui::empty(
                "Hidden while you stream",
                "Streamer mode keeps their messages off the screen.",
                &p,
            ),
            None => ui::empty("Loading…", "", &p),
            Some((stats, _)) => {
                let messages = self.messages(cx);
                let logged = stats.first_seen_ms.map(|since| {
                    let since = local(since, "%-d %b %Y");
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex()
                                .child(stat(stats.messages, "messages"))
                                .child(stat(stats.deleted, "removed"))
                                .child(stat(stats.timeouts, "timeouts"))
                                .child(stat(stats.bans, "bans")),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(p.dim)
                                .child(format!("From your own logs since {since}")),
                        )
                });
                let hint = if logging {
                    "Their messages show up here as they write."
                } else {
                    "Chat logs are off for this channel, so only new messages show up."
                };
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(8.))
                    .children(logged)
                    .child(
                        div()
                            .id("history")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            // The rows have a margin of their own.
                            .mx(px(-12.))
                            .when(messages.is_empty(), |d| {
                                d.child(ui::empty("Nothing written yet", hint, &p))
                            })
                            .children(messages),
                    )
                    .into_any_element()
            }
        };
        let alone = self.own_focus.is_some();
        let leaving = self.grab.as_ref().is_some_and(|grab| grab.moving && grab.outside);
        let frame = self.frame.clone();
        let grip = div()
            .debug_selector(|| "card-grip".into())
            .flex()
            .flex_1()
            .min_w(px(0.))
            .gap(px(10.))
            .child(self.picture(cx))
            .child(self.about(cx))
            .when(!alone, |d| {
                d.cursor_grab().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event, _, _| this.grabbed(event)),
                )
            });
        div()
            .relative()
            .occlude()
            .when(!alone, |d| d.child(ui::above(10., false)))
            .flex()
            .flex_col()
            .gap(px(12.))
            .size_full()
            .p(px(12.))
            .bg(p.surface)
            .when(!alone, |d| {
                let edge = if leaving { p.accent } else { p.border };
                d.border_1().border_color(edge).rounded(px(10.)).shadow_lg()
            })
            .child(
                gpui::canvas(move |bounds, _, _| frame.set(bounds), |_, _, _, _| ())
                    .absolute()
                    .inset_0(),
            )
            .children(
                leaving.then(|| {
                    div().text_color(p.accent).child("Let go to give this its own window")
                }),
            )
            .child(
                div().flex().gap(px(10.)).child(grip).child(
                    div()
                        .flex()
                        .flex_none()
                        .when(!me, |d| {
                            let login = login.clone();
                            let tip = if hides {
                                "Show their messages again"
                            } else {
                                "Hide their messages"
                            };
                            d.child(
                                ui::icon_button("hide", "eye-off", tip, &p)
                                    .when(hides, |b| b.bg(p.raised))
                                    .on_click(move |_, _, cx| {
                                        Hub::global(cx)
                                            .update(cx, |hub, cx| hub.hide(&login, !hides, cx));
                                    }),
                            )
                        })
                        .child(
                            ui::icon_button("profile", "external-link", "Open on Twitch", &p)
                                .on_click(move |_, _, cx| {
                                    cx.open_url(&format!("https://www.twitch.tv/{login}"));
                                }),
                        )
                        .when(!alone, |d| {
                            d.child(
                                ui::icon_button(
                                    "card-window",
                                    "window-restore",
                                    "Move to its own window",
                                    &p,
                                )
                                .debug_selector(|| "card-window".into())
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.emit(CardEvent::Leave(this.frame.get().origin));
                                    },
                                )),
                            )
                            .child(
                                ui::icon_button("close-card", "x", "Close", &p)
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(CardEvent::Close))),
                            )
                        }),
                ),
            )
            .when(signed_in && !me, |d| {
                let (timeouts, bans) = can_moderate.then(|| self.actions(cx)).unzip();
                let line = div().flex().justify_between().child(self.contact(cx)).children(bans);
                d.child(line).children(timeouts)
            })
            .children(if me { None } else { self.note(cx) })
            .child(body)
            .child(self.mouse(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_ages() {
        let ages = [0, 1, 6, 59, 60, 729, 731, 3_000].map(|days| age(days * DAY_MS));
        assert_eq!(
            ages,
            [
                "less than a day",
                "1 day",
                "6 days",
                "59 days",
                "2 months",
                "24 months",
                "2 years",
                "8 years"
            ]
        );
    }
}
