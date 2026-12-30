//! Finding files through an index that is there already. Nothing is indexed here.
mod everything;
pub use everything::search as everything;

use smooth_core::files::{extension_kind, Entry, Place, PlaceIcon};
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::time::UNIX_EPOCH;
use windows::core::*;
use windows::Storage::Search::*;
use windows::Storage::*;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};

const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;

/// Standard Quick Access folders and available drives for the file manager sidebar.
pub fn places() -> Vec<Place> {
    let mut out = Vec::new();
    if let Some(home) = home() {
        let base = std::path::Path::new(&home);
        out.push(Place { name: "Home".into(), path: home.clone(), icon: PlaceIcon::Home, free: None });
        for (name, icon) in [
            ("Desktop", PlaceIcon::Desktop),
            ("Downloads", PlaceIcon::Downloads),
            ("Documents", PlaceIcon::Documents),
            ("Pictures", PlaceIcon::Pictures),
            ("Music", PlaceIcon::Music),
            ("Videos", PlaceIcon::Videos),
        ] {
            let p = base.join(name);
            if p.is_dir() {
                out.push(Place { name: name.into(), path: p.to_string_lossy().into_owned(), icon, free: None });
            }
        }
    }
    for (letter, _) in crate::stats::letters() {
        let free = crate::stats::disk(letter).map(|d| d.free);
        let label = crate::stats::disk(letter).map_or_else(|| format!("{letter}:"), |d| d.name());
        out.push(Place { name: label, path: format!("{letter}:\\"), icon: PlaceIcon::Drive, free });
    }
    out
}

/// Read the direct children of `dir` without blocking the UI thread.
pub fn list_dir(dir: &str) -> std::result::Result<Vec<Entry>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for item in rd.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        let path = item.path().to_string_lossy().into_owned();
        let meta = match item.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let is_dir = meta.is_dir();
        let is_hidden = (meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN) != 0;
        let size = if is_dir { 0 } else { meta.len() };
        let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        let kind = extension_kind(&name, is_dir);
        out.push(Entry { name, path, is_dir, is_hidden, size, modified, kind });
    }
    Ok(out)
}

/// Create a directory below `parent`.
pub fn create_dir(parent: &str, name: &str) -> std::result::Result<(), String> {
    validate_name(name)?;
    std::fs::create_dir(std::path::Path::new(parent).join(name)).map_err(|e| e.to_string())
}

/// Rename one file or directory without changing its parent.
pub fn rename(path: &str, name: &str) -> std::result::Result<(), String> {
    validate_name(name)?;
    let source = std::path::Path::new(path);
    let parent = source.parent().ok_or_else(|| "This item cannot be renamed".to_string())?;
    let target = parent.join(name);
    if std::fs::symlink_metadata(&target).is_ok() {
        let same_item = matches!((std::fs::canonicalize(source), std::fs::canonicalize(&target)), (Ok(a), Ok(b)) if a == b);
        if !same_item {
            return Err("A file or folder with that name already exists".into());
        }
    }
    std::fs::rename(source, target).map_err(|e| e.to_string())
}

fn validate_name(name: &str) -> std::result::Result<(), String> {
    if name.trim().is_empty() || name == "." || name == ".." || name.chars().any(|c| "<>:\"/\\|?*".contains(c) || c.is_control()) {
        Err("Enter a valid file name".into())
    } else {
        Ok(())
    }
}

/// Copy or move paths to a destination directory, using the Windows shell for conflict handling.
pub fn transfer(paths: &[String], destination: &str, move_items: bool) -> std::result::Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut from: Vec<u16> = paths.iter().flat_map(|p| p.encode_utf16().chain(std::iter::once(0))).collect();
    from.push(0);
    let mut to: Vec<u16> = destination.encode_utf16().chain([0, 0]).collect();
    use windows::Win32::UI::Shell::{SHFileOperationW, SHFILEOPSTRUCTW};
    let mut op = SHFILEOPSTRUCTW {
        hwnd: windows::Win32::Foundation::HWND(std::ptr::null_mut()),
        wFunc: if move_items { 1 } else { 2 },
        pFrom: windows::core::PCWSTR(from.as_ptr()),
        pTo: windows::core::PCWSTR(to.as_mut_ptr()),
        fFlags: 0x0008,
        fAnyOperationsAborted: windows::core::BOOL(0),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: windows::core::PCWSTR::null(),
    };
    let code = unsafe { SHFileOperationW(&mut op) };
    if code == 0 && op.fAnyOperationsAborted.0 == 0 {
        Ok(())
    } else {
        Err(format!("Windows file operation failed ({code})"))
    }
}

/// Delete paths into the Recycle Bin. Windows can restore them from there.
pub fn recycle(paths: &[String]) -> std::result::Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let from: Vec<u16> = paths.iter().flat_map(|p| p.encode_utf16().chain(std::iter::once(0))).chain(std::iter::once(0)).collect();
    use windows::Win32::UI::Shell::{SHFileOperationW, SHFILEOPSTRUCTW};
    let mut op = SHFILEOPSTRUCTW {
        hwnd: windows::Win32::Foundation::HWND(std::ptr::null_mut()),
        wFunc: 3,
        pFrom: windows::core::PCWSTR(from.as_ptr()),
        pTo: windows::core::PCWSTR::null(),
        fFlags: 0x4000 | 0x0040 | 0x0010,
        fAnyOperationsAborted: windows::core::BOOL(0),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: windows::core::PCWSTR::null(),
    };
    let code = unsafe { SHFileOperationW(&mut op) };
    if code == 0 && op.fAnyOperationsAborted.0 == 0 {
        Ok(())
    } else {
        Err(format!("Windows file operation failed ({code})"))
    }
}

/// Somebody watches a folder for as long as this is kept.
pub struct Watch(Arc<OwnedHandle>);
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(HANDLE(self.0.as_raw_handle()));
        }
    }
}
/// Reports whenever something in a folder is written, renamed or deleted; sleeps in between.
pub fn watch(dir: &std::path::Path, mut post: impl FnMut() + Send + 'static) -> Option<Watch> {
    let end = Arc::new(unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, true, false, None).ok()?.0) });
    let (dir, kept) = (HSTRING::from(dir.as_os_str()), Watch(end.clone()));
    crate::util::thread("files-watch", move || unsafe {
        let Ok(h) = FindFirstChangeNotificationW(&dir, false, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE) else { return };
        while WaitForMultipleObjects(&[HANDLE(end.as_raw_handle()), h], false, INFINITE).0 == WAIT_OBJECT_0.0 + 1 {
            // Asked for again first, so that nothing is missed in between.
            let more = FindNextChangeNotification(h).is_ok();
            post();
            if !more {
                break;
            }
        }
        let _ = FindCloseChangeNotification(h);
    });
    Some(kept)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub name: String,
    pub path: String,
    pub folder: bool,
}

/// Files and folders under the user's profile whose name contains every word of `query`.
pub fn search(query: &str, max: usize) -> Result<Vec<Hit>> {
    let Some((home, names)) = home().zip(names(query)) else { return Ok(vec![]) };
    find(&home, &names, max)
}
/// The same everywhere else, for those who let Windows index more than their own folders. A disk it does not index has
/// nothing to say, and says so at once.
pub fn elsewhere(query: &str, max: usize) -> Vec<Hit> {
    let Some((home, names)) = home().zip(names(query)) else { return vec![] };
    let filter = format!("{names} AND NOT System.ItemPathDisplay:~<\"{home}\\\"");
    let mut out = vec![];
    for disk in crate::stats::fixed() {
        if out.len() < max {
            out.extend(find(&format!("{disk}:\\"), &filter, max - out.len()).unwrap_or_default());
        }
    }
    out
}

/// What programs keep for themselves, and shortcuts to apps, which are found as apps.
const OF_NO_USE: [&str; 5] = [r"\appdata\", r"\start menu\", r"\node_modules\", r"\.git\", r"\__pycache__\"];
fn of_use(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    !path.is_empty() && !OF_NO_USE.iter().any(|p| path.contains(p))
}

fn home() -> Option<String> {
    std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty())
}
/// What was typed, without the signs that mean something in a question.
fn words(query: &str) -> impl Iterator<Item = String> + '_ {
    query.split_whitespace().map(|w| w.replace(['"', '*', '(', ')', ':', '\0'], "")).filter(|w| !w.is_empty())
}
/// The question to the index: every word somewhere in the name.
fn names(query: &str) -> Option<String> {
    let names = words(query).map(|w| format!("System.FileName:~=\"{w}\"")).collect::<Vec<_>>().join(" AND ");
    (!names.is_empty()).then_some(names)
}
fn find(dir: &str, filter: &str, max: usize) -> Result<Vec<Hit>> {
    let o = QueryOptions::new()?;
    o.SetFolderDepth(FolderDepth::Deep)?;
    o.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    o.SetUserSearchFilter(&HSTRING::from(filter))?;
    let sort = o.SortOrder()?;
    sort.Clear()?;
    sort.Append(&SortEntry { PropertyName: h!("System.DateModified").clone(), AscendingOrder: false })?;
    let dir = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir))?.join()?;
    // More than needed, as the folders of programs can fill the first ones.
    let items = dir.CreateItemQueryWithOptions(&o)?.GetItemsAsync(0, 4 * max as u32)?.join()?;
    Ok(items
        .into_iter()
        .filter_map(|i| Some(Hit { name: i.Name().ok()?.to_string(), path: i.Path().ok()?.to_string(), folder: i.IsOfType(StorageItemTypes::Folder).unwrap_or(false) }))
        .filter(|h| of_use(&h.path))
        .take(max)
        .collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn rename_does_not_overwrite_and_allows_case_only_changes() {
        let dir = std::env::temp_dir().join(format!("smooth-rename-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("a.txt");
        let target = dir.join("b.txt");
        std::fs::write(&source, b"source").unwrap();
        std::fs::write(&target, b"target").unwrap();

        assert!(super::rename(source.to_str().unwrap(), "b.txt").is_err());
        assert_eq!(std::fs::read(&source).unwrap(), b"source");
        assert_eq!(std::fs::read(&target).unwrap(), b"target");

        super::rename(source.to_str().unwrap(), "A.TXT").unwrap();
        assert_eq!(std::fs::read(dir.join("A.TXT")).unwrap(), b"source");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn watches_a_folder_until_nobody_wants_to_know() {
        use std::sync::mpsc::{channel, RecvTimeoutError};
        let dir = std::env::temp_dir().join(format!("smooth-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = channel();
        let watch = super::watch(&dir, move || tx.send(()).unwrap_or_default());
        // It takes a moment until somebody looks.
        let heard = (0..100).any(|i| {
            std::fs::write(dir.join("a.json"), i.to_string()).unwrap();
            rx.recv_timeout(std::time::Duration::from_millis(100)).is_ok()
        });
        assert!(heard);
        drop(watch);
        // The thread has gone, and what it had to tell with it.
        let end = std::iter::repeat_with(|| rx.recv_timeout(std::time::Duration::from_secs(20))).find_map(|r| r.err());
        assert_eq!(end, Some(RecvTimeoutError::Disconnected));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn leaves_out_what_programs_keep_for_themselves() {
        for p in [r"D:\app\node_modules\.bin\tsc.cmd", r"C:\Users\me\AppData\Local\Temp\x.txt", r"C:\repo\.git\HEAD", r"C:\py\__pycache__\a.pyc", ""] {
            assert!(!super::of_use(p), "{p}");
        }
        assert!([r"C:\Users\me\Desktop\.gitignore", r"C:\Users\me\Documents\node_modules.txt"].iter().all(|p| super::of_use(p)));
    }
}
