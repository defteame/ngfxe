// SPDX-License-Identifier: MPL-2.0

//! The files the running phone sends to the PC (over infrared or Bluetooth), kept in memory from the first byte until a
//! person clears them or the phone closes ([`Received`]), as the frontends show them ([`ReceivedView`]). Nothing here
//! writes a file: a frontend saves one when its person says so, by the bytes [`Received::file`] lends.
//!
//! A phone sends one file at a time on a link, and may do so on two links at once: what comes is told apart by its link.
//! Its name and its kind are the phone's word and its bytes': a name is shown without characters that hide or turn text,
//! and saved by `ngfxe_media::names`' rules.

use ngfxe_media::{By, Hint, Kind, names, sniff};
use serde::{Deserialize, Serialize};

use super::Via;

/// What the phones that show a PC's name call this one.
pub const PC_NAME: &str = "ngfxe PC";

/// What a received file's id begins with: no file of the phone's own has such an id.
pub const ID: &str = "received/";

/// Where a file the phone sends stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case", tag = "stage")]
pub enum Arriving {
    /// It is coming.
    Coming {
        /// The bytes here.
        done: u64,
        /// Of, where the phone said how long it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        total: Option<u64>,
    },
    /// All of it is here.
    Here,
    /// Not all of it came: the phone stopped, or the link ended. What came is let go.
    Broken,
}

/// A file the phone sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReceivedFile {
    /// Its id: what the protocol's `file_bytes` and `save_files` take, with no phone's key.
    pub id: String,
    /// Its name as it may be shown; none where the phone gave none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub name: Option<String>,
    /// What it is: by its name while it comes, by its bytes once it is here.
    pub kind: Kind,
    /// What told its kind.
    pub kind_by: By,
    /// Its length, bytes: as far as known while it comes.
    pub size: u64,
    /// Where it stands.
    pub stage: Arriving,
}

/// The files the phone sent, as a frontend shows them, in the order they came.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReceivedView {
    /// What a phone that shows a PC's name calls this one: what its person picks there.
    pub pc: String,
    /// The files.
    pub files: Vec<ReceivedFile>,
}

/// A file that is here, as it is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whole<'a> {
    /// Its name on any computer (`ngfxe_media::names::host_file_name`).
    pub name: String,
    /// What it is saved as.
    pub kind: Kind,
    /// Its bytes.
    pub bytes: &'a [u8],
}

/// Files as a browser downloads them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    /// What it is called.
    pub name: String,
    /// What it is.
    pub kind: Kind,
    /// How many of the phone's files it holds.
    pub files: u32,
    /// Their length together, bytes.
    pub size: u64,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// A file and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Kept {
    view: ReceivedFile,
    /// The phone's name for it, as it gave it.
    name: String,
    /// The link it comes by, while it comes.
    via: Option<Via>,
    bytes: Vec<u8>,
}

/// The files the phone sent (module head).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Received {
    files: Vec<Kept>,
    last: u32,
    changed: bool,
}

impl Received {
    /// The PC listens for the phone's files from now on: said by a view, empty where none came yet.
    pub const fn listens(&mut self) {
        self.changed = true;
    }

    /// The file that comes by `via` now, under `name`: the one that came there before broke off if it is another.
    fn open(&mut self, via: Via, name: &str) -> &mut Kept {
        self.changed = true;
        let at = self.files.iter().position(|k| k.via == Some(via));
        if let Some(i) = at {
            if self.files[i].name == name {
                return &mut self.files[i];
            }
            self.files[i].break_off();
        }
        self.last += 1;
        let shown = names::display_name(name);
        let s = sniff(&[], Hint::name(name));
        self.files.push(Kept {
            view: ReceivedFile {
                id: format!("{ID}{}", self.last),
                name: (!shown.is_empty()).then_some(shown),
                kind: s.kind,
                kind_by: s.by,
                size: 0,
                stage: Arriving::Coming { done: 0, total: None },
            },
            name: name.to_owned(),
            via: Some(via),
            bytes: Vec::new(),
        });
        let i = self.files.len() - 1;
        &mut self.files[i]
    }

    /// `done` bytes of the file `name` have come by `via`, of `total` where the phone said it.
    pub fn coming(&mut self, via: Via, name: &str, done: u64, total: Option<u64>) {
        let v = &mut self.open(via, name).view;
        v.size = total.unwrap_or(done);
        v.stage = Arriving::Coming { done, total };
    }

    /// All of the file `name` has come by `via`.
    pub fn arrived(&mut self, via: Via, name: &str, bytes: Vec<u8>) {
        let k = self.open(via, name);
        let s = sniff(&bytes, Hint::name(name));
        k.via = None;
        k.view.kind = s.kind;
        k.view.kind_by = s.by;
        k.view.size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        k.view.stage = Arriving::Here;
        k.bytes = bytes;
    }

    /// What came by `via` stopped before its end; nothing where nothing was coming.
    pub fn broken(&mut self, via: Via) {
        if let Some(k) = self.files.iter_mut().find(|k| k.via == Some(via)) {
            k.break_off();
            self.changed = true;
        }
    }

    /// Whether something comes now.
    #[must_use]
    pub fn coming_now(&self) -> bool {
        self.files.iter().any(|k| k.via.is_some())
    }

    /// The files of `ids` let go; one that is coming stays.
    pub fn clear(&mut self, ids: &[String]) {
        let n = self.files.len();
        self.files.retain(|k| k.via.is_some() || !ids.contains(&k.view.id));
        self.changed |= self.files.len() != n;
    }

    /// A file that is here, as it is saved.
    #[must_use]
    pub fn file(&self, id: &str) -> Option<Whole<'_>> {
        let k = self.files.iter().find(|k| k.view.id == id)?;
        // a program from outside the phone's own apps is saved as the archive it is, not as one that starts
        let kind = if k.view.kind == Kind::Jar {
            Kind::Zip
        } else {
            k.view.kind
        };
        (k.view.stage == Arriving::Here).then(|| Whole {
            name: names::host_file_name(&k.name, kind),
            kind,
            bytes: &k.bytes,
        })
    }

    /// The files of `ids` that are here as one download: a file by its own name, several as a zip dated `today`. None
    /// where none of them is.
    ///
    /// # Errors
    /// They are more than a zip holds, in words.
    #[cfg(feature = "content")]
    pub fn download(&self, ids: &[String], today: &str) -> Result<Option<Download>, String> {
        let files: Vec<Whole<'_>> = ids.iter().filter_map(|id| self.file(id)).collect();
        let n = u32::try_from(files.len()).unwrap_or(u32::MAX);
        let size = files.iter().map(|f| f.bytes.len() as u64).sum();
        let (name, kind, bytes) = match files.as_slice() {
            [] => return Ok(None),
            [f] => (f.name.clone(), f.kind, f.bytes.to_vec()),
            several => {
                let mut taken = names::Taken::default();
                let mut zip = ngfxe_zip::Writer::new(true);
                for f in several {
                    zip.add(&taken.free(&f.name), f.bytes, ngfxe_zip::DosTime::EARLIEST)
                        .map_err(|e| e.to_string())?;
                }
                let bytes = zip.finish().map_err(|e| e.to_string())?;
                (format!("From the phone {today}.zip"), Kind::Zip, bytes)
            }
        };
        Ok(Some(Download {
            name,
            kind,
            files: n,
            size,
            bytes,
        }))
    }

    /// The files as a frontend shows them.
    #[must_use]
    pub fn view(&self) -> ReceivedView {
        ReceivedView {
            pc: PC_NAME.to_owned(),
            files: self.files.iter().map(|k| k.view.clone()).collect(),
        }
    }

    /// [`Received::view`] when it changed since the last call.
    pub fn view_changed(&mut self) -> Option<ReceivedView> {
        core::mem::take(&mut self.changed).then(|| self.view())
    }
}

impl Kept {
    fn break_off(&mut self) {
        self.via = None;
        self.bytes = Vec::new();
        self.view.stage = Arriving::Broken;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VCARD: &[u8] = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Tester;Iris\r\nEND:VCARD\r\n";

    fn stages(r: &Received) -> Vec<Arriving> {
        r.view().files.into_iter().map(|f| f.stage).collect()
    }

    /// A file from its first byte to its end: one row all the way, its kind by its name first, then by its bytes.
    #[test]
    fn a_file_comes_and_is_kept() {
        let mut r = Received::default();
        assert_eq!(r.view_changed(), None);
        r.listens();
        assert_eq!(
            r.view_changed().map(|v| (v.pc, v.files.len())),
            Some((PC_NAME.to_owned(), 0))
        );
        assert_eq!(r.view_changed(), None);
        r.coming(Via::Infrared, "Tester Iris.vcf", 20, Some(54));
        let v = r.view_changed().unwrap_or_default();
        assert_eq!((v.files[0].kind, v.files[0].kind_by), (Kind::VCard, By::Extension));
        assert!(r.coming_now() && r.file("received/1").is_none());
        r.arrived(Via::Infrared, "Tester Iris.vcf", VCARD.to_vec());
        let v = r.view_changed().unwrap_or_default();
        assert_eq!((v.files.len(), v.files[0].kind_by), (1, By::Magic));
        assert_eq!(v.files[0].stage, Arriving::Here);
        let whole = Whole {
            name: "Tester Iris.vcf".to_owned(),
            kind: Kind::VCard,
            bytes: VCARD,
        };
        assert_eq!(r.file("received/1"), Some(whole));
        assert!(!r.coming_now());
    }

    /// A file that stops half-way says so and gives no bytes, whether the phone says it broke off or begins another; what
    /// comes by the other link meanwhile goes on.
    #[test]
    fn a_file_that_stops_is_not_here() {
        let mut r = Received::default();
        r.coming(Via::Cable, "a.jpg", 1, None);
        r.coming(Via::Infrared, "b.jpg", 1, Some(9));
        r.broken(Via::Infrared);
        r.broken(Via::Infrared);
        r.coming(Via::Infrared, "c.jpg", 2, Some(9));
        r.coming(Via::Infrared, "d.jpg", 3, Some(9));
        let coming = |done, total| Arriving::Coming { done, total };
        assert_eq!(
            stages(&r),
            [coming(1, None), Arriving::Broken, Arriving::Broken, coming(3, Some(9))]
        );
        assert_eq!(r.file("received/2"), None);
        // the same name again is another file
        r.arrived(Via::Infrared, "d.jpg", vec![1]);
        r.arrived(Via::Infrared, "d.jpg", vec![2]);
        assert_eq!(r.view().files.len(), 5);
    }

    /// Only what is no longer coming is cleared, and its number is not given again.
    #[test]
    fn a_cleared_file_is_gone() {
        let mut r = Received::default();
        r.arrived(Via::Infrared, "a.txt", b"a".to_vec());
        r.coming(Via::Infrared, "b.txt", 1, None);
        let _ = r.view_changed();
        r.clear(&["received/1".to_owned(), "received/2".to_owned()]);
        assert_eq!(r.view_changed().map(|v| v.files.len()), Some(1));
        r.clear(&["received/1".to_owned()]);
        assert_eq!(r.view_changed(), None);
        r.broken(Via::Infrared);
        r.clear(&["received/2".to_owned()]);
        r.arrived(Via::Infrared, "c.txt", b"c".to_vec());
        assert_eq!(r.view().files[0].id, "received/3");
    }

    /// The phone's name is shown and saved without what could mislead: no path, no turned text, an ending its bytes have.
    #[test]
    fn a_name_is_shown_and_saved_safely() {
        let mut r = Received::default();
        r.arrived(Via::Infrared, "..\\up\u{202E}gpj.exe", vec![0xFF, 0xD8, 0xFF, 0xE0]);
        r.arrived(Via::Infrared, "", b"text".to_vec());
        r.arrived(Via::Infrared, "Game.jar", b"PK\x05\x06".to_vec());
        let v = r.view();
        assert_eq!(v.files[0].name.as_deref(), Some("..\\upgpj.exe"));
        assert_eq!(v.files[1].name, None);
        for (id, ends) in [("received/1", ".jpg"), ("received/2", ".txt")] {
            let name = r.file(id).map(|w| w.name).unwrap_or_default();
            assert!(
                name.ends_with(ends) && !name.contains(['/', '\\', '\u{202E}']),
                "{name}"
            );
        }
        assert_eq!(
            r.file("received/3").map(|w| (w.name, w.kind)),
            Some(("Game.zip".to_owned(), Kind::Zip))
        );
    }

    /// One file is downloaded as it is, several as a zip with a number after a name that is there already; what is not
    /// here is left out.
    #[cfg(feature = "content")]
    #[test]
    fn several_files_are_one_download() {
        let mut r = Received::default();
        for bytes in [b"a", b"b"] {
            r.arrived(Via::Infrared, "Note.txt", bytes.to_vec());
        }
        r.coming(Via::Infrared, "Later.txt", 1, None);
        let ids = |ids: &[&str]| ids.iter().map(|i| (*i).to_owned()).collect::<Vec<_>>();
        let one = r
            .download(&ids(&["received/2", "received/3"]), "2026-12-25")
            .unwrap()
            .unwrap();
        assert_eq!(
            (one.name.as_str(), one.files, one.bytes.as_slice()),
            ("Note.txt", 1, b"b".as_slice())
        );
        let two = r
            .download(&ids(&["received/1", "received/2"]), "2026-12-25")
            .unwrap()
            .unwrap();
        assert_eq!(
            (two.name.as_str(), two.files, two.size),
            ("From the phone 2026-12-25.zip", 2, 2)
        );
        let rules = ngfxe_zip::Rules {
            limits: ngfxe_zip::Limits::total(16),
            names: ngfxe_zip::Names::Strict,
            form: ngfxe_zip::Form::Exact,
        };
        let members = ngfxe_zip::members(&two.bytes, &rules).unwrap();
        let members: Vec<_> = members.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        assert_eq!(members, [("Note.txt", b"a".as_slice()), ("Note (2).txt", b"b")]);
        assert_eq!(r.download(&ids(&["received/3"]), "2026-12-25"), Ok(None));
    }
}
