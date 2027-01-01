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
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("bevel95-search-{}-{serial}-{name}", std::process::id()));
        // Never remove an existing directory, even at a recycled process ID.
        std::fs::create_dir(&dir).unwrap();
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
    assert_eq!(names(&q), [".report-hidden", "Report.txt", "report-old.doc", "report.sys"]);
    q.case_sensitive = true;
    assert_eq!(names(&q), [".report-hidden", "report-old.doc", "report.sys"]);
    q.case_sensitive = false;
    q.subfolders = false;
    assert_eq!(names(&q), [".report-hidden", "Report.txt"]);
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
    w.open_search(places(root), today, Prefs::default());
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
    // XP's own keys ask for the toolbar's Search (Ctrl+G did nothing on XP), and only XP's window
    // has it.
    let ctrl = Mods { ctrl: true, ..Mods::default() };
    let ask = Some(vec![Effect::Activate(Part::Tool(Tool::Search))]);
    assert_eq!(w.key(Key::Other(0x45), ctrl), ask);
    assert_eq!(w.key(Key::Other(0x46), ctrl), ask);
    assert_ne!(w.key(Key::Other(0x47), ctrl), ask);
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
    open(&mut w, &s.0);
    click(&mut w, "Pictures, music, or video");
    click(&mut w, "Search");
    assert_eq!(w.companion().unwrap().view, View::Searching);
    assert!(w.search_needs_tick());
    finish(&mut w);
    assert_eq!(w.companion().unwrap().view, View::Results);
    let area = w.outer_area();
    let (x, y) = (area.x + w.companion().unwrap().width + 30, area.y + 28);
    assert_eq!(w.double_click(x, y), None);
    w.companion_press(Hit::Found(0), x, y);
    assert_eq!(w.double_click(x, y), Some(vec![Effect::Activate(Part::CompanionAsked)]));
    assert_eq!(w.take_search_ask(), Some(Ask::Open(s.0.join("holiday.jpg"), false)));
    click(&mut w, "Back");
    assert_eq!(w.companion().unwrap().view, View::Media);
}

#[test]
fn stop_and_close_cancel_the_search() {
    let s = Scratch::new("stop");
    let mut w = window();
    open(&mut w, &s.0);
    click(&mut w, "All files and folders");
    click(&mut w, "Search");
    let job = w.take_search_job().unwrap();
    click(&mut w, "Stop");
    assert!(job.stop.load(Ordering::Relaxed));
    assert!(!w.search_results_shown());
    job.run();
    w.search_tick(10);
    assert_eq!(w.companion().unwrap().view, View::AllFiles);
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
    open(&mut w, &s.0);
    let effect = vec![Effect::Activate(Part::CompanionAsked)];
    assert_eq!(w.alt_key_with_mods(Key::Other(0x4C), Mods::default()), Some(effect));
    assert!(w.has_caret());
    for ch in "abc".chars() {
        w.typed(ch);
    }
    assert_eq!(w.companion().unwrap().fields[FieldId::Name as usize].text, "abc");
    // Delete is the box's, never the files'.
    assert_eq!(w.key(Key::Delete, Mods::default()), Some(Vec::new()));
    assert_eq!(w.key(Key::Enter, Mods::default()), Some(vec![Effect::Activate(Part::CompanionAsked)]));
    finish(&mut w);
    assert_eq!(w.companion().unwrap().outcome.results.len(), 1);
    // AutoComplete offers the name searched for before.
    click(&mut w, "Start a new search");
    click(&mut w, "All files and folders");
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
    open(&mut w, &s.0);
    let idle = Some((Id::Idle, 0));
    assert_eq!(w.companion().unwrap().rover_frame(), idle);
    assert!(!w.search_needs_tick(), "idle Rover costs no timer");
    click(&mut w, "Turn off animated character");
    assert_eq!(w.companion().unwrap().rover_frame(), Some((Id::Hide, 0)));
    w.search_tick(60_000);
    assert_eq!(w.companion().unwrap().rover_frame(), None);
    assert!(w.search_prefs().unwrap().character_off);
    click(&mut w, "Change preferences");
    click(&mut w, "With an animated screen character");
    click(&mut w, "Back");
    w.search_tick(60_000);
    assert_eq!(w.companion().unwrap().rover_frame(), idle);
    w.companion_activate(Hit::Rover);
    assert_eq!(w.companion().unwrap().view, View::RoverMenu);
    click(&mut w, "Do a trick");
    assert!(art::TRICKS.contains(&w.companion().unwrap().rover_frame().unwrap().0));
    w.search_tick(60_000);
    click(&mut w, "Back");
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
        View::Files,
        View::AllFiles,
        View::MediaAdvanced,
        View::DocumentsAdvanced,
        View::Documents,
        View::Media,
        View::Searching,
        View::Results,
        View::RefineName,
        View::RefineVisibility,
        View::RefineLocation,
        View::Prefs,
        View::Character,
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
        let i = l.items.iter().position(|i| matches!(i.kind, Kind::Button { label: "Search" })).unwrap();
        (i, l.items[i].rect)
    };
    let c = w.companion.as_mut().unwrap();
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

#[test]
fn searches_only_opted_in_drives_and_rechecks_results() {
    let s = Scratch::new("drives");
    s.file("note.txt", b"found");
    let path = s.0.join("note.txt");
    let mut q = query(&s.0);
    q.on_fixed_drive = Some(|_| false);
    let rejected = engine::search(&q, &AtomicBool::new(false));
    assert!(rejected.results.is_empty() && rejected.truncated);
    assert!(!engine::safe_path(&path, |_| false));
    q.on_fixed_drive = Some(|_| true);
    assert_eq!(names(&q), ["note.txt"]);
    assert!(engine::safe_path(&path, |_| true));
    std::fs::remove_file(&path).unwrap();
    assert!(!engine::safe_path(&path, |_| true));
    q.roots = vec![s.0.join("missing")];
    let missing = engine::search(&q, &AtomicBool::new(false));
    assert!(missing.results.is_empty() && missing.truncated);
}

#[test]
fn filename_patterns_and_whole_text_only() {
    let s = Scratch::new("bodies");
    s.file("Report.txt", b"Quarterly");
    s.file("plain", b"Quarterly");
    s.file("r2.txt", &[0xfe, 0xff, 0, b'Q', 0, b'u', 0, b'a']);
    s.file("binary.txt", b"\0Quarterly");
    s.file("broken.txt", b"\xff\xfeQ\0u\0a\0!");
    s.file("invalid.txt", b"Quarterly\xff");
    s.file("program.exe", b"Quarterly");
    let mut too_big = vec![b'x'; engine::CONTENT_LIMIT as usize + 1];
    too_big[..3].copy_from_slice(b"Qua");
    s.file("long.txt", &too_big);
    let mut q = query(&s.0);
    q.name = "r*.t?t".into();
    assert_eq!(names(&q), ["Report.txt", "r2.txt"]);
    q.name = "*.*".into();
    assert!(names(&q).contains(&"plain".into()));
    q.content = "qua".into();
    assert_eq!(names(&q), ["Report.txt", "r2.txt"]);
    assert!(engine::search(&q, &AtomicBool::new(false)).truncated);
}

#[cfg(windows)]
#[test]
fn rejected_paths_never_reach_a_drive_query() {
    for path in [
        r"\\server\share",
        r"\\.\pipe\example",
        r"\\?\D:\Home",
        r"D:folder",
        r"D:\Home\..\file",
        r"D:\Home\file:stream",
        r"D:\Home\Lpt1.txt",
        r"D:\Home\COM²",
        r"D:\Home\trailing.",
        r"D:\Home\file ",
        r"D:\Home\.\file",
        r"relative",
        r"\root-relative",
    ] {
        assert!(!engine::safe_path(Path::new(path), |_| panic!("the spelling was not checked")));
    }
}

#[cfg(windows)]
#[test]
fn hidden_and_system_are_attributes_and_a_locked_text_file_is_skipped() {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    let s = Scratch::new("attributes");
    for (name, flags) in [
        ("h.txt", crate::hidden::HIDDEN),
        ("s.txt", crate::hidden::SYSTEM),
        ("both.txt", crate::hidden::HIDDEN | crate::hidden::SYSTEM),
    ] {
        OpenOptions::new().create_new(true).write(true).attributes(flags).open(s.0.join(name)).unwrap();
    }
    s.file("open.txt", b"text");
    s.file("held.txt", b"text");
    let mut q = query(&s.0);
    assert_eq!(names(&q), ["held.txt", "open.txt"]);
    q.hidden = true;
    assert_eq!(names(&q), ["h.txt", "held.txt", "open.txt"]);
    q.hidden = false;
    q.system = true;
    assert_eq!(names(&q), ["held.txt", "open.txt", "s.txt"]);
    q.hidden = true;
    assert_eq!(names(&q), ["both.txt", "h.txt", "held.txt", "open.txt", "s.txt"]);
    let _lock = OpenOptions::new().read(true).share_mode(0).open(s.0.join("held.txt")).unwrap();
    q.content = "text".into();
    assert_eq!(names(&q), ["open.txt"]);
    assert!(engine::search(&q, &AtomicBool::new(false)).truncated);
}

#[cfg(windows)]
#[test]
fn link_as_root_parent_descendant_or_file_cannot_escape_the_choice() {
    use std::os::windows::fs::{symlink_dir, symlink_file};
    let s = Scratch::new("links");
    s.file("inside/here.txt", b"ok");
    s.file("other/child/outside.txt", b"no");
    let inside = s.0.join("inside");
    let other = s.0.join("other");
    let link = inside.join("away");
    // Creating a symbolic link is unavailable to a standard account on some PCs.
    if symlink_dir(&other, &link).is_err() {
        return;
    }
    symlink_dir(&inside, inside.join("loop")).unwrap();
    symlink_file(other.join("child/outside.txt"), inside.join("outside.txt")).unwrap();
    assert_eq!(names(&query(&inside)), ["here.txt"]);
    for root in [link.clone(), link.join("child")] {
        let out = engine::search(&query(&root), &AtomicBool::new(false));
        assert!(out.results.is_empty() && out.truncated);
    }
    assert!(!engine::safe_path(&link.join("child/outside.txt"), |_| true));
    assert!(!engine::safe_path(&inside.join("outside.txt"), |_| true));
}

#[test]
fn only_preferences_persist() {
    use crate::folder::saved::Saved;
    let mut saved = Saved::default();
    assert!(!saved.text().contains("xp_search"));
    saved.xp_search = Prefs { character_off: true, autocomplete_off: true, balloons_off: false };
    let text = saved.text();
    assert!(text.contains("xp_search_off = character autocomplete"));
    assert_eq!(Saved::parse(&text).xp_search, saved.xp_search);
}

#[test]
fn navigation_and_tab_switches_cancel_and_the_hidden_folder_is_protected() {
    use crate::folder::menus::Command;
    for leave in 0..4 {
        let mut w = window();
        open(&mut w, Path::new("fixture"));
        click(&mut w, "All files and folders");
        click(&mut w, "Search");
        let job = w.take_search_job().unwrap();
        assert!(!w.companion_allows(Command::SelectAll));
        assert!(!w.companion_allows(Command::Undo));
        assert!(w.companion_allows(Command::Up));
        assert!(w.bar.grayed.contains(&Tool::Delete));
        match leave {
            0 => w.hide_results(),
            1 => w.shed_window_parts(),
            2 => w.show_tree(true),
            _ => w.set_xp(false),
        }
        assert!(job.stop.load(Ordering::Relaxed));
        assert!(w.companion_allows(Command::SelectAll));
        assert!(!w.search_results_shown());
    }
}

#[test]
fn a_stalled_worker_cannot_keep_the_progress_bar_running() {
    let mut c = Companion::new(Places::default(), Today::default(), Prefs::default());
    c.show(View::AllFiles);
    c.search();
    let job = c.take_job().unwrap();
    Arc::get_mut(c.running.as_mut().unwrap()).unwrap().started -= engine::TIME_BUDGET + GRACE;
    assert!(c.tick(100));
    assert!(job.stop.load(Ordering::Relaxed));
    assert!(c.view == View::Results && c.outcome.truncated);
}

/// The search ends by itself when its time is up and then hands over what it found: the window
/// must still be listening.
#[test]
fn a_search_that_ran_out_of_time_shows_what_it_found() {
    let s = Scratch::new("out-of-time");
    s.file("leaf.txt", b"x");
    let mut c = Companion::new(places(&s.0), Today::default(), Prefs::default());
    c.show(View::AllFiles);
    c.search();
    let job = c.take_job().unwrap();
    Arc::get_mut(c.running.as_mut().unwrap()).unwrap().started -= engine::TIME_BUDGET + Duration::from_millis(500);
    c.tick(100);
    assert!(c.view == View::Searching && !job.stop.load(Ordering::Relaxed));
    job.run();
    assert!(c.tick(100));
    assert!(c.view == View::Results && c.outcome.results.len() == 1);
}

#[test]
fn look_in_starts_with_the_windows_own_folder() {
    let at = |p: &str| PathBuf::from(p.replace('/', std::path::MAIN_SEPARATOR_STR));
    let known = Places {
        drives: vec![("C:".into(), at("C:/")), ("D:".into(), at("D:/"))],
        documents: Some(at("C:/People/Docs")),
        pictures: Some(at("C:/People/Pictures")),
        ..Places::default()
    };
    let chosen = |here: Option<PathBuf>| {
        let mut c = Companion::new(Places { here, ..known.clone() }, Today::default(), Prefs::default());
        c.show(View::AllFiles);
        let row = c.combo_rows(Combo::LookIn)[c.combos[Combo::LookIn as usize]].clone();
        c.search();
        (row, c.take_job().unwrap().query().roots.clone())
    };
    // A folder of its own, last in the list, and only that is read.
    let (row, roots) = chosen(Some(at("D:/Music/Live")));
    assert_eq!((row.0.as_str(), row.1), ("Live", Some(Mark::Folder)));
    assert_eq!(roots, [at("D:/Music/Live")]);
    // One the list names already, also written in other letters.
    assert_eq!(chosen(Some(at("c:/people/docs"))).0.0, "My Documents");
    assert_eq!(chosen(Some(at("D:/"))).0.0, "Local Disk (D:)");
    // No folder (My Computer): every local drive, the person's own folders first.
    let (row, roots) = chosen(None);
    assert_eq!(row.0, "Local Hard Drives (C:, D:)");
    assert_eq!(roots, [at("C:/People/Docs"), at("C:/People/Pictures"), at("C:/"), at("D:/")]);

    // Pictures and music: those folders first, everywhere, without system folders (XP's words).
    let mut c = Companion::new(Places { here: Some(at("D:/Music/Live")), ..known.clone() }, Today::default(), Prefs::default());
    c.show(View::Media);
    c.search();
    let words: Vec<String> = c.items().into_iter().filter_map(|i| match i.kind {
        Kind::Text { lines, .. } => Some(lines.join(" ")),
        _ => None,
    }).collect();
    assert_eq!(words[..3], ["Searching for digital media...", "- Looking in digital media folders first, then everywhere else.", "- Not looking in system folders."]);
    let job = c.take_job().unwrap();
    assert!(!job.query().system);
    assert_eq!(job.query().roots, [at("C:/People/Pictures"), at("C:/People/Docs"), at("C:/"), at("D:/")]);

    // Without subfolders only the drives' first level is meant.
    let mut c = Companion::new(known, Today::default(), Prefs::default());
    c.show(View::AllFiles);
    c.checks[Check::Subfolders as usize] = false;
    c.search();
    assert_eq!(c.take_job().unwrap().query().roots, [at("C:/"), at("D:/")]);
}

#[test]
fn invalid_dates_and_sizes_never_broaden_a_search() {
    let mut c = Companion::new(Places::default(), Today::default(), Prefs::default());
    c.show(View::AllFiles);
    c.radios[Group::Date as usize] = 4;
    for bad in ["2/30/2000", "13/1/1999", "1/2/2000", ""] {
        c.fields[FieldId::From as usize].set(bad);
        c.search();
        assert!(c.invalid_input && c.take_job().is_none());
    }
    c.fields[FieldId::From as usize].set("12/31/1999");
    c.radios[Group::Size as usize] = 4;
    c.fields[FieldId::Size as usize].set("");
    c.search();
    assert!(c.invalid_input && c.take_job().is_none());
    c.fields[FieldId::Size as usize].set("5");
    c.search();
    let job = c.take_job().unwrap();
    assert!(job.query().date.is_some() && job.query().size.is_some());
}

#[test]
fn search_companion_tracks_xps_pages_and_anchors_the_buttons() {
    let mut c = Companion::new(Places::default(), Today::default(), Prefs::default());
    let regular = crate::text::stored("Tahoma", 11, false).unwrap();
    let bold = crate::text::stored("Tahoma", 11, true).unwrap();
    c.set_fonts(&Fonts { regular: &regular, bold: &bold });
    let area = Rect::new(0, 112, 800, 458);
    for (view, top) in [
        (View::Files, 199),
        (View::Media, 227),
        (View::Documents, 195),
        (View::AllFiles, 175),
        (View::Prefs, 191),
        (View::Results, 182),
    ] {
        c.show(view);
        let l = c.layout(area);
        assert_eq!(l.bubble, Rect::new(5, top, 189, 484 - top), "{view:?}");
        assert_eq!(l.rover, Rect::new(40, 490, 80, 80));
        assert_eq!(l.speech, Rect::new(20, 483, 15, 20));
        assert!(l.bar.is_none());
    }
    c.show(View::AllFiles);
    c.open = [true; 3];
    for delta in [0, 10_000] {
        c.scroll_by(area, delta);
        let l = c.layout(area);
        assert_eq!(l.panel, Rect::new(20, 156, 143, 274));
        assert_eq!(l.bar, Some(Rect::new(163, 156, 17, 274)));
        let search = l.items.iter().position(|i| i.action == Some(Action::Search)).unwrap();
        assert_eq!(l.items[search].rect, Rect::new(105, 451, 75, 24));
        assert_eq!(c.hit(area, 128, 460), Some(Hit::Item(search as u16)));
    }
    c.show(View::Files);
    c.prefs.character_off = true;
    let l = c.layout(area);
    assert_eq!(l.bubble, Rect::new(10, 146, 179, 269));
    assert!(!l.items.iter().any(|i| i.action == Some(Action::ToggleCharacter)));
}

#[test]
fn stop_and_refine_keep_the_selected_location_and_name() {
    let s = Scratch::new("refine");
    let mut w = window();
    open(&mut w, &s.0);
    click(&mut w, "All files and folders");
    let c = w.companion.as_mut().unwrap();
    c.combos[Combo::LookIn as usize] = 0;
    c.fields[FieldId::Name as usize].set("leaf");
    for step in 0..3 {
        click(&mut w, "Search");
        let job = w.take_search_job().unwrap();
        assert_eq!(job.query().name, "leaf");
        assert_eq!(job.query().roots, std::slice::from_ref(&s.0));
        if step == 0 {
            click(&mut w, "Stop");
        } else {
            job.run();
            w.search_tick(50);
            click(&mut w, "Change file name or keywords");
            assert_eq!(w.companion().unwrap().view, View::RefineName);
        }
    }
}

#[test]
fn balloon_and_pending_rename_cannot_pass_through_to_the_files() {
    let mut w = window();
    w.slow_rename = Some(("leaf".into(), 0, 0));
    w.first_press = Some("leaf".into());
    open(&mut w, Path::new("fixture"));
    assert!(!w.slow_rename_waiting() && w.first_press.is_none());
    let c = w.companion.as_mut().unwrap();
    c.show(View::Character);
    c.preview_ms = 900;
    let area = Rect::new(0, 112, 800, 458);
    let bubble = c.layout(area).balloon.unwrap();
    let (x, y) = (bubble.right() - 8, bubble.y + 8);
    assert!(x > c.width);
    assert_eq!(c.hit(area, x, y), Some(Hit::Blank));
}

#[test]
fn search_controls_and_hit_targets_stay_together_at_every_output_size() {
    use crate::{luna, scale::Scale};
    let mut c = Companion::new(Places::default(), Today::default(), Prefs::default());
    c.set_fonts(&fonts());
    c.show(View::AllFiles);
    let area = Rect::new(0, 112, 800, 458);
    for expanded in [false, true] {
        c.open[2] = expanded;
        c.reveal_category(area, 2);
        let panel = c.layout(area).panel;
        let mut logical = Framebuffer::new(800, 570, 0xff_12_34_56);
        let ((), ops) = luna::parts(true, || c.paint(&mut logical, &fonts(), area, None, true));
        assert!(ops.iter().all(|op| op.rect.y >= area.y || op.clip == panel));
        // Several kit controls have no Luna master. Their hit regions must agree
        // with the enlarged logical controls as well as any master-backed parts.
        let layout = c.layout(area);
        let target = if expanded { Action::Check(Check::System) } else { Action::Field(FieldId::Name) };
        let index = layout.items.iter().position(|item| item.action == Some(target)).unwrap();
        let item = layout.items[index].rect;
        assert!(panel.contains(item.x + 6, item.y + 6));
        let search = layout.items.iter().position(|item| item.action == Some(Action::Search)).unwrap();
        for quarters in [4, 6, 8] {
            let scale = Scale::from_quarters(quarters);
            let mut big = scale.enlarge(&logical);
            luna::lay_masters(&mut big, &logical, &ops, scale);
            assert_eq!((big.width, big.height), (scale.len(800), scale.len(570)));
            for id in [index, search] {
                let box_on_screen = scale.rect(layout.items[id].rect);
                let x = box_on_screen.x + scale.len(6);
                let y = box_on_screen.y + scale.len(6);
                assert_eq!(c.hit(area, scale.old(x), scale.old(y)), Some(Hit::Item(id as u16)));
            }
            assert_eq!(big.get(scale.at(33), scale.at(60)), 0xff_12_34_56);
            assert_eq!(big.get(scale.at(202), scale.at(300)), 0xff_ec_e9_d8);
        }
    }
}
