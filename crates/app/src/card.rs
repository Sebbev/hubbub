//! Who is this? What Twitch knows about them, what they wrote here, and mod actions.

use crate::{
    hub::{Channel, Hub, HubEvent, human},
    pane::{ChatPane, emote_preview},
    row::local,
    theme::readable,
    ui::{self, Look},
};
use chat_core::{
    Command,
    auth::WHISPERS,
    badges::Badge,
    helix::{ModAction, Person},
    logs::{self, LogEntry, Query, UserStats},
    message::{Token, User, tokenize},
    notes::MAX_NOTE,
};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, EventEmitter, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, RenderImage, StatefulInteractiveElement, Styled,
    Subscription, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Sizable,
    input::{Escape, Input, InputEvent, InputState},
    tooltip::Tooltip,
};
use std::{sync::Arc, time::Duration};

/// How many messages are listed.
const LISTED: usize = 100;
/// The logs are written in batches, so what just happened takes a moment.
const LOGGED: Duration = Duration::from_millis(1500);
const PICTURE: f32 = 48.;
const DAY_MS: i64 = 86_400_000;
/// An account this young stands out.
const NEW_ACCOUNT_DAYS: i64 = 7;

pub struct Close;

#[derive(Clone, Debug, PartialEq)]
struct Written {
    at_ms: i64,
    text: String,
    tokens: Vec<Token>,
    deleted: bool,
}

pub struct UserCard {
    pub user: User,
    channel: Entity<Channel>,
    pane: WeakEntity<ChatPane>,
    color: Option<u32>,
    badges: Vec<Badge>,
    person: Option<Person>,
    picture: Option<Arc<RenderImage>>,
    /// From the logs.
    loaded: Option<(UserStats, Vec<LogEntry>)>,
    /// From the chat and the logs, newest first.
    written: Vec<Written>,
    /// How many of their messages are in the chat, and how many of those were removed.
    in_chat: (usize, usize),
    reloading: bool,
    confirm_ban: bool,
    /// While the note is being written.
    noting: Option<(Entity<InputState>, Subscription)>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Close> for UserCard {}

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
            color: None,
            badges: Vec::new(),
            person: None,
            picture: None,
            loaded: None,
            written: Vec::new(),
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

    #[cfg(test)]
    pub fn texts(&self) -> Vec<String> {
        self.written.iter().map(|w| w.text.clone()).collect()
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
        let mut written = Vec::new();
        let mut newest = None;
        for row in channel.log.iter().rev() {
            let message = row.message.borrow();
            if message.user.login != self.user.login {
                continue;
            }
            newest.get_or_insert_with(|| (message.color, message.badges.clone()));
            if !message.text.is_empty() && written.len() < LISTED {
                written.push(Written {
                    at_ms: message.at_ms,
                    text: message.text.clone(),
                    tokens: message.tokens.clone(),
                    deleted: row.deleted.get(),
                });
            }
        }
        for entry in self.loaded.iter().flat_map(|(_, entries)| entries) {
            if written.iter().any(|w| w.at_ms == entry.at_ms && w.text == entry.text) {
                continue;
            }
            let find = |word: &str| {
                let mine = || {
                    mine.iter().chain(&channel.follower_emotes).find(|e| e.name == word).cloned()
                };
                channel.emotes.get(word).or_else(mine)
            };
            written.push(Written {
                at_ms: entry.at_ms,
                text: entry.text.clone(),
                tokens: tokenize(&entry.text, &[], find),
                deleted: entry.deleted,
            });
        }
        written.sort_by_key(|w| std::cmp::Reverse(w.at_ms));
        written.truncate(LISTED);
        self.written = written;
        if let Some((color, badges)) = newest {
            (self.color, self.badges) = (Some(color), badges);
        }
        cx.notify();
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
        self.pane.update(cx, |pane, cx| pane.focus(window, cx)).ok();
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
                .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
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
            let (pane, user) = (self.pane.clone(), self.user.clone());
            ui::button(id, label, Look::Plain, &p).debug_selector(move || id.into()).on_click(
                move |_, window, cx| {
                    pane.update(cx, |pane, cx| pane.write_to(&user, whisper, window, cx)).ok();
                },
            )
        };
        div()
            .flex()
            .gap(px(5.))
            .child(write("card-mention", "Mention", false))
            .when(can_whisper, |d| d.child(write("card-whisper", "Whisper", true)))
    }

    fn message(&self, written: &Written, today: &str, cx: &Context<Self>) -> AnyElement {
        let p = ui::palette(cx);
        let images = Hub::global(cx).read(cx).images.clone();
        let same_day = local(written.at_ms, "%F") == today;
        let time = local(written.at_ms, if same_day { "%H:%M" } else { "%-d %b %H:%M" });
        let text = div().flex_1().min_w(px(0.));
        let text = if written.tokens.iter().any(|t| matches!(t, Token::Emote(_))) {
            let word = |word: &str| div().child(word.to_owned()).into_any_element();
            let parts = written.tokens.iter().flat_map(|token| match token {
                Token::Emote(emote) => {
                    vec![emote_preview(emote.clone(), images.clone()).into_any_element()]
                }
                Token::Text(text) => text.split(' ').map(word).collect(),
                Token::Link(url) => vec![word(url)],
                Token::Mention(name) => vec![word(&format!("@{name}"))],
            });
            text.flex().flex_wrap().items_center().gap_x(px(4.)).children(parts)
        } else {
            text.child(written.text.clone())
        };
        div()
            .flex()
            .gap(px(8.))
            .py(px(3.))
            .text_size(px(12.5))
            .when(written.deleted, |d| d.opacity(0.55).line_through())
            .child(div().flex_none().text_color(p.dim).child(time))
            .child(text)
            .into_any_element()
    }
}

impl Render for UserCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                let today = local(chat_core::now_ms(), "%F");
                let messages: Vec<_> =
                    self.written.iter().map(|w| self.message(w, &today, cx)).collect();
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
                            .when(messages.is_empty(), |d| {
                                d.child(ui::empty("Nothing written yet", hint, &p))
                            })
                            .children(messages),
                    )
                    .into_any_element()
            }
        };
        div()
            .occlude()
            .flex()
            .flex_col()
            .gap(px(12.))
            .size_full()
            .p(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .rounded(px(10.))
            .shadow_lg()
            .child(
                div().flex().gap(px(10.)).child(self.picture(cx)).child(self.about(cx)).child(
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
                        .child(
                            ui::icon_button("close-card", "x", "Close", &p)
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(Close))),
                        ),
                ),
            )
            .when(signed_in && !me, |d| {
                let (timeouts, bans) = can_moderate.then(|| self.actions(cx)).unzip();
                let line = div().flex().justify_between().child(self.contact(cx)).children(bans);
                d.child(line).children(timeouts)
            })
            .children(if me { None } else { self.note(cx) })
            .child(body)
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
