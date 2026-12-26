//! Notices when a program for streaming runs, for streamer mode.

/// In lower case, without ".exe".
const PROGRAMS: &[&str] = &[
    "obs",
    "obs32",
    "obs64",
    "prismlivestudio",
    "prism live studio",
    "streamlabs desktop",
    "streamlabs obs",
    "twitchstudio",
    "vmix",
    "vmix64",
    "xsplit.core",
];

fn streams(program: &str) -> bool {
    let name = program.rsplit('/').next().unwrap_or(program).trim().to_lowercase();
    PROGRAMS.contains(&name.strip_suffix(".exe").unwrap_or(&name))
}

/// Takes a few milliseconds, so not for the main thread.
#[cfg(windows)]
pub fn running() -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
    };
    // SAFETY: the entry's size is set as the call requires, and the snapshot is
    // closed once, after its last use.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        let mut found = false;
        while more && !found {
            let end = entry.szExeFile.iter().position(|c| *c == 0);
            let name = &entry.szExeFile[..end.unwrap_or(entry.szExeFile.len())];
            found = streams(&String::from_utf16_lossy(name));
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
        found
    }
}

#[cfg(not(windows))]
pub fn running() -> bool {
    let list = std::process::Command::new("ps").args(["-A", "-o", "comm="]).output();
    list.is_ok_and(|list| String::from_utf8_lossy(&list.stdout).lines().any(streams))
}

#[cfg(test)]
mod tests {
    #[test]
    fn knows_the_programs_by_name() {
        for name in ["obs64.exe", "OBS", "/Applications/OBS.app/Contents/MacOS/OBS"] {
            assert!(super::streams(name), "{name}");
        }
        assert!(!super::streams("jobs.exe") && !super::streams("obsidian.exe"));
        super::running();
    }
}
