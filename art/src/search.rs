//! XP's Search Companion: its pictures and Rover's clips, in bevel-art's `.rgba` layout: no header,
//! rows top to bottom, 4 bytes a pixel (R, G, B, straight A). A clip's frames follow one another.
//! Width, height, frame count and frame time are named where the core looks a picture up
//! (`core::folder::companion::art`), which checks each file's length while it is built.
//!
//! Where they come from. The pictures were supplied by the contributor as PNG and WebM files for a
//! userChrome script and converted pixel for pixel; no file below was cut from an XP PC here, so
//! each Windows source named is PROVISIONAL until checked against XP SP3's own files at 100%:
//!
//! - `rover-*`: the Search Companion's dog, `%windir%\srchasst\chars\rover.acs`.
//! - `balloon`, `speech`, `turnoff`, `preferences`, `newsearch`, `index`, `learn`, `help`, `spinner`,
//!   `scrolldown*`, `dropmarker*`, `go-small`, `search-next*`, `search-panel-*`: the Search
//!   Companion's own interface, `%windir%\srchasst` or `shell32.dll`; the file and resource are
//!   not known.
//! - `mycomputer`, `mydocuments`, `mymusic`, `mypictures`, `myvideos`, `hardrive`, `searchfile`,
//!   `searchcomputer`, `internetsearch`: shell icons, `shell32.dll` (`mycomputer` may be
//!   `explorer.exe`'s); the resource numbers are not known.
//! - `searchresults16`, `searchresults32`: from an `.ico` the contributor supplied; its Windows
//!   file is not known.
//! - `magnifier`: from a picture the contributor supplied, white made see-through; its Windows file
//!   is not known.

use crate::{Art, Depth, Entry, Look};

const fn xp(what: &'static str, bytes: &'static [u8]) -> Entry {
    Entry { what, looks: &[Look::WinXp], depth: Depth::TrueColor, art: Art::Bytes(bytes) }
}

#[rustfmt::skip]
pub(crate) const ENTRIES: &[Entry] = &[
    xp("search/balloon", include_bytes!("../assets/search/balloon.rgba")),
    xp("search/dropmarker", include_bytes!("../assets/search/dropmarker.rgba")),
    xp("search/dropmarker-up", include_bytes!("../assets/search/dropmarker-up.rgba")),
    xp("search/go-small", include_bytes!("../assets/search/go-small.rgba")),
    xp("search/hardrive", include_bytes!("../assets/search/hardrive.rgba")),
    xp("search/help", include_bytes!("../assets/search/help.rgba")),
    xp("search/index", include_bytes!("../assets/search/index.rgba")),
    xp("search/internetsearch", include_bytes!("../assets/search/internetsearch.rgba")),
    xp("search/learn", include_bytes!("../assets/search/learn.rgba")),
    xp("search/magnifier", include_bytes!("../assets/search/magnifier.rgba")),
    xp("search/mycomputer", include_bytes!("../assets/search/mycomputer.rgba")),
    xp("search/mydocuments", include_bytes!("../assets/search/mydocuments.rgba")),
    xp("search/mymusic", include_bytes!("../assets/search/mymusic.rgba")),
    xp("search/mypictures", include_bytes!("../assets/search/mypictures.rgba")),
    xp("search/myvideos", include_bytes!("../assets/search/myvideos.rgba")),
    xp("search/newsearch", include_bytes!("../assets/search/newsearch.rgba")),
    xp("search/preferences", include_bytes!("../assets/search/preferences.rgba")),
    xp("search/rover-arrive", include_bytes!("../assets/search/rover-arrive.rgba")),
    xp("search/rover-greet", include_bytes!("../assets/search/rover-greet.rgba")),
    xp("search/rover-hide", include_bytes!("../assets/search/rover-hide.rgba")),
    xp("search/rover-idle", include_bytes!("../assets/search/rover-idle.rgba")),
    xp("search/rover-searching", include_bytes!("../assets/search/rover-searching.rgba")),
    xp("search/rover-start-search", include_bytes!("../assets/search/rover-start-search.rgba")),
    xp("search/rover-stop-search", include_bytes!("../assets/search/rover-stop-search.rgba")),
    xp("search/rover-trick1", include_bytes!("../assets/search/rover-trick1.rgba")),
    xp("search/rover-trick2", include_bytes!("../assets/search/rover-trick2.rgba")),
    xp("search/rover-trick3", include_bytes!("../assets/search/rover-trick3.rgba")),
    xp("search/rover-trick4", include_bytes!("../assets/search/rover-trick4.rgba")),
    xp("search/rover-trick5", include_bytes!("../assets/search/rover-trick5.rgba")),
    xp("search/rover-trick6", include_bytes!("../assets/search/rover-trick6.rgba")),
    xp("search/rover-trick7", include_bytes!("../assets/search/rover-trick7.rgba")),
    xp("search/scrolldown", include_bytes!("../assets/search/scrolldown.rgba")),
    xp("search/scrolldownhover", include_bytes!("../assets/search/scrolldownhover.rgba")),
    xp("search/search-next", include_bytes!("../assets/search/search-next.rgba")),
    xp("search/search-next-inactive", include_bytes!("../assets/search/search-next-inactive.rgba")),
    xp("search/search-next-unavailable", include_bytes!("../assets/search/search-next-unavailable.rgba")),
    xp("search/search-panel-hover", include_bytes!("../assets/search/search-panel-hover.rgba")),
    xp("search/search-panel-inactive", include_bytes!("../assets/search/search-panel-inactive.rgba")),
    xp("search/searchcomputer", include_bytes!("../assets/search/searchcomputer.rgba")),
    xp("search/searchfile", include_bytes!("../assets/search/searchfile.rgba")),
    xp("search/searchresults16", include_bytes!("../assets/search/searchresults16.rgba")),
    xp("search/searchresults32", include_bytes!("../assets/search/searchresults32.rgba")),
    xp("search/speech", include_bytes!("../assets/search/speech.rgba")),
    xp("search/spinner", include_bytes!("../assets/search/spinner.rgba")),
    xp("search/turnoff", include_bytes!("../assets/search/turnoff.rgba")),
];
