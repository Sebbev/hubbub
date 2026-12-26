//! The panel with channels that are live now: the followed ones, or the biggest.

use crate::{
    hub::{Hub, HubEvent, SignIn},
    ui::{self, Look},
};
use chat_core::{
    Command,
    helix::{LiveList, Stream},
};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Task, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    Sizable,
    input::{Input, InputEvent, InputState},
};
use std::time::{Duration, Instant};

/// How often an open panel asks again.
const REFRESH: Duration = Duration::from_secs(60);

pub struct LivePanel {
    hub: Entity<Hub>,
    list: LiveList,
    pub filter: Entity<InputState>,
    /// Who was signed in when the list was last asked for.
    account: Option<String>,
    refreshing: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl LivePanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = Hub::global(cx);
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Name, game or title"));
        let _subscriptions = [
            cx.observe(&hub, |this, hub, cx| {
                if hub.read(cx).account().map(|a| &a.login) != this.account.as_ref() {
                    this.load(cx);
                }
                cx.notify();
            }),
            cx.subscribe(&filter, |this, _, event, cx| match event {
                InputEvent::PressEnter { .. } => {
                    let first = this.found(cx).first().map(|s| s.login.clone());
                    first.into_iter().for_each(|login| open(login, cx));
                }
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
        ];
        let mut this = Self {
            hub,
            list: LiveList::Followed,
            filter,
            account: None,
            refreshing: Task::ready(()),
            _subscriptions,
        };
        this.load(cx);
        this
    }

    /// Asks now, and again every minute for as long as the panel is open.
    fn load(&mut self, cx: &mut Context<Self>) {
        let account = self.hub.read(cx).account();
        self.account = account.map(|a| a.login.clone());
        let allowed = match self.list {
            LiveList::Followed => account.is_some_and(|a| a.can_see_followed()),
            LiveList::Popular => account.is_some(),
        };
        // Replacing the task ends the one for the previous list.
        self.refreshing = Task::ready(());
        if !allowed {
            return;
        }
        let list = self.list;
        self.refreshing = cx.spawn(async move |this, cx| {
            while this
                .update(cx, |this, cx| this.hub.read(cx).command(Command::LoadLive(list)))
                .is_ok()
            {
                cx.background_executor().timer(REFRESH).await;
            }
        });
    }

    fn pick(&mut self, list: LiveList, cx: &mut Context<Self>) {
        if self.list != list {
            self.list = list;
            self.load(cx);
            cx.notify();
        }
    }

    fn found(&self, cx: &App) -> Vec<Stream> {
        let wanted = self.filter.read(cx).value().trim().to_lowercase();
        let has = |text: &str| text.to_lowercase().contains(&wanted);
        let streams = self.hub.read(cx).live.get(&self.list);
        let streams = streams.into_iter().flatten();
        streams
            .filter(|s| has(&s.login) || has(&s.name) || has(&s.game) || has(&s.title))
            .cloned()
            .collect()
    }

    fn row(&self, ix: usize, stream: Stream, cx: &App) -> AnyElement {
        let p = ui::palette(cx);
        let hover = p.raised;
        let (login, watched) = (stream.login.clone(), stream.login.clone());
        div()
            .id(("live", ix))
            .debug_selector(move || format!("live-{ix}"))
            .group("live")
            .flex()
            .items_center()
            .gap(px(8.))
            .p(px(8.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(self.preview(ix, &stream, cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(stream.name))
                    .child(div().text_size(px(12.5)).truncate().child(stream.title))
                    .child(
                        div().text_size(px(12.)).text_color(p.dim).truncate().child(stream.game),
                    ),
            )
            .child(
                div().debug_selector(move || format!("live-watch-{ix}")).child(
                    ui::icon_button(("live-watch", ix), "tv", "Open the chat and the stream", &p)
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            open(watched.clone(), cx);
                            Hub::global(cx).update(cx, |hub, cx| {
                                // Watching what a docked player shows would close it.
                                let shown = hub.player.channel.as_ref() == Some(&watched);
                                if !(shown && hub.player.docked) {
                                    hub.watch(&watched, cx);
                                }
                            });
                        }),
                ),
            )
            .on_click(move |_, _, cx| open(login.clone(), cx))
            .into_any_element()
    }

    /// What the stream shows now, and how many are watching.
    fn preview(&self, ix: usize, stream: &Stream, cx: &App) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let (previews, wanted) = (self.hub.read(cx).previews.clone(), stream.clone());
        let picture = gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                // The list also paints the rows that are scrolled out of it.
                if !window.content_mask().bounds.intersects(&bounds) {
                    return;
                }
                let height = (f32::from(bounds.size.height) * window.scale_factor()).ceil() as u32;
                let image = previews.borrow_mut().get(&wanted, height, Instant::now());
                if let Some(image) = image {
                    window.paint_image(bounds, bounds, px(5.).into(), image, 0, false).ok();
                }
            },
        );
        div()
            .relative()
            .flex_none()
            .w(px(112.))
            .h(px(63.))
            .rounded(px(5.))
            .bg(p.border)
            .child(picture.size_full())
            .child(
                div()
                    .absolute()
                    .left(px(4.))
                    .bottom(px(4.))
                    .px(px(4.))
                    .rounded(px(3.))
                    .bg(gpui::black().opacity(0.7))
                    .text_color(gpui::white())
                    .text_size(px(11.))
                    .child(short(stream.viewers)),
            )
            .child(self.bell(ix, &stream.login, cx))
    }

    /// Whether to tell when they go live. Shows itself when it is on.
    fn bell(&self, ix: usize, login: &str, cx: &App) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let on = self.hub.read(cx).settings.notify.live.iter().any(|l| l == login);
        let tip =
            if on { "Stop telling me when they go live" } else { "Tell me when they go live" };
        let login = login.to_owned();
        div()
            .absolute()
            .top(px(3.))
            .right(px(3.))
            .rounded(px(5.))
            .bg(gpui::black().opacity(0.7))
            .debug_selector(move || format!("live-bell-{ix}"))
            .when(!on, |d| d.opacity(0.).group_hover("live", |s| s.opacity(1.)))
            .child(
                ui::icon_button(("live-bell", ix), "bell", tip, &p)
                    .size(px(22.))
                    .when(on, |b| b.bg(p.accent.opacity(0.45)))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        Hub::global(cx).update(cx, |hub, cx| hub.tell_when_live(&login, !on, cx));
                    }),
            )
    }

    /// Why there is nothing to show, if there isn't.
    fn empty(&self, cx: &App) -> AnyElement {
        let p = ui::palette(cx);
        let hub = self.hub.read(cx);
        let sign_in = |title, hint: &'static str, label: &'static str| {
            let hub = self.hub.clone();
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(ui::empty(title, hint, &p))
                .child(div().debug_selector(|| "live-sign-in".into()).child(
                    ui::button("live-sign-in", label, Look::Primary, &p).on_click(
                        move |_, _, cx| {
                            hub.update(cx, |hub, cx| {
                                // Signing in again must not take the mod tools away.
                                let moderator = hub.account().is_some_and(|a| a.can_moderate());
                                hub.start_sign_in(moderator, cx);
                            });
                        },
                    ),
                ))
                .into_any_element()
        };
        let Some(account) = hub.account() else {
            if hub.sign_in == SignIn::Waiting {
                return ui::empty(
                    "Waiting for Twitch",
                    "Finish signing in to see who is live.",
                    &p,
                );
            }
            return sign_in(
                "Sign in first",
                "Twitch only shows who is live to accounts.",
                "Sign in",
            );
        };
        if self.list == LiveList::Followed && !account.can_see_followed() {
            return sign_in(
                "One more permission",
                "Hubbub may not see who you follow yet. Sign in again to allow it.",
                "Sign in again",
            );
        }
        match (hub.live.get(&self.list), self.list) {
            (None, _) if hub.live_problem.is_some() => div().into_any_element(),
            (None, _) => ui::empty("Loading…", "", &p),
            (Some(all), _) if !all.is_empty() => {
                ui::empty("No match", "Nobody in this list matches what you wrote.", &p)
            }
            (_, LiveList::Followed) => {
                ui::empty("Nobody is live", "Channels you follow show up here when they start.", &p)
            }
            (_, LiveList::Popular) => ui::empty("Nobody is live", "", &p),
        }
    }
}

/// Goes to the chat, or opens it.
fn open(login: String, cx: &mut App) {
    Hub::global(cx).update(cx, |_, cx| cx.emit(HubEvent::Show(login)));
}

/// 1234 → "1.2K"
fn short(count: u64) -> String {
    let scaled = |by: u64, unit: &str| {
        let tenths = count * 10 / by;
        match tenths % 10 {
            part if part > 0 && tenths < 1000 => format!("{}.{part}{unit}", tenths / 10),
            _ => format!("{}{unit}", tenths / 10),
        }
    };
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => scaled(1_000, "K"),
        _ => scaled(1_000_000, "M"),
    }
}

impl Render for LivePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let found = self.found(cx);
        let empty = found.is_empty().then(|| self.empty(cx));
        let rows: Vec<_> =
            found.into_iter().enumerate().map(|(ix, s)| self.row(ix, s, cx)).collect();
        let problem = self.hub.read(cx).live_problem.clone();
        let this = cx.entity();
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
                    .px(px(12.))
                    .pb(px(8.))
                    .child(ui::choices(
                        "live-list",
                        [
                            (LiveList::Followed, "Followed".into()),
                            (LiveList::Popular, "Popular".into()),
                        ],
                        &self.list,
                        &p,
                        move |list, cx| this.update(cx, |this, cx| this.pick(list, cx)),
                    ))
                    .child(Input::new(&self.filter).small()),
            )
            .children(problem.map(|text| {
                div().px(px(12.)).py(px(8.)).text_size(px(12.)).text_color(p.warning).child(text)
            }))
            .child(
                div()
                    .id("live")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p(px(6.))
                    .when(!rows.is_empty(), |d| d.children(rows))
                    .children(empty),
            )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn viewers_are_short() {
        for (count, text) in [
            (0, "0"),
            (999, "999"),
            (1_000, "1K"),
            (1_250, "1.2K"),
            (99_950, "99.9K"),
            (123_456, "123K"),
            (1_500_000, "1.5M"),
        ] {
            assert_eq!(super::short(count), text);
        }
    }
}
