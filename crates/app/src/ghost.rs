//! A small picture of a window beside the mouse, for as long as something is
//! dragged outside its own window. Nothing can be drawn out there otherwise.

use crate::{
    hub::Hub,
    mouse,
    ui::{self, palette},
};
use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, Context, FontWeight, IntoElement, ParentElement,
    Pixels, Point, Render, SharedString, Styled, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, div, point, px, size,
};

/// Only Windows can move a window along with the mouse so far. Elsewhere the
/// window that is dragged from says what will happen.
pub const FOLLOWS: bool = cfg!(any(windows, test));

/// From the mouse, so that it never gets in its way.
const BESIDE: f32 = 14.;

pub struct Ghost {
    pub title: SharedString,
    window: Option<AnyWindowHandle>,
    raw: Option<isize>,
}

/// Shows it, or takes it along if it is there. `at` is the mouse on the screen.
pub fn show(title: &str, count: usize, at: Point<Pixels>, cx: &mut App) {
    if !FOLLOWS {
        return;
    }
    let title = SharedString::from(title.to_owned());
    let hub = Hub::global(cx);
    if hub.read(cx).ghost.as_ref().is_some_and(|ghost| ghost.title == title) {
        return follow(cx);
    }
    hide(cx);
    hub.update(cx, |hub, _| {
        hub.ghost = Some(Ghost { title: title.clone(), window: None, raw: None });
    });
    let bounds = Bounds::new(at + point(px(BESIDE), px(BESIDE)), size(px(200.), px(120.)));
    let display = cx.displays().into_iter().find(|d| d.bounds().contains(&at));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id: display.map(|d| d.id()),
        titlebar: None,
        focus: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        inactive_frame_interval: None,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        let handle = window.window_handle();
        hub.update(cx, |hub, _| match &mut hub.ghost {
            Some(ghost) if ghost.window.is_none() => {
                ghost.window = Some(handle);
                ghost.raw = raw(window);
            }
            // It was let go in the meantime.
            _ => window.remove_window(),
        });
        follow(cx);
        cx.new(|_| Picture { title, count })
    });
    opened.detach();
}

pub fn hide(cx: &mut App) {
    let ghost = Hub::global(cx).update(cx, |hub, _| hub.ghost.take());
    if let Some(window) = ghost.and_then(|ghost| ghost.window) {
        cx.defer(move |cx| {
            window.update(cx, |_, window, _| window.remove_window()).ok();
        });
    }
}

#[cfg(windows)]
pub fn raw(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

#[cfg(not(windows))]
pub fn raw(_: &Window) -> Option<isize> {
    None
}

fn follow(cx: &mut App) {
    let raw = Hub::global(cx).read(cx).ghost.as_ref().and_then(|ghost| ghost.raw);
    let beside = point(px(BESIDE), px(BESIDE));
    mouse::bring(raw, beside, cx);
}

struct Picture {
    title: SharedString,
    count: usize,
}

impl Render for Picture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let text = match self.count {
            1 => "New window".to_owned(),
            n => format!("{n} new windows"),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(8.))
            .border_2()
            .border_color(p.accent)
            .bg(p.background)
            .text_color(p.text)
            .text_size(px(12.5))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .h(px(26.))
                    .px(px(9.))
                    .bg(p.raised)
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.title.clone()),
                    )
                    .child(ui::icon("x", p.dim).size(px(11.))),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_color(p.accent)
                    .child(text),
            )
    }
}
