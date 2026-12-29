//! The icon in the tray, for desktops that have one. It goes over D-Bus, so it
//! needs no GTK. Many desktops have no tray, and it can also come and go.

use crate::{front, hub::Hub, system, windows};
use chat_core::APP_NAME;
use gpui::{App, AsyncApp, Entity};
use ksni::{
    Category, Error, Icon, MenuItem, ToolTip,
    blocking::TrayMethods,
    menu::{CheckmarkItem, StandardItem},
};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

/// How long the tray may be away before a window has to take its place. A bar
/// that restarts is back well before that.
const AWAY: Duration = Duration::from_secs(10);

enum Tray {
    /// With what lets the window take the focus, if the desktop gave that.
    Open(Option<String>),
    Mute,
    Quit,
    There(bool),
}

struct Item {
    tx: UnboundedSender<Tray>,
    mentions: usize,
    notify: bool,
}

impl Item {
    fn send(&self, message: Tray) {
        self.tx.send(message).ok();
    }
}

fn tooltip(mentions: usize) -> String {
    match mentions {
        0 => APP_NAME.to_string(),
        1 => format!("{APP_NAME} (1 mention)"),
        n => format!("{APP_NAME} ({n} mentions)"),
    }
}

fn logo() -> Icon {
    let png = include_bytes!("../assets/logo/tray.png");
    let image = image::load_from_memory(png).expect("a working picture").into_rgba8();
    let (width, height) = image.dimensions();
    let mut data = image.into_raw();
    // The tray wants the opacity first.
    data.chunks_exact_mut(4).for_each(|pixel| pixel.rotate_right(1));
    Icon { width: width as i32, height: height as i32, data }
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        chat_core::APP_ID.into()
    }

    fn title(&self) -> String {
        APP_NAME.into()
    }

    fn category(&self) -> Category {
        Category::Communications
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![logo()]
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip { title: tooltip(self.mentions), ..Default::default() }
    }

    fn activate(&mut self, _: i32, _: i32, token: Option<String>) {
        self.send(Tray::Open(token));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let open = StandardItem {
            label: "Open".into(),
            activate: Box::new(|item: &mut Self, token| item.send(Tray::Open(token))),
            ..Default::default()
        };
        let mute = CheckmarkItem {
            label: "Notifications".into(),
            checked: self.notify,
            activate: Box::new(|item: &mut Self, _| item.send(Tray::Mute)),
            ..Default::default()
        };
        let quit = StandardItem {
            label: "Quit".into(),
            activate: Box::new(|item: &mut Self, _| item.send(Tray::Quit)),
            ..Default::default()
        };
        vec![open.into(), mute.into(), MenuItem::Separator, quit.into()]
    }

    fn tray_available(&self) {
        self.send(Tray::There(true));
    }

    fn tray_unavailable(&self, _: Error) -> bool {
        self.send(Tray::There(false));
        // Goes on waiting for one.
        true
    }
}

pub fn install(cx: &mut App) {
    let hub = Hub::global(cx);
    let (tx, mut rx) = unbounded_channel();
    // Comes before anything the tray itself says.
    tx.send(Tray::There(true)).ok();
    let notify = hub.read(cx).settings.notify.desktop;
    let item = Item { tx, mentions: 0, notify };
    // Asking the desktop can take a moment.
    let started = cx.background_executor().spawn(async move {
        // A Flatpak may not take the name that trays usually have.
        item.assume_sni_available(true).disable_dbus_name(system::flatpak().is_some()).spawn()
    });
    cx.spawn(async move |cx| {
        let tray = match started.await {
            Ok(tray) => tray,
            Err(error) => {
                eprintln!("no tray icon: {error}");
                return;
            }
        };
        // Keeps the count and check mark up to date.
        cx.update(|cx| {
            let mut shown = (0, notify);
            cx.observe(&hub, move |hub, cx| {
                let hub = hub.read(cx);
                let now = (hub.unread_mentions(cx), hub.settings.notify.desktop);
                if now != shown {
                    shown = now;
                    tray.update(|item| (item.mentions, item.notify) = now);
                }
            })
            .detach();
            hub.update(cx, |_, cx| cx.notify());
        });
        while let Some(message) = rx.recv().await {
            match message {
                Tray::Open(token) => cx.update(|cx| front::open(&token.unwrap_or_default(), cx)),
                Tray::Quit => cx.update(|cx| cx.quit()),
                Tray::Mute => hub.update(cx, |hub, cx| {
                    hub.change(cx, |s| s.notify.desktop = !s.notify.desktop);
                }),
                Tray::There(there) => {
                    hub.update(cx, |hub, cx| {
                        hub.tray = there;
                        cx.notify();
                    });
                    if !there {
                        cx.spawn({
                            let hub = hub.clone();
                            async move |cx| stay_in_reach(hub, cx).await
                        })
                        .detach();
                    }
                }
            }
        }
        // It stopped for good.
        hub.update(cx, |hub, cx| {
            hub.tray = false;
            cx.notify();
        });
        stay_in_reach(hub, cx).await;
    })
    .detach();
}

/// Without a tray and a window there would be no way back to the app.
pub async fn stay_in_reach(hub: Entity<Hub>, cx: &mut AsyncApp) {
    cx.background_executor().timer(AWAY).await;
    cx.update(|cx| {
        if !hub.read(cx).tray && cx.windows().is_empty() {
            windows::open_main(cx);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logo_has_its_opacity_first() {
        let icon = logo();
        assert_eq!(icon.data.len() as i32, icon.width * icon.height * 4);
        assert_eq!(icon.data[0], 0, "the corner is see-through");
        let middle = icon.data.len() / 2 + icon.width as usize * 2;
        assert_eq!(icon.data[middle], 255, "and the middle isn't");
    }

    #[test]
    fn says_how_many_mentions_wait() {
        assert_eq!([0, 1, 2].map(tooltip), ["Hubbub", "Hubbub (1 mention)", "Hubbub (2 mentions)"]);
    }
}
