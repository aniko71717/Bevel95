//! Which notification icons show (GitHub issue 13): the remembered list
//! (`bevel_core::tray_choice`) kept in `notification-icons.txt` in Bevel95's data folder, read once
//! and written whole through `state_file` (never replaced unread, never over a file that is not
//! Bevel95's list, never read at all when larger than `MAX_FILE_BYTES`). It holds the names and
//! paths of the person's programs: nothing of it is ever logged, only counts.
//!
//! The program file together with the icon's GUID or number identifies an icon. If Windows
//! cannot name the program it cannot be chosen and remains on the bar. A remembered program on the
//! network is never looked at: neither its file, its name nor its picture is asked for (`on_the_network`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bevel_core::fb::Icon;
use bevel_core::tray_choice::{self as core_choice, Choice, Choices, FILE, IconId, Identity, MAX_FILE_BYTES};
use bevel_winkit::state_file::{self, Read};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

use crate::log::{data_dir, log};
use crate::tray::TrayIcon;

/// The list as last read or written, and whether it may be written (`false` while the file there
/// could not be read, is too large or is not Bevel95's list: it is kept as it is).
static LIST: Mutex<Option<(Choices, bool)>> = Mutex::new(None);
/// Each icon window's program file and its key (`core_choice::program_key`), and when Windows was
/// asked. Lock order: `PROGRAMS` before `LIST`, never the other way.
static PROGRAMS: Mutex<Option<HashMap<isize, Known>>> = Mutex::new(None);

/// A window whose program Windows would not name is asked again after this long (the review of
/// 2026-12-04, finding 6: a process starting up or briefly refusing).
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(10);

struct Known {
    owner: (u32, u32),
    program: String,
    key: String,
    asked: Instant,
}

fn path() -> PathBuf {
    data_dir().join(FILE)
}

/// What a file's text holds: the list and whether it may be written over.
fn from_read(read: Read) -> (Choices, bool) {
    match read {
        Read::Missing => (Choices::default(), true),
        Read::Text(text) => match Choices::parse(&text) {
            Some(list) => (list, true),
            None => {
                log(&format!("{FILE} is not Bevel95's list of notification icons: it is kept as it is and not written"));
                (Choices::default(), false)
            }
        },
        // (state_file::load_at_most logged why: unreadable, or larger than the limit.)
        Read::Unreadable(_) => (Choices::default(), false),
    }
}

fn with_list<T>(f: impl FnOnce(&mut (Choices, bool)) -> T) -> T {
    let mut list = LIST.lock().unwrap_or_else(|e| e.into_inner());
    let list = list.get_or_insert_with(|| {
        let read = from_read(state_file::load_at_most(&path(), MAX_FILE_BYTES));
        log(&format!("notification icons: {} choices remembered", read.0.len()));
        read
    });
    f(list)
}

/// The remembered list now (for the tests).
#[cfg(test)]
fn choices() -> Choices {
    with_list(|(list, _)| list.clone())
}

/// A handle can be reused between paints. Check the owner on every lookup; the handle is only
/// a cache key, never part of a remembered identity.
fn owner_of(hwnd: isize) -> (u32, u32) {
    let mut pid = 0;
    // SAFETY: a valid out-pointer. A window that has gone yields (0, 0).
    let thread = unsafe { GetWindowThreadProcessId(hwnd as HWND, &mut pid) };
    (pid, thread)
}

/// Ask Windows for the program when its owner changed or a previously failed lookup is due.
fn with_known<T>(hwnd: isize, f: impl FnOnce(&Known) -> T) -> T {
    let mut programs = PROGRAMS.lock().unwrap_or_else(|e| e.into_inner());
    let programs = programs.get_or_insert_with(HashMap::new);
    let owner = owner_of(hwnd);
    let stale = programs.get(&hwnd).is_none_or(|k| k.owner != owner || (k.program.is_empty() && k.asked.elapsed() >= ASK_AGAIN_AFTER));
    if stale {
        let program = crate::window_list::process_path(owner.0).unwrap_or_default();
        if programs.len() > 64 {
            programs.retain(|&h, _| crate::window_list::exists(h as HWND));
        }
        let key = core_choice::program_key(&program);
        programs.insert(hwnd, Known { owner, program, key, asked: Instant::now() });
    }
    f(&programs[&hwnd])
}

/// `f` with the program file behind an icon's window ("" when Windows will not say), not copied.
pub fn with_program_of<T>(hwnd: isize, f: impl FnOnce(&str) -> T) -> T {
    with_known(hwnd, |k| f(&k.program))
}

/// The program file behind an icon's window ("" when Windows will not say).
pub fn program_of(hwnd: isize) -> String {
    with_known(hwnd, |k| k.program.clone())
}

/// What an icon is. An unnamed program cannot be chosen or hidden.
pub fn identity(icon: &TrayIcon) -> Option<Identity> {
    let program = program_of(icon.hwnd);
    Identity::possible(&program, icon.guid).then(|| Identity::new(&program, icon.guid, icon.uid))
}

/// Match both the program and its GUID or number. No allocation on the paint path.
fn lookup<T>(icon: &TrayIcon, f: impl FnOnce(&Choices, &str, IconId) -> T) -> Option<T> {
    let id = if icon.guid == [0; 16] { IconId::Number(icon.uid) } else { IconId::Guid(icon.guid) };
    with_known(icon.hwnd, |k| (!k.key.is_empty()).then(|| with_list(|(list, _)| f(list, &k.key, id))))
}

pub fn choice_of(icon: &TrayIcon) -> Option<Choice> {
    lookup(icon, Choices::choice_by)
}

/// Bevel95's own network and battery icons as the list knows them (Windows 7 lets its system icons
/// be dragged like the others).
pub fn own_identity(key: crate::tray::Key) -> Option<Identity> {
    (key == crate::bar::NETWORK_KEY || key == crate::bar::POWER_KEY).then(|| Identity::own(key.1))
}

/// The choice and place in the order of Bevel95's own icon `key` (`own_identity`).
pub fn own_choice(key: crate::tray::Key) -> (Choice, Option<usize>) {
    own_identity(key).map_or((Choice::Default, None), |who| with_list(|(list, _)| (list.choice(&who), list.order_of(who.key(), who.id))))
}

/// Where an icon stands in the order Windows 7's bar and box show the icons in, once one was
/// dragged (`None`: not in it, or it cannot be chosen). Asked by the bar's paint, as `choice_of`.
pub fn order_of(icon: &TrayIcon) -> Option<usize> {
    lookup(icon, Choices::order_of).flatten()
}

/// Whether a program's path is on the network: a server that is away keeps the caller waiting.
pub fn on_the_network(program: &str) -> bool {
    program.starts_with(r"\\")
}

/// A program's name as Windows gives it: its file's description ("Windows Explorer"), else its file
/// name without the extension ("" for a program Windows did not name).
pub fn name_of(program: &str) -> String {
    let described = if on_the_network(program) { None } else { crate::window_list::file_description(program) };
    described.unwrap_or_else(|| Path::new(program).file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned()))
}

/// The icons there now, including Windows' volume icon, and how many programs have no name.
fn present() -> (Vec<(Identity, TrayIcon)>, usize) {
    let mut out = Vec::new();
    let mut unnamed = 0;
    for icon in crate::tray::shown() {
        match identity(&icon) {
            Some(who) => out.push((who, icon)),
            None => unnamed += 1,
        }
    }
    (out, unnamed)
}

/// Whether a remembered program is still installed (`Choices::prune`): its file is there; or it is
/// a Store app whose package family Windows still has; or another version's folder holds the same
/// file (`app-1.0.9011` for `app-1.0.9010`). A network path, a drive that is not there now and a
/// file Windows will not say anything about are kept (never waited on, never guessed gone).
fn still_there(program: &str) -> bool {
    let path = Path::new(program);
    if on_the_network(program) {
        return true;
    }
    if let Some(root) = path.ancestors().last().filter(|r| !r.as_os_str().is_empty())
        && !root.exists()
    {
        return true;
    }
    // A Store app: its family, whatever version's folder (which a person may not even look into).
    let parts: Vec<&str> = program.split(['\\', '/']).collect();
    if let Some(at) = parts.iter().position(|p| p.eq_ignore_ascii_case("windowsapps"))
        && at + 2 < parts.len()
        && let Some(family) = core_choice::package_family(parts[at + 1])
    {
        return package_installed(&family);
    }
    if path.try_exists().unwrap_or(true) {
        return true;
    }
    let last = parts.len().saturating_sub(1);
    if let Some(at) = parts.iter().take(last).position(|p| core_choice::is_version_folder(p)) {
        let parent: PathBuf = parts[..at].join("\\").into();
        let rest: PathBuf = parts[at + 1..].join("\\").into();
        let Ok(folders) = std::fs::read_dir(&parent) else { return !parent.exists() };
        return folders.flatten().any(|f| f.file_name().to_str().is_some_and(core_choice::is_version_folder) && f.path().join(&rest).exists());
    }
    false
}

/// Whether Windows has a package of the Store family `family` installed for this person (true
/// when it cannot say).
fn package_installed(family: &str) -> bool {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Storage::Packaging::Appx::GetPackagesByPackageFamily;
    let wide = crate::util::wide(family);
    let (mut count, mut length) = (0u32, 0u32);
    // SAFETY: a NUL-terminated name; with no buffers Windows only counts.
    let r = unsafe { GetPackagesByPackageFamily(wide.as_ptr(), &mut count, std::ptr::null_mut(), &mut length, std::ptr::null_mut()) };
    // ERROR_INSUFFICIENT_BUFFER: there are some; success: `count` of them (none); anything else:
    // Windows cannot say, so it is kept.
    r != ERROR_SUCCESS || count > 0
}

/// Writes the list whole (the lock held). Refused (false, logged) while the file there cannot be
/// read, is too large or is not Bevel95's list.
fn save(text: &str, writable: &mut bool) -> bool {
    if !*writable {
        return false;
    }
    // Read again first: a file put there meanwhile that is not the list is never replaced.
    match state_file::read_at_most(&path(), MAX_FILE_BYTES) {
        Read::Text(text) if Choices::parse(&text).is_none() => {
            *writable = false;
            log(&format!("{FILE} is not Bevel95's list of notification icons: it is kept as it is and not written"));
            return false;
        }
        Read::Unreadable(_) => {
            *writable = false;
            log(&format!("{FILE} cannot be read now (or is larger than {MAX_FILE_BYTES} bytes): it is kept as it is and not written"));
            return false;
        }
        _ => {}
    }
    // Rechecked with a hard byte limit above. Avoid a second, unbounded read of the same file.
    match state_file::write_whole(&path(), text.as_bytes()) {
        Ok(()) => true,
        Err(e) => {
            if !state_file::already_logged(&e) {
                log(&format!("{FILE} could not be saved"));
            }
            false
        }
    }
}

/// Change all requested rows together, never just the ones that fit.
pub fn set(changes: &[(Identity, String, Choice)]) -> bool {
    change(changes, None, None)
}

/// Windows 7's master option is independent of the choices used by other looks.
pub fn always_show() -> bool {
    with_list(|(list, _)| list.always_show)
}

/// Commit the choices and Windows 7's master option in the same write.
pub fn set_seven(changes: &[(Identity, String, Choice)], always: bool) -> bool {
    change(changes, None, Some(always))
}

/// The bar and the window must agree even if the user dismisses a failed save. The rows of programs
/// that are gone are dropped with it (`Choices::prune`).
fn change(changes: &[(Identity, String, Choice)], order: Option<&[Identity]>, always: Option<bool>) -> bool {
    let present: Vec<Identity> = present().0.into_iter().map(|(who, _)| who).collect();
    let result = with_list(|(list, writable)| {
        let mut next = list.clone();
        next.prune(&present, still_there);
        next.set_many(changes);
        if let Some(order) = order {
            next.set_order(order);
        }
        if let Some(always) = always {
            next.always_show = always;
        }
        let text = next.bounded_text()?;
        let saved = save(&text, writable);
        if saved {
            *list = next;
        }
        Some(saved)
    });
    let Some(saved) = result else {
        log("notification icons: the list would exceed its limits; no changes made");
        return false;
    };
    if saved {
        log(&format!("notification icons: {} choices changed", changes.len()));
        crate::bar::repaint();
    }
    saved
}

/// An icon dragged in either Windows 7 style (GitHub issue 13): the icon with `key` (one of
/// other programs, now present) set to `choice` if it went between the bar and the box, and the
/// icons in `order` (the bar's, then the box's) remembered in that order. Windows' volume icon and
/// Bevel95's own icons too, as Windows 7's system icons.
pub fn dragged(key: crate::tray::Key, choice: Option<Choice>, order: &[crate::tray::Key]) -> bool {
    let shown = crate::tray::shown();
    let who_of = |k: &crate::tray::Key| own_identity(*k).or_else(|| shown.iter().find(|i| i.key() == *k).and_then(identity));
    let Some(who) = who_of(&key) else {
        return false;
    };
    let order: Vec<Identity> = order.iter().filter_map(who_of).collect();
    let changes: Vec<(Identity, String, Choice)> = choice.map(|c| (who.clone(), name_of(&who.program), c)).into_iter().collect();
    change(&changes, Some(&order), None)
}

/// One row of a list of icons: its identity, picture, program's name, whether its program runs
/// now, and its choice.
pub struct Listed {
    pub who: Identity,
    /// Of any size: each list brings it to the size it draws.
    pub picture: Option<Icon>,
    /// Its program's name ("" when Windows did not name it: `shown_name` stands in).
    pub name: String,
    pub running: bool,
    /// Shown by default even where other icons go into the box.
    pub system: bool,
    pub choice: Choice,
    /// The tooltip (XP's Customize Notifications names an icon by it; never logged).
    pub tip: String,
}

impl Listed {
    /// Use live text on the screen only. A tooltip can contain private information.
    pub fn shown_name(&self) -> String {
        if let Some(tip) = self.tip.lines().map(str::trim).find(|s| !s.is_empty()) {
            tip.to_string()
        } else if !self.name.trim().is_empty() {
            self.name.clone()
        } else {
            bevel_core::language::tr("Unknown program").to_string()
        }
    }
}

/// Live rows first, then saved choices for absent programs, after the rows of programs that are gone
/// are dropped (and the list saved if any was): an uninstalled program does not stay in it for good.
pub fn listed(era: bevel_core::theme::Era) -> (Vec<Listed>, usize) {
    let (icons, unnamed) = present();
    let present: Vec<Identity> = icons.iter().map(|(who, _)| who.clone()).collect();
    let list = with_list(|(list, writable)| {
        let mut next = list.clone();
        let dropped = next.prune(&present, still_there);
        if dropped > 0 {
            let saved = save(&next.text(), writable);
            if saved {
                *list = next.clone();
            }
            log(&format!("notification icons: {dropped} of programs no longer there dropped{}", if saved { "" } else { " (from this window only)" }));
        }
        next
    });
    let picture = |program: &str| if program.is_empty() || on_the_network(program) { None } else { crate::start_menu::file_icon(era, program) };
    (rows(&list, icons, picture), unnamed)
}

/// The rows of `list`; `picture` gives a program file's own picture, for a program not running.
fn rows(list: &Choices, icons: Vec<(Identity, TrayIcon)>, picture: impl Fn(&str) -> Option<Icon>) -> Vec<Listed> {
    let mut rows = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let present: Vec<Identity> = icons.iter().map(|(who, _)| who.clone()).collect();
    for (who, icon) in icons {
        // Two icons of one identity, such as scripts of one host: one row sets both.
        if !seen.insert(who.clone()) {
            continue;
        }
        let system = icon.is_volume();
        rows.push(Listed {
            choice: list.choice(&who),
            name: if system { "Volume".into() } else { name_of(&who.program) },
            // As large as it is to be had: the larger one the bar proved the same, else as given.
            picture: crate::bar::larger_tray_picture(icon.key()).or(icon.picture),
            running: true,
            system,
            tip: if system && icon.tip.trim().is_empty() { "Volume".into() } else { icon.tip },
            who,
        });
    }
    for e in list.past(&present) {
        rows.push(Listed {
            who: e.who.clone(),
            picture: picture(&e.who.program),
            name: if e.name.is_empty() { name_of(&e.who.program) } else { e.name.clone() },
            running: false,
            system: false,
            choice: e.choice,
            tip: String::new(),
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An icon's identity on the platform (GitHub issue 13): its program's file, asked of Windows,
    /// and its own id. A program restarted (a new window of the same file) and a changed tooltip
    /// keep it; the second icon of a program is another one. Two windows of this test's own
    /// process stand for the program before and after its restart (never shown).
    #[test]
    fn an_icon_keeps_its_identity_across_a_restart_and_a_new_tooltip() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};
        let class = crate::util::wide("STATIC");
        // SAFETY: two plain windows of a system class, never shown, destroyed at the end.
        let (first, second) = unsafe {
            let make = || CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
            (make(), make())
        };
        assert!(!first.is_null() && !second.is_null());
        let icon = |hwnd: HWND, uid: u32, tip: &str| TrayIcon { hwnd: hwnd as isize, uid, tip: tip.into(), ..TrayIcon::default() };
        let before = identity(&icon(first, 1, "3 new messages")).expect("this test's own program file");
        assert!(before.program.to_lowercase().ends_with(".exe"));
        assert!(before.same(&identity(&icon(second, 1, "no new messages")).unwrap()), "restarted, another tooltip: the same icon");
        assert!(!before.same(&identity(&icon(first, 2, "3 new messages")).unwrap()), "its second icon is another one");
        assert_eq!(choice_of(&icon(first, 1, "")), Some(Choice::Default));
        // SAFETY: our own windows.
        unsafe {
            DestroyWindow(first);
            DestroyWindow(second);
        }
    }

    /// A reused window handle, even one claiming the same GUID, cannot silently transfer a rule.
    #[test]
    fn a_different_owner_invalidates_the_cached_program() {
        let nowhere: isize = 0x7FFF_FFF0;
        let icon = TrayIcon { hwnd: nowhere, uid: 1, guid: [7; 16], ..TrayIcon::default() };
        {
            let mut programs = PROGRAMS.lock().unwrap();
            let program = r"D:\Home\Example.exe".to_string();
            programs.get_or_insert_with(HashMap::new).insert(nowhere, Known {
                owner: (123, 45),
                key: core_choice::program_key(&program),
                program,
                asked: Instant::now(),
            });
        }
        assert!(identity(&icon).is_none() && choice_of(&icon).is_none());
        assert_eq!(order_of(&icon), None);
        // Asked again once its time is up.
        {
            let mut programs = PROGRAMS.lock().unwrap();
            let k = programs.as_mut().unwrap().get_mut(&nowhere).unwrap();
            assert!(k.program.is_empty());
            k.asked = Instant::now() - ASK_AGAIN_AFTER;
        }
        let asked = || PROGRAMS.lock().unwrap().as_ref().unwrap()[&nowhere].asked;
        let before = asked();
        program_of(nowhere);
        assert!(asked() > before, "asked again");
        let again = asked();
        program_of(nowhere);
        assert_eq!(asked(), again, "not at every paint");
    }

    #[test]
    fn live_tooltips_are_never_the_names_kept_for_past_items() {
        let mut list = Choices::default();
        let who = Identity::new(r"D:\Home\Chat.exe", [0; 16], 3);
        let icon = TrayIcon { uid: 3, tip: "Private message\nSecond line".into(), ..TrayIcon::default() };
        let picture = |program: &str| program.ends_with("Chat.exe").then(|| Icon { width: 1, height: 1, pixels: vec![7] });
        let live = rows(&list, vec![(who.clone(), icon)], picture);
        assert_eq!(live[0].shown_name(), "Private message");
        list.set(&who, &live[0].name, Choice::Hide);
        assert!(!list.text().contains("Private"));
        let past = rows(&list, vec![], picture);
        assert_eq!(past[0].shown_name(), "Chat");
        assert!(!past[0].running && !past[0].system);
        assert_eq!(past[0].picture.as_ref().map(|p| p.pixels[0]), Some(7), "its program's own picture");
    }

    #[test]
    fn a_program_is_named_as_windows_names_it_and_one_on_the_network_is_never_asked() {
        let prompt = bevel_winkit::shell::system_program("cmd.exe");
        assert!(crate::window_list::file_description(&prompt).is_some_and(|d| d != "cmd" && d == name_of(&prompt)));
        assert_eq!(name_of(r"D:\Home\Chat.exe"), "Chat", "no file there: its file name");
        let asked = Instant::now();
        assert_eq!(name_of(r"\\bevel95-no-such-server.invalid\share\Tool.exe"), "Tool");
        assert!(asked.elapsed() < Duration::from_secs(1), "no server was waited for");
        assert_eq!(name_of(""), "");
    }

    #[test]
    fn a_program_that_is_gone_is_told_from_one_not_running() {
        let me = std::env::current_exe().unwrap();
        assert!(still_there(me.to_str().unwrap()), "a file that is there");
        let dir = std::env::temp_dir().join(format!("bevel95-tray-choice-{}", std::process::id()));
        let new = dir.join("app-1.0.9011");
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("Chat.exe"), b"").unwrap();
        let old = dir.join("app-1.0.9010").join("Chat.exe");
        assert!(still_there(old.to_str().unwrap()), "another version's folder holds it");
        assert!(!still_there(dir.join("app-1.0.9010").join("Other.exe").to_str().unwrap()), "no version holds that file");
        assert!(!still_there(dir.join("gone.exe").to_str().unwrap()), "gone");
        assert!(still_there(r"\\server\share\tool.exe"), "a network path is never asked");
        assert!(!still_there(r"C:\Program Files\WindowsApps\Bevel95.NoSuchApp_1.0.0.0_x64__0000000000000\a.exe"), "no such package family");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_volume_row_uses_its_tip_or_volume_and_is_a_system_icon() {
        let guid = crate::tray::VOLUME_GUID;
        for (tip, label) in [("Sound", "Sound"), ("", "Volume")] {
            let who = Identity::new(r"D:\Home\Shell.exe", guid, 9);
            let icon = TrayIcon { guid, tip: tip.into(), ..TrayIcon::default() };
            let live = rows(&Choices::default(), vec![(who, icon)], |_| None);
            assert!(live[0].system);
            assert_eq!(live[0].shown_name(), label);
            assert_eq!(live[0].name, "Volume");
        }
    }

    #[test]
    fn a_file_that_is_not_the_list_is_kept_and_not_written() {
        // (The data folder is the tests' scratch one: `test-scratch`.)
        let p = path();
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let other = "something that is not the list\n";
        std::fs::write(&p, other).unwrap();
        *LIST.lock().unwrap() = None;
        let who = Identity::new(r"C:\Windows\explorer.exe", [0; 16], 1);
        assert!(!set(&[(who.clone(), "Test".into(), Choice::Hide)]), "refused");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), other, "kept as it was");
        assert_eq!(choices().choice(&who), Choice::Default, "unchanged on failure");
        // A list it can read is written whole and read back.
        std::fs::remove_file(&p).unwrap();
        *LIST.lock().unwrap() = None;
        assert!(set(&[(who.clone(), "Test".into(), Choice::Hide)]));
        *LIST.lock().unwrap() = None;
        assert_eq!(choices().choice(&who), Choice::Hide, "read back from the file");
        assert!(!always_show());
        assert!(set_seven(&[(who.clone(), "Test".into(), Choice::Hide)], true));
        *LIST.lock().unwrap() = None;
        assert!(always_show());
        assert_eq!(choices().choice(&who), Choice::Hide);
        // A batch too large for the next read keeps the previous list intact.
        let original = std::fs::read(&p).unwrap();
        assert!(!set_seven(&[(who.clone(), "x".repeat(MAX_FILE_BYTES as usize), Choice::Show)], false));
        assert!(always_show());
        assert_eq!(std::fs::read(&p).unwrap(), original);
        assert_eq!(choices().choice(&who), Choice::Hide);
        // The mark alone is not enough. A broken row found at save time is kept, too.
        let broken = format!("{}\nhide\tid:1\tD:\\Home\\A.exe\ntorn", core_choice::HEADER);
        std::fs::write(&p, &broken).unwrap();
        assert!(!set(&[(who.clone(), "Test".into(), Choice::Show)]));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), broken);
        assert_eq!(choices().choice(&who), Choice::Hide);
        // An unreadable one (UTF-16) is kept too.
        std::fs::write(&p, [0xFF, 0xFE, b'h', 0]).unwrap();
        *LIST.lock().unwrap() = None;
        assert!(!set(&[(who.clone(), "Test".into(), Choice::Show)]));
        assert_eq!(std::fs::read(&p).unwrap(), [0xFF, 0xFE, b'h', 0]);
        // A list larger than the limit is not read: kept, never written, nothing hidden.
        let mut big = format!("{}\n", bevel_core::tray_choice::HEADER);
        while (big.len() as u64) <= MAX_FILE_BYTES {
            big.push_str("hide\tid:1\tC:\\Windows\\explorer.exe\tTest\n");
        }
        std::fs::write(&p, &big).unwrap();
        *LIST.lock().unwrap() = None;
        assert_eq!(choices().choice(&who), Choice::Default, "nothing of it is taken");
        assert!(!set(&[(who, "Test".into(), Choice::Show)]));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), big, "kept as it was");
        std::fs::remove_file(&p).unwrap();
        *LIST.lock().unwrap() = None;
    }
}
