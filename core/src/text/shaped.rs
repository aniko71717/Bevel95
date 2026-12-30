//! Words whose letters change shape with their neighbours, stack, or read from right to left (Arabic,
//! Persian, Urdu, Syriac, the Indic scripts, Thai, Khmer, Burmese ...; GitHub issue 114: such names
//! showed as "?????"). Drawn letter by letter they would read wrong, so each word is shaped as a
//! whole by today's Windows (`extra::Source::shape`) and comes back cut into its clusters, the
//! smallest parts a line can be cut or a caret stand between: laid side by side in reading order they
//! are Windows' own picture of the word, pixel for pixel. A cluster is a glyph like any other from
//! there on, so measuring, "...", wrapping and every painter stay as they are.
//!
//! Where the words of a line stand is `bidi`'s. Without a source, or without a font for the script,
//! each letter is what it was: "?" (Thai and Lao: fetched one by one).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use super::extra::{self, Extra};
use super::{Font, Pick, bidi};

/// The longest word shaped at once; a longer one is cut there (names have at most 255 characters,
/// and these scripts put spaces between words, Thai apart).
pub const WORD: usize = 64;

/// Letters past this many characters of one line are not shaped: no line that long is ever seen
/// whole, and a window's title may be of any length.
pub const LINE: usize = 1_000;

/// The words one program keeps shaped (every face counted apart): room for a folder of ten thousand
/// names, which is measured whole each time its list changes. When full the least recently used
/// quarter is let go.
pub const WORDS: usize = 16_384;

/// The same limit in bytes: a word is a few hundred bytes to about 3 KB, a long run of Thai in
/// enlarged ClearType letters 100 KB.
pub const BYTES: usize = 32 << 20;

/// Letters (and their marks) that are shaped with their neighbours. Not the digits of these scripts
/// that stand alone in a line (Arabic's), nor Arabic's comma and percent sign: `extra::fetchable`.
pub fn letter(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0600..=0x060B | 0x060D..=0x065F | 0x066D..=0x06EF | 0x06FA..=0x08FF // Arabic to Arabic Extended-A
            | 0x0900..=0x0EFF // the Indic scripts, Sinhala, Thai, Lao
            | 0x0F00..=0x109F // Tibetan, Burmese
            | 0x1700..=0x18AF // the Philippines' scripts, Khmer, Mongolian
            | 0x1900..=0x1CFF
            | 0xA800..=0xA95F
            | 0xA980..=0xAAFF
            | 0xABC0..=0xABFF
            | 0xFB1D..=0xFDFF // the presentation forms of Hebrew and Arabic
            | 0xFE70..=0xFEFC
    )
}

/// Joiners that steer the letters around them, inside a word only.
fn joiner(ch: char) -> bool {
    matches!(ch, '\u{200C}' | '\u{200D}')
}

/// Whether `text` has a letter that is shaped. Fast for every other text: such letters all begin with
/// a byte of D8 or more, which no Latin, Greek, Cyrillic or Hebrew letter does.
pub fn any(text: &str) -> bool {
    text.bytes().any(|b| b >= 0xD8) && text.chars().any(letter)
}

/// The words of `chars` to shape, each as its first character and its end.
fn words(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    let end = chars.len().min(LINE);
    while i < end {
        if !letter(chars[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < end && i - start < WORD && (letter(chars[i]) || (joiner(chars[i]) && chars.get(i + 1).is_some_and(|&c| letter(c)))) {
            i += 1;
        }
        out.push((start, i));
    }
    out
}

/// A shaped word: its clusters in the text's order, each with how many characters it stands for.
pub type Word = Vec<(usize, Arc<Extra>)>;

/// One part of a line as shown: its glyph, its first character in the text and how many it stands for.
pub(super) struct Unit {
    pub pick: Pick,
    pub at: usize,
    pub chars: usize,
}

/// A word asked for (`None`: no font of the PC shapes it), and when it was last used.
type Kept = (Option<Arc<Word>>, u64);

#[derive(Default)]
struct Store {
    words: HashMap<(u64, String), Kept>,
    tick: u64,
    /// What `words` holds (`size`).
    bytes: usize,
}

/// About how many bytes a kept word takes.
fn size(key: &(u64, String), word: &Option<Arc<Word>>) -> usize {
    let glyphs = word.iter().flat_map(|w| w.iter()).map(|(_, e)| 160 + e.glyph.ink.len() + e.levels.len() + e.gray.len());
    128 + key.1.len() + glyphs.sum::<usize>()
}

impl Store {
    fn keep(&mut self, key: (u64, String), word: Option<Arc<Word>>) {
        let new = size(&key, &word);
        while !self.words.is_empty() && (self.words.len() >= WORDS || self.bytes + new > BYTES) {
            let mut used: Vec<u64> = self.words.values().map(|&(_, u)| u).collect();
            let quarter = used.len() / 4;
            let (_, &mut line, _) = used.select_nth_unstable(quarter);
            self.words.retain(|_, &mut (_, u)| u > line);
            self.bytes = self.words.iter().map(|(k, (w, _))| size(k, w)).sum();
        }
        self.tick += 1;
        let tick = self.tick;
        // (two threads may have shaped the same word)
        if let Some((old, _)) = self.words.get(&key) {
            self.bytes -= size(&key, old);
        }
        self.bytes += new;
        self.words.insert(key, (word, tick));
    }
}

/// Per source, as `extra`'s store of characters.
static STORES: LazyLock<Mutex<HashMap<u64, Store>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

impl Font {
    /// `word` shaped to stand beside this font's letters.
    fn word(&self, word: &str) -> Option<Arc<Word>> {
        if !self.fetches() {
            return None;
        }
        let (source, id) = extra::source()?;
        let key = (self.face_key(), word.to_string());
        {
            let mut stores = STORES.lock().ok()?;
            let store = stores.entry(id).or_default();
            store.tick += 1;
            let tick = store.tick;
            if let Some((kept, used)) = store.words.get_mut(&key) {
                *used = tick;
                return kept.clone();
            }
        }
        // (without holding the store, as `Font::extra`: the same word always comes back the same)
        let made = source.shape(&self.want(), word).and_then(|clusters| {
            let mut chars = word.chars();
            let mut out = Word::new();
            for c in clusters {
                let first = chars.next()?;
                chars.by_ref().take(c.chars.checked_sub(1)?).for_each(drop);
                out.push((c.chars, Arc::new(self.accept(c.fetched, first)?)));
            }
            // Every character stands in one cluster, or the word is refused.
            (out.iter().map(|(n, _)| n).sum::<usize>() == word.chars().count()).then(|| Arc::new(out))
        });
        STORES.lock().ok()?.entry(id).or_default().keep(key, made.clone());
        made
    }

    /// How many characters of `text` fit in `width` when it must be broken inside a word: whole
    /// clusters, so no mark is parted from its letter, at least one. `None`: nothing in `text` is
    /// shaped, and any character may end the line.
    pub fn fitting(&self, text: &str, width: i32) -> Option<usize> {
        if !any(text) {
            return None;
        }
        let chars: Vec<char> = text.chars().collect();
        let (mut w, mut ends) = (0, Vec::new());
        for u in self.units(text) {
            w += self.width_of(&u.pick);
            if w > width && !ends.is_empty() {
                break;
            }
            ends.push(u.at + u.chars);
        }
        // (a word cut short is shaped again: its last letter may be wider)
        while ends.len() > 1 && self.measure(&chars[..ends[ends.len() - 1]].iter().collect::<String>()) > width {
            ends.pop();
        }
        ends.pop()
    }

    /// The parts of `text` in the text's own order (`text` has a shaped letter: `any`).
    pub(super) fn units(&self, text: &str) -> Vec<Unit> {
        let chars: Vec<char> = text.chars().collect();
        let mut out = Vec::with_capacity(chars.len());
        let plain = |out: &mut Vec<Unit>, from: usize, to: usize| {
            let part: String = chars[from..to].iter().collect();
            let mut at = from;
            for (ch, n) in extra::groups(&part) {
                out.push(Unit { pick: self.pick(ch), at, chars: n });
                at += n;
            }
        };
        let mut done = 0;
        for (start, end) in words(&chars) {
            plain(&mut out, done, start);
            done = end;
            match self.word(&chars[start..end].iter().collect::<String>()) {
                Some(word) => {
                    let mut at = start;
                    for (n, glyph) in word.iter() {
                        out.push(Unit { pick: Pick::Extra(glyph.clone()), at, chars: *n });
                        at += n;
                    }
                }
                None => plain(&mut out, start, end),
            }
        }
        plain(&mut out, done, chars.len());
        out
    }

    /// The parts of `text` as they stand on the line, from the left (`text` has a shaped letter).
    pub(super) fn shown_units(&self, text: &str) -> Vec<Unit> {
        let units = self.units(text);
        let Some(order) = bidi::order(text) else { return units };
        let chars: Vec<char> = text.chars().collect();
        let mut starts: Vec<Option<Unit>> = Vec::new();
        starts.resize_with(chars.len(), || None);
        for u in units {
            let at = u.at;
            starts[at] = Some(u);
        }
        order
            .into_iter()
            .filter_map(|(i, mirrored)| {
                let mut u = starts[i].take()?;
                if mirrored && bidi::mirror(chars[i]) != chars[i] {
                    u.pick = self.pick(bidi::mirror(chars[i]));
                }
                Some(u)
            })
            .collect()
    }

    /// `elide` for text with shaped letters: whole clusters. A word cut short is shaped again where it
    /// is cut (its last letter takes its end form), so the shortened text is measured itself.
    pub(super) fn elide_shaped(&self, text: &str, max_w: i32, dots_w: i32) -> String {
        let chars: Vec<char> = text.chars().collect();
        let (mut w, mut ends) = (0, vec![0]);
        for u in self.units(text) {
            w += self.width_of(&u.pick);
            if w + dots_w > max_w {
                break;
            }
            ends.push(u.at + u.chars);
        }
        let cut = |end: usize| chars[..end].iter().collect::<String>() + "...";
        while ends.len() > 1 {
            let out = cut(ends[ends.len() - 1]);
            if self.measure(&out) <= max_w {
                return out;
            }
            ends.pop();
        }
        cut(0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::extra::{Cluster, Fetched, Smoothing, Source, Want, with_source};
    use super::super::{Glyph, ms_sans_serif, stored};
    use super::*;
    use crate::fb::Framebuffer;
    use crate::language::{Language, with_language};

    /// A stand-in for Windows: every letter a cluster, a mark joined to the letter before it; a cluster's
    /// ink is one column, at a height told by its letter, so the order on the line can be read off.
    struct Columns;

    fn mark(c: char) -> bool {
        matches!(c, '\u{064B}'..='\u{065F}' | '\u{093C}'..='\u{094D}' | '\u{0E31}' | '\u{0E34}'..='\u{0E3A}' | '\u{0E47}'..='\u{0E4E}')
    }

    fn row(c: char) -> i32 {
        c as i32 % 11
    }

    impl Source for Columns {
        fn fetch(&self, _: &Want, _: char) -> Option<Fetched> {
            None
        }
        fn shape(&self, want: &Want, word: &str) -> Option<Vec<Cluster>> {
            let mut out: Vec<Cluster> = Vec::new();
            for c in word.chars() {
                if mark(c) && let Some(last) = out.last_mut() {
                    last.chars += 1;
                    continue;
                }
                let ink = (0..want.height).map(|y| y == row(c)).collect();
                out.push(Cluster { chars: 1, fetched: Fetched { glyph: Glyph { ch: c, advance: 5, ink_x: 1, ink_w: 1, ink }, levels: Vec::new() } });
            }
            Some(out)
        }
    }

    fn with_columns<R>(f: impl FnOnce() -> R) -> R {
        with_source(Arc::new(Columns), f)
    }

    /// The clusters of `text` as they stand on the line, read off the drawn pixels.
    fn drawn(font: &Font, text: &str) -> Vec<i32> {
        let w = font.measure(text);
        let mut fb = Framebuffer::new(w, font.height, 0);
        assert_eq!(font.draw(&mut fb, 0, 0, text, 9), w, "drawn as wide as measured");
        (0..w / 5).map(|k| (0..font.height).find(|&y| fb.get(k * 5 + 1, y) == 9).unwrap_or(-1)).collect()
    }

    #[test]
    fn an_arabic_word_stands_from_right_to_left_in_whole_clusters() {
        with_columns(|| {
            let f = ms_sans_serif();
            let word = "كتاب";
            let mut rows: Vec<i32> = word.chars().map(row).collect();
            rows.reverse();
            assert_eq!(drawn(f, word), rows);
            // Two words of a name: the second stands left of the first.
            let mut two: Vec<i32> = "كتب".chars().map(row).collect();
            two.reverse();
            assert_eq!(drawn(f, "كتب"), two);
            // A vowel mark is no part of its own: one cluster, its width on the letter.
            assert_eq!(f.advances("كَت"), [5, 0, 5]);
            assert_eq!(f.measure("كَت"), 10);
            // Devanagari reads from left to right, its marks with their letters.
            assert_eq!(drawn(f, "नमत"), "नमत".chars().map(row).collect::<Vec<_>>());
            assert_eq!(f.advances("की"), [5, 0]);
        });
    }

    /// Names with Latin letters and numbers, as Windows lays them in a left-to-right line, and under
    /// the Hebrew interface from the right.
    #[test]
    fn mixed_names_keep_their_latin_letters_and_numbers_readable() {
        let order = |text: &str| -> String {
            let chars: Vec<char> = text.chars().collect();
            bidi::order(text).unwrap().into_iter().map(|(i, m)| if m { bidi::mirror(chars[i]) } else { chars[i] }).collect()
        };
        with_language(Language::En, || {
            assert_eq!(order("ملف RAR"), "فلم RAR");
            assert_eq!(order("صور 2024.zip"), "2024 روص.zip");
            assert_eq!(order("تقرير (نهائي).txt"), "(يئاهن) ريرقت.txt");
            // A date after Arabic letters: its parts stand from the right, each readable (W2, W4).
            assert_eq!(order("يوم 30-12-2024"), "2024-12-30 موي");
            assert_eq!(order("يوم 30/12"), "30/12 موي");
            // Arabic's own digits read from the left too.
            assert_eq!(order("ص ١٢٣"), "١٢٣ ص");
            assert!(bidi::order("a ١٢").is_none(), "no letter reads from the right: the text's own order");
        });
        with_language(Language::He, || assert_eq!(order("ملف RAR"), "RAR فلم"));
    }

    #[test]
    fn dots_replace_whole_clusters_and_the_result_fits() {
        with_columns(|| {
            let f = ms_sans_serif();
            let name = "كَتَبَ كَتَبَ كَتَبَ كَتَبَ";
            for max in 12..f.measure(name) {
                let cut = f.elide(name, max);
                assert!(cut.ends_with("...") && f.measure(&cut) <= max, "{max}: {cut:?}");
                let kept = &cut[..cut.len() - 3];
                assert!(name.starts_with(kept));
                assert!(!name[kept.len()..].starts_with(mark), "never between a letter and its mark");
            }
        });
    }

    /// A name without spaces too long for its line breaks between clusters, and a long one costs a few
    /// shapings a line, not one a letter.
    #[test]
    fn a_long_name_breaks_between_clusters() {
        with_columns(|| {
            let f = ms_sans_serif();
            let name = "กำลังที่นี่".repeat(12);
            assert_eq!(f.fitting("Program Files", 20), None);
            let label = crate::win31::desktop::label_lines(f, &name).0.into_iter().map(|l| l.0).collect();
            for lines in [crate::dialog::wrap(f, &name, 41), label] {
                assert_eq!(lines.concat(), name);
                assert!(lines.len() > 1 && lines.iter().all(|l| !l.starts_with(mark)), "{lines:?}");
            }
            assert!(crate::dialog::wrap(f, &name, 41).iter().all(|l| f.measure(l) <= 41));
            assert_eq!(f.fitting("กี", 1), Some(2), "always one cluster");
        });
    }

    #[test]
    fn without_a_font_every_letter_is_a_question_mark_as_before() {
        let f = ms_sans_serif();
        assert_eq!(f.measure("كتاب"), 4 * f.glyph('?').advance);
        // Notepad's cells are never filled with other letters.
        with_columns(|| assert_eq!(crate::notepad::fixedsys().measure("كتاب"), 4 * 8));
    }

    /// The look's own letters, Hebrew's among them, are never asked for and stand as ever.
    #[test]
    fn other_text_is_untouched() {
        struct Never;
        impl Source for Never {
            fn fetch(&self, _: &Want, ch: char) -> Option<Fetched> {
                panic!("asked for {ch}")
            }
            fn shape(&self, _: &Want, word: &str) -> Option<Vec<Cluster>> {
                panic!("asked to shape {word}")
            }
        }
        for (face, em) in [("MS Sans Serif", 11), ("Tahoma", 11)] {
            let f = stored(face, em, false).unwrap();
            for text in ["Program Files", "Документы", "Έγγραφα", "שלום - Google", "Größe 12%", "Œuvre"] {
                let draw = || {
                    let mut fb = Framebuffer::new(200, f.height, 0);
                    f.draw(&mut fb, 0, 0, text, 9);
                    fb.pixels
                };
                assert!(!any(text));
                assert!(with_source(Arc::new(Never), draw) == draw(), "{text}");
            }
        }
    }

    /// A title of any length costs a bounded number of shapings, and the store stays within its limit.
    #[test]
    fn a_huge_line_is_shaped_only_so_far() {
        struct Counts(std::sync::atomic::AtomicUsize);
        impl Source for Counts {
            fn fetch(&self, _: &Want, _: char) -> Option<Fetched> {
                None
            }
            fn shape(&self, want: &Want, word: &str) -> Option<Vec<Cluster>> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                assert!(word.chars().count() <= WORD);
                assert_eq!(want.smoothing, Smoothing::None);
                None
            }
        }
        let src = Arc::new(Counts(Default::default()));
        with_source(src.clone(), || {
            let long = "ا".repeat(100_000);
            ms_sans_serif().measure(&long);
            ms_sans_serif().elide(&long, 100);
        });
        assert!(src.0.load(std::sync::atomic::Ordering::SeqCst) <= LINE.div_ceil(WORD) + 1);
        with_columns(|| {
            for k in 0..WORDS as u32 + 500 {
                let word: String = [k % 18, k / 18 % 18, k / 324 % 18, k / 5832].iter().map(|&d| char::from_u32(0x0628 + d).unwrap()).collect();
                ms_sans_serif().measure(&word);
            }
        });
        let stores = STORES.lock().unwrap();
        assert!(stores.values().all(|s| s.words.len() <= WORDS && s.bytes <= BYTES));
        assert!(stores.values().all(|s| s.bytes == s.words.iter().map(|(k, (w, _))| size(k, w)).sum::<usize>()));
        // Large pictures reach the limit in bytes first.
        let big = Arc::new(vec![(1, Arc::new(Extra { glyph: Glyph { ch: 'ا', advance: 1, ink_x: 0, ink_w: 1, ink: vec![true; 100_000] }, levels: Vec::new(), gray: Vec::new() }))]);
        let mut store = Store::default();
        for k in 0..1_000 {
            store.keep((k, String::new()), Some(big.clone()));
            assert!(store.bytes <= BYTES && store.words.contains_key(&(k, String::new())));
        }
    }
}
