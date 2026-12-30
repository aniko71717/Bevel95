//! The Search Companion's pictures and Rover's clips: bevel-art's raw `.rgba` files
//! (`art/src/search.rs`, which names where each comes from).

use crate::art::{Look, Pic, pic_exactly};
use crate::fb::{Framebuffer, Icon, Rect};

macro_rules! pictures {
    ($($id:ident => $file:literal, $w:literal, $h:literal, $frames:literal, $ms:literal;)*) => {
        /// Every picture and clip.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Id { $($id,)* }
        static CLIPS: &[Clip] = &[$(Clip {
            w: $w,
            h: $h,
            frames: $frames,
            frame_ms: $ms,
            pixels: pic_exactly::<{ $w * $h * $frames * 4 }>(concat!("search/", $file), Look::WinXp),
        },)*];
    };
}

// Name, file, width, height, frames, milliseconds a frame. Sizes are those of the supplied files
// and the 110 ms that of Rover's supplied clips (docs/theme-spec.md, "XP's Search Companion").
pictures! {
    Arrow => "go-small", 16, 16, 1, 0;
    Computer => "mycomputer", 24, 24, 1, 0;
    Documents => "mydocuments", 16, 16, 1, 0;
    Pictures => "mypictures", 16, 16, 1, 0;
    Music => "mymusic", 16, 16, 1, 0;
    Videos => "myvideos", 16, 16, 1, 0;
    Drive => "hardrive", 32, 32, 1, 0;
    File => "searchfile", 32, 32, 1, 0;
    SearchComputer => "searchcomputer", 16, 16, 1, 0;
    Preferences => "preferences", 16, 16, 1, 0;
    TurnOff => "turnoff", 48, 48, 1, 0;
    Help => "help", 32, 32, 1, 0;
    Internet => "internetsearch", 16, 16, 1, 0;
    Learn => "learn", 14, 16, 1, 0;
    NewSearch => "newsearch", 24, 24, 1, 0;
    Index => "index", 16, 15, 1, 0;
    Speech => "speech", 15, 20, 1, 0;
    Balloon => "balloon", 180, 40, 1, 0;
    Magnifier => "magnifier", 162, 150, 1, 0;
    Results16 => "searchresults16", 16, 16, 1, 0;
    Results32 => "searchresults32", 32, 32, 1, 0;
    DropDown => "scrolldown", 15, 18, 1, 0;
    DropDownHot => "scrolldownhover", 15, 18, 1, 0;
    Expand => "dropmarker", 18, 19, 1, 0;
    Collapse => "dropmarker-up", 18, 19, 1, 0;
    Idle => "rover-idle", 80, 80, 1, 0;
    Arrive => "rover-arrive", 80, 80, 20, 110;
    Greet => "rover-greet", 80, 80, 8, 110;
    Hide => "rover-hide", 80, 80, 29, 110;
    Searching => "rover-searching", 80, 80, 15, 110;
    StartSearch => "rover-start-search", 80, 80, 13, 110;
    StopSearch => "rover-stop-search", 80, 80, 23, 110;
    Trick1 => "rover-trick1", 80, 80, 33, 110;
    Trick2 => "rover-trick2", 80, 80, 25, 110;
    Trick3 => "rover-trick3", 80, 80, 23, 110;
    Trick4 => "rover-trick4", 80, 80, 36, 110;
    Trick5 => "rover-trick5", 80, 80, 25, 110;
    Trick6 => "rover-trick6", 80, 80, 20, 110;
    Trick7 => "rover-trick7", 80, 80, 21, 110;
}

pub const TRICKS: [Id; 7] = [Id::Trick1, Id::Trick2, Id::Trick3, Id::Trick4, Id::Trick5, Id::Trick6, Id::Trick7];

/// A picture or clip: `frames` of `w` x `h` pixels, one after another.
#[derive(Debug)]
pub struct Clip {
    pub w: i32,
    pub h: i32,
    pub frames: usize,
    pub frame_ms: u32,
    pixels: Pic,
}

impl Clip {
    /// The first frame as a window's icon.
    pub fn icon(&self) -> Icon {
        crate::luna::icon_of(&self.pixels.bytes()[..(self.w * self.h * 4) as usize], self.w)
    }

    /// Lays frame `n` over `fb` at (x, y).
    pub fn draw(&self, fb: &mut Framebuffer, n: usize, x: i32, y: i32) {
        self.draw_sized(fb, n, Rect::new(x, y, self.w, self.h));
    }

    /// Frame `n` over `r`, scaled by averaging the source pixels under each target pixel.
    pub fn draw_sized(&self, fb: &mut Framebuffer, n: usize, r: Rect) {
        let base = n.min(self.frames.saturating_sub(1)) * (self.w * self.h) as usize;
        let data = self.pixels.bytes();
        for ty in 0..r.h {
            let (y0, y1) = (ty * self.h / r.h, ((ty + 1) * self.h / r.h).max(ty * self.h / r.h + 1));
            for tx in 0..r.w {
                let (x0, x1) = (tx * self.w / r.w, ((tx + 1) * self.w / r.w).max(tx * self.w / r.w + 1));
                let mut sum = [0u32; 4];
                for y in y0..y1 {
                    for x in x0..x1 {
                        let p = premultiplied(data, base + (y * self.w + x) as usize);
                        for (k, s) in sum.iter_mut().enumerate() {
                            *s += (p >> (8 * k)) & 0xFF;
                        }
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as u32;
                let p = sum.iter().enumerate().fold(0, |p, (k, s)| p | ((s / n) << (8 * k)));
                fb.over_premultiplied(r.x + tx, r.y + ty, p);
            }
        }
    }
}

/// Pixel `i` of `.rgba` data as `Framebuffer::over_premultiplied` takes it.
fn premultiplied(data: &[u8], i: usize) -> u32 {
    let p = &data[i * 4..i * 4 + 4];
    let a = u32::from(p[3]);
    let c = |v: u8| (u32::from(v) * a + 127) / 255;
    a << 24 | c(p[0]) << 16 | c(p[1]) << 8 | c(p[2])
}

/// The picture `id`.
pub fn get(id: Id) -> &'static Clip {
    &CLIPS[id as usize]
}
