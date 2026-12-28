//! The web page has the keyboard nearly all the time, and on Windows the menu's
//! shortcuts don't get past it. This passes them on.

use anyhow::Result;
use webview2_com::{
    AcceleratorKeyPressedEventHandler,
    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{HACCEL, MSG, TranslateAcceleratorW, WM_KEYDOWN},
};
use wry::{WebView, WebViewExtWindows};

/// The Edit menu works by pressing these keys for the user, so passing them on
/// would go round forever. The page handles them well by itself.
pub(crate) fn edits(key: u32) -> bool {
    u8::try_from(key).is_ok_and(|key| b"ACVXYZ".contains(&key))
}

/// Both `window` and the menu's table of shortcuts have to outlive the view.
pub fn pass_on(view: &WebView, window: isize, table: isize) -> Result<()> {
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, pressed| {
        let Some(pressed) = pressed else { return Ok(()) };
        let (mut kind, mut key) = (Default::default(), 0);
        // SAFETY: Both are written to before they are read.
        unsafe {
            pressed.KeyEventKind(&mut kind)?;
            pressed.VirtualKey(&mut key)?;
        }
        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN || edits(key) {
            return Ok(());
        }
        let window = HWND(window as _);
        let message = MSG {
            hwnd: window,
            message: WM_KEYDOWN,
            wParam: WPARAM(key as usize),
            lParam: LPARAM(1),
            ..Default::default()
        };
        // SAFETY: The window and the table are still there, see above.
        unsafe {
            if TranslateAcceleratorW(window, HACCEL(table as _), &message) != 0 {
                pressed.SetHandled(true)?;
            }
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: The view is alive, and keeps the handler for as long as it is.
    unsafe { view.controller().add_AcceleratorKeyPressed(&handler, &mut token)? };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::edits;

    #[test]
    fn editing_stays_with_the_page() {
        assert!("ACVXYZ".bytes().all(|key| edits(key.into())));
        // Shortcuts of the menu itself, and a key above every letter.
        assert!(!"QRTWM".bytes().any(|key| edits(key.into())) && !edits(0xDB) && !edits(0x141));
    }
}
