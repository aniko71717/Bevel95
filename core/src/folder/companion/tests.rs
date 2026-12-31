use super::engine::{self, Query, SizeFilter};
use super::views::Kind;
use super::*;
use crate::fb::{Framebuffer, Icon};
use crate::folder::explorer::Tool;
use crate::folder::{FolderWindow, Part};
use crate::kit::Form;
use crate::theme::Era;
use std::path::Path;

fn fonts() -> Fonts<'static> {
    Fonts { regular: crate::text::tahoma_cleartype(false), bold: crate::text::tahoma_cleartype(true) }
}

/// A scratch folder that goes when the test ends.
struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("bevel95-search-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
    fn file(&self, rel: &str, text: &[u8]) {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn names(q: &Query) -> Vec<String> {
    let mut n: Vec<String> = engine::search(q, &AtomicBool::new(false)).results.into_iter().map(|f| f.name).collect();
    n.sort();
    n
}

fn query(root: &Path) -> Query {
    Query { roots: vec![root.to_path_buf()], subfolders: true, ..Query::default() }
}

#[test]
fn the_search_applies_each_criterion() {
    let s = Scratch::new("criteria");
    s.file("Report.txt", b"the Quarterly numbers");
    s.file("sub/report-old.doc", b"nothing");
    s.file("sub/big.bin", &vec![0; 200 * 1024]);
    s.file("windows/report.sys", b"x");
    s.file(".report-hidden", b"x");
    s.file("wide.txt", &[0xFF, 0xFE, b'z', 0, b'e', 0, b'd', 0]);
    let mut q = query(&s.0);
    q.name = "report".into();
    assert_eq!(names(&q), ["Report.txt", "report-old.doc"]);
    q.case_sensitive = true;
    assert_eq!(names(&q), ["report-old.doc"]);
    q.case_sensitive = false;
    q.subfolders = false;
    assert_eq!(names(&q), ["Report.txt"]);
    q.subfolders = true;
    q.system = true;
    q.hidden = true;
    assert_eq!(names(&q), [".report-hidden", "Report.txt", "report-old.doc", "report.sys"]);
    let mut q = query(&s.0);
    q.content = "quarterly".into();
    assert_eq!(names(&q), ["Report.txt"]);
    q.content = "zed".into();
    assert_eq!(names(&q), ["wide.txt"]);
    let mut q = query(&s.0);
    q.size = Some(SizeFilter::Over(100 * 1024));
    assert_eq!(names(&q), ["big.bin"]);
    let mut q = query(&s.0);
    q.extensions = Some(engine::DOCUMENTS.to_vec());
    assert_eq!(names(&q), ["Report.txt", "report-old.doc", "wide.txt"]);
    // Folders are results only for a search by name or date alone.
    let mut q = query(&s.0);
    q.name = "sub".into();
    assert_eq!(names(&q), ["sub"]);
    // A root given twice (the profile folder inside its drive) is read once.
    let mut q = query(&s.0);
    q.roots.push(s.0.clone());
    q.name = "big".into();
    assert_eq!(names(&q), ["big.bin"]);
}

#[test]
fn the_search_stops_at_its_limit_and_when_told() {
    let s = Scratch::new("limits");
    for i in 0..engine::MAX_RESULTS + 20 {
        s.file(&format!("f{i}.txt"), b"");
    }
    let out = engine::search(&query(&s.0), &AtomicBool::new(false));
    assert_eq!((out.results.len(), out.truncated), (engine::MAX_RESULTS, true));
    assert!(engine::search(&query(&s.0), &AtomicBool::new(true)).results.is_empty());
}

#[test]
fn civil_days() {
    assert_eq!(engine::days_from_civil(1970, 1, 1), 0);
    assert_eq!(engine::days_from_civil(2026, 12, 28), 20_815);
}

fn window() -> FolderWindow {
    let mut w = FolderWindow::new(
        Era::Win2000,
        "My Documents",
        Icon { width: 0, height: 0, pixels: Vec::new() },
        true,
        (640, 480),
    );
    w.set_xp(true);
    w.layout(&fonts());
    w
}

fn places(root: &Path) -> Places {
    Places { drives: vec![("C:".into(), root.to_path_buf())], documents: Some(root.to_path_buf()), ..Places::default() }
}

fn open(w: &mut FolderWindow, root: &Path) {
    let today = Today { day: 28, month: 12, year: 2026, utc_offset_secs: -8 * 3600 };
    w.open_search(places(root), today, Prefs::default(), None);
}

/// Opened, then turned to the page with the question box.
fn open_main(w: &mut FolderWindow, root: &Path) {
    open(w, root);
    let c = w.companion.as_mut().unwrap();
    c.show(View::Main);
    c.focus_query();
}

/// The middle of the first thing in the sidebar with this label, scrolled into sight.
fn at(w: &mut FolderWindow, label: &str) -> (i32, i32) {
    let area = w.outer_area();
    let c = w.companion.as_mut().unwrap();
    let index = c
        .items()
        .iter()
        .position(|i| match &i.kind {
            Kind::Link { lines, .. } | Kind::Check { lines, .. } | Kind::Radio { lines, .. } => {
                lines.join(" ") == label
            }
            Kind::Button { label: b } => *b == label,
            Kind::Category { title, .. } => *title == label,
            Kind::Result { name, .. } => name == label,
            _ => false,
        })
        .unwrap_or_else(|| panic!("no '{label}' in {:?}", c.view));
    let focus = c.focus.replace(index as u16);
    c.reveal_focus(area);
    c.focus = focus;
    let item = c.layout(area).items[index].clone();
    (item.rect.x + 4, item.rect.y + item.rect.h / 2)
}

/// A press and release, as the window's controller does them.
fn click(w: &mut FolderWindow, label: &str) {
    let (x, y) = at(w, label);
    let part = w.hit(x, y).unwrap();
    let part = match w.press(Some(part), x, y) {
        Press::Hold(p) => {
            assert!(w.rect(p).unwrap().contains(x, y), "{label}: a release there would not act");
            p
        }
        Press::Act(p) => p,
        _ => return,
    };
    let Part::Companion(hit) = part else { panic!("{label}: {part:?}") };
    w.companion_activate(hit);
}

fn finish(w: &mut FolderWindow) {
    w.take_search_job().expect("a search to run").run();
    assert!(w.search_tick(10));
}

#[test]
fn opening_takes_the_left_side_and_pushes_the_button() {
    let s = Scratch::new("open");
    let mut w = window();
    let list = w.rect(Part::List).unwrap();
    w.show_tree(true);
    open(&mut w, &s.0);
    assert!(w.search_open() && !w.tree_shown);
    assert_eq!(w.bar.checked, [Tool::Search]);
    assert_eq!(w.rect(Part::List).unwrap().x, list.x + w.companion().unwrap().width);
    assert_eq!(w.rect(Part::List).unwrap().right(), list.right());
    // Folders takes the side back.
    w.show_tree(true);
    assert!(!w.search_open());
    assert_eq!(w.bar.checked, [Tool::Folders]);
    w.show_tree(false);
    open(&mut w, &s.0);
    w.companion_activate(Hit::Close);
    assert!(!w.search_open() && w.bar.checked.is_empty());
    assert_eq!(w.rect(Part::List).unwrap(), list);
    // Ctrl+G asks for the toolbar's Search, and only XP's window has it.
    let ctrl = Mods { ctrl: true, ..Mods::default() };
    assert_eq!(w.key(Key::Other(0x47), ctrl), Some(vec![Effect::Activate(Part::Tool(Tool::Search))]));
    w.set_era(Era::Win98);
    open(&mut w, &s.0);
    assert!(!w.search_open());
}

#[test]
fn f3_and_the_toolbar_button_ask_for_the_sidebar() {
    let mut w = window();
    let ask = Some(vec![Effect::Activate(Part::Tool(Tool::Search))]);
    assert_eq!(w.key(Key::Other(0x72), Mods::default()), ask);
    let r = w.rect(Part::Tool(Tool::Search)).unwrap();
    let part = w.hit(r.x + 4, r.y + 4);
    assert_eq!(part, Some(Part::Tool(Tool::Search)));
    assert_eq!(w.press(part, r.x + 4, r.y + 4), Press::Hold(Part::Tool(Tool::Search)));
}

#[test]
fn a_search_runs_from_the_views_and_a_result_opens() {
    let s = Scratch::new("flow");
    s.file("holiday.jpg", b"x");
    s.file("holiday.txt", b"x");
    let mut w = window();
    open_main(&mut w, &s.0);
    click(&mut w, "Search this computer for files");
    click(&mut w, "Pictures, music, or video");
    click(&mut w, "Search");
    assert_eq!(w.companion().unwrap().view, View::Searching);
    assert!(w.search_needs_tick());
    finish(&mut w);
    assert_eq!(w.companion().unwrap().view, View::Results);
    click(&mut w, "holiday.jpg");
    click(&mut w, "Open");
    assert_eq!(w.take_search_ask(), Some(Ask::Open(s.0.join("holiday.jpg"), false)));
    click(&mut w, "Open containing folder");
    assert_eq!(w.take_search_ask(), Some(Ask::Reveal(s.0.join("holiday.jpg"))));
    // A double-click opens at once.
    let (x, y) = at(&mut w, "holiday.jpg");
    assert_eq!(w.double_click(x, y), Some(vec![Effect::Activate(Part::CompanionAsked)]));
    assert!(matches!(w.take_search_ask(), Some(Ask::Open(..))));
    click(&mut w, "Back");
    assert_eq!(w.companion().unwrap().view, View::Media);
}

#[test]
fn stop_and_close_cancel_the_search() {
    let s = Scratch::new("stop");
    let mut w = window();
    open_main(&mut w, &s.0);
    click(&mut w, "Search this computer for files");
    click(&mut w, "All files and folders");
    click(&mut w, "Search");
    let job = w.take_search_job().unwrap();
    click(&mut w, "Stop");
    assert!(job.stop.load(Ordering::Relaxed));
    assert_eq!(w.companion().unwrap().view, View::Files);
    // Its late answer changes nothing.
    job.run();
    w.search_tick(10);
    assert_eq!(w.companion().unwrap().view, View::Files);
    click(&mut w, "All files and folders");
    click(&mut w, "Search");
    let job = w.take_search_job().unwrap();
    w.close_search();
    assert!(job.stop.load(Ordering::Relaxed));
}

#[test]
fn keys_and_typing_stay_in_the_sidebar() {
    let s = Scratch::new("keys");
    s.file("abc.txt", b"x");
    let mut w = window();
    open_main(&mut w, &s.0);
    // The query box has the keyboard, its prompt selected.
    assert!(w.has_caret());
    for ch in "abc".chars() {
        w.typed(ch);
    }
    assert_eq!(w.companion().unwrap().fields[FieldId::Query as usize].text, "abc");
    // Delete is the box's, never the files'.
    assert_eq!(w.key(Key::Delete, Mods::default()), Some(Vec::new()));
    assert_eq!(w.key(Key::Enter, Mods::default()), Some(vec![Effect::Activate(Part::CompanionAsked)]));
    finish(&mut w);
    assert_eq!(w.companion().unwrap().outcome.results.len(), 1);
    // AutoComplete offers the name searched for before.
    click(&mut w, "Start a new search");
    click(&mut w, "All files and folders");
    w.key(Key::Tab, Mods::default());
    w.typed('a');
    let edit = &w.companion().unwrap().fields[FieldId::Name as usize];
    assert_eq!((edit.text.as_str(), edit.selected_text().as_str()), ("abc", "bc"));
    // Escape gives the keyboard back to the files.
    w.key(Key::Escape, Mods::default());
    assert!(!w.has_caret());
    w.key(Key::Down, Mods::default());
    assert!(!w.companion().unwrap().has_keyboard());
}

#[test]
fn rover_follows_the_preferences_and_the_search() {
    let s = Scratch::new("rover");
    let mut w = window();
    open_main(&mut w, &s.0);
    let idle = Some((Id::Idle, 0));
    assert_eq!(w.companion().unwrap().rover_frame(), idle);
    assert!(!w.search_needs_tick(), "idle Rover costs no timer");
    click(&mut w, "Turn off animated character");
    assert_eq!(w.companion().unwrap().rover_frame(), Some((Id::Hide, 0)));
    w.search_tick(60_000);
    assert_eq!(w.companion().unwrap().rover_frame(), None);
    assert!(w.search_prefs().unwrap().character_off);
    click(&mut w, "Turn on animated character");
    w.search_tick(60_000);
    assert_eq!(w.companion().unwrap().rover_frame(), idle);
    w.companion_activate(Hit::Rover);
    assert_eq!(w.companion().unwrap().view, View::RoverMenu);
    click(&mut w, "Do a trick");
    assert!(art::TRICKS.contains(&w.companion().unwrap().rover_frame().unwrap().0));
    w.search_tick(60_000);
    click(&mut w, "Back");
    click(&mut w, "Search this computer for files");
    click(&mut w, "All files and folders");
    click(&mut w, "Search");
    assert_eq!(w.companion().unwrap().rover_frame(), Some((Id::StartSearch, 0)));
    w.search_tick(60_000);
    assert_eq!(w.companion().unwrap().rover_frame().unwrap().0, Id::Searching);
    finish(&mut w);
    assert_eq!(w.companion().unwrap().rover_frame(), Some((Id::StopSearch, 0)));
}

#[test]
fn every_view_paints_at_small_and_large_sizes() {
    let s = Scratch::new("paint");
    let views = [
        View::Main,
        View::Files,
        View::AllFiles,
        View::Documents,
        View::Media,
        View::Searching,
        View::Results,
        View::Computers,
        View::Prefs,
        View::Character,
        View::Indexing,
        View::Behavior,
        View::InternetBehavior,
        View::Internet,
        View::RoverMenu,
    ];
    for size in [(640, 480), (200, 120), (120, 60), (900, 700)] {
        let mut w = window();
        w.resize(size, false);
        open(&mut w, &s.0);
        for view in views {
            let c = w.companion.as_mut().unwrap();
            c.show(view);
            c.open = [true; 3];
            let mut fb = Framebuffer::new(size.0, size.1, 0);
            w.paint(&mut fb, &crate::theme::WINXP, &fonts());
        }
    }
}

/// `BEVEL95_SHOTS=<folder> cargo test -p bevel-core companion_screens -- --ignored`: the views as
/// PPM pictures, to look at.
#[test]
#[ignore]
fn companion_screens() {
    let Ok(out) = std::env::var("BEVEL95_SHOTS") else { return };
    let s = Scratch::new("shots");
    s.file("Holiday plans.txt", b"x");
    s.file("holiday.jpg", b"x");
    let shot = |w: &mut FolderWindow, name: &str| {
        let (width, height) = w.size_now();
        let mut fb = Framebuffer::new(width, height, 0);
        w.paint(&mut fb, &crate::theme::WINXP, &fonts());
        let mut data = format!("P6 {width} {height} 255\n").into_bytes();
        for y in 0..height {
            for x in 0..width {
                let p = fb.get(x, y).to_le_bytes();
                data.extend([p[2], p[1], p[0]]);
            }
        }
        std::fs::write(format!("{out}/{name}.ppm"), data).unwrap();
    };
    let mut w = window();
    open(&mut w, &s.0);
    shot(&mut w, "1-first");
    w.resize((900, 640), false);
    shot(&mut w, "0-wide");
    click(&mut w, "All files and folders");
    click(&mut w, "When was it modified?");
    click(&mut w, "Specify dates");
    shot(&mut w, "3-allfiles-date");
    // (The sample files are dated by the real clock, not the test's "today".)
    click(&mut w, "Don't remember");
    click(&mut w, "When was it modified?");
    click(&mut w, "Search");
    w.search_tick(400);
    shot(&mut w, "4-searching");
    finish(&mut w);
    w.search_tick(60_000);
    click(&mut w, "holiday.jpg");
    shot(&mut w, "5-results");
    w.companion.as_mut().unwrap().show(View::Character);
    w.search_tick(2000);
    shot(&mut w, "6-character");
    w.companion.as_mut().unwrap().show(View::AllFiles);
    let c = w.companion.as_mut().unwrap();
    c.drop = Some((Combo::LookIn, 2));
    shot(&mut w, "7-dropdown");
}

#[test]
fn the_hosts_date_and_search_thread() {
    use super::{Job, Today};
    let ymd = |t: Today| (t.year, t.month, t.day);
    assert_eq!(ymd(Today::at(0, 0)), (1970, 1, 1));
    assert_eq!(ymd(Today::at(951_782_400, 0)), (2000, 2, 29));
    // 2026-12-29 02:43 in a zone eight hours behind UTC.
    assert_eq!(ymd(Today::at(1_798_540_980, -28_800)), (2026, 12, 29));
    assert_eq!(ymd(Today::at(1_798_540_980 - 3 * 3600, -28_800)), (2026, 12, 28));
    // The host runs the job on a thread of its own.
    fn sendable<T: Send + 'static>() {}
    sendable::<Job>();
}

#[test]
fn it_opens_on_this_computer_with_an_edge_and_a_moving_bar() {
    let s = Scratch::new("marquee");
    let mut w = window();
    open(&mut w, &s.0);
    assert_eq!(w.companion().unwrap().view, View::Files);
    let area = w.outer_area();
    let size = w.size();
    let shot = |w: &mut FolderWindow| {
        let mut fb = Framebuffer::new(size.0, size.1, 0);
        w.paint(&mut fb, &crate::theme::WINXP, &fonts());
        fb
    };
    // The strip of window face between the sidebar and the files, top to bottom.
    let fb = shot(&mut w);
    for x in area.x + w.companion().unwrap().width - 4..area.x + w.companion().unwrap().width {
        assert_eq!(fb.get(x, area.y + 5), 0xFFEC_E9D8);
        assert_eq!(fb.get(x, area.bottom() - 5), 0xFFEC_E9D8);
    }
    let bar = |w: &FolderWindow| {
        let c = w.companion().unwrap();
        c.layout(w.outer_area()).items.iter().find(|i| matches!(i.kind, Kind::Marquee)).map(|i| i.rect)
    };
    assert_eq!(bar(&w), None);
    let c = w.companion.as_mut().unwrap();
    c.show(View::AllFiles);
    c.prefs.character_off = true;
    c.rover = Rover::Gone;
    c.search();
    let r = bar(&w).expect("a running search has its bar");
    // It moves although Rover is off.
    let row = |fb: &Framebuffer| (r.x..r.right()).map(|x| fb.get(x, r.y + 6)).collect::<Vec<_>>();
    assert!(w.search_needs_tick());
    assert!(w.search_tick(100) && w.search_tick(100));
    let first = row(&shot(&mut w));
    assert!(w.search_tick(100));
    assert_ne!(first, row(&shot(&mut w)));
    // And it goes once the files have been searched.
    finish(&mut w);
    assert_eq!(w.companion().unwrap().view, View::Results);
    assert_eq!(bar(&w), None);
}

#[test]
fn buttons_light_up_under_the_pointer() {
    let s = Scratch::new("glass");
    let mut w = window();
    w.resize((900, 700), false);
    let size = w.size();
    let shot = |w: &mut FolderWindow| {
        let mut fb = Framebuffer::new(size.0, size.1, 0);
        w.paint(&mut fb, &crate::theme::WINXP, &fonts());
        fb
    };
    open(&mut w, &s.0);
    let c = w.companion.as_mut().unwrap();
    c.show(View::AllFiles);
    let area = w.outer_area();
    let (i, r) = {
        let l = w.companion().unwrap().layout(area);
        let i = l.items.iter().position(|i| matches!(i.kind, Kind::Button { label: "Back" })).unwrap();
        (i, l.items[i].rect)
    };
    let c = w.companion.as_mut().unwrap();
    c.scroll = (r.bottom() - c.layout(area).panel.bottom() + 8).max(0);
    let r = c.layout(area).items[i].rect;
    assert_eq!(c.kind_of(Hit::Item(i as u16)), Some(false));
    let edge = |fb: &Framebuffer| fb.get(r.x + r.w / 2, r.y + 2);
    let rest = edge(&shot(&mut w));
    w.companion.as_mut().unwrap().hot = Some(Hit::Item(i as u16));
    let hot = edge(&shot(&mut w));
    let (red, blue) = (|p: u32| (p >> 16) & 0xFF, |p: u32| p & 0xFF);
    assert!(blue(rest) > red(rest), "blue at rest: {rest:08X}");
    assert!(red(hot) > blue(hot), "orange under the pointer: {hot:08X}");
}

#[test]
fn results_take_the_files_place_until_left() {
    let s = Scratch::new("results");
    s.file("holiday.jpg", b"x");
    let mut w = window();
    let (title, mode) = (w.shown_title().to_string(), w.view.mode());
    let address = w.field.edit.text.clone();
    open(&mut w, &s.0);
    assert!(!w.search_results_shown());
    let c = w.companion.as_mut().unwrap();
    c.show(View::AllFiles);
    c.fields[FieldId::Name as usize].set("holiday");
    c.search();
    w.search_sync();
    assert_eq!(w.shown_title(), "Search Results");
    assert_eq!(w.field.edit.text, "Search Results");
    assert!(w.take_caption_change());
    assert!(!w.bar.grayed.contains(&Tool::Back) && !w.bar.grayed.contains(&Tool::Up));
    finish(&mut w);
    // A double-click on the first row opens it.
    let area = w.outer_area();
    let (x, y) = (area.x + w.companion().unwrap().width + 30, area.y + 28);
    assert_eq!(w.hit(x, y), Some(Part::Companion(Hit::Found(0))));
    w.companion_press(Hit::Found(0), x, y);
    assert!(w.companion_double(Hit::Found(0)).is_some());
    assert!(matches!(w.take_search_ask(), Some(Ask::Open(_, false))));
    // The window's own way of showing files is as it was.
    assert_eq!(w.view.mode(), mode);
    let mut fb = Framebuffer::new(640, 480, 0);
    w.paint(&mut fb, &crate::theme::WINXP, &fonts());
    w.leave_results();
    assert_eq!((w.shown_title(), w.field.edit.text.as_str()), (title.as_str(), address.as_str()));
    assert!(!w.search_results_shown());
}

#[test]
fn the_header_and_width_are_the_folders_bars() {
    let s = Scratch::new("header");
    let mut w = window();
    w.show_tree(true);
    let list = w.rect(Part::List).unwrap();
    let pane = w.pane_layout().unwrap();
    open(&mut w, &s.0);
    assert_eq!(w.rect(Part::List).unwrap(), list);
    let area = w.outer_area();
    let l = w.companion().unwrap().layout(area);
    assert_eq!(l.title, pane.header);
    assert_eq!(Some(l.close), pane.close);
}
