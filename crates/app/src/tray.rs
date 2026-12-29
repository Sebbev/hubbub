//! The icon in the menu bar (macOS) or notification area (Windows).

/// Whether there can be an icon. Without one, nothing brings back an app whose
/// windows are all closed.
pub const EXISTS: bool = cfg!(any(target_os = "macos", windows));

#[cfg(any(target_os = "macos", windows))]
mod icon {
    use crate::{hub::Hub, windows};
    use gpui::App;
    use tray_icon::{
        Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent,
        menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    };

    enum Tray {
        Open,
        Mute,
        Quit,
    }

    /// The logo: in one color for macOS, which fits it to the menu bar, and in
    /// full for Windows, where the taskbar can be light or dark.
    fn logo() -> Icon {
        let png: &[u8] = if cfg!(windows) {
            include_bytes!("../assets/logo/tray.png")
        } else {
            include_bytes!("../assets/logo/menu.png")
        };
        let image = image::load_from_memory(png).expect("a working picture").into_rgba8();
        let (width, height) = image.dimensions();
        Icon::from_rgba(image.into_raw(), width, height).expect("a square icon")
    }

    pub fn install(cx: &mut App) {
        let hub = Hub::global(cx);
        let notify = hub.read(cx).settings.notify.desktop;
        let open = MenuItem::new("Open", true, None);
        let mute = CheckMenuItem::new("Notifications", true, notify, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        let line = PredefinedMenuItem::separator();
        menu.append_items(&[&open, &mute, &line, &quit]).ok();
        let tray = TrayIconBuilder::new();
        #[cfg(target_os = "macos")]
        let tray = tray.with_icon_templated(logo());
        #[cfg(windows)]
        let tray = tray.with_icon(logo());
        let tray = tray
            .with_tooltip(chat_core::APP_NAME)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(cfg!(target_os = "macos"))
            .build();
        let tray: TrayIcon = match tray {
            Ok(tray) => tray,
            Err(error) => {
                eprintln!("no tray icon: {error}");
                return;
            }
        };

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let clicks = tx.clone();
        let (open, muted, quit) = (open.id().clone(), mute.id().clone(), quit.id().clone());
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            let message = match event.id() {
                id if *id == open => Tray::Open,
                id if *id == muted => Tray::Mute,
                id if *id == quit => Tray::Quit,
                _ => return,
            };
            tx.send(message).ok();
        })));
        TrayIconEvent::set_event_handler(Some(move |event| {
            if cfg!(windows)
                && matches!(event, TrayIconEvent::DoubleClick { button: MouseButton::Left, .. })
            {
                clicks.send(Tray::Open).ok();
            }
        }));
        cx.spawn(async move |cx| {
            while let Some(message) = rx.recv().await {
                cx.update(|cx| match message {
                    Tray::Open => windows::open_main(cx),
                    Tray::Quit => cx.quit(),
                    Tray::Mute => Hub::global(cx).update(cx, |hub, cx| {
                        hub.change(cx, |s| s.notify.desktop = !s.notify.desktop);
                    }),
                });
            }
        })
        .detach();

        // Owns the icon, and keeps its count and check mark up to date.
        let mut shown = usize::MAX;
        cx.observe(&hub, move |hub, cx| {
            let mentions = hub.read(cx).unread_mentions(cx);
            if mentions != shown {
                shown = mentions;
                tray.set_title(Some(if mentions == 0 {
                    String::new()
                } else {
                    mentions.to_string()
                }));
                // Windows has no room for text beside the icon.
                #[cfg(windows)]
                tray.set_tooltip(Some(match mentions {
                    0 => chat_core::APP_NAME.to_string(),
                    1 => format!("{} (1 mention)", chat_core::APP_NAME),
                    n => format!("{} ({n} mentions)", chat_core::APP_NAME),
                }))
                .ok();
            }
            mute.set_checked(hub.read(cx).settings.notify.desktop);
        })
        .detach();
    }
}

#[cfg(any(target_os = "macos", windows))]
pub use icon::install;

#[cfg(not(any(target_os = "macos", windows)))]
pub fn install(_: &mut gpui::App) {}
