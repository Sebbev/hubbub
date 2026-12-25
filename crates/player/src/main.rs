//! Twitch's own player in a window of its own. A separate process, so whatever
//! happens in here can't take the chats down with it.
//!
//! Twitch's pages keep their cookies in a profile that belongs to this player
//! only. The user signs in on Twitch's page; nothing here reads the password or
//! the sign-in itself, only whether there is one.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod flow;

use anyhow::{Context, Result};
use flow::{Effect, Flow, Screen};
use muda::{
    CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu, accelerator::Accelerator,
};
use player_link::{FromPlayer, Saved, ToPlayer};
use std::{
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    window::{Window, WindowBuilder},
};
use wry::{
    BackgroundThrottlingPolicy, NewWindowResponse, PageLoadEvent, PermissionResponse, WebContext,
    WebView, WebViewBuilder,
};

/// Answers only yes or no; the cookie's value never leaves the page.
const IS_SIGNED_IN: &str = "/(^|\\.)twitch\\.tv$/.test(location.hostname) \
    ? /(^|; )auth-token=./.test(document.cookie) : null";

enum Msg {
    App(ToPlayer),
    AppGone,
    Menu(String),
    Loading(String),
    Loaded,
    Popup(String),
    SignedIn(bool),
    Crashed,
}

fn main() -> Result<()> {
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    let path = path.context("Hubbub starts this program")?;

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

    let mut player = Player::new(&events, to_loop, path)?;
    events.run(move |event, _, flow| {
        let quit = match event {
            Event::UserEvent(message) => player.message(message),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => true,
            _ => player.tick(),
        };
        *flow = ControlFlow::WaitUntil(player.next_check);
        if quit {
            player.save();
            *flow = ControlFlow::Exit;
        }
    })
}

struct Player {
    window: Window,
    view: WebView,
    // The web view keeps using these.
    _context: WebContext,
    _menu: Menu,
    on_top: CheckMenuItem,
    to_loop: EventLoopProxy<Msg>,
    path: PathBuf,
    saved: Saved,
    flow: Flow,
    next_check: Instant,
    /// Set when there is nothing left to show.
    quit_at: Option<Instant>,
    /// How many times to look for leftovers after signing out.
    forgetting: u8,
}

impl Player {
    fn new(
        target: &EventLoopWindowTarget<Msg>,
        to_loop: EventLoopProxy<Msg>,
        path: PathBuf,
    ) -> Result<Self> {
        let saved = Saved::load(&path);
        let mut builder = WindowBuilder::new()
            .with_title("Hubbub Player")
            .with_visible(false)
            .with_always_on_top(saved.keep_on_top)
            .with_background_color((0, 0, 0, 255))
            // Twitch requires at least this much room for its player.
            .with_min_inner_size(LogicalSize::new(400., 300.))
            .with_inner_size(LogicalSize::new(960., 540.));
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
        let window = builder.build(target)?;
        let (menu, on_top) = menus(saved.keep_on_top)?;
        #[cfg(target_os = "macos")]
        menu.init_for_nsapp();
        #[cfg(windows)]
        unsafe {
            use tao::platform::windows::WindowExtWindows;
            menu.init_for_hwnd(window.hwnd() as _)?;
        }

        let mut context = WebContext::new(Some(path.with_file_name("profile")));
        let view = web_view(&window, &mut context, &to_loop, &path)?;
        Ok(Self {
            window,
            view,
            _context: context,
            _menu: menu,
            on_top,
            to_loop,
            path,
            saved,
            flow: Flow::default(),
            next_check: Instant::now() + Duration::from_secs(5),
            quit_at: None,
            forgetting: 0,
        })
    }

    /// Returns whether to quit, as does everything below that can end the player.
    fn message(&mut self, message: Msg) -> bool {
        let effects = match message {
            Msg::App(command) => self.flow.command(command),
            Msg::AppGone => return true,
            Msg::Menu(id) => return self.menu(&id),
            Msg::Loading(url) => {
                self.window.set_title(&self.flow.title(&url));
                self.flow.moved_to(&url)
            }
            Msg::Loaded => {
                self.check_soon();
                Vec::new()
            }
            Msg::Popup(url) if flow::host(&url).is_some() => {
                vec![Effect::Tell(FromPlayer::Link { url })]
            }
            Msg::Popup(_) => Vec::new(),
            Msg::SignedIn(yes) => {
                if self.flow.screen != Screen::SigningOut {
                    self.saved.signed_in = yes;
                }
                self.flow.signed_in(yes)
            }
            Msg::Crashed => {
                self.view.reload().ok();
                Vec::new()
            }
        };
        self.perform(effects)
    }

    fn menu(&mut self, id: &str) -> bool {
        let effects = match id {
            "quit" => return true,
            "reload" => {
                self.view.reload().ok();
                Vec::new()
            }
            "on_top" => {
                self.saved.keep_on_top = self.on_top.is_checked();
                self.window.set_always_on_top(self.saved.keep_on_top);
                self.save();
                Vec::new()
            }
            "back" if self.flow.screen != Screen::SigningOut => self.flow.back(),
            "sign_in" => self.flow.command(ToPlayer::SignIn),
            "sign_out" => self.flow.command(ToPlayer::SignOut),
            _ => Vec::new(),
        };
        self.perform(effects)
    }

    fn perform(&mut self, effects: Vec<Effect>) -> bool {
        for effect in effects {
            match effect {
                Effect::Load(url) => {
                    self.window.set_title(&self.flow.title(&url));
                    self.view.load_url(&url).ok();
                }
                Effect::Show(front) => {
                    self.quit_at = None;
                    if !self.window.is_visible() {
                        self.window.set_visible(true);
                    }
                    if front {
                        self.window.set_minimized(false);
                        self.window.set_focus();
                        self.view.focus().ok();
                    }
                }
                Effect::Forget => {
                    // An empty page can't put anything back while it is removed.
                    self.view.load_url("about:blank").ok();
                    self.forgetting = 6;
                    self.next_check = Instant::now() + Duration::from_millis(400);
                }
                Effect::Tell(message) => {
                    if player_link::send(&mut io::stdout(), &message).is_err() {
                        return true;
                    }
                    self.save();
                }
                Effect::Quit => {
                    // Gives the web view time to write a new sign-in to disk.
                    self.save();
                    self.window.set_visible(false);
                    self.quit_at = Some(Instant::now() + Duration::from_secs(2));
                    self.next_check = Instant::now() + Duration::from_secs(2);
                }
            }
        }
        false
    }

    fn check_soon(&mut self) {
        if self.flow.screen != Screen::SigningOut {
            self.next_check = Instant::now() + Duration::from_millis(700);
        }
    }

    fn tick(&mut self) -> bool {
        if self.quit_at.is_some_and(|at| Instant::now() >= at) {
            return true;
        }
        if Instant::now() < self.next_check {
            return false;
        }
        if self.flow.screen == Screen::SigningOut {
            return self.forget();
        }
        let wait = match self.flow.screen {
            Screen::SignIn | Screen::Approve => 1,
            _ => 20,
        };
        self.next_check = Instant::now() + Duration::from_secs(wait);
        let to_loop = self.to_loop.clone();
        let answer = move |answer: String| {
            if let Ok(yes) = answer.parse() {
                to_loop.send_event(Msg::SignedIn(yes)).ok();
            }
        };
        self.view.evaluate_script_with_callback(IS_SIGNED_IN, answer).ok();
        false
    }

    /// Removes everything Twitch saved, and only calls it done once it's gone.
    fn forget(&mut self) -> bool {
        self.next_check = Instant::now() + Duration::from_millis(700);
        // The first round only removes; the later ones look first.
        if self.forgetting < 6 && self.view.cookies().is_ok_and(|c| c.is_empty()) {
            self.saved.signed_in = false;
            let effects = self.flow.forgotten();
            return self.perform(effects);
        }
        if self.forgetting == 0 {
            // Twitch's page will say who is still signed in.
            let effects = self.flow.back();
            return self.perform(effects);
        }
        self.forgetting -= 1;
        self.view.clear_all_browsing_data().ok();
        false
    }

    fn save(&mut self) {
        if self.window.is_visible()
            && !self.window.is_minimized()
            && self.window.fullscreen().is_none()
            && let Ok(at) = self.window.outer_position()
        {
            let scale = self.window.scale_factor();
            let at = at.to_logical::<f64>(scale);
            let size = self.window.inner_size().to_logical::<f64>(scale);
            self.saved.window = Some([at.x, at.y, size.width, size.height]);
        }
        if let Err(error) = self.saved.save(&self.path) {
            eprintln!("The player's settings could not be saved: {error}");
        }
    }
}

fn web_view(
    window: &Window,
    context: &mut WebContext,
    to_loop: &EventLoopProxy<Msg>,
    path: &Path,
) -> Result<WebView> {
    let (loads, popups) = (to_loop.clone(), to_loop.clone());
    let builder = WebViewBuilder::new_with_web_context(context)
        .with_url("about:blank")
        .with_background_color((0, 0, 0, 255))
        .with_autoplay(true)
        .with_clipboard(true)
        // Sound keeps playing while the window is behind something else.
        .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
        // Called for frames inside the page too, so it only keeps out other
        // programs' addresses. `Flow::moved_to` decides about the page itself.
        .with_navigation_handler(|url| {
            ["https://", "http://", "about:", "blob:", "data:"].iter().any(|s| url.starts_with(s))
        })
        .with_on_page_load_handler(move |event, url| {
            let message = match event {
                PageLoadEvent::Started => Msg::Loading(url),
                PageLoadEvent::Finished => Msg::Loaded,
            };
            loads.send_event(message).ok();
        })
        .with_new_window_req_handler(move |url, _| {
            popups.send_event(Msg::Popup(url)).ok();
            NewWindowResponse::Deny
        })
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_download_started_handler(|_, _| false);
    #[cfg(target_os = "macos")]
    let builder = {
        use wry::WebViewBuilderExtDarwin;
        let crashes = to_loop.clone();
        builder
            .with_data_store_identifier(profile_id(path))
            .with_on_web_content_process_terminate_handler(move || {
                crashes.send_event(Msg::Crashed).ok();
            })
    };
    #[cfg(not(target_os = "macos"))]
    let _ = path;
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

/// macOS keeps web profiles by number instead of by folder. Tying the number
/// to the folder gives a test run its own profile.
#[cfg(target_os = "macos")]
fn profile_id(path: &Path) -> [u8; 16] {
    let mut hash = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128;
    for byte in path.as_os_str().as_encoded_bytes() {
        hash = (hash ^ u128::from(*byte)).wrapping_mul(0x0100_0000_0000_0000_0000_013b);
    }
    hash.to_be_bytes()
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
                &PredefinedMenuItem::hide(None),
                &PredefinedMenuItem::hide_others(None),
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
                &PredefinedMenuItem::fullscreen(None),
                &line(),
                &item("quit", "Close", "CmdOrCtrl+W"),
            ],
        )?,
    ])?;
    Ok((menu, on_top))
}
