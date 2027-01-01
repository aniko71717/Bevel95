//! The folder window's side of the Search Companion: what the platform calls, and how presses and
//! keys reach the sidebar (`companion`).

use super::companion::{Ask, Companion, Hit, Job, Places, Prefs, Today};
use super::explorer::Tool;
use super::menus::Command;
use super::{FolderWindow, Part, menus};
use crate::fb::Icon;
use crate::kit::{Effect, Key, Mods, Press};
use crate::text::Fonts;
use crate::theme::Era;

impl FolderWindow {
    pub fn search_open(&self) -> bool {
        self.companion.is_some()
    }

    pub fn companion(&self) -> Option<&Companion> {
        self.companion.as_deref()
    }

    /// Opens the sidebar (XP's window only: the toolbar's Search is XP's). It takes the tree's
    /// side of the window.
    pub fn open_search(&mut self, places: Places, today: Today, prefs: Prefs) {
        if !self.xp
            || self.is_seven()
            || self.view.renaming().is_some()
            || self.era != Era::Win2000
            || self.companion.is_some()
        {
            return;
        }
        if self.tree_shown {
            self.show_tree(false);
        }
        self.slow_rename = None;
        self.first_press = None;
        let mut c = Companion::new(places, today, prefs);
        if let (Some(regular), Some(bold)) = (&self.font, &self.bold) {
            c.set_fonts(&Fonts { regular, bold });
        }
        c.focus_query();
        self.companion = Some(Box::new(c));
        self.field.blur();
        self.list = None;
        self.tree_focus = false;
        self.update_checked();
        self.fit();
    }

    /// Closes it (a search still running stops).
    pub fn close_search(&mut self) {
        if let Some(mut c) = self.companion.take() {
            c.cancel();
            self.ask = None;
            self.pressed = None;
            self.update_checked();
            self.fit();
        }
        self.search_sync();
    }

    /// The toolbar's buttons drawn pushed in: Folders while the tree shows, Search while the
    /// sidebar does.
    pub(super) fn update_checked(&mut self) {
        self.bar.checked.clear();
        if self.tree_shown && self.era == Era::Win2000 {
            self.bar.checked.push(Tool::Folders);
        }
        if self.companion.is_some() {
            self.bar.checked.push(Tool::Search);
        }
    }

    pub fn set_search_places(&mut self, places: Places) {
        if let Some(c) = &mut self.companion {
            c.set_places(places);
        }
    }

    /// The results hide the folder. No command on its files may go through, even by
    /// keyboard shortcut, while another list occupies their place.
    pub fn companion_allows(&self, command: Command) -> bool {
        !self.results_on
            || matches!(
                command,
                Command::Back
                    | Command::Up
                    | Command::StatusBar
                    | Command::ToggleTree
                    | Command::Close
                    | Command::AboutWindows
                    | Command::HelpAndSupport
            )
    }

    pub fn companion_menu(&self, rows: &mut [menus::Row]) {
        if !self.results_on {
            return;
        }
        for row in rows {
            if row.sub.is_some() || row.command.is_some_and(|cmd| !self.companion_allows(cmd)) {
                row.entry.disabled = true;
                row.command = None;
                row.sub = None;
            } else if matches!(row.command, Some(Command::Back | Command::Up)) {
                row.entry.disabled = false;
            }
        }
    }

    /// A part of the sidebar was clicked (`Part::Companion`): carries it out. Then
    /// `take_search_ask` and `take_search_job` hold what is left for the platform.
    pub fn search_results_shown(&self) -> bool {
        self.results_on
    }

    /// Back or Up while the results show: the window's own view again, the sidebar at its start.
    pub fn leave_results(&mut self) {
        if let Some(c) = &mut self.companion {
            c.leave_results();
        }
        self.search_sync();
    }

    /// A new place takes over (`show_place`).
    pub(super) fn hide_results(&mut self) {
        if let Some(c) = &mut self.companion
            && c.shown
        {
            c.leave_results();
        }
        self.search_sync();
    }

    /// Brings the address, the toolbar and the files' selection in step with the results.
    pub(super) fn search_sync(&mut self) {
        let on = self.companion.as_ref().is_some_and(|c| c.shown);
        if on == self.results_on {
            return;
        }
        self.results_on = on;
        self.ask = None;
        self.caption_changed = true;
        if on {
            self.address_before = self.field.edit.text.clone();
            self.field.show(RESULTS);
            // Nothing out of sight stays selected (Delete must not reach it).
            self.view.select_only(None);
        } else {
            let address = std::mem::take(&mut self.address_before);
            self.field.show(&address);
        }
        self.update_grayed();
    }

    /// The window's name as shown (the task button's too).
    pub fn shown_title(&self) -> &str {
        if self.results_on { RESULTS } else { &self.title }
    }

    pub(super) fn shown_icon(&self) -> &Icon {
        if self.results_on { results_icon(false) } else { &self.icon }
    }

    pub(super) fn shown_place_icon(&self) -> Option<&Icon> {
        if self.results_on { Some(results_icon(false)) } else { self.place_icon.as_ref() }
    }

    /// The window's small and large icons.
    pub fn caption_icons(&self) -> (Icon, Icon) {
        if self.results_on {
            (results_icon(false).clone(), results_icon(true).clone())
        } else {
            (self.icon.clone(), self.icon.clone())
        }
    }

    /// Whether the name or icon changed since this was last asked.
    pub fn take_caption_change(&mut self) -> bool {
        std::mem::take(&mut self.caption_changed)
    }

    pub fn companion_activate(&mut self, hit: Hit) {
        let area = self.outer_area();
        let Some(c) = &mut self.companion else { return };
        match c.activate(hit, area) {
            Ask::Close => self.close_search(),
            Ask::Nothing => {}
            ask => self.ask = Some(ask),
        }
        self.search_sync();
    }

    /// A file or folder to open or show.
    pub fn take_search_ask(&mut self) -> Option<Ask> {
        self.ask.take()
    }

    /// A search to run on a thread.
    pub fn take_search_job(&mut self) -> Option<Job> {
        self.companion.as_mut()?.take_job()
    }

    pub fn search_job_failed(&mut self) {
        if let Some(c) = &mut self.companion {
            c.job_failed();
        }
    }

    pub fn search_prefs(&self) -> Option<Prefs> {
        self.companion.as_ref().map(|c| c.prefs)
    }

    pub fn search_needs_tick(&self) -> bool {
        self.companion.as_ref().is_some_and(|c| c.needs_tick())
    }

    /// `ms` passed. True: draw again.
    pub fn search_tick(&mut self, ms: u32) -> bool {
        self.companion.as_mut().is_some_and(|c| c.tick(ms))
    }

    pub(super) fn companion_press(&mut self, hit: Hit, x: i32, y: i32) -> Press<Part> {
        let area = self.outer_area();
        self.slow_rename = None;
        self.first_press = None;
        let shift = self.mods.shift;
        let Some(c) = &mut self.companion else { return Press::Done };
        self.field.blur();
        self.list = None;
        self.tree_focus = false;
        match c.press(hit, x, y, shift, area) {
            Some(Press::Hold(h)) => Press::Hold(Part::Companion(h)),
            Some(Press::Act(h)) => Press::Act(Part::Companion(h)),
            Some(Press::Grab(h, value)) => Press::Grab(Part::Companion(h), value),
            _ => Press::Done,
        }
    }

    pub(super) fn companion_double(&mut self, hit: Hit) -> Option<Vec<Effect<Part>>> {
        match self.companion.as_mut()?.double_click(hit)? {
            Ask::Nothing | Ask::Close => Some(Vec::new()),
            ask => {
                self.ask = Some(ask);
                Some(vec![Effect::Activate(Part::CompanionAsked)])
            }
        }
    }

    pub(super) fn companion_access(&mut self, key: Key) -> Option<Vec<Effect<Part>>> {
        if self.view.renaming().is_some() {
            return None;
        }
        let Key::Other(v) = key else { return None };
        let area = self.outer_area();
        let ask = self.companion.as_mut()?.access_key(area, char::from_u32(v as u32)?)?;
        self.slow_rename = None;
        self.first_press = None;
        self.field.blur();
        self.list = None;
        match ask {
            Ask::Close => self.close_search(),
            Ask::Nothing => (),
            _ => self.ask = Some(ask),
        }
        self.search_sync();
        Some(vec![Effect::Activate(Part::CompanionAsked)])
    }

    /// Every key is the sidebar's while it has the keyboard: Delete in a text box must never
    /// reach the files. `None`: it has not.
    pub(super) fn companion_key(&mut self, key: Key, mods: Mods) -> Option<Vec<Effect<Part>>> {
        let area = self.outer_area();
        // While the results cover the files, the files get no key but the way out (Backspace).
        let covered = self.results_on && !self.field.focused && !matches!(key, Key::Other(0x08));
        let c = self.companion.as_mut().filter(|c| c.has_keyboard() || covered)?;
        if key == Key::Modifier {
            return None;
        }
        let (mut effects, ask) = c.key::<Part>(area, key, mods);
        let dispatch = ask != Ask::Nothing || matches!(key, Key::Enter | Key::Space | Key::Escape);
        match ask {
            Ask::Close => self.close_search(),
            Ask::Nothing => (),
            _ => self.ask = Some(ask),
        }
        if dispatch {
            effects.push(Effect::Activate(Part::CompanionAsked));
        }
        self.search_sync();
        Some(effects)
    }
}

const RESULTS: &str = "Search Results";

fn results_icon(large: bool) -> &'static Icon {
    use std::sync::OnceLock;
    static ICONS: OnceLock<(Icon, Icon)> = OnceLock::new();
    let (small, big) = ICONS.get_or_init(super::companion::results_icons);
    if large { big } else { small }
}
