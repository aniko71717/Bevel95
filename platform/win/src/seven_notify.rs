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
use crate::kit::{self, Hosted, Kind};
use crate::properties_window::SettingsHost;
use crate::seven_taskbar_window::SevenTaskbarHost;

struct SevenNotifyHost {
    form: NotificationArea,
    identities: Vec<(Identity, String)>,
    sheets: [Option<HWND>; 2],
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
    if kit::open_as(Kind::Window, SevenNotifyHost { form, identities, sheets }, look, place).is_none() {
        restore(sheets);
        crate::log::log("Notification Area Icons could not be opened");
    }
}

/// A look change or shutdown discards pending choices just like Cancel.
pub fn close() {
    kit::close::<SevenNotifyHost>();
}
