//! Windows 7's Notification Area Icons. The list edits a snapshot. Only
//! differences from that snapshot go back to the shared choices on OK.
use crate::aero_controls::{self as aero, Glass};
use crate::fb::{Framebuffer, Icon, Rect};
use crate::kit::{Effect, Form, Key, Mods, Pointer, Press};
use crate::language::tr;
use crate::scroll::ScrollBar;
use crate::text::{Font, Fonts};
use crate::theme::Theme;
use crate::tray_choice::Choice;

/// Kept in the same order as the corresponding identities in the host.
/// One line is reserved for the tooltip under the program name.
pub struct Row {
    pub name: String,
    pub tip: String,
    /// As large as it is to be had: brought to the size really shown as it is painted.
    pub picture: Option<Icon>,
    pub system: bool,
    pub choice: Choice,
}

const BEHAVIORS: [Choice; 3] = [Choice::Show, Choice::Hide, Choice::Default];

fn label(choice: Choice) -> &'static str {
    match choice {
        Choice::Show => tr("Show icon and notifications"),
        Choice::Hide => tr("Hide icon and notifications"),
        Choice::Default => tr("Only show notifications"),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Part {
    Behavior(usize),
    Item(usize),
    Up,
    Down,
    PageUp,
    PageDown,
    Thumb,
    Restore,
    Always,
    Ok,
    Cancel,
    Close,
}

pub struct NotificationArea {
    glass: Glass,
    rows: Vec<Row>,
    choices: Vec<Choice>,
    always: bool,
    started_all: bool,
    top: usize,
    /// Highlight in the open list. The underlying choice stays put until confirmed.
    highlight: Option<usize>,
    focus: Part,
    pressed: Option<Part>,
    keys: bool,
    layout: Layout,
}

impl NotificationArea {
    pub fn new(glass: Glass, rows: Vec<Row>, always: bool) -> Self {
        let focus = if always || rows.is_empty() { Part::Always } else { Part::Behavior(0) };
        Self {
            glass,
            choices: rows.iter().map(|r| r.choice).collect(),
            rows,
            always,
            started_all: always,
            top: 0,
            highlight: None,
            focus,
            pressed: None,
            keys: false,
            layout: Layout::new(),
        }
    }

    pub fn changes(&self) -> impl Iterator<Item = (usize, Choice)> + '_ {
        self.choices.iter().copied().enumerate().filter(|&(i, c)| c != self.rows[i].choice)
    }

    /// A row's larger picture, read after the window opened.
    pub fn set_picture(&mut self, row: usize, picture: Icon) {
        if let Some(r) = self.rows.get_mut(row) {
            r.picture = Some(picture);
        }
    }

    pub fn always(&self) -> bool {
        self.always
    }

    pub fn always_changed(&self) -> bool {
        self.always != self.started_all
    }

    pub fn restore_defaults(&mut self) {
        self.highlight = None;
        self.always = false;
        self.choices.fill(Choice::Default);
    }

    // System icons normally show. Hiding their notifications separately
    // has no meaning for Bevel95's own speaker, battery or network.
    fn options(&self, i: usize) -> usize {
        if self.rows[i].system { 2 } else { 3 }
    }

    fn index(&self, i: usize) -> usize {
        match self.choices[i] {
            Choice::Show => 0,
            Choice::Hide => 1,
            Choice::Default => {
                if self.rows[i].system {
                    0
                } else {
                    2
                }
            }
        }
    }

    fn choose(&mut self, i: usize, index: usize) {
        // Opening a system icon's first choice and pressing Enter must not
        // turn an implicit default into a new, explicit preference.
        self.choices[i] = if self.rows[i].system && index == 0 && self.rows[i].choice == Choice::Default {
            Choice::Default
        } else {
            BEHAVIORS[index]
        };
    }

    fn scroll_bar(&self) -> Option<ScrollBar> {
        let page = self.layout.page;
        (self.rows.len() > page).then(|| ScrollBar { bar: self.layout.bar(), total: self.rows.len(), page })
    }

    fn visible(&self) -> std::ops::Range<usize> {
        self.top..(self.top + self.layout.page).min(self.rows.len())
    }

    fn reveal(&mut self, i: usize) {
        self.top = self.top.clamp((i + 1).saturating_sub(self.layout.page), i);
    }

    fn scroll(&mut self, by: i32) {
        let end = self.rows.len().saturating_sub(self.layout.page);
        self.top = self.top.saturating_add_signed(by as isize).min(end);
    }

    fn toggle_list(&mut self) -> bool {
        let Part::Behavior(i) = self.focus else { return false };
        if self.highlight.is_some() {
            self.close_open_list(true);
        } else if !self.always {
            self.reveal(i);
            self.highlight = Some(self.index(i));
        }
        true
    }

    fn open_list(&self) -> Option<(usize, Rect)> {
        self.highlight?;
        let Part::Behavior(i) = self.focus else { return None };
        let r = self.rect(self.focus)?;
        Some((i, Rect::new(r.x, r.bottom(), r.w, 2 + OPTION_H * self.options(i) as i32)))
    }
}

impl Form for NotificationArea {
    type Part = Part;

    fn title(&self) -> &str {
        tr("Notification Area Icons")
    }

    fn size(&self) -> (i32, i32) {
        self.layout.size
    }

    fn layout(&mut self, _: &Fonts) {
        let (w, h) = self.size();
        if (self.glass.glass.width, self.glass.glass.height) != (w, h) {
            self.glass.glass = Framebuffer::new(w, h, self.glass.glass.get(0, 0));
        }
    }

    fn paint(&self, fb: &mut Framebuffer, _: &Theme, _: &Fonts) {
        self.paint_window(fb);
    }

    fn frame_glass(&self) -> Option<&Glass> {
        Some(&self.glass)
    }

    fn frame_glass_mut(&mut self) -> Option<&mut Glass> {
        Some(&mut self.glass)
    }

    fn title_rows(&self) -> std::ops::Range<i32> {
        0..aero::TOP
    }

    fn cut_rows(&self) -> Vec<(i32, i32, i32)> {
        let (w, h) = self.size();
        aero::corner_cuts(&self.glass, w, h)
    }

    fn set_active(&mut self, active: bool) {
        self.glass.active = active;
        if !active {
            self.close_open_list(false);
        }
    }

    fn rect(&self, part: Part) -> Option<Rect> {
        use Part::*;
        let l = &self.layout;
        Some(match part {
            Behavior(i) => return self.visible().contains(&i).then(|| l.combo(i - self.top)),
            Item(k) => {
                let (i, r) = self.open_list()?;
                if k >= self.options(i) {
                    return None;
                }
                Rect::new(r.x + 1, r.y + 1 + k as i32 * OPTION_H, r.w - 2, OPTION_H)
            }
            Restore => l.restore,
            Always => l.always,
            Ok => l.ok,
            Cancel => l.cancel,
            Close => aero::close_button(l.size.0, self.glass.basic),
            Up | Down | PageUp | PageDown | Thumb => {
                let r = self.scroll_bar()?.rects(self.top);
                match part {
                    Up => r.up,
                    Down => r.down,
                    PageUp => r.page_up,
                    PageDown => r.page_down,
                    _ => r.thumb,
                }
            }
        })
    }

    fn hit(&self, x: i32, y: i32) -> Option<Part> {
        use Part::*;
        let inside = |p: &Part| self.rect(*p).is_some_and(|r| r.contains(x, y));
        if let Some((i, _)) = self.open_list() {
            return (0..self.options(i)).map(Item).find(inside);
        }
        [Close, Ok, Cancel, Always, Restore, Up, Down, Thumb, PageUp, PageDown]
            .into_iter()
            .chain(self.visible().map(Behavior))
            .find(inside)
    }

    fn enabled(&self, part: Part) -> bool {
        match part {
            Part::Behavior(i) => !self.always && i < self.rows.len(),
            Part::Item(i) => self.open_list().is_some_and(|(r, _)| i < self.options(r)),
            Part::Restore => !self.always,
            _ => true,
        }
    }

    fn pointer(&self, x: i32, y: i32) -> Pointer {
        if !self.always && self.hit(x, y) == Some(Part::Restore) { Pointer::Hand } else { Pointer::Arrow }
    }

    fn focus(&self) -> Part {
        self.focus
    }

    fn set_focus(&mut self, part: Part) {
        match part {
            Part::Behavior(i) if self.enabled(part) => self.reveal(i),
            Part::Ok | Part::Cancel | Part::Always => {}
            Part::Restore if !self.always => {}
            _ => return,
        }
        self.close_open_list(false);
        self.focus = part;
    }

    fn tab_stops(&self) -> Vec<Part> {
        let mut stops = Vec::new();
        if !self.always {
            stops.extend((0..self.rows.len()).map(Part::Behavior));
            stops.push(Part::Restore);
        }
        stops.extend([Part::Always, Part::Ok, Part::Cancel]);
        stops
    }

    fn set_pressed(&mut self, part: Option<Part>) {
        self.pressed = part;
    }

    fn show_keys(&mut self) {
        self.keys = true;
    }

    fn enter(&self) -> Part {
        match self.focus {
            Part::Restore | Part::Cancel => self.focus,
            _ => Part::Ok,
        }
    }

    fn escape(&self) -> Part {
        Part::Cancel
    }

    fn list_is_open(&self) -> bool {
        self.highlight.is_some()
    }

    fn close_open_list(&mut self, take: bool) {
        if let Some(index) = self.highlight.take()
            && take
            && let Part::Behavior(i) = self.focus
        {
            self.choose(i, index);
        }
    }

    fn key(&mut self, key: Key, _: Mods) -> Option<Vec<Effect<Part>>> {
        let Part::Behavior(i) = self.focus else { return None };
        if key == Key::F4 {
            self.toggle_list();
            return Some(Vec::new());
        }
        let current = self.highlight.unwrap_or_else(|| self.index(i));
        let end = self.options(i) - 1;
        let next = match key {
            Key::Up | Key::Left => current.saturating_sub(1),
            Key::Down | Key::Right => (current + 1).min(end),
            Key::PageUp | Key::Home => 0,
            Key::PageDown | Key::End => end,
            _ => return None,
        };
        self.reveal(i);
        if self.list_is_open() {
            self.highlight = Some(next);
        } else {
            self.choose(i, next);
        }
        Some(Vec::new())
    }

    fn alt_key(&mut self, key: Key) -> bool {
        matches!(key, Key::Down | Key::Up) && self.toggle_list()
    }

    fn access(&mut self, _: char) -> Vec<Effect<Part>> {
        Vec::new()
    }

    fn space(&mut self) -> Vec<Effect<Part>> {
        if self.toggle_list() { Vec::new() } else { self.release(self.focus) }
    }

    fn hover(&mut self, x: i32, y: i32) -> bool {
        if self.list_is_open()
            && let Some(Part::Item(i)) = self.hit(x, y)
            && self.highlight != Some(i)
        {
            self.highlight = Some(i);
            return true;
        }
        false
    }

    fn wheel(&mut self, notches: i32) {
        self.close_open_list(false);
        self.scroll(notches.saturating_mul(-3));
    }

    fn press(&mut self, part: Option<Part>, _: i32, _: i32) -> Press<Part> {
        if self.list_is_open() {
            if let Some(Part::Item(k)) = part.filter(|&p| self.enabled(p)) {
                self.highlight = Some(k);
                self.close_open_list(true);
            } else {
                self.close_open_list(false);
            }
            return Press::Done;
        }
        let Some(p) = part.filter(|&p| self.enabled(p)) else { return Press::Nothing };
        self.set_focus(p);
        let page = self.layout.page as i32;
        match p {
            Part::Behavior(_) => {
                self.toggle_list();
            }
            Part::Up => self.scroll(-1),
            Part::Down => self.scroll(1),
            Part::PageUp => self.scroll(-page),
            Part::PageDown => self.scroll(page),
            Part::Thumb => return Press::Grab(p, self.top as i32),
            _ => return Press::Hold(p),
        }
        Press::Done
    }

    fn drag(&mut self, part: Part, y0: i32, value: i32, _: i32, y: i32) -> bool {
        if part != Part::Thumb {
            return false;
        }
        let Some(scroll) = self.scroll_bar() else { return false };
        let old = self.top;
        self.top = scroll.dragged(value, y - y0);
        old != self.top
    }

    fn release(&mut self, part: Part) -> Vec<Effect<Part>> {
        match part {
            Part::Always => self.always = !self.always,
            Part::Restore if !self.always => self.restore_defaults(),
            Part::Ok | Part::Cancel | Part::Close => return vec![Effect::Activate(part)],
            _ => {}
        }
        Vec::new()
    }
}

// Windows 7 Basic, restored Control Panel at 800 x 560. The 784-wide
// client starts at (8,65). In the kit's ordinary frame it starts at
// (8,30). Omit the 27-pixel system-icons link row below the list too.
const OPTION_H: i32 = 15;
const ROW_H: i32 = 48;

struct Layout {
    size: (i32, i32),
    heading: Vec<String>,
    description: Vec<String>,
    list: Rect,
    page: usize,
    restore: Rect,
    always: Rect,
    ok: Rect,
    cancel: Rect,
}

impl Layout {
    fn new() -> Self {
        let f = crate::text::segoe(12, false);
        let heading = crate::dialog::wrap(
            crate::text::segoe(15, false),
            tr("Select which icons and notifications appear on the taskbar"),
            584,
        );
        let body = tr("To view hidden icons at any time, click the arrow next to the notification area on the taskbar. Windows still controls notifications.");
        let description = crate::dialog::wrap(f, body, 584);
        let extra = (heading.len() as i32 - 1).max(0) * 21 + (description.len() as i32 - 2).max(0) * 15;
        let link_width = f.measure(tr("Restore default icon behaviors"));
        let tick_width = 16 + f.measure(tr("Always show all icons and notifications on the taskbar"));
        Self {
            size: (800, 498 + extra),
            heading,
            description,
            list: Rect::new(100, 129 + extra, 600, 246),
            page: 4,
            restore: Rect::new(100, 387 + extra, link_width, 15),
            always: Rect::new(100, 415 + extra, tick_width, 15),
            ok: Rect::new(543, 458 + extra, 74, 21),
            cancel: Rect::new(625, 458 + extra, 74, 21),
        }
    }

    fn bar(&self) -> Rect {
        // Shared scroll arithmetic and hit areas use 16-pixel arrows.
        Rect::new(self.list.right() - 17, self.list.y + 1, 16, self.list.h - 2)
    }

    fn combo(&self, row: usize) -> Rect {
        Rect::new(392, self.list.y + 56 + row as i32 * ROW_H, 250, 23)
    }
}

impl NotificationArea {
    fn paint_window(&self, fb: &mut Framebuffer) {
        use crate::kit_letters::{cell, panel_title};
        let l = &self.layout;
        let (w, h) = l.size;
        let body = self.glass.client(w, h);
        let f = crate::text::segoe(12, false);
        fb.fill(body, aero::BODY);
        for (i, line) in l.heading.iter().enumerate() {
            panel_title(fb, l.list.x, 49 + 21 * i as i32, line, 0xFF00_3399);
        }
        let start = 84 + (l.heading.len() as i32 - 1) * 21;
        for (i, line) in l.description.iter().enumerate() {
            cell(fb, f, Rect::new(l.list.x, start + 15 * i as i32, l.list.w, 15), line, aero::TEXT);
        }
        self.paint_rows(fb, f);

        let r = l.restore;
        // (the Reference PC, 2027-01-01: lighter and underlined under the pointer and while held
        // down; the dotted frame on the words' own cell)
        let lit = !self.always && (crate::luna_controls::is_hot(r) || self.pressed == Some(Part::Restore));
        let link = if self.always { 0xFF7E_859C } else if lit { 0xFF33_99FF } else { 0xFF00_66CC };
        crate::kit_letters::link(fb, f, r.x, r.y, tr("Restore default icon behaviors"), link, lit.then_some(r.h - 2));
        if self.keys && self.focus == Part::Restore {
            aero::focus(fb, r);
        }
        let a = l.always;
        aero::lit_by(Some(a), (a.x, a.y + 1), || {
            aero::check_box(fb, a.x, a.y + 1, self.always, self.pressed == Some(Part::Always), true);
        });
        f.draw(fb, a.x + 16, a.y - 1, tr("Always show all icons and notifications on the taskbar"), aero::TEXT);
        if self.keys && self.focus == Part::Always {
            aero::focus(fb, a.inset(14, 0, -2, 0));
        }

        let foot = body.bottom() - 43;
        fb.fill(Rect::new(body.x, foot, body.w, 43), 0xFFF0_F0F0);
        fb.hline(body.x, foot, body.w, 0xFFCC_CCCC);
        for (part, rect, text) in [(Part::Ok, l.ok, tr("OK")), (Part::Cancel, l.cancel, tr("Cancel"))] {
            let default = part == Part::Ok && !self.list_is_open() && self.focus != Part::Cancel;
            let focus = self.focus == part && self.keys;
            aero::push_button(
                fb,
                f,
                rect.inset(-1, -1, -1, -1),
                text,
                default,
                self.pressed == Some(part),
                focus,
                true,
                self.keys,
            );
        }
        aero::frame_no_icon(fb, &self.glass, self.title(), (self.glass.close(w), self.pressed == Some(Part::Close)));

        if let Some((i, frame)) = self.open_list() {
            aero::open_list(fb, f, frame, &[], 0);
            for (k, &choice) in BEHAVIORS.iter().take(self.options(i)).enumerate() {
                let row = self.rect(Part::Item(k)).unwrap();
                let selected = Some(k) == self.highlight;
                if selected {
                    fb.fill(row, 0xFF33_99FF);
                }
                cell(fb, f, row.inset(2, 0, 2, 0), label(choice), if selected { aero::BODY } else { aero::TEXT });
            }
        }
    }

    fn paint_rows(&self, fb: &mut Framebuffer, font: &Font) {
        use crate::kit_letters::{cell, live_picture};
        let l = &self.layout;
        let list = l.list;
        fb.frame(list, aero::TEXT, aero::TEXT);
        let bold = crate::text::segoe_bold(12);
        bold.draw(fb, 135, list.y + 19, tr("Icons"), aero::TEXT);
        bold.draw(fb, 394, list.y + 19, tr("Behaviors"), aero::TEXT);
        fb.hline(133, list.y + 34, 517, 0xFFCC_CCCC);
        let italic = crate::text::segoe(12, true);
        for i in self.visible() {
            let row = &self.rows[i];
            let r = l.combo(i - self.top);
            let y = r.y - 3;
            if let Some(icon) = &row.picture {
                live_picture(fb, 141, y, 16, icon);
            }
            cell(fb, font, Rect::new(167, y, 208, 15), &row.name, aero::TEXT);
            if row.tip != row.name {
                cell(fb, italic, Rect::new(167, y + 15, 208, 15), &row.tip, aero::DISABLED_TEXT);
            }
            let focused = self.focus == Part::Behavior(i);
            aero::drop_list(
                fb,
                r,
                Rect::new(r.right() - 18, r.y, 17, r.h),
                self.list_is_open() && focused,
                !self.always,
            );
            let color = if self.always { aero::DISABLED_TEXT } else { aero::TEXT };
            cell(fb, font, r.inset(4, 4, 19, 4), label(BEHAVIORS[self.index(i)]), color);
            if self.keys && focused && !self.list_is_open() {
                aero::focus(fb, r.inset(3, 3, 18, 3));
            }
        }
        if let Some(scroll) = self.scroll_bar() {
            aero::scroll_bar(fb, scroll.bar, scroll.thumb(self.top), false, false);
        } else {
            aero::scroll_bar_disabled(fb, l.bar().inset(-1, 0, 0, 0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::Controller;

    fn form(count: usize) -> NotificationArea {
        let glass = Glass {
            glass: Framebuffer::new(1, 1, 0xFF40_6080),
            at: (0, 0),
            screen: (1024, 768),
            basic: true,
            active: true,
            vista: false,
        };
        let rows = (0..count)
            .map(|i| Row {
                picture: None,
                name: format!("Test {i}"),
                tip: "Sample".into(),
                system: i == 1,
                choice: Choice::Default,
            })
            .collect();
        let mut form = NotificationArea::new(glass, rows, false);
        let f = crate::text::tahoma_cleartype(false);
        form.layout(&Fonts { regular: f, bold: f });
        form
    }

    fn click(form: &mut NotificationArea, part: Part) {
        let mut c = Controller::default();
        let r = form.rect(part).unwrap();
        let (x, y) = (r.x + 2, r.y + 2);
        assert_eq!(form.hit(x, y), Some(part));
        c.mouse_down(form, x, y);
        c.mouse_up(form, x, y);
    }

    #[test]
    fn the_global_override_preserves_individual_choices() {
        let mut f = form(3);
        click(&mut f, Part::Behavior(0));
        click(&mut f, Part::Item(1));
        click(&mut f, Part::Always);
        assert!(f.always() && f.always_changed());
        assert!(!f.enabled(Part::Behavior(0)));
        assert!(!f.tab_stops().contains(&Part::Behavior(1)));
        assert_eq!(f.changes().collect::<Vec<_>>(), [(0, Choice::Hide)]);
        click(&mut f, Part::Always);
        assert!(!f.always_changed());
        assert_eq!(f.changes().count(), 1);
        click(&mut f, Part::Restore);
        assert_eq!(f.changes().count(), 0);
    }

    #[test]
    fn list_owns_escape_enter_and_the_first_press_outside() {
        let mut c = Controller::default();
        let mut f = form(3);
        let mods = Mods::default();
        c.key(&mut f, Key::F4, mods);
        c.key(&mut f, Key::Home, mods);
        assert!(c.key(&mut f, Key::Escape, mods).is_empty());
        assert_eq!(f.changes().count(), 0);
        c.alt_key(&mut f, Key::Down);
        c.key(&mut f, Key::Up, mods);
        let r = f.rect(Part::Ok).unwrap();
        assert!(c.mouse_down(&mut f, r.x + 2, r.y + 2).is_empty());
        assert!(c.mouse_up(&mut f, r.x + 2, r.y + 2).is_empty());
        assert_eq!(f.changes().count(), 0);
        c.key(&mut f, Key::F4, mods);
        c.key(&mut f, Key::Home, mods);
        assert!(c.key(&mut f, Key::Enter, mods).is_empty());
        assert_eq!(f.changes().collect::<Vec<_>>(), [(0, Choice::Show)]);
        c.key(&mut f, Key::End, mods);
        assert_eq!(f.changes().count(), 0);
    }

    #[test]
    fn system_icons_start_shown_and_offer_no_notification_mode() {
        let mut f = form(3);
        assert_eq!(f.index(1), 0);
        click(&mut f, Part::Behavior(1));
        assert_eq!(f.rect(Part::Item(2)), None);
        click(&mut f, Part::Item(0));
        assert_eq!(f.changes().count(), 0);
        click(&mut f, Part::Behavior(1));
        click(&mut f, Part::Item(1));
        assert_eq!(f.changes().collect::<Vec<_>>(), [(1, Choice::Hide)]);
        f.restore_defaults();
        assert_eq!(f.index(1), 0);
        assert_eq!(f.changes().count(), 0);
    }

    #[test]
    fn restore_defaults_is_pending_until_ok_and_a_cancel_is_never_an_ok() {
        let mut f = form(2);
        f.rows[0].choice = Choice::Show;
        f.rows[1].choice = Choice::Hide;
        f.choices = vec![Choice::Show, Choice::Hide];
        f.always = true;
        f.started_all = true;
        f.set_focus(Part::Always);
        assert!(!f.enabled(Part::Restore));
        assert!(!f.tab_stops().contains(&Part::Restore));
        click(&mut f, Part::Always);
        let mut c = Controller::default();
        let mods = Mods { shift: true, ..Mods::default() };
        c.key(&mut f, Key::Tab, mods);
        assert_eq!(f.focus(), Part::Restore);
        assert!(c.key(&mut f, Key::Space, Mods::default()).is_empty());
        assert!(f.always_changed() && !f.always());
        assert_eq!(f.changes().collect::<Vec<_>>(), [(0, Choice::Default), (1, Choice::Default)]);
        assert_eq!(c.key(&mut f, Key::Escape, Mods::default()), [Effect::Activate(Part::Cancel)]);
    }

    #[test]
    fn behavior_names_are_whole_at_every_size_in_the_open_list() {
        let mut f = form(3);
        click(&mut f, Part::Behavior(0));
        let (w, h) = f.size();
        let mut fb = Framebuffer::new(w, h, 0);
        let (_, ink) = crate::kit_letters::record(true, || f.paint_window(&mut fb));
        let heading = ink.iter().find(|op| op.text == f.layout.heading[0]).unwrap();
        for q in 4..=16 {
            let (font, factor, _, line) = crate::kit_letters::laid_text(heading, crate::scale::Scale::from_quarters(q));
            assert_eq!(factor, 1.);
            assert!(line.chars().all(|c| font.glyphs().iter().any(|glyph| glyph.ch == c)), "heading at {q}/4");
        }
        for choice in BEHAVIORS {
            let op = ink.iter().rev().find(|op| op.text == label(choice)).unwrap();
            for q in 4..=16 {
                let (_, factor, _, line) = crate::kit_letters::laid_text(op, crate::scale::Scale::from_quarters(q));
                assert_eq!(factor, 1.);
                assert_eq!(line, label(choice));
            }
        }
    }

    /// 2027-01-01 (the person's photograph at size 2): each picture is shown at the size really drawn,
    /// its own pixels where it has them, never 16 x 16 enlarged; a soft edge keeps its colour.
    #[test]
    fn a_larger_picture_keeps_its_own_pixels_at_every_size() {
        for q in [4, 5, 6, 7, 8, 12] {
            let s = crate::scale::Scale::from_quarters(q);
            let n = s.len(16);
            // A fine pattern no 16 x 16 picture could hold; its last column half see-through red.
            let pixels = (0..n * n)
                .map(|k| match (k % n, k / n) {
                    (x, _) if x == n - 1 => 0x80FF_0000,
                    (x, y) if (x + y) % 2 == 0 => 0xFF00_0000,
                    _ => 0xFF20_C040,
                })
                .collect();
            let mut f = form(1);
            f.set_picture(0, Icon { width: n, height: n, pixels });
            let big = crate::kit_letters::sharp(f.size(), s, true, |fb| f.paint_window(fb));
            let (x0, y0) = (s.at(141), s.at(f.layout.combo(0).y - 3));
            for y in 0..n {
                for x in 0..n - 1 {
                    let want = if (x + y) % 2 == 0 { 0xFF00_0000 } else { 0xFF20_C040 };
                    assert_eq!(big.get(x0 + x, y0 + y), want, "{q}/4 at {x}, {y}");
                }
                let p = big.get(x0 + n - 1, y0 + y);
                let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255);
                assert!(r >= 254 && g.abs_diff(127) <= 1 && b.abs_diff(127) <= 1, "{q}/4: half red over white, {p:08X}");
            }
        }
    }

    #[test]
    fn scrolling_never_changes_which_row_a_list_edits() {
        let mut f = form(130);
        let mut c = Controller::default();
        f.set_focus(Part::Behavior(129));
        assert!(f.rect(Part::Behavior(129)).is_some());
        let first = f.top;
        c.key(&mut f, Key::F4, Mods::default());
        f.wheel(1);
        assert_eq!(f.top, first - 3);
        assert!(!f.list_is_open());
        c.key(&mut f, Key::Home, Mods::default());
        assert_eq!(f.top, first);
        assert_eq!(f.changes().collect::<Vec<_>>(), [(129, Choice::Show)]);
        let r = f.rect(Part::Thumb).unwrap();
        c.mouse_down(&mut f, r.x + 1, r.y + 1);
        c.mouse_move(&mut f, r.x + 1, 0);
        c.mouse_up(&mut f, r.x + 1, 0);
        assert_eq!(f.top, 0);
        let empty = form(0);
        assert_eq!(empty.focus(), Part::Always);
        assert_eq!(empty.rect(Part::Behavior(0)), None);
    }
}
