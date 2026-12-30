//! Names in Arabic and Thai on Bevel95's surfaces (GitHub issue 114: they showed as "?????"): a task
//! button, a folder window's rows and a desktop icon, in the 95 and XP looks. The words come from a
//! fixture (`text::extra::fixtures::shaped_fixture`: one Windows' own shaping, kept as text), so the
//! pictures are the same on every PC. Six golden pictures, `win95-names-*` and `winxp-names-*`:
//!
//!     cargo test -p bevel-core --test shaped_names -- --ignored write_shaped_names_golden
//!
//! The fixture itself: `cargo test -p bevel-winkit --lib -- --ignored regenerate_shaped_words`.

use std::path::{Path, PathBuf};

use bevel_core::desktop_icons::{Desktop, Item, Picture, ViewMode, local_filetime};
use bevel_core::fb::{Framebuffer, Icon, Rect};
use bevel_core::folder::FolderWindow;
use bevel_core::folder::art::{self, Small};
use bevel_core::kit::Form;
use bevel_core::luna;
use bevel_core::paint::{self, Bar, Task, TaskState};
use bevel_core::text::extra::fixtures::shaped_fixture;
use bevel_core::text::{Font, Fonts, stored};
use bevel_core::theme::{Era, Theme, WIN95, WIN2000, WINXP};

const ARABIC: &str = "ملف الصور";
const ARABIC_FILE: &str = "ملف 2026.rar";
const ARABIC_TYPE: &str = "نص RAR";
const THAI: &str = "รูปภาพ";

fn fonts(theme: &Theme) -> (Font, Font) {
    let get = |bold| stored(theme.font_face, theme.font_px, bold).unwrap().with_period_glyphs();
    (get(false), get(true))
}

fn page() -> Icon {
    let edge = |x: i32, y: i32| x == 0 || y == 0 || x == 15 || y == 15;
    Icon { width: 16, height: 16, pixels: (0..256).map(|k| if edge(k % 16, k / 16) { 0xFF00_0000 } else { 0xFFFF_FFFF }).collect() }
}

fn bar(theme: &Theme) -> Framebuffer {
    let (regular, bold) = fonts(theme);
    let task = |title: &str, state| Task { title: title.into(), icon: Some(page()), state };
    let tasks = vec![task(ARABIC, TaskState::Active), task(THAI, TaskState::Normal)];
    let bar = Bar { tasks, clock: "3:45 PM".into(), clock_widest: "12:00 AM".into(), ..Bar::default() };
    let mut fb = Framebuffer::new(520, theme.bar.height, 0);
    paint::paint_bar(&mut fb, theme, &Fonts { regular: &regular, bold: &bold }, &bar);
    fb
}

fn item(id: &str, name: &str, folder: bool) -> Item {
    Item {
        id: id.into(),
        name: name.into(),
        picture: if folder { Picture::Folder } else { Picture::Own(Some(page())) },
        shortcut: false,
        folder,
        type_name: if folder { "File Folder" } else { ARABIC_TYPE }.into(),
        size: 2048,
        modified: local_filetime(2026, 12, 30, 9, 30),
    }
}

fn items() -> Vec<Item> {
    vec![item("C:\\F\\1", ARABIC, true), item("C:\\F\\2", THAI, true), item("C:\\F\\3", ARABIC_FILE, false)]
}

fn folder(theme: &Theme, era: Era, xp: bool) -> Framebuffer {
    let (regular, bold) = fonts(if xp { &WIN2000 } else { theme });
    let fonts = Fonts { regular: &regular, bold: &bold };
    let picture = art::small(era, Small::Folder);
    let mut w = FolderWindow::new(era, ARABIC, picture.clone(), true, (460, 220));
    w.set_xp(xp);
    w.layout(&fonts);
    if xp {
        w.show_place(ARABIC, picture.clone(), true, "C:\\", picture);
        w.files = true;
    }
    w.set_items(items());
    w.set_view_mode(ViewMode::Details);
    w.view.select_only(Some(0));
    w.set_active(true);
    w.layout(&fonts);
    let (cw, ch) = w.size_now();
    let mut fb = Framebuffer::new(cw, ch, 0);
    if !xp {
        w.paint(&mut fb, theme, &fonts);
        return fb;
    }
    let ((), recs) = luna::record(|| w.paint(&mut fb, theme, &fonts));
    let rec = luna::window_frame(recs, (cw, ch)).expect("the frame was recorded");
    let mut out = Framebuffer::new(cw, ch + rec.taller(), 0);
    out.blit(&fb, 0, rec.taller());
    luna::paint(&mut out, &rec, None, &regular);
    out
}

fn desktop() -> Framebuffer {
    let (regular, bold) = fonts(&WIN95);
    let area = Rect::new(0, 0, 160, 240);
    let mut fb = Framebuffer::new(area.w, area.h, 0xFF00_8080);
    let mut d = Desktop::new(Era::Win95, area);
    d.set_files(items());
    d.active = true;
    d.select_only(d.index_of("C:\\F\\2"));
    d.paint(&mut fb, &WIN95, &Fonts { regular: &regular, bold: &bold }, area);
    fb
}

fn desktop_xp() -> Framebuffer {
    let (regular, _) = fonts(&WIN2000);
    let mut d = Desktop::new_xp(Rect::new(0, 0, 320, 240));
    d.set_files(items());
    d.active = true;
    d.select_only(d.index_of("C:\\F\\2"));
    let ground = Framebuffer::new(320, 240, 0xFF00_4E98);
    let mut fb = ground.clone();
    let scale = bevel_core::scale::Scale::whole(1);
    bevel_core::xp_desktop::paint(&mut fb, &ground, &d, &WINXP, &regular, scale, false, Rect::new(0, 0, 320, 240));
    fb
}

fn scenes() -> Vec<(&'static str, Framebuffer)> {
    shaped_fixture(|| {
        vec![
            ("win95-names-task", bar(&WIN95)),
            ("win95-names-folder", folder(&WIN95, Era::Win95, false)),
            ("win95-names-desktop", desktop()),
            ("winxp-names-task", bar(&WINXP)),
            ("winxp-names-folder", folder(&WINXP, Era::Win2000, true)),
            ("winxp-names-desktop", desktop_xp()),
        ]
    })
}

fn golden(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(format!("{name}.png"))
}

fn write_png(path: &Path, fb: &Framebuffer) {
    let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), fb.width as u32, fb.height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = fb.pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    encoder.write_header().unwrap().write_image_data(&bytes).unwrap();
}

fn read_png(path: &Path) -> (i32, i32, Vec<u32>) {
    let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap())).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let pixels = buf.as_chunks::<3>().0.iter().map(|&[r, g, b]| u32::from_be_bytes([0, r, g, b])).collect();
    (info.width as i32, info.height as i32, pixels)
}

#[test]
fn names_in_arabic_and_thai_match_their_golden_pictures() {
    let mut failures = Vec::new();
    for (name, fb) in scenes() {
        let (w, h, kept) = read_png(&golden(name));
        if (w, h) != (fb.width, fb.height) || kept.iter().zip(&fb.pixels).any(|(a, b)| (a ^ b) & 0xFF_FFFF != 0) {
            write_png(&golden(name).with_extension("actual.png"), &fb);
            failures.push(name);
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
#[ignore = "writes tests/golden/win95-names-* and winxp-names-* (only these); run it on request"]
fn write_shaped_names_golden() {
    for (name, fb) in scenes() {
        write_png(&golden(name), &fb);
    }
}
