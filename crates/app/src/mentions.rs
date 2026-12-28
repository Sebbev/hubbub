//! Everything that was written to the user, from all chats, with a way to
//! answer. It can be the panel on the side, or be where a chat can be.

use crate::{
    commands::expand,
    hub::{Hub, HubEvent, Mention},
    pane::{ChatPane, PaneEvent},
    panels::ShowUser,
    row::{Hit, Row, RowElement, RowEvents},
    ui::{self, Dragged, Look, What},
};
use chat_core::{message::Message, settings::MENTIONS};
use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Entity, EntityId, EventEmitter, FocusHandle,
    FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    Pixels, Point, Render, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Sizable,
    input::{Escape, Input, InputEvent, InputState},
};
use std::{collections::HashMap, rc::Rc};

/// How to call a chat, or this, to the user.
pub fn title(name: &str) -> &str {
    if name == MENTIONS { "Mentions" } else { name }
}

/// What can be in a tab or in a window of its own.
#[derive(Clone)]
pub enum Slot {
    Chat(Entity<ChatPane>),
    Mentions(Entity<MentionsView>),
}

impl Slot {
    /// None if there is no such chat. `alone` is in a window of its own.
    pub fn open(name: &str, alone: bool, window: &mut Window, cx: &mut App) -> Option<Self> {
        if name != MENTIONS {
            return ChatPane::open(name, alone, window, cx).map(Self::Chat);
        }
        let home = if alone { Home::Window } else { Home::Tab };
        Some(Self::Mentions(cx.new(|cx| MentionsView::new(home, window, cx))))
    }

    pub fn id(&self) -> EntityId {
        match self {
            Self::Chat(pane) => pane.entity_id(),
            Self::Mentions(view) => view.entity_id(),
        }
    }

    /// As it is in the layout.
    pub fn name(&self, cx: &App) -> String {
        match self {
            Self::Chat(pane) => pane.read(cx).login.clone(),
            Self::Mentions(_) => MENTIONS.into(),
        }
    }

    pub fn chat(&self) -> Option<&Entity<ChatPane>> {
        match self {
            Self::Chat(pane) => Some(pane),
            Self::Mentions(_) => None,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        match self {
            Self::Chat(pane) => pane.update(cx, |pane, cx| pane.focus(window, cx)),
            Self::Mentions(view) => view.update(cx, |view, cx| view.focus(window, cx)),
        }
    }

    pub fn draw(&self) -> AnyElement {
        match self {
            Self::Chat(pane) => pane.clone().into_any_element(),
            Self::Mentions(view) => view.clone().into_any_element(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Home {
    /// The panel beside the chats, which has its own title.
    Side,
    Tab,
    Window,
}

pub struct MentionsView {
    home: Home,
    focus: FocusHandle,
    pub input: Entity<InputState>,
    replying: Option<Mention>,
    /// What was sent last, in case Twitch doesn't take it.
    sent: Option<(Mention, String)>,
    problem: Option<String>,
    /// The messages as they are drawn here, by ID. A row remembers how it was
    /// laid out, and it is less wide here than in its chat.
    rows: HashMap<String, Rc<Row>>,
    _subscriptions: [Subscription; 2],
}

/// The same as for a chat.
impl EventEmitter<PaneEvent> for MentionsView {}
/// Open their user card.
impl EventEmitter<ShowUser> for MentionsView {}

struct Events {
    view: WeakEntity<MentionsView>,
    channel: String,
}

impl RowEvents for Events {
    fn pressed(&self, row: &Rc<Row>, hit: Option<Hit>, event: &MouseDownEvent, cx: &mut App) {
        if event.button != MouseButton::Left {
            return;
        }
        match hit {
            Some(Hit::Link(url)) => cx.open_url(&url),
            Some(Hit::User) => {
                let user = row.message.borrow().user.clone();
                let show = ShowUser { channel: self.channel.clone(), user };
                self.view.update(cx, |_, cx| cx.emit(show)).ok();
            }
            _ => {}
        }
    }

    fn drawn(&self, _: &Rc<Row>, _: u64, _: Bounds<Pixels>) {}
    fn menu(&self, _: &Rc<Row>, _: Point<Pixels>, _: &mut Window, _: &mut App) {}
    fn hovered(&self, _: &Rc<Row>, _: Option<Hit>, _: Point<Pixels>, _: &mut App) {}
    fn animate(&self, _: &mut App) {}
}

impl MentionsView {
    pub fn new(home: Home, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Your reply"));
        let hub = Hub::global(cx);
        let _subscriptions = [
            cx.subscribe_in(&hub, window, |this, _, event, window, cx| {
                let HubEvent::Notice { channel, text, failed: true, .. } = event else { return };
                let Some((mention, _)) = &this.sent else { return };
                let open = Hub::global(cx).read(cx).answer_to(&mention.id()).is_some();
                if mention.channel != *channel || open {
                    return;
                }
                // Ready to try again, unless something else is being written.
                this.problem = Some(format!("Not sent: {text}"));
                if let Some((mention, text)) = this.sent.take().filter(|_| this.replying.is_none())
                {
                    this.replying = Some(mention);
                    // Nobody is taken away from another chat for it.
                    let here = this.focus.is_focused(window);
                    this.input.update(cx, |input, cx| {
                        input.set_value(text, window, cx);
                        if here {
                            input.focus(window, cx);
                        }
                    });
                }
                cx.notify();
            }),
            cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.send(window, cx),
                InputEvent::Change => cx.notify(),
                InputEvent::Focus => cx.emit(PaneEvent::Focused),
                _ => {}
            }),
        ];
        cx.observe(&hub, |_, _, cx| cx.notify()).detach();
        Self {
            home,
            focus: cx.focus_handle(),
            input,
            replying: None,
            sent: None,
            problem: None,
            rows: HashMap::new(),
            _subscriptions,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        match self.replying {
            Some(_) => self.input.update(cx, |input, cx| input.focus(window, cx)),
            None => self.focus.focus(window, cx),
        }
    }

    fn reply(&mut self, mention: Mention, window: &mut Window, cx: &mut Context<Self>) {
        self.replying = Some(mention);
        self.problem = None;
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replying = None;
        self.problem = None;
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mention) = self.replying.clone() else { return };
        let typed = self.input.read(cx).value().trim().to_owned();
        if typed.is_empty() {
            return;
        }
        let hub = Hub::global(cx);
        let me = hub.read(cx).account().map(|a| a.login.clone()).unwrap_or_default();
        let text = expand(&typed, &hub.read(cx).settings.commands, &mention.channel, &me);
        let text = text.and_then(|text| {
            let length = text.chars().count();
            if text.starts_with('/') && !text.starts_with("/me ") {
                Err("Commands only work in the chat itself".into())
            } else if length > 500 {
                Err(format!("Too long: {length} of 500 characters"))
            } else {
                Ok(text)
            }
        });
        match text {
            Ok(text) => {
                hub.update(cx, |hub, cx| {
                    hub.say(&mention.channel, text, Some(mention.id()), cx);
                });
                self.stop(window, cx);
                self.sent = Some((mention, typed));
            }
            Err(problem) => {
                self.problem = Some(problem);
                cx.notify();
            }
        }
    }

    /// The message as it is drawn here.
    fn row(&mut self, mention: &Mention) -> Rc<Row> {
        let theirs = mention.row.message.borrow();
        let same = self.rows.get(&theirs.id).filter(|r| r.message.borrow().tokens == theirs.tokens);
        let row = same.cloned().unwrap_or_else(|| {
            // They would all stand out otherwise.
            let row = Row::new(Message { highlight: false, ..theirs.clone() }, false);
            self.rows.insert(theirs.id.clone(), row.clone());
            row
        });
        row.deleted.set(mention.row.deleted.get());
        row
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let dragged = Dragged::new(What::Chat(cx.entity_id()), title(MENTIONS).to_owned().into());
        let alone = self.home == Home::Window;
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
                div()
                    .id("grab")
                    .debug_selector(|| "grab-mentions".into())
                    .flex()
                    .flex_1()
                    .h_full()
                    .min_w(px(0.))
                    .items_center()
                    .gap(px(6.))
                    .child(ui::icon("at-sign", p.dim))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title(MENTIONS)))
                    .map(|d| match alone {
                        false => d.on_drag(dragged, Dragged::show),
                        true => d.cursor_grab().on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, event: &MouseDownEvent, _, cx| {
                                cx.emit(PaneEvent::Grabbed(event.position));
                            }),
                        ),
                    }),
            )
            .when(alone, |d| {
                d.child(
                    ui::icon_button("dock", "log-in", "Move back to the main window", &p)
                        .debug_selector(|| "dock".into())
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::Dock))),
                )
            })
            .when(!alone, |d| {
                d.child(
                    ui::icon_button("split", "columns-2", "Split right", &p)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::SplitRight))),
                )
                .child(
                    ui::icon_button("pop-out", "external-link", "Move to its own window", &p)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::PopOut))),
                )
                .child(
                    ui::icon_button("close", "x", "Close", &p)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::Close))),
                )
            })
    }

    fn mention(&mut self, ix: usize, mention: Mention, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let row = self.row(&mention);
        let hub = Hub::global(cx).read(cx);
        let open = hub.channels.get(&mention.channel);
        let can_reply = hub.account().is_some() && open.is_some();
        let on = self.replying.as_ref().is_some_and(|r| r.id() == mention.id());
        let element = RowElement {
            row,
            style: Rc::new(hub.style_for_mentions(&mention.channel, cx)),
            images: hub.images.clone(),
            events: Rc::new(Events { view: cx.weak_entity(), channel: mention.channel.clone() }),
            number: ix as u64,
            targeted: false,
            hovered: false,
            selected: None,
        };
        let (channel, answer) = (mention.channel.clone(), mention.answer.clone());
        let hover = p.accent;
        div()
            .id(("mention", ix))
            .debug_selector(move || format!("mention-{ix}"))
            .py(px(5.))
            .border_b_1()
            .border_color(p.border.opacity(0.6))
            .when(on, |d| d.bg(p.accent.opacity(0.12)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(22.))
                    .pl(px(12.))
                    .pr(px(6.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .id(("mention-in", ix))
                            .debug_selector(move || format!("mention-in-{ix}"))
                            .cursor_pointer()
                            .text_color(p.dim)
                            .hover(move |s| s.text_color(hover))
                            .child(format!("#{channel}"))
                            .on_click(move |_, _, cx| {
                                crate::windows::show_chat(channel.clone(), cx);
                            }),
                    )
                    .when(can_reply, |d| {
                        d.child(
                            ui::icon_button(("mention-reply", ix), "reply", "Reply", &p)
                                .debug_selector(move || format!("mention-reply-{ix}"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.reply(mention.clone(), window, cx);
                                })),
                        )
                    }),
            )
            .child(element)
            .children(answer.map(|answer| {
                div()
                    .debug_selector(move || format!("answered-{ix}"))
                    .flex()
                    .gap(px(6.))
                    .px(px(12.))
                    .pt(px(2.))
                    .text_size(px(12.))
                    .text_color(p.dim)
                    .child(div().flex_none().pt(px(2.)).child(ui::icon("check", p.success)))
                    .child(div().min_w(px(0.)).child(format!("You: {answer}")))
            }))
            .into_any_element()
    }

    fn composer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let p = ui::palette(cx);
        let mention = self.replying.as_ref()?;
        let message = mention.row.message.borrow();
        let to = format!("Replying to {} in #{}", message.user.name, mention.channel);
        Some(
            div()
                .flex_none()
                .p(px(8.))
                .border_t_1()
                .border_color(p.border)
                .on_action(cx.listener(|this, _: &Escape, window, cx| this.stop(window, cx)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .pb(px(5.))
                        .text_size(px(12.))
                        .text_color(p.dim)
                        .child(div().flex_1().min_w(px(0.)).truncate().child(to))
                        .child(
                            ui::icon_button("no-reply", "x", "Don't reply", &p)
                                .on_click(cx.listener(|this, _, window, cx| this.stop(window, cx))),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().flex_1().min_w(px(0.)).child(Input::new(&self.input).small()))
                        .child(
                            ui::button("send-reply", "Send", Look::Primary, &p)
                                .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                        ),
                ),
        )
    }
}

impl Render for MentionsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let hub = Hub::global(cx);
        let hint = if hub.read(cx).account().is_some() {
            "When someone writes your name or one of your keywords, it shows up here."
        } else {
            "Sign in to catch your name, or add keywords in Settings."
        };
        let shown = hub.read(cx).mentions.iter().filter(|m| !m.row.hidden.get());
        let shown: Vec<_> = shown.cloned().collect();
        self.rows.retain(|id, _| shown.iter().any(|m| m.row.message.borrow().id == *id));
        let none = shown.is_empty();
        let rows = shown.into_iter().enumerate();
        let rows: Vec<_> = rows.map(|(ix, mention)| self.mention(ix, mention, cx)).collect();
        let problem = self.problem.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .text_color(p.text)
            .text_size(px(13.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(PaneEvent::Focused)),
            )
            .when(self.home != Home::Side, |d| d.bg(p.background).child(self.header(cx)))
            .child(
                div()
                    .id("mentions")
                    .debug_selector(|| "mentions".into())
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .children(rows)
                    .when(none, |d| d.child(ui::empty("No mentions yet", hint, &p))),
            )
            .children(problem.map(|text| {
                div()
                    .debug_selector(|| "mentions-problem".into())
                    .flex_none()
                    .px(px(12.))
                    .py(px(6.))
                    .text_size(px(12.5))
                    .text_color(p.danger)
                    .child(text)
            }))
            .children(self.composer(cx))
    }
}
