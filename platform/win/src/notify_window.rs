//! The windows that choose which notification icons show (GitHub issue 13): Bevel95's own
//! Notification Icons (`bevel_core::notify_icons`), opened by Bevel95 Settings' Customize... in the
//! classic looks and under the 7 style (and by the 7 box's "Customize..." line, over Bevel95
//! Settings opened on its Taskbar page). Each row is an icon now present or one remembered whose
//! program is not running (`tray_choice::listed`); OK and Apply hand the changed rows to
//! `tray_choice::set`, which keeps them and paints the bar again at once.

use bevel_core::notify_icons::{NotifyIconsWindow, Part, Row};
use bevel_core::seven::framed::SevenFramed;
use bevel_core::tray_choice::{Choice, Identity, Rule};
use bevel_core::xp_notify::{Part as XpPart, Row as XpRow, XpNotifyWindow};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

use crate::bar::with_app;
use crate::kit::{self, Hosted};
use crate::log::log;
use crate::properties_window::SheetHost;
use crate::{tray, tray_choice};

/// One snapshot of the icons and their current tooltips, shared by every list.
/// A changing battery percentage or network name must never become a saved name.
pub fn listed(era: bevel_core::theme::Era) -> (Vec<tray_choice::Listed>, usize) {
    let (mut others, unknown) = tray_choice::listed(era);
    let mut rows = Vec::new();
    for (key, picture, tip) in crate::bar::own_indicators() {
        if let Some(who) = tray_choice::own_identity(key) {
            rows.push(tray_choice::Listed {
                who, name: String::new(), system: true, tip, picture: Some(picture),
                choice: tray_choice::own_choice(key).0, running: true,
            });
        } else if let Some(volume) = others.iter_mut().find(|row| row.system) {
            volume.picture = Some(picture);
            volume.tip = tip;
        }
    }
    rows.append(&mut others);
    (rows, unknown)
}

/// Short-lived click destination, separate from a saved choice.
#[derive(Clone, Debug)]
pub struct Target {
    pub key: tray::Key,
    who: Identity,
}

impl Target {
    pub fn still_hidden(&self) -> bool {
        if !with_app(|app| app.hidden_in_classic().contains(&self.key)).unwrap_or(false) {
            return false;
        }
        if let Some(who) = tray_choice::own_identity(self.key) {
            return self.who == who && tray_choice::own_choice(self.key).0 == Choice::Hide;
        }
        tray::shown().iter().any(|icon| {
            icon.key() == self.key && tray_choice::identity(icon).as_ref() == Some(&self.who)
                && tray_choice::choice_of(icon) == Some(Choice::Hide)
        })
    }
}

/// Keep only icons Windows still shows. A newly arrived icon cannot take over an
/// old menu row, even if it occupies the same position on the bar.
pub fn hidden_menu() -> Option<(Vec<Target>, bevel_core::paint::Menu)> {
    use bevel_core::notify_icons::area;
    let keys = with_app(|app| app.hidden_in_classic().to_vec())?;
    let own = crate::bar::own_indicators();
    let icons = tray::shown();
    let mut targets = Vec::new();
    let mut rows = Vec::new();
    for key in keys {
        let (who, label, picture) = if let Some((_, picture, tip)) = own.iter().find(|i| i.0 == key) {
            let who = tray_choice::own_identity(key).or_else(|| icons.iter().find(|i| i.key() == key).and_then(tray_choice::identity));
            let Some(who) = who else { continue };
            (who, area::menu_label(tip, ""), Some(picture.clone()))
        } else {
            let Some(icon) = icons.iter().find(|i| i.key() == key) else { continue };
            let Some(who) = tray_choice::identity(icon) else { continue };
            // (the program's name is read from its file: only when there is no tooltip)
            let name = if icon.tip.trim().is_empty() { tray_choice::name_of(&who.program) } else { String::new() };
            let label = area::menu_label(&icon.tip, &name);
            (who, label, icon.picture.as_ref().map(|p| p.downscaled(16)))
        };
        targets.push(Target { key, who });
        rows.push((label, picture));
    }
    (!rows.is_empty()).then(|| (targets, area::hidden_menu(rows.into_iter())))
}

/// The window, while it is open (one at a time), with each row's icon and program's name. Under the
/// 7 and Vista styles (2026-12-16) in that style's frame and controls (`seven::framed`), as Bevel95
/// Settings over it: never 2000's or XP's dress there.
pub struct NotifyHost {
    form: SevenFramed<NotifyIconsWindow>,
    who: Vec<(Identity, String)>,
}

impl Hosted for NotifyHost {
    type F = SevenFramed<NotifyIconsWindow>;
    fn form(&self) -> &SevenFramed<NotifyIconsWindow> {
        &self.form
    }
    fn form_mut(&mut self) -> &mut SevenFramed<NotifyIconsWindow> {
        &mut self.form
    }
    fn activate(part: Part) {
        activate(part);
    }
}

/// XP's Customize Notifications, while it is open, with each row's icon and program's name.
pub struct XpNotifyHost {
    form: SevenFramed<XpNotifyWindow>,
    who: Vec<(Identity, String)>,
}

impl Hosted for XpNotifyHost {
    type F = SevenFramed<XpNotifyWindow>;
    fn form(&self) -> &Self::F {
        &self.form
    }
    fn form_mut(&mut self) -> &mut Self::F {
        &mut self.form
    }
    fn activate(part: XpPart) {
        match part {
            XpPart::Ok => {
                let changes = kit::with::<XpNotifyHost, _>(|h| {
                    h.form.changes().into_iter().filter_map(|(i, c)| h.who.get(i).map(|(who, name)| (who.clone(), name.clone(), c))).collect::<Vec<_>>()
                });
                if let Some(changes) = changes.filter(|c| !c.is_empty())
                    && !saved(crate::tray_choice::set(&changes))
                {
                    return;
                }
                kit::close::<XpNotifyHost>();
            }
            XpPart::RestoreDefaults => kit::update::<XpNotifyHost>(|h| h.form.restore_defaults()),
            XpPart::TitleHelp => crate::window_list::launch("https://support.microsoft.com/windows"),
            XpPart::Cancel | XpPart::TitleClose => kit::close::<XpNotifyHost>(),
            _ => {}
        }
    }
}

/// Opens the window over Taskbar Properties (`OWN` false) or Bevel95 Settings (`OWN` true), which
/// waits until it is closed: under the XP style XP's own Customize Notifications.
pub fn open<const OWN: bool>() {
    let Some(owner) = kit::hwnd::<SheetHost<OWN>>() else {
        return;
    };
    open_for(owner);
}

/// From Properties the owner waits. From the clock it opens on its own.
pub fn open_for(owner: HWND) {
    let Some((era, rule)) = with_app(|app| (app.era, app.tray_rule())) else {
        return;
    };
    let rule = rule.unwrap_or(Rule::Classic);
    if rule == Rule::Seven {
        crate::seven_notify::open();
        return;
    }
    if let Some(hwnd) = kit::hwnd::<XpNotifyHost>().or_else(kit::hwnd::<NotifyHost>) {
        crate::util::come_forward(hwnd);
        return;
    }
    let (mut listed, unlisted) = listed(era);
    let seven = kit::seven_glass();
    if matches!(rule, Rule::Xp { .. } | Rule::Vista { .. }) {
        let vista = seven.as_ref().is_some_and(|glass| glass.vista);
        if vista {
            // Vista lists its system icons separately on the Notification Area page.
            listed.retain(|l| !l.system);
        }
        // XP named each icon by its tooltip (Bevel95's list keeps the program's name for the file).
        let rows: Vec<(XpRow, Choice)> = listed
            .iter()
            .map(|l| {
                let name = if l.tip.trim().is_empty() { l.shown_name() } else { l.tip.lines().next().unwrap_or("").to_string() };
                (XpRow { picture: l.picture.clone(), name, current: l.running }, l.choice)
            })
            .collect();
        let count = rows.len();
        let system = listed.iter().map(|l| l.system).collect();
        let who = listed.into_iter().map(|l| (l.who, l.name)).collect();
        let form = if vista {
            SevenFramed::new(XpNotifyWindow::vista(era, rows), seven).with_vista_sheet_icon()
        } else {
            SevenFramed::new(XpNotifyWindow::new(era, rows).with_system(system), None)
        };
        let host = XpNotifyHost { form, who };
        let at = |w, h| place(owner, w, h);
        let opened = if owner.is_null() && vista {
            // Vista gave the window opened from the clock its own task button.
            let small = Some(bevel_core::vista_taskbar::sheet_picture());
            kit::look_framed(true).and_then(|look| kit::open_as(kit::Kind::Program { small, big: None }, host, look, at))
        } else if owner.is_null() {
            kit::open_framed(host, vista, at)
        } else {
            kit::open_dialog_framed(owner, host, vista, at)
        };
        if opened.is_some() {
            log(&format!("opened Customize Notifications ({count} icons)"));
        }
        return;
    }
    let rows: Vec<(Row, bool)> = listed
        .iter()
        .map(|l| {
            let shown = if l.system { l.choice != Choice::Hide } else { rule.ticked(l.choice) };
            (Row { picture: l.picture.clone(), name: l.shown_name(), running: l.running }, shown)
        })
        .collect();
    let who = listed.into_iter().map(|l| (l.who, l.name)).collect();
    let count = rows.len();
    let mut form = NotifyIconsWindow::new(era, rule == Rule::Seven, rows, false);
    form.unlisted = unlisted;
    let framed = seven.is_some();
    let form = SevenFramed::new(form, seven);
    if kit::open_dialog_framed(owner, NotifyHost { form, who }, framed, |w, h| place(owner, w, h)).is_some() {
        log(&format!("opened Notification Icons ({count} icons)"));
    }
}

/// Where the window goes: as Desktop Icons over Bevel95 Settings, 33 to the right of and 50 below
/// the owner's top-left corner (PROVISIONAL), kept on the screen.
fn place(owner: HWND, w: i32, h: i32) -> (i32, i32) {
    if owner.is_null() {
        return with_app(|app| {
            let m = app.monitor;
            (m.left + ((m.right - m.left - w) / 2).max(0), m.top + ((m.bottom - m.top - h) / 2).max(0))
        }).unwrap_or_default();
    }
    let mut at = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: a valid place for the answer; the window is our own.
    if unsafe { GetWindowRect(owner, &mut at) } == 0 {
        log("Notification Icons: GetWindowRect of its owner failed");
    }
    with_app(|app| {
        let (s, m) = (app.scale, app.monitor);
        let x = (at.left + s.len(33)).min(m.right - w).max(m.left);
        let y = (at.top + s.len(50)).min(m.bottom - h).max(m.top);
        (x, y)
    })
    .unwrap_or((at.left, at.top))
}

/// Closes the window.
pub fn close() {
    kit::close::<NotifyHost>();
}

/// The bar's look or size changed: the window, if open, closes (its words belong to the old style).
pub fn look_changed() {
    crate::seven_notify::close();
    if kit::hwnd::<NotifyHost>().is_some() || kit::hwnd::<XpNotifyHost>().is_some() {
        log("Notification Icons closed: the look or size changed");
        close();
        kit::close::<XpNotifyHost>();
    }
}

/// Leave a refused batch editable. In particular, do not mark rows applied after the
/// count or size limit refused the change, or dismiss the dialog on a failed save.
pub fn saved(ok: bool) -> bool {
    if !ok {
        crate::confirm_window::message("Bevel95", bevel_core::language::tr("Could not save the icon settings. The previous file was kept."));
    }
    ok
}

/// Hands the boxes changed since the last Apply to the remembered list.
fn apply() -> bool {
    let changes = kit::with::<NotifyHost, _>(|h| {
        h.form.changes().into_iter().filter_map(|(i, ticked)| {
            let (who, name) = h.who.get(i)?;
            // Ticking an icon back on is an explicit choice even when a different look
            // normally puts it in its overflow panel.
            let choice = if ticked { Choice::Show } else { Choice::Hide };
            Some((who.clone(), name.clone(), choice))
        }).collect::<Vec<_>>()
    });
    let Some(changes) = changes.filter(|c| !c.is_empty()) else {
        return true;
    };
    if !saved(crate::tray_choice::set(&changes)) {
        return false;
    }
    kit::update::<NotifyHost>(|h| h.form.applied_now());
    true
}

fn activate(part: Part) {
    match part {
        Part::Ok if apply() => close(),
        Part::Apply => {
            apply();
        }
        Part::Cancel | Part::TitleClose => close(),
        _ => {}
    }
}
