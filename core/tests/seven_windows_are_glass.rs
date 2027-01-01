//! 2027-01-01, the person: "they should all be glass". Every window of the 7 look in Aero's frame
//! shows in it what its host lays there (`Form::frame_glass_mut`, filled by the bar's `frame_glass` and the
//! folder program's `seven_window` with the screen behind the window); under Basic and Vista nothing of
//! that shows, whatever is laid there and wherever the window stands.

use bevel_core::aero_controls::{self, Glass};
use bevel_core::datetime::{DateTime, DateTimeWindow, Moment};
use bevel_core::delete_confirm::{ConfirmWindow, Question};
use bevel_core::dialog::{Dialog, DialogWindow};
use bevel_core::fb::Framebuffer;
use bevel_core::kit::Form;
use bevel_core::scale::Scale;
use bevel_core::seven::framed::SevenFramed;
use bevel_core::text::Fonts;
use bevel_core::theme::{BarStyle, Depth, Era, VISTA_DIALOGS, WIN7_DIALOGS};

/// Settings as a fresh copy has them, under `style`.
fn values(style: BarStyle, aero: bool) -> bevel_core::properties::Values {
    bevel_core::properties::Values {
        options: Default::default(),
        start: Default::default(),
        era: Era::Win2000,
        colors: Depth::TrueColor,
        scale: Scale::ONE,
        start_with_windows: true,
        clock_offset: 0,
        desktop: false,
        programs: bevel_core::programs::Shown::Everything,
        windows_key: bevel_core::config::WindowsKey::Find,
        win_e_classic: true,
        seven_folders_own: true,
        quick_search_all: false,
        battery_percent: false,
        update_check: true,
        windows_display: false,
        seven_aero: aero,
        seven_color: Default::default(),
        seven_transparency: true,
        xp_upscaled: false,
        seven_upscaled: true,
        seven_smooth_letters: true,
        vista_upscaled: true,
        vista_smooth_letters: true,
        portable: false,
        desktop_shortcuts: false,
        pointers: Default::default(),
        monitor_lines: bevel_core::monitor_lines::Strength::Off,
        folder_tabs: bevel_core::folder::tabs::Place::Off,
        folder_tabs_close: bevel_core::folder::tabs::CloseAt::End,
        bar_style: style,
        quick_launch: false,
        group: true,
    }
}

fn fonts() -> Fonts<'static> {
    Fonts { regular: bevel_core::text::tahoma_cleartype(false), bold: bevel_core::text::tahoma_cleartype(true) }
}

fn one_colour(basic: bool, vista: bool) -> Glass {
    Glass { glass: Framebuffer::new(1, 1, 0xFF6F_8DB4), at: (0, 0), screen: (1, 1), basic, active: true, vista }
}

/// A backdrop that differs at every pixel, made from `seed`.
fn screen(w: i32, h: i32, seed: u32) -> Framebuffer {
    let mut fb = Framebuffer::new(w, h, 0);
    for y in 0..h {
        for x in 0..w {
            fb.set(x, y, 0xFF00_0000 | (((x * 7 + y * 3) as u32 + seed) % 200 * 0x0001_0101));
        }
    }
    fb
}

/// What is asked of each window.
trait Check {
    fn of<F: Form>(&mut self, name: &str, w: F);
}

/// Every window of the 7 look's dress (`dress::under`), by name.
fn every_window(basic: bool, vista: bool, check: &mut impl Check) {
    let f = fonts();
    let g = || one_colour(basic, vista);
    let framed = || Some(g());
    let now = Moment { year: 2026, month: 12, day: 16, hour: 10, minute: 9, second: 30 };
    check.of("Run", SevenFramed::new(DialogWindow::new(Dialog::new_seven_run(), vec!["notepad".into()]), framed()));
    check.of("About", SevenFramed::new(bevel_core::about::AboutWindow::new(Era::Win2000, "1a2b3c4"), framed()));
    let welcome = bevel_core::welcome::Welcome::new(bevel_core::welcome::Answers::default(), Scale::ONE);
    check.of("the welcome", SevenFramed::new(bevel_core::welcome::WelcomeWindow::new(welcome, f.regular), framed()));
    check.of("Quick Search", SevenFramed::new(bevel_core::find::FindWindow::new(Era::Win2000, Vec::new(), true), framed()));
    let dt = DateTime::new(Era::Win2000, now, "Pacific Standard Time".to_string());
    check.of("Date/Time Properties", SevenFramed::new(DateTimeWindow::new(dt, &f), framed()));
    for (name, question, seven) in [
        ("the Size question", Question::KeepSize, false),
        ("Delete", Question::File("Notes".into()), true),
        ("Delete for good", Question::FileForGood("Notes".into()), true),
        ("Delete several for good", Question::SeveralForGood(4), true),
        ("Empty Recycle Bin", Question::EmptySeveral(4), true),
    ] {
        let mut w = ConfirmWindow::new(Era::Win2000, question, true);
        if seven {
            w = w.in_seven(bevel_core::delete_seven::Details::default());
        }
        check.of(name, SevenFramed::new(w, framed()));
    }
    check.of("a message", SevenFramed::new(bevel_core::disk_box::DiskBox::message(Era::Win2000, "Bevel95", "A message.", 1920, f.regular), framed()));
    check.of("the Start menu's Rename", SevenFramed::new(bevel_core::start_item::rename::RenameItem::new("Internet Explorer", true), framed()));
    for (name, sheet) in [("Bevel95 Settings", bevel_core::properties::Sheet::Bevel95), ("Taskbar Properties", bevel_core::properties::Sheet::Taskbar)] {
        let values = values(if vista { BarStyle::Vista } else { BarStyle::Seven }, !basic);
        let mut w = bevel_core::properties::PropertiesWindow::new(bevel_core::properties::Properties::new(sheet, Era::Win2000, values), &f);
        w.seven = Some(g());
        check.of(name, w);
    }
    use bevel_core::seven::shut_down::{Choice, ShutDownWindow};
    check.of("Shut Down Windows", ShutDownWindow::new(Choice::ShutDown, g(), true));
    if !vista {
        check.of("Date and Time", bevel_core::seven::date_time::SevenDateTime::new(now, "(UTC)".into(), None, g()));
        check.of("Taskbar and Start Menu Properties", bevel_core::seven::taskbar_props::SevenTaskbarWindow::new(false, true, g()));
        check.of("Notification Area Icons", bevel_core::seven_notify::NotificationArea::new(g(), Vec::new(), false));
    }
    if !vista && !basic {
        // (Aero's alone: under Basic Windows' own list of networks opens)
        check.of("Connect to a Network", bevel_core::seven::key_dialog::KeyDialog::new("Example", g()));
    }
}

/// The window painted with `glass` laid in its frame, the window at `at` on a screen of `on`.
fn painted<F: Form>(w: &mut F, glass: Framebuffer, at: (i32, i32), on: (i32, i32), vista: bool) -> Framebuffer {
    let size = w.size();
    let g = w.frame_glass_mut().expect("a glass to lay the screen in");
    (g.glass, g.at, g.screen) = (glass, at, on);
    let mut fb = Framebuffer::new(size.0, size.1, 0xFF00_0000);
    aero_controls::dressed(vista, || w.paint(&mut fb, if vista { &VISTA_DIALOGS } else { &WIN7_DIALOGS }, &fonts()));
    fb
}

#[test]
fn every_window_in_aeros_frame_shows_the_screen_behind_it() {
    struct Aero(Vec<String>);
    impl Check for Aero {
        fn of<F: Form>(&mut self, name: &str, mut w: F) {
            w.layout(&fonts());
            let (width, height) = w.size();
            assert!(w.frame_glass().is_some(), "{name}: drawn from Aero's masters above size 1");
            assert!(!w.cut_rows().is_empty(), "{name}: round corners");
            // Laid out again (a clock's second, a typed letter), the glass laid there stays.
            let a = painted(&mut w, screen(width, height, 0), (100, 100), (1920, 1080), false);
            w.layout(&fonts());
            assert_eq!(w.frame_glass().unwrap().glass, screen(width, height, 0), "{name}: the glass is kept");
            let b = painted(&mut w, screen(width, height, 77), (100, 100), (1920, 1080), false);
            let differs = |x0: i32, y0: i32, x1: i32, y1: i32| (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| a.get(x, y) != b.get(x, y)).count();
            let (border, top) = (aero_controls::BORDER, aero_controls::TOP);
            // The caption between the title and the X, both sides and the foot; nothing inside the client.
            assert!(differs(width / 2, 4, width / 2 + 20, top - 4) > 200, "{name}: the caption");
            for (x0, y0, x1, y1) in [(0, top, border, height - border), (width - border, top, width, height - border), (border, height - border, width - border, height)] {
                assert!(differs(x0, y0, x1, y1) as i32 > (x1 - x0) * (y1 - y0) / 2, "{name}: the frame at {x0}, {y0}");
            }
            assert_eq!(differs(border, top, width - border, height - border), 0, "{name}: nothing of it in the client");
            self.0.push(name.into());
        }
    }
    let mut seen = Aero(Vec::new());
    every_window(false, false, &mut seen);
    assert_eq!(seen.0.len(), 19,"{:?}", seen.0);
}

/// Basic's and Vista's frames are opaque: byte for byte the same wherever the window stands and whatever
/// size of screen the host tells it of (before 2027-01-01 it told most windows nothing).
#[test]
fn nothing_changes_under_basic_and_vista() {
    struct Same(bool, usize);
    impl Check for Same {
        fn of<F: Form>(&mut self, name: &str, mut w: F) {
            w.layout(&fonts());
            let (width, height) = w.size();
            let flat = || Framebuffer::new(width, height, 0xFF6F_8DB4);
            let before = painted(&mut w, flat(), (0, 0), (1, 1), self.0);
            let now = painted(&mut w, flat(), (100, 100), (1920, 1080), self.0);
            assert!(before.pixels == now.pixels, "{name}, vista {}", self.0);
            self.1 += 1;
        }
    }
    for (vista, windows) in [(false, 18), (true, 15)] {
        let mut same = Same(vista, 0);
        every_window(true, vista, &mut same);
        assert_eq!(same.1, windows);
    }
}

/// No form can have a glass frame its host is not told of: whoever names its glass (`frame_glass`) lets
/// the host fill it (`frame_glass_mut`), but for the folder windows, whose program reads its own.
#[test]
fn every_form_with_a_glass_frame_lets_its_host_fill_it() {
    let mut stack = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    let (mut forms, mut own) = (0, Vec::new());
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let (named, filled) = (text.matches("fn frame_glass(").count(), text.matches("fn frame_glass_mut(").count());
                forms += named;
                if named != filled {
                    own.push(path.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap().to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    assert!(forms >= 9, "{forms}");
    assert_eq!(own, ["src/folder/mod.rs"]);
}
