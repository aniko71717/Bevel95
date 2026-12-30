//! Bevel95 started again while a bar runs (GitHub issue 120; the decisions and words are
//! `bevel_core::started_again`'s). Until 0.3.4 the second start wrote one log line and ended, so a
//! person who clicked the desktop shortcut to get the welcome's Theme choice back saw nothing.
//!
//! The second start (`meet`) asks the running bar by a registered message and waits for its word,
//! never longer than `PATIENCE`. The bar answers at once and then acts (`asked`, `act`). No answer,
//! or a held place without any bar's window: the person is asked, and only their Yes ends the old
//! one (never while it copies or moves files) and lets this start go on as the bar.
//!
//! Silent as before: `--after` (the bar's own restart) and Bevel95's test modes.

use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bevel_core::started_again::{Answer, Unanswered, answer};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, GetLastError, HWND, SetLastError, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, IsWindow, PostMessageW, SMTO_ABORTIFHUNG, SMTO_NORMAL,
    SendMessageTimeoutW,
};

use crate::bar;
use crate::log::{log, log_win32};
use crate::util::{Private, wide};

/// Sent by a second start (wParam `ASK`): the bar answers `HEARD` and posts itself wParam `ACT`. It
/// can only show the welcome, the bar or Bevel95 Settings, whoever sends it.
pub static WM_STARTED_AGAIN: Private = Private::new("Bevel95.Bar.StartedAgain");
const ASK: WPARAM = 0;
const ACT: WPARAM = 1;
const HEARD: isize = 0x95;

/// How long a bar may take to answer, and a held place to show its bar's window or come free.
const PATIENCE: Duration = Duration::from_secs(8);
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// Set as the bar's window begins to go (`bar::on_destroy`, which may take seconds and lets other
/// programs' messages in).
pub static CLOSING: AtomicBool = AtomicBool::new(false);

/// How long a bar that answered must stay: one told to close just before the question answers it and
/// goes, with nothing shown.
const STAYS: Duration = Duration::from_millis(1_500);

/// The bar's side of `WM_STARTED_AGAIN`: the answer first, the window after it, so the asker never
/// waits for a window to open.
pub fn asked(bar: HWND, wparam: WPARAM) -> isize {
    match wparam {
        // A bar that is closing is no answer: the asker waits for its place.
        ASK if CLOSING.load(Ordering::SeqCst) => return 0,
        ASK => {
            // SAFETY: posting to our own window.
            if unsafe { PostMessageW(bar, WM_STARTED_AGAIN.id(), ACT, 0) } == 0 {
                return 0;
            }
        }
        ACT => act(bar),
        _ => return 0,
    }
    HEARD
}

fn act(bar: HWND) {
    let Some((ours, age)) = bar::with_app(|app| app.shows_and_age()) else {
        return; // (the bar is ending: `with_app` logged it)
    };
    let what = answer(crate::welcome_window::held(), ours, age.as_millis() as u64);
    log(&format!("Bevel95 was started again: {what:?}"));
    match what {
        Answer::Welcome => {
            // (Held but not open yet: the bar's own message opens it.)
            crate::welcome_window::in_the_way();
        }
        Answer::SwitchBack => bar::come_back(bar),
        Answer::JustStarted => {}
        Answer::Settings => crate::properties_window::open_settings_on(bevel_core::properties::Page::Theme),
    }
}

/// How one asking went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Heard,
    /// The window went away, or belongs to a bar that is ending: look again.
    Gone,
    NoAnswer,
    HigherRights,
}

/// Asks the bar's window `bar` with `msg`, waiting at most `patience`.
fn ask(bar: HWND, msg: u32, patience: Duration) -> Asked {
    let mut word = 0usize;
    // SAFETY: a message without pointers to another program's window, with a time limit; the bar may
    // bring its own window forward (this start has that right from the person's click).
    let (sent, error) = unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(bar, &mut pid);
        AllowSetForegroundWindow(pid);
        // (that call may fail with "access denied", which must not be read as the bar's refusal)
        SetLastError(0);
        let sent = SendMessageTimeoutW(bar, msg, ASK, 0, SMTO_NORMAL | SMTO_ABORTIFHUNG, patience.as_millis() as u32, &mut word);
        (sent != 0, GetLastError())
    };
    // SAFETY: a query about any handle.
    let there = unsafe { IsWindow(bar) } != 0;
    match (sent, there) {
        (true, _) if word as isize == HEARD => Asked::Heard,
        (_, false) => Asked::Gone,
        (false, true) if error == ERROR_ACCESS_DENIED => Asked::HigherRights,
        // (Answered, but not with the word: a bar about to close, or of an older build.)
        _ => Asked::NoAnswer,
    }
}

/// Whether the bar's window `bar` belongs to this copy (`None`: Windows does not say whose it is).
fn same_copy(bar: HWND) -> Option<bool> {
    use bevel_core::monitor_lines::copy_folder;
    let mut pid = 0;
    // SAFETY: a plain query.
    unsafe { GetWindowThreadProcessId(bar, &mut pid) };
    let theirs = bevel_winkit::on_top::process_path(pid)?;
    let ours = std::env::current_exe().ok()?;
    // (`same_file`: this start may have come through another spelling of the folder, a `subst` drive's)
    Some(copy_folder(&theirs) == copy_folder(&ours.to_string_lossy()) || crate::install::same_file(theirs.as_ref(), &ours))
}

/// This start met a place another bar holds (`refused`: Windows' error when it is a bar with higher
/// rights). `take` tries the place again. `Some(place)`: this start goes on as the bar after all;
/// `None`: it ends, and the person has seen something.
pub fn meet(refused: Option<u32>, take: impl Fn() -> Option<usize>) -> Option<usize> {
    if std::env::args().any(|a| a == "--after") || crate::start_failure::in_test_mode() {
        return None;
    }
    if refused.is_some() {
        tell(Unanswered::HigherRights);
        return None;
    }
    let class = wide(bar::BAR_CLASS);
    let began = Instant::now();
    while began.elapsed() < PATIENCE {
        // SAFETY: a plain query with a null-terminated class name.
        let window = unsafe { FindWindowW(class.as_ptr(), null()) };
        if window.is_null() {
            // The other bar is starting (its window comes) or ending (its place comes free).
            if let Some(place) = take() {
                log("the other bar has ended meanwhile; this one starts");
                return Some(place);
            }
        } else {
            if same_copy(window) == Some(false) {
                tell(Unanswered::OtherCopy);
                return None;
            }
            // (A hung window is given up at once by Windows: asked again until the patience ends, as a
            // bar still busy with its own start answers once it is done.)
            let left = PATIENCE.saturating_sub(began.elapsed()).max(Duration::from_millis(500));
            match ask(window, WM_STARTED_AGAIN.id(), left) {
                Asked::Heard => {
                    let heard = Instant::now();
                    // SAFETY: a query about any handle.
                    while unsafe { IsWindow(window) } != 0 && heard.elapsed() < STAYS {
                        std::thread::sleep(LOOK_AGAIN);
                    }
                    // SAFETY: as above.
                    if unsafe { IsWindow(window) } == 0 {
                        continue; // (it was already told to close: its place comes free)
                    }
                    log("the running bar answered this start");
                    return None;
                }
                Asked::HigherRights => {
                    tell(Unanswered::HigherRights);
                    return None;
                }
                Asked::NoAnswer | Asked::Gone => {}
            }
        }
        std::thread::sleep(LOOK_AGAIN);
    }
    if !tell(Unanswered::Stuck) {
        return None;
    }
    // The person's Yes: `--restore`'s own way (it asks the bar to close, ends one that hangs, never
    // one that copies files, and gives Windows' taskbar back), then any left without a window.
    crate::restore_command();
    // (a bar that closed after all needs no more: its process may still finish a job of its own)
    if let Some(place) = take() {
        log("the bar that did not answer has ended; this one starts");
        return Some(place);
    }
    // SAFETY: as above.
    if unsafe { FindWindowW(class.as_ptr(), null()) }.is_null() {
        end_windowless();
    }
    let began = Instant::now();
    loop {
        if let Some(place) = take() {
            log("the bar that did not answer has ended; this one starts");
            return Some(place);
        }
        if began.elapsed() >= PATIENCE {
            log("the bar that did not answer still holds the place (it may be finishing a copy of files); this one exits");
            tell(Unanswered::StillThere);
            return None;
        }
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// The one box. True: a question was answered Yes.
fn tell(why: Unanswered) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW,
    };
    log(&format!("started again, and no running bar answered: {why:?}; said so"));
    let (text, title) = (wide(why.words()), wide(bevel_core::about::NAME));
    let style = if why.is_question() { MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION } else { MB_OK | MB_ICONINFORMATION };
    // SAFETY: null-terminated strings; no owner window.
    let pressed = unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), style | MB_SETFOREGROUND | MB_TOPMOST) };
    why.is_question() && pressed == IDYES
}

/// Ends this copy's bars that were there before this start and have no window (called only after the
/// person's Yes, with no bar's window on the screen): one stuck in its start or its end holds the
/// place for good. Never one that copies or moves files (`jobs::may_end`).
fn end_windowless() {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject};
    // An install or removal is this same program file at work: nothing is ended while one runs, and
    // none can begin meanwhile.
    let Some(_busy) = crate::install::take_busy() else {
        log("started again: an install or removal of Bevel95 is running; nothing was ended");
        return;
    };
    let Ok(ours) = std::env::current_exe() else { return };
    let name = ours.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let me = std::process::id();
    let my_age = crate::tray_missing::running_ms(me).unwrap_or(0);
    let mut old = Vec::new();
    // SAFETY: a process snapshot walked with a correctly sized entry and closed after use.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            log_win32("started again: CreateToolhelp32Snapshot");
            return;
        }
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let pid = entry.th32ProcessID;
            if pid != me
                && String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase() == name
                && bevel_winkit::on_top::process_path(pid).is_some_and(|p| crate::install::same_file(p.as_ref(), &ours))
                && crate::tray_missing::running_ms(pid).is_some_and(|age| age > my_age)
            {
                old.push(pid);
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    for pid in old {
        let Some(word) = bevel_winkit::jobs::may_end(pid) else {
            log("started again: a bar without a window copies or moves files; it is left to finish");
            continue;
        };
        // SAFETY: a handle opened here and closed; the word is held through the end.
        unsafe {
            let process = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
            if !process.is_null() {
                if TerminateProcess(process, 1) != 0 {
                    WaitForSingleObject(process, 5_000);
                    log("started again: a bar without a window was ended (the person's Yes)");
                } else {
                    log_win32("started again: TerminateProcess");
                }
                CloseHandle(process);
            }
        }
        drop(word);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG, RegisterClassExW, WM_QUIT, WNDCLASSEXW,
    };
    use windows_sys::Win32::Foundation::LPARAM;

    static WM_TEST: Private = Private::new("Bevel95.Test.StartedAgain");

    unsafe extern "system" fn answers(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
        if msg == WM_TEST.id() {
            return HEARD;
        }
        // SAFETY: the standard default.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    /// A stand-in bar on a thread of its own: it answers, does not know the message, or never looks
    /// at its messages (a hung one).
    fn stand_in(class: &'static str, knows: bool, hung: bool) -> usize {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let name = wide(class);
            let info = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: if knows { Some(answers) } else { Some(DefWindowProcW) },
                lpszClassName: name.as_ptr(),
                ..Default::default()
            };
            // SAFETY: a message-only window of this test on this thread; the standard loop.
            unsafe {
                RegisterClassExW(&info);
                let hwnd = CreateWindowExW(0, name.as_ptr(), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(), std::ptr::null_mut(), null());
                tx.send(hwnd as usize).unwrap();
                if hung {
                    std::thread::sleep(Duration::from_secs(3));
                    return;
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 && msg.message != WM_QUIT {
                    DispatchMessageW(&msg);
                }
            }
        });
        rx.recv().unwrap()
    }

    /// The asking never waits longer than it is given, and tells an answer from none.
    #[test]
    fn a_bar_that_does_not_answer_is_noticed_in_time() {
        let ask_of = |w: usize| ask(w as HWND, WM_TEST.id(), Duration::from_millis(400));
        assert_eq!(ask_of(stand_in("Bevel95TestAnswers", true, false)), Asked::Heard);
        assert_eq!(ask_of(stand_in("Bevel95TestOlder", false, false)), Asked::NoAnswer);
        let began = Instant::now();
        assert_eq!(ask_of(stand_in("Bevel95TestHung", true, true)), Asked::NoAnswer);
        assert!(began.elapsed() < Duration::from_secs(2), "bounded");
        assert_eq!(ask_of(0xDEAD_0000), Asked::Gone);
    }

    /// Both ways a held place is met go through `meet`, the bar answers its message, and every way in
    /// the menus to Bevel95 Settings is the one command (they always work the same).
    #[test]
    fn every_second_start_is_met_and_settings_has_one_way_in() {
        let bar = include_str!("bar.rs");
        let run = &bar[bar.find("pub fn run() -> u32 {").unwrap()..bar.find("fn wait_for_explorer_at_exit(").unwrap()];
        assert_eq!(run.matches("crate::started_again::meet(").count(), 1);
        assert!(bar.contains("WM_STARTED_AGAIN.id() => return crate::started_again::asked(bar, wparam),"));
        assert!(bar.contains("fn on_destroy(bar: HWND) {\n    crate::started_again::CLOSING.store(true"), "a closing bar does not answer");
        assert!(bar.contains("BarCommand::Settings => properties_window::open_settings(),"));
        use bevel_core::bar_menu::BarCommand;
        assert!((0..5).any(|i| bevel_core::tray_icon::command_at(i) == Some(BarCommand::Settings)));
        for file in [include_str!("popup.rs"), include_str!("find_window.rs"), include_str!("own_icon.rs")] {
            assert!(!file.contains("open_settings()"), "a menu opens Settings only through the bar's command");
        }
    }
}
