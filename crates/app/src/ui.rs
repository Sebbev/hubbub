//! Small building blocks shared by every view.

use crate::{hub::Hub, theme::Palette};
use gpui::{
    AnyElement, AnyView, App, AppContext, AssetSource, Context, Div, ElementId, Entity, EntityId,
    FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, Point, Render,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Svg, Window, WindowId, div,
    prelude::FluentBuilder, px, svg,
};
use gpui_component::{TitleBar, tooltip::Tooltip};

pub fn palette(cx: &App) -> Palette {
    Hub::global(cx).read(cx).palette.clone()
}

pub fn icon(name: &str, color: Hsla) -> Svg {
    let path = format!("icons/{name}.svg");
    debug_assert!(crate::Assets.load(&path).is_ok_and(|i| i.is_some()), "{path} isn't built in");
    svg().path(path).size(px(15.)).flex_none().text_color(color)
}

/// The top of a window. In full screen, macOS hides the buttons that `TitleBar`
/// always leaves room for.
pub fn title_bar(window: &Window) -> TitleBar {
    let no_buttons = cfg!(target_os = "macos") && window.is_fullscreen();
    TitleBar::new().when(no_buttons, |bar| bar.pl(px(12.)))
}

/// Goes into everything that can be in front of the stream, since Windows
/// needs to know. Needs a parent that is `relative`. `blocks` is for dialogs,
/// which have to be closed first.
pub fn above(round: f32, blocks: bool) -> impl IntoElement {
    #[cfg(windows)]
    return crate::inside::above(px(round), blocks);
    #[cfg(not(windows))]
    {
        _ = (round, blocks);
        gpui::Empty
    }
}

/// What a button does, shown at the mouse.
struct Tip(AnyView);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().relative().child(self.0.clone()).child(above(6., false))
    }
}

pub fn tip(text: SharedString, window: &mut Window, cx: &mut App) -> AnyView {
    let tip = Tooltip::new(text).build(window, cx);
    cx.new(|_| Tip(tip)).into()
}

pub fn icon_button(
    id: impl Into<ElementId>,
    name: &str,
    tooltip: impl Into<SharedString>,
    p: &Palette,
) -> Stateful<Div> {
    let (hover, tooltip) = (p.raised, tooltip.into());
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(26.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .tooltip(move |window, cx| tip(tooltip.clone(), window, cx))
        .child(icon(name, p.dim))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    Primary,
    Danger,
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    look: Look,
    p: &Palette,
) -> Stateful<Div> {
    let (background, text) = match look {
        Look::Plain => (p.raised, p.text),
        Look::Primary => (p.accent, p.background),
        Look::Danger => (p.danger.opacity(0.18), p.danger),
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(26.))
        .px(px(10.))
        .rounded(px(6.))
        .bg(background)
        .text_color(text)
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .child(label.into())
}

/// A set of choices where one is picked.
pub fn choices<T: PartialEq + Clone + 'static>(
    id: &'static str,
    options: impl IntoIterator<Item = (T, SharedString)>,
    current: &T,
    p: &Palette,
    pick: impl Fn(T, &mut App) + Clone + 'static,
) -> Div {
    let current = current.clone();
    let options = options.into_iter().enumerate().map(|(ix, (value, label))| {
        let on = value == current;
        let pick = pick.clone();
        button((id, ix), label, if on { Look::Primary } else { Look::Plain }, p)
            .on_click(move |_, _, cx| pick(value.clone(), cx))
    });
    div().flex().flex_wrap().gap(px(6.)).children(options)
}

/// "−  value  +"
pub fn stepper(
    id: &'static str,
    value: impl Into<SharedString>,
    p: &Palette,
    step: impl Fn(f32, &mut App) + Clone + 'static,
) -> Div {
    let (down, up) = (step.clone(), step);
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(button((id, 0usize), "−", Look::Plain, p).on_click(move |_, _, cx| down(-1., cx)))
        .child(div().min_w(px(64.)).text_center().child(value.into()))
        .child(button((id, 1usize), "+", Look::Plain, p).on_click(move |_, _, cx| up(1., cx)))
}

/// One line in the settings: what it is, an optional hint, and the control.
pub fn setting(
    label: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    control: impl IntoElement,
    p: &Palette,
) -> Div {
    let hint = hint.into();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .py(px(9.))
        .border_b_1()
        .border_color(p.border.opacity(0.6))
        .child(div().flex_1().min_w(px(0.)).child(label.into()).when(!hint.is_empty(), |d| {
            d.child(div().text_size(px(12.)).text_color(p.dim).child(hint))
        }))
        .child(div().flex_none().max_w(px(330.)).child(control))
}

pub fn empty(title: &'static str, hint: impl Into<SharedString>, p: &Palette) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .px(px(20.))
        .py(px(36.))
        .text_center()
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
        .child(div().text_size(px(12.5)).text_color(p.dim).child(hint.into()))
        .into_any_element()
}

pub fn count_badge(count: usize, background: Hsla, text: Hsla) -> Div {
    let label = if count > 99 { "99+".to_owned() } else { count.to_string() };
    div()
        .flex_none()
        .px(px(5.))
        .min_w(px(17.))
        .h(px(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(background)
        .text_color(text)
        .text_size(px(10.5))
        .font_weight(FontWeight::BOLD)
        .child(label)
}

/// What can be dragged to another place in the main window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    /// By the ID of the tab.
    Tab(usize),
    Chat(EntityId),
}

#[derive(Clone)]
pub struct Dragged {
    pub what: What,
    label: SharedString,
    /// Where it was picked up, from its own corner.
    held: Point<Pixels>,
    /// The window it is dragged from. Others would draw it too.
    home: Option<WindowId>,
}

impl Dragged {
    pub fn new(what: What, label: SharedString) -> Self {
        Self { what, label, held: Point::default(), home: None }
    }

    /// For `on_drag`.
    pub fn show(&self, held: Point<Pixels>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let home = Some(window.window_handle().window_id());
        cx.new(|_| Self { held, home, ..self.clone() })
    }
}

impl Render for Dragged {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        if self.home != Some(window.window_handle().window_id()) {
            return div();
        }
        // Drawn from the corner of what was picked up, which can be far from the mouse.
        div().pl(self.held.x + px(10.)).pt(self.held.y + px(10.)).child(
            div()
                .relative()
                .child(above(6., false))
                .px(px(12.))
                .py(px(5.))
                .rounded(px(6.))
                .bg(p.raised)
                .text_color(p.text)
                .text_size(px(12.5))
                .child(self.label.clone()),
        )
    }
}
