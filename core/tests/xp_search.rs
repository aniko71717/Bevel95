//! XP's Search Companion in the folder window (`bevel_core::folder::companion`): its golden
//! pictures (`tests/golden/winxp-search-*.png`, written only by the ignored
//! `write_xp_search_goldens`), and the comparison with the XP Reference PC's captures (ignored: it
//! needs the private `private/refs/vm/winxp/search-20261231` and `search-keys-20270101`):
//!
//!     cargo test -p bevel-core --test xp_search -- --ignored --nocapture xp_search_pages
//!
//! Every page is reached by XP's own access keys, and the window has the size of the captures'
//! maximized one: the companion at (0, 112), 204 x 458.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use bevel_core::fb::{Framebuffer, Icon, Rect};
use bevel_core::folder::companion::{Places, Prefs, Today};
use bevel_core::folder::{FolderWindow, Part};
use bevel_core::kit::{Effect, Form, Key, Mods};
use bevel_core::luna;
use bevel_core::scale::Scale;
use bevel_core::text::{Font, Fonts};
use bevel_core::theme::{Era, WINXP};

fn read_png(path: &Path) -> Framebuffer {
    let file = std::io::BufReader::new(std::fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())));
    let mut decoder = png::Decoder::new(file);
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let step = if info.color_type == png::ColorType::Rgba { 4 } else { 3 };
    let pixels = buf[..info.line_size * info.height as usize]
        .chunks(step)
        .map(|c| 0xFF00_0000 | (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]))
        .collect();
    Framebuffer { width: info.width as i32, height: info.height as i32, pixels }
}

fn write_png(path: &Path, fb: &Framebuffer) {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, fb.width as u32, fb.height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let data: Vec<u8> = fb.pixels.iter().flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8]).collect();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
    std::fs::write(path, bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

fn fonts() -> (Font, Font) {
    (bevel_core::text::stored("Tahoma", 11, false).unwrap(), bevel_core::text::stored("Tahoma", 11, true).unwrap())
}

/// An empty folder with two files, made for one test.
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Scratch {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("bevel95-xp-search-{}-{n}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        Scratch(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A made-up place under the root, which no test reads.
fn place(name: &str) -> PathBuf {
    PathBuf::from(format!("{}{name}", if cfg!(windows) { "C:\\" } else { "/" }))
}

/// The Search Companion opened as on the Reference PC: one disk, its own folders, Rover at rest.
fn opened(size: (i32, i32), here: Option<PathBuf>, prefs: Prefs) -> FolderWindow {
    let icon = Icon { width: 0, height: 0, pixels: Vec::new() };
    let (regular, bold) = fonts();
    let mut w = FolderWindow::new(Era::Win2000, "My Computer", icon.clone(), false, (size.0, size.1 - luna::TALLER));
    w.set_xp(true);
    w.resize((size.0, size.1 - luna::TALLER), true);
    w.status_bar = false;
    w.layout(&Fonts { regular: &regular, bold: &bold });
    w.show_place("My Computer", icon.clone(), false, "My Computer", icon);
    let places = Places {
        drives: vec![("C:".into(), place(""))],
        desktop: Some(place("Desktop")),
        documents: Some(place("Documents")),
        pictures: Some(place("Pictures")),
        music: Some(place("Music")),
        here,
    };
    w.open_search(places, Today { day: 2, month: 6, year: 2008, utc_offset_secs: 0 }, prefs);
    w
}

/// Alt and a letter: the companion must take it.
fn alt(w: &mut FolderWindow, letter: char) {
    let taken = w.alt_key_with_mods(Key::Other(letter as u16), Mods::default());
    assert_eq!(taken, Some(vec![Effect::Activate(Part::CompanionAsked)]), "Alt+{letter}");
}

fn press(w: &mut FolderWindow, key: Key) {
    w.key(key, Mods::default());
}

/// Tab until the keyboard has gone `n` places on, then Enter.
fn tab_enter(w: &mut FolderWindow, n: usize) {
    for _ in 0..n {
        press(w, Key::Tab);
    }
    press(w, Key::Enter);
}

fn paint(w: &FolderWindow) -> Framebuffer {
    let (regular, bold) = fonts();
    let (cw, ch) = w.size_now();
    let mut fb = Framebuffer::new(cw, ch, 0xFFFF_FFFF);
    w.paint(&mut fb, &WINXP, &Fonts { regular: &regular, bold: &bold });
    fb
}

/// The companion's own rectangle out of the whole window.
fn pane(w: &FolderWindow) -> Framebuffer {
    let fb = paint(w);
    let list = w.rect(Part::List).expect("the files beside it");
    let side = Rect::new(list.x - 204, list.y, 204, fb.height - list.y);
    let mut out = Framebuffer::new(side.w, side.h.min(458), 0);
    out.blit_part(&fb, Rect::new(side.x, side.y, out.width, out.height), 0, 0);
    out
}

const SIZE: (i32, i32) = (800, 570);

/// The pages as the captures have them: (golden, capture's folder and name, most pixels allowed to
/// differ of 93,432, what those are).
type Page = (&'static str, &'static str, u32, Framebuffer);

fn pages() -> Vec<Page> {
    let keys = |letters: &str| {
        let mut w = opened(SIZE, None, Prefs::default());
        for c in letters.chars() {
            alt(&mut w, c);
        }
        w
    };
    let off = Prefs { character_off: true, ..Prefs::default() };
    let mut list = vec![
        ("home", "search-20261231/home", 1_976, pane(&keys(""))),
        ("media", "search-20261231/media", 1_335, pane(&keys("P"))),
        ("documents", "search-20261231/documents", 1_289, pane(&keys("O"))),
        ("files", "search-20261231/files-ready", 200, pane(&keys("L"))),
        ("preferences", "search-20261231/prefs", 2_316, pane(&keys("G"))),
        ("home-without-rover", "search-20261231/prefs-off", 1_074, pane(&opened(SIZE, None, off))),
    ];
    // Opened from a folder: that folder in Look in, and the list it stands last in.
    let mut w = opened(SIZE, Some(place("Program Files")), Prefs::default());
    alt(&mut w, 'L');
    list.push(("from-folder", "search-keys-20270101/from-folder-all-files", 200, pane(&w)));
    let mut w = opened(SIZE, Some(place("Program Files")), Prefs::default());
    alt(&mut w, 'P');
    alt(&mut w, 'R');
    // (XP's page before it names the folder it reads; ours keeps those five lines free from the start.)
    list.push(("searching-media", "search-keys-20270101/from-folder-media-searching", 16_500, pane(&w)));
    // A search to its end with nothing found.
    let s = Scratch::new();
    let mut w = opened(SIZE, Some(s.0.clone()), Prefs::default());
    alt(&mut w, 'L');
    alt(&mut w, 'R');
    w.take_search_job().unwrap().run_local(|_| true);
    assert!(w.search_tick(10));
    w.search_tick(60_000);
    list.push(("nothing-found", "search-20261231/no-results2", 700, pane(&w)));
    list
}

/// A search with two answers: the whole window.
fn results(size: (i32, i32)) -> Framebuffer {
    let s = Scratch::new();
    let mut w = opened(size, Some(s.0.clone()), Prefs::default());
    alt(&mut w, 'L');
    for c in "no such name".chars() {
        w.typed(c);
    }
    press(&mut w, Key::Enter);
    w.take_search_job().unwrap().run_local(|_| true);
    assert!(w.search_tick(10));
    w.search_tick(60_000);
    paint(&w)
}

fn goldens() -> Vec<(String, Framebuffer)> {
    let mut list: Vec<(String, Framebuffer)> = pages().into_iter().map(|(name, _, _, fb)| (name.to_owned(), fb)).collect();
    list.push(("window-nothing-found".into(), results((640, 480))));
    // Size 1.5 and 2, the whole picture enlarged and XP's sharper parts laid over it.
    for (name, quarters) in [("files-150", 6), ("files-200", 8)] {
        let mut w = opened((420, 520), None, Prefs::default());
        alt(&mut w, 'L');
        let (cw, ch) = w.size_now();
        let (regular, bold) = fonts();
        let mut small = Framebuffer::new(cw, ch, 0xFFFF_FFFF);
        let ((), ops) = luna::parts(true, || w.paint(&mut small, &WINXP, &Fonts { regular: &regular, bold: &bold }));
        let scale = Scale::from_quarters(quarters);
        let mut big = scale.enlarge(&small);
        luna::lay_masters(&mut big, &small, &ops, scale);
        list.push((name.into(), big));
    }
    list
}

fn golden_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(format!("winxp-search-{name}.png"))
}

#[test]
fn xp_search_golden_images_match() {
    let mut wrong = Vec::new();
    for (name, fb) in goldens() {
        let want = read_png(&golden_path(&name));
        let solid = |fb: &Framebuffer| fb.pixels.iter().map(|p| p | 0xFF00_0000).collect::<Vec<_>>();
        if (want.width, want.height) != (fb.width, fb.height) || solid(&want) != solid(&fb) {
            wrong.push(name);
        }
    }
    assert!(wrong.is_empty(), "pictures that changed: {wrong:?} (write_xp_search_goldens redraws them)");
}

#[test]
#[ignore = "writes tests/golden/winxp-search-*.png (only these); run it on request"]
fn write_xp_search_goldens() {
    for (name, fb) in goldens() {
        write_png(&golden_path(&name), &fb);
    }
}

#[test]
#[ignore = "needs the private captures of the XP Reference PC"]
fn xp_search_pages_match_the_reference_pc() {
    let refs = (Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().map(|a| a.join("private/refs/vm/winxp")))
        .find(|d| d.exists())
        .expect("the captures");
    let mut over = Vec::new();
    for (name, capture, most, ours) in pages() {
        let xp = read_png(&refs.join(format!("{capture}.png")));
        assert_eq!((ours.width, ours.height), (204, 458), "{name}");
        let differs = |x: i32, y: i32| (ours.get(x, y) ^ xp.get(x, y + 112)) & 0xFF_FFFF != 0;
        let count = |r: std::ops::Range<i32>| r.flat_map(|y| (0..204).map(move |x| (x, y))).filter(|&(x, y)| differs(x, y)).count() as u32;
        // Rover and the page's foot live below row 372; the rest is the page itself.
        let (page, rover) = (count(0..372), count(372..458));
        println!("{name:20} {:6} of 93,432 pixels differ: the page {page}, Rover's rows {rover}", page + rover);
        if page + rover > most {
            over.push(name);
        }
    }
    assert!(over.is_empty(), "further from XP than before: {over:?}");
}

/// The pages the keys reach, without a picture: the criteria's sections by Tab and Enter.
#[test]
fn the_sections_open_by_the_keyboard() {
    let mut w = opened(SIZE, None, Prefs::default());
    alt(&mut w, 'L');
    let shut = pane(&w);
    // The name, the words, Look in, then "When was it modified?".
    tab_enter(&mut w, 3);
    assert!(pane(&w).pixels != shut.pixels, "the section opened");
}
