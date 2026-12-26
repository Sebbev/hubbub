//! The main window: tabs of chats side by side, plus panels and dialogs.

use crate::{
    hub::{Hub, HubEvent},
    keys::*,
    live::LivePanel,
    my_stream::StreamPanel,
    pane::{ChatPane, PaneEvent},
    panels::{MentionsPanel, NotesPanel, QueuePanel, SearchPanel, ShowUser},
    settings_view::{SettingsEvent, SettingsView},
    stage::{Stage, StageEvent},
    ui::{self, Look},
    windows,
};
use chat_core::{
    auth::Tools,
    engine::parse_channel,
    message::User,
    settings::{Tab, Workspace as Layout},
};
use gpui::{
    AnyElement, App, AppContext, Context, DragMoveEvent, Entity, EntityId, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Pixels, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, div, prelude::FluentBuilder,
    px, size,
};
use gpui_component::{
    TitleBar,
    input::{Input, InputEvent, InputState},
    resizable::{h_resizable, resizable_panel, v_resizable},
};
use std::collections::HashSet;

type Column = Vec<Entity<ChatPane>>;

struct TabView {
    /// Stays the same when tabs move, so split sizes follow along.
    id: usize,
    columns: Vec<Column>,
}

impl TabView {
    fn panes(&self) -> impl Iterator<Item = &Entity<ChatPane>> {
        self.columns.iter().flatten()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Tab,
    Right,
    Down,
}

enum Side {
    Live(Entity<LivePanel>),
    Mentions(Entity<MentionsPanel>),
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

#[derive(Clone)]
struct DraggedTab(usize, SharedString);

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        div()
            .px(px(12.))
            .py(px(5.))
            .rounded(px(6.))
            .bg(p.raised)
            .text_color(p.text)
            .text_size(px(12.5))
            .child(self.1.clone())
    }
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
            cx.subscribe_in(&hub, window, |this, _, event, window, cx| {
                if let HubEvent::Show(channel) = event {
                    this.show(channel, window, cx);
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| this.report(window, cx)),
            cx.on_release(|this, cx| {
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
                    column.iter().filter_map(|login| self.pane(login, window, cx)).collect();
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

    fn pane(
        &mut self,
        login: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<ChatPane>> {
        let pane = ChatPane::open(login, false, window, cx)?;
        let events = cx.subscribe_in(&pane, window, |this, pane, event, window, cx| match event {
            PaneEvent::Focused => {
                this.focused = Some(pane.entity_id());
                let login = pane.read(cx).login.clone();
                this.hub.update(cx, |hub, cx| hub.follow(&login, cx));
                cx.notify();
            }
            PaneEvent::Close => this.close(pane.entity_id(), window, cx),
            PaneEvent::PopOut => this.pop_out(pane.entity_id(), window, cx),
            PaneEvent::SplitRight => {
                this.focused = Some(pane.entity_id());
                this.ask_to_join(Place::Right, window, cx);
            }
        });
        self.pane_events.push((pane.entity_id(), events));
        Some(pane)
    }

    fn tab(&self) -> Option<&TabView> {
        self.tabs.get(self.active)
    }

    /// The focused chat, or else the first one in the current tab.
    pub fn focused_pane(&self) -> Option<&Entity<ChatPane>> {
        let tab = self.tab()?;
        let focused = tab.panes().find(|p| Some(p.entity_id()) == self.focused);
        focused.or_else(|| tab.panes().next())
    }

    fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.focused_pane().cloned() {
            Some(pane) => {
                self.focused = Some(pane.entity_id());
                pane.update(cx, |pane, cx| pane.focus(window, cx));
            }
            None => self.focus.focus(window, cx),
        }
        self.report(window, cx);
    }

    /// Tells the hub what this window shows, for unread counts and notifications.
    fn report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown: HashSet<String> = self
            .tab()
            .into_iter()
            .flat_map(TabView::panes)
            .map(|p| p.read(cx).login.clone())
            .collect();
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
        let logins = |c: &Column| c.iter().map(|p| p.read(cx).login.clone()).collect();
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

    pub fn open(&mut self, login: &str, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        // The hub only runs chats that are in the layout, so add it there first.
        self.hub.update(cx, |hub, cx| {
            hub.change(cx, |s| {
                s.workspace.tabs.push(Tab { columns: vec![vec![login.to_owned()]] });
            });
        });
        let Some(pane) = self.pane(login, window, cx) else { return };
        let id = pane.entity_id();
        let at = self.focused_pane().map(|p| p.entity_id());
        match (place, self.tabs.get_mut(self.active)) {
            (Place::Right, Some(tab)) => {
                let after =
                    tab.columns.iter().position(|c| c.iter().any(|p| Some(p.entity_id()) == at));
                tab.columns.insert(after.map_or(tab.columns.len(), |ix| ix + 1), vec![pane]);
            }
            (Place::Down, Some(tab)) => {
                let columns = &mut tab.columns;
                let ix = columns.iter().position(|c| c.iter().any(|p| Some(p.entity_id()) == at));
                let column = &mut columns[ix.unwrap_or(0)];
                let row = column.iter().position(|p| Some(p.entity_id()) == at);
                column.insert(row.map_or(column.len(), |ix| ix + 1), pane);
            }
            _ => {
                self.add_tab(vec![vec![pane]]);
                self.active = self.tabs.len() - 1;
            }
        }
        self.focused = Some(id);
        self.save(window, cx);
        self.focus_active(window, cx);
    }

    fn remove(&mut self, pane: EntityId) -> bool {
        let before: usize = self.tabs.iter().map(|t| t.panes().count()).sum();
        let current = self.tab().map(|t| t.id);
        for tab in &mut self.tabs {
            tab.columns.iter_mut().for_each(|c| c.retain(|p| p.entity_id() != pane));
            tab.columns.retain(|c| !c.is_empty());
        }
        self.tabs.retain(|t| !t.columns.is_empty());
        self.pane_events.retain(|(id, _)| *id != pane);
        // Stay on the same tab, or its neighbor if it is gone.
        let same = self.tabs.iter().position(|t| Some(t.id) == current);
        self.active = same.unwrap_or(self.active.min(self.tabs.len().saturating_sub(1)));
        before != self.tabs.iter().map(|t| t.panes().count()).sum::<usize>()
    }

    fn close(&mut self, pane: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if self.remove(pane) {
            self.save(window, cx);
            self.focus_active(window, cx);
        }
    }

    fn pop_out(&mut self, pane: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.tabs.iter().flat_map(TabView::panes).find(|p| p.entity_id() == pane);
        let Some(login) = found.map(|p| p.read(cx).login.clone()) else { return };
        self.remove(pane);
        let mut layout = self.layout(cx);
        if !layout.popouts.contains(&login) {
            layout.popouts.push(login.clone());
        }
        // One step, so the chat never disconnects in between.
        self.hub.update(cx, |hub, cx| hub.set_workspace(layout, cx));
        self.focus_active(window, cx);
        windows::open_popout(login, cx);
    }

    /// Goes to the tab with this chat, or opens it if it has none.
    fn show(&mut self, login: &str, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.tabs.iter().enumerate().find_map(|(ix, tab)| {
            let pane = tab.panes().find(|p| p.read(cx).login == login)?;
            Some((ix, pane.entity_id()))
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
        cx.notify();
    }

    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(join) = &mut self.join else { return };
        match parse_channel(&join.input.read(cx).value()) {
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
        let open = matches!(self.side, Some(Side::Mentions(_)));
        let side = (!open).then(|| Side::Mentions(cx.new(|_| MentionsPanel)));
        self.toggle_side(side, window, cx);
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
        cx.subscribe_in(&panel, window, |this, _, user: &User, _, cx| {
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
                let pane = self.focused_pane().map(|p| p.entity_id());
                pane.into_iter().for_each(|id| self.pop_out(id, window, cx));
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

    fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let hub = self.hub.read(cx);
        let mut tabs = Vec::new();
        for (ix, tab) in self.tabs.iter().enumerate() {
            let on = ix == self.active;
            let (mut unread, mut mentions) = (0, 0);
            let mut names = Vec::new();
            for pane in tab.panes() {
                let login = pane.read(cx).login.clone();
                if let Some(channel) = hub.channels.get(&login) {
                    unread += channel.read(cx).unread;
                    mentions += channel.read(cx).mentions;
                }
                names.push(login);
            }
            let label: SharedString = names.join(" + ").into();
            let dragged = DraggedTab(ix, label.clone());
            let (hover, drop) = (p.raised.opacity(0.6), p.accent.opacity(0.25));
            let first = tab.panes().next().map(|p| p.entity_id());
            tabs.push(
                div()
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
                    .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                    .drag_over::<DraggedTab>(move |s, _, _, _| s.bg(drop))
                    .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                        this.move_tab(dragged.0, ix, window, cx);
                    })),
            );
        }
        let (mentions, queued) = (hub.unread_mentions(cx), hub.queue.len());
        let moderates = hub.account().is_some_and(|a| a.can_moderate());
        let (streams, unseen) = (hub.account().is_some_and(|a| a.can_stream()), hub.own.unseen);
        let keys = |id: &str| {
            let shortcut = SHORTCUTS.iter().find(|s| s.id == id).expect("known shortcut");
            format!("{} ({})", shortcut.label, pretty(current(&hub.settings, shortcut)))
        };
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
            .when(streams, |d| {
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
            .child(
                ui::icon_button("live", "radio", keys("live"), &p)
                    .on_click(cx.listener(|this, _, window, cx| this.show_live(window, cx))),
            )
            .child(
                ui::icon_button("search", "search", keys("search"), &p)
                    .on_click(cx.listener(|this, _, window, cx| this.show_search(window, cx))),
            )
            .child(
                ui::icon_button("mentions", "at-sign", keys("mentions"), &p)
                    .when(mentions > 0, |d| {
                        d.w_auto().px(px(5.)).gap(px(4.)).child(ui::count_badge(
                            mentions,
                            p.danger,
                            p.background,
                        ))
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.show_mentions(window, cx))),
            )
            // Only for those who write notes, and not on stream.
            .when(!hub.streaming() && !hub.noted().is_empty(), |d| {
                d.child(
                    ui::icon_button("notes", "sticky-note", keys("notes"), &p)
                        .debug_selector(|| "notes".into())
                        .on_click(cx.listener(|this, _, window, cx| this.show_notes(window, cx))),
                )
            })
            .when(moderates, |d| {
                d.child(
                    ui::icon_button("queue", "shield", keys("mod_queue"), &p)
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
        TitleBar::new().h(px(40.)).child(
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
                                    .debug_selector(|| "bar".into())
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
        let several = tab.panes().count() > 1;
        let focused = self.focused_pane().map(|p| p.entity_id());
        let cell = |pane: &Entity<ChatPane>| {
            let on = several && Some(pane.entity_id()) == focused;
            div()
                .size_full()
                .overflow_hidden()
                .border_t_2()
                .border_color(if on { p.accent } else { p.background })
                .child(pane.clone())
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
            resizable_panel().size_range(px(200.)..px(6000.)).child(content)
        });
        let columns: Vec<_> = columns.collect();
        // A new ID when the number of columns changes, so they share the space again.
        h_resizable(("columns", tab.id * 100 + columns.len())).children(columns).into_any_element()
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
        if room < MIN_STREAM.0 + least {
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
        div()
            .size_full()
            .flex()
            .on_drag_move(cx.listener(move |this, drag: &DragMoveEvent<DraggedDivider>, _, cx| {
                let to = drag.bounds.right() - drag.event.position.x;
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
        let (title, panel) = match self.side.as_ref()? {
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
                        .child(title)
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
            let title = match join.place {
                Place::Tab => "Open a chat",
                Place::Right => "Open a chat to the right",
                Place::Down => "Open a chat below",
            };
            card()
                .child(heading(title))
                .child(Input::new(&join.input))
                .children(join.problem.map(|text| div().text_color(p.danger).child(text)))
                .child(
                    div().flex().child(
                        ui::button("join", "Open", Look::Primary, &p)
                            .on_click(cx.listener(|this, _, window, cx| this.join(window, cx))),
                    ),
                )
                .into_any_element()
        } else {
            return None;
        };
        Some(
            div()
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
                        .max_h_full()
                        .max_w_full()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(content),
                )
                .into_any_element(),
        )
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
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
                } else if let Some(id) = this.focused_pane().map(|p| p.entity_id()) {
                    this.close(id, window, cx);
                } else {
                    match this.hub.read(cx).settings.keep_running_in_background {
                        Some(true) => window.remove_window(),
                        Some(false) => cx.quit(),
                        None => this.ask_to_close(window, cx),
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.step(1, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                this.step(this.tabs.len().saturating_sub(1), window, cx);
            }))
            .on_action(cx.listener(|this, go: &GoToTab, window, cx| this.go_to(go.0, window, cx)))
            .on_action(cx.listener(|this, _: &PopOut, window, cx| {
                if let Some(id) = this.focused_pane().map(|p| p.entity_id()) {
                    this.pop_out(id, window, cx);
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
            .child(self.title_bar(cx))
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
