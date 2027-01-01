//! The private, thread-local Windows magnifier used by Aero's background workers.
//! Each process keeps its own filter list. No image is written out or sent between processes.
use std::cell::Cell;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, atomic::AtomicU32};
use std::time::{Duration, Instant};
use bevel_core::fb::{Framebuffer, Rect};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::HRGN;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Magnification::{
    MAGIMAGEHEADER, MW_FILTERMODE_EXCLUDE, MagInitialize, MagSetImageScalingCallback, MagSetWindowFilterList,
    MagSetWindowSource, WC_MAGNIFIER,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, LWA_ALPHA, SetLayeredWindowAttributes,
    WS_CHILD, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};
use crate::util::wide;

/// Windows' magnifier refused (its log line, counted: `crate::log::counted`).
static MAG_FAILURES: AtomicU32 = AtomicU32::new(0);
/// Our other windows left out of what is read: each, and whether it is left out only of the glass of
/// what lies below it (a window with a glass frame, `leave_out_below`) or of every glass (Windows 7's
/// previews and box of hidden icons, which stand over the bar's top rows with their shadow: DWM's
/// glass showed no window above it; a window that holds a secret).
static ALSO_OUT: Mutex<Vec<(usize, bool)>> = Mutex::new(Vec::new());

/// Whose glass is read, for which of our framed windows show in it (`leave_out_below`): DWM's glass
/// showed what lay under the window, never the window or anything above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// The bar's: none of them.
    Bar,
    /// A panel's that stands above them all while it is open (the Start menu, a flyout): every one.
    Panel,
    /// Another window's: those below it on the screen now.
    Window(usize),
}

pub fn host_handle() -> usize { MAGNIFIER.get().host as usize }
pub fn copy_time() -> Duration { COPYING.get() }
pub fn reset_time() { COPYING.set(Duration::ZERO); }

thread_local! {
    /// What the magnifier last showed (its callback runs inside `MagSetWindowSource`, on the
    /// reading thread: the bar's thread and the watcher read at the same time).
    static SHOWN: std::cell::RefCell<Option<Framebuffer>> = const { std::cell::RefCell::new(None) };
    /// The time spent copying the magnifier's pictures (the timings only: `Burst`).
    static COPYING: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}
/// The magnifier's picture, kept as the screen's own pixels: 32-bit, blue first.
unsafe extern "system" fn shown(
    _: HWND,
    src: *mut core::ffi::c_void,
    head: MAGIMAGEHEADER,
    _: *mut core::ffi::c_void,
    _: MAGIMAGEHEADER,
    _: RECT,
    _: RECT,
    _: HRGN,
) -> windows_sys::core::BOOL {
    let (w, h, stride) = (head.width as usize, head.height as usize, head.stride as usize);
    // (A zero stride or size would panic below, inside Windows' call: a panic there aborts the
    // process without giving Windows' taskbar back.)
    if src.is_null() || stride == 0 || w == 0 || h == 0 || stride < 4 * w || head.cbSize < stride * h {
        return 0;
    }
    let began = Instant::now();
    // SAFETY: the magnifier hands `cbSize` bytes of picture at `src` for the call.
    let bytes = unsafe { std::slice::from_raw_parts(src.cast::<u8>(), head.cbSize) };
    let mut fb = Framebuffer::new(w as i32, h as i32, 0);
    // Row by row, each pixel its blue, green and red, opaque (a plain copy: 2026-12-15, a pixel
    // at a time it took a fifth of each read's processor time at size 4).
    for (line, row) in fb.pixels.chunks_exact_mut(w).zip(bytes.chunks_exact(stride)) {
        for (o, p) in line.iter_mut().zip(row.as_chunks::<4>().0) {
            *o = 0xFF00_0000 | u32::from_le_bytes(*p);
        }
    }
    SHOWN.set(Some(fb));
    COPYING.set(COPYING.get() + began.elapsed());
    1
}

/// One magnifier, made for the one size it reads and the one list of windows it leaves out (`list`:
/// that list's fingerprint), and never changed in either; and the read it last served. (A magnifier
/// that has read takes a new list only about 100 ms later: one is made for each list instead, so
/// none ever shows a window it should leave out.)
#[derive(Clone, Copy)]
struct Reader {
    mag: HWND,
    list: u64,
    size: (i32, i32),
    used: u32,
    at: Option<Instant>,
}

const NO_READER: Reader = Reader { mag: null_mut(), list: 0, size: (0, 0), used: 0, at: None };
/// A magnifier not used for this long goes when another is made (a closed menu's, whose list names
/// windows gone by now, is never read again and holds a picture of its whole place; a window at rest has
/// its strips looked at far more often).
const UNUSED: Duration = Duration::from_secs(30);

/// The magnifiers' host window (never shown) and one magnifier for each size read lately (the
/// bar's, the previews', a flyout's): making one costs about 90 ms, a read at its size about 5.
/// Twenty-four sizes since 2027-01-01 (sixteen and three before), each made only when first read: the
/// bar's, an open panel's whole place and its band, and for each window with a glass frame its whole
/// place and its strips' three sizes, read in turn (the bar's `glass_still`): five such windows
/// open together make 23. A size put out by another would be made again at every read.
#[derive(Clone, Copy)]
struct Mag {
    host: HWND,
    readers: [Reader; READERS],
    reads: u32,
}

const READERS: usize = 24;

thread_local! {
    /// Each thread's magnifiers (the bar's thread's, the watcher's); null until made.
    static MAGNIFIER: Cell<Mag> = const { Cell::new(Mag { host: null_mut(), readers: [NO_READER; READERS], reads: 0 }) };
}

fn also_out() -> std::sync::MutexGuard<'static, Vec<(usize, bool)>> {
    ALSO_OUT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Leaves `hwnd` out of every glass read from now on, as the bar is.
pub fn leave_out(hwnd: HWND) {
    let mut out = also_out();
    out.retain(|w| w.0 != hwnd as usize);
    out.push((hwnd as usize, false));
}

/// Leaves `hwnd`, a window with a glass frame, out of its own glass and of what lies below it; the
/// glass of a window above it shows it (`Whose`). One already left out of every glass stays so.
pub fn leave_out_below(hwnd: HWND) {
    let mut out = also_out();
    if !out.iter().any(|w| w.0 == hwnd as usize) {
        out.push((hwnd as usize, true));
    }
}

/// Takes `hwnd` off the windows left out (before it is destroyed: the magnifier refuses a list
/// that names a window gone).
pub fn let_in(hwnd: HWND) {
    also_out().retain(|w| w.0 != hwnd as usize);
}

/// The bar and the windows left out with it of the glass of `whose`.
fn left_out(bar: HWND, whose: Whose) -> Vec<HWND> {
    let out = also_out().clone();
    let mut out = out_for(&out, whose, windows_below);
    out.sort_unstable(); // (one list, one fingerprint)
    std::iter::once(bar).chain(out.into_iter().map(|w| w as HWND)).collect()
}

/// `left_out`'s rule: of the windows `out` those not seen in the glass of `whose`; `below` names which
/// of some windows lie below another (asked only when there is one to ask about).
fn out_for(out: &[(usize, bool)], whose: Whose, below: impl FnOnce(usize, &[usize]) -> Vec<usize>) -> Vec<usize> {
    let framed: Vec<usize> = out.iter().filter(|w| w.1 && whose != Whose::Window(w.0)).map(|w| w.0).collect();
    let seen = match whose {
        Whose::Panel => framed,
        Whose::Window(w) if !framed.is_empty() => below(w, &framed),
        _ => Vec::new(),
    };
    out.iter().map(|w| w.0).filter(|w| !seen.contains(w)).collect()
}

/// Which of the windows `of` lie below `hwnd` on the screen now.
fn windows_below(hwnd: usize, of: &[usize]) -> Vec<usize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GW_HWNDNEXT, GetWindow};
    let (mut found, mut at) = (Vec::new(), hwnd as HWND);
    // (a limit: windows changing places during the walk could make it go round)
    for _ in 0..5_000 {
        // SAFETY: a plain query about a window that may be gone (then it answers null).
        at = unsafe { GetWindow(at, GW_HWNDNEXT) };
        if at.is_null() || found.len() == of.len() {
            break;
        }
        if of.contains(&(at as usize)) && !found.contains(&(at as usize)) {
            found.push(at as usize);
        }
    }
    found
}

/// The fingerprint of a list of windows left out (`Reader::list`).
fn fingerprint(out: &[HWND]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    out.hash(&mut h);
    h.finish()
}
/// `screen` with other windows left out, read by a magnifier made for it: one that has read takes
/// a new list of windows only later (100 ms later it had, at once it had not: 2026-12-10, Windows
/// 11), so it read them still there.
pub fn read_without(bar: HWND, r: Rect, out: &[usize]) -> Option<Framebuffer> {
    let host = MAGNIFIER.get().host;
    if host.is_null() || r.w <= 0 || r.h <= 0 {
        return None;
    }
    let mut left_out: Vec<HWND> = left_out(bar, Whose::Bar).into_iter().chain(out.iter().map(|&w| w as HWND)).collect();
    // SAFETY: our own magnifier, made, given its list and read once, then destroyed; `left_out` holds
    // that many windows; its picture comes back through `shown`, within the call.
    unsafe {
        let mag = CreateWindowExW(0, WC_MAGNIFIER, null(), WS_CHILD | WS_VISIBLE, 0, 0, r.w, r.h, host, null_mut(), GetModuleHandleW(null()), null());
        if mag.is_null() {
            return None;
        }
        let read = MagSetImageScalingCallback(mag, Some(shown)) != 0
            && MagSetWindowFilterList(mag, MW_FILTERMODE_EXCLUDE, left_out.len() as i32, left_out.as_mut_ptr()) != 0
            && MagSetWindowSource(mag, RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }) != 0;
        DestroyWindow(mag);
        let fb = SHOWN.take();
        fb.filter(|f| read && f.width == r.w && f.height == r.h)
    }
}
/// Reads the screen behind `bar` at `r` (on the glass's thread) for the glass of `whose`. Nothing is
/// read for an empty `r`.
pub fn read_behind(bar: HWND, r: Rect, whose: Whose) -> Option<Framebuffer> {
    if r.w <= 0 || r.h <= 0 {
        return None;
    }
    let mut out = left_out(bar, whose);
    let list = fingerprint(&out);
    let mut m = MAGNIFIER.get();
    // SAFETY: plain calls; the class names are valid null-terminated strings, the windows are ours.
    let k = unsafe {
        let module = GetModuleHandleW(null());
        if m.host.is_null() {
            let stat = wide("Static");
            if MagInitialize() != 0 {
                m.host = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW,
                    stat.as_ptr(),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    module,
                    null(),
                );
            }
            if m.host.is_null() {
                crate::log::counted(&MAG_FAILURES, "Aero: Windows' magnifier could not be made; using a solid fallback");
                return None;
            }
            SetLayeredWindowAttributes(m.host, 0, 255, LWA_ALPHA);
        }
        // A magnifier whose window changes size after it read once fails inside Windows (an access
        // violation in magnification.dll, 2026-12-09: the bar's read, then a preview's): one is
        // made for each size read instead, in place of the one read least lately.
        m.reads = m.reads.wrapping_add(1);
        let k = match m.readers.iter().position(|x| !x.mag.is_null() && x.size == (r.w, r.h) && x.list == list) {
            Some(k) => k,
            None => {
                for x in &mut m.readers {
                    if !x.mag.is_null() && x.at.is_none_or(|t| t.elapsed() > UNUSED) {
                        DestroyWindow(x.mag);
                        *x = NO_READER;
                    }
                }
                let k = (0..m.readers.len()).min_by_key(|&k| if m.readers[k].mag.is_null() { 0 } else { m.readers[k].used }).unwrap_or(0);
                if !m.readers[k].mag.is_null() {
                    DestroyWindow(m.readers[k].mag);
                }
                let mag = CreateWindowExW(0, WC_MAGNIFIER, null(), WS_CHILD | WS_VISIBLE, 0, 0, r.w, r.h, m.host, null_mut(), module, null());
                if mag.is_null() || MagSetImageScalingCallback(mag, Some(shown)) == 0 {
                    crate::log::counted(&MAG_FAILURES, "Aero: Windows' magnifier could not be made; using a solid fallback");
                    if !mag.is_null() {
                        DestroyWindow(mag);
                    }
                    m.readers[k] = NO_READER;
                    MAGNIFIER.set(m);
                    return None;
                }
                if MagSetWindowFilterList(mag, MW_FILTERMODE_EXCLUDE, out.len() as i32, out.as_mut_ptr()) == 0 {
                    crate::log::counted(&MAG_FAILURES, "Aero: the magnifier would not leave the bar out");
                    DestroyWindow(mag);
                    m.readers[k] = NO_READER;
                    MAGNIFIER.set(m);
                    return None;
                }
                m.readers[k] = Reader { mag, list, size: (r.w, r.h), used: 0, at: None };
                k
            }
        };
        (m.readers[k].used, m.readers[k].at) = (m.reads, Some(Instant::now()));
        k
    };
    let mag = m.readers[k].mag;
    MAGNIFIER.set(m);
    let source = RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
    // SAFETY: `mag` is our magnifier; its picture comes back through `shown`, within the call.
    let read = unsafe { MagSetWindowSource(mag, source) != 0 };
    let fb = SHOWN.take();
    fb.filter(|f| read && f.width == r.w && f.height == r.h)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window above another shows it in its glass, never itself nor what stands above it (a question
    /// over Bevel95 Settings, 2027-01-01: before, each left the other out and showed a hole); the bar's
    /// glass shows none, an open panel's all; a window left out of everything (a flyout, the Wi-Fi key's) is in no glass.
    #[test]
    fn a_windows_glass_shows_what_lies_below_it_and_never_itself() {
        // From the top: a question, Settings, Run; a flyout and a secret stand out of every glass.
        let order = [30usize, 20, 10];
        let (flyout, secret) = (1usize, 2usize);
        let out: Vec<(usize, bool)> = vec![(flyout, false), (10, true), (20, true), (30, true), (secret, false)];
        let below = |w: usize, of: &[usize]| -> Vec<usize> {
            let at = order.iter().position(|&x| x == w).map_or(order.len(), |k| k + 1);
            order[at..].iter().copied().filter(|x| of.contains(x)).collect()
        };
        assert_eq!(out_for(&out, Whose::Window(30), below), [flyout, 30, secret], "the question: itself out, the two under it seen");
        assert_eq!(out_for(&out, Whose::Window(20), below), [flyout, 20, 30, secret]);
        assert_eq!(out_for(&out, Whose::Window(10), below), [flyout, 10, 20, 30, secret]);
        assert_eq!(out_for(&out, Whose::Window(secret), below), [flyout, 10, 20, 30, secret], "not among them here: nothing below it");
        assert_eq!(out_for(&out, Whose::Panel, below), [flyout, secret]);
        assert_eq!(out_for(&out, Whose::Bar, below), [flyout, 10, 20, 30, secret]);
        // Nobody to ask about: the windows are not walked.
        assert_eq!(out_for(&[(30, true)], Whose::Window(30), |_, _| panic!("walked for nothing")), [30]);
    }

    /// A window left out of every glass is not let back into one by its frame's glass being read.
    #[test]
    fn a_secret_window_stays_out_of_every_glass() {
        let (w, at) = (0x7EED_0001usize, |w: usize| also_out().iter().find(|x| x.0 == w).copied());
        leave_out(w as HWND);
        leave_out_below(w as HWND);
        assert_eq!(at(w), Some((w, false)));
        let_in(w as HWND);
        leave_out_below(w as HWND);
        assert_eq!(at(w), Some((w, true)));
        leave_out(w as HWND);
        assert_eq!(at(w), Some((w, false)));
        let_in(w as HWND);
        assert_eq!(at(w), None);
    }
}
