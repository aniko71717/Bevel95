//! A bounded read-only walk for XP's Search Companion. All I/O, including location checks,
//! belongs on the folder program's worker. Nothing here starts a thread or waits for one.

use std::collections::{HashSet, VecDeque};
use std::fs::{File, Metadata, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// The time is what ends a search of a whole drive; the count and `DIRECTORY_BYTES` only bound the
/// memory (20,000 entries were gone within the first folders of an ordinary Windows drive).
pub const MAX_ENTRIES: usize = 1_000_000;
pub const MAX_RESULTS: usize = 300;
pub const TIME_BUDGET: Duration = Duration::from_secs(20);
pub const CONTENT_LIMIT: u64 = 1024 * 1024;
const READ_BUDGET: u64 = 64 * CONTENT_LIMIT;
const DIRECTORY_BYTES: usize = 16 * 1024 * 1024;
const MAX_PATH_BYTES: usize = 4096;
const MAX_DEPTH: usize = 64;
const MAX_ROOTS: usize = 32;

pub const DOCUMENTS: &[&str] =
    &["txt", "doc", "docx", "rtf", "odt", "wpd", "pdf", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp", "md", "log"];
pub const PICTURES: &[&str] = &["jpg", "jpeg", "png", "gif", "bmp", "tif", "tiff", "webp", "ico", "heic"];
pub const MUSIC: &[&str] = &["mp3", "wav", "wma", "aac", "flac", "ogg", "oga", "m4a", "opus", "mid", "midi"];
pub const VIDEO: &[&str] = &["mp4", "avi", "wmv", "mov", "mkv", "flv", "webm", "mpg", "mpeg", "m4v", "3gp", "ogv"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateKind {
    Modified,
    Created,
    Accessed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateFilter {
    pub kind: DateKind,
    pub start: Option<SystemTime>,
    pub end: Option<SystemTime>,
}

/// In bytes. `Under` and `Over` leave the value itself out; `AtMost` and `AtLeast` keep it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeFilter {
    Under(u64),
    Over(u64),
    AtMost(u64),
    AtLeast(u64),
}

impl SizeFilter {
    pub fn matches(self, len: u64) -> bool {
        match self {
            SizeFilter::Under(n) => len < n,
            SizeFilter::Over(n) => len > n,
            SizeFilter::AtMost(n) => len <= n,
            SizeFilter::AtLeast(n) => len >= n,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Query {
    pub roots: Vec<PathBuf>,
    /// Only files with these extensions (`None`: every file, and folders by name).
    pub extensions: Option<Vec<&'static str>>,
    pub name: String,
    pub content: String,
    pub date: Option<DateFilter>,
    pub size: Option<SizeFilter>,
    pub system: bool,
    pub hidden: bool,
    pub subfolders: bool,
    pub case_sensitive: bool,
    /// Whether an entry is hidden (the platform's: Windows' attribute).
    pub is_hidden: Option<fn(&Metadata) -> bool>,
    /// Verified by the platform on the search thread before touching each queued directory.
    pub on_fixed_drive: Option<fn(&Path) -> bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub path: PathBuf,
    pub folder: bool,
    pub size: u64,
    /// When it was last changed, in seconds since 1970 (UTC), where that can be read.
    pub modified: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub results: Vec<Found>,
    /// A limit, an unreadable location or skipped data left the answer incomplete.
    pub truncated: bool,
}

fn fold(s: &str, case_sensitive: bool) -> String {
    if case_sensitive { s.to_string() } else { s.to_lowercase() }
}

/// Reject names Win32 can reinterpret as a different file, a device or a stream.
fn ordinary(name: &str) -> bool {
    if name.is_empty() || name.ends_with(['.', ' ']) || name.chars().any(|c| c < ' ' || "<>:\"/\\|?*".contains(c)) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    if stem.len() > 7 {
        return true;
    }
    let upper = stem.to_ascii_uppercase();
    !matches!(upper.as_str(), "NUL" | "CON" | "PRN" | "AUX" | "CONIN$" | "CONOUT$")
        && !upper
            .strip_prefix("COM")
            .or_else(|| upper.strip_prefix("LPT"))
            .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
}

/// Check the spelling before asking Windows anything. In particular, do not probe a UNC path
/// or a drive-relative path to find out if it is local.
fn local(path: &Path) -> bool {
    let Some(s) = path.to_str() else { return false };
    if s.len() > MAX_PATH_BYTES || path.components().count() > MAX_DEPTH {
        return false;
    }
    #[cfg(windows)]
    let rest = match s.as_bytes() {
        [d, b':', b'\\', ..] if d.is_ascii_alphabetic() => &s[3..],
        _ => return false,
    };
    #[cfg(not(windows))]
    let Some(rest) = s.strip_prefix('/') else { return false };
    rest.is_empty()
        || rest.strip_suffix(std::path::MAIN_SEPARATOR).unwrap_or(rest).split(std::path::MAIN_SEPARATOR).all(ordinary)
}

#[cfg(windows)]
fn attributes(meta: &Metadata) -> u32 {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes()
}

#[cfg(not(windows))]
fn attributes(_: &Metadata) -> u32 {
    0
}

// Device, reparse point (including junctions and cloud placeholders), offline, virtual,
// recall-on-open, recall-on-data-access. Never hydrate a placeholder to search its contents.
const UNAVAILABLE: u32 = 0x40 | 0x400 | 0x1000 | 0x1_0000 | 0x4_0000 | 0x40_0000;
fn ordinary_item(meta: &Metadata) -> bool {
    (meta.is_dir() || meta.is_file()) && !meta.is_symlink() && attributes(meta) & UNAVAILABLE == 0
}

fn visible(q: &Query, meta: &Metadata) -> bool {
    let attr = attributes(meta);
    (q.hidden || (attr & crate::hidden::HIDDEN == 0 && !q.is_hidden.is_some_and(|check| check(meta))))
        && (q.system || attr & crate::hidden::SYSTEM == 0)
}

/// Validate an opened object too. On Windows the last component must never be followed. Every
/// other program may go on reading, writing, renaming and deleting meanwhile (all the sharing
/// flags): without them a file saved by renaming it into a folder just being searched, or into
/// any folder above it, would fail in that program. (A folder with something open below it
/// cannot be renamed or replaced on Windows whatever is shared, which is what holds the way
/// down to the folder being read.)
fn open_local(path: &Path, directory: bool) -> Option<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const OPEN_NO_RECALL: u32 = 0x0010_0000;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const SHARE_ALL: u32 = 1 | 2 | 4;
        options.custom_flags(OPEN_REPARSE_POINT | OPEN_NO_RECALL).share_mode(SHARE_ALL);
        if directory {
            // FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES. No write access or backup request.
            options.access_mode(1 | 0x80).custom_flags(OPEN_REPARSE_POINT | OPEN_NO_RECALL | BACKUP_SEMANTICS);
        }
    }
    let file = options.open(path).ok()?;
    let meta = file.metadata().ok()?;
    (ordinary_item(&meta) && meta.is_dir() == directory).then_some(file)
}

/// Each directory is rechecked when taken from the queue. Checking only what was found
/// during enumeration would miss both a replaced directory and a link above a chosen root.
fn pin(folder: &Path, mut stopped: impl FnMut() -> bool) -> Option<Vec<File>> {
    let mut guards = Vec::new();
    for part in folder.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if stopped() {
            return None;
        }
        let meta = part.symlink_metadata().ok()?;
        if !meta.is_dir() || !ordinary_item(&meta) || stopped() {
            return None;
        }
        guards.push(open_local(part, true)?);
    }
    Some(guards)
}

/// Recheck a result before opening it. Never use this to authorize writes.
pub fn safe_path(path: &Path, on_fixed_drive: fn(&Path) -> bool) -> bool {
    local_kind(path, on_fixed_drive, &AtomicBool::new(false)).is_some()
}

/// Worker only. Recheck a result and its kind together, while all its parents are held.
/// Some(true) is a local folder, Some(false) a local file. The path can still change later.
pub fn local_kind(path: &Path, on_fixed_drive: fn(&Path) -> bool, stop: &AtomicBool) -> Option<bool> {
    let stopped = || stop.load(Ordering::Relaxed);
    if stopped() || !local(path) || !on_fixed_drive(path) {
        return None;
    }
    let Some(parent) = path.parent() else { return pin(path, stopped).map(|_| true) };
    let _guards = pin(parent, stopped)?;
    if stopped() {
        return None;
    }
    // Its facts alone: a file another program has open, or locked, is still one to open.
    let info = path.symlink_metadata().ok()?;
    (ordinary_item(&info) && !stopped()).then_some(info.is_dir())
}

/// Plain words match part of a name. With wildcards match the whole name, backtracking only
/// to the last star. A question mark takes one character, including non-ASCII letters.
fn name_matches(pattern: &str, name: &str) -> bool {
    if !pattern.contains(['*', '?']) {
        return name.contains(pattern);
    }
    if pattern == "*.*" {
        return true;
    }
    let (mut p, mut n) = (pattern, name);
    let mut star: Option<(&str, &str)> = None;
    while let Some(c) = n.chars().next() {
        if let Some(tail) = p.strip_prefix('*') {
            p = tail;
            star = Some((p, n));
        } else if let Some(tail) = p.strip_prefix('?').or_else(|| p.strip_prefix(c)) {
            p = tail;
            n = &n[c.len_utf8()..];
        } else if let Some((after, start)) = star {
            p = after;
            n = &start[start.chars().next().unwrap().len_utf8()..];
            star = Some((p, n));
        } else {
            return false;
        }
    }
    p.trim_matches('*').is_empty()
}

fn decode(bytes: Vec<u8>) -> Option<String> {
    let text = match bytes.get(..2) {
        Some([0xFF, 0xFE] | [0xFE, 0xFF]) => {
            let (pairs, tail) = bytes[2..].as_chunks::<2>();
            if !tail.is_empty() {
                return None;
            }
            let units = pairs
                .iter()
                .map(|&pair| if bytes[0] == 0xff { u16::from_le_bytes(pair) } else { u16::from_be_bytes(pair) });
            char::decode_utf16(units).collect::<Result<String, _>>().ok()?
        }
        _ => String::from_utf8(bytes).ok()?,
    };
    (!text.chars().any(|c| c.is_control() && !c.is_whitespace())).then_some(text)
}

struct Budget<'a> {
    stop: &'a AtomicBool,
    start: Instant,
    bytes: u64,
}

impl Budget<'_> {
    fn done(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || self.start.elapsed() >= TIME_BUDGET
    }

    /// Only plain-text formats, read in full or skipped. An encoding error or binary data
    /// cannot produce a match through replacement characters. No temporary files or filters.
    fn contains(&mut self, path: &Path, size: u64, q: &Query, needle: &str) -> Option<bool> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        if !matches!(ext.as_str(), "txt" | "md" | "csv" | "tsv" | "log" | "ini" | "html" | "htm" | "xml" | "json")
            || size > CONTENT_LIMIT
            || size > self.bytes
            || self.done()
        {
            return None;
        }
        let mut file = open_local(path, false)?;
        let info = file.metadata().ok()?;
        if info.len() != size || !visible(q, &info) {
            return None;
        }
        let mut bytes = vec![0; size as usize];
        for block in bytes.chunks_mut(32 * 1024) {
            if self.done() {
                return None;
            }
            self.bytes -= block.len() as u64;
            file.read_exact(block).ok()?;
        }
        drop(file);
        let text = decode(bytes)?;
        Some(if q.case_sensitive { text.contains(needle) } else { text.to_lowercase().contains(needle) })
    }
}

fn matches_filters(q: &Query, path: &Path, info: &Metadata) -> bool {
    if info.is_dir() {
        if q.extensions.is_some() || !q.content.is_empty() || q.size.is_some() {
            return false;
        }
    } else {
        if let Some(wanted) = &q.extensions {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
            if !wanted.contains(&ext.as_str()) {
                return false;
            }
        }
        if q.size.is_some_and(|s| !s.matches(info.len())) {
            return false;
        }
    }
    q.date.is_none_or(|d| {
        let time = match d.kind {
            DateKind::Modified => info.modified(),
            DateKind::Created => info.created(),
            DateKind::Accessed => info.accessed(),
        };
        time.is_ok_and(|t| d.start.is_none_or(|s| t >= s) && d.end.is_none_or(|e| t <= e))
    })
}

/// Runs only on a worker. A deadline is cooperative, not a promise that the disk will reply.
/// Stop also disconnects the window's receiver, so a late answer cannot repaint a new search.
pub fn search(q: &Query, stop: &AtomicBool) -> Outcome {
    let mut budget = Budget { stop, start: Instant::now(), bytes: READ_BUDGET };
    let mut out = Outcome::default();
    if q.name.len() > 1024 || q.content.len() > 4096 || q.roots.is_empty() || q.roots.len() > MAX_ROOTS {
        out.truncated = true;
        return out;
    }
    let name = fold(&q.name, q.case_sensitive);
    let content = fold(&q.content, q.case_sensitive);
    // One place after the other, each to its end: the person's own folders, named first, are
    // through before the rest of a drive begins. A folder is read once, whatever its name's case.
    let mut seen = HashSet::new();
    let mut roots = q.roots.iter();
    let mut queue = VecDeque::new();
    let mut space = DIRECTORY_BYTES;
    let mut scanned = 0;
    loop {
        let Some(dir) = queue.pop_front() else {
            let Some(root) = roots.next() else { break };
            if local(root) {
                queue.push_back(root.clone());
            } else {
                out.truncated = true;
            }
            continue;
        };
        if budget.done() || out.results.len() >= MAX_RESULTS {
            out.truncated = true;
            break;
        }
        if !seen.insert(dir.to_string_lossy().to_lowercase()) {
            continue;
        }
        // A drive may have been reassigned while its descendants were waiting.
        if !q.on_fixed_drive.map_or(cfg!(test), |check| check(&dir)) {
            out.truncated = true;
            continue;
        }
        let Some(guards) = pin(&dir, || budget.done()) else {
            out.truncated = true;
            continue;
        };
        if !q.roots.contains(&dir) && !guards.last().and_then(|f| f.metadata().ok()).is_some_and(|m| visible(q, &m)) {
            out.truncated = true;
            continue;
        }
        if budget.done() {
            out.truncated = true;
            return out;
        }
        let Ok(mut entries) = std::fs::read_dir(&dir) else {
            out.truncated = true;
            continue;
        };
        // The folder itself may have been replaced between the check and the reading.
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir() && ordinary_item(&m)) {
            out.truncated = true;
            continue;
        }
        loop {
            if budget.done() || out.results.len() >= MAX_RESULTS || scanned >= MAX_ENTRIES {
                out.truncated = true;
                return out;
            }
            let Some(next) = entries.next() else { break };
            scanned += 1;
            let Ok(entry) = next else {
                out.truncated = true;
                continue;
            };
            let Ok(info) = entry.metadata() else {
                out.truncated = true;
                continue;
            };
            if !visible(q, &info) {
                continue;
            }
            let file_name = entry.file_name();
            let Some(label) = file_name.to_str().filter(|s| ordinary(s)) else {
                out.truncated = true;
                continue;
            };
            let path = entry.path();
            if !ordinary_item(&info) || path.as_os_str().len() > MAX_PATH_BYTES || path.components().count() > MAX_DEPTH
            {
                out.truncated = true;
                continue;
            }
            if info.is_dir() && q.subfolders {
                let len = path.as_os_str().len();
                if len <= space {
                    space -= len;
                    queue.push_back(path.clone());
                } else {
                    out.truncated = true;
                }
            }
            if !name_matches(&name, &fold(label, q.case_sensitive)) || !matches_filters(q, &path, &info) {
                continue;
            }
            if !content.is_empty() {
                match budget.contains(&path, info.len(), q, &content) {
                    Some(true) => {}
                    Some(false) => continue,
                    None => {
                        out.truncated = true;
                        continue;
                    }
                }
            }
            let modified =
                info.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs());
            out.results.push(Found {
                name: label.to_owned(),
                path,
                folder: info.is_dir(),
                size: if info.is_dir() { 0 } else { info.len() },
                modified,
            });
        }
    }
    out
}

/// Days from 1970-01-01 to the civil date (Howard Hinnant's `days_from_civil`).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("bevel95-search-engine-{}-{name}", std::process::id()));
            std::fs::create_dir(&dir).unwrap();
            Scratch(dir)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Programs save a file by writing another and renaming it into place. That must go on
    /// working in a folder just being searched, and so must writing, making and deleting there.
    #[test]
    fn a_folder_being_searched_stays_usable_by_every_other_program() {
        let s = Scratch::new("shared");
        let dir = s.0.join("busy");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("old.txt"), b"old").unwrap();
        let held = pin(&dir, || false).expect("the folder and everything above it");
        std::fs::write(s.0.join("new.tmp"), b"new").unwrap();
        std::fs::rename(s.0.join("new.tmp"), dir.join("old.txt")).expect("a file saved by renaming into the folder");
        std::fs::create_dir(dir.join("made")).unwrap();
        std::fs::rename(dir.join("made"), s.0.join("moved")).expect("a folder moved into the one above");
        std::fs::remove_file(dir.join("old.txt")).unwrap();
        drop(held);

        // The same for a file whose words are being read.
        let note = s.0.join("note.txt");
        std::fs::write(&note, b"one").unwrap();
        let held = open_local(&note, false).expect("the file");
        std::fs::write(&note, b"two").expect("the file written while the search reads it");
        std::fs::remove_file(&note).expect("the file deleted while the search reads it");
        drop(held);
    }

    /// A place named first is through before the next begins, and a folder inside two of them is
    /// read once, also when one is written in other letters.
    #[test]
    fn the_first_place_is_finished_first_and_no_folder_is_read_twice() {
        let s = Scratch::new("order");
        for dir in ["a", "a/deep", "a/deep/mine", "a/deep/mine/below"] {
            std::fs::create_dir(s.0.join(dir)).unwrap();
        }
        for file in ["a/one.txt", "a/deep/two.txt", "a/deep/mine/three.txt", "a/deep/mine/below/four.txt"] {
            std::fs::write(s.0.join(file), b"x").unwrap();
        }
        let mine = s.0.join("a/deep").join(if cfg!(windows) { "MINE" } else { "mine" });
        let roots = vec![PathBuf::from(mine.to_str().unwrap().replace('/', std::path::MAIN_SEPARATOR_STR)), s.0.join("a")];
        let q = Query { roots, name: ".txt".into(), subfolders: true, ..Query::default() };
        let out = search(&q, &AtomicBool::new(false));
        let names: Vec<_> = out.results.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["three.txt", "four.txt", "one.txt", "two.txt"]);
        assert!(!out.truncated);
    }

    /// How much a search gets through, and how soon it stops (made-up folders only; prints).
    #[test]
    #[ignore = "makes 60,000 files in a scratch folder; run it on request"]
    fn how_fast_it_reads_and_stops() {
        let s = Scratch::new("fast");
        for n in 0..3000 {
            let dir = s.0.join(format!("a{}", n % 10)).join(format!("b{}", n % 100)).join(format!("c{n}"));
            std::fs::create_dir_all(&dir).unwrap();
            for f in 0..20 {
                File::create(dir.join(format!("file{f}.txt"))).unwrap();
            }
        }
        let q = Query { roots: vec![s.0.clone()], name: "nothing like it".into(), subfolders: true, ..Query::default() };
        let stop = AtomicBool::new(false);
        let begun = Instant::now();
        let out = search(&q, &stop);
        println!("60,000 files in 3,110 folders: {:?}, incomplete {}", begun.elapsed(), out.truncated);
        std::thread::scope(|t| {
            let run = t.spawn(|| search(&q, &stop));
            std::thread::sleep(Duration::from_millis(100));
            let told = Instant::now();
            stop.store(true, Ordering::Relaxed);
            run.join().unwrap();
            println!("stopped {:?} after it was told", told.elapsed());
        });
    }

    /// A file another program has open for writing (a document, a log) can still be opened from
    /// the results.
    #[test]
    fn a_file_in_use_is_still_a_result_to_open() {
        let s = Scratch::new("in-use");
        let note = s.0.join("note.txt");
        let _writer = File::create(&note).unwrap();
        assert_eq!(local_kind(&note, |_| true, &AtomicBool::new(false)), Some(false));
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let locked = s.0.join("locked.txt");
            let _lock = OpenOptions::new().write(true).create_new(true).share_mode(0).open(&locked).unwrap();
            assert_eq!(local_kind(&locked, |_| true, &AtomicBool::new(false)), Some(false));
        }
    }
}
