//! The places that are not files, in Windows 7's Explorer (GitHub issue 113, 5 and 6): the pictures of
//! the desktop's own icons in the Desktop folder, and the Libraries page, which the navigation
//! pane's Libraries opens (Documents, Music, Pictures and Videos as tiles under its title; measured
//! on the Reference PC, `explorer/libraries.png`).
//!
//! A library is one folder here: the person's own Documents, Music, Pictures or Videos, as the
//! pane's rows open them (Windows 7 showed the public folder's files among them). Its item is a
//! place (`ItemKind::Place`), never a file: it opens, and is never deleted, renamed, cut or moved.
//!
//! PROVISIONAL: the title in the 15-pixel letters Computer's headings have (Windows 7's were about
//! 20); the page's pale blue ground is Computer's plain one.
use super::*;
use crate::art::{Look, Pic, pic_exactly};
use crate::desktop_art::Art;
use crate::desktop_icons::System;
use std::{cell::RefCell, collections::HashMap, sync::Arc};

/// The type a library's item has; its name is one of `LIBRARIES`.
pub const LIBRARY: &str = "Library";
/// The libraries, in the page's order and in the order of their pictures.
pub const LIBRARIES: [&str; 4] = ["Documents", "Music", "Pictures", "Videos"];

const COUNT: usize = 8;
const COMPUTER: usize = 4;
const BIN_FULL: usize = 5;
const BIN_EMPTY: usize = 6;
const DOCUMENTS: usize = 7;
const SMALL: Pic = pic_exactly::<{ COUNT * 16 * 16 * 4 }>("seven/folder-places-16", Look::Win7);
const MIDDLE: Pic = pic_exactly::<{ COUNT * 48 * 48 * 4 }>("seven/folder-places-48", Look::Win7);
const MASTERS: Pic = pic_exactly::<{ COUNT * 256 * 256 * 4 }>("seven/folder-places-hd", Look::Win7);

thread_local! {
    static STOCK: RefCell<HashMap<(usize, i32), Arc<Icon>>> = RefCell::new(HashMap::new());
}

/// Picture `index` at `side` screen pixels: Windows 7's own at 16 and 48, else from the 256 one.
pub(super) fn stock(index: usize, side: i32) -> Arc<Icon> {
    STOCK.with(|store| {
        store
            .borrow_mut()
            .entry((index, side))
            .or_insert_with(|| {
                let piece = |pic: Pic, n: usize| {
                    let len = n * n * 4;
                    crate::luna::icon_of(&pic.bytes()[index * len..(index + 1) * len], n as i32)
                };
                Arc::new(match side {
                    16 => piece(SMALL, 16),
                    48 => piece(MIDDLE, 48),
                    _ => {
                        let len = 256 * 256 * 4;
                        crate::delete_seven::reduced(&MASTERS.bytes()[index * len..(index + 1) * len], side)
                    }
                })
            })
            .clone()
    })
}

/// The desktop's own icon `system` as Windows 7's Desktop folder listed it; the Recycle Bin holding
/// anything or not (`full`: kept as its size, which is not shown).
pub fn desktop_item(system: System, full: bool) -> Item {
    let mut item = Item::system(system);
    if system == System::MyComputer {
        item.name = "Computer".into();
    }
    item.type_name = "System Folder".into();
    item.size = u64::from(full && system == System::RecycleBin);
    item
}

/// The library named `name` (one of `LIBRARIES`), which opens the folder `path`.
pub fn library_item(name: &str, path: String) -> Item {
    Item {
        id: path,
        name: name.into(),
        // (a place, as XP's My Computer's folders: `ItemKind::of`)
        picture: Picture::Art(Art::Folder),
        shortcut: false,
        folder: true,
        type_name: LIBRARY.into(),
        size: 0,
        modified: 0,
    }
}

/// The picture of an item that is no file: one of the desktop's own icons, a library.
pub(super) fn of(item: &Item) -> Option<usize> {
    match item.picture {
        Picture::System(System::MyComputer) => Some(COMPUTER),
        Picture::System(System::MyDocuments) => Some(DOCUMENTS),
        Picture::System(System::RecycleBin) => Some(if item.size > 0 { BIN_FULL } else { BIN_EMPTY }),
        Picture::Art(Art::Folder) if item.type_name == LIBRARY => LIBRARIES.iter().position(|n| *n == item.name),
        _ => None,
    }
}

/// The page's rows above the first tiles, and one tile's height with the gap under it.
pub(crate) const TILES_TOP: i32 = 62;
pub(crate) const TILE_STEP: (i32, i32) = (254, 56);
pub(crate) const TILES_LEFT: i32 = 15;

impl FolderWindow {
    pub(super) fn seven_libraries(&self, fb: &mut Framebuffer, list: Rect, s: &Seven) {
        if list.w <= 0 || list.h <= 0 {
            return;
        }
        let mut tmp = Framebuffer::new(list.w, list.h, 0xfffcfcfc);
        let y = self.view.area().y - list.y;
        crate::kit_letters::group_title(&mut tmp, 18, y + 8, "Libraries", 0xff006e12);
        let about = "Open a library to see your files and arrange them by folder, date, and other properties.";
        crate::kit_letters::cell(&mut tmp, font(), Rect::new(19, y + 31, (list.w - 26).max(1), 16), about, 0xff5a6779);
        tmp.hline(15, y + 55, (list.w - 30).max(0), 0xffd6e5f5);
        for i in self.view.visible_items(list) {
            let item = &self.view.items[i];
            let mut c = self.view.cell(i);
            c.x -= list.x;
            c.y -= list.y;
            let chosen = self.view.is_selected(i);
            if chosen || s.hot_item == Some(i) {
                large::highlight(&mut tmp, c, self.active, chosen);
            }
            if let Some(index) = of(item) {
                crate::kit_letters::stock_picture(&mut tmp, Rect::new(c.x + 4, c.y + 2, 48, 48), index, stock);
            }
            crate::kit_letters::cell(&mut tmp, font(), Rect::new(c.x + 56, c.y + 10, 189, 16), &item.name, 0xff000000);
            crate::kit_letters::cell(&mut tmp, font(), Rect::new(c.x + 56, c.y + 26, 189, 16), LIBRARY, 0xff6d6d6d);
        }
        fb.blit(&tmp, list.x, list.y);
    }
}
