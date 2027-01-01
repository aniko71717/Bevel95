//! XP's Search Companion. The pane owns one job and two short-lived reads. Only the
//! window thread can act on a reply. Closing the pane drops its receivers without waiting
//! on a disk or trying to interrupt Windows in the middle of a read.

use super::*;
use bevel_core::elevate::Verb;
use bevel_core::folder::companion::{Ask as SearchAsk, Places, Prefs, Today, engine};
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

const MAX_WORKERS: usize = 4;
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// Includes stopped and expired requests while Windows still has them blocked.
struct Slot;

impl Slot {
    fn take() -> Option<Self> {
        RUNNING.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| (n < MAX_WORKERS).then_some(n + 1)).ok()?;
        Some(Self)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::Relaxed);
    }
}

fn start(work: impl FnOnce() + Send + 'static) -> bool {
    let Some(slot) = Slot::take() else { return false };
    bevel_winkit::worker::spawn("folder search", move || {
        let _slot = slot;
        work();
    })
    .is_ok()
}

struct Read<T> {
    reply: Receiver<T>,
    stop: Arc<AtomicBool>,
    since: Instant,
}

impl<T> Drop for Read<T> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl<T: Send + 'static> Read<T> {
    fn ask(work: impl FnOnce(&AtomicBool) -> Option<T> + Send + 'static) -> Option<Self> {
        let (tx, reply) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let since = Instant::now();
        start(move || {
            if !flag.load(Ordering::Relaxed)
                && let Some(value) = work(&flag)
            {
                let _ = tx.try_send(value);
            }
        })
        .then_some(Self { reply, stop, since })
    }

    fn poll(pending: &mut Option<Self>) -> Option<T> {
        let read = pending.as_ref()?;
        let result = if read.since.elapsed() >= engine::TIME_BUDGET {
            None
        } else {
            match read.reply.try_recv() {
                Ok(value) => Some(value),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => None,
            }
        };
        *pending = None;
        result
    }
}

/// Folder windows also run alone. Only tie work to a bar that was here when the
/// pane opened. Use the existing same-copy check once, then just a window query.
struct Bar {
    window: HWND,
    pid: u32,
}

impl Bar {
    fn owner(window: HWND) -> u32 {
        let mut pid = 0;
        // SAFETY: Windows writes to a local variable. A vanished window returns zero.
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(window, &mut pid) };
        pid
    }

    fn here() -> Option<Self> {
        let class = wide(bevel_core::taskbar_record::BAR_CLASS);
        // SAFETY: a null-terminated class name and no title.
        let window = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(class.as_ptr(), null()) };
        if window.is_null() {
            return None;
        }
        let pid = Self::owner(window);
        (pid != 0 && bevel_winkit::on_top::is_own_bar(window)).then_some(Self { window, pid })
    }

    fn gone(&self) -> bool {
        Self::owner(self.window) != self.pid
    }
}

#[derive(Default)]
pub(super) struct Pending {
    bar: Option<Bar>,
    places: Option<Read<Places>>,
    opening: Option<Read<Open>>,
    last_tick: Option<Instant>,
    last_prefs: Prefs,
}

impl Pending {
    pub(super) fn busy(&self, results: bool) -> bool {
        self.places.is_some() || self.opening.is_some() || (results && self.bar.is_some())
    }

    pub(super) fn cancel_open(&mut self) {
        self.opening = None;
    }
}

fn bar_ended(h: &mut FolderHost) -> bool {
    if !h.search.bar.as_ref().is_some_and(Bar::gone) {
        return false;
    }
    h.search.bar = None;
    h.search.cancel_open();
    if h.search.places.take().is_some() {
        // Discovery was interrupted. Reopening the pane will ask again.
        h.form.close_search();
    } else if h.form.search_results_shown() {
        h.form.leave_results();
    }
    true
}

/// The window controls and the Companion still work over results. A command passes
/// through run too, which checks its particular verb before even the Recycle Bin.
pub(super) fn allowed(part: Part) -> bool {
    matches!(
        part,
        Part::Companion(_)
            | Part::CompanionAsked
            | Part::Command(_)
            | Part::Tool(Tool::Search | Tool::Back | Tool::Up | Tool::Folders)
            | Part::Menu(_)
            | Part::Minimize
            | Part::Maximize
            | Part::Close
            | Part::Icon
            | Part::TitleMenu
            | Part::KeyMenu
            | Part::Tab(_)
            | Part::TabClose
            | Part::TabRow
            | Part::TabNew
            | Part::TabNext
            | Part::TabPrev
            | Part::TabCloseOf(_)
            | Part::TabMenu(_)
    )
}

pub(super) fn toggle(hwnd: HWND) {
    let Some((open, tree)) = kit::with::<FolderHost, _>(|h| {
        let f = &h.form;
        (f.is_xp() && !f.is_seven() && f.era == Era::Win2000 && f.view.renaming().is_none())
            .then_some((f.search_open(), f.tree_shown))
    })
    .flatten() else {
        return;
    };
    if open {
        kit::update::<FolderHost>(|h| {
            h.search = Pending::default();
            h.form.close_search();
        });
        caption(hwnd);
        return;
    }
    if tree {
        set_tree(hwnd, false);
    }
    let prefs = SAVED.with(|s| s.borrow().xp_search);
    kit::update::<FolderHost>(|h| {
        h.form.open_search(Places::default(), today(), prefs);
        if h.form.search_open() {
            h.settle = None;
            h.search =
                Pending { bar: Bar::here(), places: ask_places(&h.shows), last_prefs: prefs, ..Pending::default() };
        }
    });
}

fn ask_places(shown: &Shows) -> Option<Read<Places>> {
    let shown = shown.clone();
    Read::ask(move |stop| places(shown, stop))
}

/// The window went to another place (`navigate`): "Look in" starts there from now on.
pub(super) fn moved(h: &mut FolderHost) {
    h.search.cancel_open();
    if h.form.search_open() {
        h.search.places = ask_places(&h.shows);
    }
}

/// No search text, paths or history in the saved state. Only merge switches this pane
/// actually changed. Another window may have changed the others since this one opened.
fn remember(saved: &mut Prefs, previous: Prefs, now: Prefs) {
    if now.character_off != previous.character_off {
        saved.character_off = now.character_off;
    }
    if now.balloons_off != previous.balloons_off {
        saved.balloons_off = now.balloons_off;
    }
    if now.autocomplete_off != previous.autocomplete_off {
        saved.autocomplete_off = now.autocomplete_off;
    }
}

pub(super) fn caption(hwnd: HWND) {
    let Some(Some((title, (small, big)))) = kit::with::<FolderHost, _>(|h| {
        h.form.take_caption_change().then(|| (wide(h.form.shown_title()), h.form.caption_icons()))
    }) else {
        return;
    };
    // SAFETY: our own window and a null-terminated title.
    unsafe { SetWindowTextW(hwnd, title.as_ptr()) };
    kit::set_program_icons::<FolderHost>(&small, &big);
}

pub(super) fn after(hwnd: HWND) {
    kit::with::<FolderHost, _>(|h| {
        let Some(prefs) = h.form.search_prefs() else {
            h.search = Pending::default();
            return;
        };
        let previous = std::mem::replace(&mut h.search.last_prefs, prefs);
        if prefs != previous {
            SAVED.with(|s| remember(&mut s.borrow_mut().xp_search, previous, prefs));
            // At once, as the task pane's boxes are.
            save();
        }
        if bar_ended(h) {
            return;
        }
        h.search.cancel_open();
        if let Some(job) = h.form.take_search_job()
            && !start(move || job.run_local(on_fixed_drive))
        {
            h.form.search_job_failed();
        }
        if let Some(ask) = h.form.take_search_ask()
            && let Some(open) = Open::new(h, ask)
        {
            h.search.opening = Read::ask(move |stop| open.checked(stop));
        }
    });
    caption(hwnd);
}

// A folder reader id changes even for navigation in the same tab. An old reply
// can never apply to the new folder, another selection, or a new search.
struct Open {
    id: usize,
    tab: u64,
    path: PathBuf,
    folder: bool,
    verb: Verb,
}

impl Open {
    fn new(h: &FolderHost, ask: SearchAsk) -> Option<Self> {
        let SearchAsk::Open(path, folder) = ask else { return None };
        let action = Self { id: h.id, tab: h.tab, path, folder, verb: bevel_winkit::elevate::asked_by_keys() };
        action.current(h).then_some(action)
    }

    fn current(&self, h: &FolderHost) -> bool {
        self.tab == h.tab
            && self.id == h.id
            && h.form.is_xp()
            && h.form.search_results_shown()
            && !h.search.bar.as_ref().is_some_and(Bar::gone)
            && h.form.companion().and_then(|c| c.selected_path()).as_ref() == Some(&self.path)
    }

    fn checked(self, stop: &AtomicBool) -> Option<Self> {
        let folder = engine::local_kind(&self.path, on_fixed_drive, stop)?;
        (self.folder == folder).then_some(self)
    }

    fn dispatch(self, hwnd: HWND) {
        if !kit::with::<FolderHost, _>(|h| self.current(h)).unwrap_or(false) {
            return;
        }
        if !self.folder {
            let Some(id) = self.path.to_str() else { return };
            let Some(name) = self.path.file_name().and_then(|s| s.to_str()) else { return };
            let target = Target { id: id.to_owned(), name: name.to_owned(), kind: ItemKind::File };
            open_target_from(target, Some((hwnd as usize, self.id)), (self.verb, hwnd as usize));
            return;
        }
        let to = Shows::Folder(self.path);
        // The result might already be in the folder behind the list. In that case
        // navigation does nothing, but the list still needs to give the folder back.
        if kit::with::<FolderHost, _>(|h| h.shows == to).unwrap_or(false) {
            kit::update::<FolderHost>(|h| h.form.leave_results());
        } else {
            navigate(hwnd, Some(to), Go::New);
        }
        caption(hwnd);
    }
}

/// A drive name can stand for a redirector, or a folder inside a SUBST drive, whose
/// parents the walk could not check. Reject aliases using the local device map before
/// asking about the drive itself. Unknown devices cannot be search roots.
fn direct_volume(target: &str) -> bool {
    target
        .strip_prefix(r"\Device\HarddiskVolume")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn on_fixed_drive(path: &Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::QueryDosDeviceW;
    let Some(letter) = path.to_str().and_then(|s| s.chars().next()).filter(char::is_ascii_alphabetic) else {
        return false;
    };
    let name = [letter as u16, b':' as u16, 0];
    let mut out = [0u16; 512];
    // SAFETY: a null-terminated drive name and a buffer sized in UTF-16 units.
    let len = unsafe { QueryDosDeviceW(name.as_ptr(), out.as_mut_ptr(), out.len() as u32) } as usize;
    let Some(end) = out.get(..len).and_then(|s| s.iter().position(|&u| u == 0)) else { return false };
    // Only the first string is the current mapping.
    direct_volume(&String::from_utf16_lossy(&out[..end])) && bevel_winkit::change_watch::on_fixed_drive(path)
}

/// Read only configured names until a local disk and all ancestors have been verified.
/// `shown`: what the window shows, offered too if it is an ordinary folder of a local disk.
fn places(shown: Shows, stop: &AtomicBool) -> Option<Places> {
    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Music, FOLDERID_Pictures};
    let stopped = || stop.load(Ordering::Relaxed);
    // SAFETY: a plain query with no arguments.
    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();
    for i in 2..26u8 {
        if stopped() {
            return None;
        }
        if mask & (1 << i) != 0 {
            let letter = char::from(b'A' + i);
            let path = PathBuf::from(format!("{letter}:\\"));
            if on_fixed_drive(&path) {
                drives.push((format!("{letter}:"), path));
            }
        }
    }
    let folder = |id: &windows_sys::core::GUID| {
        if stopped() {
            return None;
        }
        let path = shell::known_folder_unverified(id)?;
        (engine::local_kind(&path, on_fixed_drive, stop) == Some(true)).then_some(path)
    };
    let desktop = folder(&FOLDERID_Desktop);
    let here = match shown {
        Shows::Folder(path) => (engine::local_kind(&path, on_fixed_drive, stop) == Some(true)).then_some(path),
        Shows::Desktop => desktop.clone(),
        _ => None,
    };
    Some(Places {
        drives,
        desktop,
        here,
        documents: folder(&FOLDERID_Documents),
        pictures: folder(&FOLDERID_Pictures),
        music: folder(&FOLDERID_Music),
    })
}

fn today() -> Today {
    // A FILETIME counts 100 ns from 1601. This many seconds later is 1970.
    const TO_1970: u64 = 11_644_473_600;
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let utc = (unix + TO_1970) * 10_000_000;
    let offset = (shell::local_time(utc) as i64 - utc as i64) / 10_000_000;
    Today::at(unix as i64, offset)
}

pub(super) fn ticks() {
    let now = Instant::now();
    for hwnd in kit::windows::<FolderHost>() {
        kit::scope::<FolderHost, _>(hwnd, || {
            let Some((mut repaint, action)) = kit::with::<FolderHost, _>(|h| {
                if !h.form.is_xp() || !h.form.search_open() {
                    h.search = Pending::default();
                    return (false, None);
                }
                if bar_ended(h) {
                    return (true, None);
                }
                let ms = h
                    .search
                    .last_tick
                    .replace(now)
                    .map(|then| now.duration_since(then).as_millis())
                    .filter(|&ms| ms <= 500)
                    .unwrap_or(100) as u32;
                let mut repaint = h.form.search_tick(ms);
                if let Some(places) = Read::poll(&mut h.search.places) {
                    h.form.set_search_places(places);
                    repaint = true;
                }
                (repaint, Read::poll(&mut h.search.opening))
            }) else {
                return;
            };
            if let Some(open) = action {
                open.dispatch(hwnd);
                repaint = true;
            }
            if repaint {
                caption(hwnd);
                kit::update::<FolderHost>(|_| {});
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watch_results_only_when_the_pane_opened_with_its_own_bar() {
        let mut pending = Pending::default();
        assert!(!pending.busy(false) && !pending.busy(true));
        pending.bar = Some(Bar { window: null_mut(), pid: 1 });
        assert!(!pending.busy(false) && pending.busy(true));
        assert!(pending.bar.as_ref().is_some_and(Bar::gone));
    }

    #[test]
    fn only_direct_local_volume_names_are_probed() {
        assert!(direct_volume(r"\Device\HarddiskVolume12"));
        for alias in [
            r"\Device\HarddiskVolume1\subfolder",
            r"\Device\LanmanRedirector\folder",
            r"\??\D:\alias",
            r"\Device\Mup\server\share",
            r"\Device\HarddiskVolume",
            "",
        ] {
            assert!(!direct_volume(alias));
        }
    }

    #[test]
    fn backing_folder_actions_do_not_pass_through_results() {
        for part in [
            Part::Open,
            Part::ItemMenu,
            Part::BackgroundMenu,
            Part::TreeMenu,
            Part::DragOut,
            Part::NewTabOfItem(0),
            Part::NewTabOfRow(0),
            Part::RenameEnd(true),
            Part::ToolArrow(Tool::Back),
            Part::Tool(Tool::Delete),
            Part::Tool(Tool::Paste),
            Part::TreeChosen,
            Part::Go,
        ] {
            assert!(!allowed(part), "{part:?}");
        }
        assert!(allowed(Part::Tool(Tool::Search)) && allowed(Part::CompanionAsked));
    }

    #[test]
    fn another_windows_switches_survive_a_stale_pane() {
        let mut saved = Prefs { character_off: true, ..Prefs::default() };
        remember(&mut saved, Prefs::default(), Prefs { balloons_off: true, ..Prefs::default() });
        assert!(saved.balloons_off && saved.character_off && !saved.autocomplete_off);
    }

    /// A junction (which needs no rights to make) is never gone into, neither out of the place
    /// chosen nor round in a loop, nor taken as the place itself; a file that is not on the disk
    /// (marked offline, as a cloud's placeholder is) is left out, its words never asked for.
    #[test]
    fn junctions_and_files_that_are_not_here_are_left_alone() {
        use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW};
        let dir = std::env::temp_dir().join(format!("bevel95-search-junction-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let (inside, outside) = (dir.join("inside"), dir.join("outside"));
        for d in [&inside, &outside] {
            std::fs::create_dir(d).unwrap();
        }
        std::fs::write(inside.join("here.md"), b"word").unwrap();
        std::fs::write(inside.join("away.md"), b"word").unwrap();
        std::fs::write(outside.join("other.md"), b"word").unwrap();
        let away = wide(&inside.join("away.md").to_string_lossy());
        // SAFETY: a null-terminated path of a file this test made.
        assert_ne!(unsafe { SetFileAttributesW(away.as_ptr(), FILE_ATTRIBUTE_OFFLINE) }, 0);
        let links = [(inside.join("out"), &outside), (inside.join("loop"), &inside)];
        for (link, to) in &links {
            let made = bevel_winkit::quiet::command(shell::system_program("cmd.exe"))
                .args(["/c", "mklink", "/J"])
                .arg(link)
                .arg(to)
                .stdout(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            assert!(made, "the junction could be made");
        }
        let names = |root: &Path, content: &str| {
            let q = engine::Query {
                roots: vec![root.to_path_buf()],
                name: ".md".into(),
                content: content.into(),
                subfolders: true,
                on_fixed_drive: Some(|_| true),
                ..Default::default()
            };
            let out = engine::search(&q, &AtomicBool::new(false));
            (out.results.into_iter().map(|f| f.name).collect::<Vec<_>>(), out.truncated)
        };
        assert_eq!(names(&inside, ""), (vec!["here.md".to_owned()], true));
        assert_eq!(names(&inside, "word"), (vec!["here.md".to_owned()], true));
        assert_eq!(names(&links[0].0, ""), (vec![], true), "a junction is no place to search");
        assert_eq!(engine::local_kind(&links[0].0.join("other.md"), |_| true, &AtomicBool::new(false)), None);
        for (link, _) in &links {
            std::fs::remove_dir(link).unwrap();
        }
        assert!(outside.join("other.md").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_tardy_reply_is_discarded_even_if_already_in_the_queue() {
        let (tx, reply) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let mut request = Some(Read { reply, stop: stop.clone(), since: Instant::now() - engine::TIME_BUDGET });
        tx.try_send(1).unwrap();
        assert_eq!(Read::poll(&mut request), None);
        assert!(request.is_none() && stop.load(Ordering::Relaxed));
    }

    #[test]
    fn a_closed_pane_disconnects_its_reader_before_the_next_one() {
        let (tx, reply) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let mut request = Some(Read { reply, stop: stop.clone(), since: Instant::now() });
        assert_eq!(Read::poll(&mut request), None);
        assert!(request.is_some());
        drop(request);
        assert!(tx.try_send(1).is_err() && stop.load(Ordering::Relaxed));
    }
}
