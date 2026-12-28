//! The web view as a part of another program's window. Windows always shows it
//! above what that window draws itself, so the parts of it where something else
//! should be seen are cut out.

use crate::{Tell, WebPage, configure, shortcuts::edits};
use anyhow::Result;
use player_link::session::{Browser, Page};
use std::{path::Path, rc::Rc};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, ContainsFullScreenElementChangedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    },
    ProcessFailedEventHandler,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    Graphics::Gdi::{
        CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_DIFF, SetWindowRgn,
    },
    UI::{
        Input::KeyboardAndMouse::{
            EnableWindow, GetFocus, GetKeyState, SetFocus, VK_CONTROL, VK_MENU,
        },
        WindowsAndMessaging::{IsChild, PostMessageW, WM_KEYDOWN},
    },
};
use wry::{
    Rect, WebContext, WebViewBuilder, WebViewExtWindows,
    dpi::{PhysicalPosition, PhysicalSize},
    raw_window_handle::{RawWindowHandle, Win32WindowHandle, WindowHandle},
};

/// In pixels of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// How round its corners are.
    pub round: i32,
}

/// Where the web view is in the window, and what is above it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub area: Area,
    /// In the window too, not in the web view.
    pub above: Vec<Area>,
    /// A dialog is open, so clicks beside it are for the window.
    pub blocked: bool,
    /// Where the window is on the screen.
    pub window: (i32, i32),
}

/// What the page has for the window, apart from the player's own business.
pub enum Heard {
    /// A shortcut was pressed in the page.
    Key(u32),
    /// The page wants the whole screen, or no longer does.
    Full(bool),
}

pub struct Inside<T> {
    page: WebPage<T>,
    /// Outlives the page.
    _context: WebContext,
    window: HWND,
    own: HWND,
    now: Place,
    visible: bool,
}

impl<T: Tell> Inside<T> {
    /// Waits for the web view, and runs other events of the window meanwhile.
    pub fn new(
        window: isize,
        path: &Path,
        tell: T,
        heard: impl Fn(Heard) + Clone + 'static,
    ) -> Result<Self> {
        let mut context = WebContext::new(Some(path.with_file_name("profile")));
        let handle = std::num::NonZeroIsize::new(window).expect("windows are never zero");
        // SAFETY: The caller's window is open.
        let parent = unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(handle)))
        };
        let builder = WebViewBuilder::new_with_web_context(&mut context);
        let view = configure(builder, path, tell.clone())
            .with_visible(false)
            .with_focused(false)
            .build_as_child(&parent)?;
        let controller = view.controller();
        let mut own = HWND::default();
        let mut token = 0;
        let crashed = tell.clone();
        let failed = ProcessFailedEventHandler::create(Box::new(move |_, what| {
            let mut kind = Default::default();
            // SAFETY: It is written to before it is read.
            unsafe { what.map(|what| what.ProcessFailedKind(&mut kind)).transpose()? };
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                crashed(Page::Crashed);
            }
            Ok(())
        }));
        let full = heard.clone();
        let filled =
            ContainsFullScreenElementChangedEventHandler::create(Box::new(move |view, _| {
                let mut yes = Default::default();
                // SAFETY: It is written to before it is read.
                unsafe { view.map(|view| view.ContainsFullScreenElement(&mut yes)).transpose()? };
                full(Heard::Full(yes.as_bool()));
                Ok(())
            }));
        let pressed = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, pressed| {
            let Some(pressed) = pressed else { return Ok(()) };
            let (mut kind, mut code) = (Default::default(), 0);
            // SAFETY: Both are written to before they are read.
            unsafe {
                pressed.KeyEventKind(&mut kind)?;
                pressed.VirtualKey(&mut code)?;
                // With Alt it is AltGr, which types characters like @.
                let control =
                    GetKeyState(VK_CONTROL.0.into()) < 0 && GetKeyState(VK_MENU.0.into()) >= 0;
                // Control itself is not a shortcut yet.
                let shortcut = control && code != u32::from(VK_CONTROL.0) && !edits(code);
                if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && shortcut {
                    pressed.SetHandled(true)?;
                    heard(Heard::Key(code));
                }
            }
            Ok(())
        }));
        // SAFETY: The view is alive, and keeps the handlers for as long as it is.
        unsafe {
            controller.ParentWindow(&mut own)?;
            controller.add_AcceleratorKeyPressed(&pressed, &mut token)?;
            view.webview().add_ProcessFailed(&failed, &mut token)?;
            view.webview().add_ContainsFullScreenElementChanged(&filled, &mut token)?;
        }
        Ok(Self {
            page: WebPage::new(Rc::new(view), tell),
            _context: context,
            window: HWND(window as _),
            own,
            now: Place::default(),
            visible: false,
        })
    }

    pub fn page(&self) -> &impl Browser {
        &self.page
    }

    pub fn place(&mut self, place: Place) {
        if place == self.now {
            return;
        }
        let (old, area) = (std::mem::replace(&mut self.now, place), self.now.area);
        if old.area != area {
            let bounds = Rect {
                position: PhysicalPosition::new(area.x, area.y).into(),
                size: PhysicalSize::new(area.width.max(0) as u32, area.height.max(0) as u32).into(),
            };
            self.page.view.set_bounds(bounds).ok();
        }
        if old.window != self.now.window {
            // Or lists that the page opens would be where the window was.
            // SAFETY: The view is alive.
            unsafe { self.page.view.controller().NotifyParentWindowPositionChanged().ok() };
        }
        if old.area != area || old.above != self.now.above {
            self.cut();
        }
        if old.blocked != self.now.blocked {
            if self.now.blocked {
                self.give_back_keyboard();
            }
            // SAFETY: The web view's window is there for as long as the view. One that
            // is off leaves the mouse to the window it is in.
            unsafe { _ = EnableWindow(self.own, !self.now.blocked) };
            // As dark as the rest of the window behind a dialog.
            let light = if self.now.blocked { "brightness(.55)" } else { "" };
            let dim = format!("document.documentElement.style.filter = '{light}'");
            self.page.view.evaluate_script(&dim).ok();
        }
    }

    fn cut(&self) {
        let Place { area, above, .. } = &self.now;
        // SAFETY: The system owns the whole region once it is set. The others are deleted.
        unsafe {
            if above.is_empty() {
                SetWindowRgn(self.own, None, true);
                return;
            }
            let whole = CreateRectRgn(0, 0, area.width, area.height);
            for hole in above {
                let (x, y) = (hole.x - area.x, hole.y - area.y);
                let (right, bottom) = (x + hole.width + 1, y + hole.height + 1);
                let part = CreateRoundRectRgn(x, y, right, bottom, hole.round * 2, hole.round * 2);
                CombineRgn(Some(whole), Some(whole), Some(part), RGN_DIFF);
                _ = DeleteObject(part.into());
            }
            SetWindowRgn(self.own, Some(whole), true);
        }
    }

    pub fn show(&mut self, visible: bool) {
        if self.visible != visible {
            self.visible = visible;
            self.page.view.set_visible(visible).ok();
        }
    }

    pub fn focus(&self) {
        self.page.view.focus().ok();
    }

    pub fn leave_full_screen(&self) {
        self.page.view.evaluate_script("document.exitFullscreen()").ok();
    }

    /// The window gets the keyboard if the page has it.
    pub fn give_back_keyboard(&self) {
        // SAFETY: Calls with a window that is gone only fail.
        unsafe {
            if IsChild(self.window, GetFocus()).as_bool() {
                SetFocus(Some(self.window)).ok();
            }
        }
    }

    /// Lets the window have a key that was pressed in the page, and all after it.
    pub fn press(&self, key: u32) {
        self.give_back_keyboard();
        // SAFETY: As above.
        unsafe {
            PostMessageW(Some(self.window), WM_KEYDOWN, WPARAM(key as usize), LPARAM(1)).ok();
        }
    }
}
