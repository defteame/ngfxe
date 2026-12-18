// SPDX-License-Identifier: MPL-2.0

//! A phone's flash image: the one a node is in, its files and records, a file's bytes for a preview, a file saved and all
//! of them saved.
//!
//! A phone with a NAND (the 6230) has two images, its NOR and its NAND, each a node: either holds the phone's files, and
//! with the other open the engine answers for both. The NAND is then no image of its own to hold against another.
//!
//! A person's names appear on the page alone. A line of the log, a notice and a job name a file by what the engine calls
//! it there ([`PhoneFile::label`]), and a place in a store by the image it is in.

use ngfxe_fw_proto::phone::{DCT4_NOR_STORED, HexSpan, NAND, PhoneFile, PhoneMark, PhoneStore, RecordState, SpanFile};
use ngfxe_fw_proto::studio::ImageRef;
use ngfxe_fw_proto::{ByteRange, NodeKindDto};

use super::*;

/// The stores whose files are a person's, by their views.
const STORES: [&str; 2] = ["fm", "cnt"];

/// The permanent memory's view.
const RECORDS: &str = "pmm";

/// The view of the image at `image` that `path` is in or is (`fm`, `pmm`, …), without its argument.
pub(super) fn view_of<'p>(image: &str, path: &'p str) -> Option<&'p str> {
    let rest = path.strip_prefix(image)?.strip_prefix("!/@")?;
    rest.split([':', '/', '!']).next().filter(|v| !v.is_empty())
}

/// What the hex view's bytes are made of, as last asked for.
#[derive(Debug)]
pub(super) struct Structured {
    /// The node, and the range of it.
    of: (String, ByteRange),
    /// On its way.
    asked: Option<ReqId>,
    spans: Vec<HexSpan>,
}

/// Two images held against each other, or on their way to it.
#[derive(Debug)]
pub(super) struct Compared {
    pub(super) a: String,
    pub(super) b: String,
    report: Fetch<Box<PhoneCompare>>,
}

/// A record's reference as a person types it: its id, sub-index and, for a piece, the piece (`158/73`, `158/73.2`).
#[must_use]
pub fn is_record(text: &str) -> bool {
    let number = |t: &str| !t.is_empty() && t.len() <= 5 && t.bytes().all(|b| b.is_ascii_digit());
    text.split_once('/').is_some_and(|(id, sub)| {
        let (sub, piece) = sub.split_once('.').map_or((sub, None), |(s, p)| (s, Some(p)));
        number(id) && number(sub) && piece.is_none_or(number)
    })
}

impl NodeState {
    /// Whether it is a phone's NOR or NAND image: a view of one's stores has its format too, and is none; a view whose own
    /// bytes are one is (a NOR as read's `@die`).
    fn is_image(&self) -> bool {
        let format = self.record.info.as_ref().and_then(|i| i.format.as_ref());
        let own = self.record.kind != NodeKindDto::View || self.record.size.is_some();
        own && format.is_some_and(|f| f.id == DCT4_NOR || f.id == NAND)
    }
}

/// The name of the phone's other memory beside the file `path`: `final.nand` for `final.nor` and the other way round, in
/// the same letters' case. `None` for a file of neither ending.
#[must_use]
pub fn other_memory(path: &str) -> Option<String> {
    let (stem, ending) = path.rsplit_once('.')?;
    if stem.is_empty() || stem.ends_with(['/', '\\']) {
        return None;
    }
    let other = match ending.to_ascii_lowercase().as_str() {
        "nor" => "nand",
        "nand" => "nor",
        _ => return None,
    };
    let upper = ending.bytes().all(|b| b.is_ascii_uppercase());
    Some(format!(
        "{stem}.{}",
        if upper {
            other.to_ascii_uppercase()
        } else {
            other.to_owned()
        }
    ))
}

impl Explorer {
    /// The phone's flash image that `path` is, or is in: the nearest.
    #[must_use]
    pub fn image_of(&self, path: &str) -> Option<String> {
        let is_image = |p: &str| self.nodes.get(p).is_some_and(NodeState::is_image);
        if is_image(path) {
            return Some(path.to_owned());
        }
        let root = self
            .roots
            .iter()
            .filter(|r| path.starts_with(r.as_str()))
            .max_by_key(|r| r.len())?;
        ancestors(root, path).into_iter().rev().find(|p| is_image(p))
    }

    /// The phones' flash images that are open: of a phone with a NAND whose NOR is open, the NOR alone.
    #[must_use]
    pub fn images(&self) -> Vec<ImageRef> {
        let of = |(path, n): (&String, &NodeState)| ImageRef {
            path: path.clone(),
            name: n.record.name.clone(),
        };
        // a NAND whose NOR is open, by the engine's word or by its name beside it
        let held = |path: &str| {
            let told = self
                .nodes
                .values()
                .filter_map(|n| n.files.done())
                .any(|f| f.nand.as_deref() == Some(path) && f.path != path);
            let named = path.to_ascii_lowercase().ends_with(".nand")
                && other_memory(path).is_some_and(|nor| self.nodes.get(&nor).is_some_and(NodeState::is_image));
            told || named
        };
        self.nodes
            .iter()
            .filter(|(p, n)| n.is_image() && !held(p))
            .map(of)
            .collect()
    }

    /// Whether the images `a` and `b` are one phone's: the same, or its NOR and its NAND.
    fn one_phone(&self, a: &str, b: &str) -> bool {
        let memories = |i: &str| {
            let f = self.nodes.get(i).and_then(|n| n.files.done());
            f.map(|f| [Some(f.path.clone()), f.nand.clone()])
        };
        a == b
            || other_memory(a).as_deref() == Some(b)
            || [a, b].iter().any(|i| {
                memories(i).is_some_and(|m| m.contains(&Some(a.to_owned())) && m.contains(&Some(b.to_owned())))
            })
    }

    /// A phone's memory was opened or closed: what was read of every image is read again, with its other memory or without.
    pub(super) fn memories_changed(&mut self) {
        for n in self.nodes.values_mut().filter(|n| n.is_image()) {
            n.files = Fetch::NotAsked;
            n.records = Fetch::NotAsked;
        }
        self.structure = None;
        self.phone_changes += 1;
        if let Some(path) = self.selection.as_ref().map(|s| s.path().to_owned()) {
            self.ensure_files(&path);
        }
    }

    /// Holds the flash image `b` against `a`, or against itself (or its own other memory) asks nothing.
    pub fn compare(&mut self, a: &str, b: &str) {
        let (Some(a), Some(b)) = (self.image_of(a), self.image_of(b)) else {
            return;
        };
        if self.one_phone(&a, &b) {
            return;
        }
        let id = self.send(
            Request::Compare {
                a: a.clone(),
                b: b.clone(),
            },
            Pending::Compare,
        );
        self.compared = Some(Compared {
            a,
            b,
            report: Fetch::Loading(id),
        });
        self.phone_changes += 1;
    }

    pub(super) fn held_against(&mut self, id: ReqId, t: &Terminal) {
        let Some(c) = self.compared.as_mut() else { return };
        // an answer for another pair
        if !matches!(&c.report, Fetch::Loading(asked) if *asked == id) {
            return;
        }
        c.report = match is_ok(t) {
            Ok(Body::Compare(r)) => Fetch::Done(r.clone()),
            Ok(_) => Fetch::NotAsked,
            Err(e) => Fetch::Failed(e.clone()),
        };
        self.phone_changes += 1;
    }

    /// What holding the two images against each other told.
    #[must_use]
    pub fn compared(&self) -> Option<&Fetch<Box<PhoneCompare>>> {
        self.compared.as_ref().map(|c| &c.report)
    }

    /// What a line for the log calls `path`: itself, or for a place in a phone's store what stands for it.
    pub(super) fn called(&self, path: &str) -> String {
        let store = STORES
            .iter()
            .filter_map(|s| {
                let view = format!("!/@{s}");
                let at = path.find(&view)?;
                let rest = path.get(at + view.len()..)?;
                // past the view itself, with its argument
                let inside =
                    rest.starts_with([':', '/', '!']) && rest.find(['/', '!']).is_some_and(|i| i + 1 < rest.len());
                inside.then_some(at)
            })
            .min();
        let Some(at) = store else {
            return path.to_owned();
        };
        match self.file(path) {
            Some(f) => f.label.clone(),
            None => format!("a place in {}", last_segment(path.get(..at).unwrap_or_default())),
        }
    }

    /// What people call the view at `path` of a phone's flash image, and what it holds; and a NOR as read's `@die`,
    /// its flash image.
    pub(super) fn view_words(&self, path: &str) -> Option<(&'static str, String)> {
        let (image, view) = path.rsplit_once("!/@")?;
        let stored = |p: &str| {
            let format = self.nodes.get(p).and_then(|n| n.record.info.as_ref()?.format.as_ref());
            format.is_some_and(|f| f.id == DCT4_NOR_STORED)
        };
        if view == "die" && stored(image) {
            return Some(("Flash image", String::new()));
        }
        self.image_of(image).filter(|i| i == image)?;
        let files = |store| {
            let files = self.nodes.get(image).and_then(|n| n.files.done());
            let n = files.and_then(|f| f.stores.iter().find(|s| s.store == store))?.files;
            Some(format!("{n} {}", if n == 1 { "file" } else { "files" }))
        };
        let pack = self
            .die(image)
            .and_then(|d| d.window.as_ref())
            .is_some_and(|w| w.kind == "ucp");
        Some(match view {
            "fm" => ("Files", files(PhoneStore::FileManager).unwrap_or_default()),
            "fm:all" => ("Files with deleted ones", String::new()),
            "cnt" => ("Gallery volume", files(PhoneStore::Fat).unwrap_or_default()),
            "cnt:all" => ("Gallery with deleted ones", String::new()),
            "cnt:history" => ("Old sectors", String::new()),
            "pmm" => ("Records", String::new()),
            "pmm:history" => ("Old records", String::new()),
            "window" if pack => ("Content pack", String::new()),
            "window" => ("Language pack", String::new()),
            "mcu" => ("MCU software", String::new()),
            _ => return None,
        })
    }

    /// The files of the flash image the selection is in.
    #[must_use]
    pub fn files(&self) -> Option<&Fetch<Box<PhoneFiles>>> {
        let image = self.image_of(self.selection.as_ref()?.path())?;
        self.nodes.get(&image).map(|n| &n.files)
    }

    /// The records of the flash image the selection is in.
    #[must_use]
    pub fn records(&self) -> Option<&Fetch<Box<PhoneRecords>>> {
        let image = self.image_of(self.selection.as_ref()?.path())?;
        self.nodes.get(&image).map(|n| &n.records)
    }

    /// The file whose node is `path`, once its image's files are here.
    #[must_use]
    pub fn file(&self, path: &str) -> Option<&PhoneFile> {
        let files = self.nodes.get(&self.image_of(path)?)?.files.done()?;
        files.files.iter().find(|f| f.path == path)
    }

    pub(super) fn ensure_files(&mut self, path: &str) {
        let Some(image) = self.image_of(path) else { return };
        if !self
            .nodes
            .get(&image)
            .is_some_and(|n| matches!(n.files, Fetch::NotAsked))
        {
            return;
        }
        let id = self.send(Request::Files { path: image.clone() }, Pending::Files(image.clone()));
        if let Some(n) = self.nodes.get_mut(&image) {
            n.files = Fetch::Loading(id);
        }
        self.phone_changes += 1;
    }

    /// Asks for the records of the flash image the selection is in, once.
    pub fn want_records(&mut self) {
        let Some(image) = self.selection.as_ref().and_then(|s| self.image_of(s.path())) else {
            return;
        };
        if !self
            .nodes
            .get(&image)
            .is_some_and(|n| matches!(n.records, Fetch::NotAsked))
        {
            return;
        }
        let id = self.send(
            Request::Records { path: image.clone() },
            Pending::Records(image.clone()),
        );
        if let Some(n) = self.nodes.get_mut(&image) {
            n.records = Fetch::Loading(id);
        }
        self.phone_changes += 1;
    }

    /// Asks for the bytes of the file at `path`, for its preview: as many as one read gives.
    pub fn want_preview(&mut self, path: &str) {
        let most = self.caps.as_ref().map_or(0, |c| c.max_read);
        if let Some(size) = self.file(path).map(|f| f.size).filter(|s| *s > most) {
            let why = format!("Too large to show here ({}). Save it to open it.", human(size));
            self.previews.push((path.to_owned(), Err(why)));
            return;
        }
        let _ = self.send(
            Request::Read {
                path: path.to_owned(),
                range: ByteRange::new(0, most),
            },
            Pending::Preview(path.to_owned()),
        );
    }

    /// The bytes asked for that arrived, each with its node, or why there are none.
    pub fn take_previews(&mut self) -> Vec<(String, Result<Vec<u8>, String>)> {
        std::mem::take(&mut self.previews)
    }

    /// The hex view shows view offsets `visible`: asks what they are made of, for a flash image or one of its records, one
    /// answer at a time.
    pub fn want_structure(&mut self, visible: std::ops::Range<u64>) {
        let known = self.hex.target().cloned().filter(|t| {
            self.image_of(&t.path)
                .is_some_and(|i| i == t.path || view_of(&i, &t.path) == Some(RECORDS))
        });
        let Some(t) = known else {
            self.structure = None;
            return;
        };
        let range = ByteRange::new(t.start + visible.start, t.start + visible.end);
        let of = (t.path, range);
        if self.structure.as_ref().is_some_and(|s| s.of == of || s.asked.is_some()) {
            return;
        }
        let id = self.send(
            Request::Structure {
                path: of.0.clone(),
                range,
            },
            Pending::Structure,
        );
        // what was known of these bytes stands until the answer
        let spans = self
            .structure
            .take()
            .filter(|s| s.of.0 == of.0)
            .map_or_else(Vec::new, |s| s.spans);
        self.structure = Some(Structured {
            of,
            asked: Some(id),
            spans,
        });
    }

    pub(super) fn structured(&mut self, id: ReqId, t: &Terminal) {
        if let Some(s) = self.structure.as_mut().filter(|s| s.asked == Some(id)) {
            s.asked = None;
            s.spans = match is_ok(t) {
                Ok(Body::Structure(x)) => x.spans.clone(),
                _ => Vec::new(),
            };
        }
    }

    /// What view offsets `visible` of the hex view are made of, as far as known, in view offsets.
    #[must_use]
    pub fn spans(&self, visible: std::ops::Range<u64>) -> Vec<HexSpan> {
        let (Some(s), Some(t)) = (&self.structure, self.hex.target()) else {
            return Vec::new();
        };
        if s.of.0 != t.path {
            return Vec::new();
        }
        // a region shows a part of its image: a run that starts before it goes by a file's offset there
        s.spans
            .iter()
            .filter(|x| x.range.start < t.start + visible.end && x.range.end > t.start + visible.start)
            .map(|x| {
                let cut = t.start.saturating_sub(x.range.start);
                HexSpan {
                    range: ByteRange::new(x.range.start.saturating_sub(t.start), x.range.end - t.start),
                    file: x.file.clone().map(|f| SpanFile { at: f.at + cut, ..f }),
                    ..x.clone()
                }
            })
            .collect()
    }

    /// Where the record `name` (`158/73`) is in the flash image the selection is in: the image and the offset of its
    /// header, the first live one's. `None` while the records are not here (they are asked for), or for none of the name.
    pub fn record_at(&mut self, name: &str) -> Option<(String, u64)> {
        self.want_records();
        let image = self.image_of(self.selection.as_ref()?.path())?;
        let base = u64::from(self.die(&image)?.base);
        let table = self.nodes.get(&image)?.records.done()?;
        let mut of_name = table.records.iter().filter(|r| r.name == name);
        let first = of_name.clone().find(|r| r.state == RecordState::Live);
        let at = u64::from(first.or_else(|| of_name.next())?.address);
        Some((image, at.checked_sub(base)?))
    }

    /// Saves the file at `path` of a phone's flash image to `dest`. An older copy is no file to save: it is looked at as
    /// bytes.
    pub fn save_file(&mut self, path: &str, dest: Dest) -> Option<ReqId> {
        let file = self.file(path).filter(|f| !f.marks.contains(&PhoneMark::OlderCopy))?;
        let label = file.label.clone();
        let id = self.send(
            Request::Export {
                path: path.to_owned(),
                range: None,
            },
            Pending::Export,
        );
        self.job(id, format!("Save {label}"), Some(label), dest);
        Some(id)
    }

    /// Saves every file of the flash image `image` to `dest` as one archive, with those its phone came with where
    /// `prebuilt`.
    pub fn save_all(&mut self, image: &str, prebuilt: bool, dest: Dest) -> Option<ReqId> {
        let name = self.nodes.get(image)?.record.name.clone();
        let id = self.send(
            Request::SaveAll {
                path: image.to_owned(),
                prebuilt,
            },
            Pending::Export,
        );
        let what = if prebuilt { "every file" } else { "the files added" };
        self.job(id, format!("Save {what} of {name}"), None, dest);
        Some(id)
    }

    pub(super) fn job(&mut self, id: ReqId, label: String, file: Option<String>, dest: Dest) {
        self.jobs.push(Job {
            id,
            label,
            file,
            dest,
            progress: (0, None),
            state: JobState::Running,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{is_record, other_memory, view_of};

    #[test]
    fn a_nor_s_other_memory_is_its_nand_beside_it() {
        assert_eq!(other_memory("d/r3/final.nor").as_deref(), Some("d/r3/final.nand"));
        assert_eq!(other_memory("d/r3/final.nand").as_deref(), Some("d/r3/final.nor"));
        assert_eq!(other_memory("D:\\p\\UPP.NOR").as_deref(), Some("D:\\p\\UPP.NAND"));
        for no in ["final.bin", "final", "d/.nor", "final.nor.bak"] {
            assert_eq!(other_memory(no), None, "{no}");
        }
    }

    #[test]
    fn a_record_s_reference_is_its_id_and_sub() {
        for ok in ["158/73", "1/0", "158/73.2"] {
            assert!(is_record(ok), "{ok}");
        }
        for no in [
            "158", "158/", "/73", "0x158/73", "158/73.", "158/73/2", "1 /2", "123456/1",
        ] {
            assert!(!is_record(no), "{no}");
        }
    }

    #[test]
    fn a_path_s_view_is_the_image_s() {
        assert_eq!(view_of("a.nor", "a.nor!/@fm/Gallery/x"), Some("fm"));
        assert_eq!(view_of("a.nor", "a.nor!/@cnt!/x"), Some("cnt"));
        assert_eq!(view_of("a.nor", "a.nor!/@pmm"), Some("pmm"));
        assert_eq!(view_of("a.nor", "a.nor!/@fm:all/Gallery"), Some("fm"));
        assert_eq!(view_of("a.nor", "a.nor"), None);
        assert_eq!(view_of("a.nor", "b.nor!/@fm"), None);
    }
}
