//! The glass of Bevel95's panels that stand still while they are open (the 7 style's Start menu, a
//! Jump List, the previews, the box of hidden icons, the volume and network flyouts, and the frames of
//! the bar's windows, `frame_glass`): kept as the screen behind them is (GitHub issue 109: the Start menu's
//! glass was read once, as it opened, and showed that picture until it closed).
//!
//! No window event tells of a video, an animation or a page redrawn behind a panel, and Windows has no
//! cheap word for "these pixels changed". So the pixels are asked, a few at a time: the panel's
//! place (with the blur's reach) is cut into `BANDS` bands, and four times a second ONE band is read and
//! compared, pixel for pixel, with what the glass was made from; the bands go round, so every
//! pixel behind the panel is compared every two seconds (four once nothing has changed for a whole
//! round), and in an order that finds anything half as high as the panel at the second look. What
//! moves on differs whenever it is looked at, and what changed once and stayed is found in its band's
//! turn: nothing that is still there to be seen is missed. Only a difference (or a window event, or
//! the first look after opening) reads the whole place and makes the glass again; while whole reads go on finding
//! something new they follow each other at `CHANGING`, slower where the reading and the painting cost
//! more (`next_whole`), and `WHOLES` in a row that find nothing new go back to the bands (one is not
//! enough: a backdrop that changes ten times a second is now and then caught between two changes,
//! and each going back cost a quarter of a second: measured, 9 glasses in 5 s in place of 30).
//!
//! The reads are the glass's thread's (`glass::serve`), between the bar's own, whose rules are
//! not touched. The panels are left out of every read (`magnifier::leave_out`), so none is ever in its
//! own glass; a panel keeps its last glass until the next is ready, so nothing blinks.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use bevel_core::fb::{Framebuffer, Rect};
use bevel_core::scale::Scale;
use bevel_core::seven::glass::Colorization;

/// Between two looks at a band; and once a whole round of them found nothing new.
pub const LOOK: Duration = Duration::from_millis(250);
pub const RESTING: Duration = Duration::from_millis(500);
/// The least time between two whole reads while the screen behind keeps changing: eight a second.
pub const CHANGING: Duration = Duration::from_millis(125);
/// The whole reads (with their glass) and the panel's painting take at most one part in this many of
/// their threads' time.
const SHARE: u32 = 10;
/// How many looks in a row a glass not taken yet puts off (`Panel::untaken`).
const UNTAKEN: u32 = 8;
/// How many whole reads in a row that find nothing new end a run of them.
const WHOLES: u32 = 3;
/// The bands a panel's place is cut into.
const BANDS: i32 = 8;
/// The order the bands are looked at: far apart one after the other.
const ORDER: [usize; BANDS as usize] = [3, 6, 1, 4, 7, 2, 5, 0];

/// What a panel's glass is for, and who is told of a new one.
#[derive(Clone, Copy)]
pub enum For {
    /// The glass behind `r`, made here and handed over as `glass::glass_over`'s is.
    Glass { r: Rect, color: Colorization, factor: Scale, to: usize, msg: u32 },
    /// Only the word that something changed: the window reads and makes its own (`frame_glass`).
    Word(fn(usize)),
}

/// What a look came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    Nothing,
    /// The whole place as it is now: a glass to be made.
    New(Framebuffer),
    /// A change where only the word is wanted (`For::Word`).
    Word,
}

pub struct Panel {
    pub hwnd: usize,
    pub what: For,
    /// The whole place read (`For::Glass`), and its parts looked at in turn, each with the pixels
    /// the glass was made from (None: not read yet).
    at: Rect,
    parts: Vec<(Rect, Option<Framebuffer>)>,
    turn: usize,
    /// Looks in a row that found nothing.
    quiet: usize,
    /// How many looks more read the whole place, if they find nothing new (0: a band's turn).
    whole: u32,
    due: Instant,
    last_whole: Option<Instant>,
    /// What the last whole read with its glass cost, and the panel's painting of it (`painted`).
    cost: Duration,
    painting: Duration,
    /// Looks put off because the last glass was not taken (`untaken`).
    held: u32,
}

/// `at` cut into `BANDS` bands of one height (one size: one magnifier reads them all), the last
/// moved up to end with `at`.
fn bands(at: Rect) -> Vec<Rect> {
    let h = (at.h + BANDS - 1) / BANDS;
    if h <= 0 || at.w <= 0 {
        return Vec::new();
    }
    (0..BANDS).map(|k| Rect::new(at.x, (at.y + k * h).min(at.bottom() - h), at.w, h)).collect()
}

fn piece(whole: &Framebuffer, at: Rect, r: Rect) -> Framebuffer {
    let mut out = Framebuffer::new(r.w, r.h, 0);
    out.blit_part(whole, Rect::new(r.x - at.x, r.y - at.y, r.w, r.h), 0, 0);
    out
}

impl Panel {
    /// A panel whose glass is made from the screen at `at`.
    pub fn new(hwnd: usize, what: For, at: Rect, now: Instant) -> Panel {
        Panel::of_parts(hwnd, what, at, bands(at), now)
    }

    /// One that only wants the word of a change in `parts` (a frame's strips).
    pub fn of_parts(hwnd: usize, what: For, at: Rect, parts: Vec<Rect>, now: Instant) -> Panel {
        let whole = u32::from(matches!(what, For::Glass { .. }));
        Panel {
            hwnd,
            what,
            at,
            parts: parts.into_iter().filter(|r| r.w > 0 && r.h > 0).map(|r| (r, None)).collect(),
            turn: 0,
            quiet: 0,
            whole,
            due: now + LOOK,
            last_whole: None,
            cost: Duration::ZERO,
            painting: Duration::ZERO,
            held: 0,
        }
    }

    pub fn due(&self) -> Instant {
        self.due
    }

    /// When the next whole read may come at the earliest after one at `last`.
    fn next_whole(&self, last: Instant) -> Instant {
        last + CHANGING.max(self.cost * SHARE).max(self.painting * SHARE)
    }

    /// A window moved, showed, hid or came to the front: the whole place is read at the next look,
    /// which comes as soon as whole reads may.
    pub fn stirred(&mut self, now: Instant) {
        if matches!(self.what, For::Glass { .. }) {
            self.whole = self.whole.max(1);
            let soon = self.last_whole.map_or(now, |at| self.next_whole(at)).max(now);
            self.due = self.due.min(soon);
        }
    }

    /// The next look not before `t` (the panel is hidden, its last glass not taken yet).
    pub fn wait(&mut self, t: Instant) {
        self.due = self.due.max(t);
    }

    /// One of `framed` windows whose frames' strips are looked at: the look just made, at `now`, puts the
    /// next off that many times as long, so that all of them together cost what one does.
    pub fn share(&mut self, now: Instant, framed: usize) {
        self.due = now + self.due.saturating_duration_since(now) * framed.clamp(1, 8) as u32;
    }

    /// The place whose pixels are asked, the blur's reach with it.
    pub fn at(&self) -> Rect {
        self.at
    }

    /// The last glass still waits to be taken: true (no new one is made yet) for `UNTAKEN` looks in a
    /// row at most, so that one never taken does not end the reads for ever.
    pub fn untaken(&mut self) -> bool {
        self.held = (self.held + 1) % (UNTAKEN + 1);
        self.held != 0
    }

    /// One look, at `now`: `read` reads a part of the screen (None: it could not).
    pub fn look(&mut self, now: Instant, read: &mut dyn FnMut(Rect) -> Option<Framebuffer>) -> Found {
        if self.parts.is_empty() {
            self.due = now + RESTING;
            return Found::Nothing;
        }
        if self.whole == 0 {
            let k = if self.parts.len() == ORDER.len() { ORDER[self.turn % ORDER.len()] } else { self.turn % self.parts.len() };
            self.turn = self.turn.wrapping_add(1);
            let (r, seen) = &mut self.parts[k];
            let now_there = read(*r);
            let changed = now_there.is_some() && now_there != *seen;
            if !changed {
                self.quiet += 1;
                self.due = now + if self.quiet < self.parts.len() { LOOK } else { RESTING };
                return Found::Nothing;
            }
            self.quiet = 0;
            self.due = now + LOOK;
            if matches!(self.what, For::Word(_)) {
                *seen = now_there;
                return Found::Word;
            }
            // Something changed: the whole place now, unless the last whole read was just before.
            self.whole = 1;
            let may = self.last_whole.map_or(now, |at| self.next_whole(at));
            if may > now {
                self.due = may;
                return Found::Nothing;
            }
        }
        self.last_whole = Some(now);
        self.held = 0;
        let around = read(self.at);
        let at = self.at;
        let Some(around) = around.filter(|a| (a.width, a.height) == (at.w, at.h)) else {
            self.whole = 0;
            self.due = now + RESTING;
            return Found::Nothing;
        };
        let mut changed = false;
        for (r, seen) in &mut self.parts {
            let there = piece(&around, at, *r);
            if seen.as_ref() != Some(&there) {
                (*seen, changed) = (Some(there), true);
            }
        }
        self.whole = if changed { WHOLES } else { self.whole - 1 };
        self.quiet = 0;
        self.due = if self.whole > 0 { self.next_whole(now) } else { now + LOOK };
        if changed { Found::New(around) } else { Found::Nothing }
    }

    /// What the whole read just made cost, with its glass: the next waits accordingly.
    pub fn cost(&mut self, took: Duration) {
        self.cost = took;
        if self.whole > 0 && let Some(at) = self.last_whole {
            self.due = self.due.max(self.next_whole(at));
        }
    }
}

/// A panel open now whose glass is kept, as its window's thread asked (`keep`); the glass's thread
/// holds what it saw behind it (`Watching`), so neither ever waits for the other's work.
struct Kept {
    id: u64,
    hwnd: usize,
    what: For,
    at: Rect,
    /// A frame's strips (`For::Word`); none: `at` in bands.
    strips: Vec<Rect>,
    painting: Duration,
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
/// Grows with every change of `KEPT`: the number of the last panel kept.
static LAST: AtomicU64 = AtomicU64::new(0);

fn kept() -> MutexGuard<'static, Vec<Kept>> {
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps the glass of the panel `hwnd` from now on, in place of what was kept for its window: the
/// screen at `at`, or only its `strips` (`For::Word`).
pub fn keep(hwnd: usize, what: For, at: Rect, strips: Vec<Rect>) {
    let mut all = kept();
    all.retain(|p| p.hwnd != hwnd);
    let id = LAST.fetch_add(1, Ordering::SeqCst) + 1;
    all.push(Kept { id, hwnd, what, at, strips, painting: Duration::ZERO });
}

/// The window is gone, or has no clear glass any more. What was kept for it (its glass on the way
/// goes too: `glass::let_in`).
pub fn forget(hwnd: usize) -> Option<For> {
    let mut all = kept();
    let k = all.iter().position(|p| p.hwnd == hwnd)?;
    LAST.fetch_add(1, Ordering::SeqCst);
    Some(all.swap_remove(k).what)
}

/// The panel took and painted its new glass in `took`.
pub fn painted(hwnd: usize, took: Duration) {
    if let Some(p) = kept().iter_mut().find(|p| p.hwnd == hwnd) {
        p.painting = took;
    }
}

/// Runs `f` if the panel `id` is still kept, which it stays until `f` is done.
pub fn while_kept(id: u64, f: impl FnOnce()) {
    let all = kept();
    if all.iter().any(|p| p.id == id) {
        f();
    }
}

/// What the glass's thread knows of the panels.
#[derive(Default)]
pub struct Watching {
    seen: u64,
    panels: Vec<(u64, Panel)>,
}

impl Watching {
    /// The panels as they are kept now: those gone forgotten, new ones begun.
    pub fn follow(&mut self) {
        let last = LAST.load(Ordering::SeqCst);
        if last == self.seen {
            return;
        }
        let (all, now) = (kept(), Instant::now());
        self.seen = last;
        self.panels.retain(|(id, _)| all.iter().any(|k| k.id == *id));
        for k in all.iter() {
            if !self.panels.iter().any(|(id, _)| *id == k.id) {
                let panel = if k.strips.is_empty() { Panel::new(k.hwnd, k.what, k.at, now) } else { Panel::of_parts(k.hwnd, k.what, k.at, k.strips.clone(), now) };
                self.panels.push((k.id, panel));
            }
        }
    }

    /// When the next look is due (None: no panel is open).
    pub fn next_due(&self) -> Option<Instant> {
        self.panels.iter().map(|(_, p)| p.due()).min()
    }

    /// How many windows with a glass frame are looked behind (`Panel::share`).
    pub fn framed(&self) -> usize {
        self.panels.iter().filter(|(_, p)| matches!(p.what, For::Word(_))).count()
    }

    /// A window event (`Panel::stirred`), for every panel.
    pub fn stirred(&mut self) {
        let now = Instant::now();
        self.panels.iter_mut().for_each(|(_, p)| p.stirred(now));
    }

    /// The panel whose look is due first at `now`, with its last painting's cost.
    pub fn due_at(&mut self, now: Instant) -> Option<(u64, &mut Panel)> {
        let (id, panel) = self.panels.iter_mut().filter(|(_, p)| p.due() <= now).min_by_key(|(_, p)| p.due())?;
        panel.painting = kept().iter().find(|k| k.id == *id).map_or(Duration::ZERO, |k| k.painting);
        Some((*id, panel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect::new(100, 200, 40, 77);

    /// A made-up screen: one pixel changed at `spot`, everything else `ground`.
    struct Screen {
        ground: u32,
        spot: Option<(i32, i32, u32)>,
        reads: Vec<Rect>,
    }

    impl Screen {
        fn read(&mut self, r: Rect) -> Option<Framebuffer> {
            self.reads.push(r);
            let mut fb = Framebuffer::new(r.w, r.h, self.ground);
            if let Some((x, y, c)) = self.spot.filter(|&(x, y, _)| r.contains(x, y)) {
                fb.set(x - r.x, y - r.y, c);
            }
            Some(fb)
        }
        fn pixels(&self) -> i32 {
            self.reads.iter().map(|r| r.w * r.h).sum()
        }
    }

    fn panel(now: Instant) -> Panel {
        Panel::new(7, For::Glass { r: R, color: Colorization::default(), factor: Scale::ONE, to: 7, msg: 1 }, R, now)
    }

    /// The panel opened and looked at once: its first whole read done and the screen found still.
    fn at_rest(s: &mut Screen, now: Instant) -> (Panel, Instant) {
        let mut p = panel(now);
        let t = p.due();
        assert!(matches!(p.look(t, &mut |r| s.read(r)), Found::New(_)), "the first look reads the whole place");
        for _ in 0..WHOLES {
            assert!(p.whole > 0);
            let t = p.due();
            assert_eq!(p.look(t, &mut |r| s.read(r)), Found::Nothing);
        }
        assert_eq!(p.whole, 0, "nothing new: the bands again");
        s.reads.clear();
        let t = p.due();
        (p, t)
    }

    /// The bands cover the whole place, all of one size.
    #[test]
    fn the_bands_cover_the_place() {
        for h in [1, 7, 8, 77, 1001] {
            let at = Rect::new(3, 4, 10, h);
            let b = bands(at);
            assert!(b.iter().all(|r| (r.w, r.h) == (b[0].w, b[0].h) && r.y >= at.y && r.bottom() <= at.bottom()), "{h}: {b:?}");
            assert!((at.y..at.bottom()).all(|y| b.iter().any(|r| (r.y..r.bottom()).contains(&y))), "{h}: {b:?}");
        }
        let mut order = ORDER.to_vec();
        order.sort_unstable();
        assert_eq!(order, (0..BANDS as usize).collect::<Vec<_>>(), "every band has its turn");
        assert!(bands(Rect::new(0, 0, 10, 0)).is_empty());
    }

    /// A screen that stands still behind an open panel: no glass is made, and an eighth of the place
    /// is read at a time, four times a second, then twice.
    #[test]
    fn a_still_screen_costs_a_band_at_a_time_and_no_glass() {
        let mut s = Screen { ground: 0xFF10_2030, spot: None, reads: Vec::new() };
        let (mut p, began) = at_rest(&mut s, Instant::now());
        let mut looks = 0;
        while p.due() < began + Duration::from_secs(60) {
            let t = p.due();
            assert_eq!(p.look(t, &mut |r| s.read(r)), Found::Nothing);
            looks += 1;
        }
        assert!((118..=126).contains(&looks), "{looks} looks in a minute");
        assert_eq!(s.pixels(), looks * R.w * ((R.h + 7) / 8), "a band each");
    }

    /// GitHub issue 109: one pixel changed anywhere behind the panel, with no window event, is found
    /// within one round of the bands, and the glass then made has it.
    #[test]
    fn any_change_behind_the_panel_is_found_in_one_round() {
        for y in (R.y..R.bottom()).step_by(5) {
            let mut s = Screen { ground: 0xFF10_2030, spot: None, reads: Vec::new() };
            let (mut p, began) = at_rest(&mut s, Instant::now());
            s.spot = Some((R.x + 9, y, 0xFFFF_FFFF));
            let mut found = None;
            for _ in 0..=BANDS {
                let t = p.due();
                if let Found::New(fb) = p.look(t, &mut |r| s.read(r)) {
                    found = Some((t, fb));
                    break;
                }
            }
            let (t, fb) = found.unwrap_or_else(|| panic!("the change at row {y} was missed"));
            assert!(t - began <= LOOK * (BANDS as u32 + 1));
            assert_eq!(fb.get(9, y - R.y), 0xFFFF_FFFF);
        }
    }

    /// A video behind the panel (every read differs): whole reads eight a second at most, slower where
    /// they or the painting cost more; it stops, and the first read that finds nothing new goes
    /// back to the bands.
    #[test]
    fn a_video_is_followed_at_a_modest_rate_and_no_longer() {
        let mut s = Screen { ground: 0xFF00_0000, spot: None, reads: Vec::new() };
        let (mut p, began) = at_rest(&mut s, Instant::now());
        let run = |p: &mut Panel, s: &mut Screen, from: Instant, cost: Duration| {
            let mut made = 0;
            while p.due() < from + Duration::from_secs(10) {
                let t = p.due();
                s.ground += 1;
                if let Found::New(_) = p.look(t, &mut |r| s.read(r)) {
                    made += 1;
                    p.cost(cost);
                }
            }
            made
        };
        let made = run(&mut p, &mut s, began, Duration::from_millis(4));
        assert!((76..=81).contains(&made), "{made} glasses in 10 s");
        let made = run(&mut p, &mut s, began + Duration::from_secs(10), Duration::from_millis(40));
        assert!((23..=27).contains(&made), "40 ms each: a tenth of the time, {made} in 10 s");
        p.painting = Duration::from_millis(50);
        let made = run(&mut p, &mut s, began + Duration::from_secs(20), Duration::from_millis(4));
        assert!((19..=22).contains(&made), "a slow painting holds it back: {made} in 10 s");
        // The video stopped.
        s.reads.clear();
        for _ in 0..=WHOLES {
            let t = p.due();
            assert_eq!(p.look(t, &mut |r| s.read(r)), Found::Nothing);
        }
        assert_eq!(p.whole, 0);
        assert!(s.reads[WHOLES as usize].h < R.h, "a band again: {:?}", s.reads);
    }

    /// A panel closed, moved or opened again on its window's thread: the glass's thread follows, and a
    /// glass made for a panel gone meanwhile goes nowhere.
    #[test]
    fn a_closed_panel_is_not_looked_behind_any_more() {
        // (Window numbers no other test uses: the list is the program's.)
        let what = For::Glass { r: R, color: Colorization::default(), factor: Scale::ONE, to: 71, msg: 1 };
        let mine = |w: &Watching| w.panels.iter().filter(|(_, p)| p.hwnd == 71).map(|(id, p)| (*id, p.at)).collect::<Vec<_>>();
        let mut w = Watching::default();
        keep(71, what, R, Vec::new());
        w.follow();
        let first = mine(&w);
        assert_eq!(first.len(), 1);
        keep(71, what, Rect::new(0, 0, 9, 9), Vec::new());
        w.follow();
        let second = mine(&w);
        assert_eq!(second.len(), 1, "one for each window");
        assert_ne!(first, second, "its new place, begun afresh");
        let reached = |id| {
            let mut ran = false;
            while_kept(id, || ran = true);
            ran
        };
        assert!(!reached(first[0].0) && reached(second[0].0));
        assert!(forget(71).is_some() && forget(71).is_none());
        assert!(!reached(second[0].0));
        w.follow();
        assert!(mine(&w).is_empty());
    }

    /// Windows moving behind the panel: read whole at once, but never oftener than a video is.
    #[test]
    fn window_events_never_make_the_reads_run_away() {
        let mut s = Screen { ground: 0xFF00_0000, spot: None, reads: Vec::new() };
        let (mut p, began) = at_rest(&mut s, Instant::now());
        let (mut t, mut whole) = (began, 0);
        while t < began + Duration::from_secs(5) {
            t += Duration::from_millis(3);
            p.stirred(t);
            if p.due() <= t {
                s.ground += 1;
                whole += i32::from(matches!(p.look(t, &mut |r| s.read(r)), Found::New(_)));
            }
        }
        assert!((36..=41).contains(&whole), "{whole} whole reads in 5 s of moving windows");
    }

    /// Five framed windows at rest are looked behind no oftener, together, than one: two looks a second,
    /// a strip each.
    #[test]
    fn several_frames_at_rest_cost_what_one_does() {
        fn word(_: usize) {}
        for open in [1usize, 2, 5] {
            let now = Instant::now();
            let strips = vec![Rect::new(0, 0, 90, 30), Rect::new(0, 60, 90, 8), Rect::new(0, 30, 8, 30), Rect::new(82, 30, 8, 30)];
            let mut w = Watching::default();
            for k in 0..open {
                w.panels.push((k as u64, Panel::of_parts(900 + k, For::Word(word), Rect::new(0, 0, 90, 68), strips.clone(), now)));
            }
            assert_eq!(w.framed(), open);
            let mut looks = 0;
            // (after each strip was seen once)
            for (from, to) in [(0, 30), (30, 90)] {
                looks = 0;
                while let Some((_, p)) = w.panels.iter_mut().map(|(id, p)| (*id, p)).min_by_key(|(_, p)| p.due()).filter(|(_, p)| p.due() < now + Duration::from_secs(to)) {
                    let t = p.due();
                    p.look(t, &mut |r| Some(Framebuffer::new(r.w, r.h, 1)));
                    p.share(t, open);
                    looks += i32::from(t >= now + Duration::from_secs(from));
                }
            }
            assert!((118..=125).contains(&looks), "{open} windows: {looks} looks in a minute");
        }
    }

    /// A frame's strips (Quick Search): the word once for each change, none while nothing changes; a
    /// change since the window made its own glass is told even before the first round is over.
    #[test]
    fn a_frame_is_told_of_each_change() {
        fn word(_: usize) {}
        let strips = vec![Rect::new(0, 0, 90, 30), Rect::new(0, 30, 8, 60), Rect::new(82, 30, 8, 60)];
        let mut s = Screen { ground: 1, spot: None, reads: Vec::new() };
        let mut p = Panel::of_parts(9, For::Word(word), Rect::new(0, 0, 90, 90), strips.clone(), Instant::now());
        let look = |p: &mut Panel, s: &mut Screen| {
            let t = p.due();
            p.look(t, &mut |r| s.read(r))
        };
        assert!((0..3).all(|_| look(&mut p, &mut s) == Found::Word), "each strip once: read again by the window");
        assert!((0..9).all(|_| look(&mut p, &mut s) == Found::Nothing));
        s.spot = Some((85, 70, 5));
        assert_eq!((0..3).filter(|_| look(&mut p, &mut s) == Found::Word).count(), 1);
        assert!((0..9).all(|_| look(&mut p, &mut s) == Found::Nothing));
        // Under the client, where no strip is: nobody is told.
        s.spot = Some((85, 70, 5));
        assert!(!strips.iter().any(|r| r.contains(40, 60)));
        // A screen that cannot be read is no change.
        let t = p.due();
        assert_eq!(p.look(t, &mut |_| None), Found::Nothing);
    }
}
