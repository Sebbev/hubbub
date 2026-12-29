//! The main window: tabs of chats side by side, plus panels and dialogs.

use crate::{
    hub::{Carried, Hub, HubEvent},
    keys::*,
    live::LivePanel,
    mentions::{Home, MentionsView, Slot, title},
    mouse,
    my_stream::StreamPanel,
    pane::{ChatPane, PaneEvent},
    panels::{NotesPanel, QueuePanel, SearchPanel, ShowUser},
    settings_view::{SettingsEvent, SettingsView},
    stage::{Stage, StageEvent},
    ui::{self, Dragged, Look, What},
    windows,
};
use chat_core::{
    Command,
    auth::Tools,
    engine::parse_channel,
    helix::LiveList,
    message::User,
    settings::{MENTIONS, Tab, Workspace as Layout},
};
use gpui::{
    AnyElement, App, AppContext, Bounds, Context, DispatchPhase, DragMoveEvent, Entity, EntityId,
    FocusHandle, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseUpEvent,
    ParentElement, Pixels, Point, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Task, Window, deferred, div, prelude::FluentBuilder, px, size,
};
use gpui_component::{
    input::{Input, InputEvent, InputState},
    resizable::{h_resizable, resizable_panel, v_resizable},
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// How high the bar with the tabs is.
pub const TABS: Pixels = px(40.);

type Column = Vec<Slot>;

struct TabView {
    /// Stays the same when tabs move, so split sizes follow along.
    id: usize,
    columns: Vec<Column>,
}

impl TabView {
    fn slots(&self) -> impl Iterator<Item = &Slot> {
        self.columns.iter().flatten()
    }

    fn chats(&self) -> impl Iterator<Item = &Entity<ChatPane>> {
        self.slots().filter_map(Slot::chat)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Tab,
    Left,
    Right,
    Up,
    Down,
}

/// The nearest side of a chat.
fn nearest(at: Point<Pixels>, chat: Bounds<Pixels>) -> Place {
    let x = (at.x - chat.left()) / chat.size.width;
    let y = (at.y - chat.top()) / chat.size.height;
    let sides = [(x, Place::Left), (1. - x, Place::Right), (y, Place::Up), (1. - y, Place::Down)];
    let closest = sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
    closest.expect("there are four").1
}

enum Side {
    Live(Entity<LivePanel>),
    Mentions(Entity<MentionsView>),
    Notes(Entity<NotesPanel>),
    Queue(Entity<QueuePanel>),
    Search(Entity<SearchPanel>),
    Stream(Entity<StreamPanel>),
}

struct Join {
    place: Place,
    input: Entity<InputState>,
    problem: Option<&'static str>,
}

pub struct Workspace {
    hub: Entity<Hub>,
    tabs: Vec<TabView>,
    active: usize,
    next_id: usize,
    /// The chat that shortcuts apply to.
    focused: Option<EntityId>,
    side: Option<Side>,
    settings: Option<Entity<SettingsView>>,
    /// The stream next to the chats, if there is one.
    stage: Option<(Entity<Stage>, Subscription)>,
    /// How wide the chats are beside a stream.
    chat_width: Pixels,
    saving_width: Task<()>,
    join: Option<Join>,
    /// Where the dragged chats go when they are let go of: which side of which chat.
    landing: Option<(EntityId, Place)>,
    /// What is being dragged, once it is outside the window.
    leaving: Option<What>,
    /// The chat from another window that is dragged over this one.
    incoming: Option<String>,
    /// Between which tabs it goes, when it is over those.
    spot: Option<usize>,
    /// Where the tabs were drawn, from the first to the last.
    tab_cells: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
    /// Where the chats of this tab were drawn.
    cells: Rc<RefCell<HashMap<EntityId, Bounds<Pixels>>>>,
    asking_to_close: bool,
    focus: FocusHandle,
    /// Takes the keyboard while a dialog is open.
    dialog_focus: FocusHandle,
    signed_in: bool,
    /// This view's own ID, for telling the hub who is asking.
    own_id: EntityId,
    subscriptions: Vec<Subscription>,
    pane_events: Vec<(EntityId, Subscription)>,
}

/// The line between the stream and the chats.
struct DraggedDivider;

impl Render for DraggedDivider {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

const SIDE_PANEL: Pixels = px(340.);
/// Twitch doesn't allow its player to be smaller than this.
const MIN_STREAM: (Pixels, Pixels) = (px(400.), px(300.));
const MIN_CHAT: (Pixels, Pixels) = (px(260.), px(180.));
/// For each of several chats side by side.
const MIN_COLUMN: Pixels = px(230.);

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        let subscriptions = vec![
            cx.observe_in(&hub, window, |this, hub, window, cx| {
                this.take_dock(window, cx);
                // The text field comes and goes with the account.
                let signed_in = hub.read(cx).account().is_some();
                if signed_in != this.signed_in {
                    this.signed_in = signed_in;
                    if !this.has_dialog() {
                        this.focus_active(window, cx);
                    }
                }
                cx.notify();
            }),
            cx.subscribe_in(&hub, window, |this, _, event, window, cx| match event {
                HubEvent::Show(channel) => this.show(channel, window, cx),
                HubEvent::Incoming(chat) => this.incoming(chat.clone(), window, cx),
                HubEvent::Dock(channel) => {
                    this.dock(&[vec![channel.clone()]], window, cx);
                }
                _ => {}
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                this.report(window, cx);
                // Whatever took over also got the mouse button.
                if !window.is_window_active() {
                    this.leaving = None;
                    this.settle(false, window, cx);
                }
            }),
            cx.on_release(|this, cx| {
                windows::close_cards(cx);
                let id = this.own_id;
                this.hub.update(cx, |hub, _| hub.remove_viewer(id));
            }),
        ];
        let mut this = Self {
            hub: hub.clone(),
            tabs: Vec::new(),
            active: 0,
            next_id: 0,
            focused: None,
            side: None,
            settings: None,
            stage: None,
            chat_width: px(hub.read(cx).settings.player.chat_width),
            saving_width: Task::ready(()),
            join: None,
            landing: None,
            leaving: None,
            incoming: None,
            spot: None,
            tab_cells: Rc::default(),
            cells: Rc::default(),
            asking_to_close: false,
            focus: cx.focus_handle(),
            dialog_focus: cx.focus_handle(),
            signed_in: hub.read(cx).account().is_some(),
            own_id: cx.entity_id(),
            subscriptions,
            pane_events: Vec::new(),
        };
        let layout = hub.read(cx).settings.workspace.clone();
        this.build(&layout, window, cx);
        this.focus_active(window, cx);
        this.take_dock(window, cx);
        this
    }

    /// Gives a player that was just started its place in this window.
    fn take_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hub.read(cx).player.dock.is_none() {
            return;
        }
        let (dock, open, path, channel) = self.hub.update(cx, |hub, _| {
            let player = &mut hub.player;
            let dock = player.dock.take().expect("just checked");
            (dock, player.open_page.clone(), player.saved.clone(), player.channel.clone())
        });
        // One at a time, or both would be heard.
        self.stage = None;
        let (tell, pages) = tokio::sync::mpsc::unbounded_channel();
        match open(&path, tell, window, cx) {
            Ok(page) => {
                let stage = cx.new(|cx| Stage::new(dock, page, pages, &path, cx));
                let events =
                    cx.subscribe_in(&stage, window, |this, stage, event, window, cx| match event {
                        StageEvent::Over => {
                            if this.stage.as_ref().is_some_and(|(s, _)| s == stage) {
                                this.close_stage(window, cx);
                            }
                        }
                        StageEvent::Front => this.bring_stage(window, cx),
                    });
                self.stage = Some((stage, events));
            }
            // Dropping the dock tells the hub that it closed.
            Err(error) => self.hub.update(cx, |hub, cx| {
                hub.player_failed(
                    channel,
                    format!("The player could not be opened: {error:#}"),
                    cx,
                );
            }),
        }
        cx.notify();
    }

    fn close_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stage = None;
        if !self.has_dialog() {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    fn bring_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((stage, _)) = &self.stage else { return };
        let stage = stage.clone();
        window.activate_window();
        if stage.read(cx).is_signing_in() {
            // Often started from the settings, which would be in the way.
            self.dismiss(window, cx);
            stage.update(cx, |stage, cx| stage.focus_page(window, cx));
        }
        let (now, least) = (window.viewport_size(), size(MIN_STREAM.0, px(620.)));
        if !window.is_fullscreen() && (now.width < least.width || now.height < least.height) {
            window.resize(now.max(&least));
        }
        cx.notify();
    }

    #[cfg(test)]
    pub fn leave_stage(&self, cx: &mut Context<Self>) {
        let (stage, _) = self.stage.as_ref().expect("the player is open");
        stage.update(cx, |stage, cx| stage.leave(cx));
    }

    fn has_dialog(&self) -> bool {
        self.settings.is_some() || self.join.is_some() || self.asking_to_close
    }

    fn drag_divider(&mut self, to: Pixels, cx: &mut Context<Self>) {
        self.chat_width = to;
        // Written once the hand has come to rest.
        self.saving_width = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
            this.update(cx, |this, cx| {
                let width = this.chat_width.into();
                this.hub.update(cx, |hub, cx| hub.change(cx, |s| s.player.chat_width = width));
            })
            .ok();
        });
        cx.notify();
    }

    fn build(&mut self, layout: &Layout, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.clear();
        self.pane_events.clear();
        for tab in &layout.tabs {
            let mut columns = Vec::new();
            for column in &tab.columns {
                let panes: Column =
                    column.iter().filter_map(|name| self.slot(name, window, cx)).collect();
                if !panes.is_empty() {
                    columns.push(panes);
                }
            }
            if !columns.is_empty() {
                self.add_tab(columns);
            }
        }
        self.active = layout.active.min(self.tabs.len().saturating_sub(1));
    }

    fn add_tab(&mut self, columns: Vec<Column>) {
        self.next_id += 1;
        self.tabs.push(TabView { id: self.next_id, columns });
    }

    /// Opens a chat or the mentions, but doesn't put it anywhere yet.
    fn slot(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Slot> {
        let slot = Slot::open(name, false, window, cx)?;
        let id = slot.id();
        let events = match &slot {
            Slot::Chat(pane) => cx.subscribe_in(pane, window, move |this, _, event, window, cx| {
                this.heard(id, event, window, cx);
            }),
            Slot::Mentions(view) => {
                self.listen_for_users(view, window, cx);
                cx.subscribe_in(view, window, move |this, _, event: &PaneEvent, window, cx| {
                    this.heard(id, event, window, cx);
                })
            }
        };
        self.pane_events.push((id, events));
        Some(slot)
    }

    fn listen_for_users(
        &self,
        view: &Entity<MentionsView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(view, window, |this, _, event: &ShowUser, window, cx| {
            this.show_user(event, window, cx);
        })
        .detach();
    }

    fn heard(
        &mut self,
        id: EntityId,
        event: &PaneEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            PaneEvent::Focused => {
                self.focused = Some(id);
                let login = self.focused_pane().map(|pane| pane.read(cx).login.clone());
                if let Some(login) = login {
                    self.hub.update(cx, |hub, cx| hub.follow(&login, cx));
                }
                cx.notify();
            }
            PaneEvent::Close => self.close(id, window, cx),
            PaneEvent::PopOut => self.pop_out(id, None, window, cx),
            PaneEvent::SplitRight => {
                self.focused = Some(id);
                self.ask_to_join(Place::Right, window, cx);
            }
            // Only in a window of its own.
            PaneEvent::Dock | PaneEvent::Grabbed(_) => {}
        }
    }

    fn tab(&self) -> Option<&TabView> {
        self.tabs.get(self.active)
    }

    /// What has the keyboard, or else the first thing in the current tab.
    fn focused_slot(&self) -> Option<&Slot> {
        let tab = self.tab()?;
        tab.slots().find(|s| Some(s.id()) == self.focused).or_else(|| tab.slots().next())
    }

    /// The focused chat, or else the first one in the current tab.
    pub fn focused_pane(&self) -> Option<&Entity<ChatPane>> {
        let tab = self.tab()?;
        let focused = tab.chats().find(|p| Some(p.entity_id()) == self.focused);
        focused.or_else(|| tab.chats().next())
    }

    fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.focused_slot().cloned() {
            Some(slot) => {
                self.focused = Some(slot.id());
                slot.focus(window, cx);
            }
            None => self.focus.focus(window, cx),
        }
        self.report(window, cx);
    }

    /// Tells the hub what this window shows, for unread counts and notifications.
    fn report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown: HashSet<String> =
            self.tab().into_iter().flat_map(TabView::slots).map(|slot| slot.name(cx)).collect();
        let (id, focused) = (self.own_id, window.is_window_active());
        let current = self.focused_pane().map(|p| p.read(cx).login.clone());
        self.hub.update(cx, |hub, cx| {
            hub.set_viewer(id, shown, focused, cx);
            if let Some(login) = current.filter(|_| focused) {
                hub.follow(&login, cx);
            }
        });
        cx.notify();
    }

    fn layout(&self, cx: &App) -> Layout {
        let logins = |c: &Column| c.iter().map(|slot| slot.name(cx)).collect();
        let tabs = self
            .tabs
            .iter()
            .map(|t| Tab { columns: t.columns.iter().map(logins).collect() })
            .collect();
        let popouts = self.hub.read(cx).settings.workspace.popouts.clone();
        Layout { active: self.active, tabs, popouts }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let layout = self.layout(cx);
        self.hub.update(cx, |hub, cx| hub.set_workspace(layout, cx));
        self.report(window, cx);
    }

    /// Opens a chat or the mentions.
    pub fn open(&mut self, login: &str, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        // Once is enough for those.
        if login == MENTIONS && self.has_mentions(cx) {
            return self.show(login, window, cx);
        }
        // The hub only runs chats that are in the layout, so add it there first.
        self.hub.update(cx, |hub, cx| {
            hub.change(cx, |s| {
                s.workspace.tabs.push(Tab { columns: vec![vec![login.to_owned()]] });
            });
        });
        let Some(pane) = self.slot(login, window, cx) else { return };
        let id = pane.id();
        let at = self.focused_slot().map(Slot::id);
        self.insert(vec![vec![pane]], place, at);
        self.focused = Some(id);
        self.save(window, cx);
        self.focus_active(window, cx);
    }

    /// Puts chats next to the one called `at`, or in a tab of their own, and
    /// goes to that tab.
    fn insert(&mut self, chats: Vec<Column>, place: Place, at: Option<EntityId>) {
        let found = self.tabs.iter().enumerate().find_map(|(ix, tab)| {
            let mut columns = tab.columns.iter().enumerate();
            let (column, row) = columns.find_map(|(column, panes)| {
                Some((column, panes.iter().position(|p| Some(p.id()) == at)?))
            })?;
            Some((ix, column, row))
        });
        let Some((ix, column, row)) = found.filter(|_| place != Place::Tab) else {
            self.add_tab(chats);
            self.active = self.tabs.len() - 1;
            return;
        };
        self.active = ix;
        let columns = &mut self.tabs[ix].columns;
        match place {
            Place::Left | Place::Right | Place::Tab => {
                let to = column + usize::from(place == Place::Right);
                columns.splice(to..to, chats);
            }
            Place::Up | Place::Down => {
                let to = row + usize::from(place == Place::Down);
                columns[column].splice(to..to, chats.into_iter().flatten());
            }
        }
    }

    /// Takes a chat out of its tab without closing it.
    fn take(&mut self, pane: EntityId) -> Option<Slot> {
        let current = self.tab().map(|t| t.id);
        let taken = self.tabs.iter().flat_map(TabView::slots).find(|p| p.id() == pane);
        let taken = taken?.clone();
        for tab in &mut self.tabs {
            tab.columns.iter_mut().for_each(|c| c.retain(|p| p.id() != pane));
            tab.columns.retain(|c| !c.is_empty());
        }
        self.tabs.retain(|t| !t.columns.is_empty());
        // Stay on the same tab, or its neighbor if it is gone.
        let same = self.tabs.iter().position(|t| Some(t.id) == current);
        self.active = same.unwrap_or(self.active.min(self.tabs.len().saturating_sub(1)));
        Some(taken)
    }

    fn remove(&mut self, pane: EntityId) -> bool {
        self.pane_events.retain(|(id, _)| *id != pane);
        self.take(pane).is_some()
    }

    /// Follows chats that are dragged over the chat called `over`.
    fn drag_chats(
        &mut self,
        over: EntityId,
        drag: &DragMoveEvent<Dragged>,
        cx: &mut Context<Self>,
    ) {
        if !drag.bounds.contains(&drag.event.position) {
            return;
        }
        // Nothing can go beside itself.
        let fits = match drag.drag(cx).what {
            What::Chat(id) => id != over,
            What::Tab(id) => self.tab().is_some_and(|t| t.id != id),
        };
        self.set_landing(fits.then(|| (over, nearest(drag.event.position, drag.bounds))), cx);
    }

    fn set_landing(&mut self, landing: Option<(EntityId, Place)>, cx: &mut Context<Self>) {
        if self.landing != landing {
            self.landing = landing;
            cx.notify();
        }
    }

    /// Lets go of what is dragged at the place that was shown.
    fn land(&mut self, what: What, window: &mut Window, cx: &mut Context<Self>) {
        let Some((at, place)) = self.landing.take() else { return };
        let chats = match what {
            What::Tab(id) => {
                let Some(ix) = self.tabs.iter().position(|t| t.id == id) else { return };
                self.tabs.remove(ix).columns
            }
            What::Chat(id) => match self.take(id) {
                Some(pane) => vec![vec![pane]],
                None => return,
            },
        };
        self.focused = chats.iter().flatten().next().map(Slot::id);
        self.insert(chats, place, Some(at));
        self.save(window, cx);
        self.focus_active(window, cx);
    }

    /// Lets go of what is dragged on a tab, or behind the last one.
    fn drop_on_tabs(
        &mut self,
        what: What,
        tab: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.landing = None;
        let to = tab.unwrap_or(self.tabs.len().saturating_sub(1));
        let home = |t: &TabView| match what {
            What::Tab(id) => t.id == id,
            What::Chat(id) => t.slots().any(|p| p.id() == id),
        };
        let Some(from) = self.tabs.iter().position(home) else { return };
        match what {
            // One of several, so it gets a tab of its own.
            What::Chat(id) if self.tabs[from].slots().count() > 1 => {
                let Some(pane) = self.take(id) else { return };
                self.insert(vec![vec![pane]], Place::Tab, None);
                if let Some(to) = tab {
                    let own = self.tabs.remove(self.active);
                    self.tabs.insert(to, own);
                    self.active = to;
                }
                self.focused = Some(id);
                self.save(window, cx);
                self.focus_active(window, cx);
            }
            _ => self.move_tab(from, to, window, cx),
        }
    }

    fn close(&mut self, pane: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if self.remove(pane) {
            self.save(window, cx);
            self.focus_active(window, cx);
        }
    }

    /// Follows a chat with its own window that is dragged over this one.
    fn incoming(
        &mut self,
        chat: Option<(String, Point<Pixels>)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let (chat, at) = chat.unzip();
        let at = at.map(|at| at - window.bounds().origin);
        let spot = at.filter(|at| at.y < TABS).map(|at| {
            let cells = self.tab_cells.borrow();
            self.tabs
                .iter()
                .filter(|tab| cells.get(&tab.id).is_some_and(|b| b.center().x < at.x))
                .count()
        });
        let cells = self.cells.clone();
        let over = at.and_then(|at| {
            let cells = cells.borrow();
            let (id, bounds) = cells.iter().find(|(_, bounds)| bounds.contains(&at))?;
            Some((*id, nearest(at, *bounds)))
        });
        if self.incoming != chat || self.spot != spot {
            (self.incoming, self.spot) = (chat, spot);
            cx.notify();
        }
        self.set_landing(over, cx);
    }

    /// Takes back chats that have their own windows.
    fn dock(&mut self, chats: &[Vec<String>], window: &mut Window, cx: &mut Context<Self>) {
        let landing = self.landing.take().filter(|_| self.incoming.is_some());
        let spot = self.spot.take();
        self.incoming = None;
        cx.notify();
        let mut layout = self.layout(cx);
        let mut columns = Vec::new();
        for column in chats {
            let mut panes = Column::new();
            for login in column.iter().filter(|login| layout.popouts.contains(login)) {
                panes.extend(self.slot(login, window, cx));
            }
            if !panes.is_empty() {
                columns.push(panes);
            }
        }
        let Some(first) = columns.first().and_then(|column| column.first()) else { return };
        self.focused = Some(first.id());
        let (at, place) = landing.map_or((None, Place::Tab), |(at, place)| (Some(at), place));
        self.insert(columns, place, at);
        if let Some(spot) = spot {
            let own = self.tabs.remove(self.active);
            self.active = spot.min(self.tabs.len());
            self.tabs.insert(self.active, own);
        }
        // One step, so the chat never disconnects in between.
        layout = Layout { popouts: layout.popouts, ..self.layout(cx) };
        layout.popouts.retain(|l| !chats.iter().flatten().any(|login| login == l));
        let old = self.hub.update(cx, |hub, cx| {
            hub.set_workspace(layout, cx);
            let logins = chats.iter().flatten();
            logins.filter_map(|login| hub.popouts.remove(login)).collect::<Vec<_>>()
        });
        self.report(window, cx);
        self.focus_active(window, cx);
        window.activate_window();
        cx.defer(move |cx| {
            for old in old {
                old.update(cx, |_, window, _| window.remove_window()).ok();
            }
        });
    }

    /// Gives chats that were dragged out their windows at once, to follow the mouse.
    fn tear_off(&mut self, chats: &[EntityId], window: &mut Window, cx: &mut Context<Self>) {
        let mut columns = Vec::new();
        for column in self.tabs.iter().flat_map(|tab| &tab.columns) {
            let own = column.iter().filter(|p| chats.contains(&p.id()));
            let own: Vec<_> = own.map(|p| p.name(cx)).collect();
            if !own.is_empty() {
                columns.push(own);
            }
        }
        self.leaving = None;
        self.set_landing(None, cx);
        self.hub.update(cx, |hub, _| {
            hub.carried = Some(Carried { columns, raw: HashMap::new(), back: false });
        });
        let mut at = window.bounds().origin + window.mouse_position();
        for id in chats {
            self.pop_out(*id, Some(at), window, cx);
            at += windows::APART;
        }
        cx.notify();
    }

    /// Takes the chats along that have their own windows already. Back in this one
    /// they can become a tab or splits again.
    fn fly(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(carried) = &self.hub.read(cx).carried else { return };
        let names: Vec<_> = carried.chats().map(|name| title(name)).collect();
        let name = names.join(" + ");
        let back = Bounds::new(Point::default(), window.viewport_size()).contains(&at);
        let chat = back.then(|| (name, window.bounds().origin + at));
        self.incoming(chat, window, cx);
        windows::carry(back, cx);
    }

    /// Lets go of those chats, here or as the windows that they are.
    fn settle(&mut self, dock: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(carried) = self.hub.update(cx, |hub, _| hub.carried.take()) else { return };
        if dock && carried.back {
            return self.dock(&carried.columns, window, cx);
        }
        self.incoming(None, window, cx);
        carried.raw.values().for_each(|raw| mouse::veil(Some(*raw), false));
        let last = carried.chats().last();
        let own = last.and_then(|login| self.hub.read(cx).popouts.get(login).copied());
        if let Some(own) = own.filter(|_| dock) {
            cx.defer(move |cx| {
                own.update(cx, |_, window, _| window.activate_window()).ok();
            });
        }
    }

    /// The chats that were dragged out of the window.
    fn outside(&self) -> Vec<EntityId> {
        match self.leaving {
            Some(What::Chat(id)) => vec![id],
            Some(What::Tab(id)) => {
                let tab = self.tabs.iter().find(|t| t.id == id);
                tab.into_iter().flat_map(TabView::slots).map(Slot::id).collect()
            }
            None => Vec::new(),
        }
    }

    /// Gives what was let go outside the window its own, right there.
    fn let_go_outside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chats = self.outside();
        self.leaving = None;
        let mut at = window.bounds().origin + window.mouse_position();
        for id in chats {
            self.pop_out(id, Some(at), window, cx);
            // The title bars of all of them can be reached.
            at += windows::APART;
        }
        cx.notify();
    }

    fn pop_out(
        &mut self,
        pane: EntityId,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.tabs.iter().flat_map(TabView::slots).find(|p| p.id() == pane);
        let Some(login) = found.map(|p| p.name(cx)) else { return };
        self.remove(pane);
        let mut layout = self.layout(cx);
        if !layout.popouts.contains(&login) {
            layout.popouts.push(login.clone());
        }
        // One step, so the chat never disconnects in between.
        self.hub.update(cx, |hub, cx| hub.set_workspace(layout, cx));
        self.focus_active(window, cx);
        windows::open_popout(login, at, cx);
    }

    /// Goes to the tab with this chat, or opens it if it has none.
    fn show(&mut self, login: &str, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.tabs.iter().enumerate().find_map(|(ix, tab)| {
            let pane = tab.slots().find(|p| p.name(cx) == login)?;
            Some((ix, pane.id()))
        });
        if let Some((ix, pane)) = found {
            self.focused = Some(pane);
            self.go_to(ix, window, cx);
        } else if !self.hub.read(cx).popouts.contains_key(login) {
            self.open(login, Place::Tab, window, cx);
        }
    }

    fn go_to(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix < self.tabs.len() {
            self.active = ix;
            self.save(window, cx);
            self.focus_active(window, cx);
        }
    }

    fn step(&mut self, by: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            self.go_to((self.active + by) % self.tabs.len(), window, cx);
        }
    }

    fn move_tab(&mut self, from: usize, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        if from < self.tabs.len() && to < self.tabs.len() && from != to {
            let current = self.tab().map(|t| t.id);
            let tab = self.tabs.remove(from);
            self.tabs.insert(to, tab);
            self.active = self.tabs.iter().position(|t| Some(t.id) == current).unwrap_or(0);
            self.save(window, cx);
        }
    }

    fn ask_to_join(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Channel name or link"));
        input.update(cx, |input, cx| input.focus(window, cx));
        self.subscriptions.truncate(4);
        self.subscriptions.push(cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            match event {
                InputEvent::PressEnter { .. } => this.join(window, cx),
                InputEvent::Change => {
                    if let Some(join) = &mut this.join {
                        join.problem = None;
                        cx.notify();
                    }
                }
                _ => {}
            }
        }));
        self.join = Some(Join { place, input, problem: None });
        // For the buttons.
        let hub = self.hub.read(cx);
        if hub.account().is_some_and(|a| a.can_see_followed()) {
            hub.command(Command::LoadLive(LiveList::Followed));
        }
        cx.notify();
    }

    /// What one click opens: the mentions, the user's own chat and followed
    /// channels that are live. Those that are open already are left out.
    fn presets(&self, cx: &App) -> Vec<(String, &'static str)> {
        let hub = self.hub.read(cx);
        let open = hub.settings.workspace.channels();
        let mine = hub.account().map(|a| (a.login.clone(), "user"));
        let live = hub.live.get(&LiveList::Followed).into_iter().flatten();
        let live = live.map(|s| (s.login.clone(), "radio"));
        let own = mine.as_ref().map(|(login, _)| login.clone());
        let live = live.filter(|(login, _)| Some(login) != own.as_ref());
        let chats = mine.clone().into_iter().chain(live.take(20));
        let chats = chats.filter(|(login, _)| !open.contains(login)).take(7);
        let mentions = (!self.has_mentions(cx)).then(|| (MENTIONS.to_owned(), "at-sign"));
        mentions.into_iter().chain(chats).collect()
    }

    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(join) = &mut self.join else { return };
        let typed = join.input.read(cx).value();
        let channel = match typed.trim() {
            MENTIONS => Some(MENTIONS.to_owned()),
            typed => parse_channel(typed),
        };
        match channel {
            Some(login) => {
                let place = join.place;
                self.join = None;
                self.open(&login, place, window, cx);
            }
            None => {
                join.problem = Some("That isn't a channel name");
                cx.notify();
            }
        }
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.join = None;
        self.settings = None;
        self.asking_to_close = false;
        self.focus_active(window, cx);
    }

    /// The user closes the window. Returns whether it goes now, or a question comes first.
    pub fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match windows::keeps_running(cx) {
            Some(true) => {}
            Some(false) => cx.quit(),
            None => {
                self.ask_to_close(window, cx);
                return false;
            }
        }
        true
    }

    fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close(window, cx) {
            window.remove_window();
        }
    }

    pub fn ask_to_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.asking_to_close = true;
        self.dialog_focus.focus(window, cx);
        cx.notify();
    }

    pub fn show_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() {
            return self.dismiss(window, cx);
        }
        let view = cx.new(|cx| SettingsView::new(window, cx));
        cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
            SettingsEvent::Close => this.dismiss(window, cx),
            SettingsEvent::LoadLayout(name) => {
                let Some(layout) = this.hub.read(cx).settings.layouts.get(name).cloned() else {
                    return;
                };
                this.hub.update(cx, |hub, cx| hub.set_workspace(layout.clone(), cx));
                this.build(&layout, window, cx);
                windows::sync_popouts(cx);
                this.dismiss(window, cx);
            }
        })
        .detach();
        self.settings = Some(view);
        self.dialog_focus.focus(window, cx);
        cx.notify();
    }

    fn show_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_none() {
            self.show_settings(window, cx);
        }
        if let Some(view) = &self.settings {
            view.update(cx, |view, cx| {
                view.show_updates();
                cx.notify();
            });
        }
    }

    fn toggle_side(&mut self, side: Option<Side>, window: &mut Window, cx: &mut Context<Self>) {
        self.side = side;
        if self.side.is_none() {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    pub fn show_live(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.side, Some(Side::Live(_))) {
            return self.toggle_side(None, window, cx);
        }
        let panel = cx.new(|cx| LivePanel::new(window, cx));
        panel.read(cx).filter.clone().update(cx, |input, cx| input.focus(window, cx));
        self.toggle_side(Some(Side::Live(panel)), window, cx);
    }

    pub fn show_mentions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.side, Some(Side::Mentions(_))) {
            return self.toggle_side(None, window, cx);
        }
        if self.has_mentions(cx) {
            return windows::show_chat(MENTIONS.into(), cx);
        }
        let view = cx.new(|cx| MentionsView::new(Home::Side, window, cx));
        self.listen_for_users(&view, window, cx);
        self.toggle_side(Some(Side::Mentions(view)), window, cx);
    }

    /// Whether they are in a tab or a window of their own.
    fn has_mentions(&self, cx: &App) -> bool {
        let layout = &self.hub.read(cx).settings.workspace;
        let tabbed = layout.tabs.iter().flat_map(|tab| tab.columns.iter().flatten());
        tabbed.chain(&layout.popouts).any(|name| name == MENTIONS)
    }

    pub fn show_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.side, Some(Side::Queue(_))) {
            return self.toggle_side(None, window, cx);
        }
        let panel = cx.new(QueuePanel::new);
        cx.subscribe_in(&panel, window, |this, _, event, window, cx| {
            this.show_user(event, window, cx);
        })
        .detach();
        panel.read(cx).focus.clone().focus(window, cx);
        self.toggle_side(Some(Side::Queue(panel)), window, cx);
    }

    fn show_user(&mut self, event: &ShowUser, window: &mut Window, cx: &mut Context<Self>) {
        self.show(&event.channel, window, cx);
        if let Some(pane) = self.focused_pane().cloned() {
            pane.update(cx, |pane, cx| pane.open_card(event.user.clone(), cx));
        }
    }

    pub fn show_stream(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.side, Some(Side::Stream(_))) {
            return self.toggle_side(None, window, cx);
        }
        let panel = cx.new(|cx| StreamPanel::new(window, cx));
        cx.subscribe_in(&panel, window, |this, _, event, window, cx| {
            this.show_user(event, window, cx);
        })
        .detach();
        self.toggle_side(Some(Side::Stream(panel)), window, cx);
    }

    pub fn show_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.side, Some(Side::Search(_))) {
            return self.toggle_side(None, window, cx);
        }
        let channel = self.focused_pane().map(|p| p.read(cx).login.clone());
        let panel = cx.new(|cx| SearchPanel::new(channel, window, cx));
        panel.read(cx).text.clone().update(cx, |input, cx| input.focus(window, cx));
        self.toggle_side(Some(Side::Search(panel)), window, cx);
    }

    pub fn show_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.side, Some(Side::Notes(_))) {
            return self.toggle_side(None, window, cx);
        }
        let panel = cx.new(|cx| NotesPanel::new(window, cx));
        cx.subscribe_in(&panel, window, |this, _, user: &User, window, cx| {
            // The card is part of a chat.
            if this.focused_pane().is_none() {
                let chat = this.tabs.iter().position(|tab| tab.chats().next().is_some());
                this.go_to(chat.unwrap_or(this.active), window, cx);
            }
            if let Some(pane) = this.focused_pane().cloned() {
                pane.update(cx, |pane, cx| pane.open_card(user.clone(), cx));
            }
        })
        .detach();
        panel.read(cx).find.clone().update(cx, |input, cx| input.focus(window, cx));
        self.toggle_side(Some(Side::Notes(panel)), window, cx);
    }

    /// Opens part of the UI for a screenshot. Only used together with the mock.
    pub fn demo(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            "queue" => self.show_queue(window, cx),
            "stream" => self.show_stream(window, cx),
            "live" => self.show_live(window, cx),
            "mentions" => self.show_mentions(window, cx),
            "search" => self.show_search(window, cx),
            "notes" => self.show_notes(window, cx),
            "join" => self.ask_to_join(Place::Right, window, cx),
            "close" => self.ask_to_close(window, cx),
            "watch" => {
                if let Some(pane) = self.focused_pane().cloned() {
                    pane.update(cx, |pane, cx| pane.watch(cx));
                }
            }
            "narrow" => window.resize(size(px(520.), px(800.))),
            "signin" => self.hub.update(cx, |hub, cx| {
                let tools = Tools { moderator: true, streamer: true };
                hub.start_sign_in(tools, cx);
            }),
            "down" => self.open("bob", Place::Down, window, cx),
            "popout" => {
                let pane = self.focused_slot().map(Slot::id);
                pane.into_iter().for_each(|id| self.pop_out(id, None, window, cx));
            }
            other => {
                if let Some(section) = other.strip_prefix("settings") {
                    self.show_settings(window, cx);
                    if let Some(view) = &self.settings {
                        view.update(cx, |view, _| view.demo(section.parse().unwrap_or(0)));
                    }
                } else if let Some(pane) = self.focused_pane().cloned() {
                    pane.update(cx, |pane, cx| pane.demo(other, window, cx));
                }
            }
        }
        cx.notify();
    }

    // Drawing

    fn title_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let hub = self.hub.read(cx);
        let mut tabs = Vec::new();
        self.tab_cells.borrow_mut().clear();
        for (ix, tab) in self.tabs.iter().enumerate() {
            let on = ix == self.active;
            let (mut unread, mut mentions) = (0, 0);
            let mut names = Vec::new();
            let all = tab.slots().any(|slot| slot.chat().is_none());
            for slot in tab.slots() {
                let login = slot.name(cx);
                if let Some(channel) = hub.channels.get(&login) {
                    unread += channel.read(cx).unread;
                    mentions += channel.read(cx).mentions;
                }
                names.push(title(&login).to_owned());
            }
            if all {
                mentions = hub.unread_mentions(cx);
            }
            let label: SharedString = names.join(" + ").into();
            let dragged = Dragged::new(What::Tab(tab.id), label.clone());
            let (hover, drop) = (p.raised.opacity(0.6), p.accent.opacity(0.25));
            let first = tab.slots().next().map(Slot::id);
            let (cells, id) = (self.tab_cells.clone(), tab.id);
            let measure = move |bounds, _: &mut Window, _: &mut App| {
                cells.borrow_mut().insert(id, bounds);
            };
            tabs.push(
                div()
                    .relative()
                    .child(gpui::canvas(measure, |_, _, _, _| ()).absolute().inset_0())
                    .id(("tab", tab.id))
                    .debug_selector(move || format!("tab-{ix}"))
                    .group("tab")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(26.))
                    .max_w(px(210.))
                    .pl(px(11.))
                    .pr(px(5.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .text_color(if on || unread > 0 { p.text } else { p.dim })
                    .when(on, |d| d.bg(p.raised).font_weight(FontWeight::SEMIBOLD))
                    .hover(move |s| s.bg(hover))
                    .child(div().min_w(px(0.)).truncate().child(label))
                    .when(mentions > 0, |d| {
                        d.child(ui::count_badge(mentions, p.danger, p.background))
                    })
                    .when(mentions == 0 && unread > 0, |d| {
                        d.child(div().flex_none().size(px(6.)).rounded(px(3.)).bg(p.accent))
                    })
                    .child(
                        div()
                            .id(("close-tab", tab.id))
                            .flex_none()
                            .p(px(2.))
                            .rounded(px(4.))
                            .opacity(0.)
                            .group_hover("tab", |s| s.opacity(1.))
                            .child(ui::icon("x", p.dim).size(px(12.)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                // A tab with several chats closes one at a time.
                                if let Some(first) = first {
                                    this.close(first, window, cx);
                                }
                            })),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.go_to(ix, window, cx)))
                    .on_drag(dragged, Dragged::show)
                    .drag_over::<Dragged>(move |s, _, _, _| s.bg(drop))
                    .on_drop(cx.listener(move |this, dragged: &Dragged, window, cx| {
                        this.drop_on_tabs(dragged.what, Some(ix), window, cx);
                    }))
                    .into_any_element(),
            );
        }
        if let Some((spot, chat)) = self.spot.zip(self.incoming.clone()) {
            // The tab it will be.
            let own = div()
                .debug_selector(|| "spot".into())
                .flex()
                .flex_none()
                .items_center()
                .h(px(26.))
                .max_w(px(210.))
                .px(px(11.))
                .rounded(px(7.))
                .border_1()
                .border_color(p.accent)
                .bg(p.accent.opacity(0.25))
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().min_w(px(0.)).truncate().child(chat));
            tabs.insert(spot.min(tabs.len()), own.into_any_element());
        }
        let (mentions, queued) = (hub.unread_mentions(cx), hub.queue.len());
        let moderates = hub.account().is_some_and(|a| a.can_moderate());
        let (streams, unseen) = (hub.account().is_some_and(|a| a.can_stream()), hub.own.unseen);
        let keys = |id: &str| {
            let shortcut = SHORTCUTS.iter().find(|s| s.id == id).expect("known shortcut");
            format!("{} ({})", shortcut.label, pretty(current(&hub.settings, shortcut)))
        };
        let shows = |id: &str| !hub.settings.appearance.hidden_buttons.contains(id);
        // The title bar moves the window with any press that reaches it, and on
        // Windows the system decides that before the app hears of the press. So
        // whatever can be clicked in here has to cover the bar, not just handle it.
        let tools = div()
            .occlude()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .pr(px(6.))
            .when_some(hub.updates.release.as_ref(), |d, release| {
                let text = format!("Version {} is out", release.version);
                d.child(
                    ui::icon_button("update", "download", text, &p)
                        .debug_selector(|| "update".into())
                        .bg(p.accent.opacity(0.3))
                        .on_click(cx.listener(|this, _, window, cx| this.show_updates(window, cx))),
                )
            })
            .when(hub.streaming(), |d| {
                d.child(
                    ui::icon_button("streaming", "eye-off", "Streamer mode is on", &p)
                        .bg(p.accent.opacity(0.3))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.show_settings(window, cx)),
                        ),
                )
            })
            .when(streams && shows("stream"), |d| {
                d.child(
                    ui::icon_button("stream", "clapperboard", keys("stream"), &p)
                        .when(unseen > 0, |d| {
                            d.w_auto().px(px(5.)).gap(px(4.)).child(ui::count_badge(
                                unseen,
                                p.accent,
                                p.background,
                            ))
                        })
                        .on_click(cx.listener(|this, _, window, cx| this.show_stream(window, cx))),
                )
            })
            .children(shows("live").then(|| {
                ui::icon_button("live", "radio", keys("live"), &p)
                    .debug_selector(|| "live".into())
                    .on_click(cx.listener(|this, _, window, cx| this.show_live(window, cx)))
            }))
            .children(shows("search").then(|| {
                ui::icon_button("search", "search", keys("search"), &p)
                    .on_click(cx.listener(|this, _, window, cx| this.show_search(window, cx)))
            }))
            .children(shows("mentions").then(|| {
                ui::icon_button("mentions", "at-sign", keys("mentions"), &p)
                    .when(mentions > 0, |d| {
                        d.w_auto().px(px(5.)).gap(px(4.)).child(ui::count_badge(
                            mentions,
                            p.danger,
                            p.background,
                        ))
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.show_mentions(window, cx)))
            }))
            // Only for those who write notes, and not on stream.
            .when(shows("notes") && !hub.streaming() && !hub.noted().is_empty(), |d| {
                d.child(
                    ui::icon_button("notes", "sticky-note", keys("notes"), &p)
                        .debug_selector(|| "notes".into())
                        .on_click(cx.listener(|this, _, window, cx| this.show_notes(window, cx))),
                )
            })
            .when(moderates && shows("mod_queue"), |d| {
                d.child(
                    ui::icon_button("queue", "shield", keys("mod_queue"), &p)
                        .debug_selector(|| "queue".into())
                        .when(queued > 0, |d| {
                            d.w_auto().px(px(5.)).gap(px(4.)).child(ui::count_badge(
                                queued,
                                p.warning,
                                p.background,
                            ))
                        })
                        .on_click(cx.listener(|this, _, window, cx| this.show_queue(window, cx))),
                )
            })
            .child(
                ui::icon_button("settings", "settings", keys("settings"), &p)
                    .on_click(cx.listener(|this, _, window, cx| this.show_settings(window, cx))),
            );
        // Out of the flow, or the bar would grow to fit every tab and push the
        // buttons out of the window.
        // On Linux, the button in it doesn't ask `on_window_should_close`.
        let close = cx.listener(|this, _, window, cx| this.close_window(window, cx));
        ui::title_bar(window).h(TABS).on_close_window(close).child(
            div().relative().size_full().child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .items_center()
                            .child(
                                div()
                                    .id("tabs")
                                    .occlude()
                                    .flex()
                                    .min_w(px(0.))
                                    .overflow_x_scroll()
                                    .items_center()
                                    .gap(px(3.))
                                    .children(tabs)
                                    .child(
                                        ui::icon_button("add", "plus", keys("new_tab"), &p)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.ask_to_join(Place::Tab, window, cx)
                                            })),
                                    ),
                            )
                            // Always leaves some of the bar to move the window by.
                            .child(
                                div()
                                    .id("bar")
                                    .debug_selector(|| "bar".into())
                                    .on_drop(cx.listener(|this, dragged: &Dragged, window, cx| {
                                        this.drop_on_tabs(dragged.what, None, window, cx);
                                    }))
                                    .flex_1()
                                    .h_full()
                                    .min_w(px(40.)),
                            ),
                    )
                    .child(tools),
            ),
        )
    }

    fn chats(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let Some(tab) = self.tab() else {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .child("Which chat first?"),
                )
                .child(div().text_color(p.dim).child(
                    "Reading works right away. Sign in under Settings when you want to write.",
                ))
                .child(ui::button("first", "Add a channel", Look::Primary, &p).h(px(32.)).on_click(
                    cx.listener(|this, _, window, cx| this.ask_to_join(Place::Tab, window, cx)),
                ))
                .child(
                    ui::button("first-live", "See who is live", Look::Plain, &p)
                        .h(px(32.))
                        .on_click(cx.listener(|this, _, window, cx| this.show_live(window, cx))),
                )
                .into_any_element();
        };
        let several = tab.slots().count() > 1;
        let focused = self.focused_slot().map(Slot::id);
        let landing = self.landing.filter(|_| cx.has_active_drag() || self.incoming.is_some());
        self.cells.borrow_mut().clear();
        // Shows the half that dragged chats will take.
        let half = |place: Place| {
            div()
                .debug_selector(|| "landing".into())
                .absolute()
                .map(|d| match place {
                    Place::Left => d.left_0().top_0().h_full().w_1_2(),
                    Place::Up => d.left_0().top_0().w_full().h_1_2(),
                    Place::Down => d.left_0().bottom_0().w_full().h_1_2(),
                    Place::Right | Place::Tab => d.right_0().top_0().h_full().w_1_2(),
                })
                .border_2()
                .border_color(p.accent)
                .bg(p.accent.opacity(0.25))
        };
        let cell = |slot: &Slot| {
            let id = slot.id();
            let on = several && Some(id) == focused;
            let cells = self.cells.clone();
            let measure = move |bounds, _: &mut Window, _: &mut App| {
                cells.borrow_mut().insert(id, bounds);
            };
            let here =
                landing.filter(|(at, place)| *at == id && matches!(place, Place::Up | Place::Down));
            div()
                .relative()
                .on_drag_move(cx.listener(move |this, drag: &DragMoveEvent<Dragged>, _, cx| {
                    this.drag_chats(id, drag, cx);
                }))
                .size_full()
                .overflow_hidden()
                .border_t_2()
                .border_color(if on { p.accent } else { p.background })
                .child(gpui::canvas(measure, |_, _, _, _| ()).absolute().inset_0())
                .child(slot.draw())
                .children(here.map(|(_, place)| half(place)))
        };
        let columns = tab.columns.iter().enumerate().map(|(ix, column)| {
            let content = match column.as_slice() {
                [only] => cell(only).into_any_element(),
                many => v_resizable(("rows", tab.id * 100 + ix * 10 + many.len()))
                    .children(many.iter().map(|pane| {
                        resizable_panel().size_range(px(140.)..px(4000.)).child(cell(pane))
                    }))
                    .into_any_element(),
            };
            // A column next to this one is as high as all of it.
            let beside = landing.filter(|(at, place)| {
                matches!(place, Place::Left | Place::Right) && column.iter().any(|p| p.id() == *at)
            });
            resizable_panel().size_range(px(200.)..px(6000.)).child(
                div()
                    .relative()
                    .size_full()
                    .child(content)
                    .children(beside.map(|(_, place)| half(place))),
            )
        });
        let columns: Vec<_> = columns.collect();
        // A new ID when the number of columns changes, so they share the space again.
        let chats = h_resizable(("columns", tab.id * 100 + columns.len())).children(columns);
        div()
            .relative()
            .size_full()
            .on_drag_move(cx.listener(|this, drag: &DragMoveEvent<Dragged>, _, cx| {
                if !drag.bounds.contains(&drag.event.position) {
                    this.set_landing(None, cx);
                }
            }))
            .child(chats)
            // Above everything in the chats, so nothing in there gets in the way.
            .when(landing.is_some(), |d| {
                d.child(div().id("land").absolute().inset_0().occlude().on_drop(cx.listener(
                    |this, dragged: &Dragged, window, cx| this.land(dragged.what, window, cx),
                )))
            })
            .into_any_element()
    }

    /// The chats, and the stream beside them or above them if there is one.
    fn content(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let stage = self.stage.as_ref().map(|(stage, _)| stage);
        let Some(stage) = stage.filter(|s| s.read(cx).is_visible()) else {
            return self.chats(cx);
        };
        if stage.read(cx).is_signing_in() {
            return stage.clone().into_any_element();
        }
        let p = ui::palette(cx);
        let view = window.viewport_size();
        let side = if self.side.is_some() { SIDE_PANEL } else { px(0.) };
        let room = view.width - side;
        let columns = self.tab().map_or(1, |t| t.columns.len());
        let least = MIN_CHAT.0.max(MIN_COLUMN * columns as f32);
        let beside = room >= MIN_STREAM.0 + least;
        stage.read(cx).beside.set(beside);
        if !beside {
            // The bar above the video adds 34, the title bar 40.
            let height = (room * 9. / 16. + px(34.))
                .min(view.height - px(40.) - MIN_CHAT.1)
                .max(MIN_STREAM.1);
            return div()
                .size_full()
                .flex()
                .flex_col()
                .child(div().flex_none().w_full().h(height).child(stage.clone()))
                .child(div().flex_1().min_h(px(0.)).child(self.chats(cx)))
                .into_any_element();
        }
        let widest = room - MIN_STREAM.0;
        let width = self.chat_width.min(widest).max(least);
        let accent = p.accent;
        let left = self.hub.read(cx).settings.player.chat_left;
        div()
            .size_full()
            .flex()
            .when(left, |d| d.flex_row_reverse())
            .on_drag_move(cx.listener(move |this, drag: &DragMoveEvent<DraggedDivider>, _, cx| {
                let at = drag.event.position.x;
                let to = if left { at - drag.bounds.left() } else { drag.bounds.right() - at };
                this.drag_divider(to.min(widest).max(least), cx);
            }))
            .child(div().flex_1().min_w(px(0.)).h_full().child(stage.clone()))
            .child(
                div()
                    .id("divider")
                    .debug_selector(|| "divider".into())
                    .flex_none()
                    .w(px(5.))
                    .h_full()
                    .bg(p.border)
                    .cursor_col_resize()
                    .hover(move |s| s.bg(accent))
                    // The keyboard stays with the chat.
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_drag(DraggedDivider, |_, _, _, cx| cx.new(|_| DraggedDivider)),
            )
            .child(
                div()
                    .debug_selector(|| "chats".into())
                    .flex_none()
                    .w(width)
                    .h_full()
                    .child(self.chats(cx)),
            )
            .into_any_element()
    }

    fn side_panel(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let p = ui::palette(cx);
        let (heading, panel) = match self.side.as_ref()? {
            Side::Live(panel) => ("Live", panel.clone().into_any_element()),
            Side::Mentions(panel) => ("Mentions", panel.clone().into_any_element()),
            Side::Notes(panel) => ("Your notes", panel.clone().into_any_element()),
            Side::Queue(panel) => ("Mod queue", panel.clone().into_any_element()),
            Side::Stream(panel) => ("Your stream", panel.clone().into_any_element()),
            Side::Search(panel) => ("Chat logs", panel.clone().into_any_element()),
        };
        Some(
            div()
                .w(SIDE_PANEL)
                .flex_none()
                .flex()
                .flex_col()
                .bg(p.surface)
                .border_l_1()
                .border_color(p.border)
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .h(px(36.))
                        .pl(px(14.))
                        .pr(px(5.))
                        .font_weight(FontWeight::BOLD)
                        .child(div().flex_1().child(heading))
                        .when(matches!(self.side, Some(Side::Mentions(_))), |d| {
                            d.child(
                                ui::icon_button("as-tab", "plus", "Open as a tab", &p)
                                    .debug_selector(|| "as-tab".into())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.side = None;
                                        this.open(MENTIONS, Place::Tab, window, cx);
                                    })),
                            )
                        })
                        .child(ui::icon_button("close-side", "x", "Close", &p).on_click(
                            cx.listener(|this, _, window, cx| this.toggle_side(None, window, cx)),
                        )),
                )
                .child(div().flex_1().min_h(px(0.)).child(panel)),
        )
    }

    fn dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = ui::palette(cx);
        let card = || {
            div()
                .occlude()
                .w(px(400.))
                .p(px(18.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .rounded(px(12.))
                .shadow_lg()
        };
        let heading =
            |text: &'static str| div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(text);
        let content = if self.asking_to_close {
            let choose = |keep: bool| {
                cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
                    this.asking_to_close = false;
                    this.hub.update(cx, |hub, cx| {
                        hub.change(cx, |s| s.keep_running_in_background = Some(keep));
                    });
                    if keep { window.remove_window() } else { cx.quit() }
                })
            };
            card()
                .child(heading("Keep your chats running?"))
                .child(div().text_color(p.dim).child(
                    "They can stay connected with the window closed, so mentions still notify you and logs stay complete. You can change this in Settings.",
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(ui::button("keep", "Keep running", Look::Primary, &p).on_click(choose(true)))
                        .child(ui::button("quit", "Quit", Look::Plain, &p).on_click(choose(false))),
                )
                .into_any_element()
        } else if let Some(view) = &self.settings {
            view.clone().into_any_element()
        } else if let Some(join) = &self.join {
            let question = match join.place {
                Place::Tab => "Open a chat",
                Place::Right => "Open a chat to the right",
                Place::Down => "Open a chat below",
                Place::Left => "Open a chat on the left",
                Place::Up => "Open a chat above",
            };
            let presets = self.presets(cx).into_iter().enumerate().map(|(ix, (name, icon))| {
                let label = match icon {
                    "user" => "Your chat".to_owned(),
                    _ => title(&name).to_owned(),
                };
                let (place, hover) = (join.place, p.border);
                div()
                    .id(("preset", ix))
                    .debug_selector(move || format!("preset-{ix}"))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(26.))
                    .px(px(10.))
                    .rounded(px(13.))
                    .bg(p.raised)
                    .hover(move |s| s.bg(hover))
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .child(ui::icon(icon, if icon == "radio" { p.danger } else { p.dim }))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.join = None;
                        this.open(&name, place, window, cx);
                    }))
            });
            let presets: Vec<_> = presets.collect();
            card()
                .child(heading(question))
                .child(Input::new(&join.input))
                .children(join.problem.map(|text| div().text_color(p.danger).child(text)))
                .child(
                    div().flex().child(
                        ui::button("join", "Open", Look::Primary, &p)
                            .on_click(cx.listener(|this, _, window, cx| this.join(window, cx))),
                    ),
                )
                .when(!presets.is_empty(), |d| {
                    d.child(div().flex().flex_wrap().gap(px(6.)).children(presets))
                })
                .into_any_element()
        } else {
            return None;
        };
        let dialog = div()
            .id("dimmed")
            .key_context("Dialog")
            .track_focus(&self.dialog_focus)
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.dismiss(window, cx)))
            .occlude()
            .absolute()
            .inset_0()
            .p(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.45))
            .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx)))
            // Clicks inside the dialog must not close it.
            .child(
                div()
                    .id("dialog")
                    .debug_selector(|| "dialog".into())
                    .relative()
                    .max_h_full()
                    .max_w_full()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(content)
                    .child(ui::above(12., true)),
            );
        // Above a user popup that was dragged somewhere.
        Some(deferred(dialog).with_priority(1).into_any_element())
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let this = cx.weak_entity();
        let let_go = move |_, _, window: &mut Window, _: &mut App| {
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    this.update(cx, |this, cx| {
                        if this.hub.read(cx).carried.is_some() {
                            this.fly(event.position, window, cx);
                            return this.settle(true, window, cx);
                        }
                        let inside = Bounds::new(Point::default(), window.viewport_size());
                        if inside.contains(&event.position) {
                            this.leaving = None;
                        } else if this.leaving.is_some() {
                            this.let_go_outside(window, cx);
                        }
                    })
                    .ok();
                }
            });
        };
        let leaving = !mouse::FOLLOWS && !self.outside().is_empty() && cx.has_active_drag();
        let hint = (leaving
            || self.incoming.is_some() && self.landing.is_none() && self.spot.is_none())
        .then(|| {
            let text = match self.outside().len() {
                0 => "Let go to put it in a new tab".to_owned(),
                1 => "Let go to give this chat its own window".to_owned(),
                n => format!("Let go to give these {n} chats their own windows"),
            };
            let pill = div()
                .debug_selector(|| "leaving".into())
                .relative()
                .child(ui::above(8., false))
                .px(px(14.))
                .py(px(8.))
                .rounded(px(8.))
                .bg(p.accent)
                .text_color(p.background)
                .child(text);
            let line = div().absolute().inset_0().flex().items_center().justify_center();
            deferred(line.child(pill)).with_priority(1)
        });
        let hub = self.hub.read(cx);
        let problems = hub.problems.clone();
        let banner = (!problems.is_empty()).then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .px(px(12.))
                .py(px(6.))
                .bg(p.warning.opacity(0.16))
                .text_size(px(12.5))
                .child(ui::icon("circle-alert", p.warning))
                .child(div().flex_1().min_w(px(0.)).child(problems.join("  ")))
                .child(ui::icon_button("ok", "x", "Hide", &p).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.hub.update(cx, |hub, cx| {
                            hub.problems.clear();
                            cx.notify();
                        });
                    },
                )))
        });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(p.background)
            .text_color(p.text)
            .text_size(px(13.5))
            .key_context("Workspace")
            .track_focus(&self.focus)
            .on_drag_move(cx.listener(|this, drag: &DragMoveEvent<Dragged>, window, cx| {
                if this.hub.read(cx).carried.is_some() {
                    // Something else got to know that the button was let go.
                    if drag.event.pressed_button != Some(MouseButton::Left) {
                        return this.settle(false, window, cx);
                    }
                    return this.fly(drag.event.position, window, cx);
                }
                let inside = Bounds::new(Point::default(), window.viewport_size());
                let what = drag.drag(cx).what;
                let leaving = (!inside.contains(&drag.event.position)).then_some(what);
                if this.leaving != leaving {
                    this.leaving = leaving;
                    cx.notify();
                }
                let chats = this.outside();
                if mouse::FOLLOWS && !chats.is_empty() {
                    this.tear_off(&chats, window, cx);
                }
            }))
            .child(gpui::canvas(|_, _, _| (), let_go).absolute().size(px(0.)))
            .children(hint)
            .on_action(
                cx.listener(|this, _: &NewTab, window, cx| {
                    this.ask_to_join(Place::Tab, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &SplitRight, window, cx| {
                this.ask_to_join(Place::Right, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SplitDown, window, cx| {
                this.ask_to_join(Place::Down, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CloseChat, window, cx| {
                if this.has_dialog() {
                    this.dismiss(window, cx);
                } else if let Some(id) = this.focused_slot().map(Slot::id) {
                    this.close(id, window, cx);
                } else {
                    this.close_window(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.step(1, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                this.step(this.tabs.len().saturating_sub(1), window, cx);
            }))
            .on_action(cx.listener(|this, go: &GoToTab, window, cx| this.go_to(go.0, window, cx)))
            .on_action(cx.listener(|this, _: &PopOut, window, cx| {
                if let Some(id) = this.focused_slot().map(Slot::id) {
                    this.pop_out(id, None, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &WatchStream, _, cx| {
                if let Some(pane) = this.focused_pane().cloned() {
                    pane.update(cx, |pane, cx| pane.watch(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &ShowStream, window, cx| this.show_stream(window, cx)))
            .on_action(cx.listener(|this, _: &ShowLive, window, cx| this.show_live(window, cx)))
            .on_action(cx.listener(|this, _: &ShowNotes, window, cx| this.show_notes(window, cx)))
            .on_action(cx.listener(|this, _: &ShowSearch, window, cx| this.show_search(window, cx)))
            .on_action(
                cx.listener(|this, _: &ShowMentions, window, cx| this.show_mentions(window, cx)),
            )
            .on_action(cx.listener(|this, _: &ShowQueue, window, cx| this.show_queue(window, cx)))
            .on_action(
                cx.listener(|this, _: &ShowSettings, window, cx| this.show_settings(window, cx)),
            )
            .on_action(cx.listener(|this, _: &ShowEmotes, window, cx| {
                if let Some(pane) = this.focused_pane().cloned() {
                    pane.update(cx, |pane, cx| pane.toggle_picker(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &SelectMessage, window, cx| {
                if let Some(pane) = this.focused_pane().cloned() {
                    pane.update(cx, |pane, cx| pane.toggle_target(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &UndoModeration, _, cx| {
                this.hub.update(cx, |hub, cx| hub.undo_last(cx));
            }))
            .child(self.title_bar(window, cx))
            .children(banner)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(div().flex_1().min_w(px(0.)).h_full().child(self.content(window, cx)))
                    .children(self.side_panel(cx)),
            )
            .children(self.dialog(cx))
    }
}
