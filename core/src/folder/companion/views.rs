//! Search Companion's pages, measured on Windows XP at normal size.

use super::*;
use crate::folder::pane;

pub(super) const LINE: i32 = 13;
pub(super) fn row_height(combo: Combo) -> i32 {
    if combo == Combo::LookIn { 16 } else { LINE }
}

#[derive(Clone, Debug)]
pub(super) enum Kind {
    Text {
        lines: Vec<String>,
        bold: bool,
    },
    Link {
        icon: Id,
        lines: Vec<String>,
    },
    Check {
        on: bool,
        lines: Vec<String>,
    },
    Radio {
        on: bool,
        lines: Vec<String>,
    },
    /// XP shows the file type list only on the unrestricted form.
    FileType,
    Browse(&'static str),
    Button {
        label: &'static str,
    },
    Field {
        id: FieldId,
        enabled: bool,
    },
    Combo {
        id: Combo,
        enabled: bool,
    },
    Category {
        title: &'static str,
        open: bool,
    },
    /// The character chooser's white box, its blue name plate and Rover's preview.
    Box,
    Plate(&'static str),
    Preview,
    /// The moving bar of a running search.
    Marquee,
}

#[derive(Clone, Debug)]
pub(super) struct Item {
    pub rect: Rect,
    pub kind: Kind,
    pub action: Option<Action>,
    pub key: Option<char>,
    pub marked: Option<usize>,
}

impl Item {
    pub(super) fn pinned(&self) -> bool {
        matches!(self.kind, Kind::Button { .. })
    }
}

pub(super) struct Laid {
    pub sidebar: Rect,
    pub title: Rect,
    pub close: Rect,
    pub content: Rect,
    pub bubble: Rect,
    /// Visible part of the scrolling form, above the fixed buttons.
    pub panel: Rect,
    pub notice: Option<Rect>,
    pub items: Vec<Item>,
    pub total: i32,
    pub scroll: i32,
    pub bar: Option<Rect>,
    pub thumb: Option<Rect>,
    pub rover: Rect,
    pub speech: Rect,
    /// The open list and its first row shown.
    pub drop: Option<(Rect, usize, Combo)>,
    pub balloon: Option<Rect>,
}

/// Words onto lines of at most `width` pixels; a word longer than that is cut.
pub(super) fn wrap(font: Option<&Font>, text: &str, width: i32) -> Vec<String> {
    let Some(font) = font else { return vec![text.to_string()] };
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if font.measure(&longer) <= width {
            line = longer;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        for c in word.chars() {
            line.push(c);
            if font.measure(&line) > width && line.chars().count() > 1 {
                line.pop();
                lines.push(std::mem::replace(&mut line, c.to_string()));
            }
        }
    }
    lines.push(line);
    lines
}

struct Flow<'a> {
    c: &'a Companion,
    w: i32,
    y: i32,
    items: Vec<Item>,
}

impl Flow<'_> {
    fn push(&mut self, rect: Rect, kind: Kind, action: Option<Action>, label: &str) {
        let key = action.and_then(|_| crate::text::access_letter(label)).map(|c| c.to_ascii_uppercase());
        let marked = label.chars().position(|ch| ch == '&');
        self.items.push(Item { rect, kind, action, key, marked });
    }

    fn words(&mut self, text: &str, bold: bool, gap: i32) {
        self.y += gap;
        let font = if bold { self.c.bold.as_ref() } else { self.c.font.as_ref() };
        let lines = wrap(font, text, self.w - 2);
        let h = lines.len() as i32 * LINE;
        self.push(Rect::new(0, self.y, self.w, h), Kind::Text { lines, bold }, None, "");
        self.y += h;
    }

    fn label(&mut self, label: &str, gap: i32) {
        let (text, marked) = crate::text::split_access_key(label);
        self.words(&text, false, gap);
        self.items.last_mut().unwrap().marked = marked;
    }

    fn link(&mut self, icon: Id, label: &str, action: Option<Action>, gap: i32) {
        self.y += gap;
        let text = crate::text::split_access_key(label).0;
        let lines = wrap(self.c.font.as_ref(), &text, self.w - 22);
        let h = (lines.len() as i32 * LINE + 2).max(16);
        self.push(Rect::new(0, self.y, self.w, h), Kind::Link { icon, lines }, action, label);
        self.y += h;
    }

    fn mark(&mut self, radio: bool, on: bool, label: &str, action: Action) {
        self.y += 3;
        let font = if on { self.c.bold.as_ref() } else { self.c.font.as_ref() };
        let lines = wrap(font, &crate::text::split_access_key(label).0, self.w - 19);
        let h = lines.len() as i32 * LINE;
        let kind = if radio { Kind::Radio { on, lines } } else { Kind::Check { on, lines } };
        self.push(Rect::new(0, self.y, self.w, h), kind, Some(action), label);
        self.y += h;
    }

    fn radios(&mut self, group: Group, labels: &[&str]) {
        for (n, label) in labels.iter().enumerate() {
            self.mark(true, self.c.radios[group as usize] == n as u8, label, Action::Radio(group, n as u8));
        }
    }

    fn check(&mut self, check: Check, label: &str) {
        self.mark(false, self.c.checks[check as usize], label, Action::Check(check));
    }

    fn media(&mut self) {
        self.y += 1;
        self.check(Check::Pictures, "&Pictures and Photos");
        self.check(Check::Music, "M&usic");
        self.check(Check::Video, "Vide&o");
    }

    fn field(&mut self, x: i32, id: FieldId, enabled: bool, label: &str) {
        let r = Rect::new(x, self.y, (self.w - x).max(1), 20);
        self.push(r, Kind::Field { id, enabled }, enabled.then_some(Action::Field(id)), label);
        self.y += r.h;
    }

    fn labelled_field(&mut self, label: &str, id: FieldId) {
        self.label(label, 8);
        self.y += 2;
        self.field(0, id, true, label);
    }

    fn combo(&mut self, r: Rect, id: Combo, enabled: bool, label: &str) {
        self.push(r, Kind::Combo { id, enabled }, enabled.then_some(Action::Combo(id)), label);
    }

    /// The footer stays still when the form scrolls. Its anchor is the
    /// unscrolled right edge, even when the form has a vertical scroll bar.
    fn buttons(&mut self, list: &[(&'static str, Action)]) {
        for (i, &(label, action)) in list.iter().enumerate() {
            let right = (list.len() - i) as i32 * 80 - 5;
            let key = match label {
                "Back" => "&Back",
                "Search" => "Sea&rch",
                "Stop" => "&Stop",
                _ => "",
            };
            self.push(Rect::new(-right, 0, 75, 24), Kind::Button { label }, Some(action), key);
        }
    }

    fn category(&mut self, n: u8, title: &'static str, gap: i32) -> bool {
        self.y += gap;
        let open = self.c.open[n as usize];
        let rows = wrap(self.c.bold.as_ref(), title, self.w - 24).len();
        let h = (rows as i32 * LINE + 2).max(23);
        self.push(Rect::new(0, self.y, self.w, h), Kind::Category { title, open }, Some(Action::Category(n)), "");
        self.y += h;
        open
    }

    fn dates(&mut self, custom: bool) {
        let labels = ["Don't remember", "Within the last week", "Past month", "Within the past year", "Specify dates"];
        let index = self.items.len();
        self.radios(Group::Date, &labels[..if custom { 5 } else { 4 }]);
        if self.c.view == View::Documents {
            self.items[index].key = Some('L');
        }
        if custom {
            let on = self.c.radios[Group::Date as usize] == 4;
            self.y += 3;
            self.combo(Rect::new(16, self.y, 113, 21), Combo::DateKind, on, "");
            self.y += 21;
            for (label, id) in [("from", FieldId::From), ("to", FieldId::To)] {
                self.y += 3;
                self.push(
                    Rect::new(16, self.y + 2, 30, LINE),
                    Kind::Text { lines: vec![label.to_string()], bold: false },
                    None,
                    "",
                );
                self.field(49, id, on, "");
            }
        }
    }

    fn advanced(&mut self) {
        let docs = self.c.view == View::DocumentsAdvanced;
        let media = self.c.view == View::MediaAdvanced;
        if docs {
            if self.category(0, "Last time it was modified:", 8) {
                self.dates(false);
            }
            self.labelled_field("All or part of the d&ocument name:", FieldId::Name);
            self.labelled_field("A &word or phrase in the document:", FieldId::Content);
        } else if media {
            self.label("Which t&ype of file?", 4);
            self.y += 2;
            self.media();
            self.labelled_field("All or part of the file &name:", FieldId::Name);
            self.labelled_field("A word or phrase &in the file:", FieldId::Content);
        } else {
            self.labelled_field("All or part &of the file name:", FieldId::Name);
            self.labelled_field("A &word or phrase in the file:", FieldId::Content);
        }
        self.label("&Look in:", 8);
        self.y += 2;
        self.combo(Rect::new(0, self.y, self.w, 22), Combo::LookIn, true, "&Look in:");
        self.y += 22;
        if !docs && self.category(0, "When was it modified?", 8) {
            self.dates(true);
        }
        if self.category(1, "What size is it?", if docs { 8 } else { 3 }) {
            self.radios(
                Group::Size,
                &[
                    "Don't remember",
                    "Small (less than 100 KB)",
                    "Medium (less than 1 MB)",
                    "Large (more than 1 MB)",
                    "Specify size (in KB)",
                ],
            );
            let on = self.c.radios[Group::Size as usize] == 4;
            self.y += 3;
            self.combo(Rect::new(16, self.y, 65, 21), Combo::SizeWay, on, "");
            self.field(86, FieldId::Size, on, "");
            self.y += 1;
        }
        if self.category(2, "More advanced options", 3) {
            if !docs && !media {
                self.words("Type of file:", false, 3);
                self.y += 2;
                self.push(Rect::new(0, self.y, self.w, 22), Kind::FileType, None, "");
                self.y += 22;
            }
            self.check(Check::System, "Search s&ystem folders");
            self.check(Check::Hidden, "Search hidden files and folders");
            self.check(Check::Subfolders, if media { "Search subfolders" } else { "Search s&ubfolders" });
            self.check(Check::Case, "&Case sensitive");
            // There is no tape drive provider in Bevel95.
            self.y += 3;
            let lines = wrap(self.c.font.as_ref(), "Search tape backup", self.w - 19);
            let h = LINE * lines.len() as i32;
            self.push(Rect::new(0, self.y, self.w, h), Kind::Check { on: false, lines }, None, "");
            self.y += h;
        }
    }

    fn searching(&mut self) {
        let c = self.c;
        let title = if c.query_words.is_empty() {
            (if c.media_first { "Searching for digital media..." } else { "Searching for files..." }).to_owned()
        } else {
            format!("Searching for files with \"{}\" in the file name.", c.query_words)
        };
        self.words(&title, true, 0);
        let (system, hidden, subfolders) = c.scope;
        let sub = if subfolders { " and in subfolders" } else { "" };
        let where_ = |on| if on { "Looking in" } else { "Not looking in" };
        self.y += 8;
        for line in [
            if c.media_first {
                "- Looking in digital media folders first, then everywhere else.".to_owned()
            } else {
                format!("- Looking in {}{sub}.", c.looked_in)
            },
            format!("- {} system folders.", where_(system)),
            format!("- {} hidden files and folders.", where_(hidden)),
        ] {
            let lines = wrap(c.font.as_ref(), &line, self.w - 12);
            let h = lines.len() as i32 * LINE;
            self.y += 3;
            self.push(Rect::new(10, self.y, self.w - 10, h), Kind::Text { lines, bold: false }, None, "");
            self.y += h;
        }
        // XP reserves five lines here for changing folder names. Keep
        // the progress track in place without displaying private paths.
        self.y += 3 + 5 * LINE + 10;
        self.push(Rect::new((self.w - 140) / 2, self.y, 140, 13), Kind::Marquee, None, "");
        self.y += 13;
        self.buttons(&[("Stop", Action::Stop)]);
    }

    fn results(&mut self) {
        let c = self.c;
        let back = Some(Action::Go(View::RefineName));
        let title = match c.outcome.results.len() {
            0 => "There were no files found. Do you want to quit searching?".to_owned(),
            1 => "There was one file found. Is it what you wanted?".to_owned(),
            n => format!("There were {n} files found. Did you find what you wanted?"),
        };
        self.words(&title, true, 0);
        if c.outcome.truncated {
            self.words("Some locations or files could not be searched.", false, 8);
        }
        self.link(Id::Arrow, "Yes, finished searching", Some(Action::Finished), 8);
        self.link(Id::Arrow, "Yes, but make future searches faster", None, 8);
        self.words("No, refine this search and...", true, 8);
        self.link(Id::Arrow, "Change file name or keywords", back, 5);
        self.link(Id::Arrow, "Look in more locations", Some(Action::Go(View::RefineLocation)), 5);
        self.link(
            Id::Arrow,
            "Change whether hidden and system files are included",
            Some(Action::Go(View::RefineVisibility)),
            5,
        );
        self.link(Id::NewSearch, "Start a &new search", Some(Action::Go(View::Files)), 10);
        self.buttons(&[("Back", Action::Go(c.back_to))]);
    }

    fn character(&mut self) {
        self.words("Which character would you like to use?", true, 0);
        let top = self.y + 5;
        let lines = wrap(self.c.font.as_ref(), "Rover will help you sniff out what you're looking for.", self.w - 24);
        let h = lines.len() as i32 * LINE;
        let r = Rect::new(0, top, self.w, 266 + h);
        self.push(r, Kind::Box, None, "");
        self.push(Rect::new(12, top + 12, self.w - 24, 25), Kind::Plate("Rover"), None, "");
        self.push(Rect::new((self.w - 80) / 2, top + 100, 80, 80), Kind::Preview, None, "");
        for (x, label) in [(6, "Back"), (self.w - 67, "Next")] {
            self.push(Rect::new(x, top + 190, 60, 24), Kind::Browse(label), None, "");
        }
        self.push(Rect::new(12, top + 224, self.w - 24, h), Kind::Text { lines, bold: false }, None, "");
        self.y = r.bottom() + 6;
        let back = Action::Go(self.c.rover_came_from);
        self.buttons(&[("OK", back), ("Cancel", back)]);
    }

    fn view(&mut self) {
        use Action::Go;
        use Id::Arrow;
        const CRITERIA: &str = "Search by any or all of the criteria below.";
        const ALSO: &str = "You may also want to...";
        let c = self.c;
        match c.view {
            View::Files => {
                self.words("What do you want to search for?", true, 0);
                self.link(Arrow, "&Pictures, music, or video", Some(Go(View::Media)), 8);
                self.link(Arrow, "D&ocuments (word processing, spreadsheet, etc.)", Some(Go(View::Documents)), 5);
                self.link(Arrow, "A&ll files and folders", Some(Go(View::AllFiles)), 5);
                self.link(Arrow, "Computers or people", None, 5);
                self.link(Id::Help, "Information in Help and Support Center", None, 5);
                self.words(ALSO, false, 8);
                self.link(Id::Internet, "Search the Internet", None, 8);
                self.link(Id::Preferences, "Chan&ge preferences", Some(Action::Prefs), 5);
                if !c.prefs.character_off {
                    self.link(Id::TurnOff, "T&urn off animated character", Some(Action::ToggleCharacter), 5);
                }
            }
            View::Documents | View::Media => {
                let next = if c.view == View::Documents {
                    self.words(CRITERIA, true, 0);
                    self.label("&Last time it was modified:", 4);
                    self.dates(false);
                    self.labelled_field("All or part of the d&ocument name:", FieldId::Name);
                    View::DocumentsAdvanced
                } else {
                    self.words("Search for all files of a certain type, or search by type and name.", true, 0);
                    self.media();
                    self.labelled_field("All or part of the f&ile name:", FieldId::Name);
                    View::MediaAdvanced
                };
                self.words(ALSO, false, 8);
                self.link(Id::Preferences, "Use adva&nced search options", Some(Go(next)), 8);
                self.buttons(&[("Back", Go(View::Files)), ("Search", Action::Search)]);
            }
            View::AllFiles | View::MediaAdvanced | View::DocumentsAdvanced => {
                self.words(CRITERIA, true, 0);
                self.advanced();
                let back = match c.view {
                    View::MediaAdvanced => View::Media,
                    View::DocumentsAdvanced => View::Documents,
                    _ => View::Files,
                };
                self.buttons(&[("Back", Go(back)), ("Search", Action::Search)]);
            }
            View::Searching => self.searching(),
            View::Results => self.results(),
            View::RefineName => {
                self.words("What word or words do you remember in the name or contents of the file?", true, 0);
                self.y += 10;
                self.field(0, FieldId::Words, true, "");
                self.radios(Group::Words, &["Only search file names", "Search anywhere in the file"]);
                self.buttons(&[("Back", Go(View::Results)), ("Search", Action::Search)]);
            }
            View::RefineLocation => {
                self.words("In which location do you want to search?", true, 0);
                self.label("&Look in:", 8);
                self.y += 2;
                self.combo(Rect::new(0, self.y, self.w, 22), Combo::LookIn, true, "&Look in:");
                self.y += 22;
                self.buttons(&[("Back", Go(View::Results)), ("Search", Action::Search)]);
            }
            View::RefineVisibility => {
                self.words("What kinds of files do you want to search?", true, 0);
                self.y += 5;
                self.radios(
                    Group::Visibility,
                    &[
                        "Typical - excludes files that are hidden or in system folders",
                        "Expanded - includes all files and folders",
                    ],
                );
                self.buttons(&[("Back", Go(View::Results)), ("Search", Action::Search)]);
            }
            View::Prefs => {
                self.words("How do you want to use Search Companion?", true, 0);
                if c.prefs.character_off {
                    self.link(Arrow, "With an animated &screen character", Some(Action::ToggleCharacter), 8);
                } else {
                    self.link(Arrow, "Without an animated &screen character", Some(Action::ToggleCharacter), 8);
                    self.link(Arrow, "&With a different character", Some(Action::Character), 5);
                }
                self.link(Arrow, "With Indexing Service (for faster local searches)", None, 5);
                self.link(Arrow, "Change files and folders search behavior", None, 5);
                self.link(Arrow, "Change Internet search behavior", None, 5);
                let tips = if c.prefs.balloons_off { "Show balloon ti&ps" } else { "Don't show balloon ti&ps" };
                self.link(Arrow, tips, Some(Action::ToggleBalloons), 5);
                let auto = if c.prefs.autocomplete_off { "Turn AutoComplete &on" } else { "Turn AutoComplete &off" };
                self.link(Arrow, auto, Some(Action::ToggleAutocomplete), 5);
                self.buttons(&[("Back", Go(c.came_from))]);
            }
            View::Character => self.character(),
            View::RoverMenu => {
                self.words("You rang?", true, 0);
                self.words("What would you like to do?", false, 8);
                self.link(Arrow, "&Choose a different animated character", Some(Action::Character), 8);
                self.link(Arrow, "Turn &off the animated character", Some(Action::ToggleCharacter), 5);
                self.link(Arrow, "Do a tric&k", Some(Action::Trick), 5);
                self.buttons(&[("Back", Go(c.rover_came_from))]);
            }
        }
    }
}

impl Companion {
    fn flow(&self, w: i32) -> (Vec<Item>, i32) {
        let mut flow = Flow { c: self, w, y: 0, items: Vec::new() };
        flow.view();
        (flow.items, flow.y)
    }

    /// The view's items. Their number and order do not depend on the width.
    pub(super) fn items(&self) -> Vec<Item> {
        self.flow((self.width - EDGE_W - PANEL_LEFT - PANEL_RIGHT - 2 * PAD_X + 1).max(40)).0
    }

    pub(super) fn layout(&self, area: Rect) -> Laid {
        let sidebar = Rect::new(area.x, area.y, self.width.min(area.w.max(0)), area.h.max(0));
        let w = (sidebar.w - EDGE_W).max(0);
        let title = Rect::new(sidebar.x, sidebar.y, w, pane::XP_HEADER_H.min(sidebar.h));
        let close = Rect::new(title.right() - 21, title.y, 20, 17);
        let top = (title.h + 2).min(sidebar.h);
        let content = Rect::new(sidebar.x, sidebar.y + top, w, sidebar.h - top);
        // When Rover is hidden XP puts the panel at the top, with a 10px
        // margin all round. Otherwise the balloon grows upwards from Rover.
        let hidden = self.prefs.character_off;
        let (left, right, top, bottom) =
            if hidden { (10, 11, 10, 10) } else { (PANEL_LEFT, PANEL_RIGHT, PANEL_TOP, PANEL_BOTTOM) };
        let width = (content.w - left - right).max(0);
        let max_h = (content.h - top - bottom).max(0);
        let inner = (width - 2 * PAD_X + 1).max(0);
        let (mut items, mut total) = self.flow(inner.max(40));
        let buttons = items.iter().any(Item::pinned);
        let warning =
            self.invalid_input && matches!(self.view, View::AllFiles | View::MediaAdvanced | View::DocumentsAdvanced);
        let footer = match self.view {
            View::Searching => 50,
            _ if buttons && warning => 54 + LINE,
            _ if buttons => 54,
            _ => PAD_BOTTOM,
        } + if hidden { 5 } else { 0 };
        let scrolls = total + PAD_TOP + footer > max_h && inner > BAR;
        let footer = if scrolls && !buttons && !hidden { 4 } else { footer };
        let form_w = if scrolls { inner - BAR } else { inner };
        if scrolls {
            (items, total) = self.flow(form_w.max(40));
        }
        let h = (total + PAD_TOP + footer).min(max_h);
        let y = if hidden { content.y + top } else { content.bottom() - bottom - h };
        let bubble = Rect::new(content.x + left, y, width, h);
        let panel = Rect::new(bubble.x + PAD_X, bubble.y + PAD_TOP, form_w, (h - PAD_TOP - footer).max(0));
        let scroll = self.scroll.clamp(0, (total - panel.h).max(0));
        let button_y = bubble.bottom() - 33;
        for item in &mut items {
            if item.pinned() {
                item.rect.x += panel.x + inner;
                item.rect.y += button_y;
                if item.rect.x < panel.x {
                    item.rect.w = (item.rect.right() - panel.x).max(0);
                    item.rect.x = panel.x;
                }
                if item.rect.w < 40 || item.rect.y < bubble.y + 2 {
                    item.rect.w = 0;
                }
            } else {
                item.rect.x += panel.x;
                item.rect.y += panel.y - scroll;
            }
        }
        let notice = warning.then(|| Rect::new(panel.x, button_y - LINE - 4, inner, LINE));
        let bar = (scrolls && panel.h > 2 * BAR + 8).then(|| Rect::new(panel.right(), panel.y, BAR, panel.h));
        let thumb = bar.and_then(|b| {
            let room = b.h - 2 * BAR;
            let len = ((room * panel.h + total / 2) / total.max(1)).clamp(8, room - 1);
            (total > panel.h).then(|| Rect::new(b.x, b.y + BAR + (room - len) * scroll / (total - panel.h), BAR, len))
        });
        let rover = Rect::new(content.x + 40, content.bottom() - 80, 80, 80);
        let speech = Rect::new(bubble.x + 15, bubble.bottom() - 1, 15, 20);
        let drop = self.drop.and_then(|(combo, row)| {
            let from = items.iter().find(|i| i.action == Some(Action::Combo(combo)))?.rect;
            if panel.h == 0 || from.y >= panel.bottom() || from.bottom() <= panel.y {
                return None;
            }
            let rows = self.combo_rows(combo).len() as i32;
            let row_h = row_height(combo);
            let below = (area.bottom() - from.bottom() - 2) / row_h;
            let above = (from.y - area.y - 2) / row_h;
            let up = below < rows && above > below;
            let shown = rows.min(if up { above } else { below });
            if shown < 1 {
                return None;
            }
            let h = shown * row_h + 2;
            let top = (row as i32 - shown + 1).max(0) as usize;
            Some((Rect::new(from.x, if up { from.y - h } else { from.bottom() }, from.w, h), top, combo))
        });
        let balloon = (self.view == View::Character && !self.prefs.balloons_off && self.preview_ms >= 800)
            .then(|| items.iter().find(|i| matches!(i.kind, Kind::Preview)))
            .flatten()
            .filter(|p| p.rect.y >= panel.y && p.rect.bottom() <= panel.bottom())
            .map(|p| Rect::new(p.rect.right() + 2, p.rect.y - 46, 192, 45));
        Laid {
            sidebar,
            title,
            close,
            content,
            bubble,
            panel,
            notice,
            items,
            total,
            scroll,
            bar,
            thumb,
            rover,
            speech,
            drop,
            balloon,
        }
    }

    pub(crate) fn hit(&self, area: Rect, x: i32, y: i32) -> Option<Hit> {
        let l = self.layout(area);
        if l.balloon.is_some_and(|r| r.contains(x, y)) {
            return Some(Hit::Blank);
        }
        if let Some((r, top, combo)) = l.drop
            && r.contains(x, y)
        {
            let row = top + ((y - r.y - 1).max(0) / row_height(combo)) as usize;
            return Some(Hit::Row(row.min(self.combo_rows(combo).len() - 1) as u16));
        }
        if !l.sidebar.contains(x, y) {
            return self.found_hit(area, x, y);
        }
        if l.close.contains(x, y) {
            return Some(Hit::Close);
        }
        if let (Some(bar), Some(thumb)) = (l.bar, l.thumb)
            && bar.contains(x, y)
        {
            return Some(if thumb.contains(x, y) {
                Hit::Thumb
            } else if y < bar.y + BAR {
                Hit::Scroll(-1)
            } else if y >= bar.bottom() - BAR {
                Hit::Scroll(1)
            } else {
                Hit::Scroll(if y < thumb.y { -2 } else { 2 })
            });
        }
        if l.bubble.contains(x, y) {
            let at = l
                .items
                .iter()
                .position(|i| i.action.is_some() && (i.pinned() || l.panel.contains(x, y)) && i.rect.contains(x, y));
            return Some(at.map_or(Hit::Blank, |i| Hit::Item(i as u16)));
        }
        if !self.prefs.character_off && l.rover.contains(x, y) {
            return Some(Hit::Rover);
        }
        Some(Hit::Blank)
    }

    /// The rectangle of a part that acts when the mouse is let go on it.
    pub(crate) fn rect_of(&self, area: Rect, hit: Hit) -> Option<Rect> {
        let l = self.layout(area);
        match hit {
            Hit::Close => Some(l.close),
            Hit::Rover => Some(l.rover),
            Hit::Item(i) => {
                let item = l.items.get(i as usize)?;
                let r = item.rect;
                if item.pinned() {
                    return Some(r);
                }
                let (y0, y1) = (r.y.max(l.panel.y), r.bottom().min(l.panel.bottom()));
                Some(Rect::new(r.x, y0, r.w, (y1 - y0).max(0)))
            }
            Hit::Thumb => l.thumb,
            _ => None,
        }
    }

    pub(crate) fn caret_rect(&self, area: Rect) -> Option<Rect> {
        let field = self.field()?;
        self.layout(area).items.iter().find(|i| matches!(i.kind, Kind::Field { id, .. } if id == field)).map(|i| i.rect)
    }
}
