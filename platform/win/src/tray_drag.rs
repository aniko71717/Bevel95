//! Windows 7's notification icons dragged (GitHub issue 13): an icon of another program held with
//! the left button on the bar or in the box of hidden icons, moved past the threshold, follows the
//! pointer (the window holding it then has the mouse); over the arrow the box opens; let go, it
//! lands where `bevel_core::seven::tray_drag::landing` says: from the box onto the bar it shows
//! ("Show icon and notifications"), from the bar into the box it hides ("Only show
//! notifications"), and within either it takes its new place. The choice and the order are kept
//! with the other choices (`tray_choice::dragged`). Let go anywhere else, at Esc or when another
//! window takes the mouse, it goes back.

use std::cell::RefCell;
use std::ptr::{null, null_mut};

use bevel_core::fb::{Framebuffer, Icon, Rect};
use bevel_core::seven::tray_drag::{self as rules, Place};
use bevel_core::tray_choice::Identity;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_TOPMOST, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SetWindowPos, ShowWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::log::{log, log_win32};
use crate::tray::Key;
use crate::util::wide;

const GHOST_CLASS: &str = "Bevel95.TrayDrag";

/// An icon held (`ghost` once dragged).
struct Drag {
    key: Key,
    from: Place,
    /// A program can replace its icon while the button is down.
    who: Option<Identity>,
    /// The window the press went to (the bar or the box): it has the mouse during the drag.
    owner: HWND,
    start: POINT,
    /// The icon's picture on the screen when it was pressed.
    icon: Rect,
    picture: Option<Icon>,
    /// The window showing the icon at the pointer.
    ghost: Option<HWND>,
    /// The window showing the insertion mark (hidden off the bar and the box).
    mark: Option<HWND>,
}

thread_local! {
    static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
    /// The icon whose press came up without a drag: its program has not heard of the press yet.
    static HELD: std::cell::Cell<Option<Key>> = const { std::cell::Cell::new(None) };
}

/// Whether the press on `key` that just came up was held back from its program (`press`): the
/// caller then tells it of the press before the release, both at once, as Windows 7 does.
pub fn take_held(key: Key) -> bool {
    HELD.with(|h| h.take()) == Some(key)
}

/// The left button went down at `at` (screen) on the icon `key` of the bar or the box, shown at
/// `icon` (screen): followed until it comes up. Its program hears nothing of the press yet:
/// Windows 7 tells it of the button going down only at the release, with the release, and of
/// neither after a drag (measured 2026-12-10 with a version 0 and a version 4 icon, a click, a
/// press held 1.5 s and a drag: WM_LBUTTONDOWN, WM_LBUTTONUP and NIN_SELECT all at the release).
/// The caller leaves out `tray::mouse_down`; `take_held` says when to send it.
pub fn press(owner: HWND, key: Key, from: Place, at: POINT, icon: Rect) {
    cancel();
    let source = crate::tray::shown().into_iter().find(|i| i.key() == key);
    let who = crate::tray_choice::own_identity(key).or_else(|| source.as_ref().and_then(crate::tray_choice::identity));
    let picture = crate::bar::own_picture(key).or_else(|| crate::bar::larger_tray_picture(key)).or_else(|| source.and_then(|i| i.picture));
    DRAG.with(|d| *d.borrow_mut() = Some(Drag { key, from, who, owner, start: at, icon, picture, ghost: None, mark: None }));
}

/// The pointer moved to `at` (screen), `down` whether the left button is still down. True while an
/// icon is dragged: the window does nothing else with the move.
pub fn moved(at: POINT, down: bool) -> bool {
    let Some((live, start, owner, icon)) = DRAG.with(|d| d.borrow().as_ref().map(|d| (d.ghost.is_some(), d.start, d.owner, d.icon))) else {
        return false;
    };
    if !down {
        // Its release went elsewhere (the pointer is not captured before the drag).
        return cancel();
    }
    if !live {
        // An unnamed program still gets a click but has no choice or order we could save.
        if !DRAG.with(|d| d.borrow().as_ref().is_some_and(|d| d.who.is_some())) {
            return false;
        }
        let t = rules::THRESHOLD;
        if (at.x - start.x).abs() <= t && (at.y - start.y).abs() <= t {
            return false;
        }
        // Creating a window can let messages in. Never keep a borrow of DRAG across it.
        let Some(ghost) = new_ghost(icon) else {
            DRAG.with(|d| d.borrow_mut().take());
            return true;
        };
        let mark = new_ghost(icon);
        let held = DRAG.with(|d| {
            let mut d = d.borrow_mut();
            let Some(d) = d.as_mut().filter(|d| d.owner == owner && d.ghost.is_none()) else { return false };
            (d.ghost, d.mark) = (Some(ghost), mark);
            true
        });
        if !held {
            destroy(ghost, mark);
            return false;
        }
        // SetCapture may synchronously cancel the drag or give the mouse to another window.
        // SAFETY: the window that received the press.
        let captured = unsafe {
            SetCapture(owner);
            GetCapture() == owner
        };
        let active = DRAG.with(|d| d.borrow().as_ref().is_some_and(|d| d.owner == owner && d.ghost == Some(ghost)));
        if !active {
            return true;
        }
        if !captured {
            cancel();
            return true;
        }
        crate::keys::set_dragging(true);
        crate::bar::box_hover(None);
        crate::bar::box_press();
    }
    follow(at);
    true
}

/// The ghost at the pointer; over the arrow, the box opens.
fn follow(at: POINT) {
    let Some((ghost, place, from)) = DRAG.with(|d| {
        let d = d.borrow();
        let d = d.as_ref()?;
        let place = rules::ghost_at(at.x, at.y, d.icon.w, d.icon.h);
        Some((d.ghost?, place, d.from))
    }) else {
        return;
    };
    if let Some(pic) = DRAG.with(|d| d.borrow().as_ref().map(|d| ghost_picture(d.picture.as_ref(), place.w))) {
        let coverage = crate::layered::coverage_of(place.w, place.h, |fb| fb.draw_icon(&pic, 0, 0));
        let mut over_black = Framebuffer::new(place.w, place.h, 0xFF00_0000);
        over_black.draw_icon(&pic, 0, 0);
        crate::layered::present_faded(ghost, place, &over_black, &coverage, rules::GHOST_ALPHA);
    }
    show_mark(at, ghost);
    let over_arrow = crate::bar::tray_on_screen().and_then(|(_, arrow, _)| arrow).is_some_and(|a| a.contains(at.x, at.y));
    if from == Place::Bar && over_arrow && !crate::tray_box::is_open() && !crate::tray_choice::always_show() {
        crate::tray_box::open(crate::bar::BAR_HWND.load(std::sync::atomic::Ordering::SeqCst) as HWND);
        // The box opened above it: the icon stays on top.
        // SAFETY: our own window.
        unsafe { SetWindowPos(ghost, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        show_mark(at, ghost);
    }
}

/// A landing, its insertion mark, the bar's icons and the box's.
type Landed = (rules::Landing, Option<Rect>, Vec<Key>, Vec<Key>);

/// Where the dragged icon would land on screen, leaving it out of the insertion count.
fn landing_at(key: Key, at: POINT) -> Option<Landed> {
    let (well, arrow, row) = crate::bar::tray_on_screen()?;
    let others = |cells: &[(Key, Rect)]| -> Vec<Rect> { cells.iter().filter(|(k, _)| *k != key).map(|(_, r)| *r).collect() };
    let open = crate::tray_box::icons_on_screen().map(|(window, cells)| (window, others(&cells)));
    let on_bar = others(&row);
    let to = rules::landing(at.x, at.y, well, arrow, &on_bar, open.as_ref().map(|(w, c)| (*w, &c[..])))?;
    // Also refuse a drop over a box still awaiting repaint after Always show all was ticked.
    if to.place == Place::Box && crate::tray_choice::always_show() {
        return None;
    }
    let among = if to.place == Place::Bar { on_bar } else { open.map(|(_, c)| c).unwrap_or_default() };
    let mark = rules::drop_mark(to, &among, well, arrow.filter(|_| row.is_empty()));
    Some((to, mark, row.iter().map(|(k, _)| *k).collect(), crate::bar::tray_hidden()))
}

/// The insertion mark where the icon would land (none off the bar and the box): black in the
/// box; on the bar's glass, where Windows 7's black lets the glass show, a light blue.
fn show_mark(at: POINT, ghost: HWND) {
    let Some((key, mark)) = DRAG.with(|d| d.borrow().as_ref().and_then(|d| Some((d.key, d.mark?)))) else {
        return;
    };
    let place = landing_at(key, at).and_then(|(to, mark, ..)| Some((to.place, mark?)));
    let Some((place, r)) = place else {
        // SAFETY: our own window.
        unsafe { ShowWindow(mark, SW_HIDE) };
        return;
    };
    let (color, alpha) = rules::mark_ink(place, crate::bar::aero_now());
    let draw = |fb: &mut Framebuffer| rules::paint_mark(fb, color);
    let coverage = crate::layered::coverage_of(r.w, r.h, draw);
    let mut over_black = Framebuffer::new(r.w, r.h, 0xFF00_0000);
    draw(&mut over_black);
    crate::layered::present_faded(mark, r, &over_black, &coverage, alpha);
    // SAFETY: our two windows. The I-beam sits just behind the half-transparent copy.
    unsafe {
        ShowWindow(mark, SW_SHOWNOACTIVATE);
        SetWindowPos(mark, ghost, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

fn ghost_picture(picture: Option<&Icon>, side: i32) -> Icon {
    match picture {
        Some(p) if (p.width, p.height) == (side, side) => p.clone(),
        Some(p) => p.downscaled(side),
        None => Icon { width: side, height: side, pixels: vec![0; (side * side).max(0) as usize] },
    }
}

/// The see-through window the dragged icon shows in (the pointer goes through it).
fn new_ghost(icon: Rect) -> Option<HWND> {
    let class = wide(GHOST_CLASS);
    // SAFETY: a class with Windows' own procedure (a second registration fails harmlessly); the
    // window is destroyed when the drag ends.
    let hwnd = unsafe {
        let wc = WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), lpszClassName: class.as_ptr(), ..Default::default() };
        RegisterClassW(&wc);
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        CreateWindowExW(style, class.as_ptr(), null(), WS_POPUP, icon.x, icon.y, icon.w, icon.h, null_mut(), null_mut(), null_mut(), null())
    };
    if hwnd.is_null() {
        log_win32("CreateWindowExW (a dragged notification icon)");
        return None;
    }
    // SAFETY: our own window.
    unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    Some(hwnd)
}

fn destroy(ghost: HWND, mark: Option<HWND>) {
    // SAFETY: the two windows created for this drag.
    unsafe {
        DestroyWindow(ghost);
        if let Some(mark) = mark {
            DestroyWindow(mark);
        }
    }
}

/// Ends the drag: the ghost goes, the mouse is given back. Returns the drag if an icon was dragged.
fn end() -> Option<Drag> {
    let d = DRAG.with(|d| d.borrow_mut().take())?;
    let ghost = d.ghost?;
    crate::keys::set_dragging(false);
    destroy(ghost, d.mark);
    // SAFETY: the mouse is given back only if the drag still has it.
    unsafe {
        if GetCapture() == d.owner {
            ReleaseCapture();
        }
    }
    Some(d)
}

/// A press in a box that closes before capture must not start dragging on the bar.
/// Closing a destination box leaves a drag that started on the bar alone.
pub fn box_closed(hwnd: HWND) {
    if DRAG.with(|d| d.borrow().as_ref().is_some_and(|d| d.from == Place::Box && d.owner == hwnd)) {
        cancel();
    }
}

/// Esc, or another window took the mouse: the icon goes back. True if an icon was dragged.
pub fn cancel() -> bool {
    HELD.with(|h| h.set(None));
    let ended = end().is_some();
    if ended {
        log("notification area: a drag of an icon ended without a drop; it went back");
    }
    ended
}

fn current_identity(key: Key) -> Option<Identity> {
    crate::tray_choice::own_identity(key).or_else(|| crate::tray::shown().iter().find(|i| i.key() == key).and_then(crate::tray_choice::identity))
}

/// The left button came up at `at` (screen). True consumes a drag or a stale press. A valid click
/// continues to the owner window for its usual hit test and program callback.
pub fn release(at: POINT) -> bool {
    HELD.with(|h| h.set(None));
    if let Some(click) = DRAG.with(|d| d.borrow_mut().take_if(|d| d.ghost.is_none())) {
        // Never forward the deferred press or release to the new owner of a reused key.
        // Two unknown identities still allow an ordinary click on an unnamed program.
        if click.who != current_identity(click.key) {
            return true;
        }
        HELD.with(|h| h.set(Some(click.key)));
        return false;
    }
    let Some(d) = end() else {
        return false;
    };
    let Some((to, _, bar, boxed)) = landing_at(d.key, at) else {
        log("notification area: an icon was let go off the bar and the box; it went back");
        return true;
    };
    let source = if d.from == Place::Bar { &bar } else { &boxed };
    if !source.contains(&d.key) || d.who.is_none() || d.who != current_identity(d.key) {
        return true;
    }
    let (bar_now, box_now) = rules::moved(&bar, &boxed, &d.key, to);
    if (&bar_now, &box_now) == (&bar, &boxed) {
        return true;
    }
    // Windows 7's system icons (Bevel95's own, the volume) show unless dragged into the box.
    let system = crate::bar::own_picture(d.key).is_some();
    let choice = rules::choice_after_drop(d.from, to.place, system);
    let order: Vec<Key> = bar_now.into_iter().chain(box_now).collect();
    // end() has already destroyed both drag windows and released the mouse.
    if crate::notify_window::saved(crate::tray_choice::dragged(d.key, choice, &order)) {
        log(match (d.from, to.place) {
            (Place::Box, Place::Bar) => "notification area: an icon was dragged out of the box onto the bar",
            (Place::Bar, Place::Box) => "notification area: an icon was dragged into the box",
            _ => "notification area: an icon was dragged to another place",
        });
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replaced_owner_does_not_get_the_deferred_click() {
        let key = crate::bar::NETWORK_KEY;
        let at = POINT::default();
        press(null_mut(), key, Place::Bar, at, Rect::new(0, 0, 16, 16));
        DRAG.with(|d| d.borrow_mut().as_mut().unwrap().who = Some(Identity::own(crate::bar::POWER_KEY.1)));
        assert!(release(at));
        assert!(!take_held(key));
        press(null_mut(), key, Place::Bar, at, Rect::new(0, 0, 16, 16));
        assert!(!release(at));
        assert!(take_held(key));
    }

    #[test]
    fn only_the_source_box_closing_cancels_the_pending_press() {
        let key = crate::bar::NETWORK_KEY;
        let at = POINT::default();
        press(null_mut(), key, Place::Box, at, Rect::new(0, 0, 16, 16));
        box_closed(null_mut());
        assert!(DRAG.with(|d| d.borrow().is_none()));
        press(null_mut(), key, Place::Bar, at, Rect::new(0, 0, 16, 16));
        box_closed(null_mut());
        assert!(!release(at));
        assert!(take_held(key));
    }

    #[test]
    fn an_unnamed_icon_can_be_clicked_but_never_dragged() {
        let key = (-97, 0);
        let at = POINT::default();
        press(null_mut(), key, Place::Box, at, Rect::new(0, 0, 16, 16));
        assert!(!moved(POINT { x: 20, y: 0 }, true));
        assert!(!release(at));
        assert!(take_held(key));
    }
}
