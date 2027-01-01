//! The live Aero glass of every window of the bar's in Windows 7's frame (since 2027-01-01, the person's
//! word "they should all be glass"; before, the two sheets, Quick Search and Notification Area Icons, and
//! one flat colour round the rest): the kit's host tells `KEEPER` of each such window as it opens, moves
//! and goes, so none has to ask for itself and none can be forgotten. All capture and blur stays on the
//! existing glass worker, one read at a time for all of them together; at most one read asked per window,
//! plus a bit asking for the latest place.
use bevel_core::aero_controls::Glass;
use bevel_core::fb::{Framebuffer, Rect};
use bevel_core::scale::Scale;
use bevel_core::seven::glass::Colorization;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_TIMER};

use crate::bar::with_app;
use crate::kit::{GLASS_PACE, GLASS_TIMER, GlassKeeper, GlassWindow};

/// What the kit's host calls (`kit::keep_glass`, on the bar's thread).
pub const KEEPER: GlassKeeper = GlassKeeper { placed, moving, timer, closing };

/// Under Aero with Enable transparency, a window's live glass (`ask_glass`): the window it is for and
/// where its frame lies in it, a read on the glass's thread under way and another asked meanwhile, what
/// the last glass was made from (the window's place, the colour, the screen round it), and the new glass
/// to take.
/// What a glass was made from is only the screen under the frame's four strips (`strips`): a
/// change under the client, where no glass shows, reads nothing again. `run` counts the reads in
/// a row that found a change (a video playing behind the frame): after `RUN_MOST` the reads go on
/// only `pace_ms` apart while the screen behind keeps changing (`paced`: that timer is set), until
/// a read finds nothing new; a window event (`screen_changed`) or the window's own move brings back
/// the quick pace. Reads come at most every `READ_GAP_MS`, one at a time, and the next is asked only
/// once the window took the last glass (painted it): never faster than the window presents.
/// (The bar's own glass follows the same rule, `glass::serve`: read after each window event, made
/// again only when what it is blurred from changed, reads going on while it keeps changing.)
struct Reads {
    hwnd: usize,
    /// Never the same twice: a late reply for a window gone, or for a look gone, finds no taker even if
    /// Windows gives a new window the same handle.
    generation: u64,
    /// The framed window inside `hwnd` (screen pixels) and its size in 1x pixels (`GlassWindow`).
    frame: Rect,
    size: (i32, i32),
    scale: Scale,
    pending: bool,
    again: bool,
    from: Option<(Rect, Colorization, std::sync::Arc<[u32]>, Rect)>,
    ready: Option<Glass>,
    run: u32,
    paced: bool,
}

impl Reads {
    fn new(window: &GlassWindow) -> Reads {
        static GENERATION: AtomicU64 = AtomicU64::new(0);
        Reads {
            hwnd: window.hwnd as usize,
            generation: GENERATION.fetch_add(1, Ordering::Relaxed),
            frame: window.frame,
            size: window.size,
            scale: window.scale,
            pending: false,
            again: false,
            from: None,
            ready: None,
            run: 0,
            paced: false,
        }
    }

    /// The framed window on the screen now.
    fn on_screen(&self) -> Rect {
        let at = window_rect(self.hwnd as HWND);
        Rect::new(at.x + self.frame.x, at.y + self.frame.y, self.frame.w, self.frame.h)
    }
}

/// The open windows whose glass is read.
static READS: Mutex<Vec<Reads>> = Mutex::new(Vec::new());

/// Reads in a row that found a change before the reads slow to `pace_ms`.
const RUN_MOST: u32 = 8;
/// The least time between two reads of the windows' glass.
const READ_GAP_MS: u64 = 50;
/// The time between two reads while the screen behind keeps changing after `RUN_MOST` (four a
/// second: a video playing behind the frame is followed, at a quarter of the quick pace's cost).
const PACE_MS: u32 = 250;

/// `PACE_MS` shared by the `open` windows with glass: each waits that much longer, so that a question
/// over Bevel95 Settings costs no more than Settings alone.
fn pace_ms(open: usize) -> u32 {
    PACE_MS * open.clamp(1, 8) as u32
}

/// What `ask_glass` does now: read (`true`), or wait for the pace's timer (a long run of changes,
/// not asked by that timer).
fn reads_now(run: u32, by_pace: bool) -> bool {
    run < RUN_MOST || by_pace
}

/// The run after another window's event: at least `RUN_MOST`, so its reads wait for the pace's
/// timer (a few a second at most); only the window's own move (`moving`: `run` 0) reads at the
/// quick pace, each time its place changed.
fn behind_run(run: u32) -> u32 {
    run.max(RUN_MOST)
}

fn all() -> MutexGuard<'static, Vec<Reads>> {
    READS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs `f` on what is kept for `hwnd` (None: nothing is).
fn of<R>(hwnd: usize, f: impl FnOnce(&mut Reads) -> R) -> Option<R> {
    all().iter_mut().find(|r| r.hwnd == hwnd).map(f)
}

/// Stop listening before the window is destroyed (any window of the kit's: most are not here).
fn closing(hwnd: HWND) {
    let kept = {
        let mut all = all();
        let before = all.len();
        all.retain(|r| r.hwnd != hwnd as usize);
        all.len() != before
    };
    if kept {
        crate::glass::let_in(hwnd);
    }
}

/// Changes to our own windows are intentionally skipped by the global hook.
/// A move merely queues a read. No paint, blur or waiting on the window thread.
fn moving(window: &GlassWindow) {
    let h = window.hwnd as usize;
    let known = of(h, |r| {
        (r.run, r.frame, r.size) = (0, window.frame, window.size);
    });
    if known.is_none() {
        return;
    }
    watch_behind(h);
    ask_glass(h, false);
}

/// `GLASS_TIMER`: the window takes the glass just read, if there is one, and asks for the next;
/// `GLASS_PACE`: the next read of a long run of changes.
fn timer(hwnd: HWND, id: usize, glass: &mut Glass) -> bool {
    let h = hwnd as usize;
    if id == GLASS_PACE {
        // SAFETY: our own window's timer (none set: nothing happens).
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, GLASS_PACE) };
        if of(h, |r| r.paced = false).is_some() {
            ask_glass(h, true);
        }
        return false;
    }
    if id != GLASS_TIMER || glass.basic || !live_glass() {
        return false;
    }
    let Some(ready) = of(h, |r| r.ready.take()) else { return false };
    ask_glass(h, false);
    hand_over(glass, ready)
}

/// The window opened, moved, or took another size or look: its glass is one colour of the window's
/// size until the screen behind it is read, or stays as it is where that was already read.
fn placed(window: &GlassWindow, glass: &mut Glass) -> bool {
    let Some((monitor, color, aero, clear)) = with_app(|app| (app.monitor, app.seven_color, app.aero_glass(), app.seven_transparency)) else {
        return false;
    };
    let h = window.hwnd as usize;
    let live = !glass.vista && aero && clear;
    let same_size = (glass.glass.width, glass.glass.height) == window.size;
    let keep = live && !glass.basic && same_size && of(h, |r| r.from.is_some() && r.scale == window.scale).unwrap_or(false);
    let mut changed = false;
    if !keep {
        // A replaced one-colour frame must get a fresh read even when the last screen signature is
        // identical: what was kept goes, with any reply from the previous look.
        if live {
            let mut all = all();
            all.retain(|r| r.hwnd != h);
            all.push(Reads::new(window));
        } else {
            closing(window.hwnd);
        }
        let at = window_rect(window.hwnd);
        let rect = Rect::new(at.x + window.frame.x, at.y + window.frame.y, window.frame.w, window.frame.h);
        let flat = flat_glass(window, rect, &monitor_of(window.hwnd).unwrap_or(monitor), color, glass.vista || !aero, glass);
        changed = *glass != flat;
        *glass = flat;
    }
    // (a window that holds a secret is in nobody's glass, whatever its own)
    if window.secret {
        crate::glass::leave_out(window.hwnd);
    }
    if live {
        // (itself never in its own glass, nor in that of a window below it)
        crate::glass::leave_out_below(window.hwnd);
        moving(window);
    }
    changed
}

/// The one colour that stands in a window's frame at `rect` on `monitor` until the screen is read (and
/// for good without transparency; under Basic and Vista it shows in the round corners only).
fn flat_glass(window: &GlassWindow, rect: Rect, monitor: &RECT, color: Colorization, basic: bool, was: &Glass) -> Glass {
    let s = window.scale;
    Glass {
        glass: Framebuffer::new(window.size.0.max(1), window.size.1.max(1), color.opaque()),
        at: (s.old(rect.x - monitor.left), s.old(rect.y - monitor.top)),
        screen: (s.old(monitor.right - monitor.left), s.old(monitor.bottom - monitor.top)),
        basic,
        active: was.active,
        vista: was.vista,
    }
}

/// The window's frame takes the glass just read, if there is one; it stays in front or behind as it is.
fn hand_over(now: &mut Glass, ready: Option<Glass>) -> bool {
    let Some(glass) = ready else { return false };
    *now = Glass { active: now.active, ..glass };
    true
}

/// Where the window `hwnd` is on the screen.
fn window_rect(hwnd: HWND) -> Rect {
    let mut r = RECT::default();
    // SAFETY: our own window and a rectangle that lives through the call.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut r) };
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// The screen the window `hwnd` stands on (the bar's own is not every window's: any can be dragged to
/// another).
fn monitor_of(hwnd: HWND) -> Option<RECT> {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: plain queries; a correctly sized structure.
    let ok = unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) } != 0;
    ok.then_some(info.rcMonitor)
}

/// Whether the windows' glass shows the screen behind them: Aero with Enable transparency. Never
/// read otherwise.
fn live_glass() -> bool {
    with_app(|app| app.aero_glass() && app.seven_transparency).unwrap_or(false)
}

/// A plain word to our own window `h` (from any thread).
fn tell(h: usize) {
    // SAFETY: a message without pointers for our own window (its reads are cleared as it closes).
    unsafe { PostMessageW(h as HWND, WM_TIMER, GLASS_TIMER, 0) };
}

/// Has the glass's thread read the screen behind the window `h` (`glass::read_later`), never
/// waiting for it: one read at a time (asked again meanwhile, it reads once more after), and the
/// glass made again (only the frame's strips blurred) only when the screen, the window's place or
/// the colour changed; then the window is told (`GLASS_TIMER`) and asks once more. Called when the
/// window opens or moves, the look changes, or another window moves (`glass::follow`).
fn ask_glass(h: usize, by_pace: bool) {
    // As the bar's glass: nothing read while it may not be (a fullscreen program in front, the bar
    // hidden or auto-hidden).
    if !live_glass() || !crate::glass::reading_allowed() {
        return;
    }
    let (Some(color), Some(monitor)) = (with_app(|app| app.seven_color), monitor_of(h as HWND)) else { return };
    let asked = {
        let mut all = all();
        let open = all.len();
        let Some(r) = all.iter_mut().find(|r| r.hwnd == h) else { return };
        // A long run of changes (a video behind the frame): the next read only when the pace's
        // timer runs out (one set at a time), until a read finds nothing new.
        if !reads_now(r.run, by_pace) {
            if !r.paced {
                r.paced = true;
                // SAFETY: our own window; a timer of its own (`timer` takes it off).
                unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetTimer(h as HWND, GLASS_PACE, pace_ms(open), None) };
            }
            return;
        }
        if r.pending {
            r.again = true;
            return;
        }
        r.pending = true;
        (r.generation, r.on_screen(), r.size, r.scale)
    };
    let (generation, rect, size, s) = asked;
    crate::glass::follow(screen_changed);
    let bar = crate::bar::BAR_HWND.load(Ordering::SeqCst) as HWND;
    // (no quicker than the glass remade alone while the window moves allows: `kit::glass_gap`)
    let gap = crate::kit::glass_gap(std::time::Duration::from_millis(READ_GAP_MS), std::time::Duration::ZERO).as_millis() as u64;
    crate::glass::read_later(bar, h, rect, &monitor, gap, move |read| {
        // What the last glass was made from, taken out of the lock: the compare and the blur run
        // without it (the window's thread takes it too).
        let kept = of(h, |r| (r.generation == generation).then(|| r.from.as_ref().map(|(rr, c, sig, a)| (*rr, *c, sig.clone(), *a))));
        // (None: the window closed meanwhile, or took another look)
        let Some(Some(from)) = kept else { return };
        let made = read.and_then(|(fb, at)| {
            let sig = strips_signature(&fb, at, rect, s);
            let same =
                from.as_ref().is_some_and(|(rr, c, f, a)| (*rr, *c, *a) == (rect, color, at) && f.as_ref() == sig);
            (!same).then(|| (made_glass(&fb, at, rect, size, &monitor, color, s), (rect, color, sig.into(), at)))
        });
        let told = of(h, |r| {
            if r.generation != generation {
                return false;
            }
            r.pending = false;
            let again = std::mem::take(&mut r.again);
            let changed = made.is_some();
            if let Some((glass, from)) = made {
                (r.ready, r.from) = (Some(glass), Some(from));
                r.run += 1;
            } else {
                r.run = 0;
            }
            changed || again
        });
        // The window takes the new glass and asks again (`ask_glass` stops a long run of changes).
        if told == Some(true) {
            tell(h);
        }
    });
}

/// Has the pixels under the frame's strips looked at from now on, where the window stands
/// (`glass::tell_of_changes`): what changes behind a still window without a window event (a video, a
/// page redrawn) starts its reads too. Before 2026-12-30 it did not, and a run of reads that found
/// nothing new for one step ended for good: over a backdrop changing ten times a second the second
/// read, 50 ms after the first, found it unchanged (three glasses in five seconds, 2026-12-19).
fn watch_behind(h: usize) {
    if !live_glass() {
        return;
    }
    let (Some(monitor), Some((rect, s))) = (monitor_of(h as HWND), of(h, |r| (r.on_screen(), r.scale))) else { return };
    let mut strips = strips(rect.w, rect.h, s).map(|r| Rect::new(rect.x + r.x, rect.y + r.y, r.w, r.h));
    // The two sides in one size (up to three pixels more of the left one): one magnifier reads both.
    strips[2].w = strips[2].w.max(strips[3].w);
    crate::glass::tell_of_changes(h as HWND, &strips, &monitor, behind_changed);
}

/// The pixels behind the still window `h` changed (on the glass's thread): as another window's
/// event (`screen_changed`), for this window alone.
fn behind_changed(h: usize) {
    if of(h, |r| r.run = behind_run(r.run)).is_some() {
        tell(h);
    }
}

/// Another window moved, showed, hid or came forward (the bar's hook): what lies behind a still
/// window changed, at low priority (the person, 2026-12-20: "windows don't often change under you
/// ... more commonly you move a window yourself"): its reads go at the slow pace only
/// (`behind_run`), never at the quick pace of the window's own move.
fn screen_changed() {
    let open: Vec<usize> = all()
        .iter_mut()
        .map(|r| {
            r.run = behind_run(r.run);
            r.hwnd
        })
        .collect();
    open.into_iter().for_each(tell);
}

/// The screen `fb` (read at `at`) that the frame's glass at `rect` is made from: the pixels within
/// the blur's reach of its four strips, nothing under the middle of the client. Two reads with the
/// same give the same glass.
fn strips_signature(fb: &Framebuffer, at: Rect, rect: Rect, s: bevel_core::scale::Scale) -> Vec<u32> {
    use bevel_core::aero_controls::{BORDER, TOP};
    use bevel_core::seven::glass::{REACH_X, REACH_Y};
    let (top, side) = (s.len(TOP) + 1, s.len(BORDER) + 1);
    // The part of the client no strip's blur reaches, in `fb`'s pixels.
    let inner = Rect::new(
        rect.x - at.x + side + REACH_X,
        rect.y - at.y + top + REACH_Y,
        rect.w - 2 * (side + REACH_X),
        rect.h - top - side - 2 * REACH_Y,
    );
    let left = inner.x.clamp(0, fb.width) as usize;
    let right = inner.right().clamp(left as i32, fb.width) as usize;
    let rows = (inner.bottom().min(fb.height) - inner.y.max(0)).max(0) as usize;
    let mut out = Vec::with_capacity(fb.pixels.len() - (right - left) * rows);
    for (y, row) in fb.pixels.chunks_exact(fb.width.max(1) as usize).enumerate() {
        if (inner.y..inner.bottom()).contains(&(y as i32)) {
            out.extend_from_slice(&row[..left]);
            out.extend_from_slice(&row[right..]);
        } else {
            out.extend_from_slice(row);
        }
    }
    out
}

/// The four strips of the frame's glass in a window `w` x `h` screen pixels, at its corner.
fn strips(w: i32, h: i32, s: Scale) -> [Rect; 4] {
    use bevel_core::aero_controls::{BORDER, TOP};
    let (top, side) = (s.len(TOP) + 1, s.len(BORDER) + 1);
    [
        Rect::new(0, 0, w, top),
        Rect::new(0, h - side, w, side),
        Rect::new(0, top, side, h - top - side),
        // Started on a multiple of 4: the blur across goes by the column's phase.
        Rect::new((w - side) & !3, top, w - ((w - side) & !3), h - top - side),
    ]
}

/// The window's glass at `rect` (screen pixels) from the screen `fb` read at `at`, `size` 1x pixels:
/// the form's (on the glass's thread). Only the frame's strips are blurred: the client covers the
/// rest (a quarter of the work of the whole window; a pixel more each way for the enlarged
/// form's rounding).
fn made_glass(fb: &Framebuffer, at: Rect, rect: Rect, size: (i32, i32), monitor: &RECT, color: Colorization, s: bevel_core::scale::Scale) -> Glass {
    let mut big = Framebuffer::new(rect.w.max(1), rect.h.max(1), color.opaque());
    for r in strips(rect.w, rect.h, s).into_iter().filter(|r| r.w > 0 && r.h > 0) {
        let part = bevel_core::seven::glass::glass(fb, rect.x + r.x - at.x, rect.y + r.y - at.y, r.w, r.h, &color);
        big.blit(&part, r.x, r.y);
    }
    // The form is drawn at 1x and enlarged: a 1x pixel's glass is the screen's under its corner.
    let (w, h) = (size.0.max(1), size.1.max(1));
    let pixels = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| big.get(s.len(x).min(big.width - 1), s.len(y).min(big.height - 1)));
    let glass = Framebuffer { width: w, height: h, pixels: pixels.collect() };
    let at = (s.old(rect.x - monitor.left), s.old(rect.y - monitor.top));
    let screen = (s.old(monitor.right - monitor.left), s.old(monitor.bottom - monitor.top));
    Glass { glass, at, screen, basic: false, active: true, vista: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(h: usize, size: (i32, i32), scale: Scale) -> GlassWindow {
        GlassWindow { hwnd: h as HWND, frame: Rect::new(0, 0, scale.len(size.0), scale.len(size.1)), size, scale, secret: false }
    }

    fn glass(color: u32, active: bool) -> Glass {
        Glass { glass: Framebuffer::new(4, 4, color), at: (0, 0), screen: (1920, 1080), basic: false, active, vista: false }
    }

    /// A window that closed, and the same handle given to another or to the same window in another look:
    /// what was kept for the first is not found for the second, and its reply goes nowhere.
    #[test]
    fn a_window_gone_or_in_another_look_forgets_its_reads_and_late_replies() {
        let (a, b) = (Reads::new(&window(10, (4, 4), Scale::ONE)), Reads::new(&window(10, (4, 4), Scale::ONE)));
        assert_ne!(a.generation, b.generation);
        assert!(!b.pending && !b.again && b.ready.is_none() && b.from.is_none() && b.run == 0);
        // (handles no window has: nothing is posted anywhere that answers)
        let h = 0x7EED_1001usize;
        all().push(Reads::new(&window(h, (4, 4), Scale::ONE)));
        assert!(of(h, |r| r.run = 3).is_some());
        closing(h as HWND);
        assert!(of(h, |_| ()).is_none(), "gone");
        closing(h as HWND);
    }

    /// 2027-01-01 (the person's photograph: a plain frame under Aero): the window's frame takes the glass
    /// read behind it, and stays in front or behind as it was.
    #[test]
    fn the_frame_takes_the_glass_read_behind_it() {
        let mut now = glass(0xFF11_1111, false);
        assert!(!hand_over(&mut now, None));
        assert!(hand_over(&mut now, Some(glass(0xFF22_3344, true))));
        assert_eq!((now.glass.get(2, 2), now.active), (0xFF22_3344, false), "the new glass, still behind");
    }

    /// The glass has the form's own size at every size between 1 and 4 (the form spreads one colour over a
    /// glass of another size: `SevenFramed::layout`), the stand-in's and the read one's alike.
    #[test]
    fn the_glass_has_the_forms_size_at_every_size() {
        let monitor = RECT { left: 0, top: 0, right: 2560, bottom: 1440 };
        for quarters in [4, 5, 6, 7, 8, 12, 16] {
            let s = Scale::from_quarters(quarters);
            let w = window(1, (413, 212), s);
            let rect = Rect::new(16, 300, w.frame.w, w.frame.h);
            let was = glass(0, true);
            let flat = flat_glass(&w, rect, &monitor, Colorization::default(), false, &was);
            assert_eq!((flat.glass.width, flat.glass.height), w.size, "{quarters}/4");
            let at = Rect::new(rect.x - 10, rect.y - 7, rect.w + 20, rect.h + 14);
            let screen = Framebuffer::new(at.w, at.h, 0xFF80_4020);
            let read = made_glass(&screen, at, rect, w.size, &monitor, Colorization::default(), s);
            assert_eq!((read.glass.width, read.glass.height), w.size, "{quarters}/4");
            assert_ne!(read.glass.get(100, 10), flat.glass.get(100, 10), "the screen shows through");
            assert_eq!((read.at, read.screen), (flat.at, flat.screen));
        }
    }

    /// Several windows with glass open at once share the slow pace: their reads together are as many as
    /// one window's alone.
    #[test]
    fn several_windows_read_no_oftener_than_one() {
        for open in 1..=8 {
            let a_second = open as f64 * 1000.0 / f64::from(pace_ms(open));
            assert!((a_second - 4.0).abs() < 0.01, "{open} windows: {a_second} reads a second");
        }
        assert_eq!(pace_ms(0), PACE_MS);
    }

    /// 2026-12-20 (the person: in 7 the glass follows what is behind it): a run of changes no longer
    /// stops the reads after `RUN_MOST`; they go on at the pace's timer while the screen keeps
    /// changing. A still screen stops them at once (a read that finds nothing new: `run` 0).
    #[test]
    fn a_long_run_of_changes_goes_on_at_the_slow_pace() {
        for run in 0..RUN_MOST {
            assert!(reads_now(run, false), "run {run}: read at once");
        }
        assert!(!reads_now(RUN_MOST, false), "a long run: wait for the pace's timer");
        assert!(reads_now(RUN_MOST + 40, true), "the pace's timer reads");
        assert!(PACE_MS >= 4 * READ_GAP_MS as u32, "the slow pace is at most a quarter of the quick one");
    }

    /// 2026-12-20, the person's rule: only the window's own move reads at the quick pace; another
    /// window's event (something changed behind a still window) reads at the slow pace only.
    #[test]
    fn only_the_windows_own_move_reads_quickly() {
        for run in [0, 3, RUN_MOST, RUN_MOST + 5] {
            assert!(!reads_now(behind_run(run), false), "behind (run {run}): wait for the pace");
            assert!(reads_now(behind_run(run), true), "the pace's timer reads");
        }
        assert!(reads_now(0, false), "the own move (run 0): at once");
    }

    /// What a window's glass is made from: a change under the middle of its client (a video playing
    /// behind it) reads as no change; one under the frame does.
    #[test]
    fn only_the_frames_strips_count_as_a_change() {
        let s = bevel_core::scale::Scale::ONE;
        let (rect, at) = (Rect::new(100, 100, 400, 300), Rect::new(90, 93, 420, 314));
        let fb = Framebuffer::new(at.w, at.h, 0xFF10_2030);
        let base = strips_signature(&fb, at, rect, s);
        let mut middle = fb.clone();
        middle.set(at.w / 2, at.h / 2, 0xFFFF_FFFF);
        assert_eq!(strips_signature(&middle, at, rect, s), base);
        let mut edge = fb.clone();
        edge.set(rect.x - at.x + 1, rect.y - at.y + 1, 0xFFFF_FFFF);
        assert_ne!(strips_signature(&edge, at, rect, s), base);
    }
}
