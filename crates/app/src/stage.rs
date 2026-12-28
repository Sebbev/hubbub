//! The docked player: Twitch's own web player as a part of the main window.
//! GPUI draws over it, so dialogs and menus work as they do anywhere else.

use crate::{
    hub::Hub,
    player::Dock,
    ui::{self, Look},
};
use anyhow::Result;
use gpui::{
    App, Context, EventEmitter, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Task, Window, div,
    prelude::FluentBuilder, px,
};
#[cfg(not(windows))]
use gpui::{Focusable, NativeView};
use player_link::{
    FromPlayer,
    session::{Browser, Host, Page, Session},
};
use std::{cell::Cell, path::Path, time::Instant};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

/// What the page is shown with.
#[cfg(windows)]
pub type Picture = crate::inside::Picture;
#[cfg(not(windows))]
pub type Picture = NativeView;

pub type Opened = (Box<dyn Browser>, Option<Picture>);
pub type OpenPage = dyn Fn(&Path, UnboundedSender<Page>, &mut Window, &mut App) -> Result<Opened>;

#[cfg(windows)]
pub use crate::inside::open as open_page;

#[cfg(target_os = "macos")]
pub fn open_page(
    path: &Path,
    pages: UnboundedSender<Page>,
    window: &mut Window,
    cx: &mut App,
) -> Result<Opened> {
    let tell = move |page| {
        pages.send(page).ok();
    };
    let (page, view) = player::WebPage::detached(&*window, path, tell)?;
    // SAFETY: The view is a live `NSView` in no window, and `Stage` drops this
    // handle before the page.
    let native = unsafe { NativeView::new(view, window, cx) }?;
    native.set_background(gpui::black(), cx);
    Ok((Box::new(page), Some(native)))
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn open_page(
    _: &Path,
    _: UnboundedSender<Page>,
    _: &mut Window,
    _: &mut App,
) -> Result<Opened> {
    anyhow::bail!("The player can't be shown in this window")
}

#[derive(PartialEq)]
pub enum StageEvent {
    /// The user asked for what it shows now.
    Front,
    Over,
}

struct Shown {
    title: SharedString,
    visible: bool,
    front: bool,
    says: UnboundedSender<FromPlayer>,
}

impl Host for Shown {
    fn title(&mut self, title: &str) {
        self.title = title.to_owned().into();
    }

    fn show(&mut self, front: bool) {
        self.visible = true;
        self.front |= front;
    }

    fn hide(&mut self) {
        self.visible = false;
    }

    fn tell(&mut self, message: FromPlayer) -> bool {
        self.says.send(message).is_ok()
    }
}

pub struct Stage {
    /// Goes before the page it shows, which is inside the session.
    native: Option<Picture>,
    session: Session,
    shown: Shown,
    /// Whether it is beside the chats now, and not above them.
    pub beside: Cell<bool>,
    clock: Task<()>,
    _listening: [Task<()>; 2],
}

impl EventEmitter<StageEvent> for Stage {}

impl Stage {
    pub fn new(
        dock: Dock,
        page: Opened,
        mut pages: UnboundedReceiver<Page>,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Self {
        let Dock { mut commands, says } = dock;
        let (browser, native) = page;
        let commands = cx.spawn(async move |this, cx| {
            while let Some(command) = commands.recv().await {
                let run = |this: &mut Self, cx: &mut Context<Self>| {
                    this.step(cx, |session, shown| session.command(command, shown))
                };
                if this.update(cx, run).is_err() {
                    return;
                }
            }
            this.update(cx, |_, cx| cx.emit(StageEvent::Over)).ok();
        });
        let pages = cx.spawn(async move |this, cx| {
            while let Some(page) = pages.recv().await {
                let run = |this: &mut Self, cx: &mut Context<Self>| {
                    this.step(cx, |session, shown| session.page(page, shown))
                };
                if this.update(cx, run).is_err() {
                    return;
                }
            }
        });
        Self {
            native,
            session: Session::new(browser, path.to_owned()),
            shown: Shown { title: "".into(), visible: false, front: false, says },
            beside: Cell::default(),
            clock: Task::ready(()),
            _listening: [commands, pages],
        }
    }

    /// Everything that happens to the player goes through here.
    fn step(&mut self, cx: &mut Context<Self>, run: impl FnOnce(&mut Session, &mut Shown) -> bool) {
        if run(&mut self.session, &mut self.shown) {
            cx.emit(StageEvent::Over);
        }
        if std::mem::take(&mut self.shown.front) {
            cx.emit(StageEvent::Front);
        }
        #[cfg(windows)]
        if let Some(picture) = &self.native {
            picture.show(self.shown.visible);
        }
        self.wait(cx);
        cx.notify();
    }

    fn wait(&mut self, cx: &mut Context<Self>) {
        let wait = self.session.next_check.saturating_duration_since(Instant::now());
        self.clock = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, Self::tick).ok();
        });
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        self.step(cx, |session, shown| session.tick(shown));
    }

    pub fn is_visible(&self) -> bool {
        self.shown.visible
    }

    pub fn is_signing_in(&self) -> bool {
        self.session.flow.is_signing_in()
    }

    pub fn focus_page(&self, window: &mut Window, cx: &mut App) {
        let Some(native) = &self.native else { return };
        #[cfg(windows)]
        {
            _ = (window, cx);
            native.focus();
        }
        #[cfg(not(windows))]
        native.focus_handle(cx).focus(window, cx);
    }

    fn switch_sides(&mut self, cx: &mut Context<Self>) {
        Hub::global(cx).update(cx, |hub, cx| {
            hub.change(cx, |s| s.player.chat_left = !s.player.chat_left);
        });
    }

    /// From a sign-in page back to the stream; otherwise it all goes away.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if self.is_signing_in() && self.session.flow.channel.is_some() {
            self.step(cx, |session, shown| session.back(shown));
        } else {
            Hub::global(cx).update(cx, |hub, cx| hub.player_closed(cx));
        }
    }
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let signing_in = self.is_signing_in();
        let to = match Hub::global(cx).read(cx).settings.player.chat_left {
            true => "Move the chat to the right",
            false => "Move the chat to the left",
        };
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .h(px(34.))
            .pl(px(12.))
            .pr(px(5.))
            .bg(p.surface)
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.shown.title.clone()),
            )
            .when(self.beside.get() && !signing_in, |bar| {
                bar.child(
                    ui::icon_button("switch-sides", "arrow-left-right", to, &p)
                        .debug_selector(|| "switch-sides".into())
                        // The keyboard stays with the chat.
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(cx.listener(|this, _, _, cx| this.switch_sides(cx))),
                )
            })
            .child(
                ui::icon_button("reload-page", "rotate-cw", "Reload", &p)
                    .on_click(cx.listener(|this, _, _, _| this.session.reload())),
            )
            .map(|bar| {
                let leave = cx.listener(|this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                    this.leave(cx);
                });
                if signing_in {
                    bar.child(ui::button("leave", "Cancel", Look::Plain, &p).on_click(leave))
                } else {
                    bar.child(ui::icon_button("leave", "x", "Close the stream", &p).on_click(leave))
                }
            });
        #[cfg(windows)]
        let picture = self.native.as_ref().map(Picture::draw);
        #[cfg(not(windows))]
        let picture = self.native.clone();
        div()
            .debug_selector(|| "stage".into())
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(bar)
            .child(div().flex_1().min_h(px(0.)).bg(gpui::black()).children(picture))
    }
}
