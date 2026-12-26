//! Which system this is, for people who report a problem.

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
    None
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(any(windows, target_os = "macos"))]
    fn knows_its_version() {
        let name = super::name();
        let version = name.split_once(' ').expect("a version").1;
        assert!(version.split('.').all(|part| part.parse::<u32>().is_ok()), "{name}");
    }
}
