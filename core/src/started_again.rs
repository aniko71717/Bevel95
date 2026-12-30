//! Bevel95 started again while its bar runs (GitHub issue 120: "you click it and ... the theme
//! selector interface does not open"). The welcome shows only until its OK, and a second start
//! used to end without a word, so the desktop shortcut seemed dead. Now a second start always ends
//! with something to see: the running bar answers it (`answer`), or a box says why it could not
//! (`Unanswered`). Here are the decisions and the words; the platform layer carries them out
//! (`platform/win/src/started_again.rs`). It also decides where a window that lost its screen goes
//! (`back_on_screen`).

use crate::fb::Rect;

/// What the running bar does when Bevel95 is started again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The welcome is open (or about to open): it comes forward.
    Welcome,
    /// Windows' taskbar shows (Ctrl+Win+T): Bevel95's bar comes back, as a click on its
    /// notification icon does.
    SwitchBack,
    /// The bar came up only a moment ago (a double click too many): it is the answer itself.
    JustStarted,
    /// Bevel95 Settings opens on its Theme page, or comes forward.
    Settings,
}

/// How long after its start a bar takes another start for the same impatient click.
pub const JUST_STARTED_MS: u64 = 5_000;

/// The running bar's answer: `welcome` (its window is open, or a first start is held), `ours` (its
/// bar shows, not Windows' taskbar), `age_ms` since it started.
pub fn answer(welcome: bool, ours: bool, age_ms: u64) -> Answer {
    if welcome {
        Answer::Welcome
    } else if !ours {
        Answer::SwitchBack
    } else if age_ms < JUST_STARTED_MS {
        Answer::JustStarted
    } else {
        Answer::Settings
    }
}

/// Why no running bar answered a second start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unanswered {
    /// The bar's window did not answer in time, or the place is held and no bar's window exists:
    /// the person is asked whether to end it and start afresh.
    Stuck,
    /// The bar runs with higher rights: Windows lets no ordinary program speak to it.
    HigherRights,
    /// The bar belongs to another copy of Bevel95 (another folder).
    OtherCopy,
    /// After the person's Yes the old one still holds the place: it copies files, or an install runs.
    StillThere,
}

impl Unanswered {
    /// The box's words. Only `Stuck` is a question (Yes ends the old one and starts afresh).
    pub fn words(self) -> &'static str {
        match self {
            Unanswered::Stuck => concat!(
                crate::product_name!(),
                " is already running, but it does not answer.\n\nDo you want to end it and start it again? Your settings are kept."
            ),
            Unanswered::HigherRights => concat!(
                crate::product_name!(),
                " is already running as administrator, so this start cannot reach it.\n\nTo change the look, right-click its taskbar and choose ",
                crate::product_name!(),
                ", then ",
                crate::product_name!(),
                " Settings."
            ),
            Unanswered::OtherCopy => concat!(
                "Another copy of ",
                crate::product_name!(),
                " is already running from a different folder.\n\nTo use this copy, exit the other one first (right-click its taskbar, ",
                crate::product_name!(),
                ", Exit), then start this one again."
            ),
            Unanswered::StillThere => concat!(
                "The old ",
                crate::product_name!(),
                " has not ended yet. It may still be copying or moving files, so it was left to finish.\n\nWait until it is done, then start ",
                crate::product_name!(),
                " again. Windows' own taskbar can be used until then."
            ),
        }
    }

    pub fn is_question(self) -> bool {
        self == Unanswered::Stuck
    }
}

/// Where window `at` goes when it cannot be reached where it is (its screen is gone, or the
/// screen became smaller): `None` while enough of its title bar shows on one of `works` (the
/// screens' work areas), else a place on the nearest one, its top left corner always on it.
pub fn back_on_screen(at: Rect, works: &[Rect]) -> Option<(i32, i32)> {
    // Enough to see and to drag: 48 pixels of the top 24 rows (all of a smaller window).
    let title = Rect::new(at.x, at.y, at.w, at.h.min(24));
    let (need_w, need_h) = (title.w.min(48), title.h.min(12));
    let shown = |w: &Rect| {
        let across = title.right().min(w.right()) - title.x.max(w.x);
        let down = title.bottom().min(w.bottom()) - title.y.max(w.y);
        // (a title bar above the screen's top cannot be dragged back)
        across >= need_w && down >= need_h && title.y >= w.y - (title.h - need_h)
    };
    if works.iter().any(shown) {
        return None;
    }
    let gap = |lo: i32, hi: i32, from: i32, to: i32| i64::from((from - hi).max(lo - to).max(0));
    let far = |w: &Rect| {
        let (dx, dy) = (gap(at.x, at.right(), w.x, w.right()), gap(at.y, at.bottom(), w.y, w.bottom()));
        dx * dx + dy * dy
    };
    let w = works.iter().filter(|w| w.w > 0 && w.h > 0).min_by_key(|w| far(w))?;
    Some((at.x.min(w.right() - at.w).max(w.x), at.y.min(w.bottom() - at.h).max(w.y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the bar's state, a second start gets an answer the person can see.
    #[test]
    fn a_second_start_always_shows_something() {
        assert_eq!(answer(true, true, 0), Answer::Welcome);
        assert_eq!(answer(true, false, 60_000), Answer::Welcome, "one place decides the settings while it is open");
        assert_eq!(answer(false, false, 0), Answer::SwitchBack);
        assert_eq!(answer(false, false, 60_000), Answer::SwitchBack);
        assert_eq!(answer(false, true, JUST_STARTED_MS - 1), Answer::JustStarted);
        assert_eq!(answer(false, true, JUST_STARTED_MS), Answer::Settings);
    }

    #[test]
    fn only_a_stuck_bar_is_asked_about() {
        for why in [Unanswered::Stuck, Unanswered::HigherRights, Unanswered::OtherCopy, Unanswered::StillThere] {
            assert!(why.words().contains(crate::about::NAME));
            assert_eq!(why.is_question(), why == Unanswered::Stuck);
            assert_eq!(why.words().contains("Do you want"), why.is_question());
        }
    }

    #[test]
    fn a_window_whose_screen_is_gone_comes_back() {
        let main = Rect::new(0, 0, 1920, 1040);
        let left = Rect::new(-1280, 0, 1280, 1024);
        let window = |x, y| Rect::new(x, y, 400, 300);
        // Reachable: it stays, also partly off, also on the second screen.
        for at in [window(100, 100), window(-300, 100), window(1860, 1000), window(-1200, 50)] {
            assert_eq!(back_on_screen(at, &[main, left]), None, "{at:?}");
        }
        // The second screen is gone: onto the main one, whole.
        assert_eq!(back_on_screen(window(-1200, 50), &[main]), Some((0, 50)));
        assert_eq!(back_on_screen(window(5000, 5000), &[main]), Some((1520, 740)));
        // The title bar above the top or below the bottom cannot be dragged.
        assert_eq!(back_on_screen(window(100, -200), &[main]), Some((100, 0)));
        assert_eq!(back_on_screen(window(100, 1035), &[main]), Some((100, 740)));
        // Minimized windows' far corner; a window larger than the screen keeps its corner on it.
        assert_eq!(back_on_screen(window(-32000, -32000), &[main]), Some((0, 0)));
        assert_eq!(back_on_screen(Rect::new(3000, 0, 3000, 2000), &[main]), Some((0, 0)));
        // The nearest of two; none known: left alone.
        assert_eq!(back_on_screen(window(-3000, 0), &[main, left]), Some((-1280, 0)));
        assert_eq!(back_on_screen(window(-3000, 0), &[]), None);
    }
}
