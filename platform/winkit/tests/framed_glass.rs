//! Every window in Windows 7's frame has its glass read for it (2027-01-01): the host tells the program's
//! one keeper of each as it opens, moves, grows and goes, without the window asking. The windows here are made
//! off the screen, the keeper is the test's own, and nothing is read or photographed.

use std::cell::RefCell;
use std::ptr::null_mut;

use bevel_core::aero_controls::Glass;
use bevel_core::dialog::{Dialog, DialogWindow, Part};
use bevel_core::fb::Framebuffer;
use bevel_core::kit::Form;
use bevel_core::scale::Scale;
use bevel_core::seven::framed::SevenFramed;
use bevel_winkit::kit::{self, GLASS_PACE, GLASS_TIMER, GlassKeeper, GlassWindow, Hosted, Kind};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_F4;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetWindowRect, MSG, PM_REMOVE, PeekMessageW, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetWindowPos,
    TranslateMessage, WM_KEYDOWN, WM_TIMER,
};

macro_rules! host {
    ($name:ident, $secret:expr) => {
        struct $name(SevenFramed<DialogWindow>);
        impl Hosted for $name {
            type F = SevenFramed<DialogWindow>;
            fn form(&self) -> &Self::F {
                &self.0
            }
            fn form_mut(&mut self) -> &mut Self::F {
                &mut self.0
            }
            fn activate(_part: Part) {}
            fn holds_secret() -> bool {
                $secret
            }
        }
    };
}
host!(Run, false);
host!(Secret, true);

#[derive(Default)]
struct Seen {
    placed: Vec<GlassWindow>,
    moved: Vec<GlassWindow>,
    timers: Vec<usize>,
    closed: Vec<usize>,
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::new(Seen::default());
}

fn seen<R>(f: impl FnOnce(&mut Seen) -> R) -> R {
    SEEN.with(|s| f(&mut s.borrow_mut()))
}

const KEEPER: GlassKeeper = GlassKeeper {
    placed: |w, g| {
        seen(|s| s.placed.push(*w));
        let fits = (g.glass.width, g.glass.height) == w.size;
        g.glass = Framebuffer::new(w.size.0, w.size.1, 0xFF11_2233);
        !fits
    },
    moving: |w| seen(|s| s.moved.push(*w)),
    timer: |_, id, g| {
        seen(|s| s.timers.push(id));
        if id == GLASS_TIMER {
            g.glass.set(3, 3, 0xFF44_5566);
        }
        id == GLASS_TIMER
    },
    closing: |h| seen(|s| s.closed.push(h as usize)),
};

fn pump() {
    let mut msg = MSG::default();
    // SAFETY: this thread's own queue.
    unsafe {
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn run(framed: bool) -> SevenFramed<DialogWindow> {
    let history = (0..20).map(|i| format!("command {i}")).collect();
    let glass = Glass { glass: Framebuffer::new(1, 1, 0xFF6F_8DB4), at: (0, 0), screen: (1, 1), basic: false, active: true, vista: false };
    SevenFramed::new(DialogWindow::new(Dialog::new_seven_run(), history), framed.then_some(glass))
}

fn look(quarters: i32) -> kit::Look {
    kit::Look {
        theme: bevel_core::theme::WIN7_DIALOGS,
        regular: bevel_core::text::tahoma_cleartype(false).clone(),
        bold: bevel_core::text::tahoma_cleartype(true).clone(),
        scale: Scale::from_quarters(quarters),
    }
}

fn height(hwnd: HWND) -> i32 {
    let mut r = RECT::default();
    // SAFETY: our own window; a rectangle that lives through the call.
    unsafe { GetWindowRect(hwnd, &mut r) };
    r.bottom - r.top
}

#[test]
fn the_host_tells_the_keeper_of_every_window_in_the_glass_frame() {
    bevel_core::aero_controls::set_upscaled(true);
    kit::keep_glass(KEEPER);
    for quarters in [4, 6, 8] {
        seen(|s| *s = Seen::default());
        let hwnd = kit::open_as(Kind::Tool, Run(run(true)), look(quarters), |_, _| (-6000, -6000)).expect("the window");
        let (size, scale) = (kit::with::<Run, _>(|h| h.form().frame_glass().map(|g| (g.glass.width, g.glass.height))).flatten().unwrap(), Scale::from_quarters(quarters));
        seen(|s| {
            let first = s.placed.first().expect("told as it opened, before it showed");
            assert_eq!((first.hwnd, first.size, first.secret), (hwnd, size, false), "{quarters}/4: its glass fits");
            assert_eq!((first.frame.x, first.frame.y, first.frame.w, first.frame.h), (0, 0, scale.len(size.0), scale.len(size.1)));
        });
        pump();
        // A new glass, and the word to read the next: both reach the keeper, not the window.
        // SAFETY: plain messages to our own window.
        unsafe {
            SendMessageW(hwnd, WM_TIMER, GLASS_TIMER, 0);
            SendMessageW(hwnd, WM_TIMER, GLASS_PACE, 0);
        }
        assert_eq!(seen(|s| s.timers.clone()), [GLASS_TIMER, GLASS_PACE]);
        assert_eq!(kit::with::<Run, _>(|h| h.form().frame_glass().unwrap().glass.get(3, 3)), Some(0xFF44_5566));
        // It moves.
        seen(|s| s.moved.clear());
        // SAFETY: our own window, moved off the screen still.
        unsafe { SetWindowPos(hwnd, null_mut(), -5900, -5950, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
        assert!(seen(|s| s.moved.iter().any(|w| w.hwnd == hwnd && w.size == size)), "{quarters}/4: told of its move");
        // Its list opens above the field and past the window: the glass is the framed window's alone, not
        // the larger one's that holds the list too (before, Run's would have been read for the list as well).
        // (as at the foot of a screen that ends above these windows off every screen)
        kit::with::<Run, _>(|h| h.0.inner.screen_bottom = -9000);
        let plain = height(hwnd);
        // SAFETY: a key to our own window.
        unsafe { SendMessageW(hwnd, WM_KEYDOWN, usize::from(VK_F4), 0) };
        assert!(height(hwnd) > plain, "the list reaches past the window");
        let last = seen(|s| *s.placed.last().unwrap());
        assert_eq!((last.size, last.frame.w, last.frame.h), (size, scale.len(size.0), scale.len(size.1)), "{quarters}/4");
        assert!(last.frame.y > 0 && last.frame.y + last.frame.h <= height(hwnd), "{quarters}/4: under the list: {last:?}");
        // Another colour chosen in Bevel95 Settings while it is open.
        let before = seen(|s| s.placed.len());
        kit::glass_changed();
        assert_eq!(seen(|s| s.placed.len()), before + 1);
        kit::close::<Run>();
        assert!(seen(|s| s.closed.contains(&(hwnd as usize))), "told before it goes");
        pump();
    }

    // A window that holds a secret says so; one without the frame is none of the keeper's.
    seen(|s| *s = Seen::default());
    kit::open_as(Kind::Tool, Secret(run(true)), look(4), |_, _| (-6000, -6000)).expect("the window");
    assert!(seen(|s| s.placed.iter().all(|w| w.secret) && !s.placed.is_empty()));
    kit::close::<Secret>();
    seen(|s| *s = Seen::default());
    let hwnd = kit::open_as(Kind::Tool, Run(run(false)), look(4), |_, _| (-6000, -6000)).expect("the window");
    // SAFETY: a plain message to our own window.
    unsafe { SendMessageW(hwnd, WM_TIMER, GLASS_TIMER, 0) };
    assert!(seen(|s| s.placed.is_empty() && s.moved.is_empty() && s.timers.is_empty()));
    kit::close::<Run>();
    pump();
}
