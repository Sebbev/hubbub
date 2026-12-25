//! The icon in the menu bar (macOS) or notification area (Windows).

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

    /// A filled speech bubble. macOS recolors it to suit the menu bar.
    fn bubble() -> Icon {
        const SIZE: u32 = 36;
        let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                // A rounded box, plus a tail at the bottom left.
                let (dx, dy) = ((fx - 18.).abs() - 9., (fy - 15.5).abs() - 5.5);
                let outside = dx.max(0.).hypot(dy.max(0.)) - 6.;
                let tail = fy > 24. && fy < 33. && fx > 9. && fx - 9. < 33. - fy;
                let dot = [11., 18., 25.].iter().any(|cx| (fx - cx).hypot(fy - 15.5) < 2.1);
                let mut alpha = (0.5 - outside).clamp(0., 1.);
                if tail {
                    alpha = 1.;
                }
                if dot {
                    alpha = 0.;
                }
                // macOS colors it to fit the menu bar. The Windows taskbar can be
                // light or dark, so there it needs a color that shows on both.
                let [r, g, b] = if cfg!(windows) { [38, 166, 134] } else { [0; 3] };
                pixels.extend([r, g, b, (alpha * 255.) as u8]);
            }
        }
        Icon::from_rgba(pixels, SIZE, SIZE).expect("a square icon")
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
        let tray = tray.with_icon_templated(bubble());
        #[cfg(windows)]
        let tray = tray.with_icon(bubble());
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
