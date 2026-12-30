//! GitHub issue 113 in the 7 window: whole rows in Details, the Libraries page, the desktop's own
//! icons in the Desktop folder. Made-up names and folders only.
use super::*;
use bevel_core::desktop::ItemKind;
use bevel_core::desktop_icons::{System, ViewMode};
use bevel_core::folder::seven::navigation::Zone;
use bevel_core::folder::seven::places::{LIBRARIES, desktop_item, library_item};
use bevel_core::kit::Controller;

fn libraries(basic: bool) -> FolderWindow {
    let mut f = folder(basic);
    f.resize((800, 516), false);
    let pic = Icon { width: 16, height: 16, pixels: vec![0; 256] };
    f.show_place("Libraries", pic.clone(), false, "Libraries", pic);
    f.seven_place(Place::Libraries);
    f.apply_view_state(&f.view_state());
    f.set_items(LIBRARIES.iter().map(|n| library_item(n, format!(r"D:\Home\{n}"))).collect());
    f
}

fn desktop() -> FolderWindow {
    let mut f = folder(true);
    f.resize((800, 516), false);
    let pic = Icon { width: 16, height: 16, pixels: vec![0; 256] };
    f.show_place("Desktop", pic.clone(), true, "Desktop", pic);
    f.seven_place(Place::Desktop);
    f.apply_view_state(&f.view_state());
    let mut items: Vec<Item> = [System::MyDocuments, System::MyComputer, System::RecycleBin].into_iter().map(|s| desktop_item(s, true)).collect();
    items.extend(sample());
    f.set_items(items);
    f
}

/// The rows of the sample folder: a point on a row's name, on its date's letters, and on the blank
/// between them.
fn on_row(f: &FolderWindow, i: usize) -> [(i32, i32); 3] {
    let c = f.view.cell(i);
    let y = c.y + 8;
    [(c.x + 30, y), (c.x + 272 + 20, y), (c.x + 200, y)]
}

/// 3: a click selects anywhere across the row, to the end of its columns; a double-click opens there;
/// beyond the columns and under the rows nothing is there (the Reference PC).
#[test]
fn a_click_anywhere_in_the_row_selects_it() {
    let mut f = folder(true);
    f.resize((1000, 516), false);
    let mut c = Controller::<Part>::default();
    let row = f.view.cell(3);
    let columns: i32 = f.view.columns.iter().sum();
    let y = row.y + 8;
    for x in [row.x + 4, row.x + 30, row.x + 200, row.x + 300, row.x + 420, row.x + columns - 8] {
        f.view.select_only(Some(0));
        c.mouse_down(&mut f, x, y);
        c.mouse_up(&mut f, x, y);
        assert_eq!(f.view.selection(), [3], "a click at {} of {columns}", x - row.x);
        c.double_click(&mut f, x, y);
        assert_eq!(f.view.selection(), [3]);
    }
    let opened = {
        c.mouse_down(&mut f, row.x + 420, y);
        c.mouse_up(&mut f, row.x + 420, y);
        c.double_click(&mut f, row.x + 420, y)
    };
    assert!(opened.contains(&Effect::Activate(Part::Open)), "{opened:?}");
    for (x, y) in [(row.x + columns + 6, y), (row.x + 30, f.view.cell(4).bottom() + 20)] {
        c.mouse_down(&mut f, x, y);
        c.mouse_up(&mut f, x, y);
        assert!(f.view.selection().is_empty());
        f.view.select_only(Some(3));
    }
}

/// A drag from the name or a column's letters takes the item; one from the row's blank part draws the
/// selection rectangle, which takes every row it touches; Ctrl keeps what was selected.
#[test]
fn a_drag_from_the_rows_blank_part_draws_the_rectangle() {
    let mut f = folder(true);
    f.resize((800, 516), false);
    let [name, date, blank] = on_row(&f, 1);
    let below = f.view.cell(2).y + 6;
    for at in [name, date] {
        let mut c = Controller::<Part>::default();
        c.mouse_down(&mut f, at.0, at.1);
        c.mouse_move(&mut f, at.0 + 30, below);
        assert!(f.view.dragging(), "from the letters at {at:?}");
        f.view.cancel();
    }
    let mut c = Controller::<Part>::default();
    c.mouse_down(&mut f, blank.0, blank.1);
    assert_eq!(f.view.selection(), [1], "the press selects the row");
    c.mouse_move(&mut f, blank.0 + 2, blank.1 + 1);
    assert!(!f.view.dragging() && !f.view.band_active());
    c.mouse_move(&mut f, blank.0 + 30, below);
    assert!(f.view.band_active() && !f.view.dragging());
    assert_eq!(f.view.selection(), [1, 2]);
    c.mouse_up(&mut f, blank.0 + 30, below);
    assert_eq!(f.view.selection(), [1, 2], "kept as the rectangle left it");
    // The right button's menu is the row's, there as on its name.
    f.view.select_only(None);
    f.button(bevel_core::kit::Button::Right, true, blank.0, blank.1);
    assert_eq!(f.view.selection(), [1]);
}

/// Files let go beside a folder's name go into the folder shown, never into the one whose row it is;
/// on its name they go into it, and it is lit while they are over it (the review of 2026-12-31, 1).
#[test]
fn dropped_files_go_into_a_folder_only_on_its_name() {
    use bevel_core::folder::DropAt;
    let mut f = folder(true);
    f.resize((800, 516), false);
    let [name, date, blank] = on_row(&f, 1);
    let dragged = [r"E:\elsewhere\new.txt".to_string()];
    assert_eq!(f.drop_at(name.0, name.1, &dragged), DropAt::Item(1));
    for at in [date, blank] {
        assert_eq!(f.drop_at(at.0, at.1, &dragged), DropAt::Here);
    }
    let before = paint(&f, 4);
    f.show_drop(DropAt::Item(1));
    let lit = paint(&f, 4);
    assert_ne!(before.get(blank.0, blank.1), lit.get(blank.0, blank.1), "the target is lit");
    let other = f.view.cell(3);
    assert_eq!(before.get(other.x + 200, other.y + 8), lit.get(other.x + 200, other.y + 8));
}

/// A second slow click renames on the name alone, never on the date or the blank.
#[test]
fn only_the_name_is_renamed_by_a_slow_click() {
    for (k, renames) in [(0, true), (1, false), (2, false)] {
        let mut f = folder(true);
        f.resize((800, 516), false);
        f.set_active(true);
        let at = on_row(&f, 3)[k];
        for _ in 0..2 {
            let mut c = Controller::<Part>::default();
            c.mouse_down(&mut f, at.0, at.1);
            c.mouse_up(&mut f, at.0, at.1);
        }
        assert_eq!(f.slow_rename_waiting(), renames, "at {k}");
    }
}

/// 5: Libraries' name opens the page and leaves its list as it was; only the arrow opens and closes
/// the list. The page's four open their folders and are no files.
#[test]
fn libraries_opens_and_only_its_arrow_folds_it() {
    let mut f = folder(true);
    f.resize((800, 516), false);
    let y = (100..500).find(|&y| matches!(f.hit(75, y), Some(Part::Seven(Hit::Pane(Zone::Row(_))))) && names_at(&f, y) == "::7-libraries").expect("the row");
    let rows = |f: &FolderWindow| (100..500).filter(|&y| matches!(f.hit(75, y), Some(Part::Seven(Hit::Pane(Zone::Row(_)))))).count();
    let before = rows(&f);
    let mut c = Controller::<Part>::default();
    c.mouse_down(&mut f, 75, y);
    let Some(Effect::Activate(Part::Seven(hit))) = c.mouse_up(&mut f, 75, y).last().cloned() else { panic!("no click") };
    assert!(matches!(f.seven_destination(hit, &History::new(Place::MyComputer)), Some(Destination::Place(Place::Libraries))));
    assert_eq!(rows(&f), before, "the list stays open");
    let arrow = (5..40).find(|&x| matches!(f.hit(x, y), Some(Part::Seven(Hit::Pane(Zone::Arrow(_)))))).expect("its arrow");
    f.press(f.hit(arrow, y), arrow, y);
    assert!(rows(&f) < before, "the arrow closes it");

    let f = libraries(true);
    assert_eq!(f.view_mode(), ViewMode::Tiles);
    let first = f.view.cell(0);
    assert_eq!((f.view.cell(1).x - first.x, first.y - f.view.area().y), (254, 62), "the Reference PC's places");
    assert_eq!(f.view.hit(segoe(12, false), first.x + 200, first.y + 40), Some(0));
    assert!(f.view.items.iter().all(|i| ItemKind::of(i) == ItemKind::Place));
    let mut f = f;
    f.set_view_mode(ViewMode::Details);
    assert_eq!(f.view_mode(), ViewMode::Tiles, "its one view");
}

/// The pane's node under row `y` (by its menu's target).
fn names_at(f: &FolderWindow, y: i32) -> String {
    let mut f = f.clone();
    f.button(bevel_core::kit::Button::Right, true, 75, y);
    f.button(bevel_core::kit::Button::Right, false, 75, y);
    f.seven_context().and_then(|c| c.pane()).map(|t| t.id.clone()).unwrap_or_default()
}

/// 6: the desktop's own icons have Windows 7's pictures in the Desktop folder, at every size and in
/// both views (before, an empty document stood for each).
#[test]
fn the_desktops_own_icons_have_their_pictures() {
    let mut f = desktop();
    // First, in their order, however the files are sorted (a sort lost them altogether before).
    for (col, _) in [(0, ()), (0, ()), (1, ()), (3, ())] {
        assert_eq!(f.view.items[..3].iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["My Documents", "Computer", "Recycle Bin"]);
        assert_eq!(f.view.items.len(), 8);
        f.header_click(col);
    }
    assert_eq!(f.view.cell_text(2, 1), "", "no size is shown for them");
    for q in [4, 8] {
        for mode in [ViewMode::Details, ViewMode::Large] {
            f.set_view_mode(mode);
            let pic = paint(&f, q);
            let boxes: Vec<Vec<u32>> = (0..4)
                .map(|i| {
                    let r = if mode == ViewMode::Large { f.view.icon_rect(i) } else { Rect::new(f.view.cell(i).x + 3, f.view.cell(i).y + 1, 16, 16) };
                    let r = Scale::from_quarters(q).rect(r);
                    (r.y..r.bottom()).flat_map(|y| (r.x..r.right()).map(move |x| (x, y))).map(|(x, y)| pic.get(x, y)).collect()
                })
                .collect();
            for a in 0..4 {
                assert!(boxes[a].iter().any(|p| *p != boxes[a][0]), "{mode:?} at {q}: {a} is drawn");
                for b in 0..a {
                    assert!(boxes[a] != boxes[b], "{mode:?} at {q}: {a} and {b} differ");
                }
            }
        }
    }
    // An empty and a full Recycle Bin differ.
    assert_ne!(desktop_item(System::RecycleBin, true).size, desktop_item(System::RecycleBin, false).size);
}

fn scenes(write: bool) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut library = libraries(true);
    library.view.select_only(Some(0));
    let mut glass_library = libraries(false);
    glass_library.view.select_only(Some(0));
    let mut rows = desktop();
    rows.view.select_only(Some(1));
    let r = rows.view.cell(4);
    rows.hover(r.x + 300, r.y + 8);
    let mut band = desktop();
    let at = band.view.cell(3);
    let mut c = Controller::<Part>::default();
    c.mouse_down(&mut band, at.x + 200, at.y + 8);
    c.mouse_move(&mut band, at.x + 330, at.y + 34);
    for (name, form, sizes) in [("libraries", &library, &[4, 8][..]), ("libraries-aero", &glass_library, &[4]), ("rows", &rows, &[4, 8]), ("rectangle", &band, &[4])] {
        for &q in sizes {
            let name = format!("win7-folder-{name}-{}.png", 25 * q);
            let pic = paint(form, q);
            if write {
                write_png(&dir.join(&name), &pic);
            } else {
                assert!(pic.pixels == read_png(&dir.join(&name)).pixels, "{name}");
            }
        }
    }
}

#[test]
#[ignore = "writes only issue 113's sample windows of the 7 Explorer"]
fn write_seven_place_scenes() {
    scenes(true);
}

#[test]
fn seven_place_goldens() {
    scenes(false);
}
