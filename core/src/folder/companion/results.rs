//! The results in the file area, as XP's search window shows them: a details list over the
//! window's own view (which keeps its own way of showing files), the magnifying glass under it.

use super::art::{self, Id};
use super::*;
use crate::fb::Framebuffer;

const HEAD: i32 = 20;
const ROW: i32 = 17;
const COLUMNS: [(&str, i32); 5] =
    [("Name", 180), ("In Folder", 220), ("Size", 70), ("Type", 110), ("Date Modified", 130)];

const fn rgb(v: u32) -> u32 {
    0xFF00_0000 | v
}

fn size_text(f: &engine::Found) -> String {
    if f.folder { String::new() } else { format!("{} KB", f.size.div_ceil(1024)) }
}

fn type_text(f: &engine::Found) -> String {
    match f.path.extension() {
        _ if f.folder => "File Folder".to_string(),
        Some(e) => format!("{} File", e.to_string_lossy().to_uppercase()),
        None => "File".to_string(),
    }
}

impl Companion {
    /// The list's place: what the sidebar leaves of `area`.
    fn files(&self, area: Rect) -> Rect {
        Rect::new(area.x + self.width, area.y, (area.w - self.width).max(0), area.h)
    }

    /// How many whole rows fit, and the first one shown.
    fn found_rows(&self, area: Rect) -> (i32, i32) {
        let fit = ((area.h - HEAD) / ROW).max(1);
        let most = (self.outcome.results.len() as i32 - fit).max(0);
        (fit, self.found_scroll.clamp(0, most))
    }

    fn found_bar(&self, area: Rect) -> Option<Rect> {
        let files = self.files(area);
        let (fit, _) = self.found_rows(area);
        (self.outcome.results.len() as i32 > fit && files.h > HEAD + 3 * BAR && files.w > BAR)
            .then(|| Rect::new(files.right() - BAR, files.y + HEAD, BAR, files.h - HEAD))
    }

    pub(super) fn found_scroll_by(&mut self, area: Rect, rows: i32) {
        self.found_scroll = self.found_rows(area).1 + rows;
        self.found_scroll = self.found_rows(area).1;
    }

    /// The scroll bar's arrows (-1, 1) and pages (-2, 2).
    pub(super) fn found_step(&mut self, area: Rect, by: i8) {
        let page = if by.abs() == 2 { self.found_rows(area).0 } else { 1 };
        self.found_scroll_by(area, i32::from(by.signum()) * page);
    }

    pub(super) fn found_hit(&self, area: Rect, x: i32, y: i32) -> Option<Hit> {
        let files = self.files(area);
        if !self.shown || !files.contains(x, y) {
            return None;
        }
        let (fit, first) = self.found_rows(area);
        if let Some(bar) = self.found_bar(area)
            && bar.contains(x, y)
        {
            let half = bar.y + bar.h / 2;
            let by = if y < bar.y + BAR {
                -1
            } else if y >= bar.bottom() - BAR {
                1
            } else if y < half {
                -2
            } else {
                2
            };
            return Some(Hit::FoundScroll(by));
        }
        let n = first + (y - files.y - HEAD).div_euclid(ROW);
        let on_row = y >= files.y + HEAD && n < first + fit && (n as usize) < self.outcome.results.len();
        Some(if on_row { Hit::Found(n as u16) } else { Hit::FoundBlank })
    }

    /// A key while the list has the keyboard. `None`: it is not one of the list's.
    pub(super) fn found_key(&mut self, area: Rect, key: Key) -> Option<Ask> {
        let last = self.outcome.results.len().checked_sub(1);
        let page = self.found_rows(area).0 as usize;
        let at = self.selected;
        let to = match key {
            Key::Enter => return Some(self.act(Action::OpenResult)),
            Key::Up => at.map_or(0, |n| n.saturating_sub(1)),
            Key::Down => at.map_or(0, |n| n + 1),
            Key::PageUp => at.map_or(0, |n| n.saturating_sub(page)),
            Key::PageDown => at.map_or(0, |n| n + page),
            Key::Home => 0,
            Key::End => usize::MAX,
            Key::Tab | Key::Escape => return None,
            _ => return Some(Ask::Nothing),
        };
        if let Some(last) = last {
            let to = to.min(last);
            self.selected = Some(to);
            let (fit, first) = self.found_rows(area);
            let to = to as i32;
            self.found_scroll = first.clamp((to - fit + 1).max(0), to);
        }
        Some(Ask::Nothing)
    }

    pub(super) fn paint_found(&self, fb: &mut Framebuffer, fonts: &Fonts, area: Rect) {
        let files = self.files(area);
        if files.w <= 0 || files.h <= HEAD {
            return;
        }
        let mut list = Framebuffer::new(files.w, files.h, rgb(0xFFFFFF));
        let glass = art::get(Id::Magnifier);
        if files.w >= glass.w && files.h >= glass.h {
            glass.draw(&mut list, 0, files.w - glass.w, files.h - glass.h);
        }
        let font = fonts.regular;
        let text_y = (ROW - font.height) / 2;
        let (fit, first) = self.found_rows(area);
        // (One row more than fits whole: its top still shows.)
        for (n, found) in self.outcome.results.iter().enumerate().skip(first as usize).take(fit as usize + 1) {
            let y = HEAD + (n as i32 - first) * ROW;
            let chosen = self.selected == Some(n);
            let folder = found.path.parent().map(|p| p.display().to_string()).unwrap_or_default();
            let date = found.modified.map_or_else(String::new, |secs| {
                let secs = secs as i64;
                let day = Today::at(secs, self.today.utc_offset_secs);
                let of_day = (secs + self.today.utc_offset_secs).rem_euclid(86_400);
                let (h, m) = (of_day / 3600, of_day / 60 % 60);
                let half = if h < 12 { "AM" } else { "PM" };
                format!("{}/{}/{} {}:{m:02} {half}", day.month, day.day, day.year, (h + 11) % 12 + 1)
            });
            let cells = [found.name.clone(), folder, size_text(found), type_text(found), date];
            let mut x = 0;
            for (k, (text, (_, w))) in cells.iter().zip(COLUMNS).enumerate() {
                let lead = if k == 0 { 22 } else { 6 };
                let wide = font.measure(text).min(w - lead - 4);
                // Each cell on its own picture, so that a long text is cut at the column's edge.
                let mut cell = Framebuffer::new(w - 4, ROW, 0);
                for cy in 0..ROW {
                    for cx in 0..w - 4 {
                        let under = if x + cx < files.w && y + cy < files.h { list.get(x + cx, y + cy) } else { 0 };
                        cell.set(cx, cy, under);
                    }
                }
                let lit = chosen && k == 0;
                if lit {
                    cell.fill(Rect::new(lead - 2, 0, wide + 4, ROW), rgb(0x316AC5));
                }
                font.draw(&mut cell, lead, text_y, text, rgb(if lit { 0xFFFFFF } else { 0x000000 }));
                if k == 0 {
                    let pic = if found.folder { Id::Documents } else { Id::File };
                    art::get(pic).draw_sized(&mut cell, 0, Rect::new(2, 0, 16, 16));
                }
                list.blit(&cell, x, y);
                x += w;
            }
        }
        list.fill(Rect::new(0, 0, files.w, HEAD), rgb(0xEBEADB));
        list.hline(0, HEAD - 1, files.w, rgb(0xCBC7B8));
        let mut x = 0;
        for (label, w) in COLUMNS {
            font.draw(&mut list, x + 6, (HEAD - font.height) / 2, label, rgb(0x000000));
            list.fill(Rect::new(x + w - 2, 3, 1, HEAD - 6), rgb(0xC7C5B2));
            x += w;
        }
        fb.blit(&list, files.x, files.y);
        if let Some(bar) = self.found_bar(area) {
            use crate::luna_scroll::{self, Arrow, State};
            luna_scroll::track(fb, bar, true, State::Normal);
            luna_scroll::arrow(fb, Rect::new(bar.x, bar.y, BAR, BAR), Arrow::Up, State::Normal);
            let down = Rect::new(bar.x, bar.bottom() - BAR, BAR, BAR);
            luna_scroll::arrow(fb, down, Arrow::Down, State::Normal);
            let room = bar.h - 2 * BAR;
            let total = self.outcome.results.len() as i32;
            let len = (room * fit / total).max(8).min(room);
            let at = bar.y + BAR + (room - len) * first / (total - fit).max(1);
            luna_scroll::thumb(fb, Rect::new(bar.x, at, BAR, len), true, State::Normal);
        }
    }
}
