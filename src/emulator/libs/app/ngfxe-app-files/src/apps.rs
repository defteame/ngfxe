// SPDX-License-Identifier: MPL-2.0

//! The Java apps a phone's files make ([`App`]): a JAR, its descriptor beside it and what the app saved, with the name, the
//! maker, the version and the icon the first two give (`ngfxe_media::midlet`). Every Java file of the kind *Apps and games*
//! is in one app. One that lacks its other half, or does not read, is an app by its file's name. What the phone
//! installs an app from is none, and listed as the file it is (`installs`): a JAR on the memory card, and a Symbian
//! app's `.sis`.
//!
//! An app came with the phone where its JAR did: the phone writes a descriptor again when the app is used \[C:run\], so the
//! descriptor has its JAR's mark, whatever is in it by now.
//!
//! A JAR is unpacked once, and again only when it or its descriptor is another: a running phone's flash is read every few
//! seconds.

use std::borrow::Cow;
use std::collections::{BTreeMap, btree_map};

use ngfxe_app_proto::protocol::{FileGroup, FileHeld, FileMark, FileView, PhoneApp};
use ngfxe_fw_media::{Entry, Mark};
use ngfxe_media::kind::extension_of;
use ngfxe_media::midlet::About;
use ngfxe_media::names::display_name;
use ngfxe_media::{By, Kind};

use crate::places::{self, Place};
use crate::reader::{Held, Row};

/// The most bytes one reading of the flash unpacks of all its JARs: a phone's few apps take some 10 KB.
const UNPACK_MAX: usize = 16 << 20;

/// The most bytes of icons held at once.
const ICONS_MAX: usize = 4 << 20;

/// The characters of an app's name, its maker's or its version that are shown.
const LINE_MAX: usize = 120;

/// The last letters of the id an app's icon is asked by.
const ICON: &str = ".icon";

/// The part of an app the file `e` is, by what it holds, else by what the phone or its name calls it: a JAR cut short at its
/// start may hold nothing that tells.
pub(crate) fn part(e: &Entry) -> Option<Kind> {
    let java = |k: &Kind| matches!(k, Kind::Jar | Kind::Jad | Kind::JavaData);
    match e.kind.kind {
        k @ (Kind::Jar | Kind::Jad | Kind::JavaData) => Some(k),
        Kind::Zip | Kind::Text | Kind::Unknown => e
            .store_type
            .and_then(Kind::of_store_type)
            .filter(java)
            .or_else(|| extension_of(&e.name).and_then(Kind::of_extension).filter(java)),
        _ => None,
    }
}

/// What an app's facts were read from: the place and the checksum of its JAR and of its descriptor.
type ReadFrom = [Option<(String, u16, usize)>; 2];

/// A Java app as it was last read.
#[derive(Clone, Debug)]
pub struct App {
    /// Its files' places among the reader's rows: its JAR, its descriptor, then the others.
    pub files: Vec<usize>,
    jar: Option<usize>,
    jad: Option<usize>,
    about: About,
    from: ReadFrom,
}

/// A line an app says of itself as it may be shown, where it has one.
fn shown(s: Option<&String>) -> Option<String> {
    let s: String = display_name(s?).chars().take(LINE_MAX).collect();
    Some(s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// A file's name without its extension, in small letters.
fn stem(name: &str) -> String {
    name.rsplit_once('.').map_or(name, |(s, _)| s).to_lowercase()
}

/// The apps of one folder's files, as [`App::files`] has them: each JAR with the descriptor of its name, or in a folder of
/// the phone's own for one app the JAR with the descriptor; what was saved with the only app there is, else apart.
fn suites(rows: &[Row], all: &[usize]) -> Vec<Vec<usize>> {
    let of = |kind| {
        all.iter()
            .copied()
            .filter(move |i| part(&rows[*i].entry) == Some(kind))
            .collect::<Vec<usize>>()
    };
    let (jars, jads, saved) = (of(Kind::Jar), of(Kind::Jad), of(Kind::JavaData));
    let mut out: Vec<Vec<usize>> = if let ([jar], [jad]) = (jars.as_slice(), jads.as_slice())
        && rows[*jar].place == Place::Java
    {
        vec![vec![*jar, *jad]]
    } else {
        let mut by_name: BTreeMap<String, usize> = BTreeMap::new();
        let mut alone = Vec::new();
        for i in jads {
            match by_name.entry(stem(&rows[i].entry.name)) {
                btree_map::Entry::Vacant(v) => {
                    v.insert(i);
                }
                btree_map::Entry::Occupied(_) => alone.push(i),
            }
        }
        let with = |i: usize| [Some(i), by_name.remove(&stem(&rows[i].entry.name))];
        let mut out: Vec<Vec<usize>> = jars
            .into_iter()
            .map(with)
            .map(|s| s.into_iter().flatten().collect())
            .collect();
        out.extend(by_name.into_values().chain(alone).map(|i| vec![i]));
        out
    };
    match out.as_mut_slice() {
        [one] => one.extend(saved),
        _ => out.extend(saved.into_iter().map(|i| vec![i])),
    }
    out
}

/// Whether `r` is a file an app is installed from, or beside one, no part of an app the phone has: on the memory card,
/// and in a Series 60 phone's own memory (`series60`), all but what lies where such a phone keeps its installed apps.
fn installs(r: &Row, series60: bool) -> bool {
    let folder = match r.place {
        Place::Card => r.entry.folder.get(1..).unwrap_or_default(),
        _ if series60 => &r.entry.folder,
        _ => return false,
    };
    !(series60 && places::place(folder) == Place::Java)
}

/// The apps `rows` make, by name, each read again only where it is not among the ones `before`. A descriptor gets its JAR's
/// mark of what came with the phone.
pub(crate) fn of(rows: &mut [Row], series60: bool, before: Vec<App>) -> Vec<App> {
    let mut known: BTreeMap<ReadFrom, About> = before.into_iter().map(|a| (a.from, a.about)).collect();
    let mut folders: BTreeMap<&[String], Vec<usize>> = BTreeMap::new();
    let part_of_one = |r: &Row| r.group == FileGroup::Apps && !installs(r, series60);
    for (i, r) in rows.iter().enumerate().filter(|(_, r)| part_of_one(r)) {
        folders.entry(&r.entry.folder).or_default().push(i);
    }
    let all: Vec<Vec<usize>> = folders.values().flat_map(|f| suites(rows, f)).collect();
    let (mut unpack, mut icons) = (UNPACK_MAX, ICONS_MAX);
    let mut out: Vec<App> = all
        .into_iter()
        .map(|files| {
            let one = |kind| files.iter().copied().find(|i| part(&rows[*i].entry) == Some(kind));
            let (jar, jad) = (one(Kind::Jar), one(Kind::Jad));
            let from = [jar, jad].map(|i| {
                let r = &rows[i?];
                Some((r.id.clone(), r.entry.crc16, r.data.len()))
            });
            let mut about = known.remove(&from).unwrap_or_else(|| {
                let data = |i: Option<usize>| i.map(|i| rows[i].data.as_slice());
                About::read(data(jar), data(jad), &mut unpack)
            });
            about.icon = about.icon.filter(|i| match icons.checked_sub(i.png.len()) {
                Some(left) => {
                    icons = left;
                    true
                }
                None => false,
            });
            App {
                files,
                jar,
                jad,
                about,
                from,
            }
        })
        .collect();
    for a in &out {
        if let (Some(jar), Some(jad)) = (a.jar, a.jad) {
            let came = rows[jar].prebuilt;
            rows[jad].prebuilt = came;
            let marks = &mut rows[jad].entry.marks;
            if came {
                marks.add(Mark::Prebuilt);
            } else {
                marks.remove(Mark::Prebuilt);
            }
        }
    }
    out.sort_by_cached_key(|a| (a.name(rows).to_lowercase(), a.files.first().copied()));
    out
}

impl App {
    /// Its name as it says itself, as it may be shown.
    #[must_use]
    pub fn own_name(&self) -> Option<String> {
        shown(self.about.name.as_ref())
    }

    /// Its name as it may be shown: its own, else its first file's.
    #[must_use]
    pub fn name(&self, rows: &[Row]) -> String {
        let file = || self.files.first().map(|i| rows[*i].shown()).unwrap_or_default();
        self.own_name().unwrap_or_else(file)
    }

    /// The id its icon is asked by.
    fn icon_id(&self, rows: &[Row]) -> Option<String> {
        let jar = &rows[self.jar?];
        self.about.icon.as_ref().map(|_| format!("{}{ICON}", jar.id))
    }

    /// The app as the page shows it, `view` its files', `held` what a delete names it by.
    pub(crate) fn view(&self, rows: &[Row], view: impl Fn(&Row) -> FileView, held: Option<FileHeld>) -> PhoneApp {
        let views: Vec<FileView> = self.files.iter().map(|i| view(&rows[*i])).collect();
        let id = |i: Option<usize>| i.map(|i| rows[i].id.clone());
        let mut marks = views.first().map(|v| v.marks.clone()).unwrap_or_default();
        // an app is whole once its descriptor is too
        if self.jar.is_some() && self.jad.is_some() {
            let unfinished = |m: &&FileMark| matches!(m, FileMark::BeingWritten | FileMark::CutShort);
            for m in views[1].marks.iter().filter(unfinished) {
                if !marks.contains(m) {
                    marks.push(*m);
                }
            }
        }
        PhoneApp {
            id: views.first().map(|v| v.id.clone()).unwrap_or_default(),
            name: self.name(rows),
            vendor: shown(self.about.vendor.as_ref()),
            version: shown(self.about.version.as_ref()),
            kind: self.files.first().and_then(|i| places::app(&rows[*i].entry.folder)),
            jar: id(self.jar),
            jad: id(self.jad),
            size: views.iter().map(|v| v.size).sum(),
            time: views.first().and_then(|v| v.time.clone()),
            marks,
            crc: self.files.first().map_or(0, |i| rows[*i].entry.crc16),
            icon: self
                .about
                .icon
                .as_ref()
                .zip(self.icon_id(rows))
                .map(|(i, id)| FileView {
                    id,
                    name: i.path.rsplit('/').next().map(display_name),
                    kind: Kind::Png,
                    kind_by: By::Magic,
                    size: i.png.len() as u64,
                    time: None,
                    store_type: None,
                    stored_as: None,
                    marks: Vec::new(),
                }),
            files: views.into_iter().map(|v| v.id).collect(),
            held,
        }
    }
}

/// The icon `id` of one of `apps`.
pub(crate) fn icon<'r>(apps: &'r [App], rows: &[Row], id: &str) -> Option<Held<'r>> {
    let jar = id.strip_suffix(ICON)?;
    apps.iter().find_map(|a| {
        let r = rows.get(a.jar?).filter(|r| r.id == jar)?;
        Some(Held {
            kind: Kind::Png,
            data: Cow::Borrowed(&a.about.icon.as_ref()?.png),
            settled: r.settled,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::{Head, Reader};
    use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, phone};

    /// A running phone's flash is read every few seconds: its apps are not.
    #[test]
    fn an_app_is_read_again_only_when_its_files_are_others() {
        let mut w = ngfxe_zip::Writer::new(false);
        let manifest = b"MIDlet-Name: G\nMIDlet-1: G, i.png, B\n";
        w.add("META-INF/MANIFEST.MF", manifest, ngfxe_zip::DosTime::EARLIEST)
            .expect("an archive");
        w.add("i.png", b"\x89PNG\r\n\x1A\n", ngfxe_zip::DosTime::EARLIEST)
            .expect("an archive");
        let jar = w.finish().expect("an archive");
        let spec = PhoneSpec {
            files: vec![
                FileSpec::new("java/games/g/g.jar", 0x10_0001, &jar),
                FileSpec::new(
                    "java/games/g/g.jad",
                    0x1_0005,
                    b"MIDlet-Name: G\nMIDlet-Jar-URL: g.jar\n",
                ),
            ],
            ..PhoneSpec::default()
        };
        let mut r = Reader::new("");
        let whole = Head {
            whole: true,
            ..Head::default()
        };
        r.flash(whole, phone(&spec).die);
        assert_eq!(r.apps().len(), 1);
        assert!(r.apps()[0].about.icon.is_some());
        let rows = r.rows().to_vec();
        let mut before = r.apps().to_vec();
        before[0].about.name = Some("as it was read".to_owned());
        let now = |rows: &[Row], before: &[App]| of(&mut rows.to_vec(), false, before.to_vec()).remove(0).about;
        assert_eq!(now(&rows, &before).name.as_deref(), Some("as it was read"));
        for file in [0, 1] {
            let mut other = rows.clone();
            other[file].entry.crc16 ^= 1;
            assert_eq!(now(&other, &before).name.as_deref(), Some("G"), "another file {file}");
        }
        // what is held of many apps' icons has an end
        before[0].about.icon.as_mut().expect("an icon").png = vec![0; ICONS_MAX + 1];
        let a = now(&rows, &before);
        assert!(a.icon.is_none() && a.name.is_some());
    }
}
