//! All emotes that work in a chat, to click instead of writing their names.

use crate::{
    hub::{Channel, Hub},
    pane::emote_preview,
    ui,
};
use chat_core::{Emote, EmoteIndex, Provider};
use gpui::{
    AppContext, Context, Entity, EventEmitter, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, ScrollStrategy, StatefulInteractiveElement, Styled, Subscription,
    UniformListScrollHandle, Window, div, prelude::FluentBuilder, px, uniform_list,
};
use gpui_component::{
    Sizable,
    input::{Escape, Input, InputEvent, InputState},
};
use std::{collections::HashSet, rc::Rc, sync::Arc};

const COLUMNS: usize = 8;
const CELL: f32 = 38.;
const LINES: f32 = 7.;

#[derive(Clone, Debug, PartialEq)]
enum Line {
    Heading(String),
    Emotes(Vec<Arc<Emote>>),
}

pub enum PickerEvent {
    /// `done` is whether the picker has done its job, and can close.
    Picked {
        name: String,
        done: bool,
    },
    Close,
}

/// Sorted into groups, or the best matches first while searching.
fn lines(index: &EmoteIndex, mine: &[Arc<Emote>], recent: &[String], search: &str) -> Vec<Line> {
    let mut seen = HashSet::new();
    let all = index.iter().chain(mine).filter(|e| seen.insert(e.name.as_str()));
    let mut out = Vec::new();
    let mut group = |heading: &str, emotes: Vec<Arc<Emote>>| {
        if !emotes.is_empty() {
            out.push(Line::Heading(heading.into()));
            out.extend(emotes.chunks(COLUMNS).map(|line| Line::Emotes(line.to_vec())));
        }
    };
    let search = search.trim().to_lowercase();
    if !search.is_empty() {
        let mut found: Vec<_> = all
            .filter_map(|emote| {
                let name = emote.name.to_lowercase();
                let at = name.find(&search)?;
                Some(((at != 0, name.len(), emote.name.clone()), emote.clone()))
            })
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        group("Found", found.into_iter().map(|(_, emote)| emote).collect());
        return out;
    }
    let mut all: Vec<_> = all.cloned().collect();
    all.sort_by_cached_key(|e| (e.name.to_lowercase(), e.name.clone()));
    let used = recent.iter().filter_map(|name| all.iter().find(|e| e.name == *name).cloned());
    group("Used recently", used.collect());
    let own = |emote: &Emote| index.is_own(&emote.name);
    group("Only in this chat", all.iter().filter(|e| own(e)).cloned().collect());
    for provider in [Provider::Twitch, Provider::SevenTv, Provider::Bttv, Provider::Ffz] {
        let shared = all.iter().filter(|e| e.provider == provider && !own(e));
        group(provider.label(), shared.cloned().collect());
    }
    out
}

pub struct EmotePicker {
    hub: Entity<Hub>,
    channel: Entity<Channel>,
    search: Entity<InputState>,
    lines: Rc<Vec<Line>>,
    /// What the lines were made from.
    from: (Arc<EmoteIndex>, usize),
    pointed: Option<Arc<Emote>>,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PickerEvent> for EmotePicker {}

impl EmotePicker {
    pub fn new(
        hub: Entity<Hub>,
        channel: Entity<Channel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Find an emote"));
        search.update(cx, |input, cx| input.focus(window, cx));
        let subscriptions = vec![
            cx.subscribe(&search, |this, _, event, cx| match event {
                InputEvent::Change => {
                    this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    this.pointed = None;
                    this.sort(cx);
                }
                InputEvent::PressEnter { .. } => {
                    let first = this.lines.iter().find_map(|line| match line {
                        Line::Emotes(emotes) => emotes.first().cloned(),
                        Line::Heading(_) => None,
                    });
                    first.into_iter().for_each(|emote| this.pick(&emote, true, cx));
                }
                _ => {}
            }),
            // Both change all the time, but rarely in what emotes there are.
            cx.observe(&channel, |this, _, cx| this.refresh(cx)),
            cx.observe(&hub, |this, _, cx| this.refresh(cx)),
        ];
        let from = (channel.read(cx).emotes.clone(), hub.read(cx).user_emotes.len());
        let mut this = Self {
            hub,
            channel,
            search,
            lines: Rc::default(),
            from,
            pointed: None,
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        this.sort(cx);
        this
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let index = self.channel.read(cx).emotes.clone();
        let mine = self.hub.read(cx).user_emotes.len();
        if !Arc::ptr_eq(&index, &self.from.0) || mine != self.from.1 {
            self.from = (index, mine);
            self.sort(cx);
        }
    }

    fn sort(&mut self, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let search = self.search.read(cx).value();
        let recent = &hub.settings.recent_emotes;
        self.lines = Rc::new(lines(&self.from.0, &hub.user_emotes, recent, &search));
        cx.notify();
    }

    fn pick(&mut self, emote: &Emote, done: bool, cx: &mut Context<Self>) {
        let name = emote.name.clone();
        // The list itself waits until next time, so nothing moves under the pointer.
        self.hub.update(cx, |hub, cx| hub.change(cx, |s| s.used_emote(&name)));
        cx.emit(PickerEvent::Picked { name, done });
    }
}

impl Render for EmotePicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette(cx);
        let images = self.hub.read(cx).images.clone();
        let (lines, picker, dim, hover) = (self.lines.clone(), cx.entity(), p.dim, p.raised);
        let list = uniform_list("emotes", lines.len(), move |range, _, _| {
            let line = |ix: usize| {
                let row = div().h(px(CELL)).flex().items_center();
                let emotes = match &lines[ix] {
                    Line::Heading(text) => {
                        let text = div().text_size(px(12.)).text_color(dim).child(text.clone());
                        return row.items_end().pb(px(4.)).px(px(4.)).child(text);
                    }
                    Line::Emotes(emotes) => emotes.iter().enumerate(),
                };
                row.children(emotes.map(|(at, emote)| {
                    let (over, pick) = (picker.clone(), picker.clone());
                    let (pointed, picked) = (emote.clone(), emote.clone());
                    let nth = ix * COLUMNS + at;
                    div()
                        .id(("emote", nth))
                        .debug_selector(move || format!("emote-{nth}"))
                        .size(px(CELL))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child(emote_preview(emote.clone(), images.clone()))
                        .on_hover(move |inside, _, cx| {
                            over.update(cx, |this, cx| {
                                if *inside {
                                    this.pointed = Some(pointed.clone());
                                } else if this.pointed.as_ref() == Some(&pointed) {
                                    this.pointed = None;
                                }
                                cx.notify();
                            });
                        })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            pick.update(cx, |this, cx| this.pick(&picked, false, cx));
                        })
                }))
            };
            range.map(line).collect()
        });
        let about = match &self.pointed {
            Some(emote) if emote.zero_width => {
                format!("{}, {}, goes on top of the one before", emote.name, emote.provider.label())
            }
            Some(emote) => format!("{}, {}", emote.name, emote.provider.label()),
            None if self.lines.is_empty() => String::new(),
            None => "Enter takes the first one".into(),
        };
        let nothing = if self.search.read(cx).value().trim().is_empty() {
            "No emotes have loaded yet"
        } else {
            "No emote has that name"
        };
        div()
            .occlude()
            .key_context("EmotePicker")
            .capture_action(cx.listener(|_, _: &Escape, _, cx| cx.emit(PickerEvent::Close)))
            .w(px(CELL * COLUMNS as f32 + 18.))
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .bg(p.surface)
            .text_color(p.text)
            .text_size(px(13.5))
            .border_1()
            .border_color(p.border)
            .rounded(px(10.))
            .shadow_lg()
            .child(Input::new(&self.search).small())
            .child(
                div()
                    .h(px(CELL * LINES))
                    .when(self.lines.is_empty(), |d| {
                        d.flex().items_center().justify_center().text_color(p.dim).child(nothing)
                    })
                    .when(!self.lines.is_empty(), |d| {
                        d.child(list.track_scroll(&self.scroll).size_full())
                    }),
            )
            .child(div().h(px(18.)).truncate().text_size(px(12.)).text_color(p.dim).child(about))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_and_finds() {
        let emote = |provider, name: &str| Emote::new(provider, name, name, "", "");
        let mut shared = EmoteIndex::default();
        shared.insert(emote(Provider::Bttv, "catJAM"));
        shared.insert(emote(Provider::SevenTv, "Clap"));
        let mut own = EmoteIndex::default();
        own.insert(emote(Provider::SevenTv, "annCat"));
        own.insert(emote(Provider::Ffz, "Clap"));
        let index = shared.with_own(&own);
        let mine = [Arc::new(emote(Provider::Twitch, "Kappa"))];
        let show = |recent: &[&str], search: &str| {
            let recent: Vec<_> = recent.iter().map(|r| r.to_string()).collect();
            let text = |line| match line {
                Line::Heading(text) => format!("# {text}"),
                Line::Emotes(emotes) => {
                    emotes.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(" ")
                }
            };
            lines(&index, &mine, &recent, search).into_iter().map(text).collect::<Vec<_>>()
        };
        assert_eq!(
            show(&["Kappa", "gone"], ""),
            [
                "# Used recently",
                "Kappa",
                "# Only in this chat",
                "annCat Clap",
                "# Twitch",
                "Kappa",
                "# BTTV",
                "catJAM"
            ]
        );
        assert_eq!(show(&["Kappa"], " CAT "), ["# Found", "catJAM annCat"]);
        assert!(show(&[], "zzz").is_empty());
    }
}
