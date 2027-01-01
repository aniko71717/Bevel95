//! Vista Basic's Customize Notification Icons. Vista's 232 by 240 dialog-unit
//! template uses MS Shell Dlg at 8 pt. These are coordinates inside the kit's
//! classic frame. SevenFramed adds (5,6) to put the client inside Vista's frame.
//! Measured at (8, 140), 364 x 426 on Vista Basic at 800 x 600.
//! XP and Vista share the list handling, keyboard, scrolling and saved choices.

use super::{CHOICES, Choice, Fonts, Framebuffer, Layout, Line, Part, Rect, Theme, XpNotifyWindow};
use crate::aero_controls as controls;
use crate::kit_letters::cell;
use crate::language::tr;

pub(super) const LAYOUT: Layout = Layout {
    width: 354,
    height: 415,
    list: Rect::new(12, 58, 330, 260),
    header_h: 24,
    row_h: 18,
    behavior_x: 186,
    restore: Rect::new(249, 334, 93, 23),
    ok: Rect::new(186, 380, 75, 23),
    cancel: Rect::new(267, 380, 75, 23),
};
pub(super) const FIELD_RIGHT: i32 = 18;
pub(super) const FIELD_H: i32 = 21;
pub(super) const HEADING_H: i32 = 22;

/// A five-column sample of Vista's header, measured across a divider.
/// The two outer columns are the same gradient as the rest of each cell.
fn header_picture(fb: &mut Framebuffer, header: Rect, divider: i32) {
    use crate::art::{self, Look, Pic};
    const HEADER: Pic = art::pic_exactly::<{ 5 * 25 * 4 }>("vista/properties-header", Look::Vista);
    let strip = crate::luna::icon_of(HEADER, 5);
    for (dy, row) in strip.pixels.as_chunks::<5>().0.iter().enumerate() {
        let y = header.y + dy as i32;
        fb.hline(header.x + 1, y, header.w - 2, row[0]);
        fb.set(header.x + 1, y, row[3]);
        for x in [divider - 1, header.right() - 19] {
            fb.set(x - 1, y, row[1]);
            fb.set(x, y, row[2]);
            fb.set(x + 1, y, row[3]);
        }
    }
}

fn behavior(choice: Choice) -> &'static str {
    match choice {
        Choice::Default => tr("Hide when inactive"),
        Choice::Hide => tr("Hide"),
        Choice::Show => tr("Show"),
    }
}

impl XpNotifyWindow {
    pub(super) fn layout_vista(&mut self, fonts: &Fonts) {
        let mut m = LAYOUT;
        let font = fonts.regular;
        let button_w = (font.measure_label(tr("&Default Settings")) + 12).clamp(m.restore.w, m.list.w);
        m.restore.x = m.restore.right() - button_w;
        m.restore.w = button_w;
        let widest = CHOICES.iter().map(|&c| font.measure(behavior(c))).max().unwrap_or_default();
        let field_w = (widest + 27).clamp(124, 215);
        m.behavior_x -= field_w - 124;
        self.metrics = m;
    }

    pub(super) fn paint_vista(&self, fb: &mut Framebuffer, theme: &Theme, fonts: &Fonts) {
        let font = fonts.regular;
        let m = self.places();
        fb.fill(Rect::new(0, 0, m.width, m.height), theme.colors.face);
        cell(
            fb,
            font,
            Rect::new(m.list.x, 32, m.list.w, 13),
            tr("Click an icon behavior to change it."),
            controls::TEXT,
        );
        let default = match self.focus {
            Part::RestoreDefaults | Part::Cancel => self.focus,
            _ => Part::Ok,
        };
        for (p, r, label) in [
            (Part::RestoreDefaults, m.restore, tr("&Default Settings")),
            (Part::Ok, m.ok, tr("OK")),
            (Part::Cancel, m.cancel, tr("Cancel")),
        ] {
            controls::push_button(
                fb,
                font,
                r,
                label,
                p == default,
                self.pressed == Some(p),
                self.focus == p && self.active && self.keys,
                true,
                self.keys,
            );
        }
        // SysListView32's solid frame on Vista Basic, distinct from a list box's.
        fb.frame(m.list, 0xFF82_8790, 0xFF82_8790);
        let inside = m.list.inset(1, 1, 1, 1);
        fb.fill(inside, 0xFFFF_FFFF);
        let divider = inside.x + m.behavior_x;
        let header = Rect::new(inside.x, inside.y, inside.w, m.header_h);

        header_picture(fb, header, divider);
        cell(fb, font, Rect::new(header.x + 7, header.y + 6, m.behavior_x - 10, 13), tr("Icon"), controls::TEXT);
        cell(
            fb,
            font,
            Rect::new(divider + 6, header.y + 6, header.right() - divider - 29, 13),
            tr("Behavior"),
            controls::TEXT,
        );
        for k in self.top..self.lines.len() {
            let Some(r) = self.line_rect(k) else {
                break;
            };
            match self.lines[k] {
                Line::Heading(current) => {
                    let text = if current { tr("Current Items") } else { tr("Past Items") };
                    let start = r.x + 13;
                    let heading = crate::text::segoe(12, false);
                    let y = r.bottom() - 12;
                    cell(fb, heading, Rect::new(start, y - 7, r.w - 24, heading.height), text, 0xFF00_3399);
                    let after = start + heading.measure(text) + 4;
                    if after < r.right() - 11 {
                        let chosen = self.sel.is_some_and(|i| self.rows[i].current == current);
                        let color = if chosen { 0xFFD8_E0EF } else { 0xFFB2_C1E0 };
                        fb.hline(after, y, r.right() - 11 - after, color);
                    }
                }
                Line::Row(i) => {
                    let row = &self.rows[i];
                    let chosen = self.sel == Some(i);
                    if let Some(p) = &row.picture {
                        crate::kit_letters::live_picture(fb, r.x + 5, r.y, 16, p);
                    }
                    let selected = chosen && !self.open && self.focus == Part::List && self.active;
                    if selected {
                        fb.fill(Rect::new(r.x + 21, r.y, divider - r.x - 21, 17), 0xFF33_99FF);
                    }
                    let ink = if selected { 0xFFFF_FFFF } else { controls::TEXT };
                    cell(fb, font, Rect::new(r.x + 23, r.y + 2, divider - r.x - 27, 13), &row.name, ink);
                    if !chosen {
                        cell(
                            fb,
                            font,
                            Rect::new(divider + 6, r.y + 2, r.right() - divider - 7, 13),
                            behavior(self.choices[i]),
                            controls::TEXT,
                        );
                    }
                }
            }
        }
        self.paint_scroll(fb, theme);
        if let (Some(row), Some(field)) = (self.sel, self.behavior_rect()) {
            let button = Rect::new(field.right() - 19, field.y, 17, field.h);
            let inner = controls::drop_list(fb, field, button, self.open, true);
            let text = Rect::new(inner.x + 2, field.y + (field.h - font.height) / 2, inner.w - 19, font.height);
            cell(fb, font, text, behavior(self.choices[row]), controls::TEXT);
            if self.open
                && let Some(first) = self.choice_rect(0)
            {
                let frame = Rect::new(first.x - 1, first.y - 1, first.w + 2, 3 * first.h + 2);
                controls::open_list(fb, font, frame, &CHOICES.map(behavior), self.highlight);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::kit::Form;
    use super::*;
    use crate::aero_controls::Glass;
    use crate::kit::{Key, Mods};
    use crate::seven::framed::SevenFramed;
    use crate::theme::{Era, VISTA_DIALOGS};
    use crate::xp_notify::Row;

    #[test]
    fn vista_clicks_go_to_the_right_row_inside_its_frame() {
        let fonts = Fonts { regular: crate::text::tahoma_cleartype(false), bold: crate::text::tahoma_cleartype(true) };
        let row = Row { picture: None, name: "Mail".into(), current: true };
        let mut window = SevenFramed::new(
            XpNotifyWindow::vista(Era::Win2000, vec![(row, Choice::Default)]),
            Some(Glass {
                glass: Framebuffer::new(1, 1, 0),
                at: (0, 0),
                screen: (800, 600),
                basic: true,
                active: true,
                vista: true,
            }),
        )
        .with_vista_sheet_icon();
        window.layout(&fonts);
        assert_eq!(window.size(), (364, 426));
        assert_eq!(window.hit(340, 345), Some(Part::RestoreDefaults));
        window.key(Key::Home, Mods::default());
        window.key(Key::F4, Mods::default());
        let (w, h) = window.size();
        window.paint(&mut Framebuffer::new(w, h, 0), &VISTA_DIALOGS, &fonts);
        let r = window.rect(Part::Choice(1)).unwrap();
        let at = (r.x + 4, r.y + 5);
        assert_eq!(window.hit(at.0, at.1), Some(Part::Choice(1)));
        window.press(Some(Part::Choice(1)), at.0, at.1);
        assert_eq!(window.changes(), vec![(0, Choice::Hide)]);
        window.restore_defaults();
        assert!(window.changes().is_empty());
        assert_eq!(window.hit(338, 16), Some(Part::TitleClose));
    }
}
