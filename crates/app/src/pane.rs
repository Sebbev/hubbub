//! One chat: messages, composer, and everything that floats above them.

use crate::{
    card::{CardEvent, UserCard},
    commands::{BUILT_IN, Who, expand},
    complete::{Suggestion, suggest, suggest_commands},
    hub::{Channel, Hub, HubEvent, SignIn, human, parse_duration},
    keys::{Complete, SHORTCUTS, current, pretty},
    picker::{EmotePicker, PickerEvent},
    row::{Hit, Row, RowElement, RowEvents},
    select::{DRAG, Drawn, Place, Selection, place_at},
    ui::{self, Dragged, Look, What},
    windows::{self, Flight},
};
use chat_core::{
    Command,
    auth::{CHAT_MODES, CLIPS, WHISPERS},
    engine::parse_channel,
    helix::{ChatMode, ModAction, ShowAction},
    logs,
    message::{Kind, User},
    settings::Animation,
};
use gpui::{
    Anchor, AnyElement, AnyWindowHandle, App, AppContext, Bounds, ClipboardItem, Context,
    CursorStyle, DispatchPhase, Entity, EventEmitter, FocusHandle, Focusable, FollowMode,
    FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ListAlignment, ListOffset,
    ListState, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, Render, ScrollEvent, SharedString, StatefulInteractiveElement, Styled, Subscription,
    Task, WeakEntity, Window, anchored, deferred, div, list, prelude::FluentBuilder, px, relative,
};
use gpui_component::{
    Sizable,
    input::{Copy, Escape, Input, InputEvent, InputState, MoveDown, MoveUp},
    switch::Switch,
};
use std::{cell::RefCell, ops::Range, rc::Rc, time::Duration};

/// The mouse button is down on a message.
struct Press {
    row: Rc<Row>,
    hit: Option<Hit>,
    start: Point<Pixels>,
    now: Point<Pixels>,
    place: Place,
    /// Selecting text, so letting go is no click.
    selects: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaneEvent {
    Focused,
    Close,
    PopOut,
    SplitRight,
    /// Back to the main window.
    Dock,
    /// The mouse went down on the name, in a window of its own.
    Grabbed(Point<Pixels>),
}

struct Toast {
    text: SharedString,
    failed: bool,
    can_undo: bool,
    id: u64,
}

/// Scrolling by how far the mouse is from where the middle button went down.
struct Glide {
    from: Point<Pixels>,
    now: Point<Pixels>,
    /// The button is still down, so letting go can end it.
    holding: bool,
}

/// This close to where it began, nothing moves.
const STILL: Pixels = px(12.);

impl Glide {
    /// How far to scroll each time.
    fn step(&self) -> Pixels {
        let far = self.now.y - self.from.y;
        let past = (far.abs() - STILL).max(px(0.)) / 6.;
        past.min(px(80.)) * far.signum()
    }
}

pub struct ChatPane {
    hub: Entity<Hub>,
    pub login: String,
    channel: Entity<Channel>,
    list: ListState,
    seen: (u64, u64),
    style: u64,
    /// Messages received when the user scrolled up, to count what came after.
    left_tail_at: Option<u64>,
    pub input: Entity<InputState>,
    suggestions: Vec<Suggestion>,
    suggestion: usize,
    replacing: Range<usize>,
    reply_to: Option<Rc<Row>>,
    /// The message picked for keyboard actions.
    target: Option<Rc<Row>>,
    confirm_ban: bool,
    target_focus: FocusHandle,
    card: Option<Entity<UserCard>>,
    /// Where the popup was dragged to. The next one opens there too.
    card_at: Option<Point<Pixels>>,
    /// The user popup is dragged outside the window.
    flight: Option<Rc<Flight>>,
    /// The window this is in.
    pub window: AnyWindowHandle,
    menu: Option<(Point<Pixels>, Rc<Row>)>,
    hover: Option<(String, Point<Pixels>)>,
    hovered_row: Option<Rc<Row>>,
    press: Option<Press>,
    glide: Option<Glide>,
    /// Where the last click was. The chat may have moved before the next one.
    clicked: Option<Place>,
    selection: Option<Selection>,
    /// The chat only stands still because text is selected.
    held: bool,
    drawn: Rc<RefCell<Vec<Drawn>>>,
    toast: Option<Toast>,
    toasts: u64,
    options: bool,
    picker: Option<(Entity<EmotePicker>, Subscription)>,
    sent: Vec<String>,
    sent_ix: Option<usize>,
    /// In its own window, so splitting and popping out make no sense.
    alone: bool,
    events: Rc<dyn RowEvents>,
    _subscriptions: Vec<Subscription>,
    _card: Option<Subscription>,
    _edge: Option<Task<()>>,
    _glide: Option<Task<()>>,
}

impl EventEmitter<PaneEvent> for ChatPane {}

impl Focusable for ChatPane {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

struct Events {
    pane: WeakEntity<ChatPane>,
    hub: Entity<Hub>,
    drawn: Rc<RefCell<Vec<Drawn>>>,
}

impl RowEvents for Events {
    fn pressed(&self, row: &Rc<Row>, hit: Option<Hit>, event: &MouseDownEvent, cx: &mut App) {
        self.pane.update(cx, |pane, cx| pane.pressed(row, hit, event, cx)).ok();
    }

    fn drawn(&self, row: &Rc<Row>, number: u64, bounds: Bounds<Pixels>) {
        self.drawn.borrow_mut().push(Drawn { number, row: row.clone(), bounds });
    }

    fn menu(&self, row: &Rc<Row>, at: Point<Pixels>, _: &mut Window, cx: &mut App) {
        self.pane
            .update(cx, |pane, cx| {
                if !row.message.borrow().user.login.is_empty() {
                    pane.menu = Some((at, row.clone()));
                    cx.notify();
                }
            })
            .ok();
    }

    fn hovered(&self, row: &Rc<Row>, hit: Option<Hit>, at: Point<Pixels>, cx: &mut App) {
        self.pane.update(cx, |pane, cx| pane.hovered(row, hit, at, cx)).ok();
    }

    fn animate(&self, cx: &mut App) {
        Hub::animate(&self.hub, cx);
    }
}

impl ChatPane {
    /// `None` if the channel isn't part of the current layout.
    pub fn open(
        login: &str,
        alone: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Entity<Self>> {
        let hub = Hub::global(cx);
        let channel = hub.read(cx).channels.get(login)?.clone();
        let pane = cx.new(|cx| Self::new(login.into(), channel, hub.clone(), alone, window, cx));
        // Popups that got a window of their own go on with this one.
        let cards: Vec<_> = hub.read(cx).cards.iter().filter_map(|(c, _)| c.upgrade()).collect();
        for card in cards {
            if card.read(cx).channel().read(cx).login == login {
                card.update(cx, |card, _| card.belongs_to(pane.downgrade()));
            }
        }
        Some(pane)
    }

    fn new(
        login: String,
        channel: Entity<Channel>,
        hub: Entity<Hub>,
        alone: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let hint = format!("Write in {login}");
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let list = ListState::new(0, ListAlignment::Bottom, px(300.));
        list.set_follow_mode(FollowMode::Tail);
        let subscriptions = vec![
            cx.observe(&channel, |_, _, cx| cx.notify()),
            cx.observe(&hub, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.stop_gliding(cx);
                    this.flight = None;
                }
            }),
            cx.subscribe(&hub, |this, _, event, cx| {
                if let HubEvent::Notice { channel, text, failed, can_undo } = event
                    && *channel == this.login
                {
                    this.show_toast(text.clone(), *failed, *can_undo, cx);
                }
            }),
            cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                InputEvent::Change => this.update_suggestions(false, cx),
                InputEvent::PressEnter { .. } => this.enter(window, cx),
                InputEvent::Focus => cx.emit(PaneEvent::Focused),
                InputEvent::Blur => {
                    this.suggestions.clear();
                    cx.notify();
                }
            }),
        ];
        let drawn = Rc::<RefCell<Vec<Drawn>>>::default();
        let events =
            Rc::new(Events { pane: cx.weak_entity(), hub: hub.clone(), drawn: drawn.clone() });
        Self {
            hub,
            login,
            channel,
            list,
            seen: (0, 0),
            style: 0,
            left_tail_at: None,
            input,
            suggestions: Vec::new(),
            suggestion: 0,
            replacing: 0..0,
            reply_to: None,
            target: None,
            confirm_ban: false,
            target_focus: cx.focus_handle(),
            card: None,
            card_at: None,
            flight: None,
            window: window.window_handle(),
            menu: None,
            hover: None,
            hovered_row: None,
            press: None,
            glide: None,
            clicked: None,
            selection: None,
            held: false,
            drawn,
            toast: None,
            toasts: 0,
            options: false,
            picker: None,
            sent: Vec::new(),
            sent_ix: None,
            alone,
            events,
            _subscriptions: subscriptions,
            _card: None,
            _edge: None,
            _glide: None,
        }
    }

    /// Shortcuts only work while something visible has focus, and there is no
    /// text field when signed out.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        if self.hub.read(cx).account().is_none() {
            self.target_focus.focus(window, cx);
            return;
        }
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Tells the list about everything that happened since it was last drawn.
    fn sync(&mut self, cx: &App) {
        let channel = self.channel.read(cx);
        if channel.style.revision != self.style {
            self.style = channel.style.revision;
            // It may be about to show on stream, or no longer be true.
            self.hover = None;
            self.list.remeasure();
        }
        let (added, dropped, len) = (channel.added, channel.dropped, channel.log.len());
        let (new, gone) = ((added - self.seen.0) as usize, (dropped - self.seen.1) as usize);
        let before = self.list.item_count();
        if new == 0 && gone == 0 {
            return;
        }
        if self.held || self.target.is_some() {
            self.leave_end();
        }
        self.seen = (added, dropped);
        if gone >= before {
            self.list.reset(len);
        } else {
            self.list.splice(before..before, new);
            self.list.splice(0..gone, 0);
        }
    }

    /// At the very end the list knows no other place than the end, and so moves
    /// with it. This makes it stay at what shows now.
    fn leave_end(&self) {
        let at_end = self.list.logical_scroll_top().item_ix >= self.list.item_count();
        if let Some(first) = self.drawn.borrow().first().filter(|_| at_end) {
            self.list.scroll_to(ListOffset {
                item_ix: first.number.saturating_sub(self.seen.1) as usize,
                offset_in_item: self.list.viewport_bounds().top() - first.bounds.top(),
            });
        }
    }

    fn show_toast(&mut self, text: String, failed: bool, can_undo: bool, cx: &mut Context<Self>) {
        self.toasts += 1;
        let id = self.toasts;
        self.toast = Some(Toast { text: text.into(), failed, can_undo, id });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(7)).await;
            this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|t| t.id == id) {
                    this.toast = None;
                    cx.notify();
                }
            })
        })
        .detach();
        cx.notify();
    }

    fn can_moderate(&self, cx: &App) -> bool {
        self.hub.read(cx).can_moderate(&self.login)
    }

    /// Opens what a screenshot needs. See `Workspace::demo`.
    pub fn demo(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.channel.read(cx).log.iter().rev().find(|r| pickable(r)).cloned();
        match (what, last) {
            ("options", _) => self.options = true,
            ("card", Some(row)) => {
                let user = row.message.borrow().user.clone();
                self.open_card(user, cx);
                if let Some(card) = &self.card {
                    card.update(cx, |card, _| card.demo());
                }
            }
            ("target", _) => self.toggle_target(window, cx),
            ("menu", Some(row)) => self.menu = Some((gpui::point(px(200.), px(500.)), row)),
            ("emotes", _) => self.toggle_picker(window, cx),
            ("select", _) => {
                let channel = self.channel.read(cx);
                let newest = channel.dropped + channel.log.len() as u64;
                self.select((newest.saturating_sub(8), 14), 1, cx);
                let to = (newest.saturating_sub(2), 18);
                self.selection.iter_mut().for_each(|s| s.extend(to));
            }
            ("complete", _) => {
                self.input.update(cx, |input, cx| input.replace("hello :kek", window, cx));
            }
            _ => {}
        }
        cx.notify();
    }

    // Mouse

    fn pressed(
        &mut self,
        row: &Rc<Row>,
        hit: Option<Hit>,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let at = event.position;
        let Some(mut place) = place_at(&self.drawn.borrow(), at) else { return };
        let extends = event.modifiers.shift && self.selection.is_some();
        if extends {
            self.selection.iter_mut().for_each(|s| s.extend(place));
        } else if event.click_count > 1 {
            place = self.clicked.unwrap_or(place);
            self.select(place, event.click_count, cx);
        } else {
            self.selection = None;
        }
        self.clicked = Some(place);
        let selects = extends || event.click_count > 1;
        self.press = Some(Press { row: row.clone(), hit, start: at, now: at, place, selects });
        cx.notify();
    }

    /// Starts a selection. The chat stands still, so that the text doesn't move away.
    fn select(&mut self, place: Place, clicks: usize, cx: &mut Context<Self>) {
        let channel = self.channel.read(cx);
        let row = place.0.checked_sub(channel.dropped).and_then(|ix| channel.log.get(ix as usize));
        let Some(plain) = row.map(|row| row.plain(channel.style.hide_removed)) else { return };
        self.selection = Some(Selection::new(place, clicks, &plain.text));
        if self.list.is_following_tail() || self.target.is_some() {
            self.held = true;
            self.list.set_follow_mode(FollowMode::Normal);
        }
        self.left_tail_at.get_or_insert(channel.added);
        (self.target, self.confirm_ban, self.hover) = (None, false, None);
        // Copying takes what was selected last.
        self.collapse_input(cx);
        self.let_go_in_card(cx);
        cx.notify();
    }

    fn collapse_input(&self, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            let end = input.selected_range().end;
            input.set_selected_range(end..end, cx);
        });
    }

    /// Takes the popup along that has its own window already. Back in this one it
    /// is a popup again.
    fn fly(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(flight) = &self.flight else { return };
        if !Bounds::new(Point::default(), window.viewport_size()).contains(&at) {
            return flight.follow(cx);
        }
        flight.take_back(cx);
        let (card, held) = (flight.card.clone(), flight.held);
        card.update(cx, |card, cx| card.moved_in(at, held, cx));
        (self.card, self.card_at) = (Some(card), Some(at - held));
        self.flight = None;
        cx.notify();
    }

    fn moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.flight.is_some() {
            if event.pressed_button == Some(MouseButton::Left) {
                return self.fly(event.position, window, cx);
            }
            // Something else got to know that the button was let go.
            self.flight = None;
        }
        if let Some(glide) = &mut self.glide {
            glide.now = event.position;
        }
        let Some(press) = &mut self.press else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            // It was let go outside the window.
            press.selects = true;
            return self.released(window, cx);
        }
        press.now = event.position;
        let far = press.now - press.start;
        if !press.selects && (far.x.abs() > DRAG || far.y.abs() > DRAG) {
            press.selects = true;
            let place = press.place;
            self.select(place, 1, cx);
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

    /// Scrolls for as long as the mouse is held above or below the chat.
    fn scroll_at_edges(&mut self, cx: &mut Context<Self>) {
        if self._edge.is_some() {
            return;
        }
        self._edge = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(30)).await;
                let more = this.update(cx, |this, cx| {
                    let Some(at) = this.press.as_ref().map(|press| press.now) else { return false };
                    let view = this.list.viewport_bounds();
                    let past = (at.y - view.top()).min(px(0.)) + (at.y - view.bottom()).max(px(0.));
                    if past == px(0.) {
                        return false;
                    }
                    this.leave_end();
                    this.list.scroll_by((past / 2.).clamp(px(-40.), px(40.)));
                    if this.list.is_following_tail() {
                        this.held = true;
                        this.list.set_follow_mode(FollowMode::Normal);
                    }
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
            // Ready to copy, and to write.
            self.focus(window, cx);
        } else if !press.selects {
            self.clicked(&press.row, press.hit, window, cx);
        }
        if self.selection.is_none() && self.target.is_none() {
            self.let_go(cx);
        }
        cx.notify();
    }

    /// Nothing is selected any more, so the chat may move again.
    fn let_go(&mut self, cx: &mut Context<Self>) {
        self.selection = None;
        if std::mem::take(&mut self.held) {
            self.follow(cx);
        }
        cx.notify();
    }

    fn copy_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let in_card = self.card.as_ref().and_then(|card| card.read(cx).selected_text(cx));
        let Some(text) = in_card.or_else(|| self.selected_text(cx)) else { return false };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.show_toast("Copied".into(), false, false, cx);
        true
    }

    fn selected_text(&self, cx: &App) -> Option<String> {
        let selection = self.selection.as_ref()?;
        let channel = self.channel.read(cx);
        let rows = channel.log.iter().enumerate();
        let rows = rows.map(|(ix, row)| (channel.dropped + ix as u64, row));
        let text = selection.text(rows, channel.style.hide_removed);
        (!text.is_empty()).then_some(text)
    }

    /// Whether there was text selected in the popup.
    fn let_go_in_card(&self, cx: &mut Context<Self>) -> bool {
        let Some(card) = &self.card else { return false };
        card.update(cx, |card, cx| card.let_go(cx))
    }

    fn clicked(
        &mut self,
        row: &Rc<Row>,
        hit: Option<Hit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match hit {
            Some(Hit::User | Hit::Note(_)) => {
                let user = row.message.borrow().user.clone();
                self.open_card(user, cx);
            }
            Some(Hit::Mention(name)) => self.open_mentioned(name, cx),
            Some(Hit::Link(url)) => cx.open_url(&url),
            _ if self.can_moderate(cx) && !row.message.borrow().user.id.is_empty() => {
                self.set_target(row.clone(), window, cx);
            }
            _ => {}
        }
    }

    fn hovered(
        &mut self,
        row: &Rc<Row>,
        hit: Option<Hit>,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.press.as_ref().is_some_and(|press| press.selects) {
            return;
        }
        let label = match hit {
            Some(Hit::Emote(label)) => Some(label),
            Some(Hit::Badge(title)) => Some(title),
            Some(Hit::Note(note)) => Some(note),
            Some(Hit::Link(url)) => Some(url),
            _ => None,
        };
        let same_row = self.hovered_row.as_ref().is_some_and(|r| Rc::ptr_eq(r, row));
        if self.hover.as_ref().map(|h| &h.0) != label.as_ref() || !same_row {
            self.hover = label.map(|label| (label, at));
            self.hovered_row = Some(row.clone());
            cx.notify();
        }
    }

    /// Where a message is on the screen, counted from the first one.
    #[cfg(test)]
    pub fn drawn(&self, number: u64) -> Bounds<Pixels> {
        let drawn = self.drawn.borrow();
        drawn.iter().find(|d| d.number == number).expect("on the screen").bounds
    }

    #[cfg(test)]
    pub fn hover_text(&self) -> Option<String> {
        self.hover.as_ref().map(|(text, _)| text.clone())
    }

    #[cfg(test)]
    pub fn stands_still(&self) -> bool {
        !self.list.is_following_tail()
    }

    #[cfg(test)]
    pub fn first_drawn(&self) -> u64 {
        self.drawn.borrow().iter().map(|drawn| drawn.number).min().unwrap()
    }

    #[cfg(test)]
    pub fn user_card(&self) -> Option<&Entity<UserCard>> {
        self.card.as_ref()
    }

    pub fn open_mentioned(&mut self, name: String, cx: &mut Context<Self>) {
        let login = name.to_lowercase();
        let known = self.channel.read(cx).people.get(&login).cloned();
        self.open_card(known.unwrap_or(User { id: String::new(), login, name }), cx);
    }

    /// Text in the popup was selected, and that is what copying takes now.
    pub fn selected_in_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.let_go(cx);
        self.collapse_input(cx);
        self.focus(window, cx);
    }

    pub fn open_card(&mut self, user: User, cx: &mut Context<Self>) {
        let (pane, channel) = (cx.weak_entity(), self.channel.clone());
        let card = cx.new(|cx| UserCard::new(user, channel, pane, cx));
        self._card = Some(cx.subscribe(&card, |this, card, event, cx| {
            match event {
                CardEvent::Moved(to) => this.card_at = Some(*to),
                CardEvent::Close => this.card = None,
                CardEvent::Leave(at) => {
                    (this.card, this.card_at) = (None, None);
                    windows::open_card(card, this.window, *at, None, cx);
                }
                CardEvent::Carry(held) => {
                    this.card = None;
                    let at = this.card_at.take().unwrap_or_default();
                    let flight = Flight::new(card.clone(), *held);
                    this.flight = Some(flight.clone());
                    windows::open_card(card, this.window, at, Some(flight), cx);
                }
            }
            cx.notify();
        }));
        self.card = Some(card);
        cx.notify();
    }

    // Keyboard moderation

    fn set_target(&mut self, row: Rc<Row>, window: &mut Window, cx: &mut Context<Self>) {
        // Only pausing would end at the next frame when the newest message shows.
        self.list.set_follow_mode(FollowMode::Normal);
        self.left_tail_at.get_or_insert(self.channel.read(cx).added);
        self.confirm_ban = false;
        self.target = Some(row);
        self.selection = None;
        self.target_focus.focus(window, cx);
        cx.notify();
    }

    /// Picks the newest message, or lets go of the current one.
    pub fn toggle_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.target.is_some() {
            return self.release_target(window, cx);
        }
        self.sync(cx);
        let newest = self.channel.read(cx).log.iter().rev().find(|r| pickable(r)).cloned();
        if let Some(row) = newest {
            self.set_target(row, window, cx);
        }
    }

    fn release_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.target = None;
        self.confirm_ban = false;
        self.follow(cx);
        self.focus(window, cx);
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        self.left_tail_at = None;
        self.held = false;
        self.list.set_follow_mode(FollowMode::Tail);
        self.list.scroll_to_end();
        cx.notify();
    }

    fn move_target(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.target.clone() else { return };
        let channel = self.channel.read(cx);
        let Some(mut ix) = channel.log.iter().position(|r| Rc::ptr_eq(r, &target)) else {
            // It scrolled out of memory.
            return self.release_target(window, cx);
        };
        while let Some(next) = ix.checked_add_signed(by) {
            let Some(row) = channel.log.get(next).cloned() else { break };
            ix = next;
            if pickable(&row) {
                self.sync(cx);
                self.list.scroll_to_reveal_item(ix);
                self.set_target(row, window, cx);
                break;
            }
        }
    }

    fn target_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && self.stop_gliding(cx) {
            return;
        }
        if self.target.is_none() && event.keystroke.key == "escape" && self.let_go_in_card(cx) {
            return;
        }
        if self.target.is_none() && event.keystroke.key == "escape" && self.selection.is_some() {
            return self.let_go(cx);
        }
        let Some(target) = self.target.clone() else { return };
        let modifiers = event.keystroke.modifiers;
        if modifiers.platform || modifiers.control || modifiers.alt {
            return;
        }
        cx.stop_propagation();
        let key = event.keystroke.key.as_str();
        if self.confirm_ban {
            self.confirm_ban = false;
            if matches!(key, "enter" | "b" | "y") {
                self.ban(&target, cx);
            }
            cx.notify();
            return;
        }
        match key {
            "up" | "k" => self.move_target(-1, window, cx),
            "down" | "j" => self.move_target(1, window, cx),
            "escape" => self.release_target(window, cx),
            "r" => {
                self.reply(target, window, cx);
            }
            "c" => self.copy(&target, cx),
            "u" => {
                let user = target.message.borrow().user.clone();
                self.open_card(user, cx);
            }
            // Holding a key down must not punish anyone twice.
            _ if event.is_held => {}
            "z" => self.undo(cx),
            "d" | "b" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"
                if !self.can_moderate(cx) =>
            {
                let why = self.hub.read(cx).no_moderating();
                self.show_toast(why.into(), true, false, cx);
            }
            "d" => self.delete(&target, cx),
            "b" if self.hub.read(cx).settings.moderation.confirm_bans => {
                self.confirm_ban = true;
                cx.notify();
            }
            "b" => self.ban(&target, cx),
            digit => {
                let presets = &self.hub.read(cx).settings.moderation.timeouts;
                let ix = digit.parse::<usize>().ok().and_then(|d| d.checked_sub(1));
                if let Some(seconds) = ix.and_then(|ix| presets.get(ix)).copied() {
                    let user = target.message.borrow().user.clone();
                    self.timeout(user, seconds, String::new(), cx);
                }
            }
        }
    }

    fn moderate(&self, action: ModAction, label: String, cx: &mut Context<Self>) {
        let login = self.login.clone();
        self.hub.update(cx, |hub, _| hub.moderate(&login, None, action, label));
    }

    fn timeout(&self, user: User, seconds: u32, reason: String, cx: &mut Context<Self>) {
        let label = format!("Timed out {} for {}", user.name, human(seconds));
        self.moderate(ModAction::Timeout { user_id: user.id, seconds, reason }, label, cx);
    }

    fn ban(&self, row: &Row, cx: &mut Context<Self>) {
        let user = row.message.borrow().user.clone();
        let action = ModAction::Ban { user_id: user.id, reason: String::new() };
        self.moderate(action, format!("Banned {}", user.name), cx);
    }

    fn delete(&self, row: &Row, cx: &mut Context<Self>) {
        let message = row.message.borrow();
        let action = ModAction::Delete { message_id: message.id.clone() };
        self.moderate(action, format!("Removed a message from {}", message.user.name), cx);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if !self.hub.update(cx, |hub, cx| hub.undo_last(cx)) {
            self.show_toast("Nothing to undo".into(), false, false, cx);
        }
    }

    fn copy(&mut self, row: &Row, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(row.message.borrow().text.clone()));
        self.show_toast("Copied".into(), false, false, cx);
    }

    fn reply(&mut self, row: Rc<Row>, window: &mut Window, cx: &mut Context<Self>) {
        self.release_target(window, cx);
        self.reply_to = Some(row);
        cx.notify();
    }

    // Writing

    fn update_suggestions(&mut self, asked: bool, cx: &mut Context<Self>) {
        let input = self.input.read(cx);
        let (text, cursor) = (input.value(), input.cursor());
        let (hub, channel) = (self.hub.read(cx), self.channel.read(cx));
        let me = hub.account().map_or("", |a| a.login.as_str());
        let emotes = channel.emotes.iter().filter(|e| e.works_for(me));
        let emotes = emotes.chain(&channel.follower_emotes).chain(&hub.user_emotes);
        let allowed = |who| match who {
            Who::Anyone => true,
            Who::Moderator => hub.can_moderate(&self.login),
            Who::Streamer => hub.runs_show(&self.login),
        };
        let found = suggest_commands(&text, cursor, allowed, &hub.settings.commands)
            .or_else(|| suggest(&text, cursor, asked, emotes, channel.people.values()));
        let (replacing, suggestions) = found.unwrap_or_default();
        self.replacing = replacing;
        self.suggestions = suggestions;
        self.suggestion = 0;
        cx.notify();
    }

    fn complete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.suggestions.is_empty() {
            self.update_suggestions(true, cx);
            if self.suggestions.len() != 1 {
                return;
            }
        }
        self.accept(self.suggestion, window, cx);
    }

    fn accept(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(suggestion) = self.suggestions.get(ix).cloned() else { return };
        let range = self.replacing.clone();
        self.suggestions.clear();
        self.input.update(cx, |input, cx| {
            input.set_selected_range(range, cx);
            input.replace(suggestion.insert(), window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    /// Opens the emote picker, or closes it.
    pub fn toggle_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.take().is_some() {
            self.focus(window, cx);
        } else if self.hub.read(cx).account().is_none() {
            self.show_toast("Sign in to chat".into(), true, false, cx);
        } else {
            self.target = None;
            self.suggestions.clear();
            let (hub, channel) = (self.hub.clone(), self.channel.clone());
            let picker = cx.new(|cx| EmotePicker::new(hub, channel, window, cx));
            let events = cx.subscribe_in(&picker, window, |this, _, event, window, cx| {
                match event {
                    PickerEvent::Picked { name, done } => {
                        this.insert_emote(name, window, cx);
                        if *done {
                            this.picker = None;
                        }
                    }
                    PickerEvent::Close => {
                        this.picker = None;
                        this.focus(window, cx);
                    }
                }
                cx.notify();
            });
            self.picker = Some((picker, events));
        }
        cx.notify();
    }

    /// Starts a message to someone, keeping what was already written.
    pub fn write_to(
        &mut self,
        user: &User,
        whisper: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if whisper {
            self.input.update(cx, |input, cx| {
                let text = format!("/w {} {}", user.login, input.value());
                let end = text.len();
                input.set_value(text, window, cx);
                input.set_selected_range(end..end, cx);
                input.focus(window, cx);
            });
        } else {
            self.insert_emote(&format!("@{}", user.name), window, cx);
        }
        self.suggestions.clear();
        cx.notify();
    }

    fn insert_emote(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            // Emotes only work with space around them.
            let value = input.value();
            let before = value.get(..input.cursor()).and_then(|text| text.chars().next_back());
            let space = if before.is_some_and(|c| !c.is_whitespace()) { " " } else { "" };
            input.replace(format!("{space}{name} "), window, cx);
            input.focus(window, cx);
        });
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.suggestions.is_empty() {
            return self.accept(self.suggestion, window, cx);
        }
        let text = self.input.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        if self.hub.read(cx).account().is_none() {
            return self.show_toast("Sign in to chat".into(), true, false, cx);
        }
        let typed = text;
        let hub = self.hub.read(cx);
        let me = hub.account().map(|a| a.login.clone()).unwrap_or_default();
        let text = match expand(&typed, &hub.settings.commands, &self.login, &me) {
            Ok(text) => text,
            Err(problem) => return self.show_toast(problem, true, false, cx),
        };
        if text.chars().count() > 500 {
            let text = format!("Too long: {} of 500 characters", text.chars().count());
            return self.show_toast(text, true, false, cx);
        }
        if text.starts_with('/') && !text.starts_with("/me ") {
            if let Err(problem) = self.slash(&text, cx) {
                return self.show_toast(problem, true, false, cx);
            }
        } else {
            let reply_to = self.reply_to.take().map(|r| r.message.borrow().id.clone());
            let login = self.login.clone();
            self.hub.update(cx, |hub, cx| hub.say(&login, text, reply_to, cx));
        }
        self.picker = None;
        self.sent.push(typed);
        self.sent_ix = None;
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.suggestions.clear();
        self.follow(cx);
    }

    fn slash(&mut self, text: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let mut words = text.split_whitespace();
        let command = words.next().unwrap_or_default().to_lowercase();
        let command = command.as_str();
        let Some(known) = BUILT_IN.iter().find(|b| Some(b.name) == command.strip_prefix('/'))
        else {
            return Err(format!("Unknown command {command}. Write / to see them all"));
        };
        match known.who {
            Who::Moderator if !self.can_moderate(cx) => {
                return Err(self.hub.read(cx).no_moderating().into());
            }
            Who::Streamer if !self.hub.read(cx).runs_show(&self.login) => {
                let mine = self.hub.read(cx).account().is_some_and(|a| a.login == self.login);
                return Err(if mine {
                    "Turn on streamer tools in Settings, Account first".into()
                } else {
                    format!("{command} only works in your own chat")
                });
            }
            _ => {}
        }
        let first = words.clone().next();
        match command {
            "/clip" => {
                self.may(CLIPS, cx)?;
                self.hub.read(cx).command(Command::Clip(self.login.clone()));
                return Ok(());
            }
            "/uptime" => {
                self.hub.read(cx).command(Command::Uptime(self.login.clone()));
                return Ok(());
            }
            "/commercial" => {
                let seconds = first.map_or(Some(30), parse_duration);
                let seconds = seconds.filter(|s| (30..=180).contains(s));
                let seconds = seconds.ok_or("An ad break can be 30s to 3m")?;
                return self.show(ShowAction::Ad(seconds), cx);
            }
            "/raid" | "/shoutout" => {
                let to = first.and_then(parse_channel);
                let to = to.ok_or_else(|| format!("Write {command} {}", known.usage))?;
                let raid = command == "/raid";
                let action = if raid { ShowAction::Raid(to) } else { ShowAction::Shoutout(to) };
                return self.show(action, cx);
            }
            "/unraid" => return self.show(ShowAction::CancelRaid, cx),
            "/w" | "/r" => {
                self.may(WHISPERS, cx)?;
                let to = if command == "/w" {
                    words.next().map(|n| n.trim_start_matches('@').to_lowercase())
                } else {
                    let last = self.hub.read(cx).whispered.clone();
                    Some(last.ok_or("Nobody has whispered to you since Hubbub started")?)
                };
                let text = words.collect::<Vec<_>>().join(" ");
                let to = to.filter(|_| !text.is_empty());
                let to = to.ok_or_else(|| format!("Write {command} {}", known.usage))?;
                let channel = self.login.clone();
                self.hub.read(cx).command(Command::Whisper { channel, to, text });
                return Ok(());
            }
            "/slow" => {
                let seconds = first.map_or(Some(30), parse_duration);
                let seconds = seconds.filter(|s| (3..=120).contains(s));
                let seconds = seconds.ok_or("Slow mode can be 3s to 2m")?;
                let label = format!("Slow mode: one message every {}", human(seconds));
                return self.chat_mode(ChatMode::Slow(Some(seconds)), label, cx);
            }
            "/followers" => {
                // Like on Twitch, a bare number is minutes.
                let bare = first.and_then(|w| w.parse::<u32>().ok());
                let minutes = match (bare, first) {
                    (Some(minutes), _) => Some(minutes),
                    (_, Some(word)) => parse_duration(word).map(|s| s.div_ceil(60)),
                    _ => Some(0),
                };
                let minutes = minutes.filter(|m| *m <= 129_600);
                let minutes = minutes.ok_or("Write the length like 10m, 1h or 2d")?;
                let label = match minutes {
                    0 => "Only followers can write".into(),
                    m => format!("Only followers of at least {} can write", human(m * 60)),
                };
                return self.chat_mode(ChatMode::Followers(Some(minutes)), label, cx);
            }
            _ => {}
        }
        let mode = match command {
            "/slowoff" => Some((ChatMode::Slow(None), "Slow mode is off")),
            "/followersoff" => Some((ChatMode::Followers(None), "Followers-only is off")),
            "/subscribers" => Some((ChatMode::Subscribers(true), "Only subscribers can write")),
            "/subscribersoff" => Some((ChatMode::Subscribers(false), "Subscribers-only is off")),
            "/emoteonly" => Some((ChatMode::Emotes(true), "Only emotes are allowed")),
            "/emoteonlyoff" => Some((ChatMode::Emotes(false), "Emote-only is off")),
            "/uniquechat" => Some((ChatMode::Unique(true), "Messages can't repeat earlier ones")),
            "/uniquechatoff" => Some((ChatMode::Unique(false), "Messages may repeat again")),
            _ => None,
        };
        if let Some((mode, label)) = mode {
            return self.chat_mode(mode, label.into(), cx);
        }
        let name = words.next().ok_or_else(|| format!("Write {command} followed by a name"))?;
        let login = name.trim_start_matches('@').to_lowercase();
        if matches!(command, "/hide" | "/unhide") {
            self.hide(&login, command == "/hide", cx);
            return Ok(());
        }
        let user = self.find_user(&login, cx);
        if command == "/user" {
            let user = user.unwrap_or(User { id: String::new(), name: login.clone(), login });
            self.open_card(user, cx);
            return Ok(());
        }
        let user =
            user.ok_or_else(|| format!("{login} hasn't written here while you were here"))?;
        let rest: Vec<_> = words.collect();
        match command {
            "/timeout" => {
                let seconds = rest.first().map_or(Some(600), |d| parse_duration(d));
                let seconds = seconds.ok_or("Write the length like 30s, 10m, 1h or 2d")?;
                let reason = rest.iter().skip(1).copied().collect::<Vec<_>>().join(" ");
                self.timeout(user, seconds, reason, cx);
            }
            "/ban" => {
                let action = ModAction::Ban { user_id: user.id, reason: rest.join(" ") };
                self.moderate(action, format!("Banned {}", user.name), cx);
            }
            _ => {
                let action = ModAction::Unban { user_id: user.id };
                self.moderate(action, format!("Unbanned {}", user.name), cx);
            }
        }
        Ok(())
    }

    /// Those who signed in with an older Hubbub haven't allowed everything.
    fn show(&self, action: ShowAction, cx: &App) -> Result<(), String> {
        self.hub.read(cx).command(Command::Show(action));
        Ok(())
    }

    fn may(&self, scope: &str, cx: &App) -> Result<(), String> {
        match self.hub.read(cx).account() {
            Some(account) if account.can(scope) => Ok(()),
            _ => Err("This needs one more permission. Sign in again in Settings, Account".into()),
        }
    }

    fn chat_mode(
        &self,
        mode: ChatMode,
        label: String,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.may(CHAT_MODES, cx)?;
        self.moderate(ModAction::Mode(mode), label, cx);
        Ok(())
    }

    fn hide(&mut self, login: &str, on: bool, cx: &mut Context<Self>) {
        if self.hub.read(cx).account().is_some_and(|a| a.login == login) {
            return self.show_toast("You can't hide yourself".into(), true, false, cx);
        }
        self.hub.update(cx, |hub, cx| hub.hide(login, on, cx));
        let text = if on {
            format!("Hiding {login}. Settings, Hidden brings them back")
        } else {
            format!("Showing {login} again")
        };
        self.show_toast(text, false, false, cx);
    }

    /// Someone seen since start, or else in the logs.
    fn find_user(&self, login: &str, cx: &App) -> Option<User> {
        if let Some(user) = self.channel.read(cx).people.get(login) {
            return Some(user.clone());
        }
        let query = logs::Query {
            channel: Some(self.login.clone()),
            user: Some(login.into()),
            limit: 1,
            ..Default::default()
        };
        let entry = logs::search(&self.hub.read(cx).paths.logs, &query).ok()?.pop()?;
        Some(User { id: entry.user_id, login: entry.login, name: entry.name })
    }

    /// Arrow keys: walk the suggestions, or bring back earlier messages.
    fn arrow(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let count = self.suggestions.len();
        if count > 0 {
            self.suggestion = (self.suggestion + if up { count - 1 } else { 1 }) % count;
            cx.notify();
            return;
        }
        let ix = match (self.sent_ix, up) {
            (None, true) => self.sent.len().checked_sub(1),
            (Some(ix), true) => Some(ix.saturating_sub(1)),
            (Some(ix), false) => Some(ix + 1).filter(|ix| *ix < self.sent.len()),
            (None, false) => return,
        };
        self.sent_ix = ix;
        let text = ix.map(|ix| self.sent[ix].clone()).unwrap_or_default();
        self.input.update(cx, |input, cx| {
            let end = text.len();
            input.set_value(text, window, cx);
            input.set_selected_range(end..end, cx);
        });
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stop_gliding(cx) {
            // The rest stays.
        } else if !self.suggestions.is_empty() {
            self.suggestions.clear();
        } else if self.picker.take().is_some() {
            // Only the picker closes.
        } else if self.let_go_in_card(cx) {
            // The popup stays.
        } else if self.selection.is_some() {
            self.let_go(cx);
        } else if self.reply_to.take().is_none() && self.card.take().is_none() {
            self.follow(cx);
        }
        self.focus(window, cx);
        cx.notify();
    }

    // Drawing

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let hub = self.hub.read(cx);
        let muted = hub.settings.channel(&self.login).muted;
        let dragged = Dragged::new(What::Chat(cx.entity_id()), self.login.clone().into());
        let grab = format!("grab-{}", self.login);
        let status = match (hub.connected, self.channel.read(cx).id.is_some()) {
            (false, _) => Some("Connecting…"),
            (true, false) => Some("Joining…"),
            _ => None,
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .h(px(34.))
            .pl(px(12.))
            .pr(px(4.))
            .border_b_1()
            .border_color(p.border)
            .child(
                // Without the buttons, or a slightly shaky click on one would drag.
                div()
                    .id("grab")
                    .debug_selector(move || grab)
                    .flex()
                    .flex_1()
                    .h_full()
                    .min_w(px(0.))
                    .items_center()
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.login.clone()),
                    )
                    .when(muted, |d| d.child(div().pl(px(6.)).child(ui::icon("bell-off", p.dim))))
                    .children(
                        status.map(|s| {
                            div().pl(px(8.)).text_size(px(12.)).text_color(p.dim).child(s)
                        }),
                    )
                    .map(|d| match self.alone {
                        false => d.on_drag(dragged, Dragged::show),
                        true => d.cursor_grab().on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, event: &MouseDownEvent, _, cx| {
                                cx.emit(PaneEvent::Grabbed(event.position));
                            }),
                        ),
                    }),
            )
            .child(self.watch_button(cx))
            .child(ui::icon_button("options", "ellipsis", "Channel options", &p).on_click(
                cx.listener(|this, _, _, cx| {
                    this.options = !this.options;
                    cx.notify();
                }),
            ))
            .when(self.alone, |d| {
                d.child(
                    ui::icon_button("dock", "log-in", "Move back to the main window", &p)
                        .debug_selector(|| "dock".into())
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::Dock))),
                )
            })
            .when(!self.alone, |d| {
                d.child(
                    ui::icon_button("split", "columns-2", "Split right", &p)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::SplitRight))),
                )
                .child(
                    ui::icon_button("pop-out", "external-link", "Move to its own window", &p)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::PopOut))),
                )
                .child(
                    ui::icon_button("close", "x", "Close chat", &p)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::Close))),
                )
            })
    }

    fn watch_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let player = &self.hub.read(cx).player;
        let watching = player.channel.as_ref() == Some(&self.login);
        let tip = match watching {
            true if player.docked => "Close the stream",
            true => "Show the player",
            false => "Watch the stream",
        };
        ui::icon_button("watch", "tv", tip, &p)
            .when(watching, |b| b.bg(p.raised))
            .on_click(cx.listener(|this, _, _, cx| this.watch(cx)))
    }

    pub fn watch(&mut self, cx: &mut Context<Self>) {
        let login = self.login.clone();
        cx.emit(PaneEvent::Focused);
        self.hub.update(cx, |hub, cx| hub.watch(&login, cx));
    }

    fn options(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let hub = self.hub.read(cx);
        let own = hub.settings.channel(&self.login);
        let logging = hub.settings.logs_channel(&self.login);
        let size = own.font_size.unwrap_or(hub.settings.appearance.font_size);
        let edit = {
            let (hub, login) = (self.hub.clone(), self.login.clone());
            move |cx: &mut App, edit: &dyn Fn(&mut chat_core::settings::ChannelSettings)| {
                hub.update(cx, |hub, cx| {
                    hub.change(cx, |s| edit(s.channels.entry(login.clone()).or_default()));
                });
            }
        };
        let (mute, log, font, animation, reset) =
            (edit.clone(), edit.clone(), edit.clone(), edit.clone(), edit);
        let options = [
            (None, "Default".into()),
            (Some(Animation::Always), "On".into()),
            (Some(Animation::OnHover), "Hover".into()),
            (Some(Animation::Never), "Off".into()),
        ];
        let reload = self.login.clone();
        div()
            .relative()
            .child(ui::above(10., false))
            .occlude()
            .w(px(330.))
            .p(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .rounded(px(10.))
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.options = false;
                cx.notify();
            }))
            .child(ui::setting(
                "Mute mentions",
                "No counts or notifications",
                Switch::new("mute").small().checked(own.muted).on_click(move |on, _, cx| {
                    mute(cx, &|c| c.muted = *on);
                }),
                &p,
            ))
            .child(ui::setting(
                "Keep chat logs",
                "Saved on this computer only",
                Switch::new("log").small().checked(logging).on_click(move |on, _, cx| {
                    log(cx, &|c| c.log = Some(*on));
                }),
                &p,
            ))
            .child(ui::setting(
                "Text size",
                "",
                ui::stepper("size", format!("{size}"), &p, move |by, cx| {
                    font(cx, &|c| c.font_size = Some(size + by));
                }),
                &p,
            ))
            .child(div().pt(px(9.)).pb(px(6.)).child("Moving emotes"))
            .child(ui::choices("animation", options, &own.animation, &p, move |value, cx| {
                animation(cx, &|c| c.animation = value);
            }))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .pt(px(12.))
                    .child(
                        ui::button("reset", "Use defaults", Look::Plain, &p)
                            .on_click(move |_, _, cx| reset(cx, &|c| *c = Default::default())),
                    )
                    .child(ui::button("reload", "Reload emotes", Look::Plain, &p).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.hub.read(cx).command(Command::ReloadEmotes(reload.clone()));
                            this.options = false;
                            cx.notify();
                        }),
                    )),
            )
    }

    fn messages(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (channel, events) = (self.channel.clone(), self.events.clone());
        let images = self.hub.read(cx).images.clone();
        let (target, hovered) = (self.target.clone(), self.hovered_row.clone());
        let selection = self.selection.clone();
        list(self.list.clone(), move |ix, _, cx| {
            let channel = channel.read(cx);
            let Some(row) = channel.log.get(ix).cloned() else { return div().into_any_element() };
            let is = |other: &Option<Rc<Row>>| other.as_ref().is_some_and(|r| Rc::ptr_eq(r, &row));
            let number = channel.dropped + ix as u64;
            RowElement {
                number,
                selected: selection.as_ref().and_then(|s| s.part(number)),
                targeted: is(&target),
                hovered: is(&hovered),
                style: channel.style.clone(),
                images: images.clone(),
                events: events.clone(),
                row,
            }
            .into_any_element()
        })
        .size_full()
    }

    // Scrolling with the middle button

    fn glide(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let at = event.position;
        self.glide = Some(Glide { from: at, now: at, holding: true });
        (self.menu, self.hover) = (None, None);
        self._glide = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let more = this.update(cx, |this, cx| {
                    let Some(step) = this.glide.as_ref().map(Glide::step) else { return false };
                    // At the newest message there is nothing further down.
                    if step < px(0.) || (step > px(0.) && !this.list.is_following_tail()) {
                        this.leave_end();
                        this.list.scroll_by(step);
                        cx.notify();
                    }
                    true
                });
                if !more.unwrap_or(false) {
                    break;
                }
            }
        }));
        cx.notify();
    }

    /// Whether it was.
    fn stop_gliding(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.glide.take().is_some()
    }

    /// Hears about the mouse everywhere, since a drag may leave the chat.
    fn mouse(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (moved, released) = (cx.weak_entity(), cx.weak_entity());
        let gliding = self.glide.as_ref().map(|_| (cx.weak_entity(), cx.weak_entity()));
        let listen = move |_, _, window: &mut Window, _: &mut App| {
            if let Some((pressed, turned)) = gliding {
                window.set_window_cursor_style(CursorStyle::ResizeUpDown);
                // The press that ends it does nothing else.
                window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                    let stop = |pane: &mut Self, cx: &mut Context<Self>| pane.stop_gliding(cx);
                    if phase == DispatchPhase::Capture && pressed.update(cx, stop).unwrap_or(false)
                    {
                        cx.stop_propagation();
                    }
                });
                window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        turned.update(cx, |pane, cx| pane.stop_gliding(cx)).ok();
                    }
                });
            }
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    moved.update(cx, |pane, cx| pane.moved(event, window, cx)).ok();
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                released
                    .update(cx, |pane, cx| match event.button {
                        MouseButton::Left => {
                            pane.fly(event.position, window, cx);
                            if let Some(flight) = pane.flight.take() {
                                flight.land(true, cx);
                            }
                            pane.released(window, cx);
                        }
                        MouseButton::Middle => {
                            // Held and moved, or clicked and still going.
                            if pane.glide.as_ref().is_some_and(|g| g.holding && g.step() != px(0.))
                            {
                                pane.stop_gliding(cx);
                            } else if let Some(glide) = &mut pane.glide {
                                glide.holding = false;
                            }
                        }
                        _ => {}
                    })
                    .ok();
            });
        };
        gpui::canvas(|_, _, _| (), listen).absolute().size(px(0.))
    }

    fn context_menu(&self, at: Point<Pixels>, row: &Rc<Row>, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let hover = p.raised;
        let can_moderate = self.can_moderate(cx) && !row.message.borrow().user.id.is_empty();
        type Run = fn(&mut ChatPane, Rc<Row>, &mut Window, &mut Context<ChatPane>);
        let mut items: Vec<(&str, &str, Run)> = vec![
            ("reply", "Reply", |this, row, window, cx| this.reply(row, window, cx)),
            ("copy", "Copy message", |this, row, _, cx| this.copy(&row, cx)),
            ("user", "Show user", |this, row, _, cx| {
                let user = row.message.borrow().user.clone();
                this.open_card(user, cx);
            }),
            ("eye-off", "Hide this user", |this, row, _, cx| {
                let login = row.message.borrow().user.login.clone();
                this.hide(&login, true, cx);
            }),
        ];
        if self.selection.is_some() {
            items.insert(
                0,
                ("copy", "Copy selected text", |this, _, _, cx| {
                    this.copy_selection(cx);
                }),
            );
        }
        if can_moderate {
            items.push(("trash", "Remove message", |this, row, _, cx| this.delete(&row, cx)));
            items.push(("shield", "Pick for keyboard actions", |this, row, window, cx| {
                this.set_target(row, window, cx);
            }));
        }
        let items = items.into_iter().enumerate().map(|(ix, (icon, label, run))| {
            let row = row.clone();
            div()
                .id(("menu", ix))
                .flex()
                .items_center()
                .gap(px(9.))
                .px(px(9.))
                .h(px(28.))
                .rounded(px(5.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(ui::icon(icon, p.dim))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.menu = None;
                    run(this, row.clone(), window, cx);
                    cx.notify();
                }))
        });
        let menu = div()
            .relative()
            .child(ui::above(8., false))
            .occlude()
            .min_w(px(190.))
            .p(px(4.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .rounded(px(8.))
            .shadow_lg()
            .children(items)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }));
        deferred(anchored().position(at).snap_to_window().child(menu)).into_any_element()
    }

    /// Replaces the composer while a message is picked.
    fn target_bar(&self, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let key = |key: String, label: String| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(
                    div()
                        .px(px(5.))
                        .rounded(px(4.))
                        .bg(p.raised)
                        .font_weight(FontWeight::BOLD)
                        .child(key),
                )
                .child(div().text_color(p.dim).child(label))
        };
        let name = row.message.borrow().user.name.clone();
        let bar = div()
            .flex_none()
            .p(px(10.))
            .border_t_1()
            .border_color(p.border)
            .bg(p.surface)
            .text_size(px(12.));
        if self.confirm_ban {
            return bar
                .child(
                    div()
                        .text_color(p.danger)
                        .font_weight(FontWeight::BOLD)
                        .child(format!("Ban {name}?")),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .pt(px(6.))
                        .child(key("Enter".into(), "ban".into()))
                        .child(key("Any other key".into(), "cancel".into())),
                )
                .into_any_element();
        }
        let mut keys = vec![key("↑ ↓".into(), "pick".into())];
        if self.can_moderate(cx) {
            let presets = &self.hub.read(cx).settings.moderation.timeouts;
            let presets = presets.iter().enumerate();
            keys.extend(presets.map(|(ix, s)| key(format!("{}", ix + 1), human(*s))));
            keys.push(key("B".into(), "ban".into()));
            keys.push(key("D".into(), "remove".into()));
            keys.push(key("Z".into(), "undo".into()));
        }
        keys.push(key("R".into(), "reply".into()));
        keys.push(key("U".into(), "user".into()));
        keys.push(key("C".into(), "copy".into()));
        keys.push(key("Esc".into(), "done".into()));
        bar.child(div().pb(px(6.)).font_weight(FontWeight::BOLD).child(name))
            .child(div().flex().flex_wrap().gap_x(px(12.)).gap_y(px(5.)).children(keys))
            .into_any_element()
    }

    fn composer(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        if let Some(target) = &self.target {
            return self.target_bar(target, cx);
        }
        let hub = self.hub.read(cx);
        let bar = div().flex_none().p(px(8.)).border_t_1().border_color(p.border);
        if hub.account().is_none() {
            let waiting = hub.sign_in == SignIn::Waiting;
            let label = if waiting { "Waiting for you to approve…" } else { "Sign in to chat" };
            return bar
                .child(ui::button("sign-in", label, Look::Plain, &p).w_full().h(px(32.)).on_click(
                    |_, window, cx| window.dispatch_action(Box::new(crate::keys::ShowSettings), cx),
                ))
                .into_any_element();
        }
        let length = self.input.read(cx).value().chars().count();
        let suggestions = self.suggestions.iter().enumerate().map(|(ix, suggestion)| {
            let (label, detail) = match suggestion {
                Suggestion::Emote(e) => (e.name.clone(), e.provider.label().to_owned()),
                Suggestion::Person(name) => (name.clone(), String::new()),
                Suggestion::Command(name, hint) => (format!("/{name}"), hint.clone()),
            };
            let picture = match suggestion {
                Suggestion::Emote(e) => Some(emote_preview(e.clone(), hub.images.clone())),
                Suggestion::Person(_) | Suggestion::Command(..) => None,
            };
            div()
                .id(("suggestion", ix))
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(30.))
                .px(px(8.))
                .rounded(px(5.))
                .cursor_pointer()
                .when(ix == self.suggestion, |d| d.bg(p.raised))
                .children(picture)
                .child(div().flex_1().truncate().child(label))
                .child(
                    div()
                        .max_w(relative(0.7))
                        .truncate()
                        .text_size(px(11.))
                        .text_color(p.dim)
                        .child(detail),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.accept(ix, window, cx);
                    }),
                )
        });
        let input = Input::new(&self.input).small().when(length > 400, |input| {
            let color = if length > 500 { p.danger } else { p.dim };
            input.suffix(div().text_size(px(11.)).text_color(color).child(format!("{length}/500")))
        });
        let shortcut = SHORTCUTS.iter().find(|s| s.id == "emotes").expect("known shortcut");
        let emotes_tip = format!("Emotes ({})", pretty(current(&hub.settings, shortcut)));
        let bar =
            bar.relative()
                .key_context("Composer")
                .on_action(cx.listener(|this, _: &Complete, window, cx| this.complete(window, cx)))
                .capture_action(
                    cx.listener(|this, _: &MoveUp, window, cx| this.arrow(true, window, cx)),
                )
                .capture_action(
                    cx.listener(|this, _: &MoveDown, window, cx| this.arrow(false, window, cx)),
                )
                .capture_action(cx.listener(|this, _: &Escape, window, cx| this.escape(window, cx)))
                .when(!self.suggestions.is_empty(), |d| {
                    d.child(
                        div()
                            .occlude()
                            .absolute()
                            .bottom_full()
                            .left(px(8.))
                            .right(px(8.))
                            .p(px(4.))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .rounded(px(8.))
                            .shadow_lg()
                            .children(suggestions),
                    )
                })
                .children(self.reply_to.as_ref().map(|row| {
                    let message = row.message.borrow();
                    div()
                        .flex()
                        .items_center()
                        .pb(px(5.))
                        .text_size(px(12.))
                        .text_color(p.dim)
                        .child(
                            div().flex_1().min_w(px(0.)).truncate().child(format!(
                                "Replying to {}: {}",
                                message.user.name, message.text
                            )),
                        )
                        .child(ui::icon_button("no-reply", "x", "Don't reply", &p).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.reply_to = None;
                                cx.notify();
                            }),
                        ))
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(div().flex_1().min_w(px(0.)).child(input))
                        .child(
                            ui::icon_button("emotes", "smile", emotes_tip, &p)
                                .debug_selector(|| "emotes".into())
                                .when(self.picker.is_some(), |d| d.bg(p.raised))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_picker(window, cx)
                                })),
                        ),
                );
        // Beside the bar, whose keys are for writing.
        let picker = self.picker.as_ref().map(|(picker, _)| {
            let corner = div().absolute().bottom_full().right(px(8.)).size(px(0.));
            let edge = anchored().anchor(Anchor::BottomRight).snap_to_window_with_margin(px(8.));
            corner.child(deferred(edge.child(div().pb(px(4.)).child(picker.clone()))))
        });
        div().flex_none().relative().children(picker).child(bar).into_any_element()
    }

    fn floating(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = ui::palette(cx);
        let mut layers = Vec::new();
        if let Some(at) = self.left_tail_at.filter(|_| self.target.is_none()) {
            let new = self.channel.read(cx).added - at;
            let label = if new == 0 {
                "Back to newest ↓".into()
            } else {
                format!("{new} new messages ↓")
            };
            layers.push(
                div()
                    .absolute()
                    .bottom(px(10.))
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        ui::button("newest", label, Look::Primary, &p)
                            .shadow_md()
                            .on_click(cx.listener(|this, _, _, cx| this.follow(cx))),
                    )
                    .into_any_element(),
            );
        }
        if let Some(toast) = &self.toast {
            layers.push(
                div()
                    .absolute()
                    .top(px(8.))
                    .w_full()
                    .px(px(8.))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .occlude()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .px(px(12.))
                            .py(px(6.))
                            .bg(p.raised)
                            .border_1()
                            .border_color(if toast.failed { p.danger } else { p.border })
                            .rounded(px(8.))
                            .shadow_md()
                            .child(div().min_w(px(0.)).child(toast.text.clone()))
                            .when(toast.can_undo, |d| {
                                d.child(ui::button("undo", "Undo", Look::Primary, &p).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.toast = None;
                                        this.undo(cx);
                                    }),
                                ))
                            }),
                    )
                    .into_any_element(),
            );
        }
        if let Some((card, at)) = self.card.as_ref().zip(self.card_at) {
            // Anywhere in the window, so also over other chats.
            let (room, edge) = (window.viewport_size(), px(8.));
            let card = div()
                .w(px(370.).min(room.width - edge * 2.))
                .h(px(520.).min(room.height - edge * 2.))
                .child(card.clone());
            layers.push(
                deferred(anchored().position(at).snap_to_window_with_margin(edge).child(card))
                    .into_any_element(),
            );
        } else if let Some(card) = &self.card {
            layers.push(
                div()
                    .absolute()
                    .top(px(8.))
                    .right(px(8.))
                    .left(px(8.))
                    .bottom(px(8.))
                    .flex()
                    .justify_end()
                    .child(
                        div().w_full().max_w(px(370.)).h_full().max_h(px(520.)).child(card.clone()),
                    )
                    .into_any_element(),
            );
        }
        if let Some(glide) = &self.glide {
            let (size, half) = (px(28.), px(14.));
            let mark = div()
                .debug_selector(|| "glide".into())
                .size(size)
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(p.raised.opacity(0.9))
                .border_1()
                .border_color(p.border)
                .child(ui::icon("move-vertical", p.text));
            let at = glide.from - gpui::point(half, half);
            layers.push(deferred(anchored().position(at).child(mark)).into_any_element());
        }
        if self.options {
            layers.push(
                deferred(div().absolute().top(px(4.)).right(px(6.)).child(self.options(cx)))
                    .into_any_element(),
            );
        }
        if let Some((at, row)) = &self.menu {
            layers.push(self.context_menu(*at, row, cx));
        } else if let Some((label, at)) = &self.hover {
            let tip = div()
                .relative()
                .child(ui::above(6., false))
                .px(px(8.))
                .py(px(4.))
                .max_w(px(420.))
                .bg(p.raised)
                .border_1()
                .border_color(p.border)
                .rounded(px(6.))
                .text_size(px(12.))
                .child(label.clone());
            let at = *at + gpui::point(px(10.), px(16.));
            layers.push(
                deferred(anchored().position(at).snap_to_window().child(tip)).into_any_element(),
            );
        }
        layers
    }
}

/// Messages by people, as opposed to announcements.
fn pickable(row: &Rc<Row>) -> bool {
    let message = row.message.borrow();
    !row.hidden.get()
        && message.kind != Kind::Local
        && !message.user.login.is_empty()
        && !message.text.is_empty()
}

/// A still emote for the suggestion list.
pub fn emote_preview(
    emote: std::sync::Arc<chat_core::Emote>,
    images: Rc<std::cell::RefCell<crate::images::ImageStore>>,
) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let height = (f32::from(bounds.size.height) * window.scale_factor()).ceil() as u32;
            let mut images = images.borrow_mut();
            if let Some(picture) = images.get(&emote, height) {
                let aspect = images.aspect(&emote).unwrap_or(1.);
                let mut size = bounds.size;
                if aspect > 1. {
                    size.height = size.width / aspect;
                } else {
                    size.width = size.height * aspect;
                }
                let origin = bounds.center() - gpui::point(size.width / 2., size.height / 2.);
                let area = gpui::Bounds::new(origin, size);
                let image = picture.image.clone();
                window.paint_image(area, area, Default::default(), image, 0, false).ok();
            }
        },
    )
    .size(px(24.))
    .flex_none()
}

impl Render for ChatPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let following = self.list.is_following_tail();
        if following {
            self.left_tail_at = None;
        } else if self.left_tail_at.is_none() {
            self.left_tail_at = Some(self.channel.read(cx).added);
        }
        self.sync(cx);
        self.drawn.borrow_mut().clear();
        let p = ui::palette(cx);
        div()
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                if !this.copy_selection(cx) {
                    cx.propagate();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(p.background)
            .text_color(p.text)
            .text_size(px(13.5))
            .child(self.header(cx))
            .child(
                div()
                    .id("messages")
                    .flex_1()
                    .min_h(px(0.))
                    .relative()
                    .overflow_hidden()
                    .key_context("Picking")
                    .track_focus(&self.target_focus)
                    .on_key_down(cx.listener(Self::target_key))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(|this, event, _, cx| this.glide(event, cx)),
                    )
                    .on_hover(cx.listener(|this, inside, _, cx| {
                        if !inside {
                            this.hover = None;
                            this.hovered_row = None;
                            cx.notify();
                        }
                    }))
                    .child(self.messages(cx))
                    .child(self.mouse(cx))
                    .children(self.floating(window, cx)),
            )
            .child(self.composer(cx))
    }
}
