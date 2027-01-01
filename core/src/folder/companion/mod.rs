//! The XP Search Companion. The host supplies the places, starts the worker and opens
//! results. Layout, input and polling are independent of the window and never read a drive.

pub mod art;
pub mod engine;
mod paint;
mod results;

/// The 16 and 32 pixel icons of XP's "Search Results".
pub(crate) fn results_icons() -> (crate::fb::Icon, crate::fb::Icon) {
    (art::get(art::Id::Results16).icon(), art::get(art::Id::Results32).icon())
}
#[cfg(test)]
mod tests;
mod views;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::edit::{Allow, Done, Edit};
use crate::fb::Rect;
use crate::kit::{Effect, Key, Mods, Press};
use crate::text::{Font, Fonts};
use art::Id;
use engine::{DateFilter, DateKind, Outcome, Query, SizeFilter};

/// The strip of window face at the sidebar's right, between it and the files (the Folders bar's).
pub(crate) const EDGE_W: i32 = 4;
pub(crate) const BAR: i32 = 17;
const PANEL_LEFT: i32 = 5;
const PANEL_RIGHT: i32 = 6;
const PANEL_BOTTOM: i32 = 86;
const PANEL_TOP: i32 = 5;
pub(crate) const PAD_X: i32 = 15;
const PAD_TOP: i32 = 15;
const PAD_BOTTOM: i32 = 12;
/// How long the window waits past the search's own time for what it found by then. Only a worker
/// stuck in Windows is later than this, and is given up with nothing.
const GRACE: Duration = Duration::from_secs(5);
pub const BALLOON_TEXT: &str = "I love to play fetch. Throw me a question!";
/// Where the search can look, as the platform finds them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    /// ("C:", its root).
    pub drives: Vec<(String, PathBuf)>,
    pub desktop: Option<PathBuf>,
    pub documents: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
    pub music: Option<PathBuf>,
    /// The folder the window shows: where XP looked first when Search was opened from a folder.
    pub here: Option<PathBuf>,
}

/// The picture before a place in "Look in": one of the companion's own, or XP's closed folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Art(Id),
    Folder,
}

/// A place in "Look in" and the folders it stands for.
struct Location {
    label: String,
    mark: Mark,
    roots: Vec<PathBuf>,
}

/// Whether a place is this one folder (Windows' names do not tell capitals from small letters).
fn same_place(roots: &[PathBuf], folder: &std::path::Path) -> bool {
    let plain = |p: &std::path::Path| p.to_string_lossy().trim_end_matches(std::path::MAIN_SEPARATOR).to_lowercase();
    matches!(roots, [one] if plain(one) == plain(folder))
}

/// The local date and how far local time is from UTC (the core has no time zone).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Today {
    pub day: i64,
    pub month: i64,
    pub year: i64,
    pub utc_offset_secs: i64,
}

impl Default for Today {
    fn default() -> Today {
        Today { day: 1, month: 1, year: 2000, utc_offset_secs: 0 }
    }
}

impl Today {
    /// The local date at `unix_secs` (UTC), for a clock `utc_offset_secs` ahead of UTC.
    pub fn at(unix_secs: i64, utc_offset_secs: i64) -> Today {
        // The civil date of a day count (the inverse of `engine::days_from_civil`).
        let z = (unix_secs + utc_offset_secs).div_euclid(86_400) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        Today { day, month, year, utc_offset_secs }
    }
}

/// Only these switches are saved. No search text, locations or results are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Prefs {
    pub character_off: bool,
    pub balloons_off: bool,
    pub autocomplete_off: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Files,
    AllFiles,
    Documents,
    Media,
    MediaAdvanced,
    DocumentsAdvanced,
    Searching,
    Results,
    RefineName,
    RefineLocation,
    RefineVisibility,
    Prefs,
    Character,
    RoverMenu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldId {
    Name,
    Content,
    From,
    To,
    Size,
    Words,
}
const FIELDS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Check {
    Pictures,
    Music,
    Video,
    System,
    Hidden,
    Subfolders,
    Case,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Date,
    Size,
    Words,
    Visibility,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Combo {
    LookIn,
    DateKind,
    SizeWay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Go(View),
    /// "Change preferences" and "choose a character": Back returns here.
    Prefs,
    Character,
    Finished,
    ToggleCharacter,
    ToggleBalloons,
    ToggleAutocomplete,
    Trick,
    Search,
    Stop,
    Check(Check),
    Radio(Group, u8),
    /// A category of the criteria opens or shuts (0 date, 1 size, 2 advanced).
    Category(u8),
    Combo(Combo),
    Field(FieldId),
    OpenResult,
}

/// A part of the sidebar under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Close,
    Item(u16),
    Rover,
    /// A row of the open drop-down list.
    Row(u16),
    Thumb,
    /// The scroll bar: -1 and 1 its arrows, -2 and 2 the pages.
    Scroll(i8),
    /// A row of the details list of results, its scroll bar (as `Scroll`) and its empty ground.
    Found(u16),
    FoundScroll(i8),
    FoundThumb(bool),
    FoundBlank,
    Blank,
}

/// What a click asks of the platform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Nothing,
    Close,
    /// Open this file (false) or folder (true), as the search found it.
    Open(PathBuf, bool),
}

/// A search for the platform to run on a thread of its own.
#[derive(Debug)]
pub struct Job {
    query: Query,
    stop: Arc<AtomicBool>,
    out: Arc<Mutex<Option<Outcome>>>,
}

impl Job {
    /// Supply the platform's local-drive check only on the background thread.
    pub fn run_local(mut self, check: fn(&std::path::Path) -> bool) {
        self.query.on_fixed_drive = Some(check);
        self.run();
    }

    fn run(self) {
        if self.stop.load(Ordering::Relaxed) {
            return;
        }
        let found = engine::search(&self.query, &self.stop);
        if let Ok(mut out) = self.out.lock() {
            *out = Some(found);
        }
    }

    pub fn query(&self) -> &Query {
        &self.query
    }
}

/// The window's end of a running search. Dropped (Stop, a new search, the sidebar or window
/// closed), it stops the thread.
#[derive(Debug)]
struct Running {
    started: Instant,
    stop: Arc<AtomicBool>,
    out: Arc<Mutex<Option<Outcome>>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rover {
    Idle,
    Gone,
    Once(Id, After),
    Loop(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum After {
    Idle,
    Gone,
    Search,
}

/// The sidebar's state.
#[derive(Clone, Debug)]
pub struct Companion {
    pub view: View,
    /// The Folders bar's width and the strip at its right (the window sets it).
    pub width: i32,
    pub prefs: Prefs,
    pub places: Places,
    pub today: Today,
    invalid_input: bool,
    came_from: View,
    rover_came_from: View,
    back_to: View,
    last_query: Option<(Query, usize)>,
    fields: [Edit; FIELDS],
    checks: [bool; 7],
    radios: [u8; 4],
    open: [bool; 3],
    combos: [usize; 3],
    drop: Option<(Combo, usize)>,
    /// The item with the keyboard, while the sidebar has it.
    pub(crate) focus: Option<u16>,
    active: bool,
    scroll: i32,
    grab: i32,
    hot: Option<Hit>,
    over: bool,
    caret_on: bool,
    rover: Rover,
    rover_ms: u32,
    /// Since the character view opened (its greeting).
    preview_ms: u32,
    /// How long the running search's bar has moved.
    marquee_ms: u32,
    /// The file area shows the results (from a search until Back, Up or another place).
    pub(crate) shown: bool,
    found_scroll: i32,
    found_x: i32,
    /// The details list has the keyboard.
    found_focus: bool,
    tricks: u64,
    running: Option<Arc<Running>>,
    job: Arc<Mutex<Option<Job>>>,
    outcome: Outcome,
    scope: (bool, bool, bool),
    looked_in: String,
    /// The simple pictures, music and video page: XP named no place for it, only what comes first.
    media_first: bool,
    query_words: String,
    selected: Option<usize>,
    pressed_path: Option<PathBuf>,
    /// Names searched for before, for AutoComplete.
    history: Vec<String>,
    font: Option<Font>,
    bold: Option<Font>,
}

impl Companion {
    pub fn new(places: Places, today: Today, prefs: Prefs) -> Companion {
        let mut c = Companion {
            view: View::Files,
            // Until the window names the Folders bar's.
            width: 204,
            prefs,
            places,
            today,
            invalid_input: false,
            came_from: View::Files,
            rover_came_from: View::Files,
            back_to: View::AllFiles,
            last_query: None,
            fields: std::array::from_fn(|_| Edit::new("")),
            checks: [false; 7],
            radios: [0; 4],
            open: [false; 3],
            combos: [0; 3],
            drop: None,
            focus: None,
            active: false,
            scroll: 0,
            grab: 0,
            hot: None,
            over: false,
            caret_on: true,
            rover: if prefs.character_off { Rover::Gone } else { Rover::Idle },
            rover_ms: 0,
            preview_ms: 0,
            marquee_ms: 0,
            shown: false,
            found_scroll: 0,
            found_x: 0,
            found_focus: false,
            tricks: SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64),
            running: None,
            job: Arc::default(),
            outcome: Outcome::default(),
            scope: (true, false, true),
            looked_in: String::new(),
            media_first: false,
            query_words: String::new(),
            selected: None,
            pressed_path: None,
            history: Vec::new(),
            font: None,
            bold: None,
        };
        c.reset_criteria();
        c
    }

    pub fn set_fonts(&mut self, fonts: &Fonts) {
        if self.font.is_none() {
            self.font = crate::text::stored("Tahoma", 11, false).or_else(|| Some(fonts.regular.clone()));
            self.bold = crate::text::stored("Tahoma", 11, true).or_else(|| Some(fonts.bold.clone()));
        }
    }

    fn reset_criteria(&mut self) {
        let today = format!("{}/{}/{}", self.today.month, self.today.day, self.today.year);
        self.fields[FieldId::Name as usize] = Edit::new("").with_rule(Some(256), Allow::Any);
        self.fields[FieldId::Content as usize] = Edit::new("").with_rule(Some(1024), Allow::Any);
        for f in [FieldId::From, FieldId::To] {
            self.fields[f as usize] = Edit::new(&today).with_rule(Some(10), Allow::Any);
        }
        self.fields[FieldId::Size as usize] = Edit::new("0").with_rule(Some(10), Allow::Digits);
        self.checks = [false; 7];
        self.checks[Check::System as usize] = true;
        self.checks[Check::Subfolders as usize] = true;
        self.radios[Group::Date as usize] = 0;
        self.radios[Group::Size as usize] = 0;
        self.open = [false; 3];
        self.combos[Combo::LookIn as usize] = self.first_place();
        self.combos[Combo::DateKind as usize] = 0;
        self.combos[Combo::SizeWay as usize] = 0;
    }

    pub(crate) fn show(&mut self, view: View) {
        // A fresh form when it is reached from the menus; kept when coming back to refine.
        if self.view == View::Files && matches!(view, View::AllFiles | View::Documents | View::Media) {
            self.reset_criteria();
        }
        if view == View::DocumentsAdvanced && self.view == View::Documents {
            self.open[0] = true;
        }
        if self.view == View::Results
            && let Some((q, place)) = &self.last_query
        {
            match view {
                View::RefineName => {
                    let in_body = q.name.is_empty() && !q.content.is_empty();
                    self.fields[FieldId::Words as usize] =
                        Edit::new(if in_body { &q.content } else { &q.name }).with_rule(Some(256), Allow::Any);
                    self.radios[Group::Words as usize] = u8::from(in_body);
                }
                View::RefineLocation => self.combos[Combo::LookIn as usize] = *place,
                View::RefineVisibility => self.radios[Group::Visibility as usize] = u8::from(q.hidden),
                _ => (),
            }
        }
        self.invalid_input = false;
        self.view = view;
        self.drop = None;
        self.focus = None;
        self.scroll = 0;
        self.hot = None;
        self.selected = None;
        self.pressed_path = None;
        self.preview_ms = 0;
        self.found_focus = false;
        if view == View::RefineName {
            self.focus_field(FieldId::Words);
        } else if view == View::AllFiles {
            self.focus_field(FieldId::Name);
        } else if self.active {
            self.focus_query();
        }
    }

    /// The text box that has the keyboard.
    pub(crate) fn field(&self) -> Option<FieldId> {
        let i = self.focus.filter(|_| self.active)?;
        match self.items().get(i as usize)?.action {
            Some(Action::Field(f)) => Some(f),
            _ => None,
        }
    }

    pub fn has_keyboard(&self) -> bool {
        self.active
    }

    /// The keyboard went elsewhere.
    pub fn blur(&mut self) {
        self.active = false;
        self.pressed_path = None;
        self.found_focus = false;
        self.focus = None;
        self.drop = None;
    }

    fn focus_field(&mut self, field: FieldId) {
        self.focus = self.items().iter().position(|i| i.action == Some(Action::Field(field))).map(|n| n as u16);
        self.fields[field as usize].select_all();
    }

    pub fn focus_query(&mut self) {
        self.active = true;
        self.focus = self.items().iter().position(|i| i.action.is_some()).map(|n| n as u16);
    }

    pub fn set_places(&mut self, places: Places) {
        self.places = places;
        self.combos[Combo::LookIn as usize] = self.first_place();
        self.drop = None;
    }

    // Labels and actual roots come from one list. A missing or redirected folder
    // cannot silently turn into a search of the whole computer.
    fn named_folders(&self) -> impl Iterator<Item = (&'static str, Id, &PathBuf)> {
        let p = &self.places;
        [
            ("My Documents", Id::Documents, &p.documents),
            ("My Pictures", Id::Pictures, &p.pictures),
            ("My Music", Id::Music, &p.music),
            ("Desktop", Id::Desktop, &p.desktop),
        ]
        .into_iter()
        .filter_map(|(label, icon, folder)| Some((label, icon, folder.as_ref()?)))
    }

    fn all_drives(&self) -> usize {
        self.named_folders().count() + 1
    }

    fn look_in(&self) -> Vec<Location> {
        let drives = &self.places.drives;
        let every: Vec<PathBuf> = drives.iter().map(|d| d.1.clone()).collect();
        let letters = drives.iter().map(|d| d.0.as_str()).collect::<Vec<_>>().join(", ");
        let local =
            if letters.is_empty() { "Local Hard Drives".to_owned() } else { format!("Local Hard Drives ({letters})") };
        let one = |label: String, mark, root: &PathBuf| Location { label, mark, roots: vec![root.clone()] };
        let mut list: Vec<_> =
            self.named_folders().map(|(label, icon, root)| one(label.to_owned(), Mark::Art(icon), root)).collect();
        list.push(Location { label: "My Computer".to_owned(), mark: Mark::Art(Id::Computer), roots: every.clone() });
        list.push(Location { label: local, mark: Mark::Art(Id::Drive), roots: every });
        list.extend(drives.iter().map(|(l, root)| one(format!("Local Disk ({l})"), Mark::Art(Id::Drive), root)));
        // The window's own folder comes last, as on XP, unless it is one of those above.
        if let Some(here) = &self.places.here
            && let Some(name) = here.file_name().and_then(|n| n.to_str())
            && !list.iter().any(|l| same_place(&l.roots, here))
        {
            list.push(one(name.to_owned(), Mark::Folder, here));
        }
        list
    }

    /// Where "Look in" starts: the window's own folder, else every local drive.
    fn first_place(&self) -> usize {
        let here = self.places.here.as_ref();
        here.and_then(|h| (self.look_in().iter()).position(|l| same_place(&l.roots, h))).unwrap_or_else(|| self.all_drives())
    }

    pub(crate) fn combo_rows(&self, combo: Combo) -> Vec<(String, Option<Mark>)> {
        let plain = |names: &[&str]| names.iter().map(|n| (n.to_string(), None)).collect();
        match combo {
            Combo::LookIn => self.look_in().into_iter().map(|l| (l.label, Some(l.mark))).collect(),
            Combo::DateKind => plain(&["Modified Date", "Created Date", "Accessed Date"]),
            Combo::SizeWay => plain(&["at least", "at most"]),
        }
    }

    /// The folders to read for a place. A search of every drive begins with the person's own
    /// folders (on these same drives, so nothing is added), as XP did for pictures and music:
    /// they are through before the time is up. Not without subfolders: then only the drives'
    /// first level is meant.
    fn roots(&self, look_in: usize, subfolders: bool, media: bool) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        let all = self.all_drives();
        if subfolders && (look_in == all || look_in + 1 == all) {
            let p = &self.places;
            let (first, then) = ([&p.pictures, &p.music], [&p.documents, &p.desktop]);
            let order = if media { [first, then] } else { [then, first] };
            roots.extend(order.into_iter().flatten().flatten().cloned());
        }
        roots.extend(self.look_in().into_iter().nth(look_in).map(|l| l.roots).unwrap_or_default());
        roots
    }

    fn date_filter(&self, kind: DateKind) -> Option<DateFilter> {
        let t = self.today;
        let now = SystemTime::now();
        let today = engine::days_from_civil(t.year, t.month, t.day);
        let ago = |days: i64| now.checked_sub(Duration::from_secs(days.max(0) as u64 * 86_400));
        let (start, end) = match self.radios[Group::Date as usize] {
            1 => (ago(7), Some(now)),
            2 => {
                let (y, m) = if t.month == 1 { (t.year - 1, 12) } else { (t.year, t.month - 1) };
                (ago(today - engine::days_from_civil(y, m, t.day)), Some(now))
            }
            3 => (ago(today - engine::days_from_civil(t.year - 1, t.month, t.day)), Some(now)),
            4 => {
                // M/d/yyyy, local days, the whole of the last one.
                let at = |f: FieldId, end: bool| {
                    let mut n = self.fields[f as usize].text.trim().split('/').map(|s| s.parse::<i64>().ok());
                    let (m, d, y) = (n.next()??, n.next()??, n.next()??);
                    if n.next().is_some()
                        || !(1..=31).contains(&d)
                        || !(1..=12).contains(&m)
                        || !(1970..=9999).contains(&y)
                    {
                        return None;
                    }
                    let next = if m == 12 {
                        engine::days_from_civil(y + 1, 1, 1)
                    } else {
                        engine::days_from_civil(y, m + 1, 1)
                    };
                    let day = engine::days_from_civil(y, m, d);
                    if day >= next {
                        return None;
                    }
                    let secs = (day + i64::from(end)) * 86_400 - t.utc_offset_secs - i64::from(end);
                    SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(secs.max(0) as u64))
                };
                let from = at(FieldId::From, false)?;
                let to = at(FieldId::To, true)?;
                if from > to {
                    return None;
                }
                (Some(from), Some(to))
            }
            _ => (None, None),
        };
        (start.is_some() || end.is_some()).then_some(DateFilter { kind, start, end })
    }

    fn size_filter(&self) -> Option<SizeFilter> {
        const KB: u64 = 1024;
        match self.radios[Group::Size as usize] {
            1 => Some(SizeFilter::Under(100 * KB)),
            2 => Some(SizeFilter::Under(1024 * KB)),
            3 => Some(SizeFilter::Over(1024 * KB)),
            4 => {
                let n = self.fields[FieldId::Size as usize].text.trim().parse::<u64>().ok()?.saturating_mul(KB);
                Some(if self.combos[Combo::SizeWay as usize] == 1 {
                    SizeFilter::AtMost(n)
                } else {
                    SizeFilter::AtLeast(n)
                })
            }
            _ => None,
        }
    }

    /// Starts the search the view asks for.
    fn search(&mut self) {
        let view = self.view;
        if matches!(view, View::RefineName | View::RefineLocation | View::RefineVisibility) {
            self.refine();
            return;
        }
        let text = |c: &Companion, f: FieldId| c.fields[f as usize].text.trim().to_string();
        let advanced = matches!(view, View::MediaAdvanced | View::DocumentsAdvanced | View::AllFiles);
        let mut q = Query { name: text(self, FieldId::Name), system: true, subfolders: true, ..Query::default() };
        match view {
            View::Documents | View::DocumentsAdvanced => {
                q.extensions = Some(engine::DOCUMENTS.to_vec());
                q.date = self.date_filter(DateKind::Modified);
            }
            View::Media | View::MediaAdvanced => {
                // The simple page leaves system folders out on XP.
                q.system = view != View::Media;
                let media =
                    [(Check::Pictures, engine::PICTURES), (Check::Music, engine::MUSIC), (Check::Video, engine::VIDEO)];
                let any = media.iter().any(|(c, _)| self.checks[*c as usize]);
                q.extensions = Some(
                    media
                        .into_iter()
                        .filter(|(c, _)| !any || self.checks[*c as usize])
                        .flat_map(|(_, extensions)| extensions.iter().copied())
                        .collect(),
                );
            }
            View::AllFiles => {}
            _ => return,
        }
        let mut look_in = self.all_drives();
        if advanced {
            look_in = self.combos[Combo::LookIn as usize];
            q.content = text(self, FieldId::Content);
            let kind = match (self.radios[Group::Date as usize], self.combos[Combo::DateKind as usize]) {
                (4, 1) => DateKind::Created,
                (4, 2) => DateKind::Accessed,
                _ => DateKind::Modified,
            };
            q.date = self.date_filter(kind);
            q.size = self.size_filter();
            q.system = self.checks[Check::System as usize];
            q.hidden = self.checks[Check::Hidden as usize];
            q.subfolders = self.checks[Check::Subfolders as usize];
            q.case_sensitive = self.checks[Check::Case as usize];
            for (section, group, failed, field) in
                [(0, Group::Date, q.date.is_none(), FieldId::From), (1, Group::Size, q.size.is_none(), FieldId::Size)]
            {
                if self.radios[group as usize] == 4 && failed {
                    self.invalid_input = true;
                    self.open[section] = true;
                    self.focus_field(field);
                    return;
                }
            }
        }
        q.roots = self.roots(look_in, q.subfolders, matches!(view, View::Media | View::MediaAdvanced));
        self.media_first = view == View::Media;
        self.back_to = view;
        self.start(q, look_in);
    }

    /// Change just the requested criterion, keeping the previous roots and all
    /// other filters. Back in a refinement discards the edits.
    fn refine(&mut self) {
        let Some((mut q, mut place)) = self.last_query.clone() else { return };
        match self.view {
            View::RefineName => {
                let word = self.fields[FieldId::Words as usize].text.trim().to_owned();
                if self.radios[Group::Words as usize] == 0 {
                    q.name = word;
                    q.content.clear();
                } else {
                    q.name.clear();
                    q.content = word;
                }
            }
            View::RefineLocation => {
                place = self.combos[Combo::LookIn as usize];
                q.roots = self.roots(place, q.subfolders, matches!(self.back_to, View::Media | View::MediaAdvanced));
                self.media_first = false;
            }
            View::RefineVisibility => {
                q.hidden = self.radios[Group::Visibility as usize] == 1;
                q.system = q.hidden;
            }
            _ => return,
        }
        self.combos[Combo::LookIn as usize] = place;
        self.fields[FieldId::Name as usize].set(&q.name);
        self.fields[FieldId::Content as usize].set(&q.content);
        self.checks[Check::Hidden as usize] = q.hidden;
        self.checks[Check::System as usize] = q.system;
        self.checks[Check::Subfolders as usize] = q.subfolders;
        self.checks[Check::Case as usize] = q.case_sensitive;
        self.back_to = match self.back_to {
            View::Media => View::MediaAdvanced,
            View::Documents => View::DocumentsAdvanced,
            v => v,
        };
        self.start(q, place);
    }

    fn start(&mut self, q: Query, look_in: usize) {
        self.last_query = Some((q.clone(), look_in));
        if !self.prefs.autocomplete_off && !q.name.is_empty() {
            self.history.retain(|h| *h != q.name);
            self.history.insert(0, q.name.clone());
            self.history.truncate(20);
        }
        self.scope = (q.system, q.hidden, q.subfolders);
        self.query_words = q.name.clone();
        self.looked_in = self.look_in().into_iter().nth(look_in).map_or_else(String::new, |l| l.label);
        let (stop, out) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None)));
        self.running = Some(Arc::new(Running { started: Instant::now(), stop: stop.clone(), out: out.clone() }));
        if let Ok(mut job) = self.job.lock() {
            *job = Some(Job { query: q, stop, out });
        }
        self.marquee_ms = 0;
        self.shown = true;
        self.outcome = Outcome::default();
        self.found_scroll = 0;
        self.found_x = 0;
        self.found_focus = false;
        self.show(View::Searching);
        if !self.prefs.character_off {
            self.play(Rover::Once(Id::StartSearch, After::Search));
        }
    }

    pub fn in_results(&self) -> bool {
        self.shown
    }

    pub(crate) fn cancel(&mut self) {
        if let Some(r) = self.running.take() {
            r.stop.store(true, Ordering::Relaxed);
        }
        if let Ok(mut work) = self.job.lock() {
            *work = None;
        }
    }

    pub(crate) fn leave_results(&mut self) {
        self.clear_results();
        self.last_query = None;
        self.show(View::Files);
    }

    fn clear_results(&mut self) {
        self.cancel();
        self.play(if self.prefs.character_off { Rover::Gone } else { Rover::Idle });
        self.outcome = Outcome::default();
        self.found_scroll = 0;
        self.found_x = 0;
        self.shown = false;
        self.found_focus = false;
    }

    /// The search to start, once.
    pub fn take_job(&mut self) -> Option<Job> {
        self.job.lock().ok()?.take()
    }

    /// An unavailable worker or a deadline is never reported as a complete answer.
    pub fn job_failed(&mut self) {
        if let Some(Ok(mut out)) = self.running.as_ref().map(|r| r.out.lock()) {
            *out = Some(Outcome { truncated: true, ..Outcome::default() });
        }
    }

    fn play(&mut self, rover: Rover) {
        self.rover = rover;
        self.rover_ms = 0;
    }

    /// Whether the clock has anything to move.
    pub fn needs_tick(&self) -> bool {
        self.running.is_some()
            || matches!(self.rover, Rover::Once(..) | Rover::Loop(_))
            || (self.view == View::Character
                && self.preview_ms < art::get(Id::Greet).frames as u32 * art::get(Id::Greet).frame_ms)
    }

    /// `ms` passed. True: draw again.
    pub fn tick(&mut self, ms: u32) -> bool {
        // The worker also has a deadline. A blocked OS call cannot delay the window.
        let found = self.running.as_ref().and_then(|r| {
            let done = r.out.try_lock().ok()?.take();
            done.or_else(|| {
                (r.started.elapsed() >= engine::TIME_BUDGET + GRACE).then(|| Outcome { truncated: true, ..Outcome::default() })
            })
        });
        if let Some(outcome) = found {
            self.cancel();
            self.outcome = outcome;
            self.show(View::Results);
            if !self.prefs.character_off {
                self.play(Rover::Once(Id::StopSearch, After::Idle));
            }
            return true;
        }
        // The search's bar moves on every tick, whether or not Rover does.
        let searching = self.running.is_some();
        if searching {
            self.marquee_ms = self.marquee_ms.saturating_add(ms);
        }
        if self.view == View::Character {
            let before = self.preview_frame();
            self.preview_ms = self.preview_ms.saturating_add(ms);
            if before != self.preview_frame() {
                return true;
            }
        }
        let before = self.rover_frame();
        self.rover_ms = self.rover_ms.saturating_add(ms);
        match self.rover {
            Rover::Once(id, after) => {
                let clip = art::get(id);
                if self.rover_ms >= clip.frames as u32 * clip.frame_ms {
                    self.play(match after {
                        After::Idle => Rover::Idle,
                        After::Gone => Rover::Gone,
                        After::Search => Rover::Loop(Id::Searching),
                    });
                }
            }
            Rover::Loop(id) => {
                let clip = art::get(id);
                self.rover_ms %= (clip.frames as u32 * clip.frame_ms).max(1);
            }
            _ => {}
        }
        searching || before != self.rover_frame()
    }

    /// The character view's picture: the greeting once, then idle.
    pub(crate) fn preview_frame(&self) -> (Id, usize) {
        let greet = art::get(Id::Greet);
        let n = (self.preview_ms / greet.frame_ms.max(1)) as usize;
        if n < greet.frames { (Id::Greet, n) } else { (Id::Idle, 0) }
    }

    /// Rover's picture now (`None`: turned off).
    pub(crate) fn rover_frame(&self) -> Option<(Id, usize)> {
        let at = |id: Id| {
            let clip = art::get(id);
            (id, ((self.rover_ms / clip.frame_ms.max(1)) as usize).min(clip.frames - 1))
        };
        match self.rover {
            Rover::Idle => Some((Id::Idle, 0)),
            Rover::Gone => None,
            Rover::Once(id, _) | Rover::Loop(id) => Some(at(id)),
        }
    }

    fn toggle_character(&mut self) {
        self.prefs.character_off = !self.prefs.character_off;
        self.play(if self.prefs.character_off {
            Rover::Once(Id::Hide, After::Gone)
        } else {
            Rover::Once(Id::Arrive, After::Idle)
        });
    }

    /// Carries out the part clicked (or chosen by the keys).
    pub fn activate(&mut self, hit: Hit, area: Rect) -> Ask {
        match hit {
            Hit::Found(n) => self.selected = Some(n as usize),
            Hit::FoundScroll(by) => self.found_step(area, by),
            Hit::Close => return Ask::Close,
            Hit::Rover if !self.prefs.character_off && !matches!(self.view, View::RoverMenu | View::Searching) => {
                self.rover_came_from = self.view;
                self.show(View::RoverMenu);
            }
            Hit::Row(n) => {
                if let Some((combo, _)) = self.drop.take()
                    && (n as usize) < self.combo_rows(combo).len()
                {
                    self.combos[combo as usize] = n as usize;
                }
            }
            Hit::Scroll(by) => {
                let page = self.layout(area).panel.h - 16;
                self.scroll_by(area, i32::from(by.signum()) * if by.abs() == 2 { page } else { 16 });
            }
            Hit::Item(i) => {
                if let Some(action) = self.items().get(i as usize).and_then(|it| it.action) {
                    self.focus = Some(i);
                    let ask = self.act(action);
                    if let Action::Category(n) = action {
                        self.reveal_category(area, n as usize);
                    }
                    if self.invalid_input {
                        self.reveal_focus(area);
                    }
                    return ask;
                }
            }
            _ => {}
        }
        Ask::Nothing
    }

    fn act(&mut self, action: Action) -> Ask {
        match action {
            Action::Go(view) => {
                if self.shown && view == View::Files {
                    self.leave_results();
                } else {
                    if self.view == View::RefineLocation
                        && view == View::Results
                        && let Some((_, place)) = &self.last_query
                    {
                        self.combos[Combo::LookIn as usize] = *place;
                    }
                    self.show(view);
                }
            }
            Action::Prefs => {
                self.came_from = self.view;
                self.show(View::Prefs);
            }
            Action::Character => {
                if self.view != View::RoverMenu {
                    self.rover_came_from = self.view;
                }
                self.show(View::Character);
            }
            Action::Finished => {
                self.show(View::Files);
                return Ask::Close;
            }
            Action::ToggleCharacter => self.toggle_character(),
            Action::ToggleBalloons => self.prefs.balloons_off = !self.prefs.balloons_off,
            Action::ToggleAutocomplete => {
                self.prefs.autocomplete_off = !self.prefs.autocomplete_off;
                self.history.clear();
            }
            Action::Trick if !self.prefs.character_off => {
                // A small generator of its own: no dependency for seven tricks.
                self.tricks = self.tricks.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                self.play(Rover::Once(art::TRICKS[(self.tricks >> 33) as usize % art::TRICKS.len()], After::Idle));
            }
            Action::Search => self.search(),
            Action::Stop => {
                self.clear_results();
                self.show(self.back_to);
                if !self.prefs.character_off {
                    self.play(Rover::Once(Id::StopSearch, After::Idle));
                }
            }
            Action::Check(c) => self.checks[c as usize] = !self.checks[c as usize],
            Action::Radio(g, n) => self.radios[g as usize] = n,
            Action::Category(n) => self.open[n as usize] = !self.open[n as usize],
            Action::Combo(c) => {
                self.drop = if self.drop.is_some_and(|d| d.0 == c) { None } else { Some((c, self.combos[c as usize])) }
            }
            Action::OpenResult => {
                let found = self.selected.and_then(|n| self.outcome.results.get(n));
                return found.map_or(Ask::Nothing, |f| Ask::Open(f.path.clone(), f.folder));
            }
            Action::Field(_) | Action::Trick => {}
        }
        Ask::Nothing
    }

    pub fn selected_path(&self) -> Option<PathBuf> {
        if !self.shown || self.running.is_some() {
            return None;
        }
        Some(self.outcome.results.get(self.selected?)?.path.clone())
    }

    /// A press on a part: what the window's controller does with it.
    pub(crate) fn press(&mut self, hit: Hit, x: i32, y: i32, shift: bool, area: Rect) -> Option<Press<Hit>> {
        self.pressed_path = None;
        // A press elsewhere shuts the open list.
        if self.drop.is_some() && !matches!(hit, Hit::Row(_)) {
            let same = matches!(hit, Hit::Item(i) if self.items().get(i as usize).and_then(|it| it.action) == self.drop.map(|d| Action::Combo(d.0)));
            if !same {
                self.drop = None;
            }
        }
        self.active = true;
        self.found_focus = matches!(hit, Hit::Found(_) | Hit::FoundScroll(_) | Hit::FoundThumb(_) | Hit::FoundBlank);
        if self.found_focus {
            self.focus = None;
        }
        match hit {
            Hit::Found(n) => {
                self.selected = Some(n as usize);
                self.pressed_path = self.selected_path();
                return Some(Press::Act(hit));
            }
            Hit::FoundScroll(_) => return Some(Press::Act(hit)),
            Hit::FoundThumb(vertical) => {
                self.grab = if vertical { y } else { x };
                return Some(Press::Grab(hit, self.found_offset(area, vertical)));
            }
            Hit::FoundBlank => {
                self.selected = None;
                return Some(Press::Done);
            }
            _ => {}
        }
        match hit {
            Hit::Close | Hit::Rover => Some(Press::Hold(hit)),
            Hit::Row(_) | Hit::Scroll(_) => Some(Press::Act(hit)),
            Hit::Thumb => {
                self.grab = y;
                Some(Press::Grab(hit, self.scroll))
            }
            // (Taken above.)
            Hit::Found(_) | Hit::FoundScroll(_) | Hit::FoundThumb(_) | Hit::FoundBlank => Some(Press::Done),
            Hit::Blank => {
                self.focus = None;
                None
            }
            Hit::Item(i) => {
                let laid = self.layout(area);
                let item = laid.items.get(i as usize)?;
                self.focus = Some(i);
                match item.action? {
                    Action::Field(f) => {
                        let left = item.rect.x + 6;
                        if let Some(font) = &self.font {
                            let edit = &mut self.fields[f as usize];
                            {
                                let at = edit.index_at_in(font, x - left);
                                edit.place(at);
                                if shift {
                                    edit.select_all();
                                }
                            }
                        }
                        None
                    }
                    _ => Some(Press::Hold(hit)),
                }
            }
        }
    }

    pub(crate) fn drag_thumb(&mut self, area: Rect, from: i32, y: i32) -> bool {
        let before = self.scroll;
        let laid = self.layout(area);
        if let Some((bar, thumb)) = laid.bar.and_then(|b| Some((b, laid.thumb?))) {
            let span = (bar.h - 2 * BAR - thumb.h).max(1);
            self.scroll = (from + (y - self.grab) * (laid.total - laid.panel.h) / span)
                .clamp(0, (laid.total - laid.panel.h).max(0));
        }
        before != self.scroll
    }

    pub(crate) fn double_click(&mut self, hit: Hit) -> Option<Ask> {
        if let Hit::Found(n) = hit {
            // A click during the search and a second after results arrive must
            // never open a file under the mouse. Match the *first* result by id.
            let id = self.pressed_path.take()?;
            if self.outcome.results.get(n as usize)?.path != id || self.selected_path() != Some(id) {
                return None;
            }
            return Some(self.act(Action::OpenResult));
        }
        let Hit::Item(i) = hit else { return None };
        match self.items().get(i as usize)?.action? {
            Action::Field(f) => {
                self.fields[f as usize].select_all();
                Some(Ask::Nothing)
            }
            _ => None,
        }
    }

    fn scroll_by(&mut self, area: Rect, dy: i32) {
        let laid = self.layout(area);
        self.scroll = laid.scroll.saturating_add(dy).clamp(0, (laid.total - laid.panel.h).max(0));
    }

    /// The wheel, while the pointer is over the sidebar. True: it was the sidebar's.
    pub(crate) fn wheel(&mut self, area: Rect, notches: i32) -> bool {
        if !self.over {
            return false;
        }
        if matches!(self.hot, Some(Hit::Found(_) | Hit::FoundScroll(_) | Hit::FoundThumb(_) | Hit::FoundBlank)) {
            self.found_scroll_by(area, notches.saturating_mul(-3));
            return true;
        }
        match &mut self.drop {
            Some((combo, row)) => {
                let (combo, row) = (*combo, row.saturating_sub_signed(notches as isize));
                self.drop = Some((combo, row.min(self.combo_rows(combo).len().saturating_sub(1))));
            }
            None => self.scroll_by(area, notches.saturating_mul(-48)),
        }
        true
    }

    pub(crate) fn hover(&mut self, hit: Option<Hit>) -> bool {
        self.over = hit.is_some();
        if let (Some(Hit::Row(n)), Some(d)) = (hit, &mut self.drop) {
            let changed = d.1 != n as usize;
            d.1 = n as usize;
            return changed;
        }
        std::mem::replace(&mut self.hot, hit) != hit
    }

    pub(crate) fn blink(&mut self, on: bool) {
        self.caret_on = on;
    }

    // Bring the newly opened section into view. Back and Search stay pinned.
    fn reveal_category(&mut self, area: Rect, n: usize) {
        let l = self.layout(area);
        if !self.open[n] {
            self.scroll = l.scroll;
            return;
        }
        let Some(first) = l.items.iter().position(|i| i.action == Some(Action::Category(n as u8))) else {
            return;
        };
        let r = l.items[first].rect;
        let last = l
            .items
            .iter()
            .skip(first + 1)
            .take_while(|item| !item.pinned() && !matches!(item.action, Some(Action::Category(_))))
            .map(|i| i.rect.bottom())
            .max()
            .unwrap_or(r.bottom());
        let by = (last - l.panel.bottom()).max(0).min(r.y - l.panel.y);
        self.scroll_by(area, by);
    }

    /// Keeps the focused item in sight.
    fn reveal_focus(&mut self, area: Rect) {
        let Some(i) = self.focus else { return };
        let laid = self.layout(area);
        let Some(item) = laid.items.get(i as usize) else { return };
        if item.pinned() {
            return;
        }
        let above = laid.panel.y - item.rect.y;
        let below = item.rect.bottom() - laid.panel.bottom();
        if above > 0 {
            self.scroll_by(area, -above);
        } else if below > 0 {
            self.scroll_by(area, below);
        }
    }

    fn step_focus(&mut self, area: Rect, back: bool) {
        let stops: Vec<u16> =
            self.items().iter().enumerate().filter(|(_, i)| i.action.is_some()).map(|(n, _)| n as u16).collect();
        if stops.is_empty() {
            return;
        }
        let at = self.focus.and_then(|f| stops.iter().position(|&s| s == f));
        if self.shown && !self.outcome.results.is_empty() && at == Some(if back { 0 } else { stops.len() - 1 }) {
            self.focus_found(area);
            return;
        }
        let next = match at {
            Some(a) => (a + if back { stops.len() - 1 } else { 1 }) % stops.len(),
            None if back => stops.len() - 1,
            None => 0,
        };
        self.focus = Some(stops[next]);
        if let Some(f) = self.field() {
            self.fields[f as usize].select_all();
        }
        self.reveal_focus(area);
    }

    /// The view's own button for Enter in a text box.
    fn enter(&mut self, area: Rect) -> Ask {
        let focused = self.focus.and_then(|i| self.items().get(i as usize).and_then(|it| it.action));
        match focused {
            Some(Action::Field(_)) => self.act(Action::Search),
            Some(Action::Category(n)) => {
                let ask = self.act(Action::Category(n));
                self.reveal_category(area, n as usize);
                ask
            }
            Some(a) => self.act(a),
            None => self.act(Action::Search),
        }
    }

    pub(crate) fn access_key(&mut self, area: Rect, ch: char) -> Option<Ask> {
        let i =
            self.items().iter().position(|item| item.key == Some(ch.to_ascii_uppercase()) && item.action.is_some())?;
        self.active = true;
        self.drop = None;
        self.found_focus = false;
        let ask = self.activate(Hit::Item(i as u16), area);
        if let Some(f) = self.field() {
            self.fields[f as usize].select_all();
        }
        self.reveal_focus(area);
        Some(ask)
    }

    /// A key while the sidebar has the keyboard.
    pub(crate) fn key<P>(&mut self, area: Rect, key: Key, mods: Mods) -> (Vec<Effect<P>>, Ask) {
        let none = (Vec::new(), Ask::Nothing);
        if self.shown && self.found_focus {
            match self.found_key(area, key) {
                Some(ask) => return (Vec::new(), ask),
                None => self.found_focus = false,
            }
        }
        if let Some((combo, row)) = self.drop {
            let last = self.combo_rows(combo).len().saturating_sub(1);
            match key {
                Key::Up => self.drop = Some((combo, row.saturating_sub(1))),
                Key::Down => self.drop = Some((combo, (row + 1).min(last))),
                Key::Enter | Key::Space => {
                    self.combos[combo as usize] = row.min(last);
                    self.drop = None;
                }
                Key::Escape | Key::Tab => self.drop = None,
                _ => {}
            }
            return none;
        }
        match key {
            Key::Tab => {
                self.step_focus(area, mods.shift);
                return none;
            }
            Key::Enter => {
                let ask = self.enter(area);
                if self.invalid_input {
                    self.reveal_focus(area);
                }
                return (Vec::new(), ask);
            }
            Key::Escape if self.running.is_some() => return (Vec::new(), self.act(Action::Stop)),
            Key::Escape => {
                self.blur();
                return none;
            }
            _ => {}
        }
        if let Some(f) = self.field() {
            let vk = match key {
                Key::Left => 0x25,
                Key::Up => 0x26,
                Key::Right => 0x27,
                Key::Down => 0x28,
                Key::Home => 0x24,
                Key::End => 0x23,
                Key::Delete => 0x2E,
                Key::Other(v) => v,
                _ => return none,
            };
            return match self.fields[f as usize].key(vk, mods.shift, mods.ctrl) {
                Some(Done::Paste) => (vec![Effect::Paste], Ask::Nothing),
                Some(Done::Copy(_)) => (vec![Effect::Copy], Ask::Nothing),
                _ => none,
            };
        }
        match key {
            Key::Space => return (Vec::new(), self.enter(area)),
            Key::Up => self.step_focus(area, true),
            Key::Down => self.step_focus(area, false),
            Key::PageUp => self.scroll_by(area, -100),
            Key::PageDown => self.scroll_by(area, 100),
            _ => {}
        }
        none
    }

    pub(crate) fn typed(&mut self, ch: char) {
        let Some(f) = self.field() else { return };
        let edit = &mut self.fields[f as usize];
        if f == FieldId::Size && !ch.is_ascii_digit() {
            return;
        }
        if !edit.type_char(ch) || f != FieldId::Name || self.prefs.autocomplete_off || edit.caret != edit.len() {
            return;
        }
        // AutoComplete: the rest of an earlier name, selected so typing on replaces it.
        let typed = edit.text.to_lowercase();
        let len = edit.len();
        if let Some(full) =
            self.history.iter().find(|h| h.chars().count() > len && h.to_lowercase().starts_with(&typed))
        {
            let rest: String = full.chars().skip(len).collect();
            edit.text.push_str(&rest);
            edit.caret = edit.len();
            edit.anchor = len;
        }
    }

    pub(crate) fn paste(&mut self, text: &str) {
        if let Some(f) = self.field() {
            let edit = &mut self.fields[f as usize];
            edit.paste(text);
        }
    }

    pub(crate) fn take_copy(&mut self) -> Option<String> {
        let f = self.field()?;
        Some(self.fields[f as usize].selected_text()).filter(|s| !s.is_empty())
    }

    /// The pointer's shape: over a text box (true), over anything else that can be clicked
    /// (false), or over neither.
    pub(crate) fn kind_of(&self, hit: Hit) -> Option<bool> {
        let Hit::Item(i) = hit else { return matches!(hit, Hit::Rover | Hit::Close | Hit::Row(_)).then_some(false) };
        match self.items().get(i as usize)?.action? {
            Action::Field(_) => Some(true),
            _ => Some(false),
        }
    }
}
