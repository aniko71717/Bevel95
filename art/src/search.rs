//! Windows XP Search Companion, at 96 DPI. The panel icons, the speech tail, the progress
//! bar and the results watermark are cuts from the XP PC. The location icons are
//! 16-pixel resources of shell32.dll. The results icons are group 24000 of srchui.dll.
//! Stills store straight RGBA. Rover's poses from srchasst/chars/rover.acs keep the
//! original one-byte indices and share a single RGBA palette (transparent index 10).
//! Frames are stored one after the other, rows from top to bottom.

use crate::{Art, Depth, Entry, Look};

const fn xp(what: &'static str, bytes: &'static [u8]) -> Entry {
    Entry { what, looks: &[Look::WinXp], depth: Depth::TrueColor, art: Art::Bytes(bytes) }
}

#[rustfmt::skip]
pub(crate) const ENTRIES: &[Entry] = &[
    xp("search/dropmarker-up", include_bytes!("../assets/search/dropmarker-up.rgba")),
    xp("search/dropmarker", include_bytes!("../assets/search/dropmarker.rgba")),
    xp("search/go-small", include_bytes!("../assets/search/go-small.rgba")),
    xp("search/harddrive", include_bytes!("../assets/search/harddrive.rgba")),
    xp("search/help", include_bytes!("../assets/search/help.rgba")),
    xp("search/internetsearch", include_bytes!("../assets/search/internetsearch.rgba")),
    xp("search/magnifier", include_bytes!("../assets/search/magnifier.rgba")),
    xp("search/mycomputer", include_bytes!("../assets/search/mycomputer.rgba")),
    xp("search/mydocuments", include_bytes!("../assets/search/mydocuments.rgba")),
    xp("search/mymusic", include_bytes!("../assets/search/mymusic.rgba")),
    xp("search/mypictures", include_bytes!("../assets/search/mypictures.rgba")),
    xp("search/desktop", include_bytes!("../assets/search/desktop.rgba")),
    xp("search/newsearch", include_bytes!("../assets/search/newsearch.rgba")),
    xp("search/preferences", include_bytes!("../assets/search/preferences.rgba")),
    xp("search/progress-steps", include_bytes!("../assets/search/progress-steps.rgba")),
    xp("search/progress", include_bytes!("../assets/search/progress.rgba")),
    xp("search/rover-arrive", include_bytes!("../assets/search/rover-arrive.idx")),
    xp("search/rover-greet", include_bytes!("../assets/search/rover-greet.idx")),
    xp("search/rover-hide", include_bytes!("../assets/search/rover-hide.idx")),
    xp("search/rover-idle", include_bytes!("../assets/search/rover-idle.idx")),
    xp("search/rover-palette", include_bytes!("../assets/search/rover-palette.rgba")),
    xp("search/rover-searching", include_bytes!("../assets/search/rover-searching.idx")),
    xp("search/rover-start-search", include_bytes!("../assets/search/rover-start-search.idx")),
    xp("search/rover-stop-search", include_bytes!("../assets/search/rover-stop-search.idx")),
    xp("search/rover-trick1", include_bytes!("../assets/search/rover-trick1.idx")),
    xp("search/rover-trick2", include_bytes!("../assets/search/rover-trick2.idx")),
    xp("search/rover-trick3", include_bytes!("../assets/search/rover-trick3.idx")),
    xp("search/rover-trick4", include_bytes!("../assets/search/rover-trick4.idx")),
    xp("search/rover-trick5", include_bytes!("../assets/search/rover-trick5.idx")),
    xp("search/rover-trick6", include_bytes!("../assets/search/rover-trick6.idx")),
    xp("search/rover-trick7", include_bytes!("../assets/search/rover-trick7.idx")),
    xp("search/searchresults16", include_bytes!("../assets/search/searchresults16.rgba")),
    xp("search/searchresults32", include_bytes!("../assets/search/searchresults32.rgba")),
    xp("search/speech", include_bytes!("../assets/search/speech.rgba")),
    xp("search/turnoff", include_bytes!("../assets/search/turnoff.rgba")),
];
