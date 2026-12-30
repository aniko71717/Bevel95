//! The sidebar's look (search-panel.css, Luna blue).

use super::views::{Item, Kind, Laid, wrap};
use super::*;
use crate::fb::Framebuffer;
use crate::{luna_controls, luna_scroll};

const fn rgb(v: u32) -> u32 {
    0xFF00_0000 | v
}
/// css `.sc-content`, `.sc-panel`, fields, the drop list and the name plate.
const CONTENT_TOP: u32 = rgb(0x8BA9E5);
const CONTENT_BOTTOM: u32 = rgb(0x6588DC);
const PANEL: u32 = rgb(0xD6DFF7);
const EDGE: u32 = rgb(0xFFFFFF);
const FIELD: u32 = rgb(0x7F9DB9);
const SELECT: u32 = rgb(0x316AC5);
const PLATE_EDGE: u32 = rgb(0x245098);
const TEXT: u32 = rgb(0x000000);
const GRAY: u32 = rgb(0x808080);
const WHITE: u32 = rgb(0xFFFFFF);
const FACE: u32 = rgb(0xECE9D8);
const LINE: i32 = 14;

// XP's marquee bar, its pixels read from a screenshot of one (140 x 13): the left and right ends,
// the column repeated between them, and the three blocks, each a little stronger than the last.
const BAR_LEFT: [[u32; 4]; 13] = [
    [0xFFFFFF, 0xACABA7, 0x7F7E7D, 0x686868],
    [0xACABA6, 0x777777, 0xBEBEBE, 0xBEBEBE],
    [0x7F7E7D, 0xBEBEBE, 0xBEBEBE, 0xEFEFEF],
    [0x686868, 0xBEBEBE, 0xEFEFEF, 0xEFEFEF],
    [0x686868, 0xBEBEBE, 0xEFEFEF, 0xFFFFFF],
    [0x686868, 0xBEBEBE, 0xEFEFEF, 0xFFFFFF],
    [0x686868, 0xBEBEBE, 0xEFEFEF, 0xFFFFFF],
    [0x686868, 0xBEBEBE, 0xEFEFEF, 0xFFFFFF],
    [0x686868, 0xBEBEBE, 0xEFEFEF, 0xFFFFFF],
    [0x686868, 0xBEBEBE, 0xEFEFEF, 0xFFFFFF],
    [0x7F7E7D, 0xBEBEBE, 0xEFEFEF, 0xEFEFEF],
    [0xACABA7, 0x777777, 0xEFEFEF, 0xEFEFEF],
    [0xFFFFFF, 0xACABA6, 0x7F7E7D, 0x686868],
];
const BAR_RIGHT: [[u32; 3]; 13] = [
    [0x686868, 0x686868, 0xEFEFEF],
    [0xBEBEBE, 0x686868, 0xB3B3B3],
    [0xEFEFEF, 0xBEBEBE, 0x818181],
    [0xEFEFEF, 0xEFEFEF, 0x686868],
    [0xFFFFFF, 0xEFEFEF, 0x686868],
    [0xFFFFFF, 0xEFEFEF, 0x686868],
    [0xFFFFFF, 0xEFEFEF, 0x686868],
    [0xFFFFFF, 0xEFEFEF, 0x686868],
    [0xFFFFFF, 0xEFEFEF, 0x686868],
    [0xFFFFFF, 0xEFEFEF, 0x686868],
    [0xEFEFEF, 0xEFEFEF, 0x7F7E7D],
    [0xEFEFEF, 0x777777, 0xACABA6],
    [0x7F7E7D, 0xACABA7, 0xFFFFFF],
];
const BAR_BLOCKS: [[u32; 7]; 3] = [
    [0xE9FAEA, 0xDDF8DD, 0xD1F5D2, 0xC9F4CA, 0xCEF5CF, 0xDBF7DC, 0xE2F9E2],
    [0xD5F6D5, 0xBCF1BD, 0xA5ECA6, 0x95E997, 0x9FEBA0, 0xB9F0BA, 0xC6F3C7],
    [0xC0F1C1, 0x9CEA9D, 0x7AE37B, 0x62DE64, 0x70E172, 0x97E999, 0xAAEDAB],
];

/// The bar in `r`, `ms` after it started: the blocks come in at the left, move 8 pixels every
/// 100 ms and leave at the right.
fn marquee(fb: &mut Framebuffer, r: Rect, ms: u32) {
    for (row, (left, right)) in BAR_LEFT.iter().zip(&BAR_RIGHT).enumerate() {
        let y = r.y + row as i32;
        let middle = match row {
            0 | 12 => 0x686868,
            1 => 0xBEBEBE,
            2 | 11 => 0xEFEFEF,
            _ => 0xFFFFFF,
        };
        fb.hline(r.x, y, r.w, rgb(middle));
        for (x, &c) in left.iter().enumerate() {
            fb.set(r.x + x as i32, y, rgb(c));
        }
        for (x, &c) in right.iter().enumerate() {
            fb.set(r.right() - 3 + x as i32, y, rgb(c));
        }
    }
    // Inside the ends; three blocks of 6 with 2 between them are 22 wide.
    let (from, to) = (r.x + 3, r.right() - 3);
    let travel = (to - from + 22).max(1);
    let start = from - 22 + (ms / 100 * 8 % travel as u32) as i32;
    for (n, shades) in BAR_BLOCKS.iter().enumerate() {
        for x in start + n as i32 * 8..start + n as i32 * 8 + 6 {
            if x >= from && x < to {
                for (row, &c) in shades.iter().enumerate() {
                    fb.set(x, r.y + 3 + row as i32, rgb(c));
                }
            }
        }
    }
}

/// `a` and `b` mixed, `t` of `of` towards `b`.
fn mix(a: u32, b: u32, t: i32, of: i32) -> u32 {
    let of = of.max(1);
    let ch = |s: u32| ((((a >> s) & 0xFF) as i32 * (of - t) + ((b >> s) & 0xFF) as i32 * t) / of) as u32;
    0xFF00_0000 | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// css `.sc-panel`: an 8-pixel round corner with a 1-pixel edge.
fn panel(fb: &mut Framebuffer, r: Rect) {
    const CUT: [i32; 8] = [5, 3, 2, 1, 1, 0, 0, 0];
    let cut = |row: i32| CUT.get(row.min(r.h - 1 - row).max(0) as usize).copied().unwrap_or(0);
    for row in 0..r.h {
        let (c, y) = (cut(row), r.y + row);
        fb.hline(r.x + c, y, r.w - 2 * c, PANEL);
        let edge =
            if row == 0 || row == r.h - 1 { r.w - 2 * c } else { (cut(row - 1) - c).max(cut(row + 1) - c).max(1) };
        fb.hline(r.x + c, y, edge, EDGE);
        fb.hline(r.right() - c - edge, y, edge, EDGE);
    }
}

fn lines(fb: &mut Framebuffer, font: &Font, x: i32, y: i32, lines: &[String], color: u32, underline: bool) {
    for (n, line) in lines.iter().enumerate() {
        let at = y + n as i32 * LINE;
        let w = font.draw(fb, x, at, line, color);
        if underline {
            fb.hline(x, at + font.ascent + 1, w, color);
        }
    }
}

fn tri_close(fb: &mut Framebuffer, r: Rect) {
    for i in 0..8 {
        for x in [r.x + 4 + i, r.x + 5 + i] {
            fb.set(x, r.y + 4 + i, TEXT);
            fb.set(x, r.y + 11 - i, TEXT);
        }
    }
}

impl Companion {
    fn text_box(&self, fb: &mut Framebuffer, font: &Font, r: Rect, id: FieldId, enabled: bool, focused: bool) {
        fb.fill(r, WHITE);
        fb.frame(r, FIELD, FIELD);
        let edit = &self.fields[id as usize];
        let mut inner = Framebuffer::new((r.w - 8).max(1), (r.h - 2).max(1), WHITE);
        let color = if enabled { TEXT } else { GRAY };
        let tall = r.h > 25;
        if tall {
            let rows = wrap(Some(font), &edit.text, inner.width);
            let (s, e) = edit.selection();
            let mut at = 0;
            for (n, line) in rows.iter().enumerate() {
                let y = 3 + n as i32 * LINE;
                let len = line.chars().count();
                if focused && s < e && s < at + len && e > at {
                    let pre: String = line.chars().take(s.saturating_sub(at)).collect();
                    let sel: String =
                        line.chars().skip(s.saturating_sub(at)).take(e.min(at + len) - s.max(at)).collect();
                    let x = font.measure(&pre);
                    inner.fill(Rect::new(x, y, font.measure(&sel), font.height), SELECT);
                    font.draw(&mut inner, 0, y, line, color);
                    font.draw(&mut inner, x, y, &sel, WHITE);
                } else {
                    font.draw(&mut inner, 0, y, line, color);
                }
                if focused
                    && self.caret_on
                    && s == e
                    && edit.caret >= at
                    && (edit.caret <= at + len || n + 1 == rows.len())
                {
                    let pre: String = line.chars().take(edit.caret - at).collect();
                    inner.vline(font.measure(&pre).min(inner.width - 1), y, font.height, TEXT);
                }
                // The space the line break took.
                at += len + 1;
            }
        } else {
            let upto = |n: usize| font.measure(&edit.text.chars().take(n).collect::<String>());
            let caret = upto(edit.caret);
            let scroll = if focused { (caret - inner.width + 2).max(0) } else { 0 };
            edit.scroll.set(scroll);
            let y = (inner.height - font.height) / 2;
            font.draw(&mut inner, -scroll, y, &edit.text, color);
            let (s, e) = edit.selection();
            if focused && s < e {
                let sel: String = edit.text.chars().skip(s).take(e - s).collect();
                inner.fill(Rect::new(upto(s) - scroll, y, font.measure(&sel), font.height), SELECT);
                font.draw(&mut inner, upto(s) - scroll, y, &sel, WHITE);
            } else if focused && self.caret_on {
                inner.vline(caret - scroll, y, font.height, TEXT);
            }
        }
        fb.blit(&inner, r.x + 4, r.y + 1);
    }

    #[allow(clippy::too_many_arguments)]
    fn item(&self, fb: &mut Framebuffer, fonts: &Fonts, item: &Item, r: Rect, hot: bool, held: bool, focused: bool) {
        let pick = |bold: bool| if bold { fonts.bold } else { fonts.regular };
        match &item.kind {
            Kind::Text { lines: l, bold } => lines(fb, pick(*bold), r.x, r.y, l, TEXT, false),
            Kind::Link { icon, lines: l, bold } => {
                if let Some(id) = icon {
                    art::get(*id).draw_sized(fb, 0, Rect::new(r.x, r.y, 16, 16));
                }
                lines(fb, pick(*bold), r.x + 22, r.y + 1, l, TEXT, hot);
            }
            Kind::Check { on, lines: l, bold } => {
                luna_controls::check_box(fb, r.x, r.y + 1, *on, held, true);
                lines(fb, pick(*bold), r.x + 17, r.y + 1, l, TEXT, false);
            }
            Kind::Radio { on, lines: l, bold } => {
                luna_controls::radio_button(fb, r.x, r.y + 1, *on, held, true);
                lines(fb, pick(*bold), r.x + 17, r.y + 1, l, TEXT, false);
            }
            Kind::Button { label } => {
                use luna_controls::State;
                let state = match (held, hot) {
                    (true, _) => State::Pressed as i32,
                    (false, true) => State::Hot as i32,
                    // At rest every one of them has the blue edge.
                    _ => 4,
                };
                luna_controls::push_button_in(fb, fonts.regular, r, label, state, focused, true, true)
            }
            Kind::Field { id, enabled } => self.text_box(fb, fonts.regular, r, *id, *enabled, focused),
            Kind::Combo { id, enabled } => {
                fb.fill(r, WHITE);
                fb.frame(r, FIELD, FIELD);
                let rows = self.combo_rows(*id);
                let (name, icon) = &rows[self.combos[*id as usize].min(rows.len() - 1)];
                let mut inner = Framebuffer::new((r.w - 20).max(1), r.h - 2, WHITE);
                let mut x = 2;
                if let Some(icon) = icon {
                    let y = (inner.height - 16) / 2;
                    art::get(*icon).draw_sized(&mut inner, 0, Rect::new(x, y, 16, 16));
                    x += 20;
                }
                let y = (inner.height - fonts.regular.height) / 2;
                fonts.regular.draw(&mut inner, x, y, name, if *enabled { TEXT } else { GRAY });
                fb.blit(&inner, r.x + 1, r.y + 1);
                art::get(if hot { Id::DropDownHot } else { Id::DropDown }).draw(
                    fb,
                    0,
                    r.right() - 17,
                    r.y + (r.h - 18) / 2,
                );
            }
            Kind::Category { title, open } => {
                let w = fonts.bold.draw(fb, r.x, r.y + 3, title, TEXT);
                if hot {
                    fb.hline(r.x, r.y + 4 + fonts.bold.ascent, w, TEXT);
                }
                art::get(if *open { Id::Collapse } else { Id::Expand }).draw(fb, 0, r.right() - 18, r.y);
            }
            Kind::Result { n, icon, name } => {
                let chosen = self.selected == Some(*n);
                art::get(*icon).draw_sized(fb, 0, Rect::new(r.x, r.y, 16, 16));
                let mut inner = Framebuffer::new((r.w - 19).max(1), r.h - 1, PANEL);
                if chosen {
                    let w = (fonts.regular.measure(name) + 4).min(inner.width);
                    inner.fill(Rect::new(0, 0, w, inner.height), SELECT);
                }
                let w = fonts.regular.draw(&mut inner, 2, 1, name, if chosen { WHITE } else { TEXT });
                if hot && !chosen {
                    inner.hline(2, 2 + fonts.regular.ascent, w, TEXT);
                }
                fb.blit(&inner, r.x + 19, r.y);
            }
            Kind::Box => {
                fb.fill(r, WHITE);
                fb.frame(r, FIELD, FIELD);
            }
            Kind::Plate(name) => {
                fb.fill(r, SELECT);
                fb.frame(r, PLATE_EDGE, PLATE_EDGE);
                let w = fonts.bold.measure(name);
                fonts.bold.draw(fb, r.x + (r.w - w) / 2, r.y + (r.h - fonts.bold.height) / 2, name, WHITE);
            }
            Kind::Marquee => marquee(fb, r, self.marquee_ms),
            Kind::Preview => {
                let (id, n) = self.preview_frame();
                art::get(id).draw_sized(fb, n, r);
            }
        }
        // The keyboard's place (buttons and boxes show their own).
        if focused && !matches!(item.kind, Kind::Button { .. } | Kind::Field { .. }) {
            crate::dialog::focus_dots(fb, r, (r.x, r.y), TEXT);
        }
    }

    /// Paints the sidebar at the left of `area`; `held` is the part the mouse holds down.
    pub(crate) fn paint(&self, fb: &mut Framebuffer, fonts: &Fonts, area: Rect, held: Option<Hit>, active: bool) {
        let l: Laid = self.layout(area);
        if l.sidebar.w <= 0 || l.sidebar.h <= 0 {
            return;
        }
        if self.shown {
            self.paint_found(fb, fonts, area);
        }
        fb.fill(l.title, FACE);
        fonts.bold.draw(fb, l.title.x + 6, l.title.y + (l.title.h - fonts.bold.height) / 2, "Search", TEXT);
        if self.hot == Some(Hit::Close) || held == Some(Hit::Close) {
            fb.frame(
                l.close,
                if held == Some(Hit::Close) { GRAY } else { WHITE },
                if held == Some(Hit::Close) { WHITE } else { GRAY },
            );
        }
        tri_close(fb, l.close);
        fb.fill(Rect::new(l.content.right(), l.content.y, l.sidebar.right() - l.content.right(), l.content.h), FACE);
        for row in 0..l.content.h {
            fb.hline(
                l.content.x,
                l.content.y + row,
                l.content.w,
                mix(CONTENT_TOP, CONTENT_BOTTOM, row, l.content.h - 1),
            );
        }
        if l.panel.h > 16 {
            panel(fb, l.panel);
            // The view, clipped to inside the panel's edge.
            let clip = Rect::new(l.panel.x + 1, l.panel.y + 1, l.panel.w - 2, l.panel.h - 2);
            let mut inner = Framebuffer::new(clip.w, clip.h, PANEL);
            for y in 0..clip.h {
                for x in 0..clip.w {
                    inner.set(x, y, fb.get(clip.x + x, clip.y + y));
                }
            }
            for (i, item) in l.items.iter().enumerate() {
                if item.rect.bottom() <= clip.y || item.rect.y >= clip.bottom() {
                    continue;
                }
                let r = Rect::new(item.rect.x - clip.x, item.rect.y - clip.y, item.rect.w, item.rect.h);
                let me = Hit::Item(i as u16);
                let focused = active && self.active && self.focus == Some(i as u16);
                self.item(&mut inner, fonts, item, r, self.hot == Some(me), held == Some(me), focused);
            }
            fb.blit(&inner, clip.x, clip.y);
            if let Some(bar) = l.bar {
                luna_scroll::track(fb, bar, true, luna_scroll::State::Normal);
                luna_scroll::arrow(
                    fb,
                    Rect::new(bar.x, bar.y, BAR, BAR),
                    luna_scroll::Arrow::Up,
                    luna_scroll::State::Normal,
                );
                luna_scroll::arrow(
                    fb,
                    Rect::new(bar.x, bar.bottom() - BAR, BAR, BAR),
                    luna_scroll::Arrow::Down,
                    luna_scroll::State::Normal,
                );
                if let Some(t) = l.thumb {
                    luna_scroll::thumb(fb, t, true, luna_scroll::State::Normal);
                }
            }
        }
        if !self.prefs.character_off {
            art::get(Id::Speech).draw(fb, 0, l.speech.x, l.speech.y);
        }
        if let Some((id, n)) = self.rover_frame() {
            art::get(id).draw(fb, n, l.rover.x, l.rover.y);
        }
    }

    /// What lies over the whole window: the open drop list and Rover's balloon.
    pub(crate) fn paint_over(&self, fb: &mut Framebuffer, fonts: &Fonts, area: Rect) {
        let l = self.layout(area);
        if let Some((r, top, combo)) = l.drop {
            fb.fill(r, WHITE);
            fb.frame(r, rgb(0x646464), rgb(0x646464));
            let at = self.drop.map_or(0, |d| d.1);
            for (n, (name, icon)) in self.combo_rows(combo).iter().enumerate().skip(top).take(((r.h - 4) / 17) as usize)
            {
                let row = Rect::new(r.x + 1, r.y + 2 + (n - top) as i32 * 17, r.w - 2, 17);
                if n == at {
                    fb.fill(row, SELECT);
                }
                let mut x = row.x + 4;
                if let Some(icon) = icon {
                    art::get(*icon).draw_sized(fb, 0, Rect::new(x, row.y, 16, 16));
                    x += 20;
                }
                fonts.regular.draw(
                    fb,
                    x,
                    row.y + (row.h - fonts.regular.height) / 2,
                    name,
                    if n == at { WHITE } else { TEXT },
                );
            }
        }
        if let Some(b) = l.balloon {
            art::get(Id::Balloon).draw(fb, 0, b.x, b.y);
            let text = wrap(Some(fonts.regular), BALLOON_TEXT, b.w - 34);
            let h = text.len() as i32 * 13;
            for (n, line) in text.iter().enumerate() {
                let w = fonts.regular.measure(line);
                fonts.regular.draw(
                    fb,
                    b.x + 24 + (b.w - 34 - w) / 2,
                    b.y + (b.h - 8 - h) / 2 + n as i32 * 13,
                    line,
                    TEXT,
                );
            }
        }
    }
}
