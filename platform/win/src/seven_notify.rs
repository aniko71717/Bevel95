//! Windows 7's Notification Area Icons is an ordinary, modeless window.
//! Keep the identity of each row while it is open. A program can remove,
//! replace or move its icon before the person presses OK.
use bevel_core::language::tr;
use bevel_core::seven_notify::{NotificationArea, Part, Row};
use bevel_core::tray_choice::Identity;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
};

use crate::bar::with_app;
use crate::frame_glass::{GLASS_PACE, GLASS_TIMER, Slot};
use crate::kit::{self, Hosted, Kind};
use crate::notify_window::{LATE_TIMER, Late};
use crate::properties_window::SettingsHost;
use crate::seven_taskbar_window::SevenTaskbarHost;

struct SevenNotifyHost {
    form: NotificationArea,
    identities: Vec<(Identity, String)>,
    sheets: [Option<HWND>; 2],
    late: Late,
}

impl SevenNotifyHost {
    /// Takes up the larger pictures that arrived; true if any did.
    fn take_pictures(&mut self) -> bool {
        let arrived = self.late.take();
        let any = !arrived.is_empty();
        for (i, picture) in arrived {
            self.form.set_picture(i, picture);
        }
        any
    }
}

// A sheet that opened this window would otherwise stay in front of it.
// Remember only our own topmost sheets. Do not raise a replacement window
// or one another dialog (e.g. Mouse Properties) had already lowered.
fn sheets() -> [Option<HWND>; 2] {
    [kit::hwnd::<SettingsHost>(), kit::hwnd::<SevenTaskbarHost>()]
}

fn set_above(hwnd: HWND, above: bool) -> bool {
    let place = if above { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: the caller matched this handle with one of our open sheets.
    if unsafe { SetWindowPos(hwnd, place, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE) } == 0 {
        crate::log::log_win32("Notification Area Icons: sheet order");
        return false;
    }
    true
}

fn restore(previous: [Option<HWND>; 2]) {
    for (old, now) in previous.into_iter().zip(sheets()) {
        if let Some(hwnd) = old.filter(|&h| Some(h) == now) {
            set_above(hwnd, true);
        }
    }
}

fn lower_sheets() -> [Option<HWND>; 2] {
    sheets().map(|sheet| sheet.filter(|&hwnd| kit::above_every_window(hwnd) && set_above(hwnd, false)))
}

fn row_name(icon: &crate::tray_choice::Listed) -> String {
    if icon.system {
        if icon.who == Identity::own(crate::bar::NETWORK_KEY.1) {
            tr("Network").into()
        } else if icon.who == Identity::own(crate::bar::POWER_KEY.1) {
            tr("Power").into()
        } else {
            tr("Volume").into()
        }
    } else if icon.name.trim().is_empty() {
        icon.shown_name()
    } else {
        icon.name.clone()
    }
}

impl Hosted for SevenNotifyHost {
    type F = NotificationArea;

    fn form(&self) -> &NotificationArea {
        &self.form
    }

    fn form_mut(&mut self) -> &mut NotificationArea {
        &mut self.form
    }

    fn activate(part: Part) {
        match part {
            Part::Ok => {
                let Some((changes, all, changed)) = kit::with::<Self, _>(|host| {
                    let updates = host
                        .form
                        .changes()
                        .map(|(i, choice)| {
                            let (id, name) = &host.identities[i];
                            (id.clone(), name.clone(), choice)
                        })
                        .collect::<Vec<_>>();
                    (updates, host.form.always(), host.form.always_changed())
                }) else {
                    return;
                };
                let all = if changed { all } else { crate::tray_choice::always_show() };
                if (!changed && changes.is_empty())
                    || crate::notify_window::saved(crate::tray_choice::set_seven(&changes, all))
                {
                    close();
                }
            }
            Part::Restore => kit::update::<Self>(|h| h.form.restore_defaults()),
            Part::Close | Part::Cancel => close(),
            _ => {}
        }
    }

    // Under Aero the frame shows the screen behind it, by the rules of the two sheets and Quick
    // Search (`frame_glass`): read as it opens, moves, or something behind it changes.
    fn created(hwnd: HWND) {
        Self::placement_changed(hwnd);
    }
    fn placement_changed(hwnd: HWND) {
        if let Some(look) = kit::look_of::<Self>() {
            kit::update::<Self>(|h| Slot::NotificationArea.refresh(hwnd, Some(h.form.glass_mut()), look.scale));
        }
    }
    fn moving(hwnd: HWND) {
        Slot::NotificationArea.moving(hwnd);
    }
    fn closing(&mut self, hwnd: HWND) {
        Slot::NotificationArea.close(hwnd);
        Late::forget();
    }
    fn timers() -> &'static [(usize, u32)] {
        &[LATE_TIMER]
    }
    fn timer_needed(&self, id: usize) -> bool {
        id != LATE_TIMER.0 || self.late.waiting()
    }
    fn glass_timer(id: usize) -> bool {
        id == GLASS_TIMER
    }
    fn timer(&mut self, id: usize) -> bool {
        if id == LATE_TIMER.0 {
            return self.take_pictures();
        }
        let Some(hwnd) = kit::hwnd::<Self>() else { return false };
        if id == GLASS_PACE {
            Slot::NotificationArea.pace(hwnd);
        }
        id == GLASS_TIMER && Slot::NotificationArea.take(hwnd, Some(self.form.glass_mut()))
    }

    fn closed(&mut self) {
        restore(self.sheets);
    }
}

pub fn open() {
    if crate::welcome_window::in_the_way() {
        return;
    }
    let Some(era) = with_app(|app| app.seven_style().then_some(app.era)).flatten() else { return };
    if let Some(hwnd) = kit::hwnd::<SevenNotifyHost>() {
        // A sheet may have opened in front since the previous visit.
        let lowered = lower_sheets();
        if kit::with::<SevenNotifyHost, _>(|host| {
            for (slot, new) in host.sheets.iter_mut().zip(lowered) {
                *slot = new.or(*slot);
            }
        })
        .is_none()
        {
            restore(lowered);
            return;
        }
        crate::util::come_forward(hwnd);
        return;
    }
    let (Some(glass), Some(look)) = (kit::seven_glass(), kit::look_framed(true)) else { return };
    let (icons, _) = crate::notify_window::listed(era);
    let late = Late::new(&icons, crate::find_window::sharp_side(true).map(|(side, _)| side));
    let (rows, identities) = icons
        .into_iter()
        .map(|icon| {
            let row = Row {
                name: row_name(&icon),
                tip: icon.tip.split_whitespace().collect::<Vec<_>>().join(" "),
                picture: icon.picture,
                system: icon.system,
                choice: icon.choice,
            };
            (row, (icon.who, icon.name))
        })
        .unzip();
    let form = NotificationArea::new(glass, rows, crate::tray_choice::always_show());
    let sheets = lower_sheets();
    let place = |w: i32, h: i32| {
        with_app(|app| {
            let m = app.monitor;
            (m.left + (m.right - m.left - w).max(0) / 2, m.top + (app.bar_top_on_screen() - m.top - h).max(0) / 2)
        })
        .unwrap_or((0, 0))
    };
    let mut host = SevenNotifyHost { form, identities, sheets, late };
    host.take_pictures();
    if kit::open_as(Kind::Window, host, look, place).is_none() {
        restore(sheets);
        crate::log::log("Notification Area Icons could not be opened");
    }
}

/// A look change or shutdown discards pending choices just like Cancel.
pub fn close() {
    kit::close::<SevenNotifyHost>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevel_core::aero_controls::Glass;
    use bevel_core::fb::Framebuffer;
    use bevel_core::kit::Form;

    /// 2027-01-01 (the person's photograph: a plain frame under Aero): the window's frame takes the
    /// glass read behind it, and the window is an ordinary one.
    #[test]
    fn the_frame_takes_the_glass_read_behind_it_and_the_window_is_not_topmost() {
        let glass = |color, active| Glass {
            glass: Framebuffer::new(4, 4, color),
            at: (0, 0),
            screen: (1920, 1080),
            basic: false,
            active,
            vista: false,
        };
        let form = NotificationArea::new(glass(0xFF11_1111, false), Vec::new(), false);
        let mut host = SevenNotifyHost { form, identities: Vec::new(), sheets: [None; 2], late: Late::default() };
        assert!(SevenNotifyHost::glass_timer(GLASS_TIMER), "a new glass alone is told from any other change");
        assert!(crate::frame_glass::hand_over(host.form.glass_mut(), Some(glass(0xFF22_3344, true))));
        let now = host.form().frame_glass().expect("the 7 frame's glass");
        assert_eq!((now.glass.get(2, 2), now.active), (0xFF22_3344, false), "the new glass, still behind");
        assert!(!host.timer_needed(LATE_TIMER.0), "nothing waited for: no timer runs");
        let (ex, _, owner) = kit::styles(&Kind::Window);
        assert!(ex & windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST == 0 && owner.is_null());
    }

    /// The store is asked for each remembered program's picture at the size really drawn, and never
    /// for a running program's (the bar has it), one on the network, or at size 1.
    #[test]
    fn a_remembered_program_s_picture_is_asked_for_at_the_size_drawn() {
        use bevel_core::scale::Scale;
        let listed = |program: &str, running: bool| crate::tray_choice::Listed {
            who: Identity::new(program, [0; 16], 1),
            picture: None,
            name: String::new(),
            running,
            system: false,
            choice: bevel_core::tray_choice::Choice::Default,
            tip: String::new(),
        };
        let icons = [listed(r"D:\Home\Runs.exe", true), listed(r"D:\Home\Mail.exe", false), listed(r"\\server\share\Tool.exe", false)];
        for (quarters, side) in [(5, 20), (6, 24), (8, 32), (12, 48)] {
            let late = Late::new(&icons, Some(Scale::from_quarters(quarters).len(16)));
            assert_eq!(late.asked(), [(r"D:\Home\Mail.exe".to_string(), side)], "{quarters}/4");
        }
        assert!(!Late::new(&icons, None).waiting(), "size 1: nothing larger");
    }
}
