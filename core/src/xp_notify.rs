//! XP's Customize Notifications and Vista's Customize Notification Icons. Shared choices, keyboard
//! and scrolling, each system's own drawing. Measures below are from XP SP3 (2026-12-31), in kit
//! coordinates, before Luna adds seven rows above the client. The window on screen is 354 × 422.
//! A row keeps its original index even when grouped with other current or past items.

mod vista;

use crate::dialog::{self, TitleButtons};
use crate::fb::{Framebuffer, Icon, Rect};
use crate::kit::{Effect, Form, Key, Mods, Press};
use crate::language::tr;
use crate::scroll::ScrollBar;
use crate::text::{self, Fonts};
use crate::theme::{Era, Theme, rgb};
use crate::tray_choice::Choice;
use crate::window::{self, TitleButton};

pub const TITLE: &str = "Customize Notifications";

#[derive(Clone, Copy)]
struct Layout {
    width: i32,
    height: i32,
    list: Rect,
    header_h: i32,
    row_h: i32,
    /// From the left edge of the list's interior to the start of the second column.
    behavior_x: i32,
    restore: Rect,
    ok: Rect,
    cancel: Rect,
}

const XP: Layout = Layout {
    width: 354,
    height: 415,
    list: Rect::new(12, 103, 330, 208),
    header_h: 21,
    row_h: 18,
    behavior_x: 186,
    restore: Rect::new(249, 328, 93, 23),
    ok: Rect::new(186, 380, 75, 23),
    cancel: Rect::new(267, 380, 75, 23),
};
const CHOICES: [Choice; 3] = [Choice::Default, Choice::Hide, Choice::Show];
const CHOICE_H: i32 = 13;

fn intro() -> &'static str {
    tr(
        "Windows displays icons for active and urgent notifications, and hides inactive ones. You can change this behavior for items in the list below.",
    )
}

fn instruction() -> &'static str {
    tr("Select an item, then choose its notification behavior:")
}

/// XP's words for a behavior.
pub fn behavior(choice: Choice) -> &'static str {
    match choice {
        Choice::Default => tr("Hide when inactive"),
        Choice::Hide => tr("Always hide"),
        Choice::Show => tr("Always show"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    TitleHelp,
    TitleClose,
    /// The list (one stop for the keyboard) and a line of it (an index into `lines`).
    List,
    Line(usize),
    /// The selected row's Behavior drop-down, and a choice of its open list.
    Behavior,
    Choice(usize),
    ScrollUp,
    ScrollDown,
    ScrollPageUp,
    ScrollPageDown,
    ScrollThumb,
    RestoreDefaults,
    Ok,
    Cancel,
}

/// One icon of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Its picture, as large as it is to be had (drawn 16 x 16 at size 1).
    pub picture: Option<Icon>,
    /// Its name as XP showed it: its tooltip (else its program's name).
    pub name: String,
    /// Its program runs now ("Current Items"), else it is remembered ("Past Items").
    pub current: bool,
}

/// What a line of the list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Heading(bool),
    Row(usize),
}

/// The window.
pub struct XpNotifyWindow {
    pub era: Era,
    pub rows: Vec<Row>,
    /// Each row's behavior now, and as it opened.
    pub choices: Vec<Choice>,
    pub opened: Vec<Choice>,
    vista: bool,
    metrics: Layout,
    lines: Vec<Line>,
    /// The selected row (an index into `rows`).
    sel: Option<usize>,
    top: usize,
    open: bool,
    /// Which rows are Bevel95's own speaker, network and battery (`with_system`).
    system: Vec<bool>,
    /// Index into `options` while the list is open. Esc discards a tentative change.
    highlight: usize,
    focus: Part,
    pressed: Option<Part>,
    active: bool,
    keys: bool,
}

impl XpNotifyWindow {
    pub fn new(era: Era, rows: Vec<(Row, Choice)>) -> XpNotifyWindow {
        let choices: Vec<Choice> = rows.iter().map(|&(_, c)| c).collect();
        let rows: Vec<Row> = rows.into_iter().map(|(r, _)| r).collect();
        let mut lines = Vec::new();
        for current in [true, false] {
            if rows.iter().any(|r| r.current == current) {
                lines.push(Line::Heading(current));
                lines.extend((0..rows.len()).filter(|&i| rows[i].current == current).map(Line::Row));
            }
        }
        XpNotifyWindow {
            era,
            opened: choices.clone(),
            choices,
            vista: false,
            metrics: XP,
            lines,
            sel: None,
            top: 0,
            open: false,
            system: vec![false; rows.len()],
            highlight: 0,
            focus: Part::List,
            pressed: None,
            active: true,
            keys: false,
            rows,
        }
    }

    /// Marks the rows that are Bevel95's own speaker, network and battery (one answer per row). They
    /// show until they are hidden on purpose, in every look, so they have two behaviors, not three,
    /// and one left alone reads "Always show".
    pub fn with_system(mut self, system: Vec<bool>) -> Self {
        self.system = system;
        self.system.resize(self.rows.len(), false);
        self
    }

    /// The behaviors row `row` can have.
    fn options(&self, row: usize) -> &'static [Choice] {
        if self.system[row] { &CHOICES[1..] } else { &CHOICES }
    }

    /// The behavior row `row` shows: a system icon left alone is always shown.
    fn shown(&self, row: usize) -> Choice {
        match self.choices[row] {
            Choice::Default if self.system[row] => Choice::Show,
            c => c,
        }
    }

    /// Row `row` takes the behavior at `index` of its `options`. A system icon that was left alone
    /// and is set to "Always show" again stays left alone: no line is remembered for it.
    fn choose(&mut self, row: usize, index: usize) {
        let choice = self.options(row)[index];
        self.choices[row] = if self.system[row] && choice == Choice::Show && self.opened[row] == Choice::Default { Choice::Default } else { choice };
    }

    pub fn vista(era: Era, rows: Vec<(Row, Choice)>) -> Self {
        Self { vista: true, metrics: vista::LAYOUT, ..Self::new(era, rows) }
    }

    fn places(&self) -> Layout {
        self.metrics
    }

    /// The rows whose behavior differs from what it was when the window opened.
    pub fn changes(&self) -> Vec<(usize, Choice)> {
        (0..self.rows.len()).filter(|&i| self.choices[i] != self.opened[i]).map(|i| (i, self.choices[i])).collect()
    }

    /// The selected row.
    pub fn selected(&self) -> Option<usize> {
        self.sel
    }

    fn line_height(&self, line: Line) -> i32 {
        match line {
            Line::Row(_) => self.metrics.row_h,
            Line::Heading(_) if self.vista => vista::HEADING_H + if self.lines.first() == Some(&line) { 0 } else { 2 },
            Line::Heading(_) => 31,
        }
    }

    /// Headings have more space below them than rows. Count complete lines, including
    /// backwards from a requested row to keep it visible when moving down by keyboard.
    fn fit<'a>(&self, lines: impl Iterator<Item = &'a Line>) -> usize {
        let mut room = self.metrics.list.h - 2 - self.metrics.header_h;
        if self.vista {
            // Thirteen rows fill Vista's list exactly: the selected row's field, taller than its
            // row, would lie over the list's bottom line.
            room -= vista::FIELD_H - self.metrics.row_h;
        }
        lines
            .take_while(|&&l| {
                room -= self.line_height(l);
                room >= 0
            })
            .count()
    }

    fn visible(&self) -> usize {
        self.fit(self.lines[self.top..].iter())
    }

    fn scroll(&self) -> Option<ScrollBar> {
        let page = self.fit(self.lines.iter().rev());
        let inside = self.metrics.list.inset(1, 1, 1, 1);
        (self.lines.len() > page).then(|| ScrollBar {
            bar: Rect::new(inside.right() - 16, inside.y, 16, inside.h),
            total: self.lines.len(),
            page,
        })
    }

    fn scroll_to(&mut self, top: usize) {
        self.open = false;
        self.top = self.scroll().map_or(0, |s| top.min(s.total - s.page));
    }

    fn paint_scroll(&self, fb: &mut Framebuffer, theme: &Theme) {
        if let Some(scroll) = self.scroll() {
            scroll.paint(
                fb,
                &theme.colors,
                self.top,
                self.pressed == Some(Part::ScrollUp),
                self.pressed == Some(Part::ScrollDown),
            );
        }
    }

    fn line_rect(&self, k: usize) -> Option<Rect> {
        if !(self.top..self.top + self.visible()).contains(&k) {
            return None;
        }
        let m = self.places();
        let inside = m.list.inset(1, 1, if self.scroll().is_some() { 17 } else { 1 }, 1);
        let offset: i32 = self.lines[self.top..k].iter().map(|&l| self.line_height(l)).sum();
        Some(Rect::new(inside.x, inside.y + m.header_h + offset, inside.w, self.line_height(self.lines[k])))
    }

    fn line_of(&self, row: usize) -> Option<usize> {
        self.lines.iter().position(|&l| l == Line::Row(row))
    }

    fn select(&mut self, row: usize) {
        self.sel = Some(row);
        self.open = false;
        if let Some(k) = self.line_of(row) {
            if k < self.top {
                self.top = k;
            } else if k >= self.top + self.visible() {
                self.top = k + 1 - self.fit(self.lines[..=k].iter().rev());
            }
        }
    }

    /// XP reserved the scrollbar's space even in a short list. The combo extends
    /// three pixels into the next row and its open list covers later rows.
    fn behavior_rect(&self) -> Option<Rect> {
        let r = self.line_rect(self.line_of(self.sel?)?)?;
        let (right, height) = if self.vista { (vista::FIELD_RIGHT, vista::FIELD_H) } else { (18, 21) };
        let x = r.x + self.metrics.behavior_x;
        Some(Rect::new(x, r.y, r.right().min(self.metrics.list.right() - 1 - right) - x, height))
    }

    fn choice_rect(&self, i: usize) -> Option<Rect> {
        let field = self.behavior_rect()?;
        let h = self.sel.map_or(CHOICES.len(), |row| self.options(row).len()) as i32 * CHOICE_H + 2;
        // Open upward near the bottom so the list and Restore Defaults never overlap.
        let y = if field.bottom() + h <= self.metrics.restore.y { field.bottom() } else { field.y - h };
        Some(Rect::new(field.x + 1, y + 1 + i as i32 * CHOICE_H, field.w - 2, CHOICE_H))
    }

    fn toggle_choices(&mut self) {
        if self.open {
            self.close_open_list(true);
        } else if let Some(row) = self.sel {
            self.select(row);
            self.highlight = self.options(row).iter().position(|&c| c == self.shown(row)).unwrap_or(0);
            self.open = true;
        }
    }

    fn restore_label(&self) -> &'static str {
        if self.vista { tr("&Default Settings") } else { tr("&Restore Defaults") }
    }

    fn paint_list(&self, fb: &mut Framebuffer, theme: &Theme) {
        let c = &theme.colors;
        let font = text::ms_sans_serif();
        let m = self.places();
        let inside = dialog::well(fb, m.list, c);
        let header = Rect::new(inside.x, inside.y, inside.w, m.header_h - 1);
        let divider = m.list.x + 1 + m.behavior_x;
        let end = m.list.right() - 19;
        fb.fill(header, rgb(0xEBEADB));
        fb.fill(Rect::new(end, header.y, 17, header.h), rgb(0xEEEAD8));
        for (dy, shade) in [(3, 0xE2DECD), (2, 0xD6D2C2), (1, 0xCBC7B8)] {
            fb.hline(header.x, header.bottom() - dy, header.w, rgb(shade));
        }
        for x in [divider, end] {
            fb.fill(Rect::new(x - 2, header.y + 3, 1, 13), rgb(0xC7C5B2));
            fb.fill(Rect::new(x - 1, header.y + 3, 1, 13), rgb(0xFFFFFF));
        }
        font.draw(fb, header.x + 9, header.y + 3, tr("Name"), c.text);
        font.draw(fb, divider + 9, header.y + 3, tr("Behavior"), c.text);
        for k in self.top..self.top + self.visible() {
            let Some(r) = self.line_rect(k) else { break };
            match self.lines[k] {
                Line::Heading(current) => {
                    let word = if current { tr("Current Items") } else { tr("Past Items") };
                    text::ms_sans_serif_bold().draw(fb, r.x + 15, r.y + 3, word, c.text);
                    // XP's group rule fades from 3D95FF into the white list over 300 pixels.
                    for dx in 0..300_u32 {
                        // Truncate the step at 16 fractional bits, as in the measured centre pixel.
                        let fade = |delta: u32| ((delta << 16) / 300 * dx) >> 16;
                        let color = 0x3D95FF + (fade(194) << 16) + (fade(106) << 8);
                        fb.set(r.x + 1 + dx as i32, r.y + 18, rgb(color));
                    }
                }
                Line::Row(i) => {
                    let row = &self.rows[i];
                    let selected = self.sel == Some(i);
                    let focused = self.focus == Part::List && self.active && !self.open;
                    let ink = if selected && focused { c.menu_highlight_text } else { c.text };
                    if selected && !self.open {
                        let field = Rect::new(r.x + 21, r.y, m.behavior_x - 21, r.h - 1);
                        fb.fill(field, if focused { crate::luna_controls::SELECTION } else { c.face });
                    }
                    if let Some(p) = &row.picture {
                        // Above size 1 a program's picture given larger than 16 is laid at the final
                        // size, as XP's other live pictures; a 16 x 16 one stays enlarged with the window.
                        let small = p.downscaled(16);
                        crate::luna::note_xp_icon(fb, (0, 0), &small, r.x + 5, r.y, |n| {
                            (p.width > 16).then(|| crate::seven4::bar::at_side(p, n))
                        });
                        fb.draw_icon(&small, r.x + 5, r.y);
                    }
                    let name = font.elide(&row.name, m.behavior_x - 27);
                    font.draw(fb, r.x + 23, r.y + 2, &name, ink);
                    if !selected {
                        font.draw(fb, divider + 6, r.y + 2, behavior(self.shown(i)), c.text);
                    }
                }
            }
        }
        self.paint_scroll(fb, theme);
        if let (Some(row), Some(field)) = (self.sel, self.behavior_rect()) {
            dialog::well(fb, field, c);
            let button = Rect::new(field.right() - 19, field.y + 1, 18, field.h - 2);
            dialog::drop_down(fb, button, c, false);
            font.draw(fb, field.x + 4, field.y + 4, behavior(self.shown(row)), c.text);
            if self.open
                && let Some(first) = self.choice_rect(0)
            {
                let options = self.options(row);
                fb.fill(Rect::new(field.x, first.y - 1, field.w, options.len() as i32 * CHOICE_H + 2), c.text);
                for (i, &ch) in options.iter().enumerate() {
                    let Some(r) = self.choice_rect(i) else { continue };
                    let on = i == self.highlight;
                    fb.fill(r, if on { crate::luna_controls::SELECTION } else { c.window });
                    font.draw(fb, r.x + 2, r.y, behavior(ch), if on { c.menu_highlight_text } else { c.text });
                }
            }
        }
    }
}

impl Form for XpNotifyWindow {
    type Part = Part;

    fn title(&self) -> &str {
        if self.vista { tr("Customize Notification Icons") } else { tr(TITLE) }
    }
    fn size(&self) -> (i32, i32) {
        (self.metrics.width, self.metrics.height)
    }

    fn layout(&mut self, fonts: &Fonts) {
        if self.vista {
            return self.layout_vista(fonts);
        }
        let font = text::ms_sans_serif();
        let mut m = XP;
        // XP drew this dialog in MS Sans Serif on the Reference PC. The host's
        // Tahoma changes all the glyphs and even the breaks in the introduction.
        // Keep the three lines and the button positions for English. Give longer translations
        // room without changing the size or proportions of any letters.
        let widest = CHOICES.iter().map(|&c| font.measure(behavior(c))).max().unwrap_or_default();
        let field = (widest + 24).max(font.measure(tr("Behavior")) + 16);
        let mut extra = (field - 124).max(font.measure(instruction()) - m.list.w).max(0);
        while extra < 130 && dialog::wrap(font, intro(), m.list.w + extra).len() > 3 {
            extra += 8;
        }
        m.width += extra;
        m.list.w += extra;
        m.behavior_x += extra - (field - 124).max(0);
        let button_w = (font.measure_label(self.restore_label()) + 12).max(m.restore.w);
        m.restore.x = m.restore.right() + extra - button_w;
        m.restore.w = button_w;
        m.ok.x += extra;
        m.cancel.x += extra;
        self.metrics = m;
    }

    fn paint(&self, fb: &mut Framebuffer, theme: &Theme, fonts: &Fonts) {
        if self.vista {
            return self.paint_vista(fb, theme, fonts);
        }
        let c = &theme.colors;
        let font = text::ms_sans_serif();
        let held = |p: Part| self.pressed == Some(p);
        let buttons = TitleButtons {
            help: self.rect(Part::TitleHelp).map(|r| (r, held(Part::TitleHelp))),
            close: self.rect(Part::TitleClose).map(|r| (r, held(Part::TitleClose))),
        };
        dialog::window_frame(fb, theme, fonts, self.era, self.title(), &buttons);
        let list = self.metrics.list;
        for (k, line) in dialog::wrap(font, intro(), list.w).iter().enumerate() {
            font.draw(fb, list.x, 32 + 13 * k as i32, line, c.text);
        }
        font.draw(fb, list.x, 87, instruction(), c.text);
        self.paint_list(fb, theme);
        let default =
            if matches!(self.focus, Part::Ok | Part::Cancel | Part::RestoreDefaults) { self.focus } else { Part::Ok };
        for (part, label) in
            [(Part::RestoreDefaults, self.restore_label()), (Part::Ok, tr("OK")), (Part::Cancel, tr("Cancel"))]
        {
            let Some(r) = self.rect(part) else { continue };
            let focused = self.focus == part && self.keys && self.active;
            dialog::push_button(fb, theme, font, r, label, part == default, held(part), focused, true, self.keys);
        }
    }

    fn rect(&self, part: Part) -> Option<Rect> {
        let m = self.places();
        let scroll = || self.scroll().map(|s| s.rects(self.top));
        Some(match part {
            Part::TitleHelp if self.vista => return None,
            Part::TitleHelp => window::title_button_rect(m.width, TitleButton::Help),
            Part::TitleClose => window::title_button_rect(m.width, TitleButton::Close),
            Part::RestoreDefaults => m.restore,
            Part::Cancel => m.cancel,
            Part::Ok => m.ok,
            Part::List => m.list,
            Part::ScrollUp => scroll()?.up,
            Part::ScrollDown => scroll()?.down,
            Part::ScrollPageUp => scroll()?.page_up,
            Part::ScrollPageDown => scroll()?.page_down,
            Part::ScrollThumb => scroll()?.thumb,
            Part::Line(k) => return self.line_rect(k),
            Part::Behavior => return self.behavior_rect(),
            Part::Choice(i) if self.open && self.sel.is_some_and(|row| i < self.options(row).len()) => return self.choice_rect(i),
            Part::Choice(_) => return None,
        })
    }

    fn hit(&self, x: i32, y: i32) -> Option<Part> {
        let choices = (0..CHOICES.len()).map(Part::Choice);
        let fixed = [Part::TitleHelp, Part::TitleClose, Part::RestoreDefaults, Part::Ok, Part::Cancel, Part::Behavior];
        let scroll = [Part::ScrollUp, Part::ScrollDown, Part::ScrollPageUp, Part::ScrollPageDown, Part::ScrollThumb];
        choices
            .chain(fixed)
            .chain(scroll)
            .chain((self.top..self.top + self.visible()).map(Part::Line))
            .chain([Part::List])
            .find(|&p| self.rect(p).is_some_and(|r| r.contains(x, y)))
    }

    fn enabled(&self, _part: Part) -> bool {
        true
    }
    fn focus(&self) -> Part {
        self.focus
    }
    fn list_is_open(&self) -> bool {
        self.open
    }
    fn close_open_list(&mut self, take: bool) {
        if self.open
            && take
            && let Some(row) = self.sel
        {
            self.choose(row, self.highlight);
        }
        self.open = false;
    }
    fn set_focus(&mut self, part: Part) {
        self.open = false;
        match part {
            Part::TitleHelp
            | Part::TitleClose
            | Part::ScrollUp
            | Part::ScrollDown
            | Part::ScrollPageUp
            | Part::ScrollPageDown
            | Part::ScrollThumb => {}
            Part::Line(_) | Part::Choice(_) | Part::Behavior => self.focus = Part::List,
            p => self.focus = p,
        }
    }
    fn tab_stops(&self) -> Vec<Part> {
        vec![Part::List, Part::RestoreDefaults, Part::Ok, Part::Cancel]
    }
    fn set_pressed(&mut self, part: Option<Part>) {
        self.pressed = part;
    }
    fn set_active(&mut self, active: bool) {
        self.active = active;
        if !active {
            self.open = false;
        }
    }
    fn show_keys(&mut self) {
        self.keys = true;
    }
    fn enter(&self) -> Part {
        match self.focus {
            p @ (Part::Cancel | Part::RestoreDefaults) => p,
            _ => Part::Ok,
        }
    }
    fn escape(&self) -> Part {
        Part::Cancel
    }
    /// In the list: Up and Down select another row; F4 opens the selected row's Behavior list, in
    /// which Up and Down choose, Enter and Esc close it.
    fn key(&mut self, key: Key, _: Mods) -> Option<Vec<Effect<Part>>> {
        if self.focus != Part::List || self.rows.is_empty() {
            return None;
        }
        let rows: Vec<usize> =
            self.lines.iter().filter_map(|l| if let Line::Row(i) = l { Some(*i) } else { None }).collect();
        if self.open {
            let last = self.sel.map_or(0, |row| self.options(row).len() - 1);
            match key {
                Key::Up => self.highlight = self.highlight.saturating_sub(1),
                Key::Down => self.highlight = (self.highlight + 1).min(last),
                Key::Home => self.highlight = 0,
                Key::End => self.highlight = last,
                Key::Enter | Key::F4 => self.close_open_list(true),
                Key::Escape => self.close_open_list(false),
                _ => return None,
            }
            return Some(Vec::new());
        }
        let at = self.sel.and_then(|s| rows.iter().position(|&r| r == s));
        let to = match key {
            Key::Up => at.map_or(0, |a| a.saturating_sub(1)),
            Key::Down => at.map_or(0, |a| (a + 1).min(rows.len() - 1)),
            Key::Home => 0,
            Key::End => rows.len() - 1,
            Key::PageUp => at.unwrap_or(0).saturating_sub(self.visible().saturating_sub(1)),
            Key::PageDown => (at.unwrap_or(0) + self.visible().saturating_sub(1)).min(rows.len() - 1),
            Key::F4 if self.sel.is_some() => {
                self.toggle_choices();
                return Some(Vec::new());
            }
            _ => return None,
        };
        self.select(rows[to]);
        Some(Vec::new())
    }
    fn alt_key(&mut self, key: Key) -> bool {
        if matches!(key, Key::Down | Key::Up) && self.focus == Part::List && self.sel.is_some() {
            self.toggle_choices();
            return true;
        }
        false
    }
    fn access(&mut self, ch: char) -> Vec<Effect<Part>> {
        if text::matches_access_key(self.restore_label(), ch) {
            vec![Effect::Activate(Part::RestoreDefaults)]
        } else {
            Vec::new()
        }
    }
    fn space(&mut self) -> Vec<Effect<Part>> {
        match self.focus {
            p @ (Part::Ok | Part::Cancel | Part::RestoreDefaults) => vec![Effect::Activate(p)],
            _ => Vec::new(),
        }
    }
    fn wheel(&mut self, notches: i32) {
        self.scroll_to((self.top as i32 - 3 * notches).max(0) as usize);
    }
    fn hover(&mut self, x: i32, y: i32) -> bool {
        if self.open
            && let Some(Part::Choice(i)) = self.hit(x, y)
            && self.highlight != i
        {
            self.highlight = i;
            return true;
        }
        false
    }
    fn press(&mut self, part: Option<Part>, _x: i32, _y: i32) -> Press<Part> {
        match part {
            Some(Part::Choice(i)) => {
                self.highlight = i;
                self.close_open_list(true);
                Press::Done
            }
            Some(Part::Behavior) => {
                self.focus = Part::List;
                self.toggle_choices();
                Press::Done
            }
            Some(Part::Line(k)) => {
                self.focus = Part::List;
                if let Some(&Line::Row(i)) = self.lines.get(k) {
                    self.select(i);
                } else {
                    self.open = false;
                }
                Press::Done
            }
            Some(Part::List) => {
                self.focus = Part::List;
                self.open = false;
                Press::Done
            }
            Some(Part::ScrollPageUp) => {
                self.scroll_to(self.top.saturating_sub(self.visible()));
                Press::Done
            }
            Some(Part::ScrollPageDown) => {
                self.scroll_to(self.top + self.visible());
                Press::Done
            }
            Some(Part::ScrollThumb) => {
                self.open = false;
                Press::Grab(Part::ScrollThumb, self.top as i32)
            }
            Some(p @ (Part::ScrollUp | Part::ScrollDown)) => {
                self.scroll_to(if p == Part::ScrollUp { self.top.saturating_sub(1) } else { self.top + 1 });
                Press::Hold(p)
            }
            Some(p) => {
                self.open = false;
                if !matches!(p, Part::TitleClose | Part::TitleHelp) {
                    self.focus = p;
                }
                Press::Hold(p)
            }
            None => {
                self.open = false;
                Press::Nothing
            }
        }
    }
    fn drag(&mut self, part: Part, grab_y: i32, value: i32, _x: i32, y: i32) -> bool {
        let (Part::ScrollThumb, Some(scroll)) = (part, self.scroll()) else { return false };
        let before = self.top;
        self.top = scroll.dragged(value, y - grab_y);
        self.top != before
    }
    fn release(&mut self, part: Part) -> Vec<Effect<Part>> {
        match part {
            Part::ScrollUp | Part::ScrollDown => Vec::new(),
            p => vec![Effect::Activate(p)],
        }
    }
}

impl XpNotifyWindow {
    /// Restore Defaults: every row back to Hide when inactive (in effect at OK).
    pub fn restore_defaults(&mut self) {
        self.choices.iter_mut().for_each(|c| *c = Choice::Default);
        self.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> XpNotifyWindow {
        let row = |name: &str, current: bool| Row { picture: None, name: name.into(), current };
        XpNotifyWindow::new(
            Era::Win2000,
            vec![
                (row("Volume", true), Choice::Show),
                (row("Mail", true), Choice::Default),
                (row("Old", false), Choice::Hide),
            ],
        )
    }

    #[test]
    fn current_and_past_items_each_under_their_heading() {
        let w = window();
        assert_eq!(w.lines, vec![Line::Heading(true), Line::Row(0), Line::Row(1), Line::Heading(false), Line::Row(2)]);
        assert_eq!(
            [behavior(Choice::Default), behavior(Choice::Hide), behavior(Choice::Show)],
            ["Hide when inactive", "Always hide", "Always show"]
        );
    }

    #[test]
    fn a_rows_behavior_is_chosen_from_its_drop_down_and_restore_defaults_puts_all_back() {
        let mut w = window();
        // A click on Mail's line selects it; its Behavior field appears; a click opens the list.
        let r = w.rect(Part::Line(2)).unwrap();
        assert_eq!(w.hit(r.x + 30, r.y + 5), Some(Part::Line(2)));
        w.press(Some(Part::Line(2)), 0, 0);
        assert_eq!(w.selected(), Some(1));
        let field = w.rect(Part::Behavior).unwrap();
        assert_eq!(w.hit(field.x + 5, field.y + 5), Some(Part::Behavior));
        w.press(Some(Part::Behavior), 0, 0);
        let always_hide = w.rect(Part::Choice(1)).unwrap();
        assert_eq!(w.hit(always_hide.x + 5, always_hide.y + 5), Some(Part::Choice(1)));
        w.press(Some(Part::Choice(1)), 0, 0);
        assert_eq!(w.changes(), vec![(1, Choice::Hide)]);
        // By the keyboard: Down to Old (the heading is skipped), F4, Up, Enter.
        w.key(Key::Down, Mods::default());
        assert_eq!(w.selected(), Some(2));
        w.key(Key::F4, Mods::default());
        w.key(Key::Up, Mods::default());
        w.key(Key::Enter, Mods::default());
        assert_eq!(w.changes(), vec![(1, Choice::Hide), (2, Choice::Default)]);
        w.restore_defaults();
        assert_eq!(w.choices, vec![Choice::Default; 3]);
        assert_eq!((w.enter(), w.escape()), (Part::Ok, Part::Cancel));
    }

    /// Bevel95's own speaker shows until it is hidden on purpose, under XP too: its row never offers
    /// nor claims "Hide when inactive".
    #[test]
    fn a_system_icon_is_shown_or_hidden_and_reads_always_show_when_left_alone() {
        let row = |name: &str| Row { picture: None, name: name.into(), current: true };
        let mut w = XpNotifyWindow::new(Era::Win2000, vec![(row("Volume"), Choice::Default), (row("Mail"), Choice::Default)])
            .with_system(vec![true, false]);
        assert_eq!((w.shown(0), w.shown(1)), (Choice::Show, Choice::Default));
        w.key(Key::Home, Mods::default());
        w.key(Key::F4, Mods::default());
        assert_eq!(w.highlight, 1, "opens on Always show");
        assert!(w.rect(Part::Choice(1)).is_some() && w.rect(Part::Choice(2)).is_none());
        w.key(Key::End, Mods::default());
        w.key(Key::Enter, Mods::default());
        assert!(w.changes().is_empty(), "left alone stays left alone");
        w.key(Key::F4, Mods::default());
        w.key(Key::Up, Mods::default());
        w.key(Key::Enter, Mods::default());
        assert_eq!(w.changes(), [(0, Choice::Hide)]);
        w.restore_defaults();
        assert!(w.changes().is_empty());
        w.key(Key::Down, Mods::default());
        w.key(Key::F4, Mods::default());
        assert!(w.rect(Part::Choice(2)).is_some(), "a program's icon keeps XP's three");
    }

    /// Vista's list holds 13 rows exactly; the field of the last one stays inside the list.
    #[test]
    fn the_selected_rows_field_never_leaves_the_list() {
        let rows = |n: usize| (0..n).map(|i| (Row { picture: None, name: format!("Program {i}"), current: true }, Choice::Default)).collect::<Vec<_>>();
        for n in [3, 12, 13, 14, 40] {
            for mut w in [XpNotifyWindow::new(Era::Win2000, rows(n)), XpNotifyWindow::vista(Era::Win2000, rows(n))] {
                for key in std::iter::once(Key::End).chain(std::iter::repeat_n(Key::Up, n)) {
                    w.key(key, Mods::default());
                    let field = w.rect(Part::Behavior).unwrap();
                    assert!(field.bottom() < w.places().list.bottom(), "{n} rows, vista {}: {field:?}", w.vista);
                }
            }
        }
    }

    #[test]
    fn xp_has_the_reference_controls_and_only_nonempty_groups() {
        let mut w = XpNotifyWindow::new(
            Era::Win2000,
            vec![(Row { picture: None, name: "Mail".into(), current: true }, Choice::Default)],
        );
        let tahoma = crate::text::stored("Tahoma", 11, false).unwrap();
        let bold = crate::text::stored("Tahoma", 11, true).unwrap();
        w.layout(&Fonts { regular: &tahoma, bold: &bold });
        assert_eq!(w.lines, [Line::Heading(true), Line::Row(0)]);
        assert_eq!(w.size(), (354, 422 - crate::luna::TALLER));
        assert_eq!(dialog::wrap(text::ms_sans_serif(), intro(), w.places().list.w).len(), 3);
        assert_eq!(w.rect(Part::List), Some(Rect::new(12, 103, 330, 208)));
        w.key(Key::Down, Mods::default());
        assert_eq!(w.rect(Part::Behavior), Some(Rect::new(199, 156, 124, 21)));
        w.key(Key::F4, Mods::default());
        let hide = w.rect(Part::Choice(1)).unwrap();
        assert_eq!(hide, Rect::new(200, 191, 122, 13));
        assert!(w.hover(hide.x, hide.y));
        w.key(Key::Escape, Mods::default());
        assert!(!w.list_is_open());
        assert!(w.changes().is_empty());
    }

    #[test]
    fn the_dialog_gives_translations_room() {
        let font = text::ms_sans_serif();
        let fonts = Fonts { regular: font, bold: text::ms_sans_serif_bold() };
        for lang in crate::language::Language::TRANSLATED {
            text::extra::with_metrics(lang, || {
                let mut w = window();
                w.layout(&fonts);
                w.select(0);
                let m = w.places();
                let field = w.behavior_rect().unwrap();
                assert!(dialog::wrap(font, intro(), m.list.w).len() <= 3, "{lang:?}");
                assert!(font.measure(instruction()) <= m.list.w, "{lang:?}");
                assert!(font.measure_label(w.restore_label()) <= m.restore.w - 12, "{lang:?}");
                assert!(text::access_letter(w.restore_label()).is_some_and(|ch| !w.access(ch).is_empty()), "{lang:?}");
                for ch in CHOICES {
                    assert!(font.measure(behavior(ch)) <= field.w - 24, "{lang:?}");
                }
            });
        }
    }

    #[test]
    fn every_icon_remains_reachable_in_a_long_list() {
        let rows = (0..32)
            .map(|i| (Row { picture: None, name: format!("Program {i}"), current: i < 27 }, Choice::Default))
            .collect();
        let mut w = XpNotifyWindow::new(Era::Win2000, rows);
        let thumb = w.rect(Part::ScrollThumb).unwrap();
        assert_eq!(w.hit(thumb.x, thumb.y), Some(Part::ScrollThumb));
        assert!(w.drag(Part::ScrollThumb, thumb.y, 0, thumb.x, thumb.y + 300));
        assert!(w.line_rect(w.lines.len() - 1).is_some());
        w.key(Key::Home, Mods::default());
        assert_eq!(w.selected(), Some(0));
        w.key(Key::End, Mods::default());
        assert_eq!(w.selected(), Some(31));
        w.wheel(30);
        assert!(w.rect(Part::Behavior).is_none());
        w.key(Key::F4, Mods::default());
        let show = w.rect(Part::Choice(2)).unwrap();
        assert_eq!(w.hit(show.x, show.y), Some(Part::Choice(2)));
        assert!(show.bottom() <= w.places().restore.y);
        w.press(Some(Part::Choice(2)), show.x, show.y);
        assert_eq!(w.changes(), [(31, Choice::Show)]);
    }
}
