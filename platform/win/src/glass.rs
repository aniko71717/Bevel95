//! Aero's glass behind the bar (the 7 style's Aero look): the screen behind the bar, blurred and
//! coloured as Windows 7's DWM did (`bevel_core::seven::glass`), its reflection over it.
//!
//! The screen is read through Windows' magnifier with the bar left out of the magnifier's own
//! picture (`MagSetWindowFilterList`): the bar stays in screen captures, where it must, for a
//! screen that reaches its person through one (a remote desktop's stream, a virtual machine's
//! window); kept out of them the bar vanished there (2026-12-08).
//!
//! Nothing here runs unless Aero's glass is drawn: the thread starts at the first glass asked for,
//! and the window-event hooks are set only while the bar is drawn with clear glass (`unwatch`
//! takes them off). The glass is read on its own thread (`serve`): a read at the bar's size takes
//! about 13 ms (2,580×47, 2026-12-10: mostly waiting, 1 to 4 ms of processor) and its blur 3 to 4
//! ms more. The bar's thread never waits on a read: `glass_for` hands back the glass last made (or
//! one colour) and the bar is painted again when the new one is ready. The thread reads only on an
//! event (a window moved, showed, hid or came to the front; the bar's place or colour changed),
//! then at a 60 Hz screen's pace until the screen behind stays still, and never while the bar is
//! hidden, auto-hidden or behind a fullscreen program (`may_read`). Once started the thread stays,
//! asleep on its queue: Windows' magnifier serves only the first thread that used it.
//! Above size 2 under the 7 style the bar (and Windows 7's menus and flyouts) is a 1x picture
//! enlarged: its glass is the screen read as always, reduced to those 1x pixels, blurred and
//! coloured as at 100% and enlarged with the rest (`glass::glass_enlarged`): the blur's work does
//! not grow with the factor, only the read does.
//! shortcut: Bevel95's own windows by the bar (a tooltip, the Start menu) are blurred into its top
//! rows, where Windows 7 left windows above the bar out; upgrade by leaving them out too.

use std::cell::Cell;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock, mpsc};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use bevel_core::fb::{Framebuffer, Rect};
use bevel_core::scale::Scale;
use bevel_core::seven::glass::{self, Colorization};
use windows_sys::Win32::Foundation::{HWND, RECT, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{GetCurrentThreadId, INFINITE};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
#[cfg(test)]
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
pub use bevel_winkit::magnifier::{leave_out, leave_out_below};
use bevel_winkit::magnifier::{self, Whose, read_behind, read_without};

use crate::glass_still::{self, For, Found};
#[cfg(test)]
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_POPUP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, DispatchMessageW, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, OBJID_WINDOW,
    PM_NOREMOVE, PM_REMOVE, PostMessageW, PostThreadMessageW, QS_ALLINPUT, WINEVENT_OUTOFCONTEXT, WM_NULL,
    WINEVENT_SKIPOWNPROCESS, IsWindowVisible, PeekMessageW,
};

use crate::log::log;
#[cfg(test)]
use crate::util::wide;

/// What the bar's glass is made for: the bar window, its place and monitor (screen pixels), the
/// colour, and the factor the bar's 1x picture is enlarged by (`App::bar_scale`: 1 but above size 2
/// under the 7 style, where the glass is made at the bar's 1x pixels: `glass::glass_enlarged`).
#[derive(Clone, Copy, PartialEq)]
struct Watch {
    hwnd: usize,
    bar: Rect,
    monitor: Rect,
    color: Colorization,
    factor: Scale,
}

/// The bar's glass last made, and what it was made for.
struct Made {
    watch: Watch,
    glass: Framebuffer,
}

/// What the glass's thread keeps of the glass it made last: what it was made for and blurred from
/// (the screen around the bar, the bar left out, as read at 1x, or reduced to the bar's 1x pixels:
/// `glass::reduced`; an equal one makes the same glass), the glass before its reflection, and the
/// glass. The next is made again only where what it is blurred from changed (`glass::glass_again`).
struct Kept {
    watch: Watch,
    seen: Framebuffer,
    bare: Framebuffer,
    glass: Framebuffer,
}

/// The glass the watcher keeps (None: the bar has no clear glass, and nothing is read).
static WATCH: Mutex<Option<Watch>> = Mutex::new(None);
static MADE: Mutex<Option<Made>> = Mutex::new(None);
/// Whether the bar shows whole and in front (not hidden, auto-hidden or behind a fullscreen
/// program: `may_read`); the thread reads only then.
static MAY_READ: AtomicBool = AtomicBool::new(true);
/// The thread's last read of the bar's glass failed: the bar is drawn as Basic.
static FAILED: AtomicBool = AtomicBool::new(false);
/// Windows refused the window-event hooks (its log line, counted).
static HOOK_FAILURES: AtomicU32 = AtomicU32::new(0);

fn rect(r: &RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// The screen the blur reads around `bar`, kept on `monitor` (Windows repeats the edge pixels).
fn reach(bar: Rect, monitor: Rect) -> Rect {
    reach_by(bar, monitor, Scale::ONE)
}

/// `reach` for a picture enlarged by `factor`: the blur's reach of its 1x pixels, on the screen.
fn reach_by(bar: Rect, monitor: Rect, factor: Scale) -> Rect {
    let (rx, ry) = glass::reach_on_screen(factor);
    let (x, y) = ((bar.x - rx).max(monitor.x), (bar.y - ry).max(monitor.y));
    let (right, bottom) = ((bar.right() + rx).min(monitor.right()), (bar.bottom() + ry).min(monitor.bottom()));
    Rect::new(x, y, right - x, bottom - y)
}

/// The size, in its 1x pixels, of a picture covering `r` on the screen enlarged by `factor`.
fn small_size(r: Rect, factor: Scale) -> (i32, i32) {
    (factor.old_cover(r.w.max(0)), factor.old_cover(r.h.max(0)))
}

/// The glass of `r` (screen pixels) from the screen `around` read at `at` (`reach_by`), at the 1x
/// pixels of a picture enlarged by `factor` (at 1x the screen's own), without the reflection.
fn glass_of(around: &Framebuffer, at: Rect, r: Rect, factor: Scale, color: &Colorization) -> Framebuffer {
    let (w, h) = small_size(r, factor);
    glass::glass_enlarged(around, (r.x - at.x, r.y - at.y), w, h, factor, color)
}

/// The glass's thread's own counts for one burst of reads (BEVEL95_TIMINGS=1 only), logged when
/// the burst ends: what each read and each new glass cost, and the thread's processor time.
#[derive(Default)]
struct Burst {
    reads: u32,
    made: u32,
    read: Duration,
    glass: Duration,
    reflect: Duration,
    pixels: u64,
    began: Option<(Instant, u64)>,
}

/// This thread's processor time so far, in microseconds.
fn thread_cpu_us() -> u64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadTimes};
    let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: the calling thread's own pseudo-handle, four times written by the call.
    if unsafe { GetThreadTimes(GetCurrentThread(), &mut a, &mut b, &mut k, &mut u) } == 0 {
        return 0;
    }
    let t = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime)) / 10;
    t(k) + t(u)
}

impl Burst {
    fn read(&mut self, took: Duration, pixels: u64) {
        if self.began.is_none() {
            self.began = Some((Instant::now() - took, thread_cpu_us()));
        }
        self.reads += 1;
        self.read += took;
        self.pixels = pixels;
    }

    /// The burst ended: its line, and counts from zero.
    fn end(&mut self) {
        if let Some((at, cpu)) = self.began.take() {
            let each = |d: Duration, n: u32| d.as_secs_f64() * 1000.0 / f64::from(n.max(1));
            let (reads, made, pixels) = (self.reads, self.made, self.pixels);
            let burst_ms = at.elapsed().as_millis();
            let (read_ms, copy_ms) = (each(self.read, reads), each(magnifier::copy_time(), reads));
            let (glass_ms, reflect_ms) = (each(self.glass, made), each(self.reflect, made));
            let cpu_ms = thread_cpu_us().saturating_sub(cpu) / 1000;
            log(&format!(
                "Aero timings: {reads} reads, {made} new glasses in {burst_ms} ms; each read {read_ms:.2} ms ({pixels} px; the picture copied {copy_ms:.2} ms); each new glass {glass_ms:.2} ms, its reflection {reflect_ms:.2} ms; the glass's thread used {cpu_ms} ms of processor"
            ));
        }
        magnifier::reset_time();
        *self = Burst::default();
    }
}

/// The screen's `r` as it shows, but for the bar, our windows left out (`leave_out`) and the
/// windows `out`: Aero Peek's pictures (`peek.rs`). On the glass's thread only (`later`): the
/// bar's thread never waits on a read. None: it could not be read.
pub fn screen(r: Rect, out: &[usize]) -> Option<Framebuffer> {
    let bar = crate::bar::BAR_HWND.load(Ordering::SeqCst) as HWND;
    if !ON_GLASS.get() {
        return None;
    }
    if out.is_empty() {
        return read_behind(bar, r, Whose::Bar);
    }
    read_without(bar, r, out)
}

/// The screen's `r` without the window `bar`, read through Windows' magnifier on the glass's
/// thread, waiting for it (the tests only: the bar's thread never waits). None: the magnifier
/// could not be made or read (logged).
#[cfg(test)]
fn behind(bar: HWND, r: Rect) -> Option<Framebuffer> {
    let bar = bar as usize;
    on_glass(move || read_behind(bar as HWND, r, Whose::Bar)).flatten()
}

/// A read for the glass's thread; it sends its own answer back.
type Job = Box<dyn FnOnce() + Send>;

static JOBS: OnceLock<mpsc::Sender<Job>> = OnceLock::new();

thread_local! {
    /// True on the glass's thread.
    static ON_GLASS: Cell<bool> = const { Cell::new(false) };
}

/// Runs `job` on the glass's thread, where every magnifier is: Windows' magnifier serves only the
/// first thread that used it (on a second, `MagSetImageScalingCallback` fails: 2026-12-10,
/// Windows 11; the bar's glass then never changed). None: the thread could not start or answer.
#[cfg(test)]
fn on_glass<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    if ON_GLASS.get() {
        return Some(job());
    }
    let (tx, rx) = mpsc::channel();
    send(Box::new(move || {
        let _ = tx.send(job());
    }))?;
    rx.recv_timeout(Duration::from_secs(2)).ok()
}

/// The glass's thread's id once it has its message queue (0 before): a job sent is followed by a
/// message to it, so its wait (`serve`, which also answers its windows' messages) ends at once.
static GLASS_THREAD: AtomicU32 = AtomicU32::new(0);

/// Hands `job` to the glass's thread (starting it the first time) and wakes it. None: the thread
/// is gone.
fn send(job: Job) -> Option<()> {
    JOBS.get_or_init(start).send(job).ok()?;
    let id = GLASS_THREAD.load(Ordering::SeqCst);
    if id != 0 {
        // SAFETY: a plain message to the glass's thread, which only wakes it (WM_NULL).
        unsafe { PostThreadMessageW(id, WM_NULL, 0, 0) };
    }
    Some(())
}

/// The glass's thread: the reads asked of it, and the bar's glass kept (`serve`).
fn start() -> mpsc::Sender<Job> {
    let (tx, rx) = mpsc::channel();
    if let Err(e) = bevel_winkit::worker::spawn("glass", move || serve(&rx)) {
        log(&format!("Aero: the glass's thread could not start ({e}); the bar is drawn as Basic"));
    }
    tx
}

/// Has `job` run on the glass's thread, without waiting for it.
pub fn later(job: impl FnOnce() + Send + 'static) {
    let _ = send(Box::new(job));
}

/// The glass behind the bar window `hwnd` at `bar` on `monitor` (screen pixels), as the glass's
/// thread last made it, at the bar's 1x pixels when its picture is enlarged by `factor` (above size
/// 2 under the 7 style; else the screen's own); with Enable transparency cleared (`clear` false)
/// one opaque colour, nothing read. Never waits: while a new glass is read, the last one made (at
/// the bar's size) or the opaque colour stands in, and the bar is painted again once it is ready.
/// None: the screen could not be read, and the bar is drawn as Basic.
pub fn glass_for(hwnd: HWND, bar: &RECT, monitor: &RECT, color: Colorization, clear: bool, factor: Scale) -> Option<Framebuffer> {
    let watch = Watch { hwnd: hwnd as usize, bar: rect(bar), monitor: rect(monitor), color, factor };
    let size = small_size(watch.bar, factor);
    let opaque = || {
        let mut g = Framebuffer::new(size.0, size.1, color.opaque());
        reflect(&mut g, &watch);
        g
    };
    if !clear {
        unwatch();
        return Some(opaque());
    }
    // Windows are heard only while the glass may be read (`may_read`).
    if MAY_READ.load(Ordering::SeqCst) {
        hook();
    }
    let changed = WATCH.lock().unwrap_or_else(|e| e.into_inner()).replace(watch) != Some(watch);
    let last = {
        let made = MADE.lock().unwrap_or_else(|e| e.into_inner());
        if made.is_some() {
            took();
        }
        if let Some(m) = made.as_ref().filter(|m| m.watch == watch && !changed) {
            return Some(m.glass.clone());
        }
        made.as_ref().filter(|m| (m.glass.width, m.glass.height) == size).map(|m| m.glass.clone())
    };
    if changed {
        wake();
    }
    if FAILED.load(Ordering::SeqCst) {
        return None;
    }
    Some(last.unwrap_or_else(opaque))
}

/// The bar painted with the glass last made: the glass's thread, if it waits for that, is woken.
fn took() {
    if !TAKEN.swap(true, Ordering::SeqCst) {
        let id = GLASS_THREAD.load(Ordering::SeqCst);
        if id != 0 {
            // SAFETY: a plain message to the glass's thread, which only wakes it (WM_NULL).
            unsafe { PostThreadMessageW(id, WM_NULL, 0, 0) };
        }
    }
}

/// Whether the glass may be read: the bar shows whole and in front (the bar's tick says so; on the
/// bar's thread). While it may not (auto-hidden, behind a fullscreen program, hidden) no window is
/// heard either; back in front, the hooks return and it is read again.
pub fn may_read(yes: bool) {
    let was = MAY_READ.swap(yes, Ordering::SeqCst);
    if !yes {
        if was {
            unhook();
        }
        return;
    }
    if !was && WATCH.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
        hook();
        wake();
    }
}

/// Stops the glass being read and the windows being heard (the bar is no longer drawn with clear
/// glass). Called on the bar's thread.
pub fn unwatch() {
    *WATCH.lock().unwrap_or_else(|e| e.into_inner()) = None;
    unhook();
}

/// The bar's thread's window-event hooks taken off.
fn unhook() {
    HOOKS.with_borrow_mut(|hooks| {
        for h in hooks.drain(..) {
            // SAFETY: a hook this thread set.
            unsafe { UnhookWinEvent(h) };
        }
    });
}

/// DWM's reflection over the glass, stretched over the bar's screen (at the bar's 1x pixels, the
/// screen counted in them, when its picture is enlarged).
fn reflect(g: &mut Framebuffer, w: &Watch) {
    let f = w.factor;
    glass::reflect(g, f.old(w.bar.x - w.monitor.x), f.old(w.bar.y - w.monitor.y), f.old_cover(w.monitor.w), f.old_cover(w.monitor.h));
}

/// What the bar's glass is blurred from, out of the screen `around` it read at `at`: the reduction
/// to the bar's 1x pixels (None at 1x: `around` itself). On the glass's thread.
fn seen_of(w: &Watch, around: &Framebuffer, at: Rect) -> Option<Framebuffer> {
    let (sw, sh) = small_size(w.bar, w.factor);
    glass::reduced(around, (w.bar.x - at.x, w.bar.y - at.y), sw, sh, w.factor)
}

/// The bar's glass from what it is blurred from (`seen`: `seen_of`, or `around` at 1x read at
/// `at`), before and after its reflection; made again only where `seen` changed since `before`.
fn make_from(w: &Watch, seen: &Framebuffer, reduced: bool, at: Rect, before: Option<&Kept>, burst: Option<&mut Burst>) -> (Framebuffer, Framebuffer) {
    let (sw, sh) = small_size(w.bar, w.factor);
    let (x0, y0) = if reduced { (glass::REACH_X, glass::REACH_Y) } else { (w.bar.x - at.x, w.bar.y - at.y) };
    let t = Instant::now();
    let (bare, cols) = match before.filter(|k| k.watch == *w) {
        Some(k) => glass::glass_again(&k.bare, &k.seen, seen, x0, y0, sw, sh, &w.color),
        None => (glass::glass(seen, x0, y0, sw, sh, &w.color), Some((0, sw))),
    };
    let t2 = Instant::now();
    let g = match (cols, before) {
        (Some((g0, g1)), Some(k)) if (g0, g1) != (0, sw) && k.watch == *w => {
            // Only the columns made again get their reflection: laid on them alone, at their place.
            let mut g = k.glass.clone();
            let (bw, cw) = (bare.width as usize, (g1 - g0) as usize);
            let mut strip = Framebuffer::new(g1 - g0, bare.height, 0);
            for (line, row) in strip.pixels.chunks_exact_mut(cw).zip(bare.pixels.chunks_exact(bw)) {
                line.copy_from_slice(&row[g0 as usize..g1 as usize]);
            }
            let f = w.factor;
            glass::reflect(&mut strip, f.old(w.bar.x - w.monitor.x) + g0, f.old(w.bar.y - w.monitor.y), f.old_cover(w.monitor.w), f.old_cover(w.monitor.h));
            for (line, row) in g.pixels.chunks_exact_mut(bw).zip(strip.pixels.chunks_exact(cw)) {
                line[g0 as usize..g1 as usize].copy_from_slice(row);
            }
            g
        }
        (None, Some(k)) if k.watch == *w => k.glass.clone(),
        _ => {
            let mut g = bare.clone();
            reflect(&mut g, w);
            g
        }
    };
    if let Some(b) = burst {
        (b.made, b.glass, b.reflect) = (b.made + 1, b.glass + (t2 - t), b.reflect + t2.elapsed());
    }
    (bare, g)
}

thread_local! {
    /// The bar's thread's window-event hooks, while the bar has clear glass.
    static HOOKS: std::cell::RefCell<Vec<HWINEVENTHOOK>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Hears windows move, show, hide or come to the front (each such event has the glass read), on
/// the bar's thread, which pumps messages; once, until `unwatch`. The glass's own thread starts with
/// the first read asked of it. A read that sees a window opened over the bar (a preview, a flyout)
/// is made with a magnifier of its own list of windows left out (`magnifier::Reader`): one that has
/// read takes a new list only about 100 ms later (2026-12-10, Windows 11).
fn hook() {
    HOOKS.with_borrow_mut(|hooks| {
        if !hooks.is_empty() {
            return;
        }
        for (first, last) in [(EVENT_OBJECT_SHOW, EVENT_OBJECT_LOCATIONCHANGE), (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND)] {
            // SAFETY: a hook of this thread, which pumps messages; `moved` only notes the time.
            let h = unsafe { SetWinEventHook(first, last, null_mut(), Some(moved), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
            if h.is_null() {
                // (Tried again at the next paint: the line is counted, not written each time.)
                bevel_winkit::log::counted(&HOOK_FAILURES, "Aero: the glass could not hear windows move; it is read only when the bar changes");
            } else {
                hooks.push(h);
            }
        }
    });
}

/// Has the glass's thread read the bar's glass soon (starting the thread the first time).
fn wake() {
    let first = {
        let mut at = MOVED.lock().unwrap_or_else(|e| e.into_inner());
        let first = at.is_none();
        at.get_or_insert_with(Instant::now);
        first
    };
    if first {
        later(|| {});
    }
}

thread_local! {
    /// What else is told when a window moves, shows, hides or comes to the front (`follow`).
    static FOLLOWERS: std::cell::RefCell<Vec<fn()>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Has `f` called (on the bar's thread) at each window event the bar's glass hears: a window of
/// Bevel95's with glass of its own reads it again then (`read_later`). Only while the bar has
/// clear glass, as the hooks are.
pub fn follow(f: fn()) {
    FOLLOWERS.with_borrow_mut(|all| {
        if !all.contains(&f) {
            all.push(f);
        }
    });
}

/// Reads the screen round `r` on `monitor` (screen pixels) for the glass of our window `of` (the bar
/// `bar`, the windows `leave_out` was given, `of` itself and our framed windows above it unseen) on the
/// glass's thread, never waiting for it: `done` gets it there with where it lies (None: it could not be
/// read). Such reads, whichever window's, come at most every `gap_ms` (the glass's thread waits the rest
/// of it first).
pub fn read_later(bar: HWND, of: usize, r: Rect, monitor: &RECT, gap_ms: u64, done: impl FnOnce(Option<(Framebuffer, Rect)>) + Send + 'static) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let (bar, monitor) = (bar as usize, rect(monitor));
    later(move || {
        let since = LAST.lock().unwrap_or_else(|e| e.into_inner()).map(|t| t.elapsed());
        if let Some(rest) = since.and_then(|s| Duration::from_millis(gap_ms).checked_sub(s)) {
            std::thread::sleep(rest);
        }
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        let at = reach(r, monitor);
        done(read_behind(bar as HWND, at, Whose::Window(of)).map(|fb| (fb, at)));
    });
}

/// Whether the glass may be read now (`may_read`): for the other windows with glass of their own.
pub fn reading_allowed() -> bool {
    MAY_READ.load(Ordering::SeqCst)
}

/// When a window first moved since the glass's thread last looked.
static MOVED: Mutex<Option<Instant>> = Mutex::new(None);

unsafe extern "system" fn moved(_: HWINEVENTHOOK, _: u32, _: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW || child != CHILDID_SELF as i32 || WATCH.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
        return;
    }
    FOLLOWERS.with_borrow(|f| f.iter().for_each(|f| f()));
    if MAY_READ.load(Ordering::SeqCst) {
        wake();
    }
}

/// The bar has painted with the glass last made (`glass_for` handed it out), or no glass was made
/// yet: the glass's thread makes the next one only then (or `TAKE_LIMIT` after: a bar that does
/// not paint, hidden, never holds it up). One glass in flight, the newest read wins.
static TAKEN: AtomicBool = AtomicBool::new(true);
const TAKE_LIMIT: Duration = Duration::from_millis(100);

/// A 60 Hz screen's frame: the glass is read at most this often.
const FRAME: Duration = Duration::from_micros(16_667);
/// The longest wait between two reads while the screen behind stays still.
const STILL_GAP: Duration = Duration::from_millis(133);

/// When the glass's thread reads next: one frame after the last read once a window moved since,
/// else `gap` after it (a still read); and not before the bar took the last glass (`TAKEN`), or
/// `TAKE_LIMIT` after it was made.
fn next_read(last: Instant, moved: bool, gap: Duration, made_at: Option<Instant>, taken: bool) -> Instant {
    let due = last + if moved { FRAME } else { gap };
    match made_at {
        Some(at) if !taken => due.max(at + TAKE_LIMIT),
        _ => due,
    }
}

/// The wait after a read: a read that found the screen behind unchanged waits twice as long for
/// the next still read (up to `STILL_GAP`); a change brings back a frame's pace.
fn gap_after(gap: Duration, changed: bool) -> Duration {
    if changed { FRAME } else { (gap * 2).min(STILL_GAP) }
}

/// The glass's thread: the jobs asked of it, and the bar's glass read after each event (`wake`),
/// at most every 16.7 ms (a 60 Hz screen's frame); while nothing moves, `STILL_READS` more reads
/// each twice as far apart (`gap_after`: what changes behind the bar without a window event, a
/// window's own repaint, is still seen; 2026-12-15: before, 30 reads at every frame, half of them
/// finding nothing new while a window moved); then it sleeps until the next event. Each change is
/// made into glass and the bar painted; the next glass waits for that paint (`TAKEN`).
fn serve(jobs: &mpsc::Receiver<Job>) {
    const STILL_READS: u32 = 8;
    ON_GLASS.set(true);
    // The thread's message queue made now, then its id told: a job sent from here on wakes it.
    let mut msg = MSG::default();
    // SAFETY: a plain look at this thread's own (empty) queue; it makes the queue.
    unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE) };
    // SAFETY: a plain query.
    GLASS_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
    let (mut left, mut since) = (0, None);
    // The panels that stand still over the screen (`glass_still`): looked behind between the bar's reads.
    let mut still = glass_still::Watching::default();
    let (mut last, mut moved, mut gap, mut made_at) = (Instant::now() - FRAME, false, FRAME, None::<Instant>);
    let mut kept: Option<Kept> = None;
    let (mut reads, mut steps) = (crate::frame::Times::new("Aero: the glass's reads"), crate::frame::Times::new("Aero: the glass's steps (read, blur)"));
    let mut lag = crate::frame::Times::new("Aero: from a window's move to the bar's glass made");
    let timing = bevel_winkit::perf::enabled();
    let mut burst = Burst::default();
    loop {
        // The thread's own windows (the magnifiers' host) answer the messages sent them.
        let mut msg = MSG::default();
        // SAFETY: a plain message pump of this thread.
        while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            unsafe { DispatchMessageW(&msg) };
        }
        if let Some(at) = MOVED.lock().unwrap_or_else(|e| e.into_inner()).take() {
            (left, moved, since) = (STILL_READS, true, since.or(Some(at)));
            still.stirred();
        }
        still.follow();
        let next = next_read(last, moved, gap, made_at, TAKEN.load(Ordering::SeqCst));
        match jobs.try_recv() {
            Ok(job) => {
                job();
                continue;
            }
            Err(mpsc::TryRecvError::Disconnected) => return,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        // A panel's look, where the bar's own read is not due (or the panel has waited long enough).
        let panel_due = still.next_due();
        let now = Instant::now();
        if panel_due.is_some_and(|d| d <= now && (left == 0 || now < next || d + PANEL_PATIENCE <= now)) {
            look_behind_a_panel(&mut still);
            continue;
        }
        // Nothing to do now: asleep until a job (each sent with a message: `send`), a message to
        // the thread's windows, or the next read's time. Never asleep without answering messages:
        // the magnifiers' host is a top-level window, so a program that broadcasts a message
        // (WM_SETTINGCHANGE) waits for this thread to answer it.
        let wait = if left == 0 {
            INFINITE
        } else {
            ms_until(next)
        };
        let wait_panel = panel_due.map_or(INFINITE, ms_until);
        if wait_panel < wait {
            // A panel's look comes first (or a message, a job): the loop's top sees to it.
            // SAFETY: no handles, only this thread's queue waited on.
            unsafe { MsgWaitForMultipleObjectsEx(0, null(), wait_panel, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
            continue;
        }
        if wait > 0 {
            // SAFETY: no handles, only this thread's queue waited on.
            let woke = unsafe { MsgWaitForMultipleObjectsEx(0, null(), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
            if woke != WAIT_TIMEOUT && (left == 0 || Instant::now() < next) {
                // A message or a job: answered at the loop's top.
                continue;
            }
        }
        if left == 0 {
            continue;
        }
        let began = Instant::now();
        (last, moved) = (began, false);
        left -= 1;
        let watch = *WATCH.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: a plain query of the bar's window.
        let Some(w) = watch.filter(|w| MAY_READ.load(Ordering::SeqCst) && unsafe { IsWindowVisible(w.hwnd as HWND) } != 0) else {
            (left, since) = (0, None);
            continue;
        };
        let at = reach_by(w.bar, w.monitor, w.factor);
        let Some(around) = read_behind(w.hwnd as HWND, at, Whose::Bar) else {
            (left, since) = (0, None);
            if !FAILED.swap(true, Ordering::SeqCst) {
                // SAFETY: the bar's window, only a repaint queued (from any thread): drawn as Basic.
                unsafe { InvalidateRect(w.hwnd as HWND, null(), 0) };
            }
            continue;
        };
        FAILED.store(false, Ordering::SeqCst);
        let read = began.elapsed();
        if timing {
            burst.read(read, (at.w as u64) * (at.h as u64));
        }
        // What the glass is blurred from, compared with the last: the reduction above 1x (a change
        // too small to change it changes no glass either).
        let small = seen_of(&w, &around, at);
        let reduced = small.is_some();
        let seen = small.unwrap_or(around);
        let same = kept.as_ref().is_some_and(|k| k.watch == w && k.seen == seen);
        gap = gap_after(gap, !same);
        if !same {
            left = STILL_READS;
            let (bare, glass) = make_from(&w, &seen, reduced, at, kept.as_ref(), timing.then_some(&mut burst));
            TAKEN.store(false, Ordering::SeqCst);
            made_at = Some(Instant::now());
            *MADE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Made { watch: w, glass: glass.clone() });
            kept = Some(Kept { watch: w, seen, bare, glass });
            // SAFETY: the bar's window, only a repaint queued (from any thread).
            unsafe { InvalidateRect(w.hwnd as HWND, null(), 0) };
            if let Some(at) = since.take() {
                lag.add(at.elapsed());
            }
        }
        reads.add(read);
        steps.add(began.elapsed());
        if left == 0 {
            since = None;
            if timing {
                burst.end();
            }
        }
    }
}

/// How long a panel's look gives way to the bar's own reads while a window moves behind the bar.
const PANEL_PATIENCE: Duration = Duration::from_millis(60);

/// The milliseconds until `t`, rounded up (never "for ever").
fn ms_until(t: Instant) -> u32 {
    let ms = t.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000);
    u32::try_from(ms).unwrap_or(INFINITE - 1)
}

/// One look behind the panel whose turn it is (`glass_still`): nothing, or its glass made again and
/// handed over as `glass_over`'s is, or the word given.
fn look_behind_a_panel(still: &mut glass_still::Watching) {
    let now = Instant::now();
    let framed = still.framed();
    let Some((id, panel)) = still.due_at(now) else { return };
    // Read only while the bar's glass may be, and while the panel shows (its window hidden: nothing).
    // SAFETY: a plain query of a window that may be gone (then it is not visible).
    if !MAY_READ.load(Ordering::SeqCst) || unsafe { IsWindowVisible(panel.hwnd as HWND) } == 0 {
        panel.wait(now + glass_still::RESTING);
        return;
    }
    // The last glass not taken yet (its thread is busy): no other is made meanwhile.
    if let For::Glass { r, color, factor, .. } = panel.what
        && ready(r, color, factor)
        && panel.untaken()
    {
        panel.wait(now + glass_still::CHANGING);
        return;
    }
    let bar = crate::bar::BAR_HWND.load(Ordering::SeqCst) as HWND;
    let whose = match panel.what {
        For::Glass { .. } => Whose::Panel,
        For::Word(_) => Whose::Window(panel.hwnd),
    };
    let found = panel.look(now, &mut |r| read_behind(bar, r, whose));
    if matches!(panel.what, For::Word(_)) {
        panel.share(now, framed);
    }
    match (found, panel.what) {
        (Found::New(around), For::Glass { r, color, factor, to, msg }) => {
            let read = now.elapsed();
            let g = glass_of(&around, panel.at(), r, factor, &color);
            // (a read mostly waits for the screen's next frame: about a quarter of it is work)
            panel.cost(now.elapsed() - read * 3 / 4);
            // (Not for a panel that closed or went elsewhere meanwhile: a window opened later at the
            // same place would take it for the screen behind it now.)
            glass_still::while_kept(id, || hand_over(to, msg, (r, color, factor, g)));
        }
        (Found::Word, For::Word(tell)) => {
            let hwnd = panel.hwnd;
            glass_still::while_kept(id, || tell(hwnd));
        }
        _ => {}
    }
}

/// Keeps the glass of our open panel `hwnd` as the screen behind it is from now on (`glass_still`):
/// the glass of `r` made again when that changed, and `to` told as `glass_over` tells it (asked
/// again, that gives the new glass). Asked again for another place, the last one counts; `let_in`
/// ends it. With Enable transparency cleared (`clear` false) nothing is read.
#[allow(clippy::too_many_arguments)]
pub fn keep_fresh(hwnd: HWND, to: HWND, msg: u32, r: Rect, monitor: &RECT, color: Colorization, clear: bool, factor: Scale) {
    if !clear {
        glass_still::forget(hwnd as usize);
        return;
    }
    let at = reach_by(r, rect(monitor), factor);
    glass_still::keep(hwnd as usize, For::Glass { r, color, factor, to: to as usize, msg }, at, Vec::new());
    later(|| {});
}

/// `keep_fresh` for a flyout over the bar whose glass is `bare_glass_at`'s (the box of hidden icons,
/// the volume and the network): the bar is painted when its glass was made again, and its `follow`
/// takes it (`flyout_waits`).
pub fn keep_flyout_fresh(hwnd: HWND, r: Rect, factor: Scale) {
    let bar = crate::bar::BAR_HWND.load(Ordering::SeqCst) as HWND;
    if let Some((monitor, color, clear)) = crate::bar::with_app(|app| (app.monitor, app.seven_color, app.seven_transparency)) {
        keep_fresh(hwnd, bar, 0, r, &monitor, color, clear, factor);
    }
}

/// Whether a new glass of a flyout's place `r` waits to be taken.
pub fn flyout_waits(r: Rect, factor: Scale) -> bool {
    crate::bar::with_app(|app| app.seven_color).is_some_and(|color| ready(r, color, factor))
}

/// Has `tell` called (on the glass's thread) with our window `hwnd` when the screen under one of the
/// `strips` of its frame changed (each with the blur's reach round it on `monitor`): the window's
/// own glass is read by itself (`frame_glass`). Until `let_in`, or asked again for another place.
pub fn tell_of_changes(hwnd: HWND, strips: &[Rect], monitor: &RECT, tell: fn(usize)) {
    let strips: Vec<Rect> = strips.iter().map(|r| reach(*r, rect(monitor))).collect();
    let at = strips.first().copied().unwrap_or_default();
    glass_still::keep(hwnd as usize, For::Word(tell), at, strips);
    later(|| {});
}

/// Ends what was kept behind our window `hwnd` (`keep_fresh`, `tell_of_changes`: it closes or hides):
/// a glass of it not taken yet goes too.
pub fn leave_be(hwnd: HWND) {
    if let Some(For::Glass { r, to, .. }) = glass_still::forget(hwnd as usize) {
        OVER.lock().unwrap_or_else(|e| e.into_inner()).retain(|o| o.glass.0 != r || o.to != to);
    }
}

/// Takes `hwnd` off the windows left out of the glass (before it is destroyed), and ends what was
/// kept behind it.
pub fn let_in(hwnd: HWND) {
    leave_be(hwnd);
    magnifier::let_in(hwnd);
}

/// The panel `hwnd` took a new glass and painted it, which began at `began`: a slow painting holds
/// the next back (`glass_still`).
pub fn painted(hwnd: HWND, began: Instant) {
    glass_still::painted(hwnd as usize, began.elapsed());
}

/// A glass read for a window over the bar: its place, colour, factor and picture.
type OverGlass = (Rect, Colorization, Scale, Framebuffer);

/// A glass not taken yet, and the window told of it.
struct Over {
    to: usize,
    glass: OverGlass,
}

/// The glasses read for windows over the bar (`glass_over`), not taken yet.
static OVER: Mutex<Vec<Over>> = Mutex::new(Vec::new());

/// Whether a glass of `r` waits to be taken (`glass_over` gives it): for the panels the bar's paint
/// tells (`tray_box::follow`).
pub fn ready(r: Rect, color: Colorization, factor: Scale) -> bool {
    OVER.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|o| (o.glass.0, o.glass.1, o.glass.2) == (r, color, factor))
}

/// The glass is there for `to` to take, and `to` hears of it (`msg`; 0: it is painted again).
fn hand_over(to: usize, msg: u32, glass: OverGlass) {
    let mut over = OVER.lock().unwrap_or_else(|e| e.into_inner());
    over.retain(|o| o.glass.0 != glass.0);
    // A few at most: one never taken (its window gone) does not stay for ever.
    if over.len() >= 4 {
        over.remove(0);
    }
    over.push(Over { to, glass });
    drop(over);
    // SAFETY: our window, only a repaint queued or a word posted (from any thread).
    unsafe {
        if msg == 0 {
            InvalidateRect(to as HWND, null(), 0);
        } else {
            PostMessageW(to as HWND, msg, 0, 0);
        }
    }
}

/// The glass behind `r` (screen pixels) on `monitor`, the bar `bar` and the windows `leave_out`
/// was given unseen, without the reflection (a flyout's frame lays its own: `seven::flyout`), at
/// the 1x pixels of a window whose picture is enlarged by `factor` (`glass_enlarged`; 1: the
/// screen's own); with Enable transparency cleared (`clear` false) one opaque colour. Never waits:
/// until the glass's thread has read it, the opaque colour, and `false`; once read, the bar is
/// painted again (its paint asks again: `tray_box::follow`). None: the screen could not be read.
pub fn bare_glass_at(bar: HWND, r: Rect, monitor: &RECT, color: Colorization, clear: bool, factor: Scale) -> Option<(Framebuffer, bool)> {
    glass_over(bar, bar, 0, r, monitor, color, clear, factor)
}

/// `bare_glass_at` for our window `to` over the bar (a preview's frame, a Jump List): once read,
/// `msg` is posted to it (0: it is painted again), and asked again it gets the glass.
#[allow(clippy::too_many_arguments)]
pub fn glass_over(bar: HWND, to: HWND, msg: u32, r: Rect, monitor: &RECT, color: Colorization, clear: bool, factor: Scale) -> Option<(Framebuffer, bool)> {
    let (w, h) = small_size(r, factor);
    let opaque = Framebuffer::new(w, h, color.opaque());
    if !clear {
        return Some((opaque, true));
    }
    // (taken once: a window opened again reads afresh)
    let mut over = OVER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = over.iter().position(|o| (o.glass.0, o.glass.1, o.glass.2) == (r, color, factor)) {
        return Some((over.swap_remove(k).glass.3, true));
    }
    drop(over);
    if FAILED.load(Ordering::SeqCst) {
        return None;
    }
    let (bar, to, monitor) = (bar as usize, to as usize, rect(monitor));
    later(move || {
        let at = reach_by(r, monitor, factor);
        let Some(around) = read_behind(bar as HWND, at, Whose::Panel) else { return };
        let g = glass_of(&around, at, r, factor, &color);
        hand_over(to, msg, (r, color, factor, g));
    });
    Some((opaque, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blur_reads_around_the_bar_on_its_monitor() {
        let monitor = Rect::new(0, 0, 1920, 1080);
        assert_eq!(reach(Rect::new(0, 1040, 1920, 40), monitor), Rect::new(0, 1033, 1920, 47));
        assert_eq!(reach(Rect::new(100, 0, 500, 40), monitor), Rect::new(90, 0, 520, 47));
    }

    /// The reads' pace: a frame after a window moved; still reads twice as far apart each time the
    /// screen behind did not change, up to `STILL_GAP`, a frame again after a change; never while
    /// the bar has not yet painted the last glass, for at most `TAKE_LIMIT`.
    #[test]
    fn the_glass_is_read_at_the_pace_of_what_changes() {
        let t = Instant::now();
        assert_eq!(next_read(t, true, STILL_GAP, None, true), t + FRAME, "a window moved: the next frame");
        assert_eq!(next_read(t, false, FRAME * 4, None, true), t + FRAME * 4);
        let gaps: Vec<Duration> = std::iter::successors(Some(FRAME), |&g| Some(gap_after(g, false))).take(6).collect();
        assert_eq!(gaps[..4], [FRAME, FRAME * 2, FRAME * 4, STILL_GAP]);
        assert!(gaps[4..].iter().all(|&g| g == STILL_GAP));
        assert_eq!(gap_after(STILL_GAP, true), FRAME, "a change: a frame's pace again");
        // Not taken yet: held back until TAKE_LIMIT after the glass was made; taken: at once.
        let made = t + Duration::from_millis(5);
        assert_eq!(next_read(t, true, FRAME, Some(made), false), made + TAKE_LIMIT);
        assert_eq!(next_read(t, true, FRAME, Some(made), true), t + FRAME);
    }

    /// Two sizes read in turn, as the bar's glass and a preview's are: a magnifier resized after a
    /// read failed inside Windows (2026-12-09). It reads the screen and touches nothing.
    #[test]
    fn the_glass_reads_two_sizes_in_turn() {
        let stat = wide("Static");
        // SAFETY: a window of ours, never shown, stands for the bar.
        let bar = unsafe {
            CreateWindowExW(WS_EX_TOOLWINDOW, stat.as_ptr(), null(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), GetModuleHandleW(null()), null())
        };
        let sizes = [Rect::new(0, 0, 640, 47), Rect::new(0, 0, 210, 150)];
        // No magnifier where no desktop shows (a service's session): nothing to try.
        if behind(bar, sizes[0]).is_some() {
            for i in 1..40 {
                let r = sizes[i % 2];
                let fb = behind(bar, r).expect("read again");
                assert_eq!((fb.width, fb.height), (r.w, r.h));
            }
        }
        // SAFETY: ours.
        unsafe { DestroyWindow(bar) };
    }

    /// Once Aero has read, the glass's thread owns a top-level window (the magnifiers' host); asleep
    /// between reads it still answers a message sent to it at once, so a program broadcasting
    /// WM_SETTINGCHANGE never waits on it (before, it slept in a channel's `recv` and a sent
    /// message waited until the next job).
    #[test]
    fn the_glass_thread_answers_messages_while_it_sleeps() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW};
        let stat = wide("Static");
        // SAFETY: a window of ours, never shown, stands for the bar.
        let bar = unsafe {
            CreateWindowExW(WS_EX_TOOLWINDOW, stat.as_ptr(), null(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), GetModuleHandleW(null()), null())
        };
        // No magnifier where no desktop shows (a service's session): nothing to try.
        if behind(bar, Rect::new(0, 0, 64, 16)).is_some() {
            let host = on_glass(magnifier::host_handle).expect("the glass's thread answers");
            assert_ne!(host, 0);
            for _ in 0..3 {
                // Asleep by now (nothing left to read).
                std::thread::sleep(Duration::from_millis(200));
                let (began, mut answer) = (Instant::now(), 0usize);
                // SAFETY: a plain message to a window of this process, with a time limit.
                let ok = unsafe { SendMessageTimeoutW(host as HWND, WM_NULL, 0, 0, SMTO_BLOCK | SMTO_ABORTIFHUNG, 2000, &mut answer) };
                assert_ne!(ok, 0, "the glass's thread did not answer");
                assert!(began.elapsed() < Duration::from_millis(500), "answered only after {:?}", began.elapsed());
            }
        }
        // SAFETY: ours.
        unsafe { DestroyWindow(bar) };
    }

    /// A panel's glass over a window of the test's own, live (run by hand, `--ignored --nocapture`: it
    /// shows that window for a quarter of a minute): what `keep_fresh` costs at rest and over a
    /// backdrop painted ten times a second with no window event, and that the glass follows it.
    #[test]
    #[ignore = "shows a window on the screen; a measurement, run by hand"]
    fn a_panels_glass_follows_a_backdrop_without_window_events() {
        use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, GdiFlush, GetDC, ReleaseDC};
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindow, WM_APP, WS_EX_NOACTIVATE, WS_EX_TOPMOST};
        const TOLD: u32 = WM_APP + 40;
        let stat = wide("Static");
        let place = Rect::new(60, 60, 860, 1000);
        // SAFETY: two windows of ours, never activated: the backdrop, and a panel one pixel large.
        let (backdrop, panel) = unsafe {
            let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
            let make = |r: Rect| CreateWindowExW(ex, stat.as_ptr(), null(), WS_POPUP, r.x, r.y, r.w, r.h, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            let (b, p) = (make(place), make(Rect::new(60, 60, 1, 1)));
            ShowWindow(b, SW_SHOWNOACTIVATE);
            ShowWindow(p, SW_SHOWNOACTIVATE);
            (b, p)
        };
        crate::bar::BAR_HWND.store(panel as usize,Ordering::SeqCst);
        leave_out(panel);
        let paint = |step: u32| {
            let r = RECT { left: 0, top: 0, right: place.w, bottom: place.h };
            // SAFETY: our own window's surface and a brush of ours.
            unsafe {
                let (dc, brush) = (GetDC(backdrop), CreateSolidBrush(0x0060_4020 + (step % 40) * 0x0003_0303));
                FillRect(dc, &r, brush);
                GdiFlush();
                DeleteObject(brush);
                ReleaseDC(backdrop, dc);
            }
        };
        let monitor = RECT { left: 0, top: 0, right: 4000, bottom: 4000 };
        let cpu = || on_glass(thread_cpu_us).unwrap_or(0);
        for (w, h, factor) in [(430, 620, Scale::ONE), (840, 980, Scale::from_quarters(8))] {
            let r = Rect::new(70, 70, w, h);
            let color = Colorization::default();
            // The panel takes each glass at once, as the menu's window does.
            let run = |changing: bool| {
                let (began, before) = (Instant::now(), cpu());
                let (mut told, mut last, mut step) = (0, 0u32, 0u32);
                while began.elapsed() < Duration::from_secs(5) {
                    if changing && began.elapsed().as_millis() as u32 / 100 > last {
                        last += 1;
                        step += 1;
                        paint(step);
                    }
                    let mut msg = MSG::default();
                    // SAFETY: this thread's own messages.
                    while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                        if msg.message == TOLD
                            && let Some((_, true)) = glass_over(panel, panel, TOLD, r, &monitor, color, true, factor)
                        {
                            told += 1;
                        }
                        unsafe { DispatchMessageW(&msg) };
                    }
                    std::thread::sleep(Duration::from_millis(3));
                }
                (told, (cpu() - before) / 1000)
            };
            paint(0);
            std::thread::sleep(Duration::from_millis(300));
            keep_fresh(panel, panel, TOLD, r, &monitor, color, true, factor);
            let (first, _) = run(false);
            let (still, still_ms) = run(false);
            let (moving, moving_ms) = run(true);
            let (after, after_ms) = run(false);
            println!(
                "{w} x {h}: opened {first} glass; still 5 s: {still} glasses, {still_ms} ms of the glass's thread; changing ten times a second 5 s: {moving} glasses, {moving_ms} ms; then still 5 s: {after} glasses, {after_ms} ms"
            );
            assert!(first <= 2 && still == 0, "a still backdrop makes no glass");
            assert!(moving >= 12, "the glass follows what no window event tells");
            assert!(after <= 1);
        }
        // SAFETY: ours.
        unsafe {
            let_in(panel);
            DestroyWindow(panel);
            DestroyWindow(backdrop);
        }
    }

    /// The watcher reads on its own thread while the bar's thread reads too: each gets its own
    /// picture back.
    #[test]
    fn two_threads_read_at_once() {
        let read = |r: Rect| {
            move || {
                let stat = wide("Static");
                // SAFETY: a window of ours, never shown, stands for the bar.
                let bar = unsafe {
                    CreateWindowExW(WS_EX_TOOLWINDOW, stat.as_ptr(), null(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), GetModuleHandleW(null()), null())
                };
                // No magnifier where no desktop shows (a service's session): nothing to try.
                let all = (0..10).all(|_| behind(bar, r).is_some_and(|fb| (fb.width, fb.height) == (r.w, r.h)));
                // SAFETY: ours.
                unsafe { DestroyWindow(bar) };
                all
            }
        };
        // The bar's thread reads first, as in the app (its first paint); then both at once.
        if !read(Rect::new(0, 0, 200, 30))() {
            return; // no magnifier where no desktop shows (a service's session)
        }
        let other = std::thread::spawn(read(Rect::new(0, 0, 300, 47)));
        assert!(read(Rect::new(0, 0, 200, 30))());
        assert!(other.join().unwrap(), "the watcher's thread could not read");
    }
}
