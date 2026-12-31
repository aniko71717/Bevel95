//! Windows 7's own Delete questions ("Delete File", "Delete Folder", "Delete Multiple Items"), for
//! `delete_confirm::ConfirmWindow` inside Windows 7's frame (`seven::framed`): GitHub issue 113, "Delete
//! prompt is using windows classic delete prompt". Measured on the Windows 7 Reference PC
//! (2026-12-30: one file, one folder, four items, to the Recycle Bin and for good): the client is
//! 480 x 210 for one item (its picture 120 pixels large, its name and facts in lines 15 apart) and
//! 480 x 79 for several; the buttons 87 x 24. Vista's questions are the same windows (its Reference PC,
//! 2026-12-31: words, places, sizes, Yes focused); under the Vista style those for good are asked here
//! (`confirm`), the others still in the shared window (Vista's own Recycle Bin picture is not here).
//!
//! PROVISIONAL: the small picture 38 x 38 where Windows stretched its 32-pixel one to about 37 x 39;
//! the words for one item of the Recycle Bin, whose kind is not known (`Question::EmptyOne`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use crate::art::{Look, Pic, pic_exactly};
use crate::delete_confirm::Question;
use crate::fb::{Framebuffer, Icon, Rect};
use crate::text::Font;

/// 256 x 256 straight RGBA each. The warning.
const WARNING_PIC: Pic = pic_exactly::<MASTER>("seven/warning-hd", Look::Win7);
/// A file, a folder with the red cross.
const FILE_GONE_PIC: Pic = pic_exactly::<MASTER>("seven/delete-file-hd", Look::Win7);
const FOLDER_GONE_PIC: Pic = pic_exactly::<MASTER>("seven/delete-folder-hd", Look::Win7);
/// The full Recycle Bin is the sixth, the empty one the seventh (`folder::seven::places`).
const PLACES: Pic = pic_exactly::<{ 8 * MASTER }>("seven/folder-places-hd", Look::Win7);
/// A folder, a text document, any document, a picture (`folder::seven::large`).
const FILES: Pic = pic_exactly::<{ 4 * MASTER }>("seven/folder-large", Look::Win7);
const MASTER: usize = 256 * 256 * 4;

const BIN: usize = 0;
const WARNING: usize = 1;
const FILE_GONE: usize = 2;
const FOLDER_GONE: usize = 3;
const FILE_PICTURE: usize = 4;

thread_local! {
    static DRAWN: RefCell<HashMap<(usize, i32), Arc<Icon>>> = RefCell::new(HashMap::new());
}

/// Picture `index` (`BIN`, `WARNING`, `FILE_GONE`, `FOLDER_GONE`, `FILE_PICTURE` and on) at `side` screen pixels.
fn stock(index: usize, side: i32) -> Arc<Icon> {
    DRAWN.with(|d| {
        d.borrow_mut()
            .entry((index, side))
            .or_insert_with(|| {
                let (bytes, n) = match index {
                    BIN => (PLACES.bytes(), 5),
                    WARNING => (WARNING_PIC.bytes(), 0),
                    FILE_GONE => (FILE_GONE_PIC.bytes(), 0),
                    FOLDER_GONE => (FOLDER_GONE_PIC.bytes(), 0),
                    k => (FILES.bytes(), k - FILE_PICTURE),
                };
                Arc::new(reduced(&bytes[n * MASTER..(n + 1) * MASTER], side))
            })
            .clone()
    })
}

/// A 256 x 256 straight RGBA master averaged down to `side`.
pub(crate) fn reduced(master: &[u8], side: i32) -> Icon {
    let mut rgba = master.to_vec();
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        for v in &mut p[..3] {
            *v = ((u16::from(*v) * a + 127) / 255) as u8;
        }
    }
    let pm = crate::seven4::sample(&rgba, 256, Rect::new(0, 0, 256, 256), side, side);
    crate::aero_controls::straight(Icon { width: side, height: side, pixels: pm.px })
}

/// The item asked about, as Windows 7 showed it: its picture and the lines beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Details {
    /// The name, then "Type: ...", "Size: ...", "Date modified: ..." (a folder: "Date created: ...").
    pub lines: Vec<String>,
    /// The item's own picture, as large as the shell has it (None: Windows 7's for its kind).
    pub picture: Option<Icon>,
    /// Which of Windows 7's file pictures (`kind`; the shown name can lack the ending).
    kind: usize,
}

impl Default for Details {
    fn default() -> Details {
        Details { lines: Vec::new(), picture: None, kind: 2 }
    }
}

impl Details {
    /// One item's lines (`path`: where it is, for its kind); `date` a file's last change or a folder's
    /// making, as Windows words dates.
    pub fn new(path: &str, name: &str, folder: bool, type_name: &str, size: u64, date: &str) -> Details {
        let mut lines = vec![name.to_string()];
        if !folder {
            if !type_name.is_empty() {
                lines.push(format!("Type: {type_name}"));
            }
            lines.push(format!("Size: {}", crate::folder::status::size_in(crate::theme::Era::Win2000, size)));
        }
        if !date.is_empty() {
            lines.push(format!("Date {}: {date}", if folder { "created" } else { "modified" }));
        }
        Details { lines, picture: None, kind: kind(path) }
    }

    /// The item before its facts are read: its name, and Windows 7's picture for its kind.
    pub fn named(path: &str, name: &str) -> Details {
        Details { lines: vec![name.to_string()], picture: None, kind: kind(path) }
    }
}

/// Whether Windows 7 had a question of its own for it (the others keep the shared window).
pub fn has(question: &Question) -> bool {
    question.for_good()
        || matches!(question, Question::File(_) | Question::Folder(_) | Question::Several(_) | Question::EmptyOne(_) | Question::EmptySeveral(_))
}

pub fn title(question: &Question) -> &'static str {
    match question {
        Question::Folder(_) | Question::FolderForGood(_) => "Delete Folder",
        Question::Several(_) | Question::SeveralForGood(_) | Question::EmptySeveral(_) => "Delete Multiple Items",
        _ => "Delete File",
    }
}

/// The question in Windows 7's words.
pub fn text(question: &Question) -> String {
    match question {
        Question::File(_) => "Are you sure you want to move this file to the Recycle Bin?".into(),
        Question::Folder(_) => "Are you sure you want to move this folder to the Recycle Bin?".into(),
        Question::Several(n) => format!("Are you sure you want to move these {n} items to the Recycle Bin?"),
        Question::FileForGood(_) => "Are you sure you want to permanently delete this file?".into(),
        Question::FolderForGood(_) => "Are you sure you want to permanently delete this folder?".into(),
        Question::EmptySeveral(n) | Question::SeveralForGood(n) => format!("Are you sure you want to permanently delete these {n} items?"),
        Question::EmptyOne(name) => format!("Are you sure you want to permanently delete '{name}'?"),
        other => other.text(),
    }
}

/// Where the client starts in the classic window the frame is put round.
const IN: (i32, i32) = (crate::window::FRAME, crate::window::CLIENT_Y);
const CLIENT_W: i32 = 480;
const TEXT: (i32, i32) = (60, 12);
const LINE: i32 = 15;
const NAME: (i32, i32) = (190, 38);
/// The lines beside the picture and the question end this far from the right edge.
const RIGHT: i32 = 14;

fn one_item(question: &Question) -> bool {
    matches!(question, Question::File(_) | Question::Folder(_) | Question::FileForGood(_) | Question::FolderForGood(_))
}

/// The question's own lines (a long name in it wraps).
fn asked(question: &Question, font: &Font) -> Vec<String> {
    crate::dialog::wrap(font, &text(question), CLIENT_W - TEXT.0 - RIGHT)
}

/// The classic window's size round Windows 7's client; `extra`: rows more for a question longer than
/// a line (`extra_rows`).
pub fn size(question: &Question, extra: i32) -> (i32, i32) {
    let h = if one_item(question) { 210 } else { 79 };
    (CLIENT_W + 2 * crate::window::FRAME, h + extra + IN.1 + crate::window::FRAME)
}

pub fn extra_rows(question: &Question, font: &Font) -> i32 {
    (asked(question, font).len() as i32 - 1).max(0) * LINE
}

/// Yes (`no` false) or No, in the classic window.
pub fn button(question: &Question, extra: i32, no: bool) -> Rect {
    let y = if one_item(question) { 173 } else { 42 };
    Rect::new(IN.0 + if no { 377 } else { 276 }, IN.1 + y + extra, 87, 24)
}

/// Which of Windows 7's file pictures (`FILES`) a file of this name has, by its ending.
fn kind(name: &str) -> usize {
    let ending = std::path::Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    match ending.as_str() {
        "txt" | "log" => 1,
        "jpg" | "jpeg" | "bmp" | "png" => 3,
        _ => 2,
    }
}

/// Whether the file at `path` is drawn with one of Windows 7's pictures for its kind.
pub fn has_own_picture(path: &str) -> bool {
    kind(path) != 2
}

/// Paints the client (not the buttons) into the classic window's picture.
pub fn paint(fb: &mut Framebuffer, font: &Font, question: &Question, details: &Details, ink: u32) {
    let (x, y) = IN;
    let small = match question {
        Question::EmptyOne(_) | Question::EmptySeveral(_) | Question::SeveralForGood(_) => WARNING,
        Question::FileForGood(_) => FILE_GONE,
        Question::FolderForGood(_) => FOLDER_GONE,
        _ => BIN,
    };
    crate::kit_letters::stock_picture(fb, Rect::new(x + 11, y + 10, 38, 38), small, stock);
    for (n, line) in asked(question, font).iter().enumerate() {
        font.draw(fb, x + TEXT.0, y + TEXT.1 + LINE * n as i32, line, ink);
    }
    let (Question::File(name) | Question::Folder(name) | Question::FileForGood(name) | Question::FolderForGood(name)) = question else { return };
    let room = Rect::new(x + 62, y + 37, 120, 120);
    match &details.picture {
        Some(pic) => own_picture(fb, room, pic),
        None => {
            let k = if matches!(question, Question::Folder(_) | Question::FolderForGood(_)) { 0 } else { details.kind };
            crate::kit_letters::stock_picture(fb, room, FILE_PICTURE + k, stock);
        }
    }
    let alone = [name.clone()];
    let lines = if details.lines.is_empty() { &alone[..] } else { &details.lines };
    for (n, line) in lines.iter().enumerate() {
        let line = font.elide(line, CLIENT_W - NAME.0 - RIGHT);
        font.draw(fb, x + NAME.0, y + NAME.1 + LINE * n as i32, &line, ink);
    }
}

/// The shell's own (square) picture of the item in `room`: made smaller to fit, above size 1 from
/// the picture itself at the final size; one smaller than the room stays its size, in the middle.
fn own_picture(fb: &mut Framebuffer, room: Rect, pic: &Icon) {
    let side = pic.width.min(room.w);
    if side <= 0 || pic.width != pic.height {
        return;
    }
    let r = Rect::new(room.x + (room.w - side) / 2, room.y + (room.h - side) / 2, side, side);
    let premultiplied = |p: u32| {
        let a = p >> 24;
        let c = |n: u32| (((p >> n) & 255) * a + 127) / 255;
        a << 24 | c(16) << 16 | c(8) << 8 | c(0)
    };
    let master = Icon { pixels: pic.pixels.iter().map(|&p| premultiplied(p)).collect(), ..*pic };
    if !crate::kit_letters::note_master(fb, r, &master) {
        fb.draw_icon(&pic.downscaled(side), r.x, r.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words, sizes and buttons of the Windows 7 Reference PC's questions.
    #[test]
    fn the_questions_are_windows_7s() {
        let file = Question::File("Notes".into());
        assert_eq!((title(&file), text(&file).as_str()), ("Delete File", "Are you sure you want to move this file to the Recycle Bin?"));
        let folder = Question::Folder("Archive".into());
        assert_eq!((title(&folder), text(&folder).as_str()), ("Delete Folder", "Are you sure you want to move this folder to the Recycle Bin?"));
        let four = Question::Several(4);
        assert_eq!((title(&four), text(&four).as_str()), ("Delete Multiple Items", "Are you sure you want to move these 4 items to the Recycle Bin?"));
        assert_eq!(text(&Question::EmptySeveral(4)), "Are you sure you want to permanently delete these 4 items?");
        // Deleted for good (Shift+Delete), Windows 7's and Vista's alike, in the same windows.
        for (q, like, t, words) in [
            (Question::FileForGood("Notes".into()), &file, "Delete File", "Are you sure you want to permanently delete this file?"),
            (Question::FolderForGood("Archive".into()), &folder, "Delete Folder", "Are you sure you want to permanently delete this folder?"),
            (Question::SeveralForGood(4), &four, "Delete Multiple Items", "Are you sure you want to permanently delete these 4 items?"),
        ] {
            assert!(has(&q));
            assert_eq!((title(&q), text(&q).as_str(), size(&q, 0), button(&q, 0, false)), (t, words, size(like, 0), button(like, 0, false)));
        }
        assert!(!has(&Question::KeepSize) && !has(&Question::MailForever) && !has(&Question::RemoveFromBand("x".into())));
        // The whole windows there: 496 x 248 and 496 x 117.
        let outer = |q: &Question| crate::aero_controls::outer(size(q, 0));
        assert_eq!((outer(&file), outer(&four)), ((496, 248), (496, 117)));
        assert_eq!(button(&file, 0, false), Rect::new(IN.0 + 276, IN.1 + 173, 87, 24));
        assert_eq!(button(&four, 0, true), Rect::new(IN.0 + 377, IN.1 + 42, 87, 24));
        let d = Details::new(r"C:\p\Notes.txt", "Notes", false, "Text Document", 3, "11/25/2026 3:03 PM");
        assert_eq!(d.lines, ["Notes", "Type: Text Document", "Size: 3 bytes", "Date modified: 11/25/2026 3:03 PM"]);
        assert_eq!(d.kind, 1, "a text document, by its path's ending");
        assert_eq!(Details::new(r"C:\p\Archive", "Archive", true, "File folder", 0, "11/25/2026 3:03 PM").lines, ["Archive", "Date created: 11/25/2026 3:03 PM"]);
    }
}
