//! XP's Search Results list, separate from the open folder's view and selection.
//! Painting, hit testing, wheel, arrow keys and dragging use the same clipped viewport.

use super::art::{self, Id};
use super::*;
use crate::fb::Framebuffer;
use crate::folder::xp_files;
use crate::luna_scroll::{self, Arrow, State};
use crate::xp_icons::{self, XpIcon};

// XP Search Results at 800 by 600. The header begins at (204,112), first row at (204,132).
// The last column extends off screen. Its width follows from the horizontal thumb.
const HEAD: i32 = xp_files::HEADER_H;
const ROW: i32 = 17;
const WIDTHS: [i32; 5] = [180, 180, 96, 120, 120];
const PAN: i32 = 16;
const INK: u32 = 0xFF00_0000;
const PAPER: u32 = 0xFFFF_FFFF;
const SELECT: u32 = 0xFF31_6AC5;

struct Results {
    body: Rect,
    first: i32,
    rows: i32,
    left: i32,
    down: Option<Bar>,
    across: Option<Bar>,
}

/// Coordinates within the bar are pixels. The list's position counts rows down or pixels across.
#[derive(Clone, Copy)]
struct Bar {
    rect: Rect,
    vertical: bool,
    pos: i32,
    limit: i32,
    at: i32,
    len: i32,
}

impl Bar {
    fn new(rect: Rect, vertical: bool, total: i32, page: i32, pos: i32) -> Self {
        let track = (if vertical { rect.h } else { rect.w }) - 2 * BAR;
        let limit = total - page;
        let len = ((track * page + total / 2) / total).clamp(8, track - 1);
        let at = BAR + ((track - len) * pos + limit / 2) / limit;
        Self { rect, vertical, pos, limit, at, len }
    }

    fn span(self) -> i32 {
        if self.vertical { self.rect.h } else { self.rect.w }
    }

    fn portion(self, start: i32, len: i32) -> Rect {
        let r = self.rect;
        if self.vertical { Rect::new(r.x, r.y + start, BAR, len) } else { Rect::new(r.x + start, r.y, len, BAR) }
    }

    fn hit(self, x: i32, y: i32) -> Option<Hit> {
        if !self.rect.contains(x, y) {
            return None;
        }
        let n = if self.vertical { y - self.rect.y } else { x - self.rect.x };
        let step = if self.vertical { 1 } else { 3 };
        Some(if n < BAR {
            Hit::FoundScroll(-step)
        } else if n >= self.span() - BAR {
            Hit::FoundScroll(step)
        } else if n < self.at {
            Hit::FoundScroll(-step - 1)
        } else if n >= self.at + self.len {
            Hit::FoundScroll(step + 1)
        } else {
            Hit::FoundThumb(self.vertical)
        })
    }

    fn dragged(self, from: i32, grab: i32, point: i32) -> i32 {
        let travel = i64::from(self.span() - 2 * BAR - self.len);
        let delta = i64::from(point) - i64::from(grab);
        let n = (delta * i64::from(self.limit) + delta.signum() * travel / 2) / travel;
        (i64::from(from) + n).clamp(0, i64::from(self.limit)) as i32
    }

    fn paint(self, fb: &mut Framebuffer, hot: Option<Hit>) {
        let state = |hit| if Some(hit) == hot { State::Hot } else { State::Normal };
        let (before, after, step) =
            if self.vertical { (Arrow::Up, Arrow::Down, 1) } else { (Arrow::Left, Arrow::Right, 3) };
        luna_scroll::track(fb, self.rect, self.vertical, State::Normal);
        luna_scroll::arrow(fb, self.portion(0, BAR), before, state(Hit::FoundScroll(-step)));
        luna_scroll::arrow(fb, self.portion(self.span() - BAR, BAR), after, state(Hit::FoundScroll(step)));
        luna_scroll::thumb(fb, self.portion(self.at, self.len), self.vertical, state(Hit::FoundThumb(self.vertical)));
    }
}

impl Results {
    fn bar(&self, vertical: bool) -> Option<Bar> {
        if vertical { self.down } else { self.across }
    }
}

impl Companion {
    fn files(&self, area: Rect) -> Rect {
        area.inset(self.width, 0, 0, 0)
    }

    fn results(&self, area: Rect) -> Results {
        let files = self.files(area);
        let width: i32 = WIDTHS.iter().sum();
        let total = self.outcome.results.len() as i32;
        let mut body = files.inset(0, HEAD, 0, 0);
        // Each bar can make the other necessary. Leave enough room for both arrows and a
        // movable thumb even if the user makes the window very small.
        let room = 2 * BAR + 9;
        let mut vertical = false;
        let mut horizontal = false;
        for _ in 0..2 {
            if !horizontal && body.w >= room && body.w < width && body.h >= BAR + if vertical { room } else { ROW } {
                body.h -= BAR;
                horizontal = true;
            }
            if !vertical && body.h >= room && total > body.h / ROW && body.w >= BAR + if horizontal { room } else { 1 }
            {
                body.w -= BAR;
                vertical = true;
            }
        }
        let rows = (body.h / ROW).max(1);
        let first = self.found_scroll.clamp(0, (total - rows).max(0));
        let left = self.found_x.clamp(0, (width - body.w).max(0));
        let down = vertical.then(|| Bar::new(Rect::new(body.right(), body.y, BAR, body.h), true, total, rows, first));
        let across =
            horizontal.then(|| Bar::new(Rect::new(body.x, body.bottom(), body.w, BAR), false, width, body.w, left));
        Results { body, first, rows, left, down, across }
    }

    /// Tabbing into the list starts with a visible row and clears the sidebar's caret.
    pub(super) fn focus_found(&mut self, area: Rect) {
        self.focus = None;
        self.found_focus = true;
        let list = self.results(area);
        if let Some(n) = self.selected {
            self.found_scroll = list.first.clamp((n as i32 - list.rows + 1).max(0), n as i32);
        } else if !self.outcome.results.is_empty() {
            self.selected = Some(list.first as usize);
        }
    }

    pub(super) fn found_scroll_by(&mut self, area: Rect, rows: i32) {
        let list = self.results(area);
        let limit = (self.outcome.results.len() as i32 - list.rows).max(0);
        self.found_scroll = list.first.saturating_add(rows).clamp(0, limit);
    }

    /// Arrows and page clicks down (1, 2) and across (3, 4), negative to go back.
    pub(super) fn found_step(&mut self, area: Rect, by: i8) {
        let list = self.results(area);
        let direction = i32::from(by.signum());
        match by.unsigned_abs() {
            1 => self.found_scroll_by(area, direction),
            2 => self.found_scroll_by(area, direction * list.rows),
            3 | 4 => {
                let step = if by.unsigned_abs() == 3 { PAN } else { list.body.w };
                let limit = (WIDTHS.iter().sum::<i32>() - list.body.w).max(0);
                self.found_x = (list.left + direction * step).clamp(0, limit);
            }
            _ => {}
        }
    }

    pub(super) fn found_offset(&self, area: Rect, vertical: bool) -> i32 {
        self.results(area).bar(vertical).map_or(0, |bar| bar.pos)
    }

    pub(crate) fn drag_found(&mut self, area: Rect, vertical: bool, from: i32, point: i32) -> bool {
        let Some(bar) = self.results(area).bar(vertical).filter(|_| self.shown) else { return false };
        let next = bar.dragged(from, self.grab, point);
        if vertical {
            self.found_scroll = next;
        } else {
            self.found_x = next;
        }
        next != bar.pos
    }

    pub(super) fn found_hit(&self, area: Rect, x: i32, y: i32) -> Option<Hit> {
        if !self.shown || !self.files(area).contains(x, y) {
            return None;
        }
        let list = self.results(area);
        for bar in [list.down, list.across].into_iter().flatten() {
            if let Some(hit) = bar.hit(x, y) {
                return Some(hit);
            }
        }
        if list.body.contains(x, y) {
            let row = list.first + (y - list.body.y) / ROW;
            if (row as usize) < self.outcome.results.len() {
                return Some(Hit::Found(row as u16));
            }
        }
        Some(Hit::FoundBlank)
    }

    /// A key while the list has the keyboard. Tab and Escape go back to the companion.
    pub(super) fn found_key(&mut self, area: Rect, key: Key) -> Option<Ask> {
        let list = self.results(area);
        let at = self.selected;
        let by = (list.rows - 1).max(1) as usize;
        let to = match key {
            Key::Enter => return Some(self.act(Action::OpenResult)),
            Key::Left | Key::Right => {
                self.found_step(area, if key == Key::Left { -3 } else { 3 });
                return Some(Ask::Nothing);
            }
            Key::Up => at.map_or(0, |n| n.saturating_sub(1)),
            Key::Down => at.map_or(0, |n| n + 1),
            Key::PageUp => at.map_or(0, |n| n.saturating_sub(by)),
            Key::PageDown => at.map_or(0, |n| n + by),
            Key::Home => 0,
            Key::End => usize::MAX,
            Key::Tab | Key::Escape => return None,
            _ => return Some(Ask::Nothing),
        };
        if let Some(last) = self.outcome.results.len().checked_sub(1) {
            let to = to.min(last);
            self.selected = Some(to);
            self.found_scroll = list.first.clamp((to as i32 - list.rows + 1).max(0), to as i32);
        }
        Some(Ask::Nothing)
    }

    pub(super) fn paint_found(&self, fb: &mut Framebuffer, fonts: &Fonts, area: Rect) {
        fb.fill(self.files(area), PAPER);
        let list = self.results(area);
        let b = list.body;
        if b.w <= 0 || b.h <= 0 {
            return;
        }
        let font = fonts.regular;
        let header = Rect::new(b.x, b.y - HEAD, self.files(area).w, HEAD);
        xp_files::paint_search_header(fb, font, &WIDTHS, header, b.x - list.left);
        let mut body = Framebuffer::new(b.w, b.h, PAPER);
        let glass = art::get(Id::Magnifier);
        glass.draw(&mut body, 0, b.w - glass.w, b.h - glass.h);
        if self.outcome.results.is_empty() {
            let message = if self.running.is_some() {
                "Searching..."
            } else if self.outcome.truncated {
                "Search stopped."
            } else {
                "Search is complete. There are no results to display."
            };
            font.draw(&mut body, 4, 1, &font.elide(message, (b.w - 8).max(0)), INK);
        }
        // A final part-row is both visible and clickable. The header and both bars stay
        // outside this surface so text and icons clip at all four edges, also when scrolled.
        let first = list.first as usize;
        for (index, found) in self.outcome.results.iter().skip(first).take(((b.h + ROW - 1) / ROW) as usize).enumerate()
        {
            let y = index as i32 * ROW;
            let selected = self.selected == Some(index + first);
            let focused = self.active && self.found_focus;
            let lit = selected && focused;
            let (kind, description) = file_kind(found);
            let icon_x = 4 - list.left;
            if icon_x + 16 > 0 {
                let icon = |size| {
                    let picture = xp_icons::icon(kind, size);
                    if lit { crate::desktop_art::selected(&picture, SELECT) } else { picture }
                };
                crate::luna::draw_xp_icon(&mut body, (b.x, b.y), &icon(16), icon_x, y, |n| Some(icon(n)));
            }
            let mut x = -list.left;
            for (column, width) in WIDTHS.into_iter().enumerate() {
                let start = x;
                x += width;
                if x <= 0 || start >= b.w {
                    continue;
                }
                let text = match column {
                    0 => found.name.clone(),
                    1 => found.path.parent().map(|p| p.display().to_string()).unwrap_or_default(),
                    2 => size_text(found),
                    3 => description.clone(),
                    _ => modified_text(found.modified, self.today.utc_offset_secs),
                };
                let lead = if column == 0 { 22 } else { 6 };
                let text = font.elide(&text, width - lead - 6);
                let w = font.measure(&text);
                let tx = if column == 2 { x - 6 - w } else { start + lead };
                if selected && column == 0 {
                    let r = Rect::new(tx - 2, y, w + 4, ROW);
                    body.fill(r, if lit { SELECT } else { 0xFFEC_E9D8 });
                    if lit {
                        crate::dialog::focus_dots(&mut body, r, (r.x, y), SELECT ^ 0x00FF_FFFF);
                    }
                }
                font.draw(&mut body, tx, y + 2, &text, if lit && column == 0 { PAPER } else { INK });
            }
        }
        fb.blit(&body, b.x, b.y);
        for bar in [list.down, list.across].into_iter().flatten() {
            bar.paint(fb, self.hot);
        }
        if list.down.is_some() && list.across.is_some() {
            luna_scroll::corner(fb, Rect::new(b.right(), b.bottom(), BAR, BAR));
        }
    }
}

fn size_text(f: &engine::Found) -> String {
    if f.folder { String::new() } else { format!("{} KB", crate::file_props::words::commas(f.size.div_ceil(1024))) }
}

/// Use XP's own registered kinds without asking the shell for any result on the UI thread.
fn file_kind(f: &engine::Found) -> (XpIcon, String) {
    if f.folder {
        return (XpIcon::Folder, "File Folder".to_owned());
    }
    let kind = crate::file_kinds::decide(crate::theme::Era::Win2000, &f.name);
    let program = kind.picture == crate::file_kinds::Choice::OwnOrProgram;
    let icon = xp_icons::for_file(&f.name, program).unwrap_or(XpIcon::Unknown);
    let description = match (kind.type_name, f.path.extension()) {
        (Some(name), _) => name.to_owned(),
        (_, Some(ext)) if !ext.is_empty() => format!("{} File", ext.to_string_lossy().to_uppercase()),
        _ => "File".to_owned(),
    };
    (icon, description)
}

fn modified_text(utc: Option<u64>, offset: i64) -> String {
    let Some(local) = utc.and_then(|s| i64::try_from(s).ok()).and_then(|s| s.checked_add(offset)) else {
        return String::new();
    };
    let day = Today::at(local, 0);
    let of_day = local.rem_euclid(86_400);
    let (hour, minute) = (of_day / 3600, of_day / 60 % 60);
    let half = if hour < 12 { "AM" } else { "PM" };
    format!("{}/{}/{} {}:{minute:02} {half}", day.month, day.day, day.year, (hour + 11) % 12 + 1)
}
#[cfg(test)]
mod results_tests {
    use super::*;

    const AREA: Rect = Rect::new(0, 112, 800, 458);

    fn companion(count: usize) -> Companion {
        let mut c = Companion::new(Places::default(), Today::default(), Prefs::default());
        c.shown = true;
        c.active = true;
        c.view = View::Results;
        // Identical displayed names in different folders must never be used as identifiers.
        c.outcome.results = (0..count)
            .map(|n| engine::Found {
                name: "Leaf.txt".into(),
                path: PathBuf::from(format!("Group{n}")).join("Leaf.txt"),
                folder: false,
                size: 1,
                modified: Some(0),
            })
            .collect();
        c
    }

    #[test]
    fn xp_results_geometry_and_scroll_hit_targets() {
        let c = companion(6);
        let list = c.results(AREA);
        assert_eq!(list.body, Rect::new(204, 132, 596, 421));
        assert!(list.down.is_none());
        let bar = list.across.unwrap();
        assert_eq!(bar.rect, Rect::new(204, 553, 596, 17));
        assert_eq!(bar.portion(bar.at, bar.len), Rect::new(221, 553, 481, 17));
        assert_eq!(c.found_hit(AREA, 203, 132), None);
        assert_eq!(c.found_hit(AREA, 226, 131), Some(Hit::FoundBlank));
        assert_eq!(c.found_hit(AREA, 226, 132), Some(Hit::Found(0)));
        assert_eq!(c.found_hit(AREA, 226, 148), Some(Hit::Found(0)));
        assert_eq!(c.found_hit(AREA, 226, 149), Some(Hit::Found(1)));
        assert_eq!(c.found_hit(AREA, 226, 234), Some(Hit::FoundBlank));
        assert_eq!(c.found_hit(AREA, 204, 561), Some(Hit::FoundScroll(-3)));
        assert_eq!(c.found_hit(AREA, 450, 561), Some(Hit::FoundThumb(false)));
        assert_eq!(c.found_hit(AREA, 750, 561), Some(Hit::FoundScroll(4)));
        assert_eq!(c.found_hit(AREA, 799, 561), Some(Hit::FoundScroll(3)));
    }

    #[test]
    fn mouse_wheel_thumb_and_partial_row_share_the_same_bounds() {
        let mut c = companion(100);
        let list = c.results(AREA);
        assert_eq!(list.body, Rect::new(204, 132, 579, 421));
        assert_eq!(c.found_hit(AREA, 300, 552), Some(Hit::Found(24)));
        assert_eq!(c.found_hit(AREA, 790, 561), Some(Hit::FoundBlank));
        for (vertical, x, y) in [(true, 790, 163), (false, 270, 561)] {
            let hit = Hit::FoundThumb(vertical);
            assert_eq!(c.found_hit(AREA, x, y), Some(hit));
            assert!(matches!(c.press(hit, x, y, false, AREA), Some(Press::Grab(_, 0))));
            assert!(c.drag_found(AREA, vertical, 0, 2000));
        }
        assert_eq!((c.found_scroll, c.found_x), (76, 117));
        assert_eq!(c.found_hit(AREA, 240, 539), Some(Hit::Found(99)));
        assert_eq!(c.found_hit(AREA, 240, 540), Some(Hit::FoundBlank));
        c.hover(Some(Hit::Found(99)));
        assert!(c.wheel(AREA, 1));
        assert_eq!((c.found_scroll, c.found_x), (73, 117));
        let wider = Rect::new(5, 8, 1000, 1800);
        let list = c.results(wider);
        assert!(list.down.is_none() && list.across.is_none());
        assert_eq!((list.first, list.left), (0, 0));
        assert!(!c.drag_found(wider, true, 73, 120));
    }

    #[test]
    fn keys_and_double_click_choose_the_exact_row_even_for_duplicate_names() {
        let mut c = companion(100);
        c.focus_found(AREA);
        assert_eq!(c.selected, Some(0));
        assert_eq!(c.found_key(AREA, Key::End), Some(Ask::Nothing));
        assert_eq!(c.found_scroll, 76);
        let target = c.outcome.results[99].path.clone();
        assert_eq!(c.found_key(AREA, Key::Delete), Some(Ask::Nothing));
        assert_eq!(c.found_key(AREA, Key::Enter), Some(Ask::Open(target, false)));
        let _ = c.found_key(AREA, Key::Home);
        assert_eq!(c.found_scroll, 0);
        let _ = c.found_key(AREA, Key::Down);
        assert_eq!(c.selected, Some(1));
        let target = c.outcome.results[1].path.clone();
        let _ = c.found_key(AREA, Key::Right);
        assert_eq!(c.found_x, PAN);
        let hit = c.found_hit(AREA, 615, 149).unwrap();
        c.press(Hit::Found(0), 615, 132, false, AREA);
        assert_eq!(c.double_click(hit), None);
        c.press(hit, 615, 149, false, AREA);
        assert_eq!(c.double_click(hit), Some(Ask::Open(target, false)));
        assert_eq!(c.found_key(AREA, Key::Tab), None);
        assert_eq!(c.found_key(AREA, Key::Escape), None);
        c.leave_results();
        assert_eq!(c.found_hit(AREA, 615, 149), None);
    }

    #[test]
    fn dates_cross_midnight_and_sizes_round_up_like_xp() {
        assert_eq!(modified_text(Some(0), -60), "12/31/1969 11:59 PM");
        assert_eq!(modified_text(Some(0), 0), "1/1/1970 12:00 AM");
        assert_eq!(modified_text(Some(42_300), 900), "1/1/1970 12:00 PM");
        assert_eq!(modified_text(Some(86_400 - 60), 120), "1/2/1970 12:01 AM");
        assert_eq!(modified_text(None, 0), "");
        assert_eq!(modified_text(Some(u64::MAX), 0), "");
        let mut c = companion(1);
        let f = &mut c.outcome.results[0];
        assert_eq!(file_kind(f).0, XpIcon::Text);
        assert_eq!(size_text(f), "1 KB");
        f.size = 1_024_001;
        assert_eq!(size_text(f), "1,001 KB");
        f.folder = true;
        assert_eq!(file_kind(f).0, XpIcon::Folder);
        assert_eq!(size_text(f), "");
    }
}
