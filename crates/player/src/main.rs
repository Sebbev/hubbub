//! Twitch's own player in a window of its own, for systems where the app can't
//! show it next to the chats. A separate process, so whatever happens in here
//! can't take the chats down with it.
#![cfg_attr(windows, windows_subsystem = "windows")]

use anyhow::{Context, Result};
use muda::{
    CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu, accelerator::Accelerator,
};
use player::{Tell, WebPage, configure};
use player_link::{
    FromPlayer, Saved, ToPlayer,
    session::{Host, Page, Session},
};
use std::{io, path::PathBuf, rc::Rc};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopWindowTarget},
    window::{Window, WindowBuilder},
};
use wry::{WebContext, WebView, WebViewBuilder};

enum Msg {
    App(ToPlayer),
    AppGone,
    Menu(String),
    Page(Page),
}

fn main() -> Result<()> {
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    let path = path.context("Hubbub starts this program")?;
    // WebKit can leave files in the folder it was started from.
    #[cfg(target_os = "linux")]
    if let Some(folder) = path.parent().filter(|folder| folder.is_absolute()) {
        std::fs::create_dir_all(folder)?;
        std::env::set_current_dir(folder)?;
    }

    let events = EventLoopBuilder::<Msg>::with_user_event().build();
    let to_loop = events.create_proxy();
    std::thread::spawn({
        let to_loop = to_loop.clone();
        move || {
            for command in player_link::receive(io::stdin().lock()) {
                to_loop.send_event(Msg::App(command)).ok();
            }
            to_loop.send_event(Msg::AppGone).ok();
        }
    });
    MenuEvent::set_event_handler(Some(std::sync::Arc::new({
        let to_loop = to_loop.clone();
        move |event: MenuEvent| {
            to_loop.send_event(Msg::Menu(event.id.0.clone())).ok();
        }
    })));

    let tell = move |page| {
        to_loop.send_event(Msg::Page(page)).ok();
    };
    let mut player = Player::new(&events, tell, path)?;
    events.run(move |event, _, flow| {
        let quit = match event {
            Event::UserEvent(message) => player.message(message),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => true,
            _ => player.session.tick(&mut player.frame),
        };
        *flow = ControlFlow::WaitUntil(player.session.next_check);
        if quit {
            player.session.save(&player.frame);
            *flow = ControlFlow::Exit;
        }
    })
}

struct Frame {
    window: Window,
    view: Rc<WebView>,
}

impl Host for Frame {
    fn title(&mut self, title: &str) {
        self.window.set_title(title);
    }

    fn show(&mut self, front: bool) {
        if !self.window.is_visible() {
            self.window.set_visible(true);
        }
        if front {
            self.window.set_minimized(false);
            self.window.set_focus();
            // Or typing would go to the window around the page.
            self.view.focus().ok();
        }
    }

    fn hide(&mut self) {
        self.window.set_visible(false);
    }

    fn tell(&mut self, message: FromPlayer) -> bool {
        player_link::send(&mut io::stdout(), &message).is_ok()
    }

    fn window(&self) -> Option<[f64; 4]> {
        let window = &self.window;
        if !window.is_visible() || window.is_minimized() || window.fullscreen().is_some() {
            return None;
        }
        let scale = window.scale_factor();
        let at = window.outer_position().ok()?.to_logical::<f64>(scale);
        let size = inner_size(window);
        Some([at.x, at.y, size.width, size.height])
    }
}

#[cfg(not(target_os = "linux"))]
fn inner_size(window: &Window) -> LogicalSize<f64> {
    window.inner_size().to_logical(window.scale_factor())
}

/// tao counts the title bar and shadow that GTK draws as well, so the window
/// would get larger every time.
#[cfg(target_os = "linux")]
fn inner_size(window: &Window) -> LogicalSize<f64> {
    use gtk::prelude::GtkWindowExt;
    use tao::platform::unix::WindowExtUnix;
    let (width, height) = window.gtk_window().size();
    LogicalSize::new(width.into(), height.into())
}

struct Player {
    session: Session,
    frame: Frame,
    // The web view keeps using these.
    _context: WebContext,
    _menu: Menu,
    on_top: CheckMenuItem,
}

impl Player {
    fn new(target: &EventLoopWindowTarget<Msg>, tell: impl Tell, path: PathBuf) -> Result<Self> {
        let saved = Saved::load(&path);
        let mut builder = WindowBuilder::new()
            .with_title("Hubbub Player")
            .with_visible(false)
            .with_always_on_top(saved.keep_on_top)
            // Twitch requires at least this much room for its player.
            .with_min_inner_size(LogicalSize::new(400., 300.))
            .with_inner_size(LogicalSize::new(960., 540.));
        // GTK would draw the menu's dark text on it.
        if !cfg!(target_os = "linux") {
            builder = builder.with_background_color((0, 0, 0, 255));
        }
        if let Some([x, y, width, height]) = saved.window {
            builder = builder.with_inner_size(LogicalSize::new(width, height));
            let on_a_screen = target.available_monitors().any(|m| {
                let scale = m.scale_factor();
                let (at, size) =
                    (m.position().to_logical::<f64>(scale), m.size().to_logical::<f64>(scale));
                (at.x..at.x + size.width - 80.).contains(&x)
                    && (at.y..at.y + size.height - 40.).contains(&y)
            });
            if on_a_screen {
                builder = builder.with_position(LogicalPosition::new(x, y));
            }
        }
        #[cfg(windows)]
        let builder = {
            use tao::{platform::windows::IconExtWindows, window::Icon};
            builder.with_window_icon(Icon::from_resource(1, None).ok())
        };
        let window = builder.build(target)?;
        let (menu, on_top) = menus(saved.keep_on_top)?;
        #[cfg(target_os = "macos")]
        menu.init_for_nsapp();
        #[cfg(windows)]
        unsafe {
            use tao::platform::windows::WindowExtWindows;
            menu.init_for_hwnd(window.hwnd() as _)?;
            // The menu took its room from the page, and what is left would be
            // saved: the window would get smaller every time.
            let [_, _, width, height] = saved.window.unwrap_or([0., 0., 960., 540.]);
            window.set_inner_size(LogicalSize::new(width, height));
        }

        #[cfg(target_os = "linux")]
        {
            use tao::platform::unix::WindowExtUnix;
            menu.init_for_gtk_window(window.gtk_window(), window.default_vbox())?;
        }

        let mut context = WebContext::new(Some(path.with_file_name("profile")));
        let web_view = WebViewBuilder::new_with_web_context(&mut context);
        let view = Rc::new(build(configure(web_view, &path, tell.clone()), &window)?);
        #[cfg(windows)]
        {
            use tao::platform::windows::WindowExtWindows;
            player::shortcuts::pass_on(&view, window.hwnd() as _, menu.haccel())?;
        }
        Ok(Self {
            session: Session::new(Box::new(WebPage::new(view.clone(), tell)), path),
            frame: Frame { window, view },
            _context: context,
            _menu: menu,
            on_top,
        })
    }

    /// Returns whether to quit.
    fn message(&mut self, message: Msg) -> bool {
        match message {
            Msg::App(command) => self.session.command(command, &mut self.frame),
            Msg::AppGone => true,
            Msg::Menu(id) => self.menu(&id),
            Msg::Page(page) => self.session.page(page, &mut self.frame),
        }
    }

    fn menu(&mut self, id: &str) -> bool {
        match id {
            "quit" => return true,
            "reload" => self.session.reload(),
            "on_top" => {
                self.session.saved.keep_on_top = self.on_top.is_checked();
                self.frame.window.set_always_on_top(self.on_top.is_checked());
                self.session.save(&self.frame);
            }
            "back" => return self.session.back(&mut self.frame),
            "sign_in" => return self.session.command(ToPlayer::SignIn, &mut self.frame),
            "sign_out" => return self.session.command(ToPlayer::SignOut, &mut self.frame),
            _ => {}
        }
        false
    }
}

fn build(builder: WebViewBuilder, window: &Window) -> Result<WebView> {
    #[cfg(any(target_os = "macos", windows))]
    let view = builder.build(window)?;
    #[cfg(not(any(target_os = "macos", windows)))]
    let view = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().context("the window has no content")?)?
    };
    Ok(view)
}

fn menus(keep_on_top: bool) -> Result<(Menu, CheckMenuItem)> {
    let key = |keys: &str| keys.parse::<Accelerator>().ok();
    let item = |id: &str, text: &str, keys: &str| MenuItem::with_id(id, text, true, key(keys));
    let on_top = CheckMenuItem::with_id(
        "on_top",
        "Keep on Top",
        true,
        keep_on_top,
        key("CmdOrCtrl+Shift+T"),
    );
    let line = PredefinedMenuItem::separator;
    let menu = Menu::new();
    menu.append_items(&[
        &Submenu::with_items(
            "Hubbub Player",
            true,
            &[
                #[cfg(target_os = "macos")]
                &PredefinedMenuItem::hide(None),
                #[cfg(target_os = "macos")]
                &PredefinedMenuItem::hide_others(None),
                #[cfg(target_os = "macos")]
                &line(),
                &item("quit", "Quit Hubbub Player", "CmdOrCtrl+Q"),
            ],
        )?,
        // Without this menu, macOS has no Copy and Paste keys in the page.
        &Submenu::with_items(
            "Edit",
            true,
            &[
                &PredefinedMenuItem::undo(None),
                &PredefinedMenuItem::redo(None),
                &line(),
                &PredefinedMenuItem::cut(None),
                &PredefinedMenuItem::copy(None),
                &PredefinedMenuItem::paste(None),
                &PredefinedMenuItem::select_all(None),
            ],
        )?,
        &Submenu::with_items(
            "View",
            true,
            &[
                &item("back", "Back to Stream", "CmdOrCtrl+["),
                &item("reload", "Reload", "CmdOrCtrl+R"),
            ],
        )?,
        &Submenu::with_items(
            "Account",
            true,
            &[
                &item("sign_in", "Sign In to Twitch…", ""),
                &item("sign_out", "Sign Out of the Player", ""),
            ],
        )?,
        &Submenu::with_items(
            "Window",
            true,
            &[
                &on_top,
                &PredefinedMenuItem::minimize(None),
                #[cfg(target_os = "macos")]
                &PredefinedMenuItem::fullscreen(None),
                &line(),
                &item("quit", "Close", "CmdOrCtrl+W"),
            ],
        )?,
    ])?;
    Ok((menu, on_top))
}
