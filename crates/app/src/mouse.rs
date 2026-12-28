//! Where the mouse is while the system moves a window, when no window hears about it.
//! Only Windows tells so far.

use gpui::{Pixels, Point, Window};
#[cfg(windows)]
use gpui::{point, px};

/// Whether the main button is down.
#[cfg(windows)]
pub fn held() -> bool {
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
        WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON},
    };
    // SAFETY: Neither takes anything but a number.
    unsafe {
        let button = if GetSystemMetrics(SM_SWAPBUTTON) == 0 { VK_LBUTTON } else { VK_RBUTTON };
        GetAsyncKeyState(button.into()) < 0
    }
}

/// Where it is in this window, if nothing but the window `own` is in between.
#[cfg(windows)]
pub fn over(window: &Window, own: Option<isize>) -> Option<Point<Pixels>> {
    use windows_sys::Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::{PtInRect, ScreenToClient},
        UI::WindowsAndMessaging::{
            GW_HWNDFIRST, GW_HWNDNEXT, GetCursorPos, GetWindow, GetWindowRect, IsIconic,
            IsWindowVisible,
        },
    };
    let raw = crate::ghost::raw(window)? as HWND;
    let own = own? as HWND;
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: Calls with a window that is gone only fail, and what they write
    // to outlives them.
    unsafe {
        if IsIconic(raw) != 0 || GetCursorPos(&mut at) == 0 {
            return None;
        }
        // From the front to the back.
        let mut next = GetWindow(raw, GW_HWNDFIRST);
        while next != raw {
            if next.is_null() {
                return None;
            }
            let mut area = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if next != own
                && IsWindowVisible(next) != 0
                && !hidden(next)
                && GetWindowRect(next, &mut area) != 0
                && PtInRect(&area, at) != 0
            {
                return None;
            }
            next = GetWindow(next, GW_HWNDNEXT);
        }
        if ScreenToClient(raw, &mut at) == 0 {
            return None;
        }
    }
    let scale = window.scale_factor();
    Some(point(px(at.x as f32 / scale), px(at.y as f32 / scale)))
}

/// Many windows count as visible but are not on the screen, or let the mouse through.
#[cfg(windows)]
fn hidden(window: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::{
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongW, WS_EX_TRANSPARENT},
    };
    let mut cloaked = 0u32;
    // SAFETY: `cloaked` outlives the call and is as large as it says.
    unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED as u32,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        cloaked != 0 || GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0
    }
}

/// Takes a window off the screen while it can still be moved, and puts it back.
#[cfg(windows)]
pub fn veil(window: Option<isize>, on: bool) {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
    let Some(window) = window else { return };
    let on = i32::from(on);
    // SAFETY: `on` outlives the call and is as large as it says.
    unsafe {
        DwmSetWindowAttribute(
            window as _,
            DWMWA_CLOAK as u32,
            (&raw const on).cast(),
            size_of::<i32>() as u32,
        );
    }
}

#[cfg(not(windows))]
pub fn held() -> bool {
    false
}

#[cfg(not(windows))]
pub fn over(_: &Window, _: Option<isize>) -> Option<Point<Pixels>> {
    None
}

#[cfg(not(windows))]
pub fn veil(_: Option<isize>, _: bool) {}
