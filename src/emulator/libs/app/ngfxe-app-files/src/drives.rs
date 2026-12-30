// SPDX-License-Identifier: MPL-2.0

//! The drives of a Symbian phone, whole: every file and folder of its own memory (C:), its memory card (E: on Series 60,
//! D: on Series 80 and 90) and its ROM (Z:) by their real names, the system's and the hidden ones too. A drive the phone
//! keeps in its working memory (Series 60's D:) is in no image.
//!
//! The listing of a person's files (`crate::reader`) is sent whenever a running phone wrote something, and has a person's
//! files alone. A drive's list has thousands, so the listing names each drive in one line ([`DriveView`]) and the page asks
//! for the list where it shows it, once until its id changes. A list is made of the folders' entries: a file's bytes are read
//! when it is opened or saved, from the places the list was made with.

use std::borrow::Cow;
use std::collections::BTreeMap;

use ngfxe_app_proto::protocol::{DriveFile, DriveFolder, DriveList, DriveName, DriveView};
use ngfxe_fw_media::{Card, DriveNode, EntryId, PhoneTime, Piece, Rom};
use ngfxe_media::Kind;
use ngfxe_media::names::{display_name, drive_file_name, folder_name, own_file_name};

use crate::reader::time_text;

/// What the id of a file in a drive's list begins with. The rest is its id in the listing, where it is a person's.
const ON_DRIVE: char = '@';

/// The id of the file `id` in the listing: its place and its path.
pub(crate) fn id_of(id: EntryId, path: &str) -> String {
    format!("{:x}-{:08x}", id.0, ngfxe_digest::crc32(path.as_bytes()))
}

/// The letter of the phone's own drive.
pub(crate) const PHONE: char = 'C';
/// The ROM's.
pub(crate) const BUILT_IN: char = 'Z';
/// Series 60's for its memory card's drive: a phone's where nothing says another.
pub(crate) const CARD: char = 'E';

/// Where a file's bytes are.
#[derive(Clone, Debug)]
enum At {
    /// In the phone's flash image.
    Flash(DriveNode),
    /// On the memory card.
    Card(EntryId),
}

/// A file of a drive.
#[derive(Clone, Debug)]
pub struct OnDrive {
    /// The drive's letter and the folders below it.
    folder: Vec<String>,
    name: String,
    drive: DriveName,
    /// The time the phone gave it.
    pub time: Option<PhoneTime>,
    at: At,
}

impl OnDrive {
    /// Which drive it is on.
    #[must_use]
    pub const fn drive(&self) -> DriveName {
        self.drive
    }

    /// Its name as it may be shown.
    #[must_use]
    pub fn shown(&self) -> String {
        shown(&self.name)
    }

    /// What its name says it is.
    #[must_use]
    pub fn kind(&self) -> Kind {
        kind_of(&self.name)
    }

    /// The folders it is saved in, from its drive's letter.
    #[must_use]
    pub fn folder(&self) -> &[String] {
        &self.folder
    }

    /// The name it is saved by: its own, where it is the ROM's; what else is on a phone may be from a stranger.
    #[must_use]
    pub fn saved_as(&self) -> String {
        match self.drive {
            DriveName::BuiltIn => own_file_name(&self.name),
            DriveName::Phone | DriveName::Card => drive_file_name(&self.name),
        }
    }

    /// Where it is saved: its folders from the one at `from` on (0: its drive's letter) and its name, `/`-separated safe names.
    #[must_use]
    pub fn path(&self, from: usize) -> String {
        let folders = self.folder.get(from..).unwrap_or_default().iter();
        let names = folders.map(|f| folder_name(f)).chain([self.saved_as()]);
        names.collect::<Vec<_>>().join("/")
    }

    /// Its whole name for a person: `C:/System/Data/Logs.dat`.
    #[must_use]
    pub fn whole(&self) -> String {
        let (drive, folders) = self
            .folder
            .split_first()
            .map_or(("", &[][..]), |(d, f)| (d.as_str(), f));
        let names = folders.iter().map(|f| shown(f)).chain([self.shown()]);
        format!("{drive}:/{}", names.collect::<Vec<_>>().join("/"))
    }

    /// The places of its bytes in the phone's flash image; none of a card's.
    pub(crate) fn places(&self) -> &[Piece] {
        match &self.at {
            At::Flash(node) => &node.places,
            At::Card(_) => &[],
        }
    }

    /// Its bytes, out of the flash image `die`, the ROM's drive `rom` or the card; `None` where they are not all there.
    pub(crate) fn bytes<'a>(&self, die: &'a [u8], rom: Option<&'a Rom>, card: Option<&Card>) -> Option<Cow<'a, [u8]>> {
        match &self.at {
            At::Flash(node) if self.drive == DriveName::BuiltIn => rom?.bytes(node, die),
            At::Flash(node) => node.bytes(die),
            At::Card(id) => card?.read(*id).ok().map(Cow::Owned),
        }
    }
}

/// A name for a person.
fn shown(name: &str) -> String {
    let n = display_name(name);
    if n.is_empty() { String::from("(no name)") } else { n }
}

/// What a name says a file is.
fn kind_of(name: &str) -> Kind {
    name.rsplit_once('.')
        .and_then(|(_, e)| Kind::of_extension(e))
        .unwrap_or(Kind::Unknown)
}

/// A drive as it was last read.
#[derive(Clone, Debug)]
pub struct Drive {
    view: DriveView,
    files: BTreeMap<String, OnDrive>,
    /// Its [`DriveList`], as JSON.
    list: Vec<u8>,
}

/// The folders met so far, each by its path in small letters. To the phone a folder is the same in capitals and in small
/// letters, and the two images a ROM is made of write some of them differently.
#[derive(Default)]
struct Names(BTreeMap<Vec<String>, String>);

impl Names {
    /// Each folder of `path` by the name it was first met with.
    fn first(&mut self, path: &mut [String]) {
        let mut small = Vec::with_capacity(path.len());
        for name in path {
            small.push(name.to_lowercase());
            match self.0.get(&small) {
                Some(first) => name.clone_from(first),
                None => drop(self.0.insert(small.clone(), name.clone())),
            }
        }
    }
}

/// A file or a folder on its way into a list.
struct Row {
    folder: Vec<String>,
    name: String,
    /// `None`: a folder.
    file: Option<(DriveFile, OnDrive)>,
}

impl Drive {
    /// C: or Z:, of `nodes`.
    pub(crate) fn of_nodes(drive: DriveName, nodes: impl IntoIterator<Item = DriveNode>) -> Drive {
        let letter = if drive == DriveName::BuiltIn { BUILT_IN } else { PHONE };
        let row = |n: DriveNode| {
            let (folder, name) = (n.folder.clone(), n.name.clone());
            let file = (!n.is_folder).then(|| {
                // what is written again lies elsewhere, or has another time
                let mut state = Vec::new();
                for p in &n.places {
                    state.extend_from_slice(&(p.range.start as u64).to_le_bytes());
                }
                state.extend(n.time.as_ref().and_then(time_text).unwrap_or_default().into_bytes());
                let file = DriveFile {
                    id: format!("{ON_DRIVE}{}", id_of(n.id, &n.path())),
                    name: shown(&n.name),
                    size: n.size,
                    time: n.time.as_ref().and_then(time_text),
                    kind: kind_of(&n.name),
                    crc: ngfxe_digest::crc::fman16(&state),
                };
                let on = OnDrive {
                    folder: Vec::new(),
                    name: n.name.clone(),
                    drive,
                    time: n.time,
                    at: At::Flash(n),
                };
                (file, on)
            });
            Row { folder, name, file }
        };
        Drive::of(drive, letter, nodes.into_iter().map(row))
    }

    /// The memory card's, by the letter the phone has for it.
    pub(crate) fn of_card(card: &Card, letter: char) -> Drive {
        let drive = DriveName::Card;
        let folders = card.folders().iter().map(|f| Row {
            folder: f.folder.clone(),
            name: f.name.clone(),
            file: None,
        });
        let files = card.entries().iter().map(|e| {
            let file = DriveFile {
                id: format!("{ON_DRIVE}{}", id_of(e.id, &e.path())),
                name: shown(&e.name),
                size: e.recorded_size.unwrap_or_default(),
                time: e.time.as_ref().and_then(time_text),
                kind: kind_of(&e.name),
                crc: e.crc16,
            };
            let on = OnDrive {
                folder: Vec::new(),
                name: e.name.clone(),
                drive,
                time: e.time,
                at: At::Card(e.id),
            };
            Row {
                folder: e.folder.clone(),
                name: e.name.clone(),
                file: Some((file, on)),
            }
        });
        Drive::of(drive, letter, folders.chain(files))
    }

    fn of(drive: DriveName, letter: char, rows: impl Iterator<Item = Row>) -> Drive {
        let mut folders: BTreeMap<Vec<String>, Vec<DriveFile>> = BTreeMap::from([(Vec::new(), Vec::new())]);
        let mut files = BTreeMap::new();
        let mut bytes = 0_u64;
        let mut names = Names::default();
        let path = |folder: &[String]| -> Vec<String> { folder.iter().map(|f| shown(f)).collect() };
        for r in rows {
            let mut folder = r.folder;
            match r.file {
                Some((file, mut on)) => {
                    names.first(&mut folder);
                    bytes = bytes.saturating_add(u64::from(file.size));
                    on.folder = below(letter, &folder);
                    files.insert(file.id.clone(), on);
                    folders.entry(path(&folder)).or_default().push(file);
                }
                // a drive's top is a folder without a name
                None => {
                    if !r.name.is_empty() {
                        folder.push(r.name);
                    }
                    names.first(&mut folder);
                    folders.entry(path(&folder)).or_default();
                }
            }
        }
        let mut folders: Vec<DriveFolder> = folders
            .into_iter()
            .map(|(path, mut files)| {
                files.sort_by_cached_key(|f| f.name.to_lowercase());
                DriveFolder { path, files }
            })
            .collect();
        // each after the one it is in
        folders.sort_by_cached_key(|f| f.path.iter().map(|n| n.to_lowercase()).collect::<Vec<_>>());
        let list = DriveList { drive, folders };
        let list = serde_json::to_vec(&list).unwrap_or_default();
        let id = format!("drive-{letter}-{:08x}", ngfxe_digest::crc32(&list));
        Drive {
            view: DriveView {
                drive,
                letter,
                files: u32::try_from(files.len()).unwrap_or(u32::MAX),
                bytes,
                list: id,
            },
            files,
            list,
        }
    }

    /// Its line in the listing.
    #[must_use]
    pub const fn view(&self) -> &DriveView {
        &self.view
    }

    /// Its list as JSON, where `id` is that of the list as it is now.
    pub(crate) fn list(&self, id: &str) -> Option<&[u8]> {
        (self.view.list == id).then_some(self.list.as_slice())
    }

    /// Its files, each with its id, in the order of its list.
    pub(crate) fn files(&self) -> Vec<(&str, &OnDrive)> {
        let mut files: Vec<(&str, &OnDrive)> = self.files.iter().map(|(id, f)| (id.as_str(), f)).collect();
        files.sort_by_cached_key(|(_, f)| {
            let folder: Vec<String> = f.folder.iter().map(|n| shown(n).to_lowercase()).collect();
            (folder, f.shown().to_lowercase())
        });
        files
    }

    /// The file `id` of its list.
    pub(crate) fn file(&self, id: &str) -> Option<&OnDrive> {
        self.files.get(id)
    }
}

/// The id in the listing of the file `id` of a drive's list; `None` for an id of no drive's file.
pub(crate) fn listed(id: &str) -> Option<&str> {
    id.strip_prefix(ON_DRIVE)
}

/// The drive's letter and `folder` below it.
fn below(letter: char, folder: &[String]) -> Vec<String> {
    std::iter::once(letter.to_string())
        .chain(folder.iter().cloned())
        .collect()
}

/// How many folders from the top all of `files` lie in.
pub(crate) fn shared(files: &[&OnDrive]) -> usize {
    let Some((first, rest)) = files.split_first() else {
        return 0;
    };
    rest.iter().fold(first.folder.len(), |n, f| {
        let same = first.folder.iter().zip(&f.folder).take_while(|(a, b)| a == b).count();
        n.min(same)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_one_whatever_its_letters() {
        let mut names = Names::default();
        let mut first = |path: &[&str]| {
            let mut path: Vec<String> = path.iter().map(|n| (*n).to_owned()).collect();
            names.first(&mut path);
            path.join("/")
        };
        assert_eq!(first(&["System", "Data"]), "System/Data");
        assert_eq!(first(&["system", "data", "Mail"]), "System/Data/Mail");
        assert_eq!(first(&["SYSTEM", "DATA", "mail", "x"]), "System/Data/Mail/x");
        // the same name in another folder is another
        assert_eq!(first(&["data"]), "data");
    }
}
