// SPDX-License-Identifier: MPL-2.0

//! A folder ready to upload as it is to a static server or an object store: per image its gzip member (`<id>.nor.gz`)
//! and factory stamp (`<id>.stamp.json`), `manifest.json` naming them relative to itself, and the same images as an
//! unsigned registry index, `registry.json` (`ngfxe.registry/1`, each a `flash-image/1` entry). An index already there
//! keeps its own fields (name, publisher, terms, takedown); a new one is named after the folder. Its `sequence` grows
//! with each publication: the time in seconds, past the last one.
//!
//! A manifest already in the folder keeps its entries (an image published again replaces its entry, by id), except
//! those whose files are missing or of another size: these are dropped with a note. Each file is written whole
//! through a rename, the manifest and the index last, so a folder being served never lists a file that is not there.
//! A folder inside a git work tree is refused: images never go into git.

use std::path::{Path, PathBuf};

use ngfxe_host::files::inside_git_tree;

use ngfxe_images::manifest::{self, Blob, GZIP, Image, Manifest, Producer, Remote, file_name, image_id, stamp_name};
use ngfxe_images::store::write_atomic;
use ngfxe_images::{gzip, verify};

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

/// A folder being published into.
#[derive(Debug)]
pub struct Publisher {
    dir: PathBuf,
    manifest: Manifest,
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
        Ok((
            Publisher {
                dir: dir.to_path_buf(),
                manifest: m,
            },
            notes,
        ))
    }

    /// The folder.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The manifest as it stands.
    #[must_use]
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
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

    /// Writes the manifest, then the registry index, each whole through a rename, and returns the manifest.
    ///
    /// # Errors
    /// The manifest does not check, or a file cannot be written.
    pub fn finish(self) -> Result<Manifest, String> {
        self.manifest.check().map_err(|e| e.to_string())?;
        write_atomic(
            &self.dir.join(manifest::MANIFEST_NAME),
            self.manifest.to_json().as_bytes(),
        )?;
        let index = index_of(&self.dir, &self.manifest);
        write_atomic(&self.dir.join(ngfxe_registry::INDEX_NAME), index.to_json().as_bytes())?;
        Ok(self.manifest)
    }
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

/// The folder's registry index for `m`.
fn index_of(dir: &Path, m: &Manifest) -> ngfxe_registry::Index {
    let old = std::fs::read(dir.join(ngfxe_registry::INDEX_NAME))
        .ok()
        .and_then(|b| ngfxe_registry::Index::read(&b).ok())
        .map(|r| r.index);
    let named = dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| ngfxe_registry::is_short(n, ngfxe_registry::SHORT_MAX))
        .unwrap_or("Flash images");
    let sequence = unix_of(&m.made).max(old.as_ref().map_or(0, |o| o.sequence + 1)).max(1);
    let mut i = old.unwrap_or_else(|| ngfxe_registry::Index::new(named, &m.made, sequence));
    m.made.clone_into(&mut i.updated);
    i.sequence = sequence;
    i.signing = None; // nothing here signs it, and an old signature would not match
    i.parts.clear();
    i.producer = Some(m.producer.clone());
    i.entries = m
        .images
        .iter()
        .map(|img| ngfxe_images::listing::entry_of(img, &m.made))
        .collect();
    i.entries.sort_by(|a, b| a.id.cmp(&b.id));
    i
}

/// A die's entry and gzip member, made from its facts and checked before anything names them: the member reads back
/// as the die, and the stamp describes it. The entry names its files as a published folder does (`<id>.nor.gz`,
/// `<id>.stamp.json`).
///
/// # Errors
/// The facts do not make a valid entry, or the member or the stamp does not check.
pub fn entry(f: &Facts, die: &[u8], stamp: Option<&[u8]>) -> Result<(Image, Vec<u8>), String> {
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
        image: Blob {
            size: die.len() as u64,
            sha256: ngfxe_digest::sha256_hex(die).to_string(),
        },
        file: Remote {
            url: file_name(&id),
            encoding: Some(GZIP.to_owned()),
            size: gz.len() as u64,
            sha256: ngfxe_digest::sha256_hex(&gz).to_string(),
            mirrors: Vec::new(),
        },
        stamp: stamp.map(|s| Remote {
            url: stamp_name(&id),
            encoding: None,
            size: s.len() as u64,
            sha256: ngfxe_digest::sha256_hex(s).to_string(),
            mirrors: Vec::new(),
        }),
        notes: String::new(),
    };
    img.check().map_err(|why| format!("{id}: {why}"))?;
    verify::open_image(&img, &gz).map_err(|e| format!("{id}: {e}"))?;
    if let Some(s) = stamp {
        verify::check_stamp(&img, s).map_err(|e| format!("{id}: {e}"))?;
    }
    Ok((img, gz))
}

/// Why an old entry's files are not in the folder as the manifest describes them (missing, or another size), or
/// `None`. Files at absolute URLs are kept unchecked.
fn missing(dir: &Path, img: &Image) -> Option<String> {
    let mut files = vec![("file", &img.file)];
    if let Some(s) = &img.stamp {
        files.push(("stamp", s));
    }
    for (what, r) in files {
        if manifest::is_http(&r.url) {
            continue;
        }
        let p = ngfxe_host::files::under(dir, &r.url);
        match std::fs::metadata(&p) {
            Ok(m) if m.len() == r.size => {}
            Ok(m) => return Some(format!("its {what} {} is {} bytes, not {}", r.url, m.len(), r.size)),
            Err(_) => return Some(format!("its {what} {} is not in the folder", r.url)),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let l = ngfxe_images::listing::read(example.as_bytes(), ngfxe_images::listing::VERSION).unwrap();
        let mut m = l.manifest.clone();
        m.made = "2026-11-04T09:00:00Z".to_owned();
        let dir = Path::new("no-such-folder-of-images");
        let i = index_of(dir, &m);
        assert_eq!(i.name, "no-such-folder-of-images");
        assert_eq!(i.sequence, 1_793_782_800);
        assert!(i.signing.is_none());
        let back = ngfxe_images::listing::read(i.to_json().as_bytes(), ngfxe_images::listing::VERSION).unwrap();
        assert!(back.skipped.is_empty());
        assert_eq!(back.manifest.images, m.images);
    }
}
