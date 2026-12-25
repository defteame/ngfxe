// SPDX-License-Identifier: MPL-2.0

//! A memory card for a phone: a new one with a person's files on it ([`new_card`], [`new_card_of`] by its size or by what
//! they need), files and folders added to one and deleted from it as a card reader does ([`add_files`], [`add_folder`],
//! [`delete_files`], [`delete_folders`]), and what is told of one ([`told`]).
//!
//! A file goes on the card under its own name, in its own folders. A name a card cannot have is made one it can, as a saved
//! file's is on a computer; of two that differ in case alone the second gets a number, and so does a file added beside one of
//! its name: nothing on a card is written over. Files added with no folder named go where their kinds do ([`card_home`]).

use ngfxe_fw_media::PhoneTime;
use ngfxe_fw_media::card::{self, Card, EditError, MakeError, NewFile, NotChanged, NotMade, Unread};
use ngfxe_media::kind::extension_of;
use ngfxe_media::names::Taken;
use ngfxe_media::{Hint, Kind, sniff};

pub use ngfxe_card::{CardError, Image, MAGIC, SECTORS_32_MB};

use crate::places::card_home;

/// The sizes a new card is offered in: its name in megabytes, as cards are sold, and its sectors.
pub const SIZES: [(u32, u32); 5] = [
    (32, SECTORS_32_MB),
    (64, 2 * SECTORS_32_MB),
    (128, 4 * SECTORS_32_MB),
    (256, 8 * SECTORS_32_MB),
    (512, 16 * SECTORS_32_MB),
];

/// The sizes the apps offer a new card in, megabytes: a card with a person's files and no size asked is the smallest of them
/// that holds the files ([`new_card_of`]).
pub const OFFERED_MB: [u32; 3] = [32, 64, 128];

/// A person's file for a card.
#[derive(Clone, Debug, Default)]
pub struct Given {
    /// Its path under what was chosen, `/`-separated (`Holiday/Beach.jpg`).
    pub path: String,
    /// Its bytes; `None` for a folder.
    pub data: Option<Vec<u8>>,
    /// When it was last changed, by the person's clock.
    pub time: Option<PhoneTime>,
}

/// A person's file for a card before its bytes are read: its path under what was chosen, `/`-separated, and its length.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked {
    /// Its path under what was chosen (`Holiday/Beach.jpg`).
    pub path: String,
    /// Its bytes' length.
    pub len: u64,
}

/// One part of a name as a card can have it.
fn safe(part: &str) -> String {
    let good = |c: char| !c.is_control() && !matches!(c, '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|');
    let s: String = part.chars().map(|c| if good(c) { c } else { '_' }).collect();
    let s = s.trim().trim_end_matches(['.', ' ']);
    // 255 units with room for a number
    let mut units = 0;
    let cut = s.chars().take_while(|c| {
        units += c.len_utf16();
        units <= 240
    });
    let s: String = cut.collect();
    if s.is_empty() { String::from("file") } else { s }
}

/// A new card of `sectors`, formatted at `now`, with `files` on it.
///
/// # Errors
/// In words for a person: the files do not fit, or there is no card of that size.
pub fn new_card(sectors: u32, now: PhoneTime, files: &[Given]) -> Result<Image, String> {
    let mut taken = Taken::default();
    let placed: Vec<(Vec<String>, String)> = files
        .iter()
        .map(|f| {
            let parts: Vec<String> = f.path.split('/').filter(|p| !p.is_empty()).map(safe).collect();
            let path = if f.data.is_some() {
                taken.free(&parts.join("/"))
            } else {
                parts.join("/")
            };
            let mut parts: Vec<String> = path.split('/').map(str::to_owned).collect();
            let name = parts.pop().unwrap_or_default();
            (parts, name)
        })
        .collect();
    let new: Vec<NewFile<'_>> = files
        .iter()
        .zip(&placed)
        .filter(|(_, (_, name))| !name.is_empty())
        .map(|(f, (folder, name))| NewFile {
            folder,
            name,
            data: f.data.as_deref(),
            time: f.time,
        })
        .collect();
    card::make(sectors, now, &new).map_err(|e| match e {
        NotMade::Files(MakeError::Full { need, room }) => format!(
            "The files need {} and the memory card has room for {}.",
            mb_up(need),
            mb_down(room)
        ),
        e => format!("The memory card could not be made: {e}."),
    })
}

/// A new card of `mb` megabytes ([`SIZES`]), formatted at `now`, with `files` on it; `mb` 0: of the smallest size the apps
/// offer ([`OFFERED_MB`]) that holds them.
///
/// # Errors
/// In words for a person: no card has that size, or the files do not fit (on the largest offered, where no size was asked).
pub fn new_card_of(mb: u32, now: PhoneTime, files: &[Given]) -> Result<Image, String> {
    if mb != 0 {
        let sectors = SIZES.iter().find(|(m, _)| *m == mb).map(|(_, s)| *s);
        let sectors = sectors.ok_or_else(|| format!("A card is 32, 64, 128, 256 or 512 MB, not {mb}."))?;
        return new_card(sectors, now, files);
    }
    let mut why = String::from("There is no memory card of that size.");
    for (_, sectors) in SIZES.iter().filter(|(m, _)| OFFERED_MB.contains(m)) {
        match new_card(*sectors, now, files) {
            Ok(card) => return Ok(card),
            Err(e) => why = e,
        }
    }
    Err(why)
}

/// What is told of a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    /// Its size, bytes.
    pub size: u64,
    /// What its files and folders take, and the room there is for them, bytes; `None` where its files can't be read.
    pub space: Option<(u64, u64)>,
    /// Its files.
    pub files: usize,
    /// Why its files can't be read: it is not formatted yet, or not as a phone reads it.
    pub unread: Option<Unread>,
}

/// What is told of `image`.
#[must_use]
pub fn told(image: &Image) -> Told {
    let size = u64::from(image.sectors()) * ngfxe_card::SECTOR as u64;
    match Card::open(image) {
        Ok(c) => Told {
            size,
            space: Some(c.space()),
            files: c.entries().len(),
            unread: None,
        },
        Err(e) => Told {
            size,
            space: None,
            files: 0,
            unread: Some(e),
        },
    }
}

/// Megabytes for a person to a tenth, rounded up: what a refusal says is needed.
fn mb_up(n: u64) -> String {
    format!("{:.1} MB", n.div_ceil(100_000) as f64 / 10.0)
}

/// Megabytes to a tenth, rounded down: the room a refusal says (`mb_up` the need, so the two never read alike where the
/// one is more than the other).
fn mb_down(n: u64) -> String {
    format!("{:.1} MB", (n / 100_000) as f64 / 10.0)
}

/// Why a card was not changed, in words for a person.
fn words(e: &NotChanged) -> String {
    match e {
        NotChanged::Unread(Unread::Blank) => {
            String::from("The memory card is not formatted yet: the phone formats it.")
        }
        NotChanged::Unread(Unread::NoVolume(_)) => String::from("The memory card's files can't be read."),
        NotChanged::Edit(EditError::Full { need, free }) => {
            format!(
                "The files need {} and the memory card has {} free.",
                mb_up(*need),
                mb_down(*free)
            )
        }
        NotChanged::Edit(EditError::TopFull) => {
            String::from("The memory card's top folder is full. Put the files into one of its folders.")
        }
        NotChanged::Edit(e) => format!("The memory card was not changed: {e}."),
    }
}

/// The paths of what is on `image` already, as [`Taken`] has them: a file added beside one is given another name.
fn taken_on(image: &Image) -> Taken {
    let mut taken = Taken::default();
    if let Ok(c) = Card::open(image) {
        for f in c.folders() {
            let mut path = f.folder.clone();
            path.push(f.name.clone());
            // a folder's own path is taken by a file in it
            taken.free(&format!("{}/.", path.join("/")));
        }
        for e in c.entries() {
            taken.free(e.path().trim_start_matches('/'));
        }
    }
    taken
}

/// Puts `files` into `folder` of the card `image` (its names from the card's top; a folder not there is made; `None`: each
/// file into its kind's own, [`card_home`]), as a card reader does: each under its own path below the folder, made one a card
/// can have, and given a number where a file of that name is there. All of them or none: their paths on the card.
///
/// # Errors
/// In words for a person: they do not fit, or the card can't be read; the card is as it was.
pub fn add_files(
    image: &mut Image,
    folder: Option<&[String]>,
    files: &[Given],
    now: PhoneTime,
) -> Result<Vec<String>, String> {
    let mut taken = taken_on(image);
    let files: Vec<(Vec<String>, &Given, &[u8])> = files
        .iter()
        .filter_map(|f| {
            let data = f.data.as_deref()?;
            let base = base_of(folder, || Some(sniff(data, Hint::name(&f.path)).kind));
            Some((base, f, data))
        })
        .collect();
    // more than the room left: said as before they are read, in the same words, nothing written
    let picked = files.iter().map(|(base, f, data)| {
        let len = u64::try_from(data.len()).unwrap_or(u64::MAX);
        (base.clone(), f.path.as_str(), len)
    });
    if let Some(why) = needs(image, &taken, picked) {
        return Err(why);
    }
    let mut changed = image.clone();
    let mut put = Vec::new();
    for (base, f, data) in files {
        let (path, parts, name) = placed(&base, &mut taken, &f.path);
        card::add(&mut changed, &parts, &name, data, f.time.unwrap_or(now)).map_err(|e| words(&e))?;
        put.push(path);
    }
    *image = changed;
    Ok(put)
}

/// The folder a file goes into, its names from the card's top: `folder`, or with none its `kind`'s own.
fn base_of(folder: Option<&[String]>, kind: impl FnOnce() -> Option<Kind>) -> Vec<String> {
    match folder {
        Some(f) => f.iter().map(|f| safe(f)).collect(),
        None => kind().and_then(card_home).map(str::to_owned).into_iter().collect(),
    }
}

/// Where a person's file of `path` goes under the folder `base` of a card whose paths `taken` has: its path, its folders
/// and its name, a number given where one of its name is there already.
fn placed(base: &[String], taken: &mut Taken, path: &str) -> (String, Vec<String>, String) {
    let mut parts = base.to_vec();
    parts.extend(path.split('/').filter(|p| !p.is_empty()).map(safe));
    let path = taken.free(&parts.join("/"));
    let mut parts: Vec<String> = path.split('/').map(str::to_owned).collect();
    let name = parts.pop().unwrap_or_default();
    (path, parts, name)
}

/// A time for entries that are only counted, never written: what a file takes does not change with it.
const COUNTED: PhoneTime = PhoneTime {
    year: 2004,
    month: 1,
    day: 1,
    hour: 0,
    minute: 0,
    second: 0,
};

/// Why `files` can't go into `folder` of the card `image`, said before any is read: they take more than the room left, as
/// the card holds them (their bytes in whole clusters, the folders made for them and their folders' entries, counted as
/// adding them takes them, `ngfxe_fw_media::card::need`), with no `folder` each by its name's kind. `None` where they fit, or
/// where something else would stop them (adding them says what).
#[must_use]
pub fn too_much(image: &Image, folder: Option<&[String]>, files: &[Picked]) -> Option<String> {
    let named = files.iter().map(|f| {
        let base = base_of(folder, || Kind::of_extension(extension_of(&f.path)?));
        (base, f.path.as_str(), f.len)
    });
    needs(image, &taken_on(image), named)
}

/// Why `files`, each with the folder it goes into, its path and its length, can't go on a card whose paths `taken` has, each
/// named as [`add_files`] names it.
fn needs<'f>(image: &Image, taken: &Taken, files: impl Iterator<Item = (Vec<String>, &'f str, u64)>) -> Option<String> {
    let mut taken = taken.clone();
    let files: Vec<(Vec<String>, String, u64)> = files
        .map(|(base, path, len)| {
            let (_, parts, name) = placed(&base, &mut taken, path);
            (parts, name, len)
        })
        .collect();
    match card::need(image, &files, COUNTED) {
        Err(e @ NotChanged::Edit(EditError::Full { .. })) => Some(words(&e)),
        _ => None,
    }
}

/// Deletes `files`, each by its folders from the card's top and its name, from the card `image`, as a card reader does. All of
/// them or none.
///
/// # Errors
/// In words for a person: one is not there, or the card can't be read; the card is as it was.
pub fn delete_files(image: &mut Image, files: &[(Vec<String>, String)]) -> Result<(), String> {
    let mut changed = image.clone();
    for (folder, name) in files {
        card::delete(&mut changed, folder, name).map_err(|e| match e {
            NotChanged::Edit(EditError::NoFile(_) | EditError::NoFolder(_)) => {
                String::from("A file to delete is no longer on the memory card.")
            }
            e => words(&e),
        })?;
    }
    *image = changed;
    Ok(())
}

/// Makes a folder `name` in `folder` of the card `image` (its names from the card's top; none: at the top), with nothing in
/// it, as a card reader does: its path on the card, under a name a card can have.
///
/// # Errors
/// In words for a person: something of that name is there, or the card is full or can't be read; the card is as it was.
pub fn add_folder(image: &mut Image, folder: &[String], name: &str, now: PhoneTime) -> Result<String, String> {
    let name = safe(name);
    card::add_folder(image, folder, &name, now).map_err(|e| match e {
        NotChanged::Edit(EditError::There(n)) if n == name => {
            format!("There is a file or folder named {n} already.")
        }
        NotChanged::Edit(EditError::NoFolder(_)) => String::from("This folder is no longer on the memory card."),
        NotChanged::Edit(EditError::Full { .. }) => String::from("The memory card is full."),
        e => words(&e),
    })?;
    let path: Vec<&str> = folder.iter().map(String::as_str).chain([name.as_str()]).collect();
    Ok(path.join("/"))
}

/// Deletes `folders`, each its names from the card's top, with all there is in them from the card `image`, as a card reader
/// does. All of them or none.
///
/// # Errors
/// In words for a person: one is not there, or the card can't be read; the card is as it was.
pub fn delete_folders(image: &mut Image, folders: &[Vec<String>]) -> Result<(), String> {
    let mut changed = image.clone();
    for folder in folders {
        card::delete_folder(&mut changed, folder).map_err(|e| match e {
            NotChanged::Edit(EditError::NoFolder(_)) => {
                String::from("A folder to delete is no longer on the memory card.")
            }
            e => words(&e),
        })?;
    }
    *image = changed;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: PhoneTime = PhoneTime {
        year: 2004,
        month: 6,
        day: 1,
        hour: 12,
        minute: 0,
        second: 0,
    };

    fn picked(path: &str, len: u64) -> Picked {
        Picked {
            path: path.to_owned(),
            len,
        }
    }

    fn given(path: &str, data: &[u8]) -> Given {
        Given {
            path: path.to_owned(),
            data: Some(data.to_vec()),
            time: None,
        }
    }

    #[test]
    fn a_person_s_files_go_on_under_names_a_card_can_have() {
        let files = [
            given("Beach.jpg", b"1"),
            given("beach.JPG", b"2"),
            given("What: now?.txt", b"3"),
            given("Holiday/Day 1/Sea.jpg", b"4"),
            given("dots...", b"5"),
        ];
        let card = new_card(SECTORS_32_MB, NOW, &files).unwrap();
        let c = Card::open(&card).unwrap();
        let mut paths: Vec<String> = c.entries().iter().map(ngfxe_fw_media::Entry::path).collect();
        paths.sort();
        assert_eq!(
            paths,
            [
                "/Beach.jpg",
                "/Holiday/Day 1/Sea.jpg",
                "/What_ now_.txt",
                "/beach (2).JPG",
                "/dots"
            ]
        );
        let t = told(&card);
        assert_eq!((t.size, t.files, t.unread), (32_112_640, 5, None));
        assert_eq!(
            t.space,
            Some((7 * 2048, 32_030_720)),
            "five files and two folders, a cluster each"
        );
    }

    #[test]
    fn a_card_too_small_says_so_in_megabytes_and_a_blank_one_is_not_formatted() {
        let big = [given("Film.3gp", &vec![1; 40_000_000])];
        let e = new_card(SECTORS_32_MB, NOW, &big).unwrap_err();
        // what the files' clusters take, rounded up; the room rounded down
        assert_eq!(e, "The files need 40.1 MB and the memory card has room for 32.0 MB.");
        assert!(new_card(SIZES[1].1, NOW, &big).is_ok());
        for (mb, sectors) in SIZES {
            let t = told(&new_card(sectors, NOW, &[]).unwrap());
            assert!(
                (1_000_000 * u64::from(mb)..1_100_000 * u64::from(mb)).contains(&t.size),
                "{mb} MB: {}",
                t.size
            );
        }
        let blank = told(&Image::blank(SECTORS_32_MB).unwrap());
        assert_eq!(blank.unread, Some(Unread::Blank));
    }

    #[test]
    fn a_card_with_files_and_no_size_asked_is_the_smallest_offered_that_holds_them() {
        let size = |files: &[Given]| new_card_of(0, NOW, files).map(|c| told(&c).size);
        assert_eq!(size(&[given("Song.mp3", b"1")]), Ok(32_112_640));
        assert_eq!(size(&[given("Film.3gp", &vec![1; 40_000_000])]), Ok(64_225_280));
        assert_eq!(size(&[given("Film.3gp", &vec![1; 100_000_000])]), Ok(128_450_560));
        let too = size(&[given("Film.3gp", &vec![1; 140_000_000])]).unwrap_err();
        assert!(
            too.starts_with("The files need 140.1 MB and the memory card has room for 128."),
            "{too}"
        );
        // a size asked is that size, or none there is
        assert_eq!(new_card_of(64, NOW, &[]).map(|c| told(&c).size), Ok(64_225_280));
        assert_eq!(
            new_card_of(48, NOW, &[]).map(|c| told(&c).size),
            Err(String::from("A card is 32, 64, 128, 256 or 512 MB, not 48."))
        );
    }

    #[test]
    fn files_added_to_a_card_keep_those_there_and_go_whole_or_not_at_all() {
        let mut card = new_card(SECTORS_32_MB, NOW, &[given("Music files/Song.mp3", b"old")]).unwrap();
        let music = [String::from("Music files")];
        let put = add_files(
            &mut card,
            Some(&music),
            &[
                given("song.MP3", b"new"),
                given("Trip/Clip.3gp", b"clip"),
                given("a:b.aac", b"aac"),
            ],
            NOW,
        )
        .unwrap();
        assert_eq!(
            put,
            [
                "Music files/song (2).MP3",
                "Music files/Trip/Clip.3gp",
                "Music files/a_b.aac"
            ]
        );
        let c = Card::open(&card).unwrap();
        let mut paths: Vec<String> = c.entries().iter().map(ngfxe_fw_media::Entry::path).collect();
        paths.sort();
        assert_eq!(
            paths,
            [
                "/Music files/Song.mp3",
                "/Music files/Trip/Clip.3gp",
                "/Music files/a_b.aac",
                "/Music files/song (2).MP3"
            ]
        );
        let old = c.entries().iter().find(|e| e.name == "Song.mp3").unwrap();
        assert_eq!(c.read(old.id).unwrap(), b"old");
        // too much for the room left: nothing is written; what the film's clusters take is said, rounded up, and the
        // room rounded down
        let before = card.digest();
        let big = [given("a.mp3", b"1"), given("Film.3gp", &vec![1; 33_000_000])];
        assert_eq!(
            add_files(&mut card, Some(&[]), &big, NOW).unwrap_err(),
            "The files need 33.1 MB and the memory card has 32.0 MB free."
        );
        assert_eq!(card.digest(), before);
        // told before any is read, in the same words: what the film's clusters take
        assert_eq!(
            too_much(&card, Some(&[]), &[picked("Film.3gp", 33_000_000)]).as_deref(),
            Some("The files need 33.1 MB and the memory card has 32.0 MB free.")
        );
        assert_eq!(too_much(&card, None, &[picked("a.mp3", 3)]), None);
    }

    #[test]
    fn files_added_with_no_folder_named_go_where_their_kinds_do() {
        // the phone made one of the folders, in its own letters
        let mut card = new_card(SECTORS_32_MB, NOW, &[given("images/Old.jpg", b"old")]).unwrap();
        let put = add_files(
            &mut card,
            None,
            &[
                given("Beach.jpg", b"\xFF\xD8\xFF\xE0"),
                given("old.JPG", b"\xFF\xD8\xFF\xE0"),
                // by what it is, whatever its name
                given("Clip.jpg", b"\0\0\0\x18ftyp3gp5\0\0\0\0"),
                given("Tune.mid", b"MThd\0\0\0\x06"),
                given("Trip/Sea.gif", b"GIF89a"),
                given("Game.jar", b"PK\x03\x04"),
                given("Notes.txt", b"hello"),
            ],
            NOW,
        )
        .unwrap();
        assert_eq!(
            put,
            [
                "Images/Beach.jpg",
                "Images/old (2).JPG",
                "Videos/Clip.jpg",
                "Sounds/Tune.mid",
                "Images/Trip/Sea.gif",
                "Game.jar",
                "Notes.txt",
            ]
        );
        let c = Card::open(&card).unwrap();
        let folders: Vec<&str> = c.folders().iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            folders.iter().filter(|f| f.eq_ignore_ascii_case("images")).count(),
            1,
            "the phone's own folder is used: {folders:?}"
        );
        // a film too long, told by its name before it is read
        assert_eq!(
            too_much(&card, None, &[picked("Film.3gp", 33_000_000)]).as_deref(),
            Some("The files need 33.1 MB and the memory card has 32.0 MB free.")
        );
    }

    #[test]
    fn files_that_fit_by_their_bytes_but_not_in_the_clusters_they_take_are_too_much() {
        let card = new_card(SECTORS_32_MB, NOW, &[]).unwrap();
        let (used, room) = told(&card).space.unwrap();
        let free = room - used;
        // their bytes are the room left to a byte; in whole clusters of 2 KiB they take one more than there is
        let both = [picked("A.bin", 2049), picked("B.bin", free - 2049)];
        assert_eq!(
            too_much(&card, Some(&[]), &both).as_deref(),
            Some("The files need 32.1 MB and the memory card has 32.0 MB free.")
        );
        // a cluster each way: they fit
        let both = [picked("A.bin", 2048), picked("B.bin", free - 2048)];
        assert_eq!(too_much(&card, Some(&[]), &both), None);
    }

    #[test]
    fn files_deleted_from_a_card_go_all_or_none() {
        let mut card = new_card(
            SECTORS_32_MB,
            NOW,
            &[given("Music files/a.mp3", b"a"), given("Music files/b.mp3", b"b")],
        )
        .unwrap();
        let music = vec![String::from("Music files")];
        let before = card.digest();
        let e = delete_files(
            &mut card,
            &[(music.clone(), "a.mp3".into()), (music.clone(), "gone.mp3".into())],
        )
        .unwrap_err();
        assert_eq!(e, "A file to delete is no longer on the memory card.");
        assert_eq!(card.digest(), before);
        delete_files(&mut card, &[(music.clone(), "A.MP3".into()), (music, "b.mp3".into())]).unwrap();
        assert!(Card::open(&card).unwrap().entries().is_empty());
        assert_eq!(told(&card).space, Some((2048, 32_030_720)));
    }

    #[test]
    fn a_folder_made_has_nothing_in_it_and_one_deleted_goes_with_all_in_it() {
        let folders = |card: &Image| -> Vec<String> {
            let c = Card::open(card).unwrap();
            c.folders()
                .iter()
                .map(|f| [f.folder.as_slice(), std::slice::from_ref(&f.name)].concat().join("/"))
                .collect()
        };
        let names = |path: &str| -> Vec<String> { path.split('/').map(str::to_owned).collect() };
        let mut card = new_card(SECTORS_32_MB, NOW, &[given("Holiday/Beach.jpg", b"1")]).unwrap();
        // under a name a card can have
        assert_eq!(add_folder(&mut card, &[], "Songs: old", NOW).unwrap(), "Songs_ old");
        let day = add_folder(&mut card, &names("Holiday"), " Day 1 ", NOW).unwrap();
        assert_eq!(day, "Holiday/Day 1");
        assert_eq!(folders(&card), ["Holiday", "Songs_ old", "Holiday/Day 1"]);
        // a name taken, whatever its case: said, the card as it was
        let before = card.digest();
        let e = add_folder(&mut card, &names("Holiday"), "beach.JPG", NOW).unwrap_err();
        assert_eq!(e, "There is a file or folder named beach.JPG already.");
        assert_eq!(card.digest(), before);

        add_files(&mut card, Some(&names(&day)), &[given("Sea.jpg", b"2")], NOW).unwrap();
        let before = card.digest();
        let e = delete_folders(&mut card, &[names("Holiday"), names("Nowhere")]).unwrap_err();
        assert_eq!(e, "A folder to delete is no longer on the memory card.");
        assert_eq!(card.digest(), before);
        delete_folders(&mut card, &[names("Holiday")]).unwrap();
        assert_eq!(folders(&card), ["Songs_ old"]);
        assert!(Card::open(&card).unwrap().entries().is_empty());
        assert_eq!(told(&card).space, Some((2048, 32_030_720)));
    }
}
