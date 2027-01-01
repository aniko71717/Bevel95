//! XP's Search Companion in the folder window. All dimensions are at 96 dpi.

use super::views::{Item, Kind, LINE, Laid, row_height, wrap};
use super::*;
use crate::fb::Framebuffer;
use crate::folder::pane;
use crate::{luna_controls, luna_scroll};

const fn rgb(v: u32) -> u32 {
    0xFF00_0000 | v
}

const PANEL: u32 = rgb(0xD6DFF7);
const FIELD: u32 = rgb(0x7F9DB9);
const SELECT: u32 = rgb(0x316AC5);
const TEXT: u32 = rgb(0x000000);
const GRAY: u32 = rgb(0x808080);
const WHITE: u32 = rgb(0xFFFFFF);
const FACE: u32 = rgb(0xECE9D8);
const DOT: u32 = PANEL ^ 0xFFFFFF;

fn marquee(fb: &mut Framebuffer, r: Rect, ms: u32) {
    art::get(Id::Progress).draw(fb, 0, r.x, r.y);
    // The three 6px blocks advance by one pitch, with two unpainted
    // columns between them. Leave the outer four columns of the track.
    let first = ((ms / 100) % 20) as i32 - 3;
    for i in 0..3 {
        let x = r.x + 4 + 8 * (first + i);
        if x >= r.x + 4 && x + 6 <= r.right() - 4 {
            art::get(Id::ProgressSteps).draw(fb, i as usize, x, r.y + 3);
        }
    }
}

fn background(y: i32, height: i32) -> u32 {
    let channel = |a: i32, b: i32| ((a * (height - y) + b * y - i32::from(y != 0)) / height) as u32;
    rgb((channel(140, 100) << 16) | (channel(170, 135) << 8) | channel(230, 220))
}

/// Insets of the white outline and the blue fill in XP's balloon.
/// With the character hidden, XP uses a smaller corner radius.
fn panel(fb: &mut Framebuffer, r: Rect, hidden: bool) {
    const LARGE: [(i32, i32); 7] = [(6, 0), (4, 7), (2, 4), (2, 3), (1, 2), (1, 2), (0, 2)];
    const SMALL: [(i32, i32); 3] = [(2, 0), (1, 3), (0, 2)];
    let corners = if hidden { &SMALL[..] } else { &LARGE[..] };
    for row in 0..r.h {
        let n = row.min(r.h - 1 - row) as usize;
        let (edge, fill) = corners.get(n).copied().unwrap_or((0, 1));
        fb.hline(r.x + edge, r.y + row, r.w - 2 * edge, WHITE);
        if fill > 0 {
            fb.hline(r.x + fill, r.y + row, r.w - 2 * fill, PANEL);
        }
    }
}

/// Paint label text at the measured pen, underlining only the access
/// letter on its own line, or the whole link on hover.
fn lines(
    fb: &mut Framebuffer,
    font: &Font,
    at: (i32, i32),
    rows: &[String],
    color: u32,
    key: Option<usize>,
    hot: bool,
) -> i32 {
    let mut width = 0;
    let mut offset = 0;
    for (n, line) in rows.iter().enumerate() {
        let (x, y) = (at.0, at.1 + n as i32 * LINE);
        let w = font.draw(fb, x, y, line, color);
        width = width.max(w);
        if hot {
            fb.hline(x, y + LINE - 1, w, color);
        } else if let Some(k) = key.and_then(|k| k.checked_sub(offset))
            && let Some((dx, advance)) = font.key_span(line, k)
        {
            fb.hline(x + dx, y + LINE - 1, advance, color);
        }
        offset += line.chars().count() + 1;
    }
    width
}

fn choice(fb: &mut Framebuffer, font: &Font, r: Rect, name: &str, icon: Option<Mark>, selected: bool, enabled: bool) {
    let mut x = r.x + 2;
    if let Some(icon) = icon {
        let y = r.y + (r.h - 16) / 2;
        match icon {
            Mark::Art(id) => art::get(id).draw(fb, 0, x, y),
            Mark::Folder => fb.draw_icon(&crate::xp_icons::icon(crate::xp_icons::XpIcon::Folder, 16), x, y),
        }
        x += 20;
    }
    let text = font.elide(name, (r.right() - x - 1).max(0));
    if selected {
        let band = if icon.is_some() { Rect::new(x - 1, r.y + 1, font.measure(&text) + 2, r.h - 2) } else { r };
        fb.fill(band, SELECT);
        crate::dialog::focus_dots(fb, band, (0, 0), SELECT ^ 0xFFFFFF);
    }
    let color = if selected {
        WHITE
    } else if enabled {
        TEXT
    } else {
        GRAY
    };
    font.draw(fb, x, r.y + (r.h - font.height + 1) / 2, &text, color);
}

impl Companion {
    fn text_box(&self, fb: &mut Framebuffer, font: &Font, r: Rect, id: FieldId, enabled: bool, focused: bool) {
        luna_controls::field(fb, r, enabled);
        let edit = &self.fields[id as usize];
        let bg = if enabled {
            WHITE
        } else if id == FieldId::Size {
            fb.fill(r.inset(1, 1, 1, 1), PANEL);
            PANEL
        } else {
            fb.fill(r.inset(1, 1, 1, 1), WHITE);
            fb.fill(r.inset(2, 2, 2, 2), FACE);
            FACE
        };
        let mut inner = Framebuffer::new((r.w - 12).max(1), r.h - 4, bg);
        let color = if enabled { TEXT } else { rgb(0xACA899) };
        let upto = |n: usize| font.measure(&edit.text.chars().take(n).collect::<String>());
        let caret = upto(edit.caret);
        let scroll = if focused { (caret - inner.width + 2).max(0) } else { 0 };
        edit.scroll.set(scroll);
        let y = (inner.height - font.height) / 2;
        font.draw(&mut inner, -scroll, y, &edit.text, color);
        let (s, e) = edit.selection();
        if focused && s < e {
            let sel: String = edit.text.chars().skip(s).take(e - s).collect();
            let x = upto(s) - scroll;
            inner.fill(Rect::new(x, y, font.measure(&sel), font.height), SELECT);
            font.draw(&mut inner, x, y, &sel, WHITE);
        } else if focused && self.caret_on {
            inner.vline(caret - scroll, y, font.height, TEXT);
        }
        fb.blit(&inner, r.x + 6, r.y + 2);
    }

    #[allow(clippy::too_many_arguments)]
    fn item(&self, fb: &mut Framebuffer, fonts: &Fonts, item: &Item, r: Rect, hot: bool, held: bool, focused: bool) {
        let pick = |bold: bool| if bold { fonts.bold } else { fonts.regular };
        let focus = |fb: &mut Framebuffer, rect: Rect| {
            if focused {
                crate::dialog::focus_dots(fb, rect, (0, 0), DOT);
            }
        };
        match &item.kind {
            Kind::Text { lines: l, bold } => {
                lines(fb, pick(*bold), (r.x, r.y), l, TEXT, item.marked, false);
            }
            Kind::Link { icon, lines: l } => {
                art::get(*icon).draw(fb, 0, r.x, r.y);
                let color = if item.action.is_some() { TEXT } else { GRAY };
                let w = lines(fb, fonts.regular, (r.x + 21, r.y + 1), l, color, item.marked, hot);
                focus(fb, Rect::new(r.x + 19, r.y, (w + 3).min(r.w - 19), LINE * l.len() as i32 + 2));
            }
            Kind::Check { on, lines: l } | Kind::Radio { on, lines: l } => {
                if matches!(item.kind, Kind::Radio { .. }) {
                    luna_controls::radio_button(fb, r.x, r.y, *on, held, true);
                } else {
                    luna_controls::check_box(fb, r.x, r.y, *on, held, item.action.is_some());
                }
                let color = if item.action.is_some() { TEXT } else { GRAY };
                let w =
                    lines(fb, pick(*on), (r.x + 19, r.y), l, color, if focused { None } else { item.marked }, false);
                if focused {
                    let label = Rect::new(r.x + 18, r.y, (w + 2).min(r.w - 18), r.h);
                    crate::dialog::focus_dots(fb, label, (label.x, label.y), DOT);
                }
            }
            Kind::Button { label } | Kind::Browse(label) => {
                use luna_controls::State;
                let enabled = item.action.is_some();
                let state = if !enabled {
                    State::Disabled as i32
                } else if held {
                    State::Pressed as i32
                } else if hot {
                    State::Hot as i32
                } else if matches!(*label, "Search" | "Stop" | "OK")
                    || (*label == "Back" && matches!(self.view, View::Results | View::RoverMenu | View::Prefs))
                {
                    4
                } else {
                    State::Normal as i32
                };
                let caption = match item.key {
                    Some('B') => "&Back",
                    Some('R') => "Sea&rch",
                    Some('S') => "&Stop",
                    _ => label,
                };
                luna_controls::push_button_in(fb, fonts.regular, r, caption, state, focused, enabled, true);
            }
            Kind::Field { id, enabled } => self.text_box(fb, fonts.regular, r, *id, *enabled, focused),
            Kind::FileType => {
                luna_controls::field(fb, r, true);
                let name = fonts.regular.elide("(All Files and Folders)", r.w - 42);
                fonts.regular.draw(fb, r.x + 23, r.y + 5, &name, GRAY);
                luna_controls::combo_button(fb, Rect::new(r.right() - 19, r.y + 1, 18, r.h - 2), false, false);
            }
            Kind::Combo { id, enabled } => {
                if *enabled {
                    luna_controls::field(fb, r, true);
                } else {
                    fb.frame(r, rgb(0xC9C7BA), rgb(0xC9C7BA));
                    fb.frame(r.inset(1, 1, 1, 1), rgb(0xF5F4EA), rgb(0xF5F4EA));
                }
                let rows = self.combo_rows(*id);
                if let Some((name, icon)) = rows.get(self.combos[*id as usize]).or_else(|| rows.first()) {
                    let label = r.inset(if icon.is_some() { 1 } else { 2 }, 2, 18, 2);
                    choice(fb, fonts.regular, label, name, *icon, focused, *enabled);
                }
                luna_controls::combo_button(fb, Rect::new(r.right() - 19, r.y + 1, 18, r.h - 2), held, *enabled);
            }
            Kind::Category { title, open } => {
                let l = wrap(Some(fonts.bold), title, r.w - 24);
                let y = r.y + (r.h - LINE * l.len() as i32) / 2;
                lines(fb, fonts.bold, (r.x + 1, y), &l, TEXT, None, hot);
                art::get(if *open { Id::Collapse } else { Id::Expand }).draw(fb, 0, r.right() - 21, r.y + 2);
                focus(fb, r);
            }
            Kind::Box => {
                fb.fill(r, WHITE);
                fb.frame(r, FIELD, FIELD);
            }
            Kind::Plate(name) => {
                fb.fill(r, SELECT);
                static TITLE: std::sync::LazyLock<Font> =
                    std::sync::LazyLock::new(|| crate::text::stored("Tahoma", 17, true).unwrap());
                let w = TITLE.measure(name);
                TITLE.draw(fb, r.x + (r.w - w) / 2, r.y + (r.h - TITLE.height) / 2, name, WHITE);
            }
            Kind::Marquee => marquee(fb, r, self.marquee_ms),
            Kind::Preview => {
                let (id, n) = self.preview_frame();
                art::get(id).draw(fb, n, r.x, r.y);
            }
        }
    }

    pub(crate) fn paint(&self, fb: &mut Framebuffer, fonts: &Fonts, area: Rect, held: Option<Hit>, active: bool) {
        let fonts = &Fonts {
            regular: self.font.as_ref().unwrap_or(fonts.regular),
            bold: self.bold.as_ref().unwrap_or(fonts.bold),
        };
        let l: Laid = self.layout(area);
        if l.sidebar.w <= 0 || l.sidebar.h <= 0 {
            return;
        }
        if self.shown {
            self.paint_found(fb, fonts, area);
        }
        fb.fill(Rect::new(l.title.right(), l.sidebar.y, l.sidebar.right() - l.title.right(), l.sidebar.h), FACE);
        let close = if held == Some(Hit::Close) { 2 } else { u8::from(self.hot == Some(Hit::Close)) };
        pane::paint_header_xp(fb, fonts.regular, l.title, "Search Companion", Some(l.close), close);
        for row in 0..l.content.h {
            fb.hline(l.content.x, l.content.y + row, l.content.w, background(row, l.content.h));
        }
        if l.bubble.h > 16 && l.bubble.w > 16 {
            panel(fb, l.bubble, self.prefs.character_off);
            let clip = l.panel;
            let mut inner = Framebuffer::new(clip.w.max(1), clip.h.max(1), PANEL);
            for (i, item) in l.items.iter().enumerate() {
                let me = Hit::Item(i as u16);
                let focused = active && self.active && self.focus == Some(i as u16);
                let hot = self.hot == Some(me);
                let r = item.rect;
                if item.pinned() {
                    if r.w >= 40 && r.y >= l.bubble.y + 2 {
                        self.item(fb, fonts, item, r, hot, held == Some(me), focused);
                    }
                } else if r.bottom() > clip.y && r.y < clip.bottom() {
                    let local = Rect::new(r.x - clip.x, r.y - clip.y, r.w, r.h);
                    let pointer = luna_controls::hot().map(|(x, y)| (x - clip.x, y - clip.y));
                    crate::luna::within((clip.x, clip.y), Some(Rect::new(0, 0, clip.w, clip.h)), || {
                        luna_controls::with_hot(pointer, || {
                            self.item(&mut inner, fonts, item, local, hot, held == Some(me), focused);
                        });
                    });
                }
            }
            if clip.w > 0 && clip.h > 0 {
                fb.blit(&inner, clip.x, clip.y);
            }
            if let Some(r) = l.notice
                && r.y >= l.bubble.y + 2
            {
                let message = fonts.regular.elide("Check the date or size.", r.w);
                fonts.regular.draw(fb, r.x, r.y, &message, TEXT);
            }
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
        if !self.prefs.character_off && l.bubble.h > 16 && l.speech.right() <= l.content.right() {
            art::get(Id::Speech).draw(fb, 0, l.speech.x, l.speech.y);
        }
        if let Some((id, n)) = self.rover_frame()
            && l.rover.y >= l.content.y
            && l.rover.right() <= l.content.right()
        {
            art::get(id).draw(fb, n, l.rover.x, l.rover.y);
        }
    }

    /// The open list and Rover's balloon can extend beyond the sidebar.
    pub(crate) fn paint_over(&self, fb: &mut Framebuffer, fonts: &Fonts, area: Rect) {
        if self.drop.is_none() && self.view != View::Character {
            return;
        }
        let fonts = &Fonts {
            regular: self.font.as_ref().unwrap_or(fonts.regular),
            bold: self.bold.as_ref().unwrap_or(fonts.bold),
        };
        let l = self.layout(area);
        if let Some((r, top, combo)) = l.drop {
            fb.fill(r, WHITE);
            fb.frame(r, TEXT, TEXT);
            let at = self.drop.map_or(0, |d| d.1);
            let row_h = row_height(combo);
            let shown = ((r.h - 2) / row_h) as usize;
            for (n, (name, icon)) in self.combo_rows(combo).iter().enumerate().skip(top).take(shown) {
                let indent = match icon {
                    Some(Mark::Art(Id::Drive) | Mark::Folder) => 11,
                    Some(_) => 1,
                    None => 0,
                };
                let row = Rect::new(r.x + 1 + indent, r.y + 1 + (n - top) as i32 * row_h, r.w - 2 - indent, row_h);
                choice(fb, fonts.regular, row, name, *icon, n == at, true);
            }
        }
        if let Some(b) = l.balloon {
            balloon(fb, fonts.regular, b);
        }
    }
}

fn balloon(fb: &mut Framebuffer, font: &Font, b: Rect) {
    let body = b.inset(16, 0, 0, 0);
    let fill = rgb(0xFFFFE1);
    for row in 0..body.h {
        let y = body.y + row;
        let n = row.min(body.h - row - 1);
        let edge = [5, 3, 2, 1, 1].get(n as usize).copied().unwrap_or(0);
        fb.hline(body.x + edge, y, body.w - 2 * edge, TEXT);
        if n > 0 {
            let inset = [0, 5, 3, 2, 2, 1].get(n as usize).copied().unwrap_or(1);
            fb.hline(body.x + inset, y, body.w - 2 * inset, fill);
        }
    }
    for i in 0..16 {
        let x = body.x - i - 1;
        let y = body.y + 22 + i;
        fb.hline(x, y, i + 1, TEXT);
        if i < 15 {
            fb.hline(x + 2, y, i, fill);
        }
    }
    let text = wrap(Some(font), BALLOON_TEXT, body.w - 20);
    lines(fb, font, (body.x + 10, body.y + 10), &text, TEXT, None, false);
}
