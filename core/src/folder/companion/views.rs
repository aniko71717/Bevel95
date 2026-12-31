//! What each view holds, top to bottom (`VIEWS` in search-panel.uc.js), and where it all goes.

use super::*;
use crate::folder::pane;

const LINE: i32 = 14;
const ROW: i32 = 17;

#[derive(Clone, Debug)]
pub(super) enum Kind {
    Text {
        lines: Vec<String>,
        bold: bool,
    },
    /// A row with a 16-pixel picture (`sc-linkrow`).
    Link {
        icon: Option<Id>,
        lines: Vec<String>,
        bold: bool,
    },
    Check {
        on: bool,
        lines: Vec<String>,
        bold: bool,
    },
    Radio {
        on: bool,
        lines: Vec<String>,
        bold: bool,
    },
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
    Result {
        n: usize,
        icon: Id,
        name: String,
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
}

pub(super) struct Laid {
    pub sidebar: Rect,
    pub title: Rect,
    pub close: Rect,
    pub content: Rect,
    pub panel: Rect,
    /// In window coordinates, scrolled; they show only inside `panel`.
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
    fn push(&mut self, rect: Rect, kind: Kind, action: Option<Action>) {
        self.items.push(Item { rect, kind, action });
    }

    fn gap(&mut self, h: i32) {
        self.y += h;
    }

    fn words(&mut self, text: &str, bold: bool, below: i32) {
        let font = if bold { self.c.bold.as_ref() } else { self.c.font.as_ref() };
        let lines = wrap(font, text, self.w);
        let h = lines.len() as i32 * LINE;
        self.push(Rect::new(0, self.y, self.w, h), Kind::Text { lines, bold }, None);
        self.y += h + below;
    }

    fn title(&mut self, text: &str) {
        self.words(text, true, 6);
    }

    fn divider(&mut self, text: &str) {
        self.gap(8);
        self.words(text, false, 4);
    }

    fn link(&mut self, icon: Option<Id>, text: &str, action: Action) {
        let lines = wrap(self.c.font.as_ref(), text, self.w - 22);
        let h = (lines.len() as i32 * LINE).max(16);
        self.push(Rect::new(0, self.y + 2, self.w, h), Kind::Link { icon, lines, bold: false }, Some(action));
        self.y += h + 4;
    }

    /// A check box or radio button with its label; the label is bold while chosen.
    fn mark(&mut self, radio: bool, on: bool, text: &str, action: Action) {
        let bold = on;
        let font = if bold { self.c.bold.as_ref() } else { self.c.font.as_ref() };
        let lines = wrap(font, text, self.w - 17);
        let h = (lines.len() as i32 * LINE).max(15);
        let kind = if radio { Kind::Radio { on, lines, bold } } else { Kind::Check { on, lines, bold } };
        self.push(Rect::new(0, self.y, self.w, h), kind, Some(action));
        self.y += h + 1;
    }

    fn radios(&mut self, group: Group, labels: &[&str]) {
        for (n, label) in labels.iter().enumerate() {
            self.mark(true, self.c.radios[group as usize] == n as u8, label, Action::Radio(group, n as u8));
        }
    }

    fn check(&mut self, check: Check, label: &str) {
        self.mark(false, self.c.checks[check as usize], label, Action::Check(check));
    }

    fn field(&mut self, r: Rect, id: FieldId, enabled: bool) {
        self.push(r, Kind::Field { id, enabled }, enabled.then_some(Action::Field(id)));
    }

    fn labelled_field(&mut self, label: &str, id: FieldId) {
        self.gap(5);
        self.words(label, false, 2);
        self.field(Rect::new(0, self.y, self.w, 21), id, true);
        self.y += 23;
    }

    fn combo(&mut self, r: Rect, id: Combo, enabled: bool) {
        self.push(r, Kind::Combo { id, enabled }, enabled.then_some(Action::Combo(id)));
    }

    /// 75 x 23 buttons at the right (`sc-btnrow`).
    fn buttons(&mut self, list: &[(&'static str, Action)]) {
        self.gap(10);
        let mut x = self.w - (list.len() as i32 * 81 - 6);
        for &(label, action) in list {
            self.push(Rect::new(x, self.y, 75, 23), Kind::Button { label }, Some(action));
            x += 81;
        }
        self.y += 23;
    }

    fn toggle_character(&mut self, icon: Id) {
        let label =
            if self.c.prefs.character_off { "Turn on animated character" } else { "Turn off animated character" };
        self.link(Some(icon), label, Action::ToggleCharacter);
    }

    fn file_fields(&mut self) {
        self.labelled_field("All or part of the file name:", FieldId::Name);
        self.labelled_field("A word or phrase in the file:", FieldId::Content);
        self.gap(5);
        self.words("Look in:", false, 2);
        self.combo(Rect::new(0, self.y, self.w, 22), Combo::LookIn, true);
        self.y += 28;
    }

    fn category(&mut self, n: u8, title: &'static str) -> bool {
        let open = self.c.open[n as usize];
        self.push(Rect::new(0, self.y + 4, self.w, 19), Kind::Category { title, open }, Some(Action::Category(n)));
        self.y += 25;
        open
    }

    fn criteria(&mut self) {
        if self.category(0, "When was it modified?") {
            self.radios(
                Group::Date,
                &["Don't remember", "Within the last week", "Past month", "Within the past year", "Specify dates"],
            );
            let on = self.c.radios[Group::Date as usize] == 4;
            self.gap(3);
            self.combo(Rect::new(17, self.y, 135, 22), Combo::DateKind, on);
            self.y += 27;
            for (label, id) in [("from", FieldId::From), ("to", FieldId::To)] {
                self.push(
                    Rect::new(17, self.y + 3, 25, LINE),
                    Kind::Text { lines: vec![label.to_string()], bold: false },
                    None,
                );
                self.field(Rect::new(48, self.y, 104, 21), id, on);
                self.y += 24;
            }
        }
        if self.category(1, "What size is it?") {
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
            self.gap(2);
            self.combo(Rect::new(17, self.y, 80, 22), Combo::SizeWay, on);
            self.field(Rect::new(101, self.y, 50, 21), FieldId::Size, on);
            self.y += 24;
        }
        if self.category(2, "More advanced options") {
            self.check(Check::System, "Search system folders");
            self.check(Check::Hidden, "Search hidden files and folders");
            self.check(Check::Subfolders, "Search subfolders");
            self.check(Check::Case, "Case sensitive");
            self.check(Check::Tape, "Search tape backup");
        }
    }

    fn view(&mut self) {
        use Action::{Go, Inert};
        const ARROW: Option<Id> = Some(Id::Arrow);
        let c = self.c;
        match c.view {
            View::Main => {
                self.title("What are you looking for?");
                self.words("Type your question below. For best results, use complete sentences.", false, 8);
                self.field(Rect::new(0, self.y, self.w, 52), FieldId::Query, true);
                self.y += 60;
                self.words("Sample question:", false, 4);
                self.link(ARROW, "Buy a book online", Inert);
                self.divider("You may also want to...");
                self.link(Some(Id::SearchComputer), "Search this computer for files", Go(View::Files));
                self.link(Some(Id::Preferences), "Change preferences", Action::Prefs);
                self.toggle_character(Id::TurnOff);
                self.buttons(&[("Search", Action::Search)]);
            }
            View::Files => {
                self.title("What do you want to search for?");
                self.link(ARROW, "Pictures, music, or video", Go(View::Media));
                self.link(ARROW, "Documents (word processing, spreadsheet, etc.)", Go(View::Documents));
                self.link(ARROW, "All files and folders", Go(View::AllFiles));
                self.link(ARROW, "Computers or people", Go(View::Computers));
                self.link(Some(Id::Help), "Information in Help and Support Center", Inert);
                self.divider("You may also want to...");
                self.link(Some(Id::Internet), "Search the Internet", Go(View::Internet));
                self.link(Some(Id::Preferences), "Change preferences", Action::Prefs);
                self.link(Some(Id::Learn), "Learn more about Search Companion", Inert);
                self.toggle_character(Id::TurnOff);
            }
            View::AllFiles => {
                self.title("Search by any or all of the criteria below.");
                self.file_fields();
                self.criteria();
                self.buttons(&[("Back", Go(View::Files)), ("Search", Action::Search)]);
            }
            View::Documents => {
                self.title("Search by any or all of the criteria below.");
                self.words("Last time it was modified:", false, 2);
                self.radios(
                    Group::Date,
                    &["Don't remember", "Within the last week", "Past month", "Within the past year"],
                );
                self.labelled_field("All or part of the document name:", FieldId::Name);
                self.divider("You may also want to...");
                self.link(Some(Id::Preferences), "Use advanced search options", Go(View::AllFiles));
                self.buttons(&[("Back", Go(View::Files)), ("Search", Action::Search)]);
            }
            View::Media => {
                self.title("Search by any or all of the criteria below.");
                self.words("Which type of file?", false, 4);
                self.check(Check::Pictures, "Pictures and Photos");
                self.check(Check::Music, "Music");
                self.check(Check::Video, "Video");
                self.file_fields();
                self.criteria();
                self.buttons(&[("Back", Go(View::Files)), ("Search", Action::Search)]);
            }
            View::Searching => {
                self.words(&format!("Searching for files with \"{}\" in the file name.", c.query_words), true, 8);
                self.push(Rect::new(0, self.y, self.w, 13), Kind::Marquee, None);
                self.y += 13 + 12;
                let sub = if c.checks[Check::Subfolders as usize] { " and in subfolders" } else { "" };
                let not = |on: bool| if on { "Looking in" } else { "Not looking in" };
                for line in [
                    format!("- Looking in {}{sub}.", c.looked_in),
                    format!("- {} system folders.", not(c.checks[Check::System as usize])),
                    format!("- {} hidden files and folders.", not(c.checks[Check::Hidden as usize])),
                ] {
                    self.words(&line, false, 6);
                }
                self.buttons(&[("Stop", Action::Stop)]);
            }
            View::Results => {
                let n = c.outcome.results.len();
                let back = Go(c.back_to);
                if n > 0 {
                    let s = if n == 1 { "" } else { "s" };
                    let was = if n == 1 { "was" } else { "were" };
                    self.title(&format!("There {was} {n} file{s} found. Did you find what you wanted?"));
                    if c.outcome.truncated {
                        self.words("The search stopped at its limit: there may be more.", false, 4);
                    }
                    self.link(ARROW, "Yes, finished searching", Action::Finished);
                    self.link(ARROW, "Yes, but make future searches faster", Go(View::Indexing));
                    self.divider("No, refine this search and...");
                } else {
                    self.title("There were no files found that match your search criteria.");
                    if c.outcome.truncated {
                        self.words("The search stopped at its limit before it had looked everywhere.", false, 4);
                    }
                    self.words("What would you like to do?", false, 8);
                }
                self.link(ARROW, "Change file name or keywords", back);
                self.link(ARROW, "Look in more locations", back);
                self.link(ARROW, "Change whether hidden and system files are included", back);
                self.link(Some(Id::NewSearch), "Start a new search", Go(View::Files));
                if n > 0 {
                    self.divider("Results:");
                    for (i, found) in c.outcome.results.iter().enumerate() {
                        let icon = if found.folder { Id::Documents } else { Id::File };
                        self.push(
                            Rect::new(0, self.y, self.w, ROW),
                            Kind::Result { n: i, icon, name: found.name.clone() },
                            Some(Action::Result(i as u16)),
                        );
                        self.y += ROW;
                    }
                    if let Some(found) = c.selected.and_then(|i| c.outcome.results.get(i)) {
                        self.gap(4);
                        if let Some(parent) = found.path.parent() {
                            self.words(&format!("In {}", parent.display()), false, 2);
                        }
                        self.link(ARROW, "Open", Action::OpenResult);
                        self.link(ARROW, "Open containing folder", Action::OpenResultFolder);
                    }
                }
                self.buttons(&[("Back", back)]);
            }
            View::Computers => {
                self.title("What are you looking for?");
                self.link(ARROW, "A computer on the network", Inert);
                self.link(ARROW, "People in your address book", Inert);
                self.divider("You may also want to...");
                self.link(Some(Id::SearchComputer), "Search the Internet", Go(View::Internet));
                self.buttons(&[("Back", Go(View::Files))]);
            }
            View::Prefs => {
                self.title("How do you want to use Search Companion?");
                self.toggle_character(Id::Arrow);
                self.link(ARROW, "With a different character", Action::Character);
                self.link(ARROW, "Without Indexing Service", Go(View::Indexing));
                self.link(ARROW, "Change files and folders search behavior", Go(View::Behavior));
                self.link(ARROW, "Change Internet search behavior", Go(View::InternetBehavior));
                self.link(
                    ARROW,
                    if c.prefs.balloons_off { "Show balloon tips" } else { "Don't show balloon tips" },
                    Action::ToggleBalloons,
                );
                self.link(
                    ARROW,
                    if c.prefs.autocomplete_off { "Turn AutoComplete on" } else { "Turn AutoComplete off" },
                    Action::ToggleAutocomplete,
                );
                self.buttons(&[("Back", Go(c.came_from))]);
            }
            View::Character => {
                self.title("Which character would you like to use?");
                let back = Go(c.rover_came_from);
                let top = self.y;
                let boxed = self.items.len();
                self.push(Rect::new(0, top, self.w, 0), Kind::Box, None);
                self.push(Rect::new(9, top + 9, self.w - 18, 22), Kind::Plate("Rover"), None);
                self.push(Rect::new((self.w - 64) / 2, top + 41, 64, 64), Kind::Preview, None);
                let x = (self.w - 156) / 2;
                self.push(Rect::new(x, top + 115, 75, 23), Kind::Button { label: "Back" }, Some(back));
                self.push(Rect::new(x + 81, top + 115, 75, 23), Kind::Button { label: "Next" }, Some(Inert));
                let lines =
                    wrap(c.font.as_ref(), "Rover will help you sniff out what you're looking for.", self.w - 18);
                let h = lines.len() as i32 * LINE;
                self.push(Rect::new(9, top + 148, self.w - 18, h), Kind::Text { lines, bold: false }, None);
                self.items[boxed].rect.h = 148 + h + 10;
                self.y = top + 148 + h + 10;
                self.gap(-4);
                self.buttons(&[("OK", back), ("Cancel", back)]);
            }
            View::Indexing => {
                self.title("Indexing Service");
                self.words("When Indexing Service is enabled, the files on your computer are indexed and maintained while your computer is idle so you can perform faster searches.", false, 8);
                self.title("Indexing Service is currently enabled.");
                self.words("Do you want to enable Indexing Service?", false, 8);
                self.radios(Group::Indexing, &["Yes, enable Indexing Service.", "No, do not enable Indexing Service."]);
                self.divider("You may also want to...");
                self.link(Some(Id::Index), "Change Indexing Service settings (Advanced)", Inert);
                self.link(Some(Id::Help), "Learn more about Indexing Service", Inert);
                self.buttons(&[("OK", Inert), ("Cancel", Go(View::Prefs))]);
            }
            View::Behavior => {
                self.title("Choose the default files and folders search behavior.");
                self.radios(Group::Behavior, &[
                    "Standard - includes step-by-step options that help you refine your search",
                    "Advanced - includes options to manually enter search criteria. Recommended for advanced users only",
                ]);
                self.buttons(&[("OK", Inert), ("Cancel", Go(View::Prefs))]);
            }
            View::InternetBehavior => {
                self.title("Internet Search Behavior");
                self.words("How do you want to search the Internet?", false, 8);
                self.radios(Group::InternetHow, &[
                    "With Search Companion - provides task suggestions and automatically sends your search to other search engines",
                    "With Classic Internet search",
                ]);
                self.gap(5);
                self.words("Select the default search engine:", false, 2);
                self.combo(Rect::new(0, self.y, self.w, 22), Combo::Engine, true);
                self.y += 22;
                self.buttons(&[("OK", Inert), ("Cancel", Go(View::Prefs))]);
            }
            View::Internet => {
                self.title("What would you like to do?");
                for label in [
                    "Find a legal document",
                    "Find software reviews, instructions, etc.",
                    "Automatically send your search to other search engines",
                    "Highlight words on the results page",
                ] {
                    self.link(ARROW, label, Inert);
                }
                self.divider("Change current search:");
                self.field(Rect::new(0, self.y, self.w, 36), FieldId::Change, true);
                self.y += 42;
                self.link(Some(Id::NewSearch), "Start a new search", Inert);
                self.buttons(&[("Back", Go(View::Files)), ("Search", Inert)]);
            }
            View::RoverMenu => {
                self.title("You rang?");
                self.words("What would you like to do?", false, 8);
                self.link(ARROW, "Choose a different animated character", Action::Character);
                self.toggle_character(Id::Arrow);
                self.link(ARROW, "Do a trick", Action::Trick);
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

    /// The view's items; their number and order do not depend on the width.
    pub(super) fn items(&self) -> Vec<Item> {
        self.flow(self.width - EDGE_W - PANEL_LEFT - PANEL_RIGHT - 2 * PAD_X).0
    }

    /// Everything's place when the folder window's middle is `area`.
    pub(super) fn layout(&self, area: Rect) -> Laid {
        let sidebar = Rect::new(area.x, area.y, self.width.min(area.w.max(0)), area.h);
        // The header and close button where `pane::layout_xp` puts the Folders bar's.
        let w = (sidebar.w - EDGE_W).max(0);
        let title = Rect::new(sidebar.x, sidebar.y, w, pane::XP_HEADER_H.min(sidebar.h));
        let close = Rect::new(title.right() - 21, title.y, 20, 17);
        // Under the header's line and white row.
        let top = (title.h + 2).min(sidebar.h);
        let content = Rect::new(sidebar.x, sidebar.y + top, w, sidebar.h - top);
        let width = (content.w - PANEL_LEFT - PANEL_RIGHT).max(0);
        let max = (content.h - PANEL_BOTTOM - PANEL_TOP).max(0);
        let inner = (width - 2 * PAD_X).max(40);
        let (mut items, mut h) = self.flow(inner);
        let scrolls = h + PAD_TOP + PAD_BOTTOM > max;
        if scrolls {
            (items, h) = self.flow((inner - (BAR - PAD_X + 4)).max(40));
        }
        let total = h + PAD_TOP + PAD_BOTTOM;
        let panel_h = total.min(max);
        let panel = Rect::new(content.x + PANEL_LEFT, content.bottom() - PANEL_BOTTOM - panel_h, width, panel_h);
        let scroll = self.scroll.clamp(0, (total - panel_h).max(0));
        for item in &mut items {
            item.rect.x += panel.x + PAD_X;
            item.rect.y += panel.y + PAD_TOP - scroll;
        }
        let bar = (scrolls && panel_h > 2 * BAR + 16)
            .then(|| Rect::new(panel.right() - BAR - 1, panel.y + 8, BAR, panel_h - 16));
        let thumb = bar.and_then(|b| {
            let room = b.h - 2 * BAR;
            let len = (room * panel_h / total.max(1)).max(8);
            (room > len).then(|| Rect::new(b.x, b.y + BAR + (room - len) * scroll / (total - panel_h).max(1), BAR, len))
        });
        let rover = Rect::new(content.x + 50, content.bottom() - 80, 80, 80);
        let speech = Rect::new(content.x + 40, content.bottom() - 87, 15, 20);
        let drop = self.drop.and_then(|(combo, row)| {
            let from = items.iter().find(|i| i.action == Some(Action::Combo(combo)))?.rect;
            let rows = self.combo_rows(combo).len() as i32;
            let below = (area.bottom() - from.bottom() - 4) / ROW;
            let above = (from.y - area.y - 4) / ROW;
            let up = below < rows && above > below;
            let shown = rows.min(if up { above } else { below }).max(1);
            let h = shown * ROW + 4;
            let top = (row as i32 - shown + 1).max(0) as usize;
            Some((Rect::new(from.x, if up { from.y - h } else { from.bottom() }, from.w, h), top, combo))
        });
        let balloon = (self.view == View::Character && !self.prefs.balloons_off)
            .then(|| items.iter().find(|i| matches!(i.kind, Kind::Preview)))
            .flatten()
            .map(|p| Rect::new(p.rect.right() + 6, p.rect.y - 2, 180, 48));
        Laid { sidebar, title, close, content, panel, items, total, scroll, bar, thumb, rover, speech, drop, balloon }
    }

    pub(crate) fn hit(&self, area: Rect, x: i32, y: i32) -> Option<Hit> {
        let l = self.layout(area);
        if let Some((r, top, combo)) = l.drop
            && r.contains(x, y)
        {
            let row = top + ((y - r.y - 2).max(0) / ROW) as usize;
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
        if l.panel.contains(x, y) {
            let at = l.items.iter().position(|i| i.action.is_some() && i.rect.contains(x, y));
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
                let r = l.items.get(i as usize)?.rect;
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
