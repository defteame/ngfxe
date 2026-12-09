// SPDX-License-Identifier: MPL-2.0

//! A die's files, read by `ngfxe-fw-media` from every store the phone keeps them in ([`media`]): listed ([`listing`]),
//! taken out ([`extraction`]), and held against a UCP window's content list, file by file and byte for byte ([`compare`]: the
//! factory's check after the content extraction); and a content list held against a die's media by the bytes they hold,
//! where the stores' layouts are not read ([`in_media`]: the TIKU factory's check).
//!
//! The contents are private when they came from a data package's content (a factory die) and unit data in a device
//! dump: these functions return bytes and leave the class to the caller's provenance.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use ngfxe_fmt_ppm::{Ppm, fman};
use ngfxe_fw_core::Error;
/// A file as the command lines print it (`ngfxe.files.entry/1`).
#[cfg(feature = "listing")]
pub use ngfxe_fw_media::json::Listed;
/// A die's files, named here so a program of the tools takes them from the facade.
pub use ngfxe_fw_media::{Entry, EntryId, Media as Files, PhoneTime};
use ngfxe_fw_media::{Folder, Mark};

/// The files of `die`, a whole NOR image.
///
/// # Errors
/// [`Error::Mismatch`] when nothing in it says where a phone's files are, or it claims more than a phone holds.
pub fn media(die: &[u8]) -> Result<Files<'_>, Error> {
    Files::open(die).map_err(|e| Error::Mismatch {
        node: None,
        what: format!("{e}").into(),
    })
}

/// The number a store gives what `id` names: an object's of the FileManager, else the id.
#[must_use]
pub const fn number(id: EntryId) -> u32 {
    if id.is_in_volume() { id.0 } else { id.0 & 0xFFFF }
}

/// A file or a folder as a listing has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Its number ([`number`]).
    pub id: u32,
    /// Its path.
    pub path: String,
    /// It is a folder.
    pub folder: bool,
    /// The size the phone recorded; 0 where it recorded none.
    pub size: u32,
    /// The type its store gives it, 2 for a folder; none in a store without types.
    pub typ: Option<u32>,
    /// Its time.
    pub time: Option<PhoneTime>,
}

/// Every file and folder of `files`, by path.
#[must_use]
pub fn listing(files: &Files<'_>) -> Vec<Row> {
    let folders = files.folders().iter().map(|f| Row {
        id: number(f.id),
        path: f.path(),
        folder: true,
        size: 0,
        typ: (!f.id.is_in_volume()).then_some(ngfxe_fmt_pm::filemanager::FOLDER),
        time: f.time,
    });
    let entries = files.entries().iter().map(|e| Row {
        id: number(e.id),
        path: e.path(),
        folder: false,
        size: e.recorded_size.unwrap_or(0),
        typ: e.store_type,
        time: e.time,
    });
    let mut rows: Vec<Row> = folders.chain(entries).collect();
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    rows
}

/// A good file of a die.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Good<'m> {
    /// Its path.
    pub path: String,
    /// Its id.
    pub id: EntryId,
    /// Its bytes.
    pub data: Cow<'m, [u8]>,
}

/// What is taken out of a die: the good files, by path, and the ids of the bad ones, whose bytes are gone or
/// are not as many as the phone recorded (a message's name holds its sender's number).
#[must_use]
pub fn extraction<'m>(files: &'m Files<'_>) -> (Vec<Good<'m>>, Vec<EntryId>) {
    let (mut out, mut bad) = (Vec::new(), Vec::new());
    for e in files.entries() {
        let whole = !e.marks.has(Mark::NoData) && e.recorded_size.is_none_or(|n| u64::from(n) == e.size);
        match files.read(e.id) {
            Ok(data) if whole => out.push(Good {
                path: e.path(),
                id: e.id,
                data,
            }),
            _ => bad.push(e.id),
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    bad.sort();
    (out, bad)
}

/// What [`compare`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// Files byte-identical on the die.
    pub identical: usize,
    /// Their bytes.
    pub bytes: u64,
    /// Folders expected.
    pub folders: usize,
    /// One line per problem, in the reference reader's words (`MISSING …`, `DIFFERS …`).
    pub problems: Vec<String>,
}

impl Comparison {
    /// The compare's verdict: no problem and at least one identical file.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.problems.is_empty() && self.identical > 0
    }

    /// Its summary line.
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "-- {} UCP file(s) byte-identical on the die ({} bytes), {} UCP folder(s), {} problem(s)",
            self.identical,
            self.bytes,
            self.folders,
            self.problems.len()
        )
    }
}

/// `die`'s files held against the content list of the UCP window `ucp`.
///
/// # Errors
/// [`media`]'s; what parsing the window fails with.
pub fn compare(die: &[u8], ucp: &[u8]) -> Result<Comparison, Error> {
    let files = media(die)?;
    let p = Ppm::parse(ucp).map_err(|e| Error::Mismatch {
        node: None,
        what: format!("the UCP window: {e}").into(),
    })?;
    let by_path: BTreeMap<String, &Entry> = files.entries().iter().map(|e| (e.path(), e)).collect();
    let folders: BTreeSet<String> = files.folders().iter().map(Folder::path).collect();
    let mut c = Comparison::default();
    for e in fman::entries(&p, ucp) {
        let full = e.full_path();
        if e.is_folder() {
            c.folders = c.folders.saturating_add(1);
            if !folders.contains(&full) {
                c.problems.push(format!("MISSING folder {full}"));
            }
            continue;
        }
        let want = ucp.get(e.data.clone()).unwrap_or_default();
        let Some(there) = by_path.get(&full) else {
            c.problems.push(format!("MISSING {full}"));
            continue;
        };
        let data = files.read(there.id).ok();
        if data.as_deref() == Some(want) {
            c.identical = c.identical.saturating_add(1);
            c.bytes = c.bytes.saturating_add(want.len() as u64);
        } else {
            let got = data.map_or_else(|| "no data".to_owned(), |d| format!("{} bytes", d.len()));
            c.problems
                .push(format!("DIFFERS {full}: {got} vs {} bytes in the UCP", want.len()));
        }
    }
    Ok(c)
}

/// A content list held against a die's media by the bytes they hold ([`in_media`]): what a first boot that unpacks a
/// content pack into file stores whose layouts are not read (the 6230's) is checked by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InMedia {
    /// The list's files found.
    pub files: usize,
    /// Their bytes.
    pub bytes: u64,
    /// The list's folders (a folder holds no bytes: counted, not looked for).
    pub folders: usize,
    /// Of the files found, those found in the pages.
    pub in_pages: usize,
    /// The files not found, by their full path.
    pub missing: Vec<String>,
}

impl InMedia {
    /// Whether every file was found.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.missing.is_empty()
    }

    /// One line: what was found where.
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "content: {} file(s) ({} bytes) found in the media, {} of them in the NAND's pages, {} in the NOR's \
             storage; {} folder(s); {} missing",
            self.files,
            self.bytes,
            self.in_pages,
            self.files.saturating_sub(self.in_pages),
            self.folders,
            self.missing.len()
        )
    }
}

/// The shortest run of a file's bytes [`in_media`] looks for in the store.
const RUN: usize = 8;

/// The content list of the window `ucp` held against a die's media: each file's bytes found either as the data of
/// pages (`pages`, each a NAND page's data: every 512-byte piece of the file one page's, its shorter last piece the
/// start of one) or in `store` (the NOR's storage) as runs of at least 8 bytes, one after another.
///
/// # Errors
/// What parsing the window fails with.
pub fn in_media(ucp: &[u8], store: &[u8], pages: &[&[u8]]) -> Result<InMedia, Error> {
    let p = Ppm::parse(ucp).map_err(|e| Error::Mismatch {
        node: None,
        what: format!("the content window: {e}").into(),
    })?;
    let media = Media::index(store, pages);
    let mut out = InMedia::default();
    for e in fman::entries(&p, ucp) {
        if e.is_folder() {
            out.folders = out.folders.saturating_add(1);
            continue;
        }
        let d = ucp.get(e.data.clone()).unwrap_or_default();
        let paged = media.in_pages(d);
        if paged || media.in_store(d) {
            out.files = out.files.saturating_add(1);
            out.bytes = out.bytes.saturating_add(d.len() as u64);
            out.in_pages = out.in_pages.saturating_add(usize::from(paged));
        } else {
            out.missing.push(e.full_path());
        }
    }
    Ok(out)
}

/// A NAND page's data bytes: the piece [`in_media`] cuts a file into.
const PAGE: usize = 512;

/// The media [`in_media`] searches, indexed by their first bytes.
struct Media<'a> {
    store: &'a [u8],
    pages: &'a [&'a [u8]],
    /// The pages' data, whole.
    whole: BTreeSet<&'a [u8]>,
    /// The pages by their first [`RUN`] bytes.
    heads: BTreeMap<[u8; RUN], Vec<usize>>,
    /// The store's offsets by the [`RUN`] bytes there, erased runs left out.
    runs: BTreeMap<[u8; RUN], Vec<usize>>,
}

/// The first [`RUN`] bytes of `b`.
fn head(b: &[u8]) -> Option<[u8; RUN]> {
    b.get(..RUN).and_then(|k| k.try_into().ok())
}

impl<'a> Media<'a> {
    fn index(store: &'a [u8], pages: &'a [&'a [u8]]) -> Media<'a> {
        let mut heads: BTreeMap<[u8; RUN], Vec<usize>> = BTreeMap::new();
        for (i, pg) in pages.iter().enumerate() {
            if let Some(k) = head(pg) {
                heads.entry(k).or_default().push(i);
            }
        }
        let mut runs: BTreeMap<[u8; RUN], Vec<usize>> = BTreeMap::new();
        for at in 0..store.len() {
            if let Some(k) = store.get(at..).and_then(head)
                && k != [0xFF; RUN]
            {
                runs.entry(k).or_default().push(at);
            }
        }
        Media {
            store,
            pages,
            whole: pages.iter().copied().collect(),
            heads,
            runs,
        }
    }

    /// Whether `d` is the data of pages, piece by piece.
    fn in_pages(&self, d: &[u8]) -> bool {
        !d.is_empty()
            && d.chunks(PAGE).all(|c| {
                c.len() == PAGE && self.whole.contains(c)
                    || match head(c) {
                        Some(k) => self
                            .heads
                            .get(&k)
                            .is_some_and(|v| v.iter().any(|&i| self.pages.get(i).is_some_and(|pg| pg.starts_with(c)))),
                        // a last piece shorter than a run: any page that starts with it
                        None => self.pages.iter().any(|pg| pg.starts_with(c)),
                    }
            })
    }

    /// Whether `d` is runs of the store's bytes, one after another, each the longest found where it starts.
    fn in_store(&self, d: &[u8]) -> bool {
        let mut rest = d;
        while !rest.is_empty() {
            let Some(k) = head(rest) else {
                // a tail shorter than a run: anywhere in the store
                return self.store.windows(rest.len()).any(|w| w == rest);
            };
            let longest = self.runs.get(&k).map_or(0, |v| {
                v.iter()
                    .map(|&s| {
                        let there = self.store.get(s..).unwrap_or_default();
                        there.iter().zip(rest).take_while(|(a, b)| a == b).count()
                    })
                    .max()
                    .unwrap_or(0)
            });
            if longest < RUN {
                return false;
            }
            rest = rest.get(longest..).unwrap_or_default();
        }
        !d.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_testkit::synth::ppm::{FmanEntry, WindowSpec, fman_chunk, window};

    use super::*;

    /// Made-up bytes of `n`, none erased: a xorshift stream from `seed`.
    fn bytes(n: usize, seed: u32) -> Vec<u8> {
        let mut x = 0x9E37_79B9u32 ^ seed;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x >> 24) as u8 & 0x7F
            })
            .collect()
    }

    /// A little-endian content window of a folder and three files: a large one, a gallery one and a tiny one.
    fn content() -> (Vec<u8>, [Vec<u8>; 3]) {
        let (jar, tone, tiny) = (bytes(1200, 1), bytes(700, 2), bytes(5, 3));
        let entries = [
            FmanEntry::folder("/java/", "app"),
            FmanEntry::file("/java/app/", "app.jar", 0x0010_0001, &jar),
            FmanEntry::file("C:/predefgallery/", "Tone.mid", 0x0001_0001, &tone),
            FmanEntry::file("C:/predefgallery/", "Tiny.gif", 0x0001_0001, &tiny),
        ];
        let spec = WindowSpec {
            big_endian: false,
            chunks: vec![fman_chunk(&entries, false)],
            ..WindowSpec::ucp(&[])
        };
        (window(&spec), [jar, tone, tiny])
    }

    /// A phone's files listed, taken out and held against a content list, a sector store's among them: the size is the one
    /// the phone recorded, a file cut short is no good file, and what differs is said in the reference reader's words.
    #[test]
    fn a_phones_files_are_listed_taken_out_and_compared() {
        use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, phone};
        let p = phone(&PhoneSpec {
            files: vec![
                FileSpec::new("Gallery/Tones/a.mid", 0x4_0002, b"abc"),
                FileSpec::new("Gallery/Tones/b.mid", 0x4_0002, b"abcd"),
                // a camera's: no size recorded
                FileSpec {
                    size: 0,
                    ..FileSpec::new("Gallery/photo.jpg", 0x2_0001, b"jpeg")
                },
                FileSpec {
                    size: 9,
                    ..FileSpec::new("Gallery/short.mid", 0x4_0002, b"abc")
                },
            ],
            ..PhoneSpec::default()
        });
        let files = media(&p.die).unwrap();
        let rows = listing(&files);
        let short: Vec<(&str, bool, u32)> = rows.iter().map(|r| (r.path.as_str(), r.folder, r.size)).collect();
        assert_eq!(
            short,
            [
                ("/", true, 0),
                ("/Gallery", true, 0),
                ("/Gallery/Tones", true, 0),
                ("/Gallery/Tones/a.mid", false, 3),
                ("/Gallery/Tones/b.mid", false, 4),
                ("/Gallery/photo.jpg", false, 0),
                ("/Gallery/short.mid", false, 9),
            ]
        );
        assert_eq!((rows[1].typ, rows[3].typ), (Some(2), Some(0x4_0002)));
        assert_eq!(rows[3].id, u32::from(p.ids[0]), "the FileManager's own number");
        let (good, bad) = extraction(&files);
        let good: Vec<(&str, &[u8])> = good.iter().map(|f| (f.path.as_str(), &*f.data)).collect();
        assert_eq!(
            good,
            [
                ("/Gallery/Tones/a.mid", &b"abc"[..]),
                ("/Gallery/Tones/b.mid", b"abcd"),
                ("/Gallery/photo.jpg", b"jpeg")
            ]
        );
        assert_eq!(
            bad.iter().map(|id| number(*id)).collect::<Vec<_>>(),
            [u32::from(p.ids[3])]
        );
        let entries = [
            FmanEntry::folder("/Gallery/", "Tones"),
            FmanEntry::folder("/Gallery/", "Missing"),
            FmanEntry::file("/Gallery/Tones/", "a.mid", 0x4_0002, b"abc"),
            FmanEntry::file("/Gallery/Tones/", "b.mid", 0x4_0002, b"no"),
            FmanEntry::file("/Gallery/Tones/", "none.mid", 0x4_0002, b"x"),
        ];
        let c = compare(&p.die, &window(&WindowSpec::ucp(&entries))).unwrap();
        assert_eq!(
            c.problems,
            [
                "MISSING folder /Gallery/Missing",
                "DIFFERS /Gallery/Tones/b.mid: 4 bytes vs 2 bytes in the UCP",
                "MISSING /Gallery/Tones/none.mid"
            ]
        );
        assert_eq!((c.identical, c.bytes, c.folders, c.ok()), (1, 3, 2, false));
        assert_eq!(
            c.summary(),
            "-- 1 UCP file(s) byte-identical on the die (3 bytes), 2 UCP folder(s), 3 problem(s)"
        );
        assert!(media(&[0xFF; 4096]).is_err());
    }

    /// A page holding `piece`, its rest erased.
    fn page(piece: &[u8]) -> Vec<u8> {
        let mut p = vec![0xFF; 512];
        p[..piece.len()].copy_from_slice(piece);
        p
    }

    /// A file is found as pages (a piece a page, the shorter last piece the start of one) or as runs of the store's
    /// bytes; one piece gone and the file is missing; erased media hold nothing.
    #[test]
    fn each_file_is_found_as_pages_or_runs_of_the_store() {
        let (ucp, [jar, tone, tiny]) = content();
        let mut pages: Vec<Vec<u8>> = vec![page(&[]); 4];
        pages.push(tone[..512].to_vec());
        pages.push(page(&tone[512..]));
        pages.push(page(&tiny));
        // the large file in two runs, apart, in a store with other bytes
        let mut store = vec![0xFF; 64];
        store.extend_from_slice(&jar[..900]);
        store.extend_from_slice(&[0x55; 40]);
        store.extend_from_slice(&jar[900..]);
        let refs: Vec<&[u8]> = pages.iter().map(Vec::as_slice).collect();
        let r = in_media(&ucp, &store, &refs).unwrap();
        assert_eq!(
            (r.files, r.bytes, r.folders, r.in_pages, r.missing.len()),
            (3, 1905, 1, 2, 0)
        );
        assert!(r.ok());
        assert_eq!(
            r.summary(),
            "content: 3 file(s) (1905 bytes) found in the media, 2 of them in the NAND's pages, 1 in the NOR's \
             storage; 1 folder(s); 0 missing"
        );
        // the gallery file's last page gone, the large file's second run cut short
        let short: Vec<&[u8]> = refs
            .iter()
            .copied()
            .filter(|p| !p.starts_with(&tone[512..520]))
            .collect();
        let cut = &store[..store.len() - 10];
        let r = in_media(&ucp, cut, &short).unwrap();
        assert_eq!(
            r.missing,
            ["/java/app/app.jar", "C:/predefgallery/Tone.mid"]
                .map(String::from)
                .to_vec(),
            "in the list's order"
        );
        let erased = vec![0xFF; 512];
        let r = in_media(&ucp, &[0xFF; 4096], &[erased.as_slice(); 8]).unwrap();
        assert_eq!((r.files, r.missing.len()), (0, 3));
    }
}
