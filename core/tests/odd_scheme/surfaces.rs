//! The windows of the 95, 98 and 2000 looks that no golden scene shows, each painted once for the odd
//! scheme's test.

use bevel_core::fb::Framebuffer;
use bevel_core::kit::Form;
use bevel_core::text::Fonts;
use bevel_core::theme::{Era, Theme};

use super::super::{Scene, icon, load_font};

fn painted<F: Form>(mut w: F, theme: &Theme, fonts: &Fonts) -> Framebuffer {
    w.layout(fonts);
    let (width, height) = w.size();
    let mut fb = Framebuffer::new(width, height, 0);
    w.paint(&mut fb, theme, fonts);
    fb
}

/// One look's windows.
pub fn of(theme: &Theme, era: Era) -> Vec<Scene> {
    let (regular, bold) = (load_font(theme, false), load_font(theme, true));
    let fonts = Fonts { regular: &regular, bold: &bold };
    let mut out = Vec::new();
    let mut add = |name: &str, image: Framebuffer| {
        out.push(Scene { section: "", name: format!("{}-{name}", theme.slug), caption: "", image });
    };
    date_time(&mut add, theme, era, &fonts);
    notepad(&mut add, theme, era, &fonts);
    help(&mut add, theme, era, &fonts);
    games(&mut add, theme, era, &fonts);
    mouse(&mut add, theme, era, &fonts);
    if era != Era::Win95 {
        mail(&mut add, theme, &fonts);
        browser(&mut add, theme, era, &fonts);
    }
    {
        use bevel_core::paint_app::dialogs::PaintDialog;
        add("paint-zoom", painted(PaintDialog::custom_zoom(era, 1), theme, &fonts));
        add("paint-flip", painted(PaintDialog::flip_rotate(era), theme, &fonts));
        add("paint-attributes", painted(PaintDialog::attributes(era, (640, 480)), theme, &fonts));
    }
    add("rename-warning", painted(bevel_core::rename_warning::RenameWarning::new(era, true), theme, &fonts));
    add("scheme-save", painted(bevel_core::display::scheme::SchemeDialog::new(None), theme, &fonts));
    out
}

type Add<'a> = dyn FnMut(&str, Framebuffer) + 'a;

fn date_time(add: &mut Add, theme: &Theme, era: Era, fonts: &Fonts) {
    use bevel_core::datetime::{DateTime, DateTimeWindow, Moment, Part};
    let shown = Moment { year: 2026, month: 11, day: 16, hour: 14, minute: 0, second: 0 };
    for (name, focus) in [("datetime", Part::Ok), ("datetime-month", Part::Month)] {
        let mut d = DateTime::new(era, shown, "Pacific Standard Time".to_string());
        d.focus = focus;
        d.show_keys = true;
        add(name, painted(DateTimeWindow::new(d, fonts), theme, fonts));
    }
    let mut d = DateTime::new(era, shown, "Pacific Standard Time".to_string());
    d.show_page(1);
    add("datetime-zone", painted(DateTimeWindow::new(d.clone(), fonts), theme, fonts));
    d.open_zones();
    add("datetime-zone-list", painted(DateTimeWindow::new(d, fonts), theme, fonts));
}

fn notepad(add: &mut Add, theme: &Theme, era: Era, fonts: &Fonts) {
    use bevel_core::notepad::find::{FindDialog, Search};
    use bevel_core::notepad::goto::GoToDialog;
    use bevel_core::notepad::window::NotepadWindow;
    let mut w = NotepadWindow::new(era, icon(&super::super::DOCUMENT, 1));
    w.layout(fonts);
    let text = bevel_core::notepad::encoding::decode(b"A line of a letter.\r\nAnother one.", &bevel_core::notepad::encoding::Ansi::cp1252());
    w.opened(text, "C:\\letter.txt");
    add("notepad-typed", painted(w, theme, fonts));
    let last = Search { what: "letter".into(), match_case: false, down: true };
    add("notepad-find", painted(FindDialog::new(era, &last), theme, fonts));
    if era == Era::Win2000 {
        add("notepad-replace-odd", painted(FindDialog::new_replace(era, &last, "card"), theme, fonts));
        add("notepad-goto-odd", painted(GoToDialog::new(era, false, 12), theme, fonts));
    }
}

fn help(add: &mut Add, theme: &Theme, era: Era, fonts: &Fonts) {
    let book = bevel_core::calculator::help::catalog(era);
    if era == Era::Win95 {
        use bevel_core::help::winhelp::{HelpTab, HelpTopics};
        add("help-contents", painted(HelpTopics::new(era, book.clone(), HelpTab::Contents), theme, fonts));
        add("help-index", painted(HelpTopics::new(era, book.clone(), HelpTab::Index), theme, fonts));
        add("help-article", painted(HelpTopics::article(era, book, 1).expect("a topic"), theme, fonts));
        return;
    }
    use bevel_core::html_help::commands::CommandDialog;
    use bevel_core::html_help::{HtmlHelp, Tab, topics::TopicsFound};
    for (name, tab) in [("help-contents", Tab::Contents), ("help-index", Tab::Index), ("help-search", Tab::Search)] {
        add(name, painted(HtmlHelp::new(era, book.clone(), tab), theme, fonts));
    }
    add("help-find", painted(CommandDialog::find(era), theme, fonts));
    add("help-print", painted(CommandDialog::print(era), theme, fonts));
    let found = vec![(0, "Adding numbers".to_string()), (1, "Copying a result".to_string())];
    add("help-topics-found", painted(TopicsFound::new(era, "Calculator".into(), found), theme, fonts));
}

fn games(add: &mut Add, theme: &Theme, era: Era, fonts: &Fonts) {
    use bevel_core::solitaire::choices::Choices;
    use bevel_core::solitaire::form::SolitaireWindow;
    use bevel_core::solitaire::game::{Game, Rules};
    use bevel_core::solitaire::settings::Settings;
    add("solitaire", painted(SolitaireWindow::new(era, Game::new(1, Rules::default()), 0, true, false), theme, fonts));
    add("solitaire-options", painted(Choices::options(era, &Settings::default()), theme, fonts));
    add("solitaire-deck", painted(Choices::deck(era, &Settings::default()), theme, fonts));
}

fn mouse(add: &mut Add, theme: &Theme, era: Era, fonts: &Fonts) {
    use bevel_core::mouse::{MouseWindow, Page, system::Values};
    use bevel_core::system_pointers::{Set, default_scheme};
    let set = match era {
        Era::Win95 => Set::Win95,
        Era::Win98 => Set::Win98,
        Era::Win2000 => Set::Win2000,
    };
    for (name, page) in [("mouse-buttons", Page::Buttons), ("mouse-pointers", Page::Pointers), ("mouse-motion", Page::Motion)] {
        let mut w = MouseWindow::new(set, Values::default(), default_scheme(set), fonts);
        w.select(page);
        add(name, painted(w, theme, fonts));
    }
}

fn mail(add: &mut Add, theme: &Theme, fonts: &Fonts) {
    use bevel_core::mail::compose::ComposeWindow;
    use bevel_core::mail::read::ReadWindow;
    use bevel_core::mail::store::{Draft, FolderId, FolderInfo, FolderKind, MessageId, When, welcome};
    use bevel_core::mail::window::{Answer, Pane};
    use bevel_core::mail::{MailWindow, compose_icon, icon, read_icon};
    let era = theme.era;
    let m = welcome(When { year: 2026, month: 12, day: 1, hour: 20, minute: 54 });
    let e = m.envelope(MessageId("Inbox/1".into()));
    for (name, pane) in [("mail-list", Pane::List), ("mail-folders", Pane::Folders), ("mail-preview", Pane::Preview)] {
        let mut w = MailWindow::new(era, icon(16));
        w.layout(fonts);
        let folders = FolderKind::FIVE.iter().map(|&k| FolderInfo { id: FolderId(k.name().into()), name: k.name().into(), kind: k, total: 0, unread: 0 });
        w.answer(Answer::Folders(Ok(folders.collect())));
        let mut other = m.envelope(MessageId("Inbox/0".into()));
        other.date.minute = 53;
        w.answer(Answer::List(FolderId("Inbox".into()), Ok(vec![e.clone(), other])));
        w.answer(Answer::Body(MessageId("Inbox/1".into()), Ok(m.body.clone())));
        w.focus = pane;
        add(name, painted(w, theme, fonts));
    }
    let draft = Draft { to: "A friend".into(), subject: "A card".into(), body: "Dear friend,\nthank you.".into(), ..Draft::default() };
    add("mail-compose", painted(ComposeWindow::new(era, compose_icon(16), draft, None), theme, fonts));
    add("mail-read", painted(ReadWindow::new(era, read_icon(16), e, &m.body), theme, fonts));
}

fn browser(add: &mut Add, theme: &Theme, era: Era, fonts: &Fonts) {
    let mut w = bevel_core::web::BrowserWindow::new(era, (600, 411));
    w.layout(fonts);
    w.with_nav(|n| {
        n.going_home();
        n.starting("about:blank");
        n.source_changed("about:blank");
        n.title_changed("Bevel95 Start Page");
        n.completed();
        n.history_changed(true, false);
    });
    add("browser", painted(w, theme, fonts));
}
