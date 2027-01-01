//! The Search Companion's 96 DPI pictures and indexed 80 × 80 Rover clips.
//! The catalog resolves the data file offsets and checks byte counts at build time.

use crate::art::{Look, Pic, pic_exactly};
use crate::fb::{Framebuffer, Icon};

const PALETTE: Pic = pic_exactly::<1024>("search/rover-palette", Look::WinXp);

#[derive(Debug)]
enum Pixels {
    Rgba(Pic),
    Indexed(Pic),
}

#[derive(Debug)]
pub struct Clip {
    pub w: i32,
    pub h: i32,
    pub frames: usize,
    pub frame_ms: u32,
    pixels: Pixels,
}

macro_rules! pictures {
    (
        rgba { $($id:ident => $file:literal, $w:literal, $h:literal, $count:literal;)* }
        rover { $($pose:ident => $strip:literal, $frames:literal;)* }
    ) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Id { $($id,)* $($pose,)* }

        static CLIPS: &[Clip] = &[
            $(Clip {
                w: $w, h: $h, frames: $count, frame_ms: 0,
                pixels: Pixels::Rgba(pic_exactly::<{ $w * $h * $count * 4 }>(
                    concat!("search/", $file), Look::WinXp,
                )),
            },)*
            $(Clip {
                w: 80, h: 80, frames: $frames, frame_ms: 100,
                pixels: Pixels::Indexed(pic_exactly::<{ 80 * 80 * $frames }>(
                    concat!("search/rover-", $strip), Look::WinXp,
                )),
            },)*
        ];
    };
}

pictures! {
    rgba {
        Arrow => "go-small", 16, 16, 1;
        Computer => "mycomputer", 16, 16, 1;
        Documents => "mydocuments", 16, 16, 1;
        Pictures => "mypictures", 16, 16, 1;
        Music => "mymusic", 16, 16, 1;
        Desktop => "desktop", 16, 16, 1;
        Drive => "harddrive", 16, 16, 1;
        Preferences => "preferences", 16, 16, 1;
        TurnOff => "turnoff", 16, 16, 1;
        Help => "help", 16, 16, 1;
        Internet => "internetsearch", 16, 16, 1;
        NewSearch => "newsearch", 16, 16, 1;
        Speech => "speech", 15, 20, 1;
        Magnifier => "magnifier", 162, 150, 1;
        Results16 => "searchresults16", 16, 16, 1;
        Results32 => "searchresults32", 32, 32, 1;
        Expand => "dropmarker", 18, 19, 1;
        Collapse => "dropmarker-up", 18, 19, 1;
        Progress => "progress", 140, 13, 1;
        ProgressSteps => "progress-steps", 6, 7, 3;
    }
    rover {
        Idle => "idle", 1;
        Arrive => "arrive", 21;
        Greet => "greet", 10;
        Hide => "hide", 32;
        // One path through Searching. Cue 28 can repeat from 13. Cue 29 starts the exit.
        StartSearch => "start-search", 13;
        Searching => "searching", 16;
        StopSearch => "stop-search", 27;
        Trick1 => "trick1", 36;
        Trick2 => "trick2", 27;
        Trick3 => "trick3", 25;
        Trick4 => "trick4", 39;
        Trick5 => "trick5", 27;
        Trick6 => "trick6", 34;
        Trick7 => "trick7", 26;
    }
}

pub const TRICKS: [Id; 7] = [Id::Trick1, Id::Trick2, Id::Trick3, Id::Trick4, Id::Trick5, Id::Trick6, Id::Trick7];

pub fn get(id: Id) -> &'static Clip {
    &CLIPS[id as usize]
}

impl Clip {
    /// Resolve the palette once per frame. Iterating the source in place keeps animation
    /// from allocating an entire second copy of each frame on every timer tick.
    fn frame(&self, n: usize) -> impl Iterator<Item = u32> {
        let (colors, indices) = match self.pixels {
            Pixels::Rgba(pic) => (pic.bytes(), None),
            Pixels::Indexed(pic) => (PALETTE.bytes(), Some(pic.bytes())),
        };
        let len = (self.w * self.h) as usize;
        let start = n.min(self.frames - 1) * len;
        (start..start + len).map(move |i| {
            let at = 4 * indices.map_or(i, |table| usize::from(table[i]));
            let p = &colors[at..at + 4];
            u32::from_be_bytes([p[3], p[0], p[1], p[2]])
        })
    }

    pub fn icon(&self) -> Icon {
        Icon { width: self.w, height: self.h, pixels: self.frame(0).collect() }
    }

    /// Draw at native size. Clipping also handles the watermark in a narrow file area.
    pub fn draw(&self, fb: &mut Framebuffer, n: usize, x: i32, y: i32) {
        let mut pixels = self.frame(n);
        for dy in 0..self.h {
            for (dx, p) in pixels.by_ref().take(self.w as usize).enumerate() {
                let px = x + dx as i32;
                let py = y + dy;
                match p >> 24 {
                    0 => {}
                    255 => fb.set(px, py, p),
                    a => {
                        let channel = |shift: u32| (((p >> shift) & 255) * a + 127) / 255;
                        let src = a << 24 | channel(16) << 16 | channel(8) << 8 | channel(0);
                        fb.over_premultiplied(px, py, src);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rovers_rest_pose_preserves_the_background() {
        let mut fb = Framebuffer::new(80, 80, 0);
        let rest = get(Id::Idle);
        rest.draw(&mut fb, 0, 0, 0);
        assert_eq!(fb.pixels.iter().filter(|&&p| p != 0).count(), 1976);
        assert_eq!(get(Id::Searching).frame_ms, 100);
        assert_eq!(get(Id::Searching).frames, 16);
    }

    #[test]
    fn the_search_marquee_uses_three_separate_shades() {
        let mut fb = Framebuffer::new(22, 7, 0);
        for i in 0..3 {
            get(Id::ProgressSteps).draw(&mut fb, i, i as i32 * 8, 0);
        }
        assert_eq!(fb.get(0, 3), 0xffc9f4ca);
        assert_eq!(fb.get(8, 3), 0xff95e997);
        assert_eq!(fb.get(16, 3), 0xff62de64);
        assert_eq!(fb.get(6, 3), 0);
    }

    #[test]
    fn a_clipped_watermark_keeps_its_bottom_right_corner() {
        let picture = get(Id::Magnifier);
        let mut full = Framebuffer::new(picture.w, picture.h, 0);
        picture.draw(&mut full, 0, 0, 0);
        let mut small = Framebuffer::new(71, 71, 0);
        let (x, y) = (picture.w - small.width, picture.h - small.height);
        picture.draw(&mut small, 0, -x, -y);
        for row in 0..small.height {
            for col in 0..small.width {
                assert_eq!(small.get(col, row), full.get(x + col, y + row));
            }
        }
    }
}
