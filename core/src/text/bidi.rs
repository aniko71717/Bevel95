//! Visual order at the point of painting. The Hebrew interface uses unpointed
//! letters with Latin names, Western digits and punctuation; names of files and
//! windows bring Arabic and the other right-to-left scripts, with Arabic's own
//! digits (GitHub issue 114). This is that
//! subset of UAX #9, one paragraph per line, no embeddings or isolates: right to
//! left under the Hebrew interface, left to right under every other language (a
//! Hebrew window title or file name in an English interface). Keep the input,
//! line breaks, access key and saved names logical.

use std::borrow::Cow;

use Direction::*;

thread_local! {
    static INPUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The editors still use logical advances for clicks, selection and deletion.
/// Keep their ink in that same order until they have bidirectional caret stops.
pub(crate) fn input() -> impl Drop {
    struct Previous(bool);
    impl Drop for Previous {
        fn drop(&mut self) {
            INPUT.set(self.0);
        }
    }
    Previous(INPUT.replace(true))
}

pub(crate) fn in_input() -> bool {
    INPUT.get()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Left,
    Right,
    Digit,
    Neutral,
}

#[derive(Clone, Copy)]
struct Letter {
    ch: char,
    logical: usize,
    dir: Direction,
}

/// Whether a letter in `text` reads from right to left.
pub(super) fn reads_right(text: &str) -> bool {
    // Hebrew's letters start with D7 in UTF-8, every other one's with a higher byte. No
    // allocations for other lines.
    text.bytes().any(|b| b >= 0xd7) && text.chars().any(|c| direction(c) == Right && c != '\u{200f}')
}

/// Arabic's letters and the scripts written like it: European digits after them are laid as Arabic's
/// own are (W2).
fn arabic(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{07bf}' | '\u{0860}'..='\u{08ff}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}') && direction(c) == Right
}

/// Arabic's own digits and their separators (UAX #9's AN); Persian's digits count as European ones.
fn arabic_digit(c: char) -> bool {
    matches!(c, '\u{0660}'..='\u{0669}' | '\u{066b}' | '\u{066c}')
}

fn direction(ch: char) -> Direction {
    match ch {
        '0'..='9' | '\u{06f0}'..='\u{06f9}' => Digit,
        c if arabic_digit(c) => Digit,
        // (Hebrew's points and Arabic's vowel marks stand with their letter)
        '\u{060c}' | '\u{066a}' => Neutral,
        '\u{0591}'..='\u{08ff}' | '\u{200f}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' => Right,
        '\u{200e}' => Left,
        // The marks of the Indic scripts and Thai stand with their letters too.
        c if c.is_alphabetic() || super::shaped::letter(c) => Left,
        _ => Neutral,
    }
}

pub(crate) fn visual(text: &str) -> Cow<'_, str> {
    arrange(text, None).0
}

/// Move the underline with the particular occurrence marked by '&'.
pub(crate) fn arrange(text: &str, key: Option<usize>) -> (Cow<'_, str>, Option<usize>) {
    let Some(order) = order(text) else {
        return (Cow::Borrowed(text), key);
    };
    let chars: Vec<char> = text.chars().collect();
    let visual_key = key.and_then(|k| order.iter().position(|&(i, _)| i == k));
    let out = order.into_iter().map(|(i, mirrored)| if mirrored { mirror(chars[i]) } else { chars[i] }).collect();
    (Cow::Owned(out), visual_key)
}

/// The characters of `text` as they stand on the line, from the left: each one's place in `text`, and
/// whether it is mirrored (a bracket among right-to-left letters). `None`: the text's own order.
pub(super) fn order(text: &str) -> Option<Vec<(usize, bool)>> {
    if !reads_right(text) || in_input() {
        return None;
    }
    let mut line: Vec<_> = text.chars().enumerate().map(|(logical, ch)| Letter { ch, logical, dir: direction(ch) }).collect();
    // A Hebrew line in an interface of another language (a window title, a file name) reads in a
    // left-to-right paragraph, as Windows draws it there; only the Hebrew interface is right to left.
    let rtl = crate::language::current() == crate::language::Language::He;
    numbers(&mut line, !rtl);
    brackets(&mut line, if rtl { Right } else { Left });
    if !rtl {
        return Some(left_to_right(line));
    }

    // N1/N2. Only neutrals between two Ls become L. Remaining numbers
    // behave as R here even though their digits read from left to right.
    let mut after_left = false;
    let mut start = 0;
    for i in 0..line.len() {
        let dir = line[i].dir;
        if dir != Neutral {
            if after_left && dir == Left {
                for c in &mut line[start..i] {
                    c.dir = Left;
                }
            }
            start = i + 1;
            after_left = dir == Left;
        }
    }

    // I2, L2 and L4. Level 2 for Latin letters and numbers, 1 for the
    // rest. Reverse the level 2 runs, then the entire line.
    for run in line.split_mut(|c| !matches!(c.dir, Left | Digit)) {
        run.reverse();
    }
    Some(line.into_iter().rev().map(|c| (c.logical, !matches!(c.dir, Left | Digit))).collect())
}

// W4–W7. A time, grouped count or percentage reads as one number.
// Numbers after a Latin word are part of its run, as in Windows 7.
// `start_left`: the paragraph is left to right, so digits before any strong letter are Latin (W7).
fn numbers(line: &mut [Letter], start_left: bool) {
    // W2: European digits after an Arabic letter are Arabic digits: '+' and '-' (W4) and a percent
    // sign (W5) do not join them.
    let mut after_arabic = false;
    let european: Vec<bool> = line
        .iter()
        .map(|c| {
            match c.dir {
                Left => after_arabic = false,
                Right => after_arabic = arabic(c.ch),
                _ => {}
            }
            // (Persian's digits stay European there, as Windows has them)
            c.dir == Digit && !arabic_digit(c.ch) && (!after_arabic || !c.ch.is_ascii())
        })
        .collect();
    let digit: Vec<bool> = line.iter().map(|c| c.dir == Digit).collect();
    for i in 1..line.len().saturating_sub(1) {
        let joins = match line[i].ch {
            '+' | '-' => european[i - 1] && european[i + 1],
            ',' | '.' | '/' | ':' | '\u{a0}' | '\u{060c}' => digit[i - 1] && digit[i + 1] && european[i - 1] == european[i + 1],
            _ => false,
        };
        if joins {
            line[i].dir = Digit;
        }
    }
    let mut left = start_left;
    let mut i = 0;
    while i < line.len() {
        if matches!(line[i].ch, '%' | '#' | '$' | '\u{066a}') {
            let start = i;
            while i < line.len() && matches!(line[i].ch, '%' | '#' | '$' | '\u{066a}') {
                i += 1;
            }
            if (start > 0 && european[start - 1]) || (i < line.len() && european[i]) {
                for c in &mut line[start..i] {
                    c.dir = if left { Left } else { Digit };
                }
            }
        } else {
            match line[i].dir {
                Left => left = true,
                Right => left = false,
                // (Arabic's own digits too: not UAX #9's W7, but what Windows does)
                Digit if left => line[i].dir = Left,
                _ => {}
            }
            i += 1;
        }
    }
}

pub(super) fn mirror(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        _ => c,
    }
}

// N0. A paired bracket around text of the paragraph's direction (`embedding`; a number counts as
// Hebrew) takes that direction. Around only the other direction's text it follows the preceding
// strong character. Work outside in.
fn brackets(line: &mut [Letter], embedding: Direction) {
    let is = |c: &Letter, d: Direction| if d == Right { matches!(c.dir, Right | Digit) } else { c.dir == d };
    let other = if embedding == Right { Left } else { Right };
    let mut stack = Vec::new();
    let mut pairs = Vec::new();
    for (i, c) in line.iter().enumerate() {
        match c.ch {
            '(' | '[' | '{' => {
                if stack.len() == 63 {
                    return;
                }
                stack.push((i, c.ch));
            }
            ')' | ']' | '}' => {
                if let Some(k) = stack.iter().rposition(|&(_, open)| open == mirror(c.ch)) {
                    pairs.push((stack[k].0, i));
                    stack.truncate(k);
                }
            }
            _ => {}
        }
    }
    pairs.sort_unstable();
    for (a, b) in pairs {
        let content = &line[a + 1..b];
        let dir = if content.iter().any(|c| is(c, embedding)) {
            embedding
        } else if content.iter().any(|c| is(c, other)) {
            let before = line[..a].iter().rev().find(|c| c.dir != Neutral);
            if before.is_some_and(|c| is(c, other)) { other } else { embedding }
        } else {
            continue;
        };
        line[a].dir = dir;
        line[b].dir = dir;
    }
}

/// N1/N2, the levels and L2 of a left-to-right paragraph: neutrals between two Hebrew letters or
/// numbers read right to left, every other neutral left to right; Hebrew is level 1, a number after
/// Hebrew level 2, Latin level 0. Runs of level 2 and above are reversed, then runs of 1 and above.
fn left_to_right(mut line: Vec<Letter>) -> Vec<(usize, bool)> {
    let strong = |d: Direction| match d {
        Left => Some(Left),
        Right | Digit => Some(Right),
        Neutral => None,
    };
    let mut i = 0;
    while i < line.len() {
        if line[i].dir != Neutral {
            i += 1;
            continue;
        }
        let start = i;
        while i < line.len() && line[i].dir == Neutral {
            i += 1;
        }
        let before = line[..start].iter().rev().find_map(|c| strong(c.dir)).unwrap_or(Left);
        let after = line[i..].iter().find_map(|c| strong(c.dir)).unwrap_or(Left);
        let dir = if before == after { before } else { Left };
        for c in &mut line[start..i] {
            c.dir = dir;
        }
    }
    let level = |c: &Letter| match c.dir {
        Left | Neutral => 0,
        Right => 1,
        Digit => 2,
    };
    for lowest in [2, 1] {
        let mut i = 0;
        while i < line.len() {
            if level(&line[i]) < lowest {
                i += 1;
                continue;
            }
            let start = i;
            while i < line.len() && level(&line[i]) >= lowest {
                i += 1;
            }
            line[start..i].reverse();
        }
    }
    line.into_iter().map(|c| (c.logical, c.dir == Right)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Outside the Hebrew interface a line with Hebrew in it (a window title, a file name) is a
    /// left-to-right paragraph, as Windows draws it in an English, Russian, ... interface.
    #[test]
    fn hebrew_inside_another_language_reads_in_a_left_to_right_line() {
        use crate::language::{Language, with_language};
        for lang in [Language::En, Language::Ru, Language::Sv] {
            with_language(lang, || {
                for (text, shown) in [
                    ("שלום - Google Chrome", "םולש - Google Chrome"),
                    ("Report אבג.txt", "Report גבא.txt"),
                    ("אבג 12 דה", "הד 12 גבא"),
                    ("אבג (דה) x", "(הד) גבא x"),
                    ("12 אבג", "12 גבא"),
                    ("אבג", "גבא"),
                ] {
                    assert_eq!(visual(text), shown, "{text}");
                }
                let (plain, key) = crate::text::split_access_key("&אב C");
                let (shown, k) = arrange(&plain, key);
                assert_eq!(shown, "בא C");
                assert_eq!(k, Some(1), "the underline stays on alef");
            });
        }
        // The Hebrew interface keeps its right-to-left line.
        with_language(Language::He, || assert_eq!(visual("שלום - Google Chrome"), "Google Chrome - םולש"));
    }

    #[test]
    fn hebrew_visual_order_matches_the_windows_icu_runs() {
        crate::language::with_language(crate::language::Language::He, hebrew_runs);
    }

    fn hebrew_runs() {
        for (text, shown) in [
            ("התחל", "לחתה"),
            ("כיבוי...", "...יוביכ"),
            ("יציאה מ-Windows...", "...Windows-מ האיצי"),
            ("בקשה [1:2] עם (99%)", "(99%) םע [1:2] השקב"),
            ("תמיכה ב-Bevel95...", "...Bevel95-ב הכימת"),
            ("מחובר אל Wi-Fi (HomeNet)", "Wi-Fi (HomeNet) לא רבוחמ"),
            ("(ריק)", "(קיר)"),
            ("גרסה Ctrl+Alt+Del", "Ctrl+Alt+Del הסרג"),
            ("הפעל את Microsoft Windows 7?", "?Microsoft Windows 7 תא לעפה"),
            ("3:14 דקות (16%)", "(16%) תוקד 3:14"),
            ("מהירות: \u{200e}1.2 Gbps", "\u{200e}1.2 Gbps :תוריהמ"),
            ("מצב MS-DOS", "MS-DOS בצמ"),
        ] {
            assert_eq!(visual(text), shown, "{text}");
        }
        assert!(matches!(visual("Windows Update..."), Cow::Borrowed(_)));
    }

    #[test]
    fn the_underline_follows_the_marked_occurrence() {
        crate::language::with_language(crate::language::Language::He, underline_follows);
    }

    fn underline_follows() {
        let (plain, key) = crate::text::split_access_key("אב&א A&&B...");
        let (shown, k) = arrange(&plain, key);
        assert_eq!(shown, "...A&B אבא");
        assert_eq!(k, Some(7));
        assert!(crate::text::matches_access_key("אב&א A&&B...", 'א'));
        for label in crate::language::phrases(crate::language::Language::He) {
            let (plain, key) = crate::text::split_access_key(label);
            let (shown, k) = arrange(&plain, key);
            assert_eq!(plain.chars().count(), shown.chars().count());
            assert_eq!(key.and_then(|i| plain.chars().nth(i)), k.and_then(|i| shown.chars().nth(i)), "{label}");
        }
    }
}
