//! The panel for someone's own stream: what it is about, who may write, and
//! what people do for it.

use crate::{
    hub::{Hub, SignIn, human},
    panels::ShowUser,
    row::{clock, local},
    ui::{self, Look},
};
use chat_core::{
    Command, Event,
    activity::{self, Activity, What},
    auth::Tools,
    helix::{Category, ChatMode, ModAction, Modes, MyStream},
};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, EventEmitter, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Task,
    Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Sizable,
    input::{Input, InputEvent, InputState},
};
use std::time::Duration;

/// How often an open panel asks again.
const REFRESH: Duration = Duration::from_secs(30);
/// How long to wait for more letters before looking for categories.
const PAUSE: Duration = Duration::from_millis(250);

/// What is known about the user's own channel.
#[derive(Default)]
pub struct Own {
    /// ID of the account this is about.
    pub whose: String,
    pub stream: Option<MyStream>,
    pub problem: Option<String>,
    /// Waiting for Twitch to accept a new title or category.
    pub saving: bool,
    /// Where the last marker is, in seconds.
    marked: Option<u64>,
    categories: (String, Vec<Category>),
    /// Newest first.
    pub feed: Vec<Activity>,
    feed_problem: Option<String>,
    /// How much happened while the panel was closed.
    pub unseen: usize,
    /// Whether the panel is open.
    watched: bool,
}

impl Own {
    /// Forgets everything, for another account.
    pub fn restart(&mut self, whose: String) {
        *self = Self { whose, watched: self.watched, ..Default::default() };
    }
}

impl Hub {
    fn hides_activity(&self, activity: &Activity) -> bool {
        self.hidden.covers_text(&activity.user.login, activity.said())
    }

    pub fn new_activity(&mut self, activity: Activity) {
        let counts = !self.own.watched && !self.hides_activity(&activity);
        if activity::add(&mut self.own.feed, activity) && counts {
            self.own.unseen += 1;
        }
    }

    pub fn feed_works(&mut self, state: Result<(), String>) {
        self.own.feed_problem = state.err();
    }

    /// Events about the user's own channel; anything else is ignored.
    pub fn own_event(&mut self, event: Event) {
        // An answer can come after signing out.
        if self.account().is_none() {
            return;
        }
        let own = &mut self.own;
        match event {
            Event::MyStream(Ok(stream)) => {
                own.stream = Some(stream);
                own.problem = None;
            }
            Event::MyStream(Err(error)) => {
                own.problem = Some(format!("Could not see your stream: {error:#}"));
            }
            Event::StreamEdited { title, category, result } => {
                own.saving = false;
                match (result, &mut own.stream) {
                    (Ok(()), Some(stream)) => {
                        // Twitch itself can take a while to tell the new ones.
                        title.into_iter().for_each(|t| stream.title = t);
                        category.into_iter().for_each(|c| stream.category = c);
                        own.problem = None;
                    }
                    (Ok(()), None) => {}
                    (Err(error), _) => own.problem = Some(format!("Not saved: {error:#}")),
                }
            }
            Event::Categories { query, found } => own.categories = (query, found),
            Event::Marked(Ok(at)) => {
                own.marked = Some(at);
                own.problem = None;
            }
            Event::Marked(Err(error)) => own.problem = Some(format!("No marker: {error:#}")),
            Event::PastActivity(past) => {
                for activity in past {
                    activity::add(&mut own.feed, activity);
                }
            }
            _ => {}
        }
    }

    /// Whether this is about a chat mode in the user's own channel.
    pub fn own_mode(&self, channel: &str, action: &ModAction) -> Option<ChatMode> {
        match action {
            ModAction::Mode(mode) if self.account()?.login == channel => Some(*mode),
            _ => None,
        }
    }

    fn set_own_mode(&mut self, mode: ChatMode, label: &str) {
        if let Some(me) = self.account().cloned() {
            self.moderate(&me.login, Some(me.id), ModAction::Mode(mode), label.into());
        }
    }
}

pub struct StreamPanel {
    hub: Entity<Hub>,
    title: Entity<InputState>,
    category: Entity<InputState>,
    /// Picked from the list, and not saved yet.
    picked: Option<Category>,
    /// What the fields were last filled with.
    filled: Option<(String, Category)>,
    refreshing: Option<Task<()>>,
    looking: Task<()>,
    _subscriptions: [Subscription; 4],
}

impl EventEmitter<ShowUser> for StreamPanel {}

impl StreamPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        hub.update(cx, |hub, cx| {
            hub.own.watched = true;
            hub.own.unseen = 0;
            hub.own.marked = None;
            hub.own.problem = None;
            cx.notify();
        });
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Title"));
        let category = cx.new(|cx| InputState::new(window, cx).placeholder("Category"));
        let _subscriptions = [
            cx.observe_in(&hub, window, |this, _, window, cx| this.sync(window, cx)),
            cx.subscribe_in(&title, window, |this, _, event, _, cx| match event {
                InputEvent::PressEnter { .. } => this.save(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.subscribe_in(&category, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => match this.suggestions(cx).into_iter().next() {
                    Some(first) => this.pick(first, window, cx),
                    None => this.save(cx),
                },
                InputEvent::Change => this.look(cx),
                _ => {}
            }),
            cx.on_release(|this, cx| {
                this.hub.update(cx, |hub, _| hub.own.watched = false);
            }),
        ];
        let mut this = Self {
            hub,
            title,
            category,
            picked: None,
            filled: None,
            refreshing: None,
            looking: Task::ready(()),
            _subscriptions,
        };
        this.sync(window, cx);
        this
    }

    fn allowed(&self, cx: &App) -> bool {
        self.hub.read(cx).account().is_some_and(|a| a.can_stream())
    }

    /// Follows what the hub knows, without touching what is being written.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if !self.allowed(cx) {
            self.refreshing = None;
            return;
        }
        if self.refreshing.is_none() {
            self.refreshing = Some(cx.spawn(async move |this, cx| {
                while this
                    .update(cx, |this, cx| this.hub.read(cx).command(Command::LoadMyStream))
                    .is_ok()
                {
                    cx.background_executor().timer(REFRESH).await;
                }
            }));
        }
        let Some(stream) = self.hub.read(cx).own.stream.clone() else { return };
        let (old_title, old_category) = self.filled.clone().unwrap_or_default();
        if self.title.read(cx).value() == old_title && old_title != stream.title {
            self.title.update(cx, |i, cx| i.set_value(stream.title.clone(), window, cx));
        }
        if self.picked.as_ref() == Some(&stream.category) {
            self.picked = None;
        } else if self.category.read(cx).value() == old_category.name
            && self.picked.is_none()
            && old_category != stream.category
        {
            let name = stream.category.name.clone();
            self.category.update(cx, |i, cx| i.set_value(name, window, cx));
        }
        self.filled = Some((stream.title, stream.category));
    }

    /// Looks for categories that match what was written.
    fn look(&mut self, cx: &mut Context<Self>) {
        let query = self.category.read(cx).value().trim().to_owned();
        // Filling in what was picked is a change to the field as well.
        if self.picked.as_ref().is_some_and(|p| p.name.trim() == query) {
            return;
        }
        self.picked = None;
        let known = self.filled.as_ref().is_some_and(|(_, c)| c.name == query);
        self.looking = if query.is_empty() || known {
            Task::ready(())
        } else {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PAUSE).await;
                this.update(cx, |this, cx| {
                    this.hub.read(cx).command(Command::FindCategories(query));
                })
                .ok();
            })
        };
        cx.notify();
    }

    fn suggestions(&self, cx: &App) -> Vec<Category> {
        let written = self.category.read(cx).value().trim().to_owned();
        let (query, found) = &self.hub.read(cx).own.categories;
        if self.picked.is_some() || written.is_empty() || *query != written {
            return Vec::new();
        }
        match &self.filled {
            Some((_, saved)) if saved.name == written => Vec::new(),
            _ => found.iter().take(6).cloned().collect(),
        }
    }

    fn pick(&mut self, category: Category, window: &mut Window, cx: &mut Context<Self>) {
        let name = category.name.clone();
        self.category.update(cx, |input, cx| input.set_value(name, window, cx));
        self.picked = Some(category);
        cx.notify();
    }

    /// What is written but not saved, or why it can't be.
    fn changes(&self, cx: &App) -> Result<(Option<String>, Option<Category>), &'static str> {
        let Some((title, category)) = &self.filled else { return Ok((None, None)) };
        let written = self.title.read(cx).value().trim().to_owned();
        if written.is_empty() && !title.is_empty() {
            return Err("A stream needs a title.");
        }
        let name = self.category.read(cx).value().trim().to_owned();
        let picked = match &self.picked {
            Some(picked) => Some(picked.clone()),
            None if name == category.name => None,
            None if name.is_empty() => Some(Category::default()),
            None => return Err("Pick a category from the list."),
        };
        let picked = picked.filter(|p| p != category);
        Ok((Some(written).filter(|t| t != title.trim()), picked))
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Ok((title, category)) = self.changes(cx) else { return };
        if title.is_none() && category.is_none() {
            return;
        }
        self.hub.update(cx, |hub, cx| {
            if !hub.own.saving {
                hub.own.saving = true;
                hub.command(Command::EditStream { title, category });
                cx.notify();
            }
        });
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((title, category)) = self.filled.clone() else { return };
        self.picked = None;
        self.title.update(cx, |i, cx| i.set_value(title, window, cx));
        self.category.update(cx, |i, cx| i.set_value(category.name, window, cx));
        cx.notify();
    }

    fn about(&self, stream: &MyStream, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let own = &self.hub.read(cx).own;
        let (saving, marked) = (own.saving, own.marked);
        let now = chrono::Utc::now();
        let live = stream.on_air.as_ref().map(|air| {
            let since = chrono::DateTime::parse_from_rfc3339(&air.since).ok();
            let minutes =
                since.map_or(0, |s| now.signed_duration_since(s).num_minutes().max(0) as u32);
            let viewers = if air.viewers == 1 { "viewer" } else { "viewers" };
            format!("{} · {} {viewers}", human(minutes * 60), air.viewers)
        });
        let marker = live.is_some().then(|| {
            let hint = "Marks this moment, so you find it again in the recording";
            ui::icon_button("marker", "bookmark", hint, &p)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.hub.read(cx).command(Command::AddMarker);
                }))
                .debug_selector(|| "marker".into())
        });
        let state = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .h(px(26.))
            .child(div().flex_none().size(px(8.)).rounded(px(4.)).bg(if live.is_some() {
                p.danger
            } else {
                p.dim
            }))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(if live.is_some() {
                "Live"
            } else {
                "Offline"
            }))
            .children(live.map(|text| div().text_color(p.dim).child(text)))
            .child(div().flex_1())
            .children(marker);
        let suggestions = self.suggestions(cx).into_iter().enumerate().map(|(ix, category)| {
            let hover = p.raised;
            div()
                .id(("category", ix))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(5.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(category.name.clone())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.pick(category.clone(), window, cx);
                }))
        });
        let suggestions: Vec<_> = suggestions.collect();
        let changes = self.changes(cx);
        let hint = changes.as_ref().err().copied();
        let changed = !matches!(changes, Ok((None, None)));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(state)
            .children(marked.map(|at| {
                let at = format!("Marked at {}:{:02}:{:02}", at / 3600, at / 60 % 60, at % 60);
                div().text_size(px(12.)).text_color(p.success).child(at)
            }))
            .child(
                div()
                    .debug_selector(|| "stream-title".into())
                    .child(Input::new(&self.title).small().disabled(saving)),
            )
            .child(
                div()
                    .debug_selector(|| "stream-category".into())
                    .child(Input::new(&self.category).small().disabled(saving)),
            )
            .when(!suggestions.is_empty(), |d| {
                d.child(
                    div()
                        .p(px(3.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(p.border)
                        .bg(p.background)
                        .children(suggestions),
                )
            })
            .children(hint.map(|h| div().text_size(px(12.)).text_color(p.dim).child(h)))
            .when(changed, |d| {
                let label = if saving { "Saving…" } else { "Save" };
                d.child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(
                            ui::button("save-stream", label, Look::Primary, &p)
                                .when(hint.is_some() || saving, |b| b.opacity(0.5))
                                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                        )
                        .child(
                            ui::button("undo-stream", "Undo", Look::Plain, &p)
                                .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx))),
                        ),
                )
            })
            .child(self.modes(stream.modes, cx))
    }

    /// Who may write, each as a switch.
    fn modes(&self, now: Modes, cx: &App) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let time = |name: &str, set: Option<u32>, scale: u32| match set {
            Some(n) if n > 0 => format!("{name} {}", human(n.saturating_mul(scale))),
            _ => name.to_owned(),
        };
        let (slow, followers) = (now.slow.is_none(), now.followers.is_none());
        let switches = [
            ("Slow", time("Slow", now.slow, 1), !slow, ChatMode::Slow(slow.then_some(30))),
            (
                "Followers",
                time("Followers", now.followers, 60),
                !followers,
                ChatMode::Followers(followers.then_some(10)),
            ),
            ("Subs", "Subs".into(), now.subscribers, ChatMode::Subscribers(!now.subscribers)),
            ("Emotes", "Emotes".into(), now.emotes, ChatMode::Emotes(!now.emotes)),
            ("Unique", "Unique".into(), now.unique, ChatMode::Unique(!now.unique)),
        ];
        let buttons = switches.into_iter().map(|(name, label, on, mode)| {
            let hub = self.hub.clone();
            let said = format!("{name} mode {}", if on { "off" } else { "on" });
            ui::button(name, label, if on { Look::Primary } else { Look::Plain }, &p)
                .debug_selector(move || format!("mode-{name}"))
                .on_click(move |_, _, cx| hub.update(cx, |hub, _| hub.set_own_mode(mode, &said)))
        });
        div()
            .child(div().pb(px(5.)).text_size(px(12.)).text_color(p.dim).child("Chat modes"))
            .child(div().flex().flex_wrap().gap(px(5.)).children(buttons))
    }

    fn row(&self, ix: usize, activity: &Activity, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let (icon, color) = match activity.what {
            What::Followed => ("heart", p.danger),
            What::Subscribed { .. } | What::Resubscribed { .. } => ("star", p.accent),
            What::Gifted { .. } => ("gift", p.accent),
            What::Cheered { .. } => ("gem", p.warning),
            What::Raided { .. } => ("users", p.success),
            What::Redeemed { .. } => ("sparkles", p.dim),
        };
        let today = chrono::Local::now().timestamp_millis() - activity.at_ms < 12 * 3_600_000;
        let time =
            if today { clock(activity.at_ms) } else { local(activity.at_ms, "%-d %b %H:%M") };
        let said = Some(activity.said().to_owned()).filter(|s| !s.is_empty());
        let (user, hover) = (activity.user.clone(), p.raised);
        div()
            .id(("activity", ix))
            .debug_selector(move || format!("activity-{ix}"))
            .flex()
            .gap(px(9.))
            .px(px(8.))
            .py(px(6.))
            .rounded(px(8.))
            .child(ui::icon(icon, color).mt(px(3.)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_x(px(4.))
                            .child(div().font_weight(FontWeight::BOLD).child(user.name.clone()))
                            .child(activity.did()),
                    )
                    .children(said.map(|s| div().text_size(px(12.5)).text_color(p.dim).child(s))),
            )
            .child(div().flex_none().text_size(px(11.5)).text_color(p.dim).child(time))
            .when(!user.login.is_empty(), |d| {
                d.cursor_pointer().hover(move |s| s.bg(hover)).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let me = this.hub.read(cx).account().map(|a| a.login.clone());
                        me.into_iter().for_each(|channel| {
                            cx.emit(ShowUser { channel, user: user.clone() });
                        });
                    },
                ))
            })
            .into_any_element()
    }

    /// For those who haven't turned this on.
    fn invite(&self, cx: &App) -> AnyElement {
        let p = ui::palette(cx);
        let hub = self.hub.read(cx);
        if hub.sign_in == SignIn::Waiting {
            return ui::empty("Waiting for Twitch", "Finish signing in to go on.", &p);
        }
        let hint = "Change your title and category, set who may write, and see follows, subs, bits, raids and channel points as they happen. It needs a few more permissions.";
        let tools = hub.account().map(|a| a.tools()).unwrap_or_default();
        let hub = self.hub.clone();
        let turn_on = ui::button("stream-tools", "Turn on streamer tools", Look::Primary, &p)
            .debug_selector(|| "stream-tools".into())
            .on_click(move |_, _, cx| {
                let tools = Tools { streamer: true, ..tools };
                hub.update(cx, |hub, cx| hub.start_sign_in(tools, cx));
            });
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(ui::empty("For your own stream", hint, &p))
            .child(turn_on)
            .into_any_element()
    }
}

impl Render for StreamPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.allowed(cx) {
            return self.invite(cx);
        }
        let p = ui::palette(cx);
        let hub = self.hub.read(cx);
        let own = &hub.own;
        let feed: Vec<_> = own.feed.iter().filter(|a| !hub.hides_activity(a)).cloned().collect();
        let (stream, problem) = (own.stream.clone(), own.problem.clone());
        let feed_problem = own.feed_problem.clone();
        let warn = |text: String| div().text_size(px(12.)).text_color(p.warning).child(text);
        let rows: Vec<_> = feed.iter().enumerate().map(|(ix, a)| self.row(ix, a, cx)).collect();
        let empty = rows.is_empty().then(|| {
            let hint = "Follows, subs, bits, raids and channel points show up here while Hubbub is running.";
            ui::empty("Nothing yet", hint, &p)
        });
        let loading = stream.is_none() && problem.is_none();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(8.))
                    .px(px(14.))
                    .pb(px(12.))
                    .border_b_1()
                    .border_color(p.border)
                    .children(stream.map(|s| self.about(&s, cx)))
                    .when(loading, |d| d.child(div().text_color(p.dim).child("Loading…")))
                    .children(problem.map(warn)),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(14.))
                    .pt(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .child("Activity")
                    .children(feed_problem.map(warn)),
            )
            .child(
                div()
                    .id("feed")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p(px(6.))
                    .children(rows)
                    .children(empty),
            )
            .into_any_element()
    }
}
