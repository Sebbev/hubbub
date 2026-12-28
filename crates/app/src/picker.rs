//! All emotes that work in a chat, to click instead of writing their names.

use crate::{
    hub::{Channel, Hub},
    pane::emote_preview,
    ui,
};
use chat_core::{Emote, EmoteIndex, EmoteSet, Provider};
use gpui::{
    App, AppContext, Context, Entity, EventEmitter, InteractiveElement, IntoElement, MouseButton,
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

/// Everything that can be sent in one chat.
struct Sources<'a> {
    index: &'a EmoteIndex,
    /// The login of the user.
    me: &'a str,
    /// Only for followers of this channel.
    followers: &'a [Arc<Emote>],
    sets: &'a [EmoteSet],
    /// The ID of the channel, whose set comes first.
    here: Option<&'a str>,
    recent: &'a [String],
}

impl Sources<'_> {
    /// Under headings, without those that another one with the same name hides.
    fn groups(&self) -> Vec<(Provider, String, Vec<Arc<Emote>>)> {
        let mut groups = Vec::new();
        let by_name = |emotes: &mut Vec<Arc<Emote>>| {
            emotes.sort_by_cached_key(|e| (e.name.to_lowercase(), e.name.clone()));
        };
        let mut seen: HashSet<&str> = self.index.iter().map(|e| e.name.as_str()).collect();
        let mut twitch = Vec::new();
        let mut here: Vec<_> = self.followers.iter().collect();
        for set in self.sets {
            if !set.owner_id.is_empty() && self.here == Some(set.owner_id.as_str()) {
                here.extend(&set.emotes);
            } else {
                let heading = match (set.owner_id.is_empty(), set.owner.is_empty()) {
                    (true, _) => "Twitch, for everyone".into(),
                    (false, true) => "Twitch, from another channel".into(),
                    (false, false) => format!("Twitch, from {}", set.owner),
                };
                twitch.push((heading, set.emotes.iter().collect()));
            }
        }
        twitch.insert(0, ("Twitch, from this channel".to_owned(), here));
        for (heading, emotes) in twitch {
            let emotes = emotes.into_iter().filter(|e| seen.insert(e.name.as_str()));
            groups.push((Provider::Twitch, heading, emotes.cloned().collect::<Vec<_>>()));
        }
        let own = |emote: &Emote| self.index.is_own(&emote.name);
        for (only_here, suffix) in [(true, "only in this chat"), (false, "in every chat")] {
            for provider in [Provider::SevenTv, Provider::Bttv, Provider::Ffz] {
                let fits = |e: &&Arc<Emote>| {
                    e.provider == provider && own(e) == only_here && e.works_for(self.me)
                };
                let emotes = self.index.iter().filter(fits).cloned().collect();
                groups.push((provider, format!("{}, {suffix}", provider.label()), emotes));
            }
        }
        // First what is special about this chat, last what always works.
        groups.sort_by_key(|(_, heading, _)| match heading.as_str() {
            "Twitch, from this channel" => 0,
            heading if heading.ends_with("only in this chat") => 1,
            "Twitch, for everyone" => 3,
            heading if heading.ends_with("in every chat") => 4,
            _ => 2,
        });
        groups.retain(|(_, _, emotes)| !emotes.is_empty());
        groups.iter_mut().for_each(|(_, _, emotes)| by_name(emotes));
        groups
    }

    /// Sorted into groups, or the best matches first while searching.
    fn lines(&self, tab: Option<Provider>, search: &str) -> Vec<Line> {
        let groups = self.groups();
        let mut out = Vec::new();
        let mut group = |heading: &str, emotes: Vec<Arc<Emote>>| {
            if !emotes.is_empty() {
                out.push(Line::Heading(heading.into()));
                out.extend(emotes.chunks(COLUMNS).map(|line| Line::Emotes(line.to_vec())));
            }
        };
        let shown = groups.iter().filter(|(provider, ..)| tab.is_none_or(|tab| tab == *provider));
        let search = search.trim().to_lowercase();
        if !search.is_empty() {
            let mut found: Vec<_> = shown
                .flat_map(|(_, _, emotes)| emotes)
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
        if tab.is_none() {
            let all = || groups.iter().flat_map(|(_, _, emotes)| emotes);
            let used = self.recent.iter().filter_map(|n| all().find(|e| e.name == *n).cloned());
            group("Used recently", used.collect());
        }
        shown.for_each(|(_, heading, emotes)| group(heading, emotes.clone()));
        out
    }
}

pub struct EmotePicker {
    hub: Entity<Hub>,
    channel: Entity<Channel>,
    search: Entity<InputState>,
    lines: Rc<Vec<Line>>,
    /// What the lines were made from.
    from: (Arc<EmoteIndex>, usize, usize),
    /// `None` shows all.
    tab: Option<Provider>,
    /// Those there are any emotes from.
    tabs: Vec<Provider>,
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
        let from = Self::sources(&hub, &channel, cx);
        let mut this = Self {
            hub,
            channel,
            search,
            lines: Rc::default(),
            from,
            tab: None,
            tabs: Vec::new(),
            pointed: None,
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        this.sort(cx);
        this
    }

    fn sources(
        hub: &Entity<Hub>,
        channel: &Entity<Channel>,
        cx: &App,
    ) -> (Arc<EmoteIndex>, usize, usize) {
        let channel = channel.read(cx);
        let mine = hub.read(cx).user_emotes.len();
        (channel.emotes.clone(), mine, channel.follower_emotes.len())
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let now = Self::sources(&self.hub, &self.channel, cx);
        let same = Arc::ptr_eq(&now.0, &self.from.0);
        if !same || (now.1, now.2) != (self.from.1, self.from.2) {
            self.from = now;
            self.sort(cx);
        }
    }

    fn show_tab(&mut self, tab: Option<Provider>, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        self.pointed = None;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.search.update(cx, |input, cx| input.focus(window, cx));
        self.sort(cx);
    }

    fn sort(&mut self, cx: &mut Context<Self>) {
        let (hub, channel) = (self.hub.read(cx), self.channel.read(cx));
        let sources = Sources {
            index: &channel.emotes,
            me: hub.account().map_or("", |a| a.login.as_str()),
            followers: &channel.follower_emotes,
            sets: &hub.emote_sets,
            here: channel.id.as_deref(),
            recent: &hub.settings.recent_emotes,
        };
        let have: HashSet<_> = sources.groups().iter().map(|(provider, ..)| *provider).collect();
        let lines = sources.lines(self.tab, &self.search.read(cx).value());
        self.tabs = [Provider::Twitch, Provider::SevenTv, Provider::Bttv, Provider::Ffz]
            .into_iter()
            .filter(|p| have.contains(p))
            .collect();
        self.lines = Rc::new(lines);
        cx.notify();
    }

    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette(cx);
        let tabs = std::iter::once(None).chain(self.tabs.iter().copied().map(Some));
        let tabs = tabs.enumerate().map(|(ix, tab)| {
            let on = tab == self.tab;
            div()
                .id(("emote-tab", ix))
                .debug_selector(move || format!("emote-tab-{ix}"))
                .px(px(9.))
                .py(px(3.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(12.5))
                .text_color(if on { p.text } else { p.dim })
                .when(on, |d| d.bg(p.raised))
                .hover(|s| s.bg(p.raised))
                .child(tab.map_or("All", Provider::label))
                .on_click(cx.listener(move |this, _, window, cx| this.show_tab(tab, window, cx)))
        });
        div().flex().gap(px(4.)).children(tabs.collect::<Vec<_>>())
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
            Some(emote) if emote.effects != 0 => {
                format!("{}, {}, changes the one before", emote.name, emote.provider.label())
            }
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
            "No emote here has that name"
        };
        div()
            .relative()
            .child(ui::above(10., false))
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
            .child(self.tabs(cx))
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
        let twitch = |name| Arc::new(emote(Provider::Twitch, name));
        let set = |id: &str, owner: &str, name| EmoteSet {
            owner_id: id.into(),
            owner: owner.into(),
            emotes: vec![twitch(name)],
        };
        let sets = [set("2", "Bob", "bobHi"), set("1", "Ann", "annHi"), set("", "", "Kappa")];
        let followers = [twitch("annFollow"), twitch("Clap")];
        let show = |recent: &[&str], tab: Option<Provider>, search: &str| {
            let recent: Vec<_> = recent.iter().map(|r| r.to_string()).collect();
            let sources = Sources {
                index: &index,
                me: "ann",
                followers: &followers,
                sets: &sets,
                here: Some("1"),
                recent: &recent,
            };
            let text = |line| match line {
                Line::Heading(text) => format!("# {text}"),
                Line::Emotes(emotes) => {
                    emotes.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(" ")
                }
            };
            sources.lines(tab, search).into_iter().map(text).collect::<Vec<_>>()
        };
        assert_eq!(
            show(&["Kappa", "gone"], None, ""),
            [
                "# Used recently",
                "Kappa",
                "# Twitch, from this channel",
                "annFollow annHi",
                "# 7TV, only in this chat",
                "annCat",
                "# FFZ, only in this chat",
                "Clap",
                "# Twitch, from Bob",
                "bobHi",
                "# Twitch, for everyone",
                "Kappa",
                "# BTTV, in every chat",
                "catJAM",
            ]
        );
        let bttv = show(&["Kappa"], Some(Provider::Bttv), "");
        assert_eq!(bttv, ["# BTTV, in every chat", "catJAM"]);
        assert_eq!(show(&["Kappa"], None, " CAT "), ["# Found", "catJAM annCat"]);
        assert_eq!(show(&[], Some(Provider::SevenTv), "cat"), ["# Found", "annCat"]);
        assert!(show(&[], None, "zzz").is_empty());
    }
}
