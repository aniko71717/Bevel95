//! Vista Basic's Taskbar and Start Menu Properties. Measured in the 800 x 600
//! Taskbar and Notification Area captures at (0, 107), four pixels above the bar.
//! Only the two pages with working settings are present. On Notification Area
//! absent devices are grey, as Power was on the Reference PC. The clock is
//! shown for context only. The tray choices belong to Bevel95, never Windows.

use crate::aero_controls::{self as controls, Glass};
use crate::art::{self, Look, Pic};
use crate::fb::{Framebuffer, Rect};
use crate::kit::{Effect, Form, Key, Mods, Press};
use crate::language::tr;
use crate::properties::Values;
use crate::text::{Font, Fonts};
use crate::theme::Theme;

const SIZE: (i32, i32) = (414, 459);
const PAGE: Rect = Rect::new(14, 55, 386, 360);
const TASKBAR: Pic = art::pic_exactly::<{ 335 * 33 * 4 }>("vista/properties-taskbar", Look::Vista);
const TRAY: Pic = art::pic_exactly::<{ 356 * 33 * 4 }>("vista/properties-tray", Look::Vista);
const ICON: Pic = art::pic_exactly::<{ 16 * 16 * 4 }>("vista/properties-icon", Look::Vista);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Taskbar,
    Notification,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Tab(Page),
    Lock,
    AutoHide,
    Top,
    Group,
    Quick,
    Previews,
    Hide,
    Customize,
    Clock,
    Volume,
    Network,
    Power,
    Link,
    Ok,
    Cancel,
    Apply,
    Close,
}

use Part::*;

const APPEARANCE: &[(Part, i32)] =
    &[(Lock, 131), (AutoHide, 152), (Top, 173), (Group, 195), (Quick, 216), (Previews, 237)];
const ICONS: &[(Part, i32)] = &[(Hide, 172), (Clock, 263), (Volume, 284), (Network, 305), (Power, 325)];

fn label(part: Part) -> &'static str {
    match part {
        Tab(Page::Taskbar) => tr("Taskbar"),
        Tab(Page::Notification) => tr("Notification Area"),
        Lock => tr("&Lock the taskbar"),
        AutoHide => tr("A&uto-hide the taskbar"),
        Top => tr("Keep the &taskbar on top of other windows"),
        Group => tr("&Group similar taskbar buttons"),
        Quick => tr("Show &Quick Launch"),
        Previews => tr("&Show window previews (thumbnails)"),
        Hide => tr("&Hide inactive icons"),
        Customize => tr("&Customize..."),
        Clock => tr("Cloc&k"),
        Volume => tr("&Volume"),
        Network => tr("&Network"),
        Power => tr("&Power"),
        Link => tr("How do I customize the taskbar?"),
        Ok => tr("OK"),
        Cancel => tr("Cancel"),
        Apply => tr("&Apply"),
        Close => "",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub auto_hide: bool,
    pub top: bool,
    pub group: bool,
    pub quick: bool,
    pub hide: bool,
    pub clock: bool,
    /// Volume, Network and Power in the order of Vista's page. None for an absent device.
    pub system: [Option<bool>; 3],
}

impl Settings {
    pub fn read(values: &Values, system: [Option<bool>; 3]) -> Self {
        Self {
            auto_hide: values.options.auto_hide,
            top: values.options.always_on_top,
            group: values.group,
            quick: values.quick_launch,
            hide: values.options.hide_inactive,
            clock: values.options.show_clock,
            system,
        }
    }

    /// Set just the fields this sheet changed. Anything changed elsewhere
    /// since it opened (another window or the bar's menu) keeps its value.
    pub fn merge(&self, before: Self, values: &mut Values) {
        if self.auto_hide != before.auto_hide {
            values.options.auto_hide = self.auto_hide;
        }
        if self.top != before.top {
            values.options.always_on_top = self.top;
        }
        if self.group != before.group {
            values.group = self.group;
        }
        if self.quick != before.quick {
            values.quick_launch = self.quick;
        }
        if self.hide != before.hide {
            values.options.hide_inactive = self.hide;
        }
    }
}

pub struct VistaTaskbarWindow {
    pub glass: Glass,
    page: Page,
    opened: Settings,
    current: Settings,
    focus: Part,
    pressed: Option<Part>,
    keys: bool,
}

/// The same caption picture on Vista's sheet and Customize Notification Icons.
pub fn sheet_picture() -> crate::fb::Icon {
    crate::luna::icon_of(ICON, 16)
}

pub(crate) fn sheet_icon(fb: &mut Framebuffer) {
    fb.draw_icon(&sheet_picture(), 10, 9);
}

fn font() -> &'static Font {
    crate::text::tahoma_cleartype(false)
}

fn customize() -> Rect {
    let w = (font().measure_label(label(Customize)) + 12).clamp(73, 156);
    Rect::new(374 - w, 172, w, 21)
}

fn tab(page: Page, front: bool) -> Rect {
    let width = |p| (font().measure(label(Tab(p))) + 12).min(186);
    let x = if page == Page::Taskbar { 16 } else { 16 + width(Page::Taskbar) };
    let r = Rect::new(x, 37, width(page), 18);
    if front { r.inset(-2, -2, -2, -1) } else { r }
}

impl VistaTaskbarWindow {
    pub fn new(settings: Settings, glass: Glass) -> Self {
        Self {
            glass,
            page: Page::Taskbar,
            opened: settings,
            current: settings,
            focus: AutoHide,
            pressed: None,
            keys: false,
        }
    }

    pub fn changes(&self) -> Option<(Settings, Settings)> {
        (self.opened != self.current).then_some((self.opened, self.current))
    }

    pub fn applied(&mut self) {
        self.opened = self.current;
        if self.focus == Apply {
            self.focus = Ok;
        }
    }

    fn checks(&self) -> &'static [(Part, i32)] {
        match self.page {
            Page::Taskbar => APPEARANCE,
            Page::Notification => ICONS,
        }
    }

    fn checked(&self, part: Part) -> bool {
        let s = self.current;
        match part {
            Lock => true,
            AutoHide => s.auto_hide,
            Top => s.top,
            Group => s.group,
            Quick => s.quick,
            Hide => s.hide,
            Clock => s.clock,
            Volume => s.system[0].unwrap_or(false),
            Network => s.system[1].unwrap_or(false),
            Power => s.system[2].unwrap_or(false),
            _ => false,
        }
    }

    fn toggle(&mut self, part: Part) {
        let s = &mut self.current;
        let value = match part {
            AutoHide => Some(&mut s.auto_hide),
            Top => Some(&mut s.top),
            Group => Some(&mut s.group),
            Quick => Some(&mut s.quick),
            Hide => Some(&mut s.hide),
            Volume => s.system[0].as_mut(),
            Network => s.system[1].as_mut(),
            Power => s.system[2].as_mut(),
            _ => None,
        };
        if let Some(value) = value {
            *value = !*value;
        }
    }

    fn change_page(&mut self, page: Page) {
        self.page = page;
        self.focus = Tab(page);
    }

    fn draw(&self, fb: &mut Framebuffer) {
        let (w, h) = SIZE;
        let f = font();
        fb.fill(self.glass.client(w, h), 0xFFF0_F0F0);
        controls::page(fb, PAGE);
        for p in [Page::Taskbar, Page::Notification].into_iter().filter(|&p| p != self.page).chain([self.page]) {
            let front = p == self.page;
            let r = tab(p, front);
            controls::tab(fb, r, front, p == Page::Taskbar);
            crate::kit_letters::centered_cell(
                fb,
                f,
                r.inset(3, if front { 3 } else { 2 }, 3, 1),
                label(Tab(p)),
                controls::TEXT,
                None,
            );
            if self.keys && self.focus == Tab(p) {
                controls::focus(fb, r.inset(4, 3, 4, 2));
            }
        }

        match self.page {
            Page::Taskbar => {
                controls::group_box(fb, f, Rect::new(27, 73, 360, 190), tr("Taskbar appearance"), self.keys);
                fb.draw_icon(&crate::luna::icon_of(TASKBAR, 335), 38, 86);
                if let Some(link) = self.rect(Link) {
                    crate::kit_letters::cell(fb, f, link, label(Link), 0xFF00_66CC);
                    fb.hline(link.x, 394, link.w, 0xFF00_66CC);
                    if self.keys && self.focus == Link {
                        controls::focus(fb, link.inset(-1, -1, -1, -1));
                    }
                }
            }
            Page::Notification => {
                fb.draw_icon(&crate::luna::icon_of(TRAY, 356), 29, 67);
                controls::group_box(fb, f, Rect::new(27, 117, 360, 87), tr("Icons"), self.keys);
                controls::group_box(fb, f, Rect::new(27, 221, 360, 130), tr("System icons"), self.keys);
                let instructions = tr(
                    "You can keep the notification area uncluttered by hiding icons that you have not clicked recently.",
                );
                let lines = crate::dialog::wrap(f, instructions, 336);
                let y = if lines.len() > 2 { 132 } else { 135 };
                for (i, line) in lines.iter().take(3).enumerate() {
                    crate::kit_letters::cell(fb, f, Rect::new(38, y + 13 * i as i32, 336, 13), line, controls::TEXT);
                }
                crate::kit_letters::cell(
                    fb,
                    f,
                    Rect::new(38, 239, 336, 13),
                    tr("Select which system icons to always show."),
                    controls::TEXT,
                );
            }
        }
        for &(p, y) in self.checks() {
            let Some(r) = self.rect(p) else { continue };
            let enabled = self.enabled(p);
            controls::lit_by(enabled.then_some(r), (38, y), || {
                controls::check_box(fb, 38, y, self.checked(p), self.pressed == Some(p), enabled);
            });
            let color = if enabled { controls::TEXT } else { controls::disabled_text() };
            let room = if p == Hide { customize().x - 59 } else { 321 };
            f.draw_label(fb, (53, y), label(p), room, color, self.keys);
            if self.keys && self.focus == p {
                controls::focus(fb, Rect::new(52, y - 1, r.w - 14, 15));
            }
        }
        for p in [Customize, Ok, Cancel, Apply] {
            let Some(r) = self.rect(p) else { continue };
            let default = p == Ok && !matches!(self.focus, Customize | Cancel | Apply);
            controls::push_button(
                fb,
                f,
                r.inset(-1, -1, -1, -1),
                label(p),
                default,
                self.pressed == Some(p),
                self.keys && self.focus == p,
                self.enabled(p),
                self.keys,
            );
        }
        controls::frame(fb, &self.glass, self.title(), (self.glass.close(w), self.pressed == Some(Close)));
        sheet_icon(fb);
    }
}

impl Form for VistaTaskbarWindow {
    type Part = Part;
    fn title(&self) -> &str {
        tr("Taskbar and Start Menu Properties")
    }
    fn size(&self) -> (i32, i32) {
        SIZE
    }
    fn layout(&mut self, _: &Fonts) {
        if (self.glass.glass.width, self.glass.glass.height) != SIZE {
            self.glass.glass = Framebuffer::new(SIZE.0, SIZE.1, self.glass.glass.get(0, 0));
        }
    }
    fn paint(&self, fb: &mut Framebuffer, _: &Theme, _: &Fonts) {
        controls::dressed(true, || self.draw(fb));
    }
    fn set_active(&mut self, active: bool) {
        self.glass.active = active;
    }
    fn frame_glass(&self) -> Option<&Glass> {
        Some(&self.glass)
    }
    fn frame_glass_mut(&mut self) -> Option<&mut Glass> {
        Some(&mut self.glass)
    }
    fn title_rows(&self) -> std::ops::Range<i32> {
        0..self.glass.top()
    }
    fn cut_rows(&self) -> Vec<(i32, i32, i32)> {
        controls::corner_cuts(&self.glass, SIZE.0, SIZE.1)
    }
    fn rect(&self, part: Part) -> Option<Rect> {
        Some(match part {
            Tab(p) => tab(p, self.page == p),
            Close => self.glass.close(SIZE.0),
            Customize if self.page == Page::Notification => customize(),
            Link if self.page == Page::Taskbar => Rect::new(29, 382, font().measure(label(Link)).min(350), 13),
            Ok => Rect::new(164, 422, 73, 21),
            Cancel => Rect::new(245, 422, 73, 21),
            Apply => Rect::new(326, 422, 73, 21),
            p => {
                let &(_, y) = self.checks().iter().find(|&&(check, _)| check == p)?;
                let limit = if p == Hide { customize().x - 44 } else { 336 };
                Rect::new(38, y, (17 + font().measure_label(label(p))).min(limit), 13)
            }
        })
    }
    fn hit(&self, x: i32, y: i32) -> Option<Part> {
        [Close, Tab(self.page), Tab(Page::Taskbar), Tab(Page::Notification), Customize, Link, Ok, Cancel, Apply]
            .into_iter()
            .chain(self.checks().iter().map(|&(p, _)| p))
            .find(|&p| self.rect(p).is_some_and(|r| r.contains(x, y)))
    }
    fn enabled(&self, p: Part) -> bool {
        match p {
            Lock | Clock | Previews => false,
            Volume => self.current.system[0].is_some(),
            Network => self.current.system[1].is_some(),
            Power => self.current.system[2].is_some(),
            Apply => self.changes().is_some(),
            Customize => self.current.hide && self.page == Page::Notification,
            _ => true,
        }
    }
    fn focus(&self) -> Part {
        self.focus
    }
    fn set_focus(&mut self, p: Part) {
        if p != Close {
            self.focus = p;
        }
    }
    fn tab_stops(&self) -> Vec<Part> {
        let mut stops = vec![Tab(self.page)];
        match self.page {
            Page::Taskbar => stops.extend([AutoHide, Top, Group, Quick, Link]),
            Page::Notification => stops.extend([Hide, Customize, Volume, Network, Power]),
        }
        stops.extend([Ok, Cancel, Apply]);
        stops.retain(|&p| self.enabled(p));
        stops
    }
    fn set_pressed(&mut self, p: Option<Part>) {
        self.pressed = p;
    }
    fn show_keys(&mut self) {
        self.keys = true;
    }
    fn enter(&self) -> Part {
        match self.focus {
            Customize | Cancel | Apply | Link => self.focus,
            _ => Ok,
        }
    }
    fn escape(&self) -> Part {
        Cancel
    }
    fn key(&mut self, k: Key, m: Mods) -> Option<Vec<Effect<Part>>> {
        if (m.ctrl && matches!(k, Key::Tab | Key::PageDown | Key::PageUp))
            || (matches!(self.focus, Tab(_)) && matches!(k, Key::Left | Key::Right))
        {
            self.change_page(match self.page {
                Page::Taskbar => Page::Notification,
                Page::Notification => Page::Taskbar,
            });
            Some(Vec::new())
        } else {
            None
        }
    }
    fn access(&mut self, ch: char) -> Vec<Effect<Part>> {
        if let Some(p) = self.tab_stops().into_iter().find(|&p| crate::text::matches_access_key(label(p), ch)) {
            self.set_focus(p);
            self.release(p)
        } else {
            Vec::new()
        }
    }
    fn space(&mut self) -> Vec<Effect<Part>> {
        self.release(self.focus)
    }
    fn press(&mut self, part: Option<Part>, _: i32, _: i32) -> Press<Part> {
        match part {
            Some(Tab(p)) => {
                self.change_page(p);
                Press::Done
            }
            Some(p) if self.enabled(p) => {
                self.set_focus(p);
                Press::Hold(p)
            }
            _ => Press::Nothing,
        }
    }
    fn release(&mut self, p: Part) -> Vec<Effect<Part>> {
        if !self.enabled(p) {
            return Vec::new();
        }
        match p {
            Tab(_) => Vec::new(),
            Customize | Link | Ok | Cancel | Apply | Close => vec![Effect::Activate(p)],
            _ => {
                self.toggle(p);
                Vec::new()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> VistaTaskbarWindow {
        let glass = Glass {
            glass: Framebuffer::new(1, 1, 0),
            at: (0, 0),
            screen: (800, 600),
            basic: true,
            active: true,
            vista: true,
        };
        let settings = Settings {
            auto_hide: false,
            top: true,
            group: true,
            quick: true,
            hide: true,
            clock: true,
            system: [Some(true), Some(true), None],
        };
        VistaTaskbarWindow::new(settings, glass)
    }

    #[test]
    fn customize_and_the_system_icons_follow_the_sheet() {
        let mut w = window();
        assert_eq!(w.hit(38, 172), None);
        assert_eq!(w.rect(Customize), None);
        w.press(Some(Tab(Page::Notification)), 0, 0);
        assert_eq!(w.hit(38, 172), Some(Hide));
        assert_eq!(w.hit(373, 190), Some(Customize));
        assert!(!w.enabled(Apply));
        assert!(w.enabled(Customize));
        w.release(Hide);
        assert!(!w.enabled(Customize));
        assert!(!w.tab_stops().contains(&Customize));
        assert!(w.enabled(Apply));
        assert!(!w.enabled(Power));
        assert!(!w.enabled(Clock));
        w.release(Volume);
        w.release(Power);
        assert_eq!(w.changes().unwrap().1.system, [Some(false), Some(true), None]);
        w.applied();
        assert!(w.changes().is_none());
    }

    #[test]
    fn changing_tabs_keeps_pending_choices() {
        let mut w = window();
        w.release(AutoHide);
        w.key(Key::Tab, Mods { ctrl: true, shift: false });
        assert_eq!(w.focus(), Tab(Page::Notification));
        w.release(Network);
        w.key(Key::Left, Mods { ctrl: false, shift: false });
        assert_eq!(w.focus(), Tab(Page::Taskbar));
        assert!(w.checked(AutoHide));
        assert!(!w.checked(Network));
        assert!(w.enabled(Apply));
    }
}
