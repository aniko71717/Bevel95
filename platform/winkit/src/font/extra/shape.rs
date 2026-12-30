//! A word of Arabic, Devanagari, Thai ... shaped by Windows (Uniscribe's ScriptString calls, the way
//! Windows' own text controls draw such text) and cut into its clusters (`core::text::shaped`; GitHub
//! issue 114). The word is drawn whole into a memory picture, joined, stacked and in reading order,
//! and each cluster takes the columns Windows says are its own: side by side they are that picture
//! again. Only memory pictures are used, no window; a word has at most 64 letters.

use bevel_core::text::Glyph;
use bevel_core::text::extra::{Cluster, Fetched, Smoothing, Want};
use windows_sys::Win32::Globalization::{
    SSA_BREAK, SSA_GLYPHS, ScriptStringAnalyse, ScriptStringCPtoX, ScriptStringFree, ScriptStringOut, ScriptString_pLogAttr, ScriptString_pSize,
};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLEARTYPE_QUALITY, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, GdiFlush, GetTextMetricsW,
    NONANTIALIASED_QUALITY, SelectObject, SetTextAlign, TA_BASELINE, TA_LEFT, TA_TOP, TEXTMETRICW,
};

use super::{State, level};

/// Faces of today's Windows for the scripts the linked faces lack, tried after them.
const SCRIPT_FACES: [&str; 13] = [
    "Nirmala UI",
    "Leelawadee UI",
    "Myanmar Text",
    "Microsoft Himalaya",
    "Mongolian Baiti",
    "Ebrima",
    "MV Boli",
    "Segoe UI Historic",
    "Estrangelo Edessa",
    "Javanese Text",
    "Microsoft Tai Le",
    "Microsoft New Tai Lue",
    "Microsoft PhagsPa",
];

/// What a script's size and place were found for (`State::fit`): the face, the script's sample
/// letters, the size asked, the cell's height and baseline, bold and the smoothing.
pub(super) type FitKey = (String, &'static str, i32, i32, i32, bool, u8);

/// Room left, right, above and below the word in its picture for ink outside its cell.
const EDGE: i32 = 16;
/// The widest word drawn (64 letters of the largest size are narrower).
const WIDEST: i32 = 4_000;

/// Letters that show how far a script's letters reach above and below the line: every word of the
/// script is drawn at one size on one baseline, whatever its own letters reach.
fn sample(first: char) -> &'static str {
    match first as u32 {
        0x0900..=0x0DFF => "\u{0915}\u{093F}\u{0930}\u{094D}\u{0924}\u{0941}\u{0920}\u{0940}",
        0x0E00..=0x0E7F => "\u{0E1B}\u{0E35}\u{0E48}\u{0E0D}\u{0E39}",
        0x0E80..=0x0EFF => "\u{0E9B}\u{0EB5}\u{0EC8}\u{0E8D}\u{0EB9}",
        0x1780..=0x17FF => "\u{1780}\u{17D2}\u{1798}\u{17BB}",
        0x1000..=0x109F => "\u{1000}\u{103C}\u{102D}\u{102F}",
        0x0600..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => "\u{0644}\u{0639}\u{062C}\u{0645}\u{0623}\u{064A}",
        _ => "",
    }
}

/// A word drawn whole: its picture, and each cluster's letters (UTF-16) and columns.
struct Drawn {
    pixels: Vec<u32>,
    width: i32,
    height: i32,
    /// (first UTF-16 unit, end, first column, end) from the pen, in the text's order.
    clusters: Vec<(usize, usize, i32, i32)>,
    advance: i32,
}

impl Drawn {
    /// The first and last row with ink, from the baseline (above it negative).
    fn rows(&self) -> Option<(i32, i32)> {
        let row = |lit: Option<usize>| lit.map(|i| i as i32 / self.width - self.baseline());
        let lit = |p: &u32| p & 0x00FF_FFFF != 0;
        Some((row(self.pixels.iter().position(lit))?, row(self.pixels.iter().rposition(lit))?))
    }

    fn baseline(&self) -> i32 {
        self.height / 2
    }
}

impl State {
    /// `word` for `want` from the first of `faces` that has all its letters.
    pub(super) fn shape(&mut self, faces: &[String], want: &Want, word: &str) -> Option<Vec<Cluster>> {
        let units: Vec<u16> = word.encode_utf16().filter(|u| !matches!(u, 0x200C | 0x200D)).collect();
        let first = word.chars().next()?;
        let face = faces
            .iter()
            .map(String::as_str)
            .chain(SCRIPT_FACES)
            .find(|face| units.iter().all(|&u| self.has(face, u, want.em)))?
            .to_string();
        let quality = if want.smoothing == Smoothing::ClearType { CLEARTYPE_QUALITY } else { NONANTIALIASED_QUALITY };
        let (em, down) = self.fit(&face, want, first, quality);
        let drawn = self.draw_word(&face, em, want.bold, quality, word)?;
        Some(cut(&drawn, want, word, down))
    }

    /// The size (at most `want`'s) and the rows down at which `face`'s script fits the look's cell,
    /// found once from `sample`: letters of 9 pt beside the look's 8 pt ones, smaller only where the
    /// cell is too low for them.
    fn fit(&mut self, face: &str, want: &Want, first: char, quality: u8) -> (i32, i32) {
        let sample = sample(first);
        let key = (face.to_string(), sample, want.em, want.height, want.ascent, want.bold, quality);
        if let Some(&fit) = self.fits.get(&key) {
            return fit;
        }
        let mut fit = (want.em, 0);
        for em in ((want.em * 2 / 3).max(7)..=want.em).rev() {
            let Some((top, bottom)) = self.draw_word(face, em, want.bold, quality, sample).and_then(|d| d.rows()) else { break };
            let (above, below) = (want.ascent + top, want.height - 1 - want.ascent - bottom);
            fit = (em, if above < 0 { -above } else { below.min(0) });
            if bottom - top < want.height {
                break;
            }
        }
        self.fits.insert(key, fit);
        fit
    }

    /// `word` in `face` at `em` pixels, white on black.
    fn draw_word(&mut self, face: &str, em: i32, bold: bool, quality: u8, word: &str) -> Option<Drawn> {
        let units: Vec<u16> = word.encode_utf16().collect();
        if units.is_empty() || units.len() > 2 * bevel_core::text::shaped::WORD {
            return None;
        }
        let font = self.font(face, em, bold, false, quality)?;
        let n = units.len() as i32;
        // SAFETY: the font and the word's own picture are selected into this state's DC and the old
        // ones put back; the analysis is freed once, after its last use; every pointer Windows is
        // given lives through its call, the letters through the analysis; the picture is read after
        // GdiFlush and before it is freed. `ScriptString_pLogAttr` gives one entry per UTF-16 unit.
        unsafe {
            let old_font = SelectObject(self.dc, font);
            let mut ssa = std::ptr::null_mut();
            let hr = ScriptStringAnalyse(
                self.dc,
                units.as_ptr().cast(),
                n,
                n * 3 / 2 + 16,
                -1,
                SSA_GLYPHS | SSA_BREAK, // (without SSA_BREAK Windows gives no marks of the clusters)
                0,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                &mut ssa,
            );
            let mut out = None;
            if hr >= 0 && !ssa.is_null() {
                out = self.draw_analysed(ssa, units.len());
                ScriptStringFree(&mut ssa);
            }
            SelectObject(self.dc, old_font);
            out
        }
    }

    /// `draw_word`'s drawing of the analysed word.
    ///
    /// # Safety
    /// `ssa` is a live analysis of `len` UTF-16 units made on this state's DC, whose font is still
    /// selected.
    unsafe fn draw_analysed(&mut self, ssa: *mut std::ffi::c_void, len: usize) -> Option<Drawn> {
        // SAFETY: the caller's promise; the queries' pointers are checked; the picture is made,
        // selected, read and freed here.
        unsafe {
            let (size, marks) = (ScriptString_pSize(ssa), ScriptString_pLogAttr(ssa));
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            if size.is_null() || marks.is_null() || GetTextMetricsW(self.dc, &mut tm) == 0 {
                return None;
            }
            let advance = (*size).cx;
            if !(0..=WIDEST).contains(&advance) || tm.tmHeight > 400 {
                return None;
            }
            // The clusters: from one place a caret may stand to the next.
            const CHAR_STOP: u8 = 0b100;
            let mut starts: Vec<usize> = (0..len).filter(|&i| i == 0 || (*marks.add(i))._bitfield & CHAR_STOP != 0).collect();
            starts.push(len);
            let mut clusters = Vec::new();
            for s in starts.windows(2) {
                let (mut a, mut b) = (0, 0);
                if ScriptStringCPtoX(ssa, s[0] as i32, 0, &mut a) < 0 || ScriptStringCPtoX(ssa, s[1] as i32 - 1, 1, &mut b) < 0 {
                    return None;
                }
                clusters.push((s[0], s[1], a.min(b).clamp(0, advance), a.max(b).clamp(0, advance)));
            }
            let (width, height) = (advance + 2 * EDGE, 2 * (tm.tmHeight + EDGE));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                },
                ..std::mem::zeroed()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if dib.is_null() {
                return None;
            }
            let mut drawn = None;
            if !bits.is_null() {
                let old = SelectObject(self.dc, dib);
                SetTextAlign(self.dc, TA_LEFT | TA_TOP);
                // (a new picture is black; the cell's top such that the baseline is the middle row)
                let ok = ScriptStringOut(ssa, EDGE, height / 2 - tm.tmAscent, 0, std::ptr::null(), 0, 0, 0) >= 0;
                GdiFlush();
                SetTextAlign(self.dc, TA_LEFT | TA_BASELINE);
                if ok {
                    let pixels = std::slice::from_raw_parts(bits.cast::<u32>(), (width * height) as usize).to_vec();
                    drawn = Some(Drawn { pixels, width, height, clusters, advance });
                }
                SelectObject(self.dc, old);
            }
            DeleteObject(dib);
            drawn
        }
    }
}

/// `drawn` cut into its clusters in the look's cell, `down` rows below its own baseline. Ink outside
/// the word's width belongs to the cluster at that end; a cluster keeps only the columns with ink.
fn cut(drawn: &Drawn, want: &Want, word: &str, down: i32) -> Vec<Cluster> {
    let smooth = want.smoothing == Smoothing::ClearType;
    let top = drawn.baseline() - want.ascent - down;
    let at = |x: i32, y: i32| if (0..drawn.width).contains(&x) && (0..drawn.height).contains(&y) { drawn.pixels[(y * drawn.width + x) as usize] } else { 0 };
    let lit = |x: i32| (0..want.height).any(|r| at(x, top + r) & 0x00FF_FFFF != 0);
    let units: Vec<u16> = word.encode_utf16().collect();
    let first = drawn.clusters.iter().map(|c| c.2).min().unwrap_or(0);
    let (mut left_done, mut right_done) = (false, false);
    drawn
        .clusters
        .iter()
        .map(|&(s, e, x0, x1)| {
            let (mut from, mut to) = (EDGE + x0, EDGE + x1);
            if x0 == first && x1 > x0 && !std::mem::replace(&mut left_done, true) {
                from = 0;
            }
            if x1 == drawn.advance && x1 > x0 && !std::mem::replace(&mut right_done, true) {
                to = drawn.width;
            }
            while from < to && !lit(from) {
                from += 1;
            }
            while to > from && !lit(to - 1) {
                to -= 1;
            }
            let (mut ink, mut levels) = (Vec::new(), Vec::new());
            for r in 0..want.height {
                for x in from..to {
                    let p = at(x, top + r);
                    let (r, g, b) = ((p >> 16) & 255, (p >> 8) & 255, p & 255);
                    if smooth {
                        let l = [level(r), level(g), level(b)];
                        ink.push(l.iter().any(|&v| v >= 3));
                        levels.extend(l);
                    } else {
                        ink.push(r.max(g).max(b) >= 128);
                    }
                }
            }
            let glyph = Glyph { ch: ' ', advance: x1 - x0, ink_x: from - EDGE - x0, ink_w: to - from, ink };
            Cluster { chars: String::from_utf16_lossy(&units[s..e]).chars().count(), fetched: Fetched { glyph, levels } }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use bevel_core::text::extra::with_source;
    use bevel_core::text::{Font, stored};

    /// Made-up names in the scripts a person's files and windows can carry, and an emoji.
    const NAMES: [&str; 12] = [
        "ملف الصور",
        "تقرير ٢٠٢٤ (نهائي)",
        "پرونده گزارش",
        "תמונות משפחה",
        "รูปภาพที่บ้าน",
        "मेरी तस्वीरें",
        "আমার ছবি",
        "எனது படங்கள்",
        "내 사진",
        "Φωτογραφίες",
        "Фотографии",
        "Party 🎉",
    ];

    fn fonts() -> Vec<Font> {
        vec![
            stored("MS Sans Serif", 11, false).unwrap(),
            stored("MS Sans Serif", 11, true).unwrap(),
            stored("Tahoma", 11, false).unwrap(),
            stored("Tahoma", 11, true).unwrap(),
            bevel_core::text::xp_caption().clone(),
            bevel_core::text::segoe(12, false).clone(),
            bevel_core::text::segoe(24, false).clone(),
            bevel_core::text::tahoma_cleartype(false).clone(),
        ]
    }

    /// Side by side the clusters are Windows' own picture of the word, and as wide as Windows says.
    #[test]
    fn the_clusters_side_by_side_are_the_whole_word() {
        let mut state = make_state().expect("a memory picture");
        let mut tried = 0;
        for (smoothing, quality) in [(Smoothing::None, NONANTIALIASED_QUALITY), (Smoothing::ClearType, CLEARTYPE_QUALITY)] {
            for word in ["كتاب", "مستشفى", "กำลัง", "किताबें", "لا"] {
                let want = Want { language: Language::En, face: "Tahoma", em: 12, height: 60, ascent: 40, bold: false, smoothing };
                let Some(face) = ["Tahoma", "Nirmala UI", "Leelawadee UI"].into_iter().find(|f| word.encode_utf16().all(|u| state.has(f, u, 12))) else { continue };
                tried += 1;
                let whole = state.draw_word(face, 12, false, quality, word).unwrap();
                let clusters = cut(&whole, &want, word, 0);
                assert_eq!(clusters.iter().map(|c| c.chars).sum::<usize>(), word.chars().count(), "{word}");
                assert_eq!(clusters.iter().map(|c| c.fetched.glyph.advance).sum::<i32>(), whole.advance, "{word}");
                // Laid again by their columns.
                let lit = whole.pixels.iter().filter(|&&p| p & 0xFF_FFFF != 0).count();
                let kept: usize = clusters
                    .iter()
                    .map(|c| if smoothing == Smoothing::None { c.fetched.glyph.ink.iter().filter(|&&b| b).count() } else { c.fetched.levels.chunks(3).filter(|l| **l != [0, 0, 0]).count() })
                    .sum();
                assert_eq!(kept, lit, "{word}: no pixel lost or doubled");
                assert!(lit > 0);
            }
        }
        // (a PC without these fonts has nothing to compare: the script shows "?" there)
        println!("{tried} words compared");
    }

    /// How long 2,000 different words take (`--release`, on request).
    #[test]
    #[ignore = "a measurement; run it on request"]
    fn how_long_shaping_takes() {
        let mut state = make_state().expect("a memory picture");
        let want = Want { language: Language::En, face: "Tahoma", em: 12, height: 14, ascent: 11, bold: false, smoothing: Smoothing::None };
        let began = std::time::Instant::now();
        for k in 0..2_000u32 {
            let word: String = [k % 18, k / 18 % 18, k / 324, 3, 7].iter().map(|d| char::from_u32(0x0628 + d).unwrap()).collect();
            let whole = state.draw_word("Tahoma", 12, false, NONANTIALIASED_QUALITY, &word).unwrap();
            assert!(!cut(&whole, &want, &word, 0).is_empty());
        }
        println!("2,000 words: {:?}", began.elapsed());
    }

    /// Where the letters of a mixed line stand is Windows' own order in a left-to-right line, as in
    /// File Explorer on a Windows of any other language: every letter in our order stands at or right
    /// of the one before it in Windows' analysis of the whole line.
    #[test]
    fn mixed_lines_stand_in_windows_own_order() {
        let mut state = make_state().expect("a memory picture");
        let font = state.font("Tahoma", 12, false, false, NONANTIALIASED_QUALITY).expect("a font");
        let mut other = Vec::new();
        for line in [
            "ملف RAR",
            "صور 2024.zip",
            "تقرير (نهائي).txt",
            "يوم 30-12-2024 RAR",
            "يوم 30/12/2024",
            "نسخة 1.2, 3:45",
            "خصم 50% هنا",
            "٥٠ خصم",
            "a ٥٠ خصم",
            "٥٠٪ خصم",
            "خصم ٥٠٪ هنا",
            "ص ١٢٣ من ١٬٢٣٤",
            "Report تقرير 2024 final",
            "a ١٢ ب 34 c",
            "پرونده ۱۲۳-۴۵۶",
            "[مشروع] v2 - Notepad",
            "C:\\بيانات\\صور\\a.jpg",
            "שלום 30-12-2024 (סופי).txt",
            "אבג 50% דה",
            "עברית ملف 12",
            "कागज़ 12 (नया).txt",
        ] {
            let units: Vec<u16> = line.encode_utf16().collect();
            let n = units.len() as i32;
            // SAFETY: as in `draw_word`; every letter of these lines is one UTF-16 unit.
            let at: Vec<(i32, i32)> = unsafe {
                let old = SelectObject(state.dc, font);
                let mut ssa = std::ptr::null_mut();
                use std::ptr::null;
                let hr = ScriptStringAnalyse(state.dc, units.as_ptr().cast(), n, n * 3 / 2 + 16, -1, SSA_GLYPHS | SSA_BREAK, 0, null(), null(), null(), null(), null(), &mut ssa);
                assert!(hr >= 0 && !ssa.is_null(), "{line}");
                let at = (0..n)
                    .map(|i| {
                        let (mut a, mut b) = (0, 0);
                        ScriptStringCPtoX(ssa, i, 0, &mut a);
                        ScriptStringCPtoX(ssa, i, 1, &mut b);
                        (a.min(b), a.max(b))
                    })
                    .collect();
                ScriptStringFree(&mut ssa);
                SelectObject(state.dc, old);
                at
            };
            let mut theirs: Vec<usize> = (0..at.len()).collect();
            theirs.sort_by_key(|&i| at[i]);
            let order = bevel_core::language::with_language(Language::En, || bevel_core::text::standing_order(line));
            if order.windows(2).any(|w| at[w[0]].0 > at[w[1]].0) {
                let line = |o: &[usize]| o.iter().map(|&i| line.chars().nth(i).unwrap()).collect::<String>();
                other.push(format!("{} | Windows {} | here {}", line(&(0..at.len()).collect::<Vec<_>>()), line(&theirs), line(&order)));
            }
        }
        assert!(other.is_empty(), "{other:#?}");
    }

    /// Whatever fonts this PC has: nothing panics, each cluster fits the cell, the same each time; and
    /// a word whose letters join is narrower than its letters apart.
    #[test]
    fn what_is_shaped_fits_the_cell() {
        let gdi = Gdi::new();
        for font in fonts() {
            let smoothing = if font.is_smooth() { Smoothing::ClearType } else { Smoothing::None };
            let want = Want { language: Language::En, face: &font.name, em: font.fallback_em(), height: font.height, ascent: font.ascent, bold: font.bold, smoothing };
            for name in NAMES {
                for word in name.split(' ').filter(|w| w.chars().all(bevel_core::text::shaped::letter)) {
                    let got = gdi.shape(&want, word);
                    for c in got.iter().flatten() {
                        let g = &c.fetched.glyph;
                        assert!(c.chars > 0 && g.advance >= 0);
                        assert_eq!(g.ink.len(), (g.ink_w * want.height) as usize);
                    }
                    assert_eq!(got.is_some(), gdi.shape(&want, word).is_some());
                }
            }
        }
        let long = "\u{0628}".repeat(500);
        let want = Want { language: Language::En, face: "Tahoma", em: 12, height: 13, ascent: 11, bold: false, smoothing: Smoothing::None };
        assert!(gdi.shape(&want, &long).is_none(), "a word of any length is refused, never drawn");
        assert!(gdi.shape(&want, "").is_none());
    }

    /// No made-up name shows a "?" in any look's letters where this PC has a font for its script (on a
    /// PC without one that name is left out; the count is printed).
    #[test]
    fn no_name_shows_a_question_mark_where_a_font_has_it() {
        let gdi = std::sync::Arc::new(Gdi::new());
        let mut state = make_state().expect("a memory picture");
        let mut shown = 0;
        for font in fonts() {
            for name in NAMES {
                let faces = order("Tahoma", system_link("Tahoma"), None);
                let had = |state: &mut State, c: char| {
                    let mut u = [0; 2];
                    let two = c.encode_utf16(&mut u).len() == 2;
                    faces.iter().map(String::as_str).chain(SCRIPT_FACES).chain(BEYOND).any(|f| if two { state.has_beyond(f, c, 12) } else { state.has(f, u[0], 12) })
                };
                if !name.chars().all(|c| font.glyphs().iter().any(|g| g.ch == c) || had(&mut state, c)) {
                    continue;
                }
                shown += 1;
                with_source(gdi.clone(), || assert_eq!(font.question_marks(name), 0, "{name} in {} {}", font.name, font.height));
            }
        }
        println!("{shown} of {} names had a font", NAMES.len() * fonts().len());
    }
}
