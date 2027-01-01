//! Vista's Taskbar and Notification Area pages. The sheet applies taskbar
//! settings through the same path as the other looks and system icons
//! through the same list as Customize Notification Icons.

use bevel_core::tray_choice::{Choice, Identity};
use bevel_core::vista_taskbar::{Part, Settings, VistaTaskbarWindow};

use crate::bar::{NETWORK_KEY, POWER_KEY, with_app};
use crate::kit::{self, Hosted};

struct VistaTaskbarHost {
    form: VistaTaskbarWindow,
    system: [Option<(Identity, String)>; 3],
}

impl Hosted for VistaTaskbarHost {
    type F = VistaTaskbarWindow;
    fn form(&self) -> &Self::F {
        &self.form
    }
    fn form_mut(&mut self) -> &mut Self::F {
        &mut self.form
    }
    fn activate(part: Part) {
        match part {
            Part::Ok => {
                if apply() {
                    close();
                }
            }
            Part::Apply => {
                apply();
            }
            Part::Cancel | Part::Close => close(),
            Part::Customize => {
                if let Some(owner) = kit::hwnd::<VistaTaskbarHost>() {
                    crate::notify_window::open_for(owner);
                }
            }
            Part::Link => crate::window_list::launch(bevel_core::dress::SUPPORT),
            _ => {}
        }
    }
}

fn apply() -> bool {
    let Some(Some((opened, current, icons))) = kit::with::<VistaTaskbarHost, _>(|h| {
        let (opened, current) = h.form.changes()?;
        let mut icons = Vec::new();
        for (i, id) in h.system.iter().enumerate() {
            if opened.system[i] != current.system[i]
                && let Some((who, name)) = id
                && let Some(on) = current.system[i]
            {
                icons.push((who.clone(), name.clone(), if on { Choice::Show } else { Choice::Hide }));
            }
        }
        Some((opened, current, icons))
    }) else {
        return true;
    };

    // Do not hold a borrow of the window when changing the bar.
    let Some((mut values, _)) = crate::properties_window::current_values() else { return false };
    if !icons.is_empty() && !crate::notify_window::saved(crate::tray_choice::set(&icons)) {
        return false;
    }
    let before = values;
    current.merge(opened, &mut values);
    if before != values {
        crate::bar::apply_properties(values, false, false);
    }
    kit::update::<VistaTaskbarHost>(|h| h.form.applied());
    true
}

pub fn open() {
    if let Some(hwnd) = kit::hwnd::<VistaTaskbarHost>() {
        crate::util::come_forward(hwnd);
        return;
    }
    let Some(glass) = kit::seven_glass().filter(|g| g.vista) else { return };
    let Some((values, era)) = crate::properties_window::current_values() else { return };
    let mut system = [None, None, None];
    let mut checked = [None; 3];
    for row in crate::notify_window::listed(era).0.into_iter().filter(|l| l.system && l.running) {
        let i = if row.who == Identity::own(NETWORK_KEY.1) {
            1
        } else if row.who == Identity::own(POWER_KEY.1) {
            2
        } else {
            0
        };
        checked[i] = Some(row.choice != Choice::Hide);
        system[i] = Some((row.who, row.name));
    }
    let form = VistaTaskbarWindow::new(Settings::read(&values, checked), glass);
    kit::open_seven_window(VistaTaskbarHost { form, system }, |_, h| {
        with_app(|app| (app.monitor.left, (app.bar_top_on_screen() - h - app.scale.len(4)).max(app.monitor.top)))
            .unwrap_or((0, 0))
    });
}

pub fn close() {
    kit::close::<VistaTaskbarHost>();
}
