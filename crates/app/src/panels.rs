//! The panels beside the chats: mentions, notes, the mod queue and log search.

use crate::{
    hub::{Hub, HubEvent, QueueItem},
    row::{clock, local},
    ui::{self, Look},
};
use chat_core::{
    logs::{self, LogEntry, Query},
    message::User,
};
use gpui::{
    AppContext, Context, Entity, EventEmitter, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, StatefulInteractiveElement, Styled,
    Subscription, Task, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Sizable,
    input::{Input, InputEvent, InputState},
};
use std::time::Duration;

/// Open a user card in the given channel.
pub struct ShowUser {
    pub channel: String,
    pub user: User,
}

// Mentions

pub struct MentionsPanel;

impl Render for MentionsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let hub = Hub::global(cx);
        let signed_in = hub.read(cx).account().is_some();
        let mentions = hub.read(cx).mentions.iter().filter(|m| !m.row.hidden.get());
        let items: Vec<_> = mentions.cloned().collect();
        let hover = p.raised;
        let rows = items.iter().enumerate().map(|(ix, mention)| {
            let message = mention.row.message.borrow();
            let channel = mention.channel.clone();
            div()
                .id(("mention", ix))
                .p(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(p.dim)
                        .child(div().text_color(p.accent).child(format!("#{}", mention.channel)))
                        .child(clock(message.at_ms)),
                )
                .child(
                    div()
                        .child(div().font_weight(FontWeight::BOLD).child(message.user.name.clone()))
                        .child(message.text.clone()),
                )
                .on_click(move |_, _, cx| {
                    let show = HubEvent::Show(channel.clone());
                    Hub::global(cx).update(cx, |_, cx| cx.emit(show));
                })
        });
        let hint = if signed_in {
            "When someone writes your name or one of your keywords, it shows up here."
        } else {
            "Sign in to catch your name, or add keywords in Settings."
        };
        div()
            .id("mentions")
            .size_full()
            .overflow_y_scroll()
            .p(px(6.))
            .children(rows)
            .when(items.is_empty(), |d| d.child(ui::empty("No mentions yet", hint, &p)))
    }
}

// Notes

pub struct NotesPanel {
    pub find: Entity<InputState>,
    /// The ID of whose note goes away with one more click.
    removing: Option<String>,
    _subscriptions: [Subscription; 2],
}

/// Open their user card.
impl EventEmitter<User> for NotesPanel {}

impl NotesPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search names and notes"));
        let _subscriptions = [
            cx.observe(&Hub::global(cx), |_, _, cx| cx.notify()),
            cx.subscribe(&find, |this, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.removing = None;
                    cx.notify();
                }
            }),
        ];
        Self { find, removing: None, _subscriptions }
    }

    fn remove(&mut self, user: &User, cx: &mut Context<Self>) {
        if self.removing.as_ref() == Some(&user.id) {
            self.removing = None;
            Hub::global(cx).update(cx, |hub, cx| hub.set_note(user, "", cx));
        } else {
            self.removing = Some(user.id.clone());
        }
        cx.notify();
    }

    /// The ones with every word that is searched for.
    fn found(&self, cx: &Context<Self>) -> Vec<(User, String)> {
        let words = self.find.read(cx).value().to_lowercase();
        let matches = |(user, note): &(User, &str)| {
            let all = format!("{} {} {note}", user.name, user.login).to_lowercase();
            words.split_whitespace().all(|word| all.contains(word))
        };
        let noted = Hub::global(cx).read(cx).noted().into_iter().filter(matches);
        noted.map(|(user, note)| (user, note.to_owned())).collect()
    }
}

impl Render for NotesPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let hub = Hub::global(cx).read(cx);
        if hub.streaming() {
            let hint = "Turn off streamer mode in Settings, Notifications to see them.";
            return ui::empty("Hidden while you stream", hint, &p).into_any_element();
        }
        if hub.noted().is_empty() {
            let hint = "Click a name in the chat to write down something about them. \
                        Only you can see it.";
            return ui::empty("No notes yet", hint, &p).into_any_element();
        }
        // The card is part of a chat.
        let any_chat = !hub.channels.is_empty();
        let found = self.found(cx);
        let (none, hover) = (found.is_empty(), p.raised);
        let rows = found.into_iter().enumerate().map(|(ix, (user, note))| {
            let sure = self.removing.as_ref() == Some(&user.id);
            let whose = user.clone();
            let remove = if sure {
                ui::button(("forget", ix), "Really remove?", Look::Danger, &p)
            } else {
                ui::icon_button(("forget", ix), "trash", "Remove the note", &p)
            };
            let remove = remove.debug_selector(move || format!("forget-{ix}")).on_click(
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.remove(&whose, cx);
                }),
            );
            div()
                .id(("note", ix))
                .debug_selector(move || format!("note-{ix}"))
                .flex()
                .gap(px(8.))
                .p(px(10.))
                .rounded(px(8.))
                .hover(move |s| s.bg(hover))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(div().font_weight(FontWeight::BOLD).child(user.name.clone()))
                        .child(note),
                )
                .child(div().flex_none().child(remove))
                .when(any_chat && !user.login.is_empty(), |d| {
                    d.cursor_pointer()
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(user.clone())))
                })
        });
        let rows: Vec<_> = rows.collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().p(px(10.)).child(Input::new(&self.find).small().cleanable(true)))
            .child(
                div()
                    .id("notes")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .px(px(6.))
                    .children(rows)
                    .when(none, |d| {
                        d.child(ui::empty("Nothing found", "No name or note has those words.", &p))
                    }),
            )
            .into_any_element()
    }
}

// Mod queue

pub struct QueuePanel {
    pub focus: FocusHandle,
    picked: usize,
    _hub: Subscription,
}

impl EventEmitter<ShowUser> for QueuePanel {}

impl QueuePanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        let _hub = cx.observe(&hub, |_, _, cx| cx.notify());
        Self { focus: cx.focus_handle(), picked: 0, _hub }
    }

    fn resolve(&mut self, item: &QueueItem, approve: bool, cx: &mut Context<Self>) {
        Hub::global(cx).update(cx, |hub, cx| hub.resolve(item, approve, cx));
        let left = Hub::global(cx).read(cx).queue.len();
        self.picked = self.picked.min(left.saturating_sub(1));
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.platform || modifiers.control || modifiers.alt {
            return;
        }
        let hub = Hub::global(cx).read(cx);
        // Nobody should decide on what they can't see.
        if hub.streaming() {
            return;
        }
        let queue = &hub.queue;
        let Some(item) = queue.get(self.picked).cloned() else { return };
        let last = queue.len() - 1;
        match event.keystroke.key.as_str() {
            "up" | "k" => self.picked = self.picked.saturating_sub(1),
            "down" | "j" => self.picked = (self.picked + 1).min(last),
            "u" => {
                cx.emit(ShowUser { channel: item.channel().login.clone(), user: item.user() });
            }
            "a" if !event.is_held => self.resolve(&item, true, cx),
            "d" if !event.is_held => self.resolve(&item, false, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for QueuePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let hub = Hub::global(cx).read(cx);
        let account = hub.account();
        let can_moderate = account.is_some_and(|a| a.can_moderate());
        let waiting = hub.queue.len();
        let queue = if hub.streaming() { Vec::new() } else { hub.queue.clone() };
        let (problem, streaming) = (hub.queue_problem.clone(), hub.streaming());
        let covered = hub.moderated.len();
        self.picked = self.picked.min(queue.len().saturating_sub(1));
        let items = queue.iter().enumerate().map(|(ix, item)| {
            let picked = ix == self.picked;
            let (kind, detail, text, yes, no) = match item {
                QueueItem::Held(h) => ("AutoMod", h.reason.clone(), &h.text, "Allow", "Deny"),
                QueueItem::Unban(r) => {
                    ("Unban request", String::new(), &r.text, "Unban", "Keep ban")
                }
            };
            let decide = |label: &'static str, approve: bool, look: Look| {
                let item = item.clone();
                ui::button((label, ix), label, look, &p)
                    .on_click(cx.listener(move |this, _, _, cx| this.resolve(&item, approve, cx)))
            };
            let (channel, user) = (item.channel().login.clone(), item.user());
            div()
                .id(("queued", ix))
                .p(px(10.))
                .mb(px(6.))
                .rounded(px(8.))
                .border_1()
                .border_color(if picked { p.accent } else { p.border })
                .bg(p.background)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.picked = ix;
                    this.focus.focus(window, cx);
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(p.dim)
                        .child(div().text_color(p.accent).child(format!("#{channel}")))
                        .child(div().text_color(p.warning).child(kind))
                        .child(detail),
                )
                .child(
                    div()
                        .id(("queued-user", ix))
                        .pt(px(3.))
                        .font_weight(FontWeight::BOLD)
                        .cursor_pointer()
                        .child(user.name.clone())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(ShowUser { channel: channel.clone(), user: user.clone() });
                        })),
                )
                .child(div().pb(px(8.)).child(text.clone()))
                .child(
                    div().flex().gap(px(6.)).child(decide(yes, true, Look::Primary)).child(decide(
                        no,
                        false,
                        Look::Danger,
                    )),
                )
        });
        let items: Vec<_> = items.collect();
        let empty = items.is_empty().then(|| match (can_moderate, covered) {
            (true, _) if streaming => ui::empty(
                "Hidden while you stream",
                format!("{waiting} waiting. Turn off streamer mode in Settings, Notifications to see them."),
                &p,
            ),
            (true, 0) => ui::empty("Loading your channels…", "", &p),
            (true, n) => ui::empty(
                "All clear",
                format!("Watching {n} channels for held messages and unban requests."),
                &p,
            ),
            _ => ui::empty(
                "Mod tools are off",
                "Sign in with mod tools under Settings, Account to see held messages and unban requests from every channel you moderate.",
                &p,
            ),
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .key_context("Queue")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .children(problem.map(|text| {
                div().px(px(12.)).py(px(8.)).text_size(px(12.)).text_color(p.warning).child(text)
            }))
            .child(
                div()
                    .id("queue")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p(px(8.))
                    .children(items)
                    .children(empty),
            )
            .when(!queue.is_empty(), |d| {
                d.child(
                    div()
                        .px(px(12.))
                        .py(px(8.))
                        .border_t_1()
                        .border_color(p.border)
                        .text_size(px(11.5))
                        .text_color(p.dim)
                        .child("↑ ↓ pick   A allow   D deny   U user"),
                )
            })
    }
}

// Log search

pub struct SearchPanel {
    pub text: Entity<InputState>,
    user: Entity<InputState>,
    channel: Option<String>,
    results: Vec<LogEntry>,
    problem: Option<String>,
    search: Option<Task<()>>,
    _inputs: Vec<Subscription>,
}

const RESULTS: usize = 200;

impl SearchPanel {
    pub fn new(channel: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| InputState::new(window, cx).placeholder("Search messages"));
        let user = cx.new(|cx| InputState::new(window, cx).placeholder("Written by"));
        let changed =
            |this: &mut Self, _: Entity<InputState>, event: &InputEvent, cx: &mut Context<Self>| {
                if matches!(event, InputEvent::Change) {
                    this.search(cx);
                }
            };
        let _inputs = vec![cx.subscribe(&text, changed), cx.subscribe(&user, changed)];
        let (results, problem) = (Vec::new(), None);
        let mut this = Self { text, user, channel, results, problem, search: None, _inputs };
        this.search(cx);
        this
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let user = self.user.read(cx).value().trim().to_owned();
        let query = Query {
            channel: self.channel.clone(),
            user: (!user.is_empty()).then_some(user),
            text: self.text.read(cx).value().to_string(),
            limit: RESULTS,
        };
        let path = Hub::global(cx).read(cx).paths.logs.clone();
        // Replacing the task cancels the previous search.
        self.search = Some(cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            executor.timer(Duration::from_millis(120)).await;
            let found = executor.spawn(async move { logs::search(&path, &query) }).await;
            this.update(cx, |this, cx| {
                match found {
                    Ok(results) => (this.results, this.problem) = (results, None),
                    Err(error) => this.problem = Some(format!("{error:#}")),
                }
                cx.notify();
            })
            .ok();
        }));
    }
}

impl Render for SearchPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let this = cx.entity();
        let channels = Hub::global(cx).read(cx).channels.keys().cloned().collect::<Vec<_>>();
        let options = std::iter::once((None, "All channels".into()))
            .chain(channels.into_iter().map(|c| (Some(c.clone()), c.into())));
        let rows = self.results.iter().map(|entry| {
            div()
                .py(px(6.))
                .border_b_1()
                .border_color(p.border.opacity(0.5))
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .text_size(px(11.5))
                        .text_color(p.dim)
                        .child(format!("#{}", entry.channel))
                        .child(local(entry.at_ms, "%-d %b %Y %H:%M"))
                        .when(entry.deleted, |d| {
                            d.child(div().text_color(p.danger).child("removed"))
                        }),
                )
                .child(
                    div()
                        .child(div().font_weight(FontWeight::BOLD).child(entry.name.clone()))
                        .child(entry.text.clone()),
                )
        });
        let status = match (&self.problem, self.results.len()) {
            (Some(problem), _) => problem.clone(),
            (None, RESULTS) => {
                format!("Showing the newest {RESULTS}. Add words to narrow it down.")
            }
            (None, n) => format!("{n} messages"),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(10.))
            .child(Input::new(&self.text).small().cleanable(true))
            .child(Input::new(&self.user).small().cleanable(true))
            .child(div().id("where").max_h(px(92.)).overflow_y_scroll().child(ui::choices(
                "channel",
                options,
                &self.channel,
                &p,
                move |channel, cx| {
                    this.update(cx, |this, cx| {
                        this.channel = channel;
                        this.search(cx);
                    });
                },
            )))
            .child(div().text_size(px(11.5)).text_color(p.dim).child(status))
            .child(
                div().id("results").flex_1().min_h(px(0.)).overflow_y_scroll().children(rows).when(
                    self.results.is_empty(),
                    |d| {
                        let hint = "Logs start from the moment a chat is open here.";
                        d.child(ui::empty("Nothing found", hint, &p))
                    },
                ),
            )
    }
}
