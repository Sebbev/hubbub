//! Which system this is, for people who report a problem, and whether it slept.

use std::time::{Duration, SystemTime};

/// Notices that the computer has slept, from being asked every few seconds.
pub struct Naps(SystemTime);

impl Naps {
    pub fn new(now: SystemTime) -> Self {
        Self(now)
    }

    /// Whether much more time has passed since the last call than while awake.
    /// The clock on the wall, because the others can stand still during sleep.
    pub fn woke(&mut self, now: SystemTime) -> bool {
        let since = now.duration_since(std::mem::replace(&mut self.0, now));
        since.is_ok_and(|time| time > Duration::from_secs(15))
    }
}

/// The app's name inside a Flatpak, which is also its launcher's, or `None` outside one.
pub fn flatpak() -> Option<String> {
    let inside = cfg!(target_os = "linux") && std::path::Path::new("/.flatpak-info").exists();
    inside.then(|| std::env::var("FLATPAK_ID").ok()).flatten()
}

/// Such as "Windows 10.0.26100" (which is Windows 11) or "macOS 15.2".
pub fn name() -> String {
    let version = version().unwrap_or_default();
    let system = if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    };
    format!("{system} {version}").trim_end().to_owned()
}

/// Windows tells most programs an older version than the real one, but not here.
#[cfg(windows)]
fn version() -> Option<String> {
    use windows_sys::{
        Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        w,
    };
    let mut text = [0u16; 16];
    let mut bytes = size_of_val(&text) as u32;
    // SAFETY: Both names end in a zero, and `bytes` is the room in `text`.
    let error = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let end = text.iter().position(|c| *c == 0)?;
    (error == 0).then(|| format!("10.0.{}", String::from_utf16_lossy(&text[..end])))
}

#[cfg(target_os = "macos")]
fn version() -> Option<String> {
    let answer = std::process::Command::new("sw_vers").arg("-productVersion").output().ok()?;
    Some(String::from_utf8(answer.stdout).ok()?.trim().to_owned())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn version() -> Option<String> {
    flatpak().map(|_| "(Flatpak)".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_gap_means_the_computer_slept() {
        let start = SystemTime::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut naps = Naps::new(start);
        let woke = [2, 4, 3604, 3606, 3600, 3602].map(|seconds| naps.woke(at(seconds)));
        // The clock being set back is no sleep.
        assert_eq!(woke, [false, false, true, false, false, false]);
    }

    #[test]
    #[cfg(any(windows, target_os = "macos"))]
    fn knows_its_version() {
        let name = name();
        let version = name.split_once(' ').expect("a version").1;
        assert!(version.split('.').all(|part| part.parse::<u32>().is_ok()), "{name}");
    }
}
