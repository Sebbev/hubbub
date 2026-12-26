//! Polls and predictions in the panel for someone's own stream.

use crate::{
    hub::{Hub, human},
    live::short,
    my_stream::Own,
    ui::{self, Look},
};
use chat_core::{
    Command,
    helix::ShowAction,
    now_ms,
    vote::{CHOICE_LIMIT, Ending, NewVote, Vote, VoteKind, VoteState},
};
use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Subscription, Task, Window, div,
    prelude::FluentBuilder, px, relative,
};
use gpui_component::{
    Sizable,
    input::{Input, InputEvent, InputState},
};
use std::time::Duration;

const LENGTHS: [u32; 5] = [30, 60, 120, 300, 600];

impl Own {
    /// Takes in how a poll or prediction is now. One that was over before
    /// Hubbub saw it run isn't shown.
    pub fn new_vote(&mut self, vote: Vote) {
        let at = self.votes.iter().position(|v| v.kind == vote.kind);
        match at.map(|at| &mut self.votes[at]) {
            // Answers and events can overtake each other.
            Some(old) if old.id == vote.id => {
                if vote.state >= old.state {
                    *old = vote;
                }
            }
            Some(old) if !vote.is_over() => *old = vote,
            // Something newer has come and gone, so this one can't still run.
            Some(old) if !old.is_over() && old.ends_at_ms < now_ms() => {
                self.votes.retain(|v| v.kind != vote.kind);
            }
            None if !vote.is_over() => self.votes.push(vote),
            _ => {}
        }
    }

    fn running(&self, kind: VoteKind) -> bool {
        self.votes.iter().any(|v| v.kind == kind && !v.is_over())
    }
}

pub struct VotePanel {
    hub: Entity<Hub>,
    /// What is being written, if anything.
    writing: Option<VoteKind>,
    title: Entity<InputState>,
    /// As many as a prediction can have. Only those in use are shown.
    choices: Vec<Entity<InputState>>,
    seconds: u32,
    /// IDs of a prediction and the outcome picked for it, not sent yet.
    picked: Option<(String, String)>,
    /// Redraws every second while something counts down.
    _ticking: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl VotePanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Question"));
        let choices: Vec<_> = (1..=VoteKind::Prediction.max_choices())
            .map(|n| cx.new(|cx| InputState::new(window, cx).placeholder(format!("Choice {n}"))))
            .collect();
        let mut _subscriptions =
            vec![cx.observe_in(&hub, window, |this, _, window, cx| this.sync(window, cx))];
        for input in std::iter::once(&title).chain(&choices) {
            _subscriptions.push(cx.subscribe(input, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
        }
        let _ticking = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let tick = this.update(cx, |this: &mut Self, cx| {
                    let votes = &this.hub.read(cx).own.votes;
                    if votes.iter().any(|v| v.state == VoteState::Open) {
                        cx.notify();
                    }
                });
                if tick.is_err() {
                    return;
                }
            }
        });
        Self {
            hub,
            writing: None,
            title,
            choices,
            seconds: 120,
            picked: None,
            _ticking,
            _subscriptions,
        }
    }

    /// Puts the form away once what was written has started.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.writing.is_some_and(|kind| self.hub.read(cx).own.running(kind)) {
            self.writing = None;
            for input in std::iter::once(&self.title).chain(&self.choices) {
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
        }
        cx.notify();
    }

    fn write(&mut self, kind: VoteKind, window: &mut Window, cx: &mut Context<Self>) {
        self.writing = (self.writing != Some(kind)).then_some(kind);
        if self.writing.is_some() {
            self.title.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    /// The fields to show: one more than what is filled in.
    fn fields(&self, kind: VoteKind, cx: &App) -> &[Entity<InputState>] {
        let used = |i: &Entity<InputState>| !i.read(cx).value().trim().is_empty();
        let filled = self.choices.iter().rposition(used).map_or(0, |at| at + 1);
        &self.choices[..(filled + 1).clamp(2, kind.max_choices())]
    }

    /// What is written, or what is wrong with it. Nothing is wrong with a form
    /// that isn't finished, so that reason is empty.
    fn written(&self, kind: VoteKind, cx: &App) -> Result<NewVote, String> {
        let text = |i: &Entity<InputState>| i.read(cx).value().trim().to_owned();
        let title = text(&self.title);
        let choices: Vec<_> =
            self.fields(kind, cx).iter().map(text).filter(|c| !c.is_empty()).collect();
        let (length, limit) = (title.chars().count(), kind.title_limit());
        if length > limit {
            return Err(format!("The question has {length} of {limit} characters."));
        }
        if let Some(long) = choices.iter().find(|c| c.chars().count() > CHOICE_LIMIT) {
            return Err(format!("\"{long}\" is longer than {CHOICE_LIMIT} characters."));
        }
        if title.is_empty() || choices.len() < 2 {
            return Err(String::new());
        }
        Ok(NewVote { kind, title, choices, seconds: self.seconds })
    }

    fn start(&mut self, kind: VoteKind, cx: &mut Context<Self>) {
        let Ok(new) = self.written(kind, cx) else { return };
        self.hub.update(cx, |hub, cx| {
            if !hub.own.starting {
                hub.own.starting = true;
                hub.command(Command::Show(ShowAction::StartVote(new)));
                cx.notify();
            }
        });
    }

    fn end(&mut self, id: String, how: Ending, cx: &mut Context<Self>) {
        self.hub.read(cx).command(Command::Show(ShowAction::EndVote { id, how }));
        cx.notify();
    }

    fn form(&self, kind: VoteKind, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let small = |text: String| div().text_size(px(12.)).text_color(p.dim).child(text);
        let starting = self.hub.read(cx).own.starting;
        let written = self.written(kind, cx);
        let ready = written.is_ok() && !starting;
        let problem = written.err().filter(|w| !w.is_empty());
        let fields = self.fields(kind, cx).iter().enumerate().map(|(ix, input)| {
            div()
                .debug_selector(move || format!("choice-{ix}"))
                .child(Input::new(input).small().disabled(starting))
        });
        let fields: Vec<_> = fields.collect();
        let lengths = LENGTHS.map(|seconds| {
            let look = if self.seconds == seconds { Look::Primary } else { Look::Plain };
            ui::button(("length", seconds as usize), human(seconds), look, &p)
                .debug_selector(move || format!("length-{seconds}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.seconds = seconds;
                    cx.notify();
                }))
        });
        let (label, how_long) = match kind {
            VoteKind::Poll => ("Start poll", "Viewers can vote for:"),
            VoteKind::Prediction => ("Start prediction", "Viewers can join for:"),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .debug_selector(|| "question".into())
                    .child(Input::new(&self.title).small().disabled(starting)),
            )
            .children(fields)
            .child(small(how_long.into()))
            .child(div().flex().flex_wrap().gap(px(5.)).children(lengths))
            .children(problem.map(|t| div().text_size(px(12.)).text_color(p.warning).child(t)))
            .child(
                div().flex().child(
                    ui::button("start-vote", label, Look::Primary, &p)
                        .debug_selector(|| "start-vote".into())
                        .when(!ready, |b| b.opacity(0.5))
                        .on_click(cx.listener(move |this, _, _, cx| this.start(kind, cx))),
                ),
            )
    }

    fn card(&self, vote: &Vote, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let small = |text: String| div().text_size(px(12.)).text_color(p.dim).child(text);
        let poll = vote.kind == VoteKind::Poll;
        let total = vote.total();
        let most = vote.choices.iter().map(|c| c.count).max().unwrap_or_default();
        let picking = vote.state == VoteState::Locked;
        let picked = self.picked.as_ref().filter(|(id, _)| picking && *id == vote.id);
        let picked =
            vote.choices.iter().find(|c| picked.is_some_and(|(_, choice)| *choice == c.id));
        let state = match vote.state {
            VoteState::Open => {
                let left = u64::try_from(vote.ends_at_ms - now_ms()).unwrap_or_default() / 1000;
                match left {
                    0 => "Closing…".into(),
                    _ => format!("{}:{:02} left", left / 60, left % 60),
                }
            }
            VoteState::Locked => "Locked".into(),
            VoteState::Over => "Over".into(),
            VoteState::Canceled => "Canceled".into(),
        };
        let rows = vote.choices.iter().enumerate().map(|(ix, choice)| {
            let won = if poll {
                vote.is_over() && most > 0 && choice.count == most
            } else {
                vote.winner.as_ref() == Some(&choice.id)
            };
            let marked = won || picked.is_some_and(|c| c.id == choice.id);
            let part = if total == 0 { 0. } else { choice.count as f32 / total as f32 };
            let count = match (poll, choice.people) {
                (true, _) => format!("{} · {:.0}%", short(choice.count), part * 100.),
                (false, 1) => {
                    format!("1 viewer · {} pts · {:.0}%", short(choice.count), part * 100.)
                }
                (false, n) => {
                    format!(
                        "{} viewers · {} pts · {:.0}%",
                        short(n),
                        short(choice.count),
                        part * 100.
                    )
                }
            };
            let pick = (vote.id.clone(), choice.id.clone());
            let kind = if poll { "poll" } else { "prediction" };
            div()
                .id((kind, ix))
                .debug_selector(move || format!("{kind}-{ix}"))
                .relative()
                .overflow_hidden()
                .rounded(px(5.))
                .border_1()
                .border_color(if marked { p.accent } else { p.border })
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(relative(part))
                        .bg(p.accent.opacity(if marked { 0.35 } else { 0.15 })),
                )
                .child(
                    div()
                        .relative()
                        .flex()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(3.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .when(marked, |d| d.font_weight(FontWeight::BOLD))
                                .child(choice.title.clone()),
                        )
                        .child(small(count).flex_none()),
                )
                .when(picking, |d| {
                    d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                        this.picked = Some(pick.clone());
                        cx.notify();
                    }))
                })
        });
        let rows: Vec<_> = rows.collect();
        let action = |id: &'static str, label: String, look: Look, how: Ending| {
            let vote = vote.id.clone();
            ui::button(id, label, look, &p).debug_selector(move || id.into()).on_click(
                cx.listener(move |this, _, _, cx| this.end(vote.clone(), how.clone(), cx)),
            )
        };
        let cancel =
            || action("cancel-vote", "Cancel and refund".into(), Look::Danger, Ending::Cancel);
        let buttons = match (vote.state, poll) {
            (VoteState::Open, true) => {
                vec![action("end-poll", "End now".into(), Look::Plain, Ending::EndPoll)]
            }
            (VoteState::Open, false) => {
                vec![action("lock", "Lock now".into(), Look::Plain, Ending::Lock), cancel()]
            }
            (VoteState::Locked, _) => {
                let won = picked.map(|c| {
                    let label = format!("Pay out \"{}\"", c.title);
                    action("pay-out", label, Look::Primary, Ending::Won(c.id.clone()))
                });
                won.into_iter().chain([cancel()]).collect()
            }
            _ => Vec::new(),
        };
        let hint = match picked {
            _ if !picking => None,
            None => Some("Click what happened."),
            Some(_) => Some("Paying out can't be undone."),
        };
        let kind = vote.kind;
        let close = vote.is_over().then(|| {
            let id = if poll { "close-poll" } else { "close-prediction" };
            ui::icon_button(id, "x", "Close", &p).debug_selector(move || id.into()).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.hub.update(cx, |hub, cx| {
                        hub.own.votes.retain(|v| v.kind != kind);
                        cx.notify();
                    });
                }),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .p(px(8.))
            .rounded(px(6.))
            .bg(p.raised.opacity(0.4))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(vote.title.clone()),
                    )
                    .child(small(state).flex_none())
                    .children(close),
            )
            .children(rows)
            .children(hint.map(|h| small(h.into())))
            .when(!buttons.is_empty(), |d| {
                d.child(div().flex().flex_wrap().gap(px(5.)).children(buttons))
            })
    }
}

impl Render for VotePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let own = &self.hub.read(cx).own;
        // None if this channel can't have any.
        let can = own.stream.as_ref().is_some_and(|s| s.votes.is_some());
        let votes = own.votes.clone();
        let kinds = [
            (VoteKind::Poll, "new-poll", "New poll"),
            (VoteKind::Prediction, "new-prediction", "New prediction"),
        ];
        let openers = kinds.into_iter().filter(|(kind, ..)| can && !own.running(*kind));
        let openers = openers.map(|(kind, id, label)| {
            let look = if self.writing == Some(kind) { Look::Primary } else { Look::Plain };
            ui::button(id, label, look, &p)
                .debug_selector(move || id.into())
                .on_click(cx.listener(move |this, _, window, cx| this.write(kind, window, cx)))
        });
        let openers: Vec<_> = openers.collect();
        let cards: Vec<_> = votes.iter().map(|v| self.card(v, cx).into_any_element()).collect();
        let form = self.writing.filter(|_| can).map(|kind| self.form(kind, cx));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .when(!openers.is_empty(), |d| {
                d.child(div().flex().flex_wrap().gap(px(5.)).children(openers))
            })
            .children(form)
            .children(cards)
    }
}
