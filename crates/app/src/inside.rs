//! The docked player on Windows. GPUI has no place for a web view there, so it
//! lies on top of the window, and what should be above it is cut out of it.
//!
//! Nearly everything about a web view runs other events of the window, which
//! can't be handled while the app is busy. So all of it happens in a task.

use crate::{mouse, stage::Opened};
use anyhow::{Context as _, Result};
use gpui::{
    App, Bounds, DispatchPhase, Global, IntoElement, MouseDownEvent, Pixels, Styled, Window,
    WindowId, canvas, px,
};
use player::inside::{Area, Heard, Inside, Place};
use player_link::session::{Browser, Page};
use std::{cell::Cell, path::Path, rc::Rc};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

enum Job {
    Load(String),
    Reload,
    AskSignedIn,
    Forget,
    AskEmpty,
    Place(Place),
    Show(bool),
    Focus,
    GiveBackKeyboard,
    Heard(Heard),
}

/// What is drawn above the player in this frame.
#[derive(Default)]
struct Above {
    /// The window with the player, while it is being drawn.
    window: Option<WindowId>,
    areas: Vec<(Bounds<Pixels>, Pixels)>,
    blocked: bool,
}

impl Global for Above {}

/// Goes into everything that can be above the player, to be seen there.
pub fn above(round: Pixels, blocks: bool) -> impl IntoElement {
    let tell = move |bounds, window: &mut Window, cx: &mut App| {
        let above = cx.default_global::<Above>();
        if above.window == Some(window.window_handle().window_id()) {
            above.areas.push((bounds, round));
            above.blocked |= blocks;
        }
    };
    canvas(tell, |_, _, _, _| ()).absolute().inset_0()
}

/// The web view, from the app's side. It goes with the last of these.
#[derive(Clone)]
pub struct Picture {
    jobs: UnboundedSender<Job>,
    /// The page has the whole screen.
    full: Rc<Cell<bool>>,
}

impl Picture {
    /// One without a web view, and what that would be told about its place.
    #[cfg(test)]
    pub fn fake() -> (Self, impl FnMut() -> Option<Place>) {
        let (jobs, mut todo) = unbounded_channel();
        let last = move || {
            let mut last = None;
            while let Ok(job) = todo.try_recv() {
                if let Job::Place(place) = job {
                    last = Some(place);
                }
            }
            last
        };
        (Self { jobs, full: Rc::default() }, last)
    }

    fn send(&self, job: Job) {
        self.jobs.send(job).ok();
    }

    pub fn show(&self, visible: bool) {
        self.send(Job::Show(visible));
    }

    pub fn focus(&self) {
        self.send(Job::Focus);
    }

    /// The place for it. The web view follows once the frame is complete.
    pub fn draw(&self) -> impl IntoElement + use<> {
        let (place, press) = (self.clone(), self.clone());
        let measure = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let own = window.window_handle().window_id();
            let scale = window.scale_factor();
            let bounds = if place.full.get() {
                Bounds::new(Default::default(), window.viewport_size())
            } else {
                bounds
            };
            let at = window.bounds().origin;
            let at = (f32::from(at.x) as i32, f32::from(at.y) as i32);
            // Everything above it comes after it.
            *cx.default_global::<Above>() = Above { window: Some(own), ..Above::default() };
            cx.defer(move |cx| {
                let area = |bounds: Bounds<Pixels>, round: Pixels| {
                    let at = |at: Pixels| (f32::from(at) * scale).round() as i32;
                    let (x, y) = (at(bounds.left()), at(bounds.top()));
                    let (width, height) = (at(bounds.right()) - x, at(bounds.bottom()) - y);
                    Area { x, y, width, height, round: at(round) }
                };
                let above = std::mem::take(cx.default_global::<Above>());
                let over = above.areas.iter().filter(|(over, _)| over.intersects(&bounds));
                let areas = over.map(|(bounds, round)| area(*bounds, *round)).collect();
                place.send(Job::Place(Place {
                    area: area(bounds, px(0.)),
                    above: areas,
                    blocked: above.blocked,
                    window: at,
                }));
            });
        };
        let listen = move |_, _, window: &mut Window, _: &mut App| {
            window.on_mouse_event(move |_: &MouseDownEvent, phase, _, _| {
                if phase == DispatchPhase::Capture {
                    press.send(Job::GiveBackKeyboard);
                }
            });
        };
        canvas(measure, listen).size_full()
    }
}

impl Browser for Picture {
    fn load(&self, url: &str) {
        self.send(Job::Load(url.to_owned()));
    }

    fn reload(&self) {
        self.send(Job::Reload);
    }

    fn ask_signed_in(&self) {
        self.send(Job::AskSignedIn);
    }

    fn forget(&self) {
        self.send(Job::Forget);
    }

    fn ask_empty(&self) {
        self.send(Job::AskEmpty);
    }
}

pub fn open(
    path: &Path,
    pages: UnboundedSender<Page>,
    window: &mut Window,
    cx: &mut App,
) -> Result<Opened> {
    let raw = mouse::raw(window).context("this window has no place for it")?;
    let (jobs, mut todo) = unbounded_channel();
    let (path, back) = (path.to_owned(), jobs.downgrade());
    let (full, handle) = (Rc::new(Cell::new(false)), window.window_handle());
    let picture = Picture { jobs, full: full.clone() };
    cx.spawn(async move |cx| {
        let tell = move |page| {
            pages.send(page).ok();
        };
        let heard = move |heard| {
            if let Some(back) = back.upgrade() {
                back.send(Job::Heard(heard)).ok();
            }
        };
        // Whether the window has the whole screen because of the page.
        let mut filled = false;
        let mut fill = |yes: bool, cx: &mut gpui::AsyncApp| {
            full.set(yes);
            handle
                .update(cx, |_, window, _| {
                    if yes && !window.is_fullscreen() || !yes && filled && window.is_fullscreen() {
                        window.toggle_fullscreen();
                        filled = yes;
                    }
                    window.refresh();
                })
                .ok();
        };
        let mut inside = match Inside::new(raw, &path, tell, heard) {
            Ok(inside) => inside,
            Err(error) => {
                let why = format!("The player could not be opened: {error:#}");
                return cx.update(|cx| {
                    crate::hub::Hub::global(cx).update(cx, |hub, cx| {
                        let channel = hub.player.channel.clone();
                        hub.player_closed(cx);
                        hub.player_failed(channel, why, cx);
                    });
                });
            }
        };
        while let Some(job) = todo.recv().await {
            match job {
                Job::Load(url) => inside.page().load(&url),
                Job::Reload => inside.page().reload(),
                Job::AskSignedIn => inside.page().ask_signed_in(),
                Job::Forget => inside.page().forget(),
                Job::AskEmpty => inside.page().ask_empty(),
                Job::Place(place) => inside.place(place),
                Job::Show(visible) => inside.show(visible),
                Job::Focus => inside.focus(),
                Job::GiveBackKeyboard => inside.give_back_keyboard(),
                Job::Heard(Heard::Full(yes)) => fill(yes, cx),
                Job::Heard(Heard::Key(key)) => {
                    if full.get() {
                        // What it opens would be behind the stream.
                        inside.leave_full_screen();
                    }
                    inside.press(key);
                }
            }
        }
        drop(inside);
        if full.get() {
            fill(false, cx);
        }
    })
    .detach();
    Ok((Box::new(picture.clone()), Some(picture)))
}
