//! Shift+Delete: files and folders deleted for good, past the Recycle Bin (the person's decision of
//! 2026-12-31), after the look's own question for that (`confirm::ask_for_good`). Nothing takes this
//! back, so:
//! - Windows' own file machinery does it (SHFileOperation without FOF_ALLOWUNDO); Bevel95 never walks
//!   a folder and removes what is in it itself. FOF_NO_CONNECTED_ELEMENTS: with a saved web page
//!   Windows would take its "_files" folder too, which the question did not name.
//! - What goes is exactly what the question named: each item's `Mark` is read as the question opens
//!   and again right before the deletion; one item gone, changed or replaced, or a mark that cannot be
//!   read, and nothing at all is deleted.
//! - A path Windows would read as another one (a name ending in a dot or a space, a pattern, a
//!   relative path) is refused (`plain_path`).
//! - Undo cannot take it back: the list is emptied, by the rule for every operation that cannot be
//!   recorded (`undo::record`), and before Windows begins, so that no Undo reaches past it while it
//!   runs or after a program that ended in the middle. (So also when Windows then deletes nothing.)
//!
//! Items on a drive without a Recycle Bin (`Way::NoBin`) are asked about the same way without Shift:
//! Windows deletes them for good whatever the question said.

use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use bevel_core::desktop::ItemKind;
use bevel_core::drag::{Identity, Recorded};
use windows_sys::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NO_CONNECTED_ELEMENTS, FOF_NOCONFIRMATION};

use crate::file_ops::{self, Target, log};

/// Whether Shift is held at the moment an entry of a menu is chosen: by the keyboard's state as this
/// thread's input saw it and as it is now, both. A Shift just let go, or one only the other tells of,
/// is no Shift: Delete then goes to the Recycle Bin. (A key's own Shift comes with the key.)
pub fn shift_at_choice() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState, VK_SHIFT};
    // SAFETY: plain queries of the keyboard.
    unsafe { GetKeyState(i32::from(VK_SHIFT)) < 0 && GetAsyncKeyState(i32::from(VK_SHIFT)) < 0 }
}

/// Where deleted items go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// To the Recycle Bin.
    Bin,
    /// Without Shift, on a drive that has no Recycle Bin: asked about as for good, and Windows still
    /// told to recycle what it can (a network folder can have a Recycle Bin after all).
    NoBin,
    /// Shift was held.
    ForGood,
}

/// The way the deletion of `targets` goes; `shift`: Shift+Delete, or Delete chosen with Shift held.
pub fn way_of(targets: &[Target], shift: bool) -> Way {
    if shift {
        Way::ForGood
    } else if targets.iter().any(|t| no_bin(Path::new(&t.id))) {
        Way::NoBin
    } else {
        Way::Bin
    }
}

/// Whether `path` is on a drive Windows keeps no Recycle Bin on: any but a fixed one, by Windows' list
/// of drives (no disk is asked). In doubt it is taken to have one: Windows then asks its own question
/// before it deletes for good (FOF_WANTNUKEWARNING, `file_ops::delete`).
fn no_bin(path: &Path) -> bool {
    match path.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::UNC(..) => true,
            Prefix::Disk(letter) => {
                let root = crate::util::wide(&format!("{}:\\", letter as char));
                // SAFETY: a null-terminated root path.
                binless(unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) })
            }
            _ => false,
        },
        _ => false,
    }
}

/// GetDriveTypeW's answers: removable, network, CD, RAM disk.
fn binless(drive_type: u32) -> bool {
    matches!(drive_type, 2 | 4 | 5 | 6)
}

/// Whether `path` is one whole path that Windows' file machinery reads as exactly this item: a drive or
/// a share and at least one name below its root; no "..", no pattern, no stream, no name ending in a
/// dot or a space (Windows drops those and would take the item of the shorter name), not longer than
/// the machinery takes.
fn plain_path(path: &Path) -> bool {
    let Some(text) = path.to_str() else { return false };
    let mut parts = path.components();
    let rooted = matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::UNC(..)))
        && matches!(parts.next(), Some(Component::RootDir));
    let names: Vec<_> = parts.collect();
    if !rooted || names.is_empty() || !names.iter().all(|c| matches!(c, Component::Normal(_))) {
        return false;
    }
    // (`components` passes over ".", "/" and doubled separators: the text itself is looked at too)
    let written = names.iter().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("\\");
    text.ends_with(&format!("\\{written}"))
        && text.encode_utf16().count() < 260
        && names.iter().all(|c| {
            let name = c.as_os_str().to_string_lossy();
            !name.ends_with(['.', ' ']) && !name.contains(['*', '?', '"', '<', '>', '|', ':', '/', '\0'])
        })
}

/// Which very item a path held and what it was like: its identity where the volume keeps one, its kind,
/// size and times. (A folder's own times: something put into it or taken out of it changes them; a
/// change deeper inside does not show.)
#[derive(Clone, Debug, PartialEq, Eq)]
struct Mark {
    identity: Option<Identity>,
    folder: bool,
    attributes: u32,
    size: u64,
    written: u64,
    made: u64,
}

impl Mark {
    /// Read only, a link not followed; None: nothing is there, or it cannot be read.
    fn of(path: &Path) -> Option<Mark> {
        use std::os::windows::fs::MetadataExt;
        const DIRECTORY: u32 = 0x10;
        let m = path.symlink_metadata().ok()?;
        // (a link to a folder shows as a folder; Windows then deletes the link alone)
        let folder = m.file_attributes() & DIRECTORY != 0;
        Some(Mark {
            identity: crate::undo::identity_of(path.to_str()?),
            folder,
            attributes: m.file_attributes(),
            size: if folder { 0 } else { m.len() },
            written: m.last_write_time(),
            made: m.creation_time(),
        })
    }
}

/// How long a Yes given within `MARKS_FRESH` of the question waits for the marks; a later Yes finds them
/// there or is refused (marks read long after the question opened could be another item's).
const MARKS_WAIT: Duration = Duration::from_secs(10);
const MARKS_FRESH: Duration = Duration::from_secs(2);

/// The items a question names, their marks being read on a thread of their own from the moment it is
/// asked (a drive that does not answer must not hold the window).
pub struct Asked {
    items: Vec<PathBuf>,
    marks: Receiver<Vec<Option<Mark>>>,
    since: Instant,
}

impl Asked {
    /// The marks at Yes; none when they did not come in time.
    fn marks(&self) -> Vec<Option<Mark>> {
        let wait = if self.since.elapsed() <= MARKS_FRESH { MARKS_WAIT } else { Duration::ZERO };
        self.marks.recv_timeout(wait).unwrap_or_default()
    }

    /// None, and nothing is to be asked: one of `targets` cannot be deleted this way.
    pub fn of(targets: &[Target]) -> Option<Asked> {
        let ok = |t: &Target| t.is_file() && plain_path(Path::new(&t.id)) && !bevel_core::drag::in_recycle_bin(&t.id);
        if targets.is_empty() || !targets.iter().all(ok) {
            log("Delete for good: refused, an item's name cannot be handed to Windows for certain");
            return None;
        }
        let named: Vec<(PathBuf, bool)> = targets.iter().map(|t| (PathBuf::from(&t.id), t.kind == ItemKind::Folder)).collect();
        let items = named.iter().map(|(p, _)| p.clone()).collect();
        let (tell, marks) = std::sync::mpsc::channel();
        crate::worker::spawn("delete for good marks", move || {
            // (what the question calls a file must be one, a folder a folder)
            drop(tell.send(named.iter().map(|(p, folder)| Mark::of(p).filter(|m| m.folder == *folder)).collect()));
        })
        .ok()?;
        Some(Asked { items, marks, since: Instant::now() })
    }
}

/// How a deletion for good ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Every item is gone.
    Gone,
    /// Windows deleted a part or nothing (its own message told why, or the person stopped it).
    NotAll,
    /// Nothing was handed to Windows: an item was gone, changed or not to be told apart.
    Refused,
}

/// The deletion after Yes, on a file job's thread. `still`: the asker's own check, made last.
pub fn delete(asked: Asked, way: Way, still: impl FnOnce() -> bool) -> End {
    delete_with(asked, still, |from| file_ops::file_operation(FO_DELETE, from, None, flags(way)), crate::undo::record)
}

/// Windows' flags for `way`: only with Shift is it told to keep nothing.
fn flags(way: Way) -> u32 {
    let quiet = FOF_NOCONFIRMATION | FOF_NO_CONNECTED_ELEMENTS;
    if way == Way::ForGood { quiet } else { quiet | FOF_ALLOWUNDO }
}

fn delete_with(asked: Asked, still: impl FnOnce() -> bool, op: impl FnOnce(&[&Path]) -> Result<bool, i32>, record: impl FnOnce(Recorded)) -> End {
    let marks = asked.marks();
    let same = marks.len() == asked.items.len()
        && asked.items.iter().zip(&marks).all(|(p, was)| was.is_some() && Mark::of(p) == *was)
        && still();
    if !same {
        log("Delete for good: an item is gone or changed since the question was asked; nothing was deleted");
        return End::Refused;
    }
    record(Recorded::Unproven);
    let from: Vec<&Path> = asked.items.iter().map(PathBuf::as_path).collect();
    let r = op(&from);
    let gone = asked.items.iter().filter(|p| file_ops::free_now(&p.to_string_lossy())).count();
    match r {
        Ok(done) => log(&format!("Delete for good: {gone} of {} item(s) gone{}", from.len(), if done { "" } else { " (stopped)" })),
        Err(e) => log(&format!("Delete for good: {gone} of {} item(s) gone; Windows' file machinery said 0x{e:X}", from.len())),
    }
    file_ops::changed();
    if gone == from.len() { End::Gone } else { End::NotAll }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn target(p: &Path) -> Target {
        Target { id: p.to_string_lossy().into_owned(), name: "made up".into(), kind: if p.is_dir() { ItemKind::Folder } else { ItemKind::File } }
    }

    fn file(dir: &Path, name: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, name.as_bytes()).unwrap();
        p
    }

    /// `delete` with Windows' real machinery, what it leaves for Undo caught instead of written.
    fn really(asked: Asked, way: Way) -> (End, Option<Recorded>) {
        let left = RefCell::new(None);
        let end = delete_with(asked, || true, |from| file_ops::file_operation(FO_DELETE, from, None, flags(way)), |r| *left.borrow_mut() = Some(r));
        (end, left.into_inner())
    }

    /// Nothing may reach Windows in these.
    fn refused(asked: Asked) {
        let end = delete_with(asked, || true, |_| panic!("handed to Windows"), |_| panic!("the Undo list was touched"));
        assert_eq!(end, End::Refused);
    }

    #[test]
    fn only_shift_leaves_the_recycle_bin_out() {
        assert_eq!(flags(Way::ForGood) & FOF_ALLOWUNDO, 0);
        for way in [Way::Bin, Way::NoBin] {
            assert_ne!(flags(way) & FOF_ALLOWUNDO, 0, "{way:?}");
        }
        let here = [target(Path::new(r"C:\made up\a.txt"))];
        assert_eq!((way_of(&here, true), way_of(&here, false)), (Way::ForGood, Way::Bin));
        let share = [target(Path::new(r"C:\made up\a.txt")), target(Path::new(r"\\made-up\share\b.txt"))];
        assert_eq!((way_of(&share, true), way_of(&share, false)), (Way::ForGood, Way::NoBin));
        // Unknown, no root, removable, fixed, network, CD, RAM disk.
        assert_eq!([0, 1, 2, 3, 4, 5, 6].map(binless), [false, false, true, false, true, true, true]);
    }

    #[test]
    fn a_path_windows_would_read_as_another_is_refused() {
        for yes in [r"C:\a", r"C:\a b\c.d.txt", r"\\server\share\a", r"C:\.hidden", r"C:\a\{x}~1"] {
            assert!(plain_path(Path::new(yes)), "{yes}");
        }
        for no in [
            "", r"C:\", r"C:", r"C:a", r"a\b", r"\a", r"\\server\share", r"\\server\share\", r"C:\a\..\b", r"C:\a\.\b", r"C:\a\b.", r"C:\a.\b", r"C:\a\b ",
            r"C:\a\*", r"C:\a\?.txt", r"C:\a\b:c", "C:/a/b", r"C:\a\\b", r"C:\a\b\", r"\\?\C:\a\b", r"\\.\C:\a", "::{645FF040-5081-101B-9F08-00AA002F954E}",
        ] {
            assert!(!plain_path(Path::new(no)), "{no}");
        }
        assert!(!plain_path(Path::new(&format!(r"C:\{}", "a".repeat(260)))));
        assert!(Asked::of(&[]).is_none());
        let system = Target { id: r"C:\a".into(), name: String::new(), kind: ItemKind::Drive };
        assert!(Asked::of(&[system]).is_none(), "only files and folders");
        assert!(Asked::of(&[target(Path::new(r"C:\$Recycle.Bin\S-1-5-21\$Rabc.txt"))]).is_none());
    }

    /// Windows' real machinery on made-up items: a file, a folder with things in it, and only those:
    /// a saved page's "_files" folder, which Windows would take along, stays; a link goes without
    /// what it points at. Undo's list is emptied.
    #[test]
    fn exactly_the_items_named_go() {
        let dir = crate::undo::tests::scratch("for good");
        let page = file(&dir, "Bevel95 test page.htm");
        let beside = dir.join("Bevel95 test page_files");
        std::fs::create_dir_all(&beside).unwrap();
        file(&beside, "Bevel95 test picture.txt");
        let folder = dir.join("Bevel95 test folder");
        std::fs::create_dir_all(folder.join("Bevel95 test inner")).unwrap();
        file(&folder.join("Bevel95 test inner"), "Bevel95 test deep.txt");
        let kept = file(&dir, "Bevel95 test kept.txt");
        // Inside the folder a link to another folder (a junction): the link goes with it, never what
        // it leads to.
        let junction = |link: &Path| {
            let made = crate::quiet::command("cmd").args(["/c", "mklink", "/J"]).arg(link).arg(&beside).output().unwrap();
            assert!(made.status.success(), "the junction was made");
        };
        junction(&folder.join("Bevel95 test inner link"));
        let asked = Asked::of(&[target(&page), target(&folder)]).unwrap();
        assert_eq!(really(asked, Way::ForGood), (End::Gone, Some(Recorded::Unproven)));
        assert!(!page.exists() && !folder.exists());
        assert!(beside.join("Bevel95 test picture.txt").exists() && kept.exists());
        // Such a link itself: the link goes, never the folder it leads to.
        let link = dir.join("Bevel95 test link");
        junction(&link);
        assert_eq!(really(Asked::of(&[target(&link)]).unwrap(), Way::ForGood).0, End::Gone);
        assert!(link.symlink_metadata().is_err() && beside.join("Bevel95 test picture.txt").exists(), "the link alone");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An item gone, replaced, or changed while the question showed, or the asker's own check saying no:
    /// nothing is handed to Windows, not even the items that are still the same.
    #[test]
    fn a_changed_item_stops_the_whole_deletion() {
        let dir = crate::undo::tests::scratch("for good changed");
        let (a, b) = (file(&dir, "Bevel95 test a.txt"), file(&dir, "Bevel95 test b.txt"));
        let both = || {
            let asked = Asked::of(&[target(&a), target(&b)]).unwrap();
            // (the marks are read before the change, as while a question waits)
            let marks = asked.marks.recv().unwrap();
            assert!(marks.iter().all(Option::is_some));
            let (tell, again) = std::sync::mpsc::channel();
            tell.send(marks).unwrap();
            Asked { marks: again, ..asked }
        };
        let asked = both();
        std::fs::write(&b, b"longer than it was before, by the person").unwrap();
        refused(asked);
        let asked = both();
        std::fs::rename(&b, dir.join("Bevel95 test away.txt")).unwrap();
        refused(asked);
        std::fs::copy(dir.join("Bevel95 test away.txt"), &b).unwrap();
        let asked = both();
        std::fs::remove_file(&b).unwrap();
        std::fs::create_dir(&b).unwrap();
        refused(asked);
        std::fs::remove_dir(&b).unwrap();
        file(&dir, "Bevel95 test b.txt");
        assert_eq!(delete_with(both(), || false, |_| panic!("handed to Windows"), |_| panic!("recorded")), End::Refused);
        // Gone before it was even asked about, and marks that never came.
        let gone = Target { id: dir.join("Bevel95 test nothing.txt").to_string_lossy().into_owned(), name: String::new(), kind: ItemKind::File };
        refused(Asked::of(&[target(&a), gone]).unwrap());
        let (tell, never) = std::sync::mpsc::channel();
        drop(tell);
        refused(Asked { items: vec![a.clone()], marks: never, since: Instant::now() });
        // A Yes long after the question: marks that are not there by then are not waited for.
        let (tell, late) = std::sync::mpsc::channel();
        let long_ago = Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
        refused(Asked { items: vec![a.clone()], marks: late, since: long_ago });
        drop(tell);
        // A folder something was put into meanwhile, and one replaced by another of its name.
        let folder = dir.join("Bevel95 test folder");
        std::fs::create_dir(&folder).unwrap();
        let ask = || {
            let asked = Asked::of(&[target(&folder)]).unwrap();
            let marks = asked.marks.recv().unwrap();
            let (tell, again) = std::sync::mpsc::channel();
            tell.send(marks).unwrap();
            Asked { marks: again, ..asked }
        };
        let asked = ask();
        // (the disk's clock goes in steps of up to 16 ms: a person's change is never in the same one)
        std::thread::sleep(Duration::from_millis(50));
        file(&folder, "Bevel95 test new.txt");
        refused(asked);
        let asked = ask();
        std::fs::rename(&folder, dir.join("Bevel95 test folder away")).unwrap();
        std::fs::create_dir(&folder).unwrap();
        refused(asked);
        assert!(folder.exists() && dir.join("Bevel95 test folder away").join("Bevel95 test new.txt").exists());
        assert!(a.exists() && b.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Undo's list is emptied before Windows begins (so also when it then fails, or the program ends in
    /// the middle), and an end with a part left is told as such.
    #[test]
    fn what_cannot_be_taken_back_empties_the_undo_list_first() {
        let dir = crate::undo::tests::scratch("for good undo");
        let (a, b) = (file(&dir, "Bevel95 test a.txt"), file(&dir, "Bevel95 test b.txt"));
        let run = |op: &dyn Fn() -> Result<bool, i32>| {
            let left = RefCell::new(None);
            let op = |_: &[&Path]| {
                assert_eq!(*left.borrow(), Some(Recorded::Unproven), "emptied by now");
                op()
            };
            delete_with(Asked::of(&[target(&a), target(&b)]).unwrap(), || true, op, |r| *left.borrow_mut() = Some(r))
        };
        assert_eq!((run(&|| Err(0x78)), run(&|| Ok(false))), (End::NotAll, End::NotAll));
        let part = run(&|| {
            std::fs::remove_file(&a).unwrap();
            Err(0x78)
        });
        assert_eq!(part, End::NotAll);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Read in the sources: files are deleted for good past the Recycle Bin here alone, and here only
    /// by the way the asker chose with Shift.
    #[test]
    fn windows_is_told_to_delete_in_two_places_only() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
        let mut found = Vec::new();
        let mut stack = vec![root.join("platform"), root.join("programs")];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    if !p.ends_with("tests") && !p.ends_with("target") {
                        stack.push(p);
                    }
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let text = std::fs::read_to_string(&p).unwrap_or_default();
                    let code = text.split("#[cfg(test)]\nmod tests").next().unwrap_or("");
                    for line in code.lines().filter(|l| l.contains("(FO_DELETE,")) {
                        found.push(format!("{}: {}", p.file_name().unwrap().to_string_lossy(), line.trim()));
                    }
                }
            }
        }
        found.sort();
        assert_eq!(found.len(), 2, "{found:#?}");
        assert!(found[0].starts_with("file_ops.rs") && found[0].contains("FOF_ALLOWUNDO"), "{found:#?}");
        assert!(found[1].starts_with("for_good.rs") && found[1].contains("flags(way)"), "{found:#?}");
    }
}
