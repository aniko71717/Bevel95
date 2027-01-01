//! Windows 7's notification icons dragged by the person (GitHub issue 13): from the box of hidden
//! icons onto the bar ("Show icon and notifications"), from the bar into the box ("Only show
//! notifications"), and to another place among the bar's or the box's icons. Where a dragged icon
//! lands, and the two rows of icons after it landed; the platform keeps the choice and the order
//! (`tray_choice::Choices::set_order`).

use crate::fb::{Framebuffer, Rect};
use crate::tray_choice::Choice;

/// Where an icon is or lands: on the bar, or in the box of hidden icons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Bar,
    Box,
}

/// Where a dragged icon lands: its place and its index among that place's icons once it is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landing {
    pub place: Place,
    pub index: usize,
}

/// The space between two icons' pictures in `place` (`side` their size): on the bar half a picture,
/// in the box a whole one (24 and 32 pixels apart at 100%).
fn gap(place: Place, side: i32) -> i32 {
    if place == Place::Bar { side / 2 } else { side }
}

/// The index a point gives among icons laid out in rows (`icons`, their pictures, the dragged
/// icon's own left out): how many come before it in reading order. The point's row is the lowest
/// whose top is not below it (the first row above them all); an icon comes before the point when
/// its row is above that row, or in that row its whole cell (its picture and half the gap after
/// it) is left of the point. Measured on Windows 7 at 100% and 125%, 2026-12-10: over the right
/// half of an icon's cell the mark still stands before it.
pub fn insertion(icons: &[Rect], place: Place, x: i32, y: i32) -> usize {
    let top = icons.iter().map(|c| c.y).filter(|&t| t <= y).max().or_else(|| icons.iter().map(|c| c.y).min()).unwrap_or(y);
    icons.iter().filter(|c| c.y < top || (c.y == top && c.right() + gap(place, c.w) / 2 <= x)).count()
}

/// Where an icon let go at (x, y) lands, all in screen pixels: in the open box (`boxed`: its window
/// and its icons' cells), on the arrow that opens it (last in the box), or on the bar's
/// notification area (`well`, its icons `bar`). `None` elsewhere: the icon goes back.
pub fn landing(x: i32, y: i32, well: Rect, arrow: Option<Rect>, bar: &[Rect], boxed: Option<(Rect, &[Rect])>) -> Option<Landing> {
    if let Some((window, cells)) = boxed
        && window.contains(x, y)
    {
        return Some(Landing { place: Place::Box, index: insertion(cells, Place::Box, x, y) });
    }
    if let Some(a) = arrow
        && a.contains(x, y)
    {
        return Some(Landing { place: Place::Box, index: boxed.map_or(usize::MAX, |(_, cells)| cells.len()) });
    }
    well.contains(x, y).then(|| Landing { place: Place::Bar, index: insertion(bar, Place::Bar, x, y) })
}

/// The bar's and the box's icons after `icon` landed (each list as shown, `icon` in one of them).
pub fn moved<T: Clone + PartialEq>(bar: &[T], boxed: &[T], icon: &T, to: Landing) -> (Vec<T>, Vec<T>) {
    let mut bar: Vec<T> = bar.iter().filter(|k| *k != icon).cloned().collect();
    let mut boxed: Vec<T> = boxed.iter().filter(|k| *k != icon).cloned().collect();
    let row = if to.place == Place::Bar { &mut bar } else { &mut boxed };
    row.insert(to.index.min(row.len()), icon.clone());
    (bar, boxed)
}

/// Changing rows changes visibility. Reordering within a row keeps the previous choice.
/// System icons start on the bar, other programs in the box.
pub fn choice_after_drop(from: Place, to: Place, system: bool) -> Option<Choice> {
    if from == to {
        return None;
    }
    Some(match (to, system) {
        (Place::Bar, false) => Choice::Show,
        (Place::Box, true) => Choice::Hide,
        _ => Choice::Default,
    })
}

/// How far the pointer goes from the press, sideways or up and down, before the icon is dragged:
/// more than this whatever the scale (measured 2026-12-10 on Windows 7: 4 pixels did not, 5 did,
/// from the bar and the box alike, at 100% and at 125%).
pub const THRESHOLD: i32 = 4;

/// The picture stays above and to the left of the pointer at every size.
pub fn ghost_at(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect::new(x - w, y - h, w, h)
}

/// The dragged icon's picture follows the pointer at half its strength, its bottom right corner
/// at the pointer's point (measured: 50%, the picture from the pointer less its size).
pub const GHOST_ALPHA: u8 = 128;

/// When the last icon is in the box there is no picture to place the bar's mark against.
/// Use the arrow's right edge, where a first cell would start (inferred from the 100% bar).
pub fn drop_mark(to: Landing, icons: &[Rect], well: Rect, arrow: Option<Rect>) -> Option<Rect> {
    if icons.is_empty() && to.place == Place::Bar {
        return Some(Rect::new(arrow?.right() - 3, well.y + 2, 6, well.h - 2));
    }
    mark(icons, to.index, to.place, well)
}

/// Where the insertion mark shows for a landing at `index` among `icons` (pictures on the screen,
/// the dragged one left out, all the scale's size): an I-beam 6 pixels wide whatever the scale,
/// its 2-pixel stem in the gap after the icon before (before the first as far out): in the box in
/// the gap's middle, the cell's height; on the bar 4 pixels after the icon, from the well's second
/// row (`well`) to its last. Measured 2026-12-10 on Windows 7 at 100% and 125%.
pub fn mark(icons: &[Rect], index: usize, place: Place, well: Rect) -> Option<Rect> {
    let index = index.min(icons.len());
    let r = icons.get(index).or(icons.last())?;
    let side = r.w;
    let into = if place == Place::Bar { 4 } else { gap(place, side) / 2 };
    // At a line break put the mark before the next icon, not a full row to its right.
    let stem = match index.checked_sub(1).and_then(|i| icons.get(i)) {
        Some(before) if before.y == r.y => before.right() + into,
        _ => r.x - gap(place, side) + into,
    };
    let (top, h) = if place == Place::Bar { (well.y + 2, well.h - 2) } else { (r.y - side / 2, 2 * side) };
    Some(Rect::new(stem - 2, top, 6, h))
}

/// Windows 7 Basic uses solid black on both surfaces. Only the glass bar lets its colour
/// through the mark. That tint is fitted to one glass colour (1D4673 lit to 255B95).
pub fn mark_ink(place: Place, aero: bool) -> (u32, u8) {
    if aero && place == Place::Bar { (0xFF3D_9AFB, 64) } else { (0xFF00_0000, 255) }
}

/// Paints the I-beam over the whole of `fb` (the mark's size) in `color`: its first and last
/// rows the whole width, the next ones in from them two thirds, the stem a third, all centred.
pub fn paint_mark(fb: &mut Framebuffer, color: u32) {
    let (w, h) = (fb.width, fb.height);
    let u = (w / 6).max(1);
    for (y, width) in [(0, w), (u, 4 * u), (h - 2 * u, 4 * u), (h - u, w)] {
        fb.fill(Rect::new((w - width) / 2, y, width, u), color);
    }
    fb.fill(Rect::new((w - 2 * u) / 2, 2 * u, 2 * u, h - 4 * u), color);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three icons in a row 24 apart: left of the first's middle 0, past the last's 3; in a box of
    /// two rows, a point in the second row counts the whole first row.
    #[test]
    fn a_point_falls_between_icons_in_reading_order() {
        let row: Vec<Rect> = (0..3).map(|i| Rect::new(100 + 24 * i, 10, 16, 16)).collect();
        assert_eq!([95, 125, 152, 200].map(|x| insertion(&row, Place::Box, x, 15)), [0, 1, 2, 3]);
        let grid: Vec<Rect> = (0..5).map(|i| Rect::new(10 + 24 * (i % 3), 10 + 24 * (i / 3), 16, 16)).collect();
        assert_eq!(insertion(&grid, Place::Bar, 5, 40), 3);
        assert_eq!(insertion(&grid, Place::Bar, 40, 40), 4);
        assert_eq!(insertion(&grid, Place::Bar, 60, 15), 2);
        // Measured at 125%: over the right half of the green icon's cell (2351..2370), still before it.
        assert_eq!(insertion(&[Rect::new(2311, 1123, 20, 20), Rect::new(2351, 1123, 20, 20)], Place::Box, 2373, 1135), 1);
        assert_eq!(insertion(&row, Place::Box, 152, 2), 2, "above the row: its row");
    }

    #[test]
    fn an_icon_lands_in_the_box_on_the_bar_or_goes_back() {
        let well = Rect::new(2000, 1283, 500, 40);
        let arrow = Rect::new(2000, 1283, 20, 40);
        let bar: Vec<Rect> = (0..2).map(|i| Rect::new(2030 + 24 * i, 1295, 16, 16)).collect();
        let cells = [Rect::new(1990, 1200, 16, 16)];
        let window = Rect::new(1980, 1190, 60, 60);
        let open = Some((window, &cells[..]));
        assert_eq!(landing(2060, 1300, well, Some(arrow), &bar, None), Some(Landing { place: Place::Bar, index: 1 }));
        assert_eq!(landing(2005, 1300, well, Some(arrow), &bar, open), Some(Landing { place: Place::Box, index: 1 }));
        assert_eq!(landing(2020, 1210, well, Some(arrow), &bar, open), Some(Landing { place: Place::Box, index: 1 }));
        assert_eq!(landing(1500, 700, well, Some(arrow), &bar, open), None);
    }

    /// The marks measured: at 100% on the bar (its well 1275..1314) between icons at 2394 and 2418
    /// the stem at 2414, rows 1277..1314; in the box after the last icon (2312, 1185) at 2336, rows
    /// 1177..1208. At 125% on the bar (1267..1314) between 2386 and 2416 at 2410, rows 1269..1314;
    /// in the box before the icon at 2351 (row 1123) at 2341, rows 1113..1152.
    #[test]
    fn the_mark_stands_in_the_gap() {
        let well = Rect::new(2300, 1275, 200, 40);
        let bar = [Rect::new(2394, 1288, 16, 16), Rect::new(2418, 1288, 16, 16)];
        assert_eq!(mark(&bar, 1, Place::Bar, well), Some(Rect::new(2412, 1277, 6, 38)));
        let boxed = [Rect::new(2312, 1185, 16, 16)];
        assert_eq!(mark(&boxed, 1, Place::Box, well), Some(Rect::new(2334, 1177, 6, 32)));
        let well = Rect::new(2300, 1267, 200, 48);
        let bar = [Rect::new(2386, 1281, 20, 20), Rect::new(2416, 1281, 20, 20)];
        assert_eq!(mark(&bar, 1, Place::Bar, well), Some(Rect::new(2408, 1269, 6, 46)));
        let boxed = [Rect::new(2311, 1123, 20, 20), Rect::new(2351, 1123, 20, 20)];
        assert_eq!(mark(&boxed, 1, Place::Box, well), Some(Rect::new(2339, 1113, 6, 40)));
        assert_eq!(mark(&boxed, 0, Place::Box, well), Some(Rect::new(2299, 1113, 6, 40)));
        assert_eq!(mark(&[], 0, Place::Box, well), None);
        let mut fb = Framebuffer::new(6, 32, 0);
        paint_mark(&mut fb, 1);
        let row = |y: i32| (0..6).map(|x| fb.pixels[(y * 6 + x) as usize]).collect::<Vec<_>>();
        assert_eq!([row(0), row(1), row(5), row(30), row(31)], [vec![1; 6], vec![0, 1, 1, 1, 1, 0], vec![0, 0, 1, 1, 0, 0], vec![0, 1, 1, 1, 1, 0], vec![1; 6]]);
    }

    #[test]
    fn the_first_icon_back_has_a_mark_beside_the_arrow() {
        let well = Rect::new(900, 728, 110, 40);
        let arrow = Some(Rect::new(900, 728, 24, 40));
        let to = landing(927, 748, well, arrow, &[], None).unwrap();
        assert_eq!(to, Landing { place: Place::Bar, index: 0 });
        assert_eq!(drop_mark(to, &[], well, arrow), Some(Rect::new(921, 730, 6, 38)));
        let over_arrow = landing(912, 748, well, arrow, &[], None).unwrap();
        assert_eq!(drop_mark(over_arrow, &[], well, arrow), None);
    }

    #[test]
    fn seven_basic_drag_marks_follow_the_reference_at_100_percent() {
        let well = Rect::new(860, 728, 164, 40);
        let volume = [Rect::new(915, 741, 16, 16)];
        let panel = [Rect::new(865, 653, 16, 16)];
        for (place, icons, x, y, expected) in [
            (Place::Bar, &volume, 926, 748, Rect::new(909, 730, 6, 38)),
            (Place::Bar, &volume, 943, 748, Rect::new(933, 730, 6, 38)),
            (Place::Box, &panel, 876, 664, Rect::new(855, 645, 6, 32)),
            (Place::Box, &panel, 894, 662, Rect::new(887, 645, 6, 32)),
        ] {
            let at = insertion(icons, place, x, y);
            assert_eq!(mark(icons, at, place, well), Some(expected));
            assert_eq!(mark_ink(place, false), (0xFF00_0000, 255));
        }
        assert_eq!(ghost_at(894, 662, 16, 16), Rect::new(878, 646, 16, 16));
        assert_eq!(GHOST_ALPHA, 128);
    }

    #[test]
    fn a_drag_only_changes_visibility_when_it_changes_rows() {
        use Place::{Bar, Box};
        for system in [true, false] {
            for place in [Bar, Box] {
                assert_eq!(choice_after_drop(place, place, system), None);
            }
        }
        assert_eq!(choice_after_drop(Bar, Box, true), Some(Choice::Hide));
        assert_eq!(choice_after_drop(Box, Bar, true), Some(Choice::Default));
        assert_eq!(choice_after_drop(Bar, Box, false), Some(Choice::Default));
        assert_eq!(choice_after_drop(Box, Bar, false), Some(Choice::Show));
    }

    #[test]
    fn at_a_line_break_the_mark_belongs_to_the_row_it_is_on() {
        for side in [16, 24, 32] {
            let row = |col: i32, line: i32| Rect::new(100 + 2 * side * col, 80 + 2 * side * line, side, side);
            let grid = [row(0, 0), row(1, 0), row(0, 1)];
            let well = Rect::new(0, 200, 320, 40);
            let first = grid[2];
            let at = insertion(&grid, Place::Box, first.x, first.y);
            assert_eq!(at, 2);
            assert_eq!(mark(&grid, at, Place::Box, well), Some(Rect::new(first.x - side / 2 - 2, first.y - side / 2, 6, 2 * side)));
            assert_eq!(mark(&grid, usize::MAX, Place::Box, well), mark(&grid, 3, Place::Box, well));
            assert_eq!(ghost_at(-18, 54, side, side), Rect::new(-18 - side, 54 - side, side, side));
        }
    }

    #[test]
    fn a_landed_icon_leaves_its_row_for_its_place() {
        let to = |place, index| Landing { place, index };
        assert_eq!(moved(&["a", "b"], &["c"], &"c", to(Place::Bar, 1)), (vec!["a", "c", "b"], vec![]));
        assert_eq!(moved(&["a", "b"], &["c"], &"a", to(Place::Box, usize::MAX)), (vec!["b"], vec!["c", "a"]));
        assert_eq!(moved(&["a", "b", "c"], &[], &"a", to(Place::Bar, 2)), (vec!["b", "c", "a"], vec![]));
    }
}
