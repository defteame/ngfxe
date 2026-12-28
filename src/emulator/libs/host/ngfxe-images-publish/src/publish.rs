// SPDX-License-Identifier: MPL-2.0

//! A folder ready to upload as it is to a static server or an object store: per image its gzip member (`<id>.nor.gz`)
//! and factory stamp (`<id>.stamp.json`), `manifest.json` naming them relative to itself, and the same images as an
//! unsigned registry index, `registry.json` (`ngfxe.registry/1`, each a `flash-image/1` entry). An index already there
//! keeps its own fields (name, publisher, terms, takedown); a new one is named after the folder. Its `sequence` grows
//! with each publication: the time in seconds, past the last one.
//!
//! A die laid by a procedure with a pair of its own ([`Publisher::add_media`]) also has a member for each other medium
//! it has (`<id>.nand.gz`). It is a `flash-image/2` entry in the index's own part for them (`part-<sha256>.json`,
//! `listing::media_part`), never in `manifest.json`: an `ngfxe.images/1` reader would judge it by its one pair, and
//! install it without its other media. With no such image the folder holds no part, and its files are what they are
//! without this. Such a die may bring its translator's profile (`<id>.xlp.gz`), a file its entry marks optional.
//!
//! A manifest already in the folder keeps its entries (an image published again replaces its entry, by id), and so does
//! that part, except those whose files are missing or of another size: these are dropped with a note (a profile alone,
//! its image kept). Each file is
//! written whole through a rename, the manifest, the part and the index last in that order, so a folder being served
//! never lists a file that is not there; the part the index named before is then removed. A folder inside a git work
//! tree is refused: images never go into git.

use std::path::{Path, PathBuf};

use ngfxe_host::files::inside_git_tree;

use ngfxe_images::listing::{KIND_MEDIA, entry_of, media_part};
use ngfxe_images::manifest::{
    self, Blob, GZIP, Image, Manifest, Medium, Producer, Profile, Remote, file_name, image_id, medium_file_name,
    profile_name, stamp_name,
};
use ngfxe_images::store::write_atomic;
use ngfxe_images::{gzip, verify};
use ngfxe_registry::{Entry, Index, IndexRead, PartRef};

/// The facts of an image the publisher is given: the machine's identification of the die and the factory's stamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The factory's build.
    pub build: String,
    /// The type designator the identity block carries.
    pub product: String,
    /// The catalogue's marketing name.
    pub model: String,
    /// The MCU SW version.
    pub firmware: String,
    /// The identity block's date.
    pub firmware_date: String,
    /// The board the die resolves to.
    pub board: String,
    /// Its title.
    pub board_title: String,
    /// Its HWID, where the catalogue knows it.
    pub hwid: Option<String>,
    /// The factory revision.
    pub factory: u32,
    /// The machine behaviour.
    pub machine_behaviour: u32,
    /// When the die was made.
    pub made: String,
}

/// The lay of a die laid by a procedure with a pair of its own, and its other media as its factory left them.
#[derive(Clone, Copy, Debug)]
pub struct Others<'a> {
    /// The lay procedure that made the die.
    pub procedure: &'a str,
    /// Each medium: its file's name beside the die (`final.nand`), and its bytes; none for a die of one medium.
    pub media: &'a [(String, Vec<u8>)],
    /// The translator's profile its image brings, where it has one.
    pub profile: Option<&'a [u8]>,
}

/// A folder being published into.
#[derive(Debug)]
pub struct Publisher {
    dir: PathBuf,
    manifest: Manifest,
    /// Its images of a lay of its own, as the index's part lists them.
    media: Vec<Entry>,
}

impl Publisher {
    /// Opens `dir` (made when missing) with the manifest it holds, if any, and a note per entry dropped.
    ///
    /// # Errors
    /// Inside a git work tree; a manifest there that is not one this version reads.
    pub fn open(dir: &Path, made: &str, producer: Producer) -> Result<(Publisher, Vec<String>), String> {
        if inside_git_tree(dir) {
            return Err(format!(
                "refusing to publish into {}: it is inside a git work tree (images never go into git)",
                dir.display()
            ));
        }
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let mut notes = Vec::new();
        let mut m = Manifest::new(made, producer.clone());
        let path = dir.join(manifest::MANIFEST_NAME);
        if let Ok(bytes) = std::fs::read(&path) {
            let old = Manifest::read(&bytes)
                .map_err(|e| format!("{}: {e} -- publish into another folder, or remove it", path.display()))?;
            for img in old.images {
                match missing(dir, &img) {
                    Some(why) => notes.push(format!("dropped {}: {why}", img.id)),
                    None => m.images.push(img),
                }
            }
        }
        m.made = made.to_owned();
        m.producer = producer;
        let (media, said) = media_in(dir);
        notes.extend(said);
        Ok((
            Publisher {
                dir: dir.to_path_buf(),
                manifest: m,
                media,
            },
            notes,
        ))
    }

    /// The folder.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The manifest as it stands: its images of one medium.
    #[must_use]
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// How many images the folder holds.
    #[must_use]
    pub fn held(&self) -> usize {
        self.manifest.images.len() + self.media.len()
    }

    /// Publishes a die: writes its checked member and stamp, and its entry replaces any with the same id.
    ///
    /// # Errors
    /// The facts do not make a valid entry, or a file cannot be written.
    pub fn add(&mut self, f: &Facts, die: &[u8], stamp: Option<&[u8]>) -> Result<Image, String> {
        let (img, gz) = entry(f, die, stamp)?;
        write_atomic(&self.dir.join(&img.file.url), &gz)?;
        match stamp {
            Some(s) => write_atomic(&self.dir.join(stamp_name(&img.id)), s)?,
            None => {
                let _ = std::fs::remove_file(self.dir.join(stamp_name(&img.id)));
            }
        }
        self.manifest.upsert(img.clone());
        Ok(img)
    }

    /// Publishes a die laid by a procedure with a pair of its own, with its stamp and its translator's profile, if any:
    /// writes its checked members, the stamp and the profile, and its entry replaces any with the same id.
    ///
    /// # Errors
    /// The facts do not make a valid entry, the stamp does not name these media, or a file cannot be written.
    pub fn add_media(&mut self, f: &Facts, die: &[u8], others: Others<'_>, stamp: &[u8]) -> Result<Image, String> {
        let (mut img, members) = entry_media(f, die, others, stamp)?;
        let profile = self.dir.join(profile_name(&img.id));
        match others.profile {
            Some(p) => write_atomic(&profile, &add_profile(&mut img, p)?)?,
            None => {
                let _ = std::fs::remove_file(&profile);
            }
        }
        let files = std::iter::once(&img.file).chain(img.media.iter().map(|m| &m.file));
        for (file, gz) in files.zip(&members) {
            write_atomic(&self.dir.join(&file.url), gz)?;
        }
        write_atomic(&self.dir.join(stamp_name(&img.id)), stamp)?;
        self.media.retain(|e| e.id != img.id);
        self.media.push(entry_of(&img, &self.manifest.made));
        Ok(img)
    }

    /// Writes the manifest, then the part of the images of a lay of its own where there are any, then the registry
    /// index, each whole through a rename, and removes the part the index named before. Returns the manifest.
    ///
    /// # Errors
    /// The manifest does not check, or a file cannot be written.
    pub fn finish(self) -> Result<Manifest, String> {
        self.manifest.check().map_err(|e| e.to_string())?;
        write_atomic(
            &self.dir.join(manifest::MANIFEST_NAME),
            self.manifest.to_json().as_bytes(),
        )?;
        let before = index_in(&self.dir).map_or_else(Vec::new, |i| own_parts(&i));
        let part = media_part(&self.media);
        if let Some((p, text)) = &part {
            write_atomic(&self.dir.join(&p.url), text.as_bytes())?;
        }
        let part = part.map(|(p, _)| p);
        let index = index_of(&self.dir, &self.manifest, part.clone());
        write_atomic(&self.dir.join(ngfxe_registry::INDEX_NAME), index.to_json().as_bytes())?;
        for old in before.iter().filter(|o| part.as_ref().is_none_or(|p| p.url != o.url)) {
            let _ = std::fs::remove_file(self.dir.join(&old.url));
        }
        Ok(self.manifest)
    }
}

/// The folder's registry index, where it holds one that reads.
fn index_in(dir: &Path) -> Option<Index> {
    let bytes = std::fs::read(dir.join(ngfxe_registry::INDEX_NAME)).ok()?;
    Index::read(&bytes).ok().map(|r| r.index)
}

/// The parts of `i` a publisher wrote for its images of a lay of its own: those of that kind alone, named by their
/// SHA-256 beside the index.
fn own_parts(i: &Index) -> Vec<PartRef> {
    let own = |p: &&PartRef| p.kinds == [KIND_MEDIA] && p.url == format!("part-{}.json", p.sha256);
    i.parts.iter().filter(own).cloned().collect()
}

/// The entries of `dir`'s images of a lay of its own, as its index's own part lists them, and a note per entry
/// dropped (a file missing or of another size) and per part that does not read. An optional file that is missing or of
/// another size goes alone, with its note.
#[must_use]
pub fn media_in(dir: &Path) -> (Vec<Entry>, Vec<String>) {
    let (mut kept, mut notes) = (Vec::new(), Vec::new());
    let Some(mut index) = index_in(dir) else {
        return (kept, notes);
    };
    index.entries.clear();
    for part in own_parts(&index) {
        let mut read = IndexRead {
            index: index.clone(),
            skipped: Vec::new(),
        };
        let done = std::fs::read(dir.join(&part.url))
            .map_err(|e| format!("{}: {e}", part.url))
            .and_then(|b| ngfxe_registry::read_part(&b, &part, &mut read).map_err(|e| e.to_string()));
        if let Err(why) = done {
            notes.push(format!("dropped the images of a lay of its own: {why}"));
            continue;
        }
        notes.extend(read.skipped.iter().map(|s| format!("dropped {s}")));
        for mut e in read.index.entries {
            let gone = |f: &ngfxe_registry::File| {
                (!f.path.is_empty())
                    .then(|| not_there(dir, &f.role, &f.path, f.size))
                    .flatten()
            };
            e.files.retain(|f| match gone(f).filter(|_| f.optional) {
                Some(why) => {
                    notes.push(format!("{} goes without one file: {why}", e.id));
                    false
                }
                None => true,
            });
            match e.files.iter().find_map(gone) {
                Some(why) => notes.push(format!("dropped {}: {why}", e.id)),
                None => kept.push(e),
            }
        }
    }
    (kept, notes)
}

/// Seconds since 1970 of a UTC time `YYYY-MM-DDTHH:MM:SSZ`; 0 for other text and for a time before 1970
/// (`ngfxe_host::clock::unix_of`).
fn unix_of(t: &str) -> u64 {
    if !ngfxe_registry::is_time(t) {
        return 0;
    }
    let n = |r: std::ops::Range<usize>| t.get(r).and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
    ngfxe_host::clock::unix_of((n(0..4), n(5..7), n(8..10), n(11..13), n(14..16), n(17..19)))
        .and_then(|s| u64::try_from(s).ok())
        .unwrap_or(0)
}

/// The folder's registry index for `m` and the part of its images of a lay of its own.
fn index_of(dir: &Path, m: &Manifest, part: Option<PartRef>) -> Index {
    let old = index_in(dir);
    let named = dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| ngfxe_registry::is_short(n, ngfxe_registry::SHORT_MAX))
        .unwrap_or("Flash images");
    let sequence = unix_of(&m.made).max(old.as_ref().map_or(0, |o| o.sequence + 1)).max(1);
    let mut i = old.unwrap_or_else(|| Index::new(named, &m.made, sequence));
    m.made.clone_into(&mut i.updated);
    i.sequence = sequence;
    i.signing = None; // nothing here signs it, and an old signature would not match
    i.parts = part.into_iter().collect();
    i.producer = Some(m.producer.clone());
    i.entries = m.images.iter().map(|img| entry_of(img, &m.made)).collect();
    i.entries.sort_by(|a, b| a.id.cmp(&b.id));
    i
}

/// The size and SHA-256 of `bytes`.
fn blob(bytes: &[u8]) -> Blob {
    Blob {
        size: bytes.len() as u64,
        sha256: ngfxe_digest::sha256_hex(bytes).to_string(),
    }
}

/// A medium's gzip member `gz` as a file named `url`.
fn member(url: String, gz: &[u8]) -> Remote {
    let Blob { size, sha256 } = blob(gz);
    Remote {
        url,
        encoding: Some(GZIP.to_owned()),
        size,
        sha256,
        mirrors: Vec::new(),
    }
}

/// Names the translator's profile `profile` in `img`, checked as a reader checks it; returns its gzip member
/// (`<id>.xlp.gz`).
///
/// # Errors
/// It is not one an entry may name ([`Profile::check`]).
pub fn add_profile(img: &mut Image, profile: &[u8]) -> Result<Vec<u8>, String> {
    let gz = gzip::gzip(profile);
    let p = Profile {
        image: blob(profile),
        file: member(profile_name(&img.id), &gz),
    };
    p.check().map_err(|why| format!("{}: {why}", img.id))?;
    verify::open_profile(&p, &gz).map_err(|e| format!("{}: {e}", img.id))?;
    img.profile = Some(p);
    Ok(gz)
}

/// The entry and gzip members (its die's, then its other media's in their order) of a die laid by a procedure with a
/// pair of its own, made and checked as [`entry`] makes one's: each member reads back as its medium, and the stamp
/// names them all. A profile is [`add_profile`]'s to name.
///
/// # Errors
/// The facts do not make a valid entry, it names no lay, or a member or the stamp does not check.
pub fn entry_media(f: &Facts, die: &[u8], others: Others<'_>, stamp: &[u8]) -> Result<(Image, Vec<Vec<u8>>), String> {
    let (mut img, gz) = made(f, die, Some(stamp));
    let mut members = vec![gz];
    for (name, bytes) in others.media {
        let gz = gzip::gzip(bytes);
        let ext = manifest::medium_ext(name).ok_or_else(|| format!("{}: `{name}` is no medium's file", img.id))?;
        img.media.push(Medium {
            name: name.clone(),
            image: blob(bytes),
            file: member(medium_file_name(&img.id, ext), &gz),
        });
        members.push(gz);
    }
    others.procedure.clone_into(&mut img.procedure);
    if !img.of_own_lay() {
        return Err(format!("{}: a die of no lay of its own", img.id));
    }
    checked(&img, &members, Some(stamp))?;
    Ok((img, members))
}

/// A die's entry and gzip member, made from its facts and checked before anything names them: the member reads back
/// as the die, and the stamp describes it. The entry names its files as a published folder does (`<id>.nor.gz`,
/// `<id>.stamp.json`).
///
/// # Errors
/// The facts do not make a valid entry, or the member or the stamp does not check.
pub fn entry(f: &Facts, die: &[u8], stamp: Option<&[u8]>) -> Result<(Image, Vec<u8>), String> {
    let (img, gz) = made(f, die, stamp);
    checked(&img, std::slice::from_ref(&gz), stamp)?;
    Ok((img, gz))
}

/// Checks an entry as it was made: its fields, each member against its medium, its stamp.
fn checked(img: &Image, members: &[Vec<u8>], stamp: Option<&[u8]>) -> Result<(), String> {
    let id = &img.id;
    img.check().map_err(|why| format!("{id}: {why}"))?;
    if let Some((die, others)) = members.split_first() {
        verify::open_image(img, die).map_err(|e| format!("{id}: {e}"))?;
        for (m, gz) in img.media.iter().zip(others) {
            verify::open_medium(m, gz).map_err(|e| format!("{id}: {e}"))?;
        }
    }
    if let Some(s) = stamp {
        verify::check_stamp(img, s).map_err(|e| format!("{id}: {e}"))?;
    }
    Ok(())
}

/// A die's entry, its die the only medium, and the die's gzip member.
fn made(f: &Facts, die: &[u8], stamp: Option<&[u8]>) -> (Image, Vec<u8>) {
    let id = image_id(&f.build, f.factory, f.machine_behaviour);
    let gz = gzip::gzip(die);
    let img = Image {
        id: id.clone(),
        build: f.build.clone(),
        product: f.product.clone(),
        model: f.model.clone(),
        firmware: f.firmware.clone(),
        firmware_date: f.firmware_date.clone(),
        board: f.board.clone(),
        board_title: f.board_title.clone(),
        hwid: f.hwid.clone(),
        factory: f.factory,
        machine_behaviour: f.machine_behaviour,
        made: f.made.clone(),
        image: blob(die),
        file: member(file_name(&id), &gz),
        stamp: stamp.map(|s| Remote {
            url: stamp_name(&id),
            encoding: None,
            size: s.len() as u64,
            sha256: ngfxe_digest::sha256_hex(s).to_string(),
            mirrors: Vec::new(),
        }),
        notes: String::new(),
        media: Vec::new(),
        procedure: String::new(),
        profile: None,
    };
    (img, gz)
}

/// Why an old entry's files are not in the folder as the manifest describes them (missing, or another size), or
/// `None`. Files at absolute URLs are kept unchecked.
fn missing(dir: &Path, img: &Image) -> Option<String> {
    let mut files = vec![("file", &img.file)];
    if let Some(s) = &img.stamp {
        files.push(("stamp", s));
    }
    files
        .into_iter()
        .filter(|(_, r)| !manifest::is_http(&r.url))
        .find_map(|(what, r)| not_there(dir, what, &r.url, r.size))
}

/// Why the file `url` (`what` it is) is not in the folder with `size` bytes, or `None`.
fn not_there(dir: &Path, what: &str, url: &str, size: u64) -> Option<String> {
    match std::fs::metadata(ngfxe_host::files::under(dir, url)) {
        Ok(m) if m.len() == size => None,
        Ok(m) => Some(format!("its {what} {url} is {} bytes, not {size}", m.len())),
        Err(_) => Some(format!("its {what} {url} is not in the folder")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_images::listing::{self, Reads};
    use ngfxe_images::net::Client;
    use ngfxe_images::offer::{Lay, Local, This};
    use ngfxe_images::source::Source;
    use ngfxe_images::store::{self, DieCache};
    use ngfxe_testkit::scratch::TempDir;

    fn producer() -> Producer {
        Producer {
            name: "ngfxe".to_owned(),
            version: "0.1.0".to_owned(),
        }
    }

    fn facts(build: &str) -> Facts {
        Facts {
            build: build.to_owned(),
            product: "AB-12".to_owned(),
            model: "Test Phone".to_owned(),
            firmware: "01.00".to_owned(),
            firmware_date: String::new(),
            board: "ab12-0100".to_owned(),
            board_title: String::new(),
            hwid: None,
            factory: 3,
            machine_behaviour: 2,
            made: "2026-11-04T09:00:00Z".to_owned(),
        }
    }

    /// The stamp of `f`'s die with a NAND beside it, or of one medium.
    fn stamp(f: &Facts, die: &[u8], nand: Option<&[u8]>) -> Vec<u8> {
        let of = |b: &[u8]| serde_json::json!({"size": b.len(), "sha256": blob(b).sha256});
        let mut v = serde_json::json!({
            "schema": verify::STAMP_SCHEMA, "build": f.build,
            "key": {"factory": f.factory, "machine": f.machine_behaviour}, "die": {"image": of(die)},
        });
        if let Some(n) = nand {
            v["die"]["media"] = serde_json::json!([{"slot": "soc.nand", "image": of(n)}]);
        }
        serde_json::to_vec(&v).unwrap()
    }

    const DIE: [u8; 5000] = [3; 5000];
    const NAND: [u8; 3000] = [5; 3000];

    fn open(dir: &Path) -> (Publisher, Vec<String>) {
        Publisher::open(dir, "2026-11-04T09:00:00Z", producer()).unwrap()
    }

    fn add_two(p: &mut Publisher, build: &str) -> Image {
        let f = facts(build);
        let media = [("final.nand".to_owned(), NAND.to_vec())];
        let others = Others {
            procedure: "test-lay",
            media: &media,
            profile: None,
        };
        p.add_media(&f, &DIE, others, &stamp(&f, &DIE, Some(&NAND))).unwrap()
    }

    /// An image of one medium of a lay of its own, with `profile` or without.
    fn add_one(p: &mut Publisher, build: &str, profile: Option<&[u8]>) -> Image {
        let f = facts(build);
        let others = Others {
            procedure: "test-lay",
            media: &[],
            profile,
        };
        p.add_media(&f, &DIE, others, &stamp(&f, &DIE, None)).unwrap()
    }

    /// A profile goes with its image as a file of its own: the image's other files, its stamp and its entry's other
    /// fields are what they are without it. Published again without one, the file goes; a file that is gone or cut costs
    /// the image nothing but the profile, with a note; an empty profile is refused.
    #[test]
    fn a_profile_goes_with_its_image() {
        let scratch = TempDir::new("publish-profile").expect("a scratch directory");
        let (with, without) = (scratch.path().join("a/r"), scratch.path().join("b/r"));
        let list = [7u8; 300];
        let publish = |dir: &Path, profile: Option<&[u8]>| {
            let (mut p, notes) = open(dir);
            assert!(notes.is_empty(), "{notes:?}");
            let img = add_one(&mut p, "ab12-0200", profile);
            p.finish().unwrap();
            img
        };
        let (mut a, b) = (publish(&with, Some(&list)), publish(&without, None));
        let gz = std::fs::read(with.join("ab12-0200-r3-m2.xlp.gz")).unwrap();
        let p = a.profile.take().expect("its profile");
        assert_eq!(verify::open_profile(&p, &gz).unwrap(), list);
        assert_eq!(a, b, "the image without it");
        for n in ["ab12-0200-r3-m2.nor.gz", "ab12-0200-r3-m2.stamp.json", "manifest.json"] {
            assert_eq!(
                std::fs::read(with.join(n)).unwrap(),
                std::fs::read(without.join(n)).unwrap(),
                "{n}"
            );
        }
        let held = |dir: &Path| {
            let (mut entries, notes) = media_in(dir);
            let files = entries.remove(0).files;
            (files.iter().filter(|f| f.optional).count(), notes)
        };
        assert_eq!((held(&with), held(&without)), ((1, vec![]), (0, vec![])));
        // cut, then gone: the image stays
        for (cut, why) in [(true, "is 9 bytes, not"), (false, "is not in the folder")] {
            let file = with.join("ab12-0200-r3-m2.xlp.gz");
            if cut {
                write_atomic(&file, &gz[..9]).unwrap();
            } else {
                std::fs::remove_file(&file).unwrap();
            }
            let (left, notes) = held(&with);
            assert_eq!((left, notes.len()), (0, 1));
            assert!(
                notes[0].starts_with("ab12-0200-r3-m2 goes without one file: its profile") && notes[0].contains(why),
                "{notes:?}"
            );
        }
        // published again: with one, then without
        let (mut p, _) = open(&with);
        assert_eq!(p.held(), 1);
        add_one(&mut p, "ab12-0200", Some(&list));
        p.finish().unwrap();
        assert_eq!(std::fs::read(with.join("ab12-0200-r3-m2.xlp.gz")).unwrap(), gz);
        publish(&with, None);
        assert_eq!(names(&with), names(&without));
        let mut img = b;
        assert!(add_profile(&mut img, &[]).is_err() && img.profile.is_none());
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    /// An image of two media published beside one of one medium: the other's files, the manifest and its entry stay
    /// byte for byte what they are alone; the index gains the part and nothing else. A reader without the lay sees the
    /// folder as it was; one with it installs both media. Published again without it, the part's image stays; a part
    /// whose image is gone goes too.
    #[test]
    fn an_image_of_two_media_is_published_beside_the_others() {
        let scratch = TempDir::new("publish-two").expect("a scratch directory");
        let (alone, both) = (scratch.path().join("a/r"), scratch.path().join("b/r"));
        let one = facts("ab12-0100");
        for (dir, two) in [(&alone, false), (&both, true)] {
            let (mut p, _) = open(dir);
            p.add(&one, &DIE, Some(&stamp(&one, &DIE, None))).unwrap();
            if two {
                add_two(&mut p, "ab12-0200");
            }
            assert_eq!(p.held(), 1 + usize::from(two));
            p.finish().unwrap();
        }
        for n in names(&alone).iter().filter(|n| *n != ngfxe_registry::INDEX_NAME) {
            assert_eq!(
                std::fs::read(alone.join(n)).unwrap(),
                std::fs::read(both.join(n)).unwrap(),
                "{n}"
            );
        }
        let (a, mut b) = (index_in(&alone).unwrap(), index_in(&both).unwrap());
        assert!(
            a.parts.is_empty()
                && !std::fs::read_to_string(alone.join("registry.json"))
                    .unwrap()
                    .contains("parts")
        );
        let part = b.parts.remove(0);
        assert_eq!(b.to_json(), a.to_json(), "the index without its part");
        assert_eq!(
            (part.kinds.as_slice(), part.count),
            (&[KIND_MEDIA.to_owned()][..], Some(1))
        );
        assert_eq!(
            names(&both),
            [
                "ab12-0100-r3-m2.nor.gz",
                "ab12-0100-r3-m2.stamp.json",
                "ab12-0200-r3-m2.nand.gz",
                "ab12-0200-r3-m2.nor.gz",
                "ab12-0200-r3-m2.stamp.json",
                "manifest.json",
                part.url.as_str(),
                "registry.json",
            ]
        );
        // read back: without the lay, then with it
        let source = Source::parse(&both.display().to_string()).unwrap();
        let client = Client::new();
        let plain = store::fetch_listing(&client, &source, Reads::ONE).unwrap().listing;
        assert_eq!((plain.manifest.images.len(), plain.skipped.len()), (1, 0));
        let lays = [Lay {
            procedure: "test-lay".to_owned(),
            by: This {
                factory: 3,
                machine_behaviour: 2,
            },
        }];
        let reads = Reads {
            lays: &lays,
            ..Reads::ONE
        };
        let all = store::fetch_listing(&client, &source, reads).unwrap().listing;
        // the same over HTTP, where the part's own size is the most that is read of it
        let addr = ngfxe_testkit::http::serve_folder(&both, "/images/");
        let http = Source::parse(&format!("http://{addr}/images/")).unwrap();
        assert_eq!(store::fetch_listing(&client, &http, reads).unwrap().listing, all);
        assert!(all.skipped.is_empty());
        let img = all.manifest.find("ab12-0200-r3-m2").unwrap().clone();
        let cache = DieCache::new(scratch.path().join("dies"));
        store::fetch(&client, &source, &cache, &img, false, &mut |_| {}, &false.into()).unwrap();
        assert_eq!(cache.local_exact(&img), Local::Here);
        // again, with nothing new: the part is kept, its file the same
        let (p, notes) = open(&both);
        assert_eq!((p.held(), notes.len()), (2, 0));
        p.finish().unwrap();
        assert_eq!(index_in(&both).unwrap().parts, std::slice::from_ref(&part));
        // a second one: a new part, the old one's file gone
        let (mut p, _) = open(&both);
        add_two(&mut p, "ab12-0300");
        p.finish().unwrap();
        let now = index_in(&both).unwrap().parts.remove(0);
        assert!(now.url != part.url && both.join(&now.url).exists() && !both.join(&part.url).exists());
        assert_eq!(now.count, Some(2));
        // both images' NANDs gone: dropped with a note each, and the part with them
        for b in ["ab12-0200", "ab12-0300"] {
            std::fs::remove_file(both.join(format!("{b}-r3-m2.nand.gz"))).unwrap();
        }
        let (p, notes) = open(&both);
        assert_eq!(p.held(), 1);
        assert_eq!(
            notes,
            [
                "dropped ab12-0200-r3-m2: its medium ab12-0200-r3-m2.nand.gz is not in the folder",
                "dropped ab12-0300-r3-m2: its medium ab12-0300-r3-m2.nand.gz is not in the folder",
            ]
        );
        p.finish().unwrap();
        assert!(index_in(&both).unwrap().parts.is_empty() && !both.join(&now.url).exists());
    }

    #[test]
    fn the_store_names_each_medium_by_its_own_hash() {
        let tmp = TempDir::new("index-media").unwrap();
        let (mut p, _) = open(tmp.path());
        let img = add_two(&mut p, "ab12-0200");
        let indexed = crate::objects::indexed(&img);
        let nand = &img.media[0].file;
        assert_eq!(indexed.media[0].file.url, format!("files/{}.nand.gz", nand.sha256));
        assert_ne!(indexed.media[0].file.url, indexed.file.url);
        assert_eq!(indexed.content(), img.content());
    }

    /// A profile's file is named by its own hash, in an entry beside its image's, which is the one it would have
    /// without it.
    #[test]
    fn the_store_names_a_profile_beside_its_image() {
        use crate::objects::{indexed, indexed_profile, profile_index_key};
        let tmp = TempDir::new("index-profile").unwrap();
        let (mut p, _) = open(tmp.path());
        let bare = add_one(&mut p, "ab12-0200", None);
        let img = add_one(&mut p, "ab12-0200", Some(&[7; 300]));
        assert_eq!(indexed(&img), indexed(&bare));
        let profile = img.profile.as_ref().expect("its profile");
        let entry = indexed_profile(profile);
        assert_eq!(entry.file.url, format!("files/{}.xlp.gz", profile.file.sha256));
        assert_eq!(entry.image, profile.image);
        assert_eq!(profile_index_key(&img.id), "ab12-0200-r3-m2.profile.json");
    }

    /// Staged with its profile, an image goes up with it before the listing, which names it. The links are made before
    /// anyone knows whether there is one: a profile's may be left over, no other file's.
    #[test]
    fn staging_takes_a_profile_along_and_can_do_without() {
        use crate::objects::{self, Folder, Links};
        let lays = [Lay {
            procedure: "test-lay".to_owned(),
            by: This {
                factory: 3,
                machine_behaviour: 2,
            },
        }];
        let reads = Reads {
            lays: &lays,
            ..Reads::ONE
        };
        let links = |names: &[&str]| Links {
            schema: objects::LINKS_SCHEMA.into(),
            method: "PUT".into(),
            until: String::new(),
            // no file goes anywhere: the first link that is used ends the upload
            links: names
                .iter()
                .map(|n| ((*n).to_owned(), "not-a-link".to_owned()))
                .collect(),
        };
        let all = [
            "ab12-0200-r3-m2.nor.gz",
            "ab12-0200-r3-m2.stamp.json",
            "ab12-0200-r3-m2.xlp.gz",
            "manifest.json",
        ];
        for profile in [Some(&[7u8; 300][..]), None] {
            let tmp = TempDir::new("staging-profile").unwrap();
            let dir = tmp.path();
            let (mut p, _) = open(dir);
            let img = add_one(&mut p, "ab12-0200", profile);
            p.finish().unwrap();
            let (body, names) = objects::stage::plan(dir, reads).unwrap();
            let want: Vec<_> = all.iter().filter(|n| profile.is_some() || **n != all[2]).collect();
            assert_eq!(names.iter().collect::<Vec<_>>(), want);
            assert_eq!(
                listing::read(&body, reads).unwrap().manifest.images,
                std::slice::from_ref(&img)
            );
            let folder = Folder::Dir(dir.to_owned());
            assert_eq!(objects::load_profile(&folder, &img).unwrap().as_deref(), profile);
            let refused = |names: &[&str]| objects::upload_with(dir, &links(names), reads).unwrap_err();
            assert!(
                refused(&all).starts_with(all[0]),
                "every link in place: the first file is sent"
            );
            assert!(refused(&[&all[..], &["other.nor.gz"]].concat()).contains("a link for other.nor.gz"));
            let without = refused(&[all[0], all[1], all[3]]);
            assert_eq!(
                without.contains("no link for ab12-0200-r3-m2.xlp.gz"),
                profile.is_some(),
                "{without}"
            );
        }
    }

    #[test]
    fn staging_keeps_the_complete_set_and_leaves_single_images_alone() {
        use crate::objects::{self, Folder, Links};
        let tmp = TempDir::new("staging-media").unwrap();
        let dir = tmp.path();
        let folder = Folder::Dir(dir.to_owned());
        let (mut p, _) = open(dir);
        let one = facts("ab12-0300");
        let first = p.add(&one, &DIE, Some(&stamp(&one, &DIE, None))).unwrap();
        p.finish().unwrap();
        let manifest = std::fs::read(dir.join("manifest.json")).unwrap();
        let (plain, names) = objects::stage::plan(dir, Reads::ONE).unwrap();
        assert_eq!(plain, manifest);
        assert_eq!(names.len(), 3);
        let (mut p, _) = open(dir);
        let second = add_two(&mut p, "ab12-0200");
        p.finish().unwrap();
        assert_eq!(std::fs::read(dir.join("manifest.json")).unwrap(), manifest);
        assert!(objects::staged(&folder).is_err());
        let lays = [Lay {
            procedure: second.procedure.clone(),
            by: This {
                factory: 3,
                machine_behaviour: 2,
            },
        }];
        let reads = Reads {
            lays: &lays,
            ..Reads::ONE
        };
        let (body, names) = objects::stage::plan(dir, reads).unwrap();
        assert_eq!(names.last().unwrap(), "manifest.json");
        assert_eq!(names.len(), 6);
        assert!(names.contains(&second.media[0].file.url));
        let mut links = Links {
            schema: objects::LINKS_SCHEMA.into(),
            method: "PUT".into(),
            until: String::new(),
            links: Default::default(),
        };
        for n in &names {
            if n != &second.media[0].file.url {
                links.links.insert(n.clone(), String::new());
            }
        }
        assert!(
            objects::upload_with(dir, &links, reads)
                .unwrap_err()
                .contains("no link for")
        );
        let staged = listing::read(&body, reads).unwrap();
        assert!(staged.skipped.is_empty());
        assert_eq!(staged.manifest.images, [second.clone(), first]);
        assert!(Manifest::read(&body).is_err());
        assert_eq!(
            objects::staged_with(&folder, reads).unwrap().find(&second.id),
            Some(&second)
        );
        let medium = dir.join(&second.media[0].file.url);
        let mut bytes = std::fs::read(&medium).unwrap();
        bytes[0] ^= 1;
        ngfxe_host::files::write_atomic(&medium, &ngfxe_host::files::process_tmp(&medium), &bytes).unwrap();
        assert!(objects::load_media(&folder, &second).is_err());
        std::fs::remove_file(&medium).unwrap();
        assert!(objects::staged_with(&folder, reads).is_err());
    }

    /// One byte changed anywhere below a signed index is refused: the signature covers the index, the index the part,
    /// the part each member.
    #[test]
    fn a_signature_covers_every_medium() {
        let scratch = TempDir::new("publish-signed").expect("a scratch directory");
        let dir = scratch.path().join("r");
        let (mut p, _) = open(&dir);
        let img = add_two(&mut p, "ab12-0200");
        p.finish().unwrap();
        let seed = ngfxe_signing::Seed::from_bytes([9; 32]);
        let mut index = index_in(&dir).unwrap();
        index.signing = Some(ngfxe_registry::Signing {
            scheme: "ed25519".to_owned(),
            key: seed.public().hex(),
        });
        let (index_at, text) = (dir.join("registry.json"), index.to_json());
        write_atomic(&index_at, text.as_bytes()).unwrap();
        write_atomic(
            &dir.join("registry.json.sig"),
            seed.sign(text.as_bytes()).to_json().as_bytes(),
        )
        .unwrap();
        let lays = [Lay {
            procedure: "test-lay".to_owned(),
            by: This {
                factory: 3,
                machine_behaviour: 2,
            },
        }];
        let reads = Reads {
            lays: &lays,
            ..Reads::ONE
        };
        let client = Client::new();
        let source = Source::parse(&dir.display().to_string()).unwrap();
        // what a reader that trusts the key makes of the folder: how many of the image it installs, or why not
        let mut tried = 0;
        let mut take = || -> Result<(), String> {
            let got = store::fetch_listing(&client, &source, reads).map_err(|e| e.to_string())?;
            store::check_signature(&client, &got, Some(&[seed.public()]), None)?;
            let listed = got.listing.manifest.find(&img.id).cloned();
            let listed = listed.ok_or_else(|| got.listing.skipped.join("; "))?;
            tried += 1;
            let cache = DieCache::new(scratch.path().join(format!("dies-{tried}")));
            store::fetch(&client, &source, &cache, &listed, false, &mut |_| {}, &false.into())
                .map(drop)
                .map_err(|e| e.to_string())
        };
        assert_eq!(take(), Ok(()));
        for (file, at, words) in [
            (
                img.media[0].file.url.clone(),
                15,
                "the other medium's file's SHA-256 is",
            ),
            (img.file.url.clone(), 15, "the image file's SHA-256 is"),
            (index.parts[0].url.clone(), 60, "its SHA-256 is not the index's"),
            // a digit of its sequence: still an index, and not the one signed
            (
                "registry.json".to_owned(),
                text.find("sequence").unwrap() + 12,
                "the index's signature",
            ),
        ] {
            let p = dir.join(&file);
            let good = std::fs::read(&p).unwrap();
            let mut bad = good.clone();
            bad[at] ^= 1;
            write_atomic(&p, &bad).unwrap();
            let e = take().unwrap_err();
            assert!(e.contains(words), "{file}: {e}");
            write_atomic(&p, &good).unwrap();
        }
        assert_eq!(take(), Ok(()), "as it was");
    }

    /// A stamp that names another NAND, or a name that is no medium's, makes no entry.
    #[test]
    fn media_the_stamp_does_not_name_are_not_published() {
        let f = facts("ab12-0200");
        let made = |name: &str, stamped: &[u8]| {
            let media = [(name.to_owned(), NAND.to_vec())];
            let others = Others {
                procedure: "test-lay",
                media: &media,
                profile: None,
            };
            entry_media(&f, &DIE, others, &stamp(&f, &DIE, Some(stamped))).map(|(i, m)| (i.media.len(), m.len()))
        };
        assert_eq!(made("final.nand", &NAND), Ok((1, 2)));
        assert!(
            made("final.nand", &[6; 3000])
                .unwrap_err()
                .contains("list of other media")
        );
        assert!(made("final.nor", &NAND).unwrap_err().contains("no medium's file"));
        // a die of one medium of that lay: its entry with the lay, its one member
        let none = Others {
            procedure: "test-lay",
            media: &[],
            profile: None,
        };
        let (own, members) = entry_media(&f, &DIE, none, &stamp(&f, &DIE, None)).unwrap();
        assert_eq!(
            (own.procedure.as_str(), own.media.len(), members.len()),
            ("test-lay", 0, 1)
        );
        let no_lay = Others {
            procedure: "",
            media: &[],
            profile: None,
        };
        assert!(
            entry_media(&f, &DIE, no_lay, &stamp(&f, &DIE, None))
                .unwrap_err()
                .contains("no lay of its own")
        );
    }

    #[test]
    fn a_time_is_its_seconds_since_1970() {
        assert_eq!(unix_of("1970-01-01T00:00:00Z"), 0);
        assert_eq!(unix_of("2000-03-01T00:00:00Z"), 951_868_800);
        assert_eq!(unix_of("2026-11-04T09:00:00Z"), 1_793_782_800);
        assert_eq!(unix_of("not a time"), 0);
    }

    #[test]
    fn a_folders_index_lists_its_images_and_grows_its_sequence() {
        let example = include_str!("../../../../../../schemas/examples/registry.json");
        let l = listing::read(example.as_bytes(), Reads::ONE).unwrap();
        let mut m = l.manifest.clone();
        m.made = "2026-11-04T09:00:00Z".to_owned();
        let dir = Path::new("no-such-folder-of-images");
        let i = index_of(dir, &m, None);
        assert_eq!(i.name, "no-such-folder-of-images");
        assert_eq!(i.sequence, 1_793_782_800);
        assert!(i.signing.is_none());
        let back = listing::read(i.to_json().as_bytes(), Reads::ONE).unwrap();
        assert!(back.skipped.is_empty());
        assert_eq!(back.manifest.images, m.images);
    }
}
