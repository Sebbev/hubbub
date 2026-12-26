//! Who is this? What they wrote here, from the local logs, and mod actions.

use crate::{
    hub::{Hub, human},
    row::local,
    ui::{self, Look},
};
use chat_core::{
    helix::ModAction,
    logs::{self, LogEntry, Query, UserStats},
    message::User,
};
use gpui::{
    Context, EventEmitter, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

pub struct Close;

pub struct UserCard {
    pub user: User,
    channel: String,
    channel_id: Option<String>,
    loaded: Option<(UserStats, Vec<LogEntry>)>,
    confirm_ban: bool,
}

impl EventEmitter<Close> for UserCard {}

impl UserCard {
    pub fn new(
        user: User,
        channel: String,
        channel_id: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let path = Hub::global(cx).read(cx).paths.logs.clone();
        let (login, room) = (user.login.clone(), channel.clone());
        let task = cx.background_executor().spawn(async move {
            let query = Query {
                channel: Some(room.clone()),
                user: Some(login.clone()),
                limit: 100,
                ..Default::default()
            };
            let stats = logs::user_stats(&path, &room, &login).unwrap_or_default();
            (stats, logs::search(&path, &query).unwrap_or_default())
        });
        cx.spawn(async move |this, cx| {
            let loaded = task.await;
            this.update(cx, |this, cx| {
                // People met only in the logs have their ID there.
                if this.user.id.is_empty()
                    && let Some(entry) = loaded.1.first()
                {
                    this.user.id = entry.user_id.clone();
                    this.user.name = entry.name.clone();
                }
                this.loaded = Some(loaded);
                cx.notify();
            })
        })
        .detach();
        Self { user, channel, channel_id, loaded: None, confirm_ban: false }
    }

    fn act(&mut self, action: ModAction, label: String, cx: &mut Context<Self>) {
        let (channel, id) = (self.channel.clone(), self.channel_id.clone());
        Hub::global(cx).update(cx, |hub, _| hub.moderate(&channel, id, action, label));
        self.confirm_ban = false;
        cx.notify();
    }

    fn actions(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
        div().flex().flex_wrap().gap(px(5.)).children(timeouts).child(ban).child(unban)
    }
}

impl Render for UserCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let hub = Hub::global(cx);
        let can_moderate = hub.read(cx).can_moderate(&self.channel) && !self.user.id.is_empty();
        let logging = hub.read(cx).settings.logs_channel(&self.channel);
        let login = self.user.login.clone();
        let stat = |value: String, label: &'static str| {
            div()
                .flex_1()
                .child(div().font_weight(FontWeight::BOLD).child(value))
                .child(div().text_size(px(11.)).text_color(p.dim).child(label))
        };
        let (hides, streaming) = (hub.read(cx).hides(&login), hub.read(cx).streaming());
        let me = hub.read(cx).account().is_some_and(|a| a.login == login);
        let body = match &self.loaded {
            _ if streaming => ui::empty(
                "Hidden while you stream",
                "Streamer mode keeps their messages off the screen.",
                &p,
            ),
            None => ui::empty("Loading…", "", &p),
            Some((stats, entries)) => {
                let since = stats.first_seen_ms.map_or("–".into(), |t| local(t, "%-d %b %Y"));
                let messages = entries.iter().map(|entry| {
                    div()
                        .flex()
                        .gap(px(8.))
                        .py(px(3.))
                        .text_size(px(12.5))
                        .when(entry.deleted, |d| d.opacity(0.55).line_through())
                        .child(
                            div()
                                .flex_none()
                                .text_color(p.dim)
                                .child(local(entry.at_ms, "%-d %b %H:%M")),
                        )
                        .child(div().flex_1().min_w(px(0.)).child(entry.text.clone()))
                });
                let hint = if logging {
                    "Their messages show up here as they write."
                } else {
                    "Chat logs are off for this channel."
                };
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .child(stat(stats.messages.to_string(), "messages"))
                            .child(stat(stats.deleted.to_string(), "removed"))
                            .child(stat(stats.timeouts.to_string(), "timeouts"))
                            .child(stat(stats.bans.to_string(), "bans")),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.dim)
                            .child(format!("From your own logs since {since}")),
                    )
                    .child(
                        div()
                            .id("history")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .children(messages)
                            .when(entries.is_empty(), |d| {
                                d.child(ui::empty("Nothing logged yet", hint, &p))
                            }),
                    )
                    .into_any_element()
            }
        };
        div()
            .occlude()
            .flex()
            .flex_col()
            .gap(px(10.))
            .size_full()
            .p(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .rounded(px(10.))
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .child(self.user.name.clone()),
                    )
                    .when(!me, |d| {
                        let login = login.clone();
                        let tip =
                            if hides { "Show their messages again" } else { "Hide their messages" };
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
                        ui::icon_button("profile", "external-link", "Open on Twitch", &p).on_click(
                            move |_, _, cx| cx.open_url(&format!("https://www.twitch.tv/{login}")),
                        ),
                    )
                    .child(
                        ui::icon_button("close-card", "x", "Close", &p)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Close))),
                    ),
            )
            .when(can_moderate, |d| d.child(self.actions(cx)))
            .child(body)
    }
}
