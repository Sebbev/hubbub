//! Windows starts another copy each time a program is opened, also when the
//! first one is only in the notification area. Two copies would share the same
//! settings and logs and notify twice, so a second one hands over and stops.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    ptr::null,
};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
    UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
};

/// Hears about every later start. `None` means another copy already uses these
/// settings, and has been told to show itself.
pub fn only(settings: &Path) -> Option<UnboundedReceiver<()>> {
    let mut hash = DefaultHasher::new();
    settings.hash(&mut hash);
    // "Local" means for this signed-in user only.
    let name = format!("Local\\{}-{:016x}", chat_core::APP_ID, hash.finish());
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: The name ends in a zero and outlives the call.
    let (event, error) = unsafe { (CreateEventW(null(), 0, 0, name.as_ptr()), GetLastError()) };
    let (tx, rx) = unbounded_channel();
    if event.is_null() {
        // Two copies are better than none.
        eprintln!("could not look for a running copy: error {error}");
        std::mem::forget(tx);
        return Some(rx);
    }
    if error == ERROR_ALREADY_EXISTS {
        // SAFETY: The event was just opened. This copy was started by the user,
        // so it may pass on the right to come to the front.
        unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(event);
        }
        return None;
    }
    // Stays open for as long as this copy runs.
    let event = event as usize;
    std::thread::spawn(move || {
        // SAFETY: Nothing closes the event.
        while unsafe { WaitForSingleObject(event as _, INFINITE) } == WAIT_OBJECT_0 {
            if tx.send(()).is_err() {
                break;
            }
        }
    });
    Some(rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_copy_wakes_the_first() {
        let folder = std::env::temp_dir().join(format!("instance-{}", std::process::id()));
        let mut first = only(&folder.join("a.toml")).expect("nothing runs yet");
        assert!(only(&folder.join("b.toml")).is_some(), "other settings, other app");
        assert!(first.try_recv().is_err());
        assert!(only(&folder.join("a.toml")).is_none());
        assert_eq!(first.blocking_recv(), Some(()));
    }
}
