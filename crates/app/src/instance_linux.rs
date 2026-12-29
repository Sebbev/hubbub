//! Starting the app again starts another copy. Two copies would share the same
//! settings and logs and notify twice, so a second one hands over and stops.

use std::{
    fs::{self, File, TryLockError},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// Longer than any token.
const LARGEST: u64 = 4096;

/// Hears about every later start, and what lets this copy take the focus then:
/// the token that whatever started the other got from the desktop, or nothing.
/// `None` means another copy already uses these
/// settings, and has been told to show itself.
pub fn only(settings: &Path) -> Option<UnboundedReceiver<String>> {
    // Only this user can open it, and it is emptied when they sign out.
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let folder = folder.map(|folder| shared(folder, crate::system::flatpak()));
    let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
    let first = only_in(folder.as_deref(), settings, &token);
    if first.is_none() {
        // Without a token, the desktop may leave the window where it is.
        eprintln!("{} is already open", chat_core::APP_NAME);
    }
    first
}

/// Every start of a Flatpak has a folder of its own there, except for this one in it.
fn shared(folder: PathBuf, flatpak: Option<String>) -> PathBuf {
    match flatpak {
        Some(id) => folder.join("app").join(id),
        None => folder,
    }
}

fn only_in(
    folder: Option<&Path>,
    settings: &Path,
    token: &str,
) -> Option<UnboundedReceiver<String>> {
    let (tx, rx) = unbounded_channel();
    let result = match folder {
        Some(folder) => claim(folder, settings, token, tx.clone()),
        None => Err(io::Error::other("there is no folder for it")),
    };
    match result {
        Ok(true) => Some(rx),
        Ok(false) => None,
        Err(error) => {
            // Two copies are better than none.
            eprintln!("could not look for a running copy: {error}");
            std::mem::forget(tx);
            Some(rx)
        }
    }
}

/// Returns whether this is the only copy.
fn claim(
    folder: &Path,
    settings: &Path,
    token: &str,
    tx: UnboundedSender<String>,
) -> io::Result<bool> {
    let mut hash = DefaultHasher::new();
    settings.hash(&mut hash);
    let name = format!("{}-{:016x}", chat_core::APP_ID, hash.finish());
    let socket = folder.join(format!("{name}.sock"));
    // The system lets go of the lock however a copy ends, but leaves its socket.
    let lock = File::create(folder.join(format!("{name}.lock")))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return wake(&socket, token).map(|()| false),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    fs::remove_file(&socket).or_else(|error| match error.kind() {
        io::ErrorKind::NotFound => Ok(()),
        _ => Err(error),
    })?;
    let listener = UnixListener::bind(&socket)?;
    std::thread::spawn(move || {
        // Held for as long as this copy runs.
        let _lock = lock;
        for start in listener.incoming() {
            let Ok(start) = start else { continue };
            let mut token = String::new();
            // Being started at all is what counts.
            start.set_read_timeout(Some(Duration::from_secs(1))).ok();
            start.take(LARGEST).read_to_string(&mut token).ok();
            if tx.send(token).is_err() {
                break;
            }
        }
    });
    Ok(true)
}

fn wake(socket: &Path, token: &str) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match UnixStream::connect(socket) {
            Ok(mut first) => {
                first.write_all(token.as_bytes()).ok();
                return Ok(());
            }
            Err(error) if tries == 20 => return Err(error),
            // It may have started only just now.
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
        tries += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("instance-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_second_copy_wakes_the_first() {
        let folder = folder("second");
        let only = |settings: &str| only_in(Some(&folder), Path::new(settings), "token");
        let mut first = only("a.toml").expect("nothing runs yet");
        assert!(only("b.toml").is_some(), "other settings, other app");
        assert!(first.try_recv().is_err());
        assert!(only("a.toml").is_none());
        assert_eq!(first.blocking_recv().as_deref(), Some("token"));
        assert!(only("a.toml").is_none(), "and every time after that");
        assert_eq!(first.blocking_recv().as_deref(), Some("token"));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_a_crash_leaves_behind_is_no_copy() {
        let folder = folder("crash");
        drop(only_in(Some(&folder), Path::new("other.toml"), ""));
        let left = fs::read_dir(&folder).unwrap().map(|file| file.unwrap().path());
        let left: Vec<_> = left.filter(|path| path.extension().unwrap() == "sock").collect();
        // The same socket, with nobody behind it.
        fs::remove_file(&left[0]).unwrap();
        drop(UnixListener::bind(&left[0]).unwrap());
        let lock = left[0].with_extension("lock");
        fs::remove_file(&lock).unwrap();
        assert!(UnixStream::connect(&left[0]).is_err());
        assert!(only_in(Some(&folder), Path::new("other.toml"), "").is_some());
        assert!(UnixStream::connect(&left[0]).is_ok(), "it listens again");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn copies_of_a_flatpak_meet_in_its_own_folder() {
        let at = |id: Option<&str>| shared("/run/user/1".into(), id.map(str::to_owned));
        assert_eq!(at(None), Path::new("/run/user/1"));
        assert_eq!(at(Some("a.b.C")), Path::new("/run/user/1/app/a.b.C"));
    }

    #[test]
    fn starts_anyway_without_a_folder() {
        assert!(only_in(None, Path::new("a.toml"), "").is_some());
        assert!(only_in(Some(Path::new("/nonexistent")), Path::new("a.toml"), "").is_some());
    }
}
