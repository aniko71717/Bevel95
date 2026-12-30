//! Every surface of the 95, 98 and 2000 looks in a colour scheme nobody would choose, each item its own
//! made-up colour (GitHub issue 116: a dark scheme showed icons in boxes of the old button colour and
//! white letters on white). The golden scenes are drawn twice, in the look's own colours and in the odd
//! scheme, and compared:
//!
//! 1. a run of pixels that kept a system colour of the look (its face, white, black, ...) stands where a
//!    scheme colour belongs, unless `OWN` names why it is the picture's own;
//! 2. letters stand on the ground of their own pair (Window Text on Window, never the 3D Objects' text).
//!
//! `cargo test -p bevel-core --test golden odd_scheme`; the pictures, to look at:
//! `cargo test -p bevel-core --test golden -- --ignored write_odd_scheme_pictures`

use bevel_core::appearance::Palette;
use bevel_core::fb::Framebuffer;
use bevel_core::theme::{Era, Theme, WIN95, WIN98, WIN2000};

use super::{Scene, classic_scenes};

mod surfaces;

/// The odd scheme in settings.txt's order (`appearance::Role`), each colour used once.
const ODD: &str = "2a6f4f,35353b,f7e9a1,4c4c55,8a8a99,1e1e23,0b0b0d,7a1f5c,a14c86,ffd7ee,3f4a5a,5f6e82,b9c7da,102a43,9be7c4,4a2e19,\
                   ffc48a,8c5a00,fff3c9,264d1a,d8ffb3";
const FACE: u32 = 0x35353b;
const TEXT: u32 = 0xf7e9a1;
const WINDOW: u32 = 0x102a43;
const WINDOW_TEXT: u32 = 0x9be7c4;
const MENU: u32 = 0x4a2e19;
const MENU_TEXT: u32 = 0xffc48a;

fn themes() -> [Theme; 3] {
    let odd = Palette::parse(ODD).expect("the odd scheme");
    [odd.theme(&WIN95), odd.theme(&WIN98), odd.theme(&WIN2000)]
}

/// Each scene in the look's own colours and in the odd scheme.
fn pairs() -> Vec<(Scene, Scene)> {
    let [a, b, c] = themes();
    let all = |w95: &Theme, w98: &Theme, w2000: &Theme| {
        let mut scenes = classic_scenes(w95, w98, w2000);
        for theme in [w95, w98, w2000] {
            scenes.extend(surfaces::of(theme, theme.era));
        }
        scenes
    };
    let (own, odd) = (all(&WIN95, &WIN98, &WIN2000), all(&a, &b, &c));
    assert_eq!(own.len(), odd.len());
    own.into_iter().zip(odd).collect()
}

fn era_of(name: &str) -> Era {
    if name.starts_with("win95") {
        Era::Win95
    } else if name.starts_with("win98") {
        Era::Win98
    } else {
        Era::Win2000
    }
}

/// The pixels of `odd` that kept a system colour of the look, as runs along a row: (x, y, width, colour).
fn kept_runs(era: Era, own: &Framebuffer, odd: &Framebuffer, least: i32) -> Vec<(i32, i32, i32, u32)> {
    let c = bevel_core::theme::theme(era).colors;
    // (not the desktop's: many scenes stand on a plain scenery of that colour, their own)
    let system = [c.face, c.light, c.highlight, c.shadow, c.dark_shadow, c.text, c.menu_highlight, c.tip_face].map(|v| v & 0xFF_FFFF);
    let mut out = Vec::new();
    for y in 0..odd.height {
        let mut x = 0;
        while x < odd.width {
            let v = odd.get(x, y) & 0xFF_FFFF;
            let from = x;
            while x < odd.width && odd.get(x, y) & 0xFF_FFFF == v && own.get(x, y) & 0xFF_FFFF == v {
                x += 1;
            }
            if x - from >= least && system.contains(&v) {
                out.push((from, y, x - from, v));
            }
            x = x.max(from + 1);
        }
    }
    out
}

/// Whether the pixel is part of a straight line longer than any letter's stroke: an open list's frame,
/// which has the colour of the list's text and stands on the window under it.
fn a_line(fb: &Framebuffer, x: i32, y: i32) -> bool {
    let v = fb.get(x, y);
    let reach = |dx: i32, dy: i32| {
        (1..24).take_while(|k| (0..fb.width).contains(&(x + k * dx)) && (0..fb.height).contains(&(y + k * dy)) && fb.get(x + k * dx, y + k * dy) == v).count()
    };
    reach(0, 1) + reach(0, -1) >= 20 || reach(1, 0) + reach(-1, 0) >= 20
}

/// Letters of one pair standing on another's ground: (what, x, y) of each letter pixel with such a
/// ground on both sides of its stroke's row.
fn wrong_pairs(odd: &Framebuffer) -> Vec<(&'static str, i32, i32)> {
    let wrong = |ink: u32, ground: u32| match (ink, ground) {
        (TEXT, WINDOW) => Some("3D Objects' text on Window"),
        (TEXT, MENU) => Some("3D Objects' text on Menu"),
        (WINDOW_TEXT, FACE) => Some("Window Text on 3D Objects"),
        (WINDOW_TEXT, MENU) => Some("Window Text on Menu"),
        (MENU_TEXT, FACE) => Some("Menu Text on 3D Objects"),
        (MENU_TEXT, WINDOW) => Some("Menu Text on Window"),
        _ => None,
    };
    let mut out = Vec::new();
    for y in 0..odd.height {
        for x in 1..odd.width - 1 {
            let at = |x: i32| odd.get(x, y) & 0xFF_FFFF;
            if at(x - 1) != at(x)
                && let Some(what) = wrong(at(x), at(x - 1))
                && !a_line(odd, x, y)
            {
                out.push((what, x, y));
            }
        }
    }
    out
}

/// What keeps its own colours over more than an icon's width: the scenes (by a part of their name) and
/// why. Everything else may keep only small pictures' pixels, counted in `left.txt`.
const OWN: &[(&str, &str)] = &[
    ("-solitaire", "the cards and their backs (CARDS.DLL's pictures)"),
    ("-hearts-", "the cards, on the game's own green table"),
    ("-minefield", "the game's own bitmaps and the light grey board it painted under them in every scheme"),
    ("-paint", "the person's picture on its white canvas"),
    ("-browser", "the web page, which has colours of its own"),
    ("-help-contents", "the Help page: white paper and black letters of its own style sheet"),
    ("-help-index", "the Help page, the same"),
    ("-help-search", "the Help page, the same"),
    ("-calculator-about", "Windows 2000's banner, one picture"),
    ("-properties", "Taskbar Properties' preview, one bitmap of Windows'"),
    ("-display-appearance", "the preview of the scheme chosen in it, here Windows Standard"),
    ("-display-", "the monitor's picture"),
    ("-desktop-wallpaper-", "the wallpaper"),
    ("-desktop-pattern", "the pattern"),
    ("-mouse-buttons", "the mouse's picture"),
    ("-mail-compose", "the dark grey column of white labels, the header's own"),
    ("-mail-read", "the same column"),
    ("-tray-tooltip", "a tooltip's black edge (the window frame's colour, which no scheme here sets)"),
];

/// Letters on another pair's ground that are right as they are: (scene, why).
const OWN_PAIRS: &[(&str, &str)] = &[
    ("-help-contents", "the focus dots around the chosen row, not letters"),
    ("-folder-web-drive", "the pie chart's outline against its used part"),
    ("-bevel95-settings-programs-", "a half-ticked box: its frame belongs to the list, its inside is grey"),
];

/// The widest a small picture's run is (an icon of 32 and the IE logo's 38).
const ICON: i32 = 38;

/// The pixels of small pictures' own that each scene keeps, `name count` a line.
const LEFT: &str = include_str!("left.txt");

fn left_in(own: &Scene, odd: &Scene) -> (i32, i32) {
    let runs = kept_runs(era_of(&odd.name), &own.image, &odd.image, 6);
    (runs.iter().map(|r| r.2).sum(), runs.iter().map(|r| r.2).max().unwrap_or(0))
}

/// No surface keeps a system colour of its look in another scheme, and all letters stand on the ground
/// of their own pair.
#[test]
fn every_surface_follows_an_odd_scheme() {
    let known: std::collections::HashMap<&str, i32> = LEFT.lines().filter_map(|l| l.split_once(' ')).map(|(n, v)| (n, v.parse().unwrap())).collect();
    let mut wrong = Vec::new();
    for (own, odd) in pairs() {
        let name = odd.name.as_str();
        let (pixels, widest) = left_in(&own, &odd);
        if widest > ICON && !OWN.iter().any(|(part, _)| name.contains(part)) {
            wrong.push(format!("{name}: a run of {widest} pixels keeps a standard colour"));
        }
        let allowed = known.get(name).copied().unwrap_or(0);
        if pixels > allowed {
            wrong.push(format!("{name}: {pixels} pixels keep a standard colour, {allowed} are its pictures' own"));
        }
        if let Some((what, x, y)) = wrong_pairs(&odd.image).first()
            && !OWN_PAIRS.iter().any(|(part, _)| name.contains(part))
        {
            wrong.push(format!("{name}: {what} at ({x}, {y})"));
        }
    }
    assert!(wrong.is_empty(), "look at the pictures (see this file's top):\n{}", wrong.join("\n"));
}

/// `left.txt` again, once `write_odd_scheme_pictures` was looked at and only pictures' pixels are left.
#[test]
#[ignore = "rewrites core/tests/odd_scheme/left.txt; run it on request"]
fn write_odd_scheme_counts() {
    let mut lines: Vec<String> =
        pairs().iter().map(|(own, odd)| (left_in(own, odd).0, &odd.name)).filter(|(n, _)| *n > 0).map(|(n, name)| format!("{name} {n}")).collect();
    lines.sort();
    let to = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/odd_scheme/left.txt");
    std::fs::write(to, lines.join("\n") + "\n").unwrap();
}

/// The pictures of `pairs` and a list of what is left in them.
#[test]
#[ignore = "writes private/probes/issues-20261230/odd; run it on request"]
fn write_odd_scheme_pictures() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../private/probes/issues-20261230/odd");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut list = Vec::new();
    for (own, odd) in pairs() {
        let runs = kept_runs(era_of(&odd.name), &own.image, &odd.image, 6);
        let wrong = wrong_pairs(&odd.image);
        let pixels: i32 = runs.iter().map(|r| r.2).sum();
        super::write_png(&dir.join(format!("{}.png", odd.name)), &odd.image);
        if pixels == 0 && wrong.is_empty() {
            continue;
        }
        let mut colours: std::collections::BTreeMap<u32, i32> = Default::default();
        runs.iter().for_each(|r| *colours.entry(r.3).or_default() += r.2);
        let mut words: std::collections::BTreeMap<&str, usize> = Default::default();
        wrong.iter().for_each(|w| *words.entry(w.0).or_default() += 1);
        let colours: Vec<String> = colours.iter().map(|(c, n)| format!("{c:06x} {n}")).collect();
        let at = runs.iter().max_by_key(|r| r.2).map(|r| (r.0, r.1, r.2));
        list.push(format!("{pixels:7} {} | {} | longest {at:?} | {words:?} {:?}", odd.name, colours.join(", "), wrong.first().map(|w| (w.1, w.2))));
    }
    list.sort();
    list.reverse();
    std::fs::write(dir.join("list.txt"), list.join("\n")).unwrap();
}
