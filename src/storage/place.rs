//! The data folder: who writes to it, and how it can be written safely.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

/// Lies in the data folder while a program uses it.
const IN_USE: &str = "in-use.txt";

/// Why a data folder is not used.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// Another program writes to it: another PC, or a copy started as
    /// administrator.
    InUse(String),
    /// A folder that is synchronized between PCs: another one had it open
    /// when it was last seen here.
    Elsewhere(String),
}

/// Kept for as long as this program writes to a data folder. A second one
/// would take the memos added by the first for its own, or write over them.
pub struct Owner(#[allow(dead_code)] Arc<Held>);
struct Held {
    /// Open, and closed to other writers: Windows (or the file server) lets
    /// go of it even when the program is killed, and removes the file.
    _file: Option<std::fs::File>,
}

/// The folders this program holds. Taking one again shares it.
static HELD: Mutex<Option<HashMap<PathBuf, Weak<Held>>>> = Mutex::new(None);

/// This PC and user, as another one is told about them.
fn here() -> String {
    let var = |name| std::env::var(name).unwrap_or_default();
    format!("{} ({})", var("COMPUTERNAME"), var("USERNAME"))
}

impl Owner {
    /// Takes the folder. `anyway`: also when another PC seems to have it
    /// open ([`Refused::Elsewhere`]).
    pub fn take(dir: &Path, anyway: bool) -> Result<Self, Refused> {
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        let held = held.get_or_insert_with(HashMap::new);
        if let Some(own) = held.get(dir).and_then(Weak::upgrade) {
            return Ok(Self(own));
        }
        let file = lock(dir, anyway)?;
        let own = Arc::new(Held { _file: file });
        held.insert(dir.to_path_buf(), Arc::downgrade(&own));
        Ok(Self(own))
    }
}

#[cfg(windows)]
fn lock(dir: &Path, anyway: bool) -> Result<Option<std::fs::File>, Refused> {
    use std::{io::Write, os::windows::fs::OpenOptionsExt};
    const SHARING_VIOLATION: i32 = 32;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const DELETE: u32 = 0x0001_0000;
    const FILE_SHARE_READ: u32 = 1;
    const DELETE_ON_CLOSE: u32 = 0x0400_0000;
    let path = dir.join(IN_USE);
    let said = std::fs::read_to_string(&path)
        .ok()
        .map(|t| t.lines().next().unwrap_or_default().trim().to_owned());
    let here = here();
    // Files of this PC are gone with the program that made them.
    let other = said.filter(|who| !who.is_empty() && *who != here);
    let opened = |anyway: bool| {
        if let (Some(who), false) = (&other, anyway) {
            // Is it open right now, or did it only come here with the sync?
            let free = std::fs::OpenOptions::new()
                .write(true)
                .access_mode(GENERIC_WRITE)
                .share_mode(FILE_SHARE_READ)
                .open(&path);
            if !matches!(&free, Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION)) {
                return Err(Refused::Elsewhere(who.clone()));
            }
        }
        Ok(std::fs::OpenOptions::new()
            .write(true)
            .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(DELETE_ON_CLOSE)
            .create(true)
            .truncate(true)
            .open(&path))
    };
    match opened(anyway)? {
        Ok(mut file) => {
            let now = chrono::Local::now().format("%Y-%m-%d %H:%M");
            let _ = write!(
                file,
                "{here}\r\n{now}\r\nOhMemoJang이 이 폴더를 쓰는 동안 있는 파일이에요.\r\n"
            );
            let _ = file.flush();
            Ok(Some(file))
        }
        Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION) => {
            Err(Refused::InUse(other.unwrap_or(here)))
        }
        // Not a reason to stay away: whether the folder can be written to is
        // found out by writing the memos.
        Err(_) => Ok(None),
    }
}
#[cfg(not(windows))]
fn lock(_: &Path, _: bool) -> Result<Option<std::fs::File>, Refused> {
    let _ = here;
    Ok(None)
}

/// Whether only this PC writes to the folder: on a built-in disk, and not in
/// a folder that is synchronized. Elsewhere SQLite's write-ahead log, a file
/// beside the database, could be left behind and applied to another PC's
/// version of it, which damages it.
pub fn local(dir: &Path) -> bool {
    const SYNCED: [&str; 9] = [
        "onedrive",
        "dropbox",
        "google drive",
        "google 드라이브",
        "내 드라이브",
        "my drive",
        "icloud",
        "mybox",
        "nextcloud",
    ];
    let synced = dir.components().any(|c| {
        let c = c.as_os_str().to_string_lossy().to_lowercase();
        c == "box" || SYNCED.iter().any(|s| c.contains(s))
    });
    !synced && built_in_disk(dir)
}
#[cfg(windows)]
fn built_in_disk(dir: &Path) -> bool {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    const DRIVE_FIXED: u32 = 3;
    let Some(Component::Prefix(p)) = dir.components().next() else {
        return true;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = p.kind() else {
        return false;
    };
    let root: Vec<u16> = format!("{}:\\\0", letter as char).encode_utf16().collect();
    // SAFETY: a nul-terminated path; a plain query.
    unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_FIXED }
}
#[cfg(not(windows))]
fn built_in_disk(_: &Path) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synchronized_and_network_folders_are_not_local() {
        for far in [
            r"C:\Users\kim\OneDrive - Company\메모",
            r"C:\Users\kim\Dropbox\memo",
            r"\\server\share\memo",
        ] {
            assert!(!local(Path::new(far)), "{far}");
        }
        #[cfg(windows)]
        assert!(local(&std::env::temp_dir()));
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_in_use_elsewhere_is_told_apart_from_our_own() {
        let dir = std::env::temp_dir().join(format!("ohmemojang-owner-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mark = dir.join(IN_USE);
        // Came with the sync from another PC.
        std::fs::write(&mark, "PC-7 (lee)\r\n2026-01-01 09:00\r\n").unwrap();
        assert_eq!(
            Owner::take(&dir, false).err(),
            Some(Refused::Elsewhere("PC-7 (lee)".into()))
        );
        // Taken anyway, shared within the program, and gone with it.
        let Ok(own) = Owner::take(&dir, true) else {
            panic!("taken anyway");
        };
        assert!(Owner::take(&dir, false).is_ok());
        let said = std::fs::read_to_string(&mark).unwrap();
        assert!(said.starts_with(&here()), "{said}");
        // Another program cannot take it meanwhile.
        assert_eq!(lock(&dir, false).err(), Some(Refused::InUse(here())));
        drop(own);
        assert!(!mark.exists(), "the mark goes with its owner");
        let _ = std::fs::remove_dir_all(dir);
    }
}
