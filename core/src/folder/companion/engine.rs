//! The Search Companion's file search (`searchFiles` in search-panel.uc.js): breadth first, with
//! its limits, and cancellable. It only reads. It runs on a thread the platform starts.

use std::collections::{HashSet, VecDeque};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

pub const MAX_ENTRIES: usize = 20_000;
pub const MAX_RESULTS: usize = 300;
pub const TIME_BUDGET: Duration = Duration::from_secs(20);
/// Folders left out unless "Search system folders" is ticked.
pub const SKIP_DIRS: [&str; 6] =
    ["windows", "$recycle.bin", "system volume information", "programdata", "node_modules", "appdata"];
/// The most of one file read for "a word or phrase in the file".
pub const CONTENT_LIMIT: u64 = 4 * 1024 * 1024;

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
    pub is_hidden: Option<fn(&std::fs::Metadata) -> bool>,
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
    /// A limit ended the search before everything was looked at.
    pub truncated: bool,
}

fn fold(s: &str, case_sensitive: bool) -> String {
    if case_sensitive { s.to_string() } else { s.to_lowercase() }
}

/// Whether the file's text holds `needle` (folded already): UTF-8, or UTF-16 with its mark.
/// Zipped formats (docx, xlsx...) and PDF's packed streams are not unpacked.
fn holds(path: &std::path::Path, needle: &str, case_sensitive: bool) -> bool {
    let mut bytes = Vec::new();
    let Ok(file) = std::fs::File::open(path) else { return false };
    if file.take(CONTENT_LIMIT).read_to_end(&mut bytes).is_err() {
        return false;
    }
    let utf16 = |le: bool| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| if le { u16::from_le_bytes(c) } else { u16::from_be_bytes(c) })
            .collect();
        String::from_utf16_lossy(&units)
    };
    let text = match bytes.get(..2) {
        Some([0xFF, 0xFE]) => utf16(true),
        Some([0xFE, 0xFF]) => utf16(false),
        _ => String::from_utf8_lossy(&bytes).into_owned(),
    };
    fold(&text, case_sensitive).contains(needle)
}

/// Runs `q` until done, a limit, or `stop`.
pub fn search(q: &Query, stop: &AtomicBool) -> Outcome {
    let started = Instant::now();
    let name = fold(&q.name, q.case_sensitive);
    let content = fold(&q.content, q.case_sensitive);
    let mut out = Outcome::default();
    // My Computer holds the profile folder and the drive it is on: each folder is read once.
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut queue: VecDeque<PathBuf> = q.roots.iter().cloned().collect();
    let mut scanned = 0;
    while let Some(dir) = queue.pop_front() {
        if stop.load(Ordering::Relaxed) || out.results.len() >= MAX_RESULTS {
            break;
        }
        if started.elapsed() > TIME_BUDGET {
            out.truncated = true;
            break;
        }
        if !seen.insert(dir.clone()) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            if stop.load(Ordering::Relaxed) || out.results.len() >= MAX_RESULTS {
                break;
            }
            scanned += 1;
            if scanned > MAX_ENTRIES || started.elapsed() > TIME_BUDGET {
                out.truncated = true;
                return out;
            }
            // Never through a link or a junction: no loops, nothing outside the place asked for.
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() {
                continue;
            }
            let Ok(info) = entry.metadata() else { continue };
            let file_name = entry.file_name().to_string_lossy().into_owned();
            if !q.hidden && (q.is_hidden.is_some_and(|f| f(&info)) || file_name.starts_with('.')) {
                continue;
            }
            let name_ok = name.is_empty() || fold(&file_name, q.case_sensitive).contains(&name);
            let date_ok = q.date.is_none_or(|d| {
                let time = match d.kind {
                    DateKind::Modified => info.modified(),
                    DateKind::Created => info.created().or_else(|_| info.modified()),
                    DateKind::Accessed => info.accessed().or_else(|_| info.modified()),
                };
                time.is_ok_and(|t| d.start.is_none_or(|s| t >= s) && d.end.is_none_or(|e| t <= e))
            });
            let path = entry.path();
            let since = |t: std::time::SystemTime| t.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs());
            let modified = info.modified().ok().and_then(since);
            if kind.is_dir() {
                if !q.system && SKIP_DIRS.contains(&file_name.to_lowercase().as_str()) {
                    continue;
                }
                if q.subfolders {
                    queue.push_back(path.clone());
                }
                if q.extensions.is_none() && content.is_empty() && q.size.is_none() && name_ok && date_ok {
                    out.results.push(Found { name: file_name, path, folder: true, size: 0, modified });
                }
                continue;
            }
            if !kind.is_file() || !name_ok || !date_ok {
                continue;
            }
            if let Some(wanted) = &q.extensions {
                let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                if !wanted.contains(&ext.as_str()) {
                    continue;
                }
            }
            if q.size.is_some_and(|s| !s.matches(info.len()))
                || (!content.is_empty() && !holds(&path, &content, q.case_sensitive))
            {
                continue;
            }
            out.results.push(Found { name: file_name, path, folder: false, size: info.len(), modified });
        }
    }
    out.truncated |= out.results.len() >= MAX_RESULTS;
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
