//! XP and Vista open their notification area in place. The clock stays put.
//! The arrow and the left edge of the well move together.

use std::time::{Duration, Instant};

// XP Reference PC: 707, 706, 703, 689 on opening. On closing the icon was gone at
// 690 and the arrow still pointed right at 705, changing at 707. The precise pace
// is provisional. Use elapsed time, so a slow paint does not prolong the slide.
const JOURNEY: Duration = Duration::from_millis(200);
const SLOT: usize = crate::xp::TRAY_STEP as usize;
const _: () = assert!(crate::xp::TRAY_STEP == crate::vista::TRAY_STEP);

/// Reserve the unfinished part of the next slot before sizing the task buttons.
/// On Vista the USB icon slid with the arrow when Sidebar reappeared to its right.
pub(crate) fn extend(w: &mut crate::layout::TrayWell, arrow: &mut Option<crate::fb::Rect>, bar: &crate::paint::Bar) {
    if let Some(a) = arrow {
        // Vista opens a separator at the same time as the first program slot.
        let gap = if bar.system_icons > 0 && bar.system_icons == w.tray.len() { crate::vista::SYSTEM_GAP } else { 0 };
        let extra = bar.tray_partial.clamp(0, SLOT as i32 - 1) * (SLOT as i32 + gap) / SLOT as i32;
        for r in w.tray.iter_mut().take(bar.tray_shifted) {
            r.x -= extra;
        }
        if let Some((i, r)) = &mut w.number && *i < bar.tray_shifted {
            r.x -= extra;
        }
        a.x -= extra;
        w.well.x -= extra;
        w.well.w += extra;
    }
}

/// The arrow can move away from the pointer without another mouse message.
pub(crate) fn face(bar: &crate::paint::Bar, arrow: crate::fb::Rect) -> i32 {
    let hot = bar.pointer == Some(crate::paint::PointerPart::TrayArrow)
        && bar.tray_pointer_x.is_none_or(|x| (arrow.x..arrow.right()).contains(&x));
    if hot && bar.pointer_down { 2 } else { i32::from(hot) }
}

#[derive(Default)]
pub struct Slide {
    open: bool,
    start: Option<Instant>,
    close_at: Option<Instant>,
}

#[derive(Default)]
pub struct Step {
    pub points_right: bool,
    pub partial: i32,
    pub moving: bool,
}

impl Step {
    /// Index of the next gap in display order. Vista puts the system group last.
    pub fn before_next<K: Ord>(&self, shown: &[usize], hidden: &[usize], order: impl Fn(usize) -> K) -> usize {
        let Some(&i) = hidden.last().filter(|_| self.partial > 0) else { return 0 };
        let key = order(i);
        shown.partition_point(|&j| order(j) < key)
    }
}

impl Slide {
    pub fn travelling(&self) -> bool {
        self.start.is_some()
    }

    fn elapsed(&self, now: Instant) -> Duration {
        self.start.map_or(JOURNEY, |t| now.saturating_duration_since(t).min(JOURNEY))
    }

    /// A press on the arrow only acts on release over the very same look's arrow.
    pub fn release(&mut self, pressed: crate::theme::BarStyle, current: crate::theme::BarStyle, over: bool, now: Instant) {
        if over && pressed == current {
            self.toggle(now);
        }
    }

    fn toggle(&mut self, now: Instant) {
        // A second click during a slide reverses it at its present position.
        self.start = now.checked_sub(JOURNEY - self.elapsed(now));
        self.open = !self.open;
        self.close_at = None;
    }

    /// Start the grace period once, on leaving. A stationary pointer inside never
    /// starts it, and moving along the bar outside never prolongs it.
    pub fn pointer(&mut self, inside: bool, now: Instant) {
        if inside {
            self.close_at = None;
        } else if self.open && self.close_at.is_none() {
            self.close_at = Some(now + Duration::from_millis(crate::tray_choice::XP_OPEN_FOR_MS));
        }
    }

    pub fn close_if_due(&mut self, now: Instant) -> bool {
        if self.close_at.is_some_and(|at| at <= now) {
            self.toggle(now);
            return true;
        }
        false
    }

    /// Give each uncovered icon its slot. Until it fits, the icon is still at the
    /// arrow, both for the pointer and for programs asking where their icon is.
    pub fn step(&mut self, now: Instant, bar: &mut Vec<usize>, hidden: &mut Vec<usize>) -> Step {
        if hidden.is_empty() {
            *self = Self::default();
            return Step::default();
        }
        self.close_if_due(now);
        let elapsed = self.elapsed(now);
        let moving = elapsed < JOURNEY;
        if !moving {
            self.start = None;
        }
        let progress = if self.open { elapsed } else { JOURNEY - elapsed };
        let pixels = (progress.as_nanos() * hidden.len() as u128 * SLOT as u128 / JOURNEY.as_nanos()) as usize;
        let count = pixels / SLOT;
        if count != 0 {
            // Restore the original order. On the Vista PC the hidden Sidebar icon
            // reappeared after USB. On XP the hidden USB icon preceded the shield.
            bar.extend(hidden.drain(hidden.len() - count..));
            bar.sort_unstable();
        }
        Step { points_right: self.open != moving, partial: (pixels % SLOT) as i32, moving }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_directions_need_a_release_on_the_same_arrow() {
        use crate::theme::BarStyle::{Vista, Xp};
        for style in [Xp, Vista] {
            let mut slide = Slide::default();
            let t = Instant::now();
            let other = if style == Xp { Vista } else { Xp };
            slide.release(style, style, false, t);
            slide.release(style, other, true, t);
            assert!(!slide.open);
            slide.release(style, style, true, t);
            let (mut bar, mut hidden) = (vec![0, 2], vec![1]);
            assert!(slide.step(t + JOURNEY, &mut bar, &mut hidden).points_right);
            assert_eq!(bar, [0, 1, 2]);
            slide.release(style, style, false, t + JOURNEY);
            assert!(slide.open);
            slide.release(style, style, true, t + JOURNEY);
            assert!(!slide.open);
        }
    }

    #[test]
    fn the_arrow_cools_as_it_moves_out_from_under_the_pointer() {
        use crate::fb::Rect;
        use crate::paint::{Bar, PointerPart};
        let mut bar = Bar { pointer: Some(PointerPart::TrayArrow), tray_pointer_x: Some(707), ..Bar::default() };
        assert_eq!(face(&bar, Rect::new(698, 5, 19, 20)), 1);
        bar.pointer_down = true;
        assert_eq!(face(&bar, Rect::new(698, 5, 19, 20)), 2);
        assert_eq!(face(&bar, Rect::new(680, 5, 19, 20)), 0);
        bar.tray_pointer_x = Some(689);
        assert_eq!(face(&bar, Rect::new(698, 5, 19, 20)), 0);
    }

    #[test]
    fn the_gap_respects_the_system_group_even_when_its_icons_arrived_first() {
        let step = Step { partial: 4, ..Step::default() };
        assert_eq!(step.before_next(&[0, 1, 2], &[3], |i| i), 3);
        assert_eq!(step.before_next(&[2, 0, 1], &[3], |i| (i < 2, i)), 1);
        assert_eq!(step.before_next(&[2, 1], &[0], |i| (i < 2, i)), 1);
    }

    #[test]
    fn a_partly_revealed_icon_is_still_at_the_arrow_in_both_styles() {
        use crate::paint::{Bar, bar_layout};
        use crate::scale::Scale;
        use crate::text::{Font, Fonts};
        let regular = Font::parse(include_str!("../../tests/fixtures/tahoma-11px.font")).unwrap();
        let bold = Font::parse(include_str!("../../tests/fixtures/tahoma-11px-bold.font")).unwrap();
        let fonts = Fonts { regular: &regular, bold: &bold };
        for theme in [&crate::theme::WINXP, &crate::theme::WINVISTA] {
            let mut state = Bar { tray: vec![None; 3], xp_arrow: Some(false), system_icons: 2,
                clock: "3:45 PM".into(), clock_widest: "12:00 AM".into(), ..Bar::default() };
            let start = bar_layout(theme, &fonts, 800, &state);
            state.tray_partial = 13;
            let mid = bar_layout(theme, &fonts, 800, &state);
            let arrow = mid.tray_arrow.unwrap();
            assert_eq!(arrow.x, start.tray_arrow.unwrap().x - 13);
            assert_eq!(mid.well.x, start.well.x - 13);
            assert_eq!(mid.tray, start.tray);
            assert_eq!(mid.clock, start.clock);
            // The next slot between the program and the system group. Only the
            // program moves with the arrow, and the gap has no click target.
            state.tray_shifted = 1;
            let shifted = bar_layout(theme, &fonts, 800, &state);
            assert_eq!(shifted.tray[0].x, start.tray[0].x - 13);
            assert_eq!(shifted.tray[1..], start.tray[1..]);
            assert_eq!(shifted.tray_icon_at(theme, start.tray[0].x + 9, arrow.y + 5), None);
            for q in [4, 6, 8] {
                let scale = Scale::from_quarters(q);
                let places = mid.tray_places(theme, scale, (0, 0), &[3, 4, 5], &[1, 2]);
                assert_eq!(places.len(), 5);
                assert_eq!(&places[3..], &[(1, scale.rect(arrow)), (2, scale.rect(arrow))]);
                assert_eq!(mid.tray_icon_at(theme, arrow.right(), arrow.y + 5), None);
            }
        }
    }

    #[test]
    fn the_arrow_moves_before_the_first_icon_appears_and_flips_at_the_end() {
        let t = Instant::now();
        let mut slide = Slide::default();
        slide.toggle(t);
        for (ms, slots, partial, right) in [(0, 0, 0, false), (25, 0, 4, false), (100, 1, 0, false),
            (199, 1, 17, false), (200, 2, 0, true), (201, 2, 0, true)]
        {
            let (mut bar, mut hidden) = (vec![3, 4], vec![1, 2]);
            let s = slide.step(t + Duration::from_millis(ms), &mut bar, &mut hidden);
            assert_eq!((s.partial, s.points_right, s.moving), (partial, right, ms < 200));
            assert_eq!(bar, [1, 2, 3, 4][2 - slots..]);
            assert_eq!(hidden, [1, 2][..2 - slots]);
        }
        let t = t + Duration::from_secs(1);
        slide.toggle(t);
        let (mut bar, mut hidden) = (vec![3], vec![1]);
        let s = slide.step(t + Duration::from_millis(1), &mut bar, &mut hidden);
        assert!(s.points_right && s.moving && s.partial == 17);
        assert_eq!(hidden, [1]);
        let s = slide.step(t + JOURNEY, &mut bar, &mut hidden);
        assert!(!s.points_right && !s.moving && s.partial == 0);
    }

    #[test]
    fn leaving_for_a_second_counts_once_and_returning_cancels_the_countdown() {
        let t = Instant::now();
        let mut slide = Slide::default();
        slide.toggle(t);
        let t = t + Duration::from_secs(20);
        assert!(!slide.close_if_due(t));
        slide.pointer(false, t);
        slide.pointer(true, t + Duration::from_millis(900));
        let t = t + Duration::from_secs(2);
        assert!(!slide.close_if_due(t));
        slide.pointer(false, t);
        slide.pointer(false, t + Duration::from_millis(800));
        assert!(!slide.close_if_due(t + Duration::from_millis(999)));
        assert!(slide.close_if_due(t + Duration::from_millis(1000)));
        assert!(!slide.close_if_due(t + Duration::from_secs(2)));
    }

    #[test]
    fn reversing_keeps_the_position_and_losing_the_last_hidden_icon_stops_the_slide() {
        let t = Instant::now();
        let mut slide = Slide::default();
        slide.toggle(t);
        let t = t + JOURNEY / 2;
        let (mut bar, mut hidden) = (vec![4], vec![1]);
        assert_eq!(slide.step(t, &mut bar, &mut hidden).partial, 9);
        slide.toggle(t);
        assert_eq!(slide.step(t, &mut bar, &mut hidden).partial, 9);
        let s = slide.step(t, &mut bar, &mut Vec::new());
        assert!(!s.moving && !s.points_right && s.partial == 0);
        let s = slide.step(t + JOURNEY, &mut bar, &mut hidden);
        assert_eq!((s.moving, s.partial, bar, hidden), (false, 0, vec![4], vec![1]));
    }
}
