// SPDX-License-Identifier: MPL-2.0

//! The manifest, `ngfxe.images/1` (`docs/formats/images-manifest.md`): the dies a published folder offers. Each entry
//! holds the facts a frontend shows (product, model name, firmware, board and HWID), the facts that decide whether it
//! fits this ngfxe (factory revision, machine behaviour), and the sizes and SHA-256s every download is checked
//! against. It holds no firmware byte.
//!
//! [`Manifest::read`] refuses a document without `schema`, of another family, or of another major version (before its
//! fields are read), and any entry that breaks the format ([`Image::check`]). It ignores fields it does not know, so a
//! later minor addition reads.
//!
//! [`Manifest::to_json`] is deterministic: entries sorted by id, pretty-printed, a trailing newline.
//!
//! An image may be a die laid by a procedure with a pair of its own ([`Image::procedure`], [`Image::of_own_lay`]), and
//! such a die may have more than one medium ([`Image::media`]: a NAND beside its NOR). Such an image comes from a
//! registry's index alone (`flash-image/2`, [`crate::listing`]): `ngfxe.images/1` has no place for its lay or a second
//! medium, and a reader of it would judge the die by another pair or install it without its NAND, so
//! [`Manifest::to_json`] never writes one.

use std::fmt;

use serde::{Deserialize, Serialize};

pub use ngfxe_registry::{Blob, Producer, is_http, is_safe_name, is_sha256};
use ngfxe_registry::{SHORT_MAX, is_short};

mod read;

/// The schema id this version writes and reads.
pub const SCHEMA: &str = "ngfxe.images/1";
/// The schema family: the part before the major version.
pub const FAMILY: &str = "ngfxe.images/";
/// The major version read.
pub const MAJOR: u32 = 1;
/// The manifest's file name in a published folder.
pub const MANIFEST_NAME: &str = "manifest.json";
/// The encoding of an image's file.
pub const GZIP: &str = "gzip";
/// The largest die (the machine stages at most 64 MiB).
pub const IMAGE_MAX: u64 = 64 << 20;
/// The largest image file: a die's gzip member, stored blocks at worst (5 bytes per 64 KiB) and the member's own 18.
pub const FILE_MAX: u64 = IMAGE_MAX + (IMAGE_MAX >> 13) + 4096;
/// The largest factory stamp.
pub const STAMP_MAX: u64 = 1 << 20;
/// The largest manifest read.
pub const MANIFEST_MAX: u64 = 16 << 20;
/// The largest translator profile that comes with a die, unpacked.
pub const PROFILE_MAX: u64 = 8 << 20;
/// The end of a profile's file name in a published folder ([`profile_name`]).
pub const PROFILE_EXT: &str = ".xlp.gz";
/// The most other media of an image.
pub const MEDIA_MAX: usize = 3;
/// The longest text field.
const TEXT_MAX: usize = 200;
/// The longest notes on an entry, in characters.
pub const NOTES_MAX: usize = 500;

/// A file on the server: where it is, how it is encoded, and its size and SHA-256 as it comes down.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remote {
    /// A relative path (`rh20-0408-r3-m2.nor.gz`) resolved against the manifest's location, or an `http(s)://` URL.
    pub url: String,
    /// `gzip` for an image's file; absent for a file served as it is (the stamp).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    /// Its size in bytes, as it comes down.
    pub size: u64,
    /// Its SHA-256, as it comes down.
    pub sha256: String,
    /// Other places with the same bytes, tried in order after `url` (from a registry index; a manifest names one
    /// place).
    #[serde(skip)]
    pub mirrors: Vec<String>,
}

/// One of an image's other media: the file beside its die, its bytes and where they come from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Medium {
    /// Its file beside the die in the cache: the die's stem and the medium's own name (`final.nand`, [`medium_ext`]).
    pub name: String,
    /// Its size and SHA-256.
    pub image: Blob,
    /// Its file on the server: a gzip member.
    pub file: Remote,
}

impl Medium {
    /// Its own name (`nand`): its file's extension.
    #[must_use]
    pub fn ext(&self) -> &str {
        medium_ext(&self.name).unwrap_or_default()
    }
}

/// The translator's profile that may come with a die ([`Image::profile`]): where a phone's first session finds the
/// blocks of code it will need. It decides nothing but speed, so a reader that cannot have it goes on without it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// Its size and SHA-256.
    pub image: Blob,
    /// Its file on the server: a gzip member.
    pub file: Remote,
}

impl Profile {
    /// Checks its fields against the format.
    ///
    /// # Errors
    /// Why it does not check.
    pub fn check(&self) -> Result<(), String> {
        if self.image.size > PROFILE_MAX {
            return Err(format!(
                "profile.image.size {} is not 1 to {PROFILE_MAX} bytes",
                self.image.size
            ));
        }
        check_member("profile.", &self.image, &self.file)
    }
}

/// One published die and its facts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    /// Its id, stable for a build, a factory revision and a machine behaviour: `<build>-r<N>-m<M>` ([`image_id`]).
    pub id: String,
    /// The factory's build: the die cache's folder (`<build>/r<N>/final.nor`).
    pub build: String,
    /// The type designator the image's identity block carries.
    pub product: String,
    /// The product's marketing name, from the catalogue.
    pub model: String,
    /// The MCU SW version the identity block carries.
    pub firmware: String,
    /// The identity block's date, when it has one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub firmware_date: String,
    /// The hardware revision: the board the machine resolves the image to.
    pub board: String,
    /// The board's title, from the catalogue.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub board_title: String,
    /// The board's HWID (`first` or `first..last`), from the catalogue; `null` where the service documents name none.
    pub hwid: Option<String>,
    /// The factory's revision (the cache's `r<N>`).
    pub factory: u32,
    /// The machine-behaviour version the die was made by (`MACHINE_BEHAVIOUR`).
    pub machine_behaviour: u32,
    /// When the die was made (UTC, `YYYY-MM-DDTHH:MM:SSZ`).
    pub made: String,
    /// The die: its size and SHA-256.
    pub image: Blob,
    /// The die's file on the server: a gzip member.
    pub file: Remote,
    /// The factory's stamp of the die (`stamp.json`), when published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<Remote>,
    /// Notes shown beside the image: one line, at most [`NOTES_MAX`] characters, absent when empty. An addition to /1:
    /// a reader that does not know it ignores it, and this one drops bad notes rather than refuse the manifest.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Its other media; empty for a die of one medium, every image of a manifest ([`Manifest::read`] reads no such field,
    /// and [`Manifest::to_json`] writes none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<Medium>,
    /// The lay procedure that made the die where that procedure has a pair of its own, by which the pair it is judged by
    /// is found ([`crate::offer::Ours::of`]); every die of more than one medium has one. Empty for a die judged by this
    /// ngfxe's one pair.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub procedure: String,
    /// The translator's profile made for it, when one is published ([`Profile`]); no part of what the die is
    /// ([`Image::content`], [`Image::size`]). From a registry's index alone, as its other media are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Profile>,
}

/// An `ngfxe.images/1` manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// [`SCHEMA`].
    pub schema: String,
    /// When it was written (UTC, `YYYY-MM-DDTHH:MM:SSZ`).
    pub made: String,
    /// Who wrote it.
    pub producer: Producer,
    /// The images, by id.
    pub images: Vec<Image>,
}

/// Why a manifest was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    /// Larger than [`MANIFEST_MAX`].
    TooLarge(u64),
    /// Not JSON.
    NotJson(String),
    /// JSON, but not an images manifest: why.
    NotAManifest(String),
    /// An images manifest of another major version: its schema.
    Version(String),
    /// A field is not what the format says: whose (an id, or `the manifest`), and why.
    Invalid {
        /// The entry's id, or `the manifest`.
        at: String,
        /// Why.
        why: String,
    },
    /// Two entries with one id.
    Duplicate(String),
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManifestError::TooLarge(n) => write!(f, "the manifest is {n} bytes: more than a manifest can be"),
            ManifestError::NotJson(e) => write!(f, "the manifest is not JSON: {e}"),
            ManifestError::NotAManifest(why) => write!(f, "not an images manifest ({SCHEMA}): {why}"),
            ManifestError::Version(s) => write!(
                f,
                "the manifest is `{s}`; this ngfxe reads `{SCHEMA}` (a newer ngfxe reads it)"
            ),
            ManifestError::Invalid { at, why } => write!(f, "the manifest's {at}: {why}"),
            ManifestError::Duplicate(id) => write!(f, "the manifest lists `{id}` twice"),
        }
    }
}

impl std::error::Error for ManifestError {}

/// An image's id: `<build>-r<factory>-m<machine behaviour>`. A build made again by the same factory revision and
/// machine behaviour keeps its id, so publishing it again replaces its entry.
#[must_use]
pub fn image_id(build: &str, factory: u32, machine_behaviour: u32) -> String {
    format!("{build}-r{factory}-m{machine_behaviour}")
}

/// An image's file name in a published folder.
#[must_use]
pub fn file_name(id: &str) -> String {
    format!("{id}.nor.gz")
}

/// The file name in a published folder of the medium `ext` (`nand`) of the image `id`.
#[must_use]
pub fn medium_file_name(id: &str, ext: &str) -> String {
    format!("{id}.{ext}.gz")
}

/// The own name of a medium kept beside a die as `name` (`final.nand`: `nand`): the die's stem, a dot and 1 to 16
/// lower-case letters and digits, never the die's own. `None` for any other name, so a medium's file is always one
/// beside the die and never the die, its stamp or a path.
#[must_use]
pub fn medium_ext(name: &str) -> Option<&str> {
    let (stem, own) = ngfxe_emu_proto::factory::DIE.rsplit_once('.')?;
    let ext = name.strip_prefix(stem)?.strip_prefix('.')?;
    let plain = (1..=16).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    (plain && ext != own).then_some(ext)
}

/// An image's translator profile's file name in a published folder.
#[must_use]
pub fn profile_name(id: &str) -> String {
    format!("{id}{PROFILE_EXT}")
}

/// An image's stamp's file name in a published folder.
#[must_use]
pub fn stamp_name(id: &str) -> String {
    format!("{id}.stamp.json")
}

/// Whether `s` may be an entry's notes: empty, or one line of at most [`NOTES_MAX`] characters.
#[must_use]
pub fn is_notes(s: &str) -> bool {
    s.is_empty() || is_short(s, NOTES_MAX)
}

/// Whether `r` is a reference a manifest may hold: an absolute `http(s)://` URL with a host (printable ASCII, no
/// space), or a relative path of plain segments (ASCII letters, digits, `.`, `_`, `~`, `+` and `-`; never `.` or `..`)
/// with no leading `/`, no `\`, no query or fragment.
#[must_use]
pub fn is_reference(r: &str) -> bool {
    ngfxe_registry::is_url(r)
}

impl Image {
    /// The board and its HWID, for people: `board (HWID h)`, or `board (HWID not known)`.
    #[must_use]
    pub fn revision(&self) -> String {
        match &self.hwid {
            Some(h) => format!("{} (HWID {h})", self.board),
            None => format!("{} (HWID not known)", self.board),
        }
    }

    /// Whether it was laid by a procedure with a pair of its own ([`Image::procedure`]): a `flash-image/2` entry, never
    /// in a manifest, kept in the factory's own folder ([`crate::cache`]).
    #[must_use]
    pub fn of_own_lay(&self) -> bool {
        !self.procedure.is_empty()
    }

    /// What its die is, every medium of it: its SHA-256, and each other medium's name and SHA-256. Two images with one
    /// are the same image, whoever offers them.
    #[must_use]
    pub fn content(&self) -> String {
        self.media.iter().fold(self.image.sha256.clone(), |s, m| {
            format!("{s} {} {}", m.name, m.image.sha256)
        })
    }

    /// The size of its die, every medium of it.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.media.iter().fold(self.image.size, |n, m| n + m.image.size)
    }

    /// What comes down for it: its members' sizes.
    #[must_use]
    pub fn download(&self) -> u64 {
        self.media.iter().fold(self.file.size, |n, m| n + m.file.size)
    }

    /// Checks the entry's fields against the format.
    ///
    /// # Errors
    /// Why it does not check.
    pub fn check(&self) -> Result<(), String> {
        if !is_safe_name(&self.id) {
            return Err(format!(
                "id `{}` is not a safe name (letters, digits, `.`, `_`, `-`)",
                self.id
            ));
        }
        if !is_safe_name(&self.build) {
            return Err(format!("build `{}` is not a safe name", self.build));
        }
        for (what, v) in [
            ("product", &self.product),
            ("model", &self.model),
            ("firmware", &self.firmware),
            ("board", &self.board),
        ] {
            if !is_short(v, SHORT_MAX) {
                return Err(format!("{what} `{v}` is empty or not one line of text"));
            }
        }
        for (what, v) in [
            ("firmware_date", &self.firmware_date),
            ("board_title", &self.board_title),
            ("made", &self.made),
        ] {
            if !v.is_empty() && !is_short(v, TEXT_MAX) {
                return Err(format!("{what} is not one line of text"));
            }
        }
        if let Some(h) = &self.hwid
            && !is_short(h, 32)
        {
            return Err(format!("hwid `{h}` is not a HWID"));
        }
        if self.factory == 0 || self.machine_behaviour == 0 {
            return Err("factory and machine_behaviour are counted from 1".to_owned());
        }
        check_member("", &self.image, &self.file)?;
        self.check_media()?;
        if let Some(s) = &self.stamp {
            check_remote("stamp", s, STAMP_MAX)?;
            if s.encoding.is_some() {
                return Err("stamp.encoding: a stamp is served as it is".to_owned());
            }
        }
        if let Some(p) = &self.profile {
            p.check()?;
        }
        if !is_notes(&self.notes) {
            return Err(format!("notes are not one line of at most {NOTES_MAX} characters"));
        }
        Ok(())
    }

    /// Checks its other media and its lay: at most [`MEDIA_MAX`] media, each beside the die under a name of its own; a
    /// die with any, or with a lay of its own, has that lay and the stamp that names what it holds.
    fn check_media(&self) -> Result<(), String> {
        if self.media.is_empty() && !self.of_own_lay() {
            return Ok(());
        }
        if self.media.len() > MEDIA_MAX {
            return Err(format!("it has {} other media: at most {MEDIA_MAX}", self.media.len()));
        }
        for (i, m) in self.media.iter().enumerate() {
            if medium_ext(&m.name).is_none() {
                return Err(format!(
                    "medium `{}` is not a name beside the die (`final.nand`)",
                    m.name
                ));
            }
            if self.media.iter().take(i).any(|o| o.name == m.name) {
                return Err(format!("medium `{}` is listed twice", m.name));
            }
            check_member(&format!("{}.", m.name), &m.image, &m.file)?;
        }
        if !is_safe_name(&self.procedure) {
            return Err(format!("procedure `{}` is not a safe name", self.procedure));
        }
        if self.stamp.is_none() {
            return Err("it has no stamp: a die of a lay of its own has one".to_owned());
        }
        Ok(())
    }
}

/// Checks a medium and its gzip member; `at` before their fields' names (empty for the die's own).
fn check_member(at: &str, image: &Blob, file: &Remote) -> Result<(), String> {
    if image.size == 0 || image.size > IMAGE_MAX {
        return Err(format!("{at}image.size {} is not 1 to {IMAGE_MAX} bytes", image.size));
    }
    if !is_sha256(&image.sha256) {
        return Err(format!("{at}image.sha256 is not 64 lower-case hex digits"));
    }
    check_remote(&format!("{at}file"), file, FILE_MAX)?;
    if file.encoding.as_deref() != Some(GZIP) {
        return Err(format!(
            "{at}file.encoding is {:?}; {SCHEMA} files are `{GZIP}`",
            file.encoding
        ));
    }
    Ok(())
}

fn check_remote(what: &str, r: &Remote, max: u64) -> Result<(), String> {
    if !is_reference(&r.url) {
        return Err(format!(
            "{what}.url `{}` is neither a plain relative path nor an http(s) URL",
            r.url
        ));
    }
    if r.size == 0 || r.size > max {
        return Err(format!("{what}.size {} is not 1 to {max} bytes", r.size));
    }
    if !is_sha256(&r.sha256) {
        return Err(format!("{what}.sha256 is not 64 lower-case hex digits"));
    }
    Ok(())
}

/// The major version of a schema id of the family, or why it is not one.
fn major(schema: &str) -> Result<u32, ManifestError> {
    let Some(v) = schema.strip_prefix(FAMILY) else {
        return Err(ManifestError::NotAManifest(format!("its schema is `{schema}`")));
    };
    v.parse::<u32>()
        .map_err(|_| ManifestError::NotAManifest(format!("its schema `{schema}` has no major version")))
}

impl Manifest {
    /// An empty manifest.
    #[must_use]
    pub fn new(made: &str, producer: Producer) -> Manifest {
        Manifest {
            schema: SCHEMA.to_owned(),
            made: made.to_owned(),
            producer,
            images: Vec::new(),
        }
    }

    /// Reads and checks a manifest.
    ///
    /// # Errors
    /// [`ManifestError`]: too large, not JSON, not a manifest, another major version, an entry that does not check.
    pub fn read(bytes: &[u8]) -> Result<Manifest, ManifestError> {
        if bytes.len() as u64 > MANIFEST_MAX {
            return Err(ManifestError::TooLarge(bytes.len() as u64));
        }
        let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| ManifestError::NotJson(e.to_string()))?;
        let Some(schema) = v.get("schema").and_then(serde_json::Value::as_str) else {
            return Err(ManifestError::NotAManifest("it has no `schema`".to_owned()));
        };
        if major(schema)? != MAJOR {
            return Err(ManifestError::Version(schema.to_owned()));
        }
        let m = Manifest::from_value(&v)?;
        m.check()?;
        Ok(m)
    }

    /// Checks every entry, and that no id comes twice.
    ///
    /// # Errors
    /// The first entry that does not check.
    pub fn check(&self) -> Result<(), ManifestError> {
        let mut seen = std::collections::BTreeSet::new();
        for img in &self.images {
            img.check().map_err(|why| ManifestError::Invalid {
                at: format!("image `{}`", img.id),
                why,
            })?;
            if !seen.insert(img.id.as_str()) {
                return Err(ManifestError::Duplicate(img.id.clone()));
            }
        }
        Ok(())
    }

    /// The manifest's file text: its images judged by this ngfxe's one pair, each of one medium (module docs).
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut m = self.clone();
        m.images.retain(|i| !i.of_own_lay());
        for i in &mut m.images {
            i.profile = None; // no place for it in `ngfxe.images/1`
        }
        m.images.sort_by(|a, b| a.id.cmp(&b.id));
        let mut s = serde_json::to_string_pretty(&m).unwrap_or_default();
        s.push('\n');
        s
    }

    /// The entry of an id.
    #[must_use]
    pub fn find(&self, id: &str) -> Option<&Image> {
        self.images.iter().find(|i| i.id == id)
    }

    /// Adds an entry, replacing the one with its id.
    pub fn upsert(&mut self, img: Image) {
        match self.images.iter_mut().find(|i| i.id == img.id) {
            Some(old) => *old = img,
            None => self.images.push(img),
        }
        self.images.sort_by(|a, b| a.id.cmp(&b.id));
    }

    /// The entries of a build, the best fit for this ngfxe first: the same factory revision and machine behaviour,
    /// then the highest revision and behaviour.
    #[must_use]
    pub fn of_build(&self, build: &str, factory: u32, machine_behaviour: u32) -> Vec<&Image> {
        let mut v: Vec<&Image> = self.images.iter().filter(|i| i.build == build).collect();
        v.sort_by(|a, b| {
            let fits = |i: &Image| i.factory == factory && i.machine_behaviour == machine_behaviour;
            fits(b)
                .cmp(&fits(a))
                .then(b.factory.cmp(&a.factory))
                .then(b.machine_behaviour.cmp(&a.machine_behaviour))
                .then(a.id.cmp(&b.id))
        });
        v
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A synthetic entry of no real product (the model-name lint's vocabulary stays out of tests).
    pub(crate) fn image(build: &str) -> Image {
        let id = image_id(build, 3, 2);
        Image {
            id: id.clone(),
            build: build.to_owned(),
            product: "AB-12".to_owned(),
            model: "Test Phone".to_owned(),
            firmware: "01.00".to_owned(),
            firmware_date: "01-01-26".to_owned(),
            board: "ab12-0100".to_owned(),
            board_title: "a test board".to_owned(),
            hwid: Some("0100".to_owned()),
            factory: 3,
            machine_behaviour: 2,
            made: "2026-09-25T12:00:00Z".to_owned(),
            image: Blob {
                size: 4096,
                sha256: "a".repeat(64),
            },
            file: Remote {
                url: file_name(&id),
                encoding: Some(GZIP.to_owned()),
                size: 100,
                sha256: "b".repeat(64),
                mirrors: Vec::new(),
            },
            stamp: Some(Remote {
                url: stamp_name(&id),
                encoding: None,
                size: 50,
                sha256: "c".repeat(64),
                mirrors: Vec::new(),
            }),
            notes: String::new(),
            media: Vec::new(),
            procedure: String::new(),
            profile: None,
        }
    }

    /// A translator profile's entry for the image `id`.
    pub(crate) fn profile(id: &str) -> Profile {
        Profile {
            image: Blob {
                size: 1024,
                sha256: "1".repeat(64),
            },
            file: Remote {
                url: profile_name(id),
                encoding: Some(GZIP.to_owned()),
                size: 80,
                sha256: "2".repeat(64),
                mirrors: Vec::new(),
            },
        }
    }

    /// The translator's profile is no part of what an image is: two that differ in it alone are the same image, of the
    /// same size and download. `ngfxe.images/1` never names one.
    #[test]
    fn a_profile_changes_nothing_of_its_image() {
        let plain = image("ab12-0100");
        let mut with = plain.clone();
        with.profile = Some(profile(&plain.id));
        assert_eq!(with.check(), Ok(()));
        assert_eq!(
            (with.content(), with.size(), with.download()),
            (plain.content(), plain.size(), plain.download())
        );
        let text = |img: &Image| {
            let mut m = Manifest::new("2026-09-25T12:00:00Z", Producer::default());
            m.upsert(img.clone());
            m.to_json()
        };
        assert_eq!(text(&with), text(&plain));
        // a publisher's own check of it
        if let Some(p) = &mut with.profile {
            p.image.size = PROFILE_MAX + 1;
        }
        assert_eq!(
            with.check(),
            Err("profile.image.size 8388609 is not 1 to 8388608 bytes".to_owned())
        );
    }

    /// The same entry as a die of two media: its NAND beside it.
    pub(crate) fn two_media(build: &str) -> Image {
        let mut i = image(build);
        i.media = vec![Medium {
            name: "final.nand".to_owned(),
            image: Blob {
                size: 2048,
                sha256: "d".repeat(64),
            },
            file: Remote {
                url: medium_file_name(&i.id, "nand"),
                encoding: Some(GZIP.to_owned()),
                size: 60,
                sha256: "e".repeat(64),
                mirrors: Vec::new(),
            },
        }];
        i.procedure = "test-lay".to_owned();
        i
    }

    /// A die of two media is checked whole, and no manifest is ever written with one: a reader of `ngfxe.images/1`
    /// would install the die without its other medium.
    #[test]
    fn a_die_of_two_media_is_checked_and_never_in_a_manifest() {
        let two = two_media("ab12-0200");
        assert_eq!(two.check(), Ok(()));
        assert_eq!((two.size(), two.download()), (4096 + 2048, 100 + 60));
        assert_eq!(two.media[0].ext(), "nand");
        // another NAND beside the same NOR is another image
        let mut other = two.clone();
        other.media[0].image.sha256 = "f".repeat(64);
        assert!(two.content() != other.content() && image("x").content() == image("x").image.sha256);
        let bad = |f: &dyn Fn(&mut Image)| {
            let mut i = two_media("ab12-0200");
            f(&mut i);
            i.check().unwrap_err()
        };
        for name in [
            "final.nor",
            "stamp.json",
            "final.",
            "final.NAND",
            "other.nand",
            "final.a/b",
            "../final.nand",
            "",
        ] {
            assert!(
                bad(&|i| i.media[0].name = name.to_owned()).contains("beside the die"),
                "{name}"
            );
        }
        assert!(bad(&|i| i.media.push(i.media[0].clone())).contains("listed twice"));
        assert!(bad(&|i| i.media = vec![i.media[0].clone(); MEDIA_MAX + 1]).contains("at most 3"));
        assert!(bad(&|i| i.media[0].image.size = IMAGE_MAX + 1).starts_with("final.nand.image.size"));
        assert!(bad(&|i| i.media[0].file.encoding = None).starts_with("final.nand.file.encoding"));
        assert!(bad(&|i| i.procedure.clear()).contains("procedure"));
        assert!(bad(&|i| i.stamp = None).contains("no stamp"));
        let mut m = manifest(&["ab12-0100"]);
        let one = m.to_json();
        m.upsert(two);
        assert_eq!(m.to_json(), one, "the image of one medium alone, byte for byte");
    }

    /// A die of one medium laid by a procedure with a pair of its own: checked with its lay and its stamp, and never in
    /// a manifest, whose reader would judge it by its one pair.
    #[test]
    fn a_die_of_a_lay_of_its_own_is_checked_and_never_in_a_manifest() {
        let mut own = image("ab12-0300");
        own.procedure = "test-lay".to_owned();
        assert!(own.of_own_lay() && !image("ab12-0300").of_own_lay());
        assert_eq!(own.check(), Ok(()));
        let mut bad = own.clone();
        bad.stamp = None;
        assert!(bad.check().unwrap_err().contains("no stamp"));
        bad = own.clone();
        "../lay".clone_into(&mut bad.procedure);
        assert!(bad.check().unwrap_err().contains("procedure"));
        let mut m = manifest(&["ab12-0100"]);
        let one = m.to_json();
        m.upsert(own);
        assert_eq!(m.to_json(), one, "the image judged by the one pair alone");
    }

    pub(crate) fn manifest(builds: &[&str]) -> Manifest {
        let mut m = Manifest::new(
            "2026-09-25T12:00:00Z",
            Producer {
                name: "ngfxe".to_owned(),
                version: "0.1.0".to_owned(),
            },
        );
        for b in builds {
            m.upsert(image(b));
        }
        m
    }

    #[test]
    fn a_manifest_round_trips() {
        let m = manifest(&["zz99-0200", "ab12-0100"]);
        let text = m.to_json();
        let back = Manifest::read(text.as_bytes()).unwrap();
        assert_eq!(back, m);
        assert_eq!(back.images[0].id, "ab12-0100-r3-m2", "sorted by id");
        assert_eq!(back.to_json(), text, "written deterministically");
        assert!(text.ends_with("}\n"));
        assert!(text.contains("\"schema\": \"ngfxe.images/1\""));
    }

    #[test]
    fn other_versions_and_other_documents_are_refused() {
        let m = manifest(&["ab12-0100"]);
        let v2 = m.to_json().replace("ngfxe.images/1", "ngfxe.images/2");
        let e = Manifest::read(v2.as_bytes()).unwrap_err();
        assert_eq!(e, ManifestError::Version("ngfxe.images/2".to_owned()));
        assert!(e.to_string().contains("this ngfxe reads `ngfxe.images/1`"), "{e}");
        // a /2 is refused for its version even when its fields are not /1's
        let e = Manifest::read(br#"{"schema":"ngfxe.images/2","whatever":1}"#).unwrap_err();
        assert!(matches!(e, ManifestError::Version(_)));
        assert!(matches!(
            Manifest::read(br#"{"schema":"ngfxe.factory.stamp/1"}"#),
            Err(ManifestError::NotAManifest(_))
        ));
        assert!(matches!(
            Manifest::read(br#"{"images":[]}"#),
            Err(ManifestError::NotAManifest(_))
        ));
        assert!(matches!(
            Manifest::read(br#"{"schema":"ngfxe.images/x"}"#),
            Err(ManifestError::NotAManifest(_))
        ));
        assert!(matches!(Manifest::read(b"<html>"), Err(ManifestError::NotJson(_))));
        assert!(matches!(
            Manifest::read(br#"{"schema":"ngfxe.images/1","made":"x"}"#),
            Err(ManifestError::Invalid { .. })
        ));
        // a field a later minor version adds is ignored
        let extra = m
            .to_json()
            .replacen("\"made\"", "\"mirror\": \"elsewhere\",\n  \"made\"", 1);
        assert_eq!(Manifest::read(extra.as_bytes()).unwrap(), m);
    }

    #[test]
    fn entries_are_checked() {
        let bad = |f: &dyn Fn(&mut Image)| {
            let mut m = manifest(&["ab12-0100"]);
            if let Some(i) = m.images.first_mut() {
                f(i);
            }
            Manifest::read(m.to_json().as_bytes()).unwrap_err()
        };
        assert!(matches!(
            bad(&|i| i.build = "../x".into()),
            ManifestError::Invalid { .. }
        ));
        assert!(matches!(
            bad(&|i| i.id = ".hidden".into()),
            ManifestError::Invalid { .. }
        ));
        assert!(matches!(
            bad(&|i| i.image.sha256 = "A".repeat(64)),
            ManifestError::Invalid { .. }
        ));
        assert!(matches!(
            bad(&|i| i.image.size = IMAGE_MAX + 1),
            ManifestError::Invalid { .. }
        ));
        assert!(matches!(
            bad(&|i| i.file.url = "../../etc/passwd".into()),
            ManifestError::Invalid { .. }
        ));
        assert!(matches!(
            bad(&|i| i.file.url = "/abs.gz".into()),
            ManifestError::Invalid { .. }
        ));
        assert!(matches!(
            bad(&|i| i.file.url = "C:\\x.gz".into()),
            ManifestError::Invalid { .. }
        ));
        assert!(matches!(
            bad(&|i| i.file.url = "ftp://h/x.gz".into()),
            ManifestError::Invalid { .. }
        ));
        assert!(matches!(
            bad(&|i| i.file.encoding = None),
            ManifestError::Invalid { .. }
        ));
        assert!(matches!(bad(&|i| i.factory = 0), ManifestError::Invalid { .. }));
        assert!(matches!(
            bad(&|i| i.model = "two\nlines".into()),
            ManifestError::Invalid { .. }
        ));
        let mut m = manifest(&["ab12-0100"]);
        let dup = m.images[0].clone();
        m.images.push(dup);
        assert!(matches!(
            Manifest::read(m.to_json().as_bytes()),
            Err(ManifestError::Duplicate(_))
        ));
        assert!(is_reference("https://objects.example/bucket/x.nor.gz"));
        assert!(is_reference("sub/dir/x.nor.gz"));
        assert!(!is_reference("https:///x"));
        assert!(!is_reference("x.gz?sig=1"));
    }

    #[test]
    fn the_hand_reader_reads_as_the_derive_does() {
        let mut m = manifest(&["ab12-0100", "zz99-0200"]);
        m.images[1].stamp = None;
        m.images[1].hwid = None;
        m.images[1].firmware_date = String::new();
        let v = serde_json::to_value(&m).unwrap();
        let derived: Manifest = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(Manifest::from_value(&v).unwrap(), derived);
        assert_eq!(derived, m);
        // an optional field null, a defaulted one left out, an unknown one: as the derive
        let mut loose = v.clone();
        loose["images"][0]["stamp"] = serde_json::Value::Null;
        loose["images"][0].as_object_mut().unwrap().remove("board_title");
        loose["images"][0]["later"] = serde_json::json!({"x": 1});
        let derived: Manifest = serde_json::from_value(loose.clone()).unwrap();
        assert_eq!(Manifest::from_value(&loose).unwrap(), derived);
        // a field missing or of another type is refused by both
        for (path, value) in [("factory", serde_json::json!("3")), ("image", serde_json::json!(1))] {
            let mut bad = v.clone();
            bad["images"][0][path] = value;
            assert!(serde_json::from_value::<Manifest>(bad.clone()).is_err());
            assert!(matches!(Manifest::from_value(&bad), Err(ManifestError::Invalid { .. })));
        }
        let mut gone = v;
        gone["images"][0].as_object_mut().unwrap().remove("build");
        assert!(serde_json::from_value::<Manifest>(gone.clone()).is_err());
        let e = Manifest::from_value(&gone).unwrap_err();
        assert!(e.to_string().contains("missing field `build`"), "{e}");
        assert!(matches!(Manifest::read(&[0xFF, 0xFE]), Err(ManifestError::NotJson(_))));
    }

    #[test]
    fn notes_are_an_addition_a_reader_never_refuses() {
        let mut m = manifest(&["ab12-0100"]);
        let plain = m.to_json();
        assert!(
            !plain.contains("notes"),
            "absent when empty: a /1 manifest without notes is unchanged"
        );
        m.images[0].notes = "built from the V 01.00 package".into();
        let text = m.to_json();
        assert!(text.contains("\"notes\": \"built from the V 01.00 package\""));
        assert_eq!(Manifest::read(text.as_bytes()).unwrap(), m);
        // notes that are not one line of text are dropped, the manifest read
        for bad in [
            serde_json::json!(42),
            serde_json::json!(
                "two
lines"
            ),
            serde_json::json!("n".repeat(NOTES_MAX + 1)),
        ] {
            let mut v: serde_json::Value = serde_json::from_str(&plain).unwrap();
            v["images"][0]["notes"] = bad.clone();
            let read = Manifest::read(v.to_string().as_bytes()).unwrap();
            assert_eq!(read.images[0].notes, "", "{bad}");
        }
        // an entry made with such notes is refused by its check (the writer's side)
        m.images[0].notes = "two
lines"
            .into();
        assert!(m.images[0].check().is_err());
    }

    #[test]
    fn a_builds_best_fit_comes_first() {
        let mut m = manifest(&["ab12-0100"]);
        let mut older = image("ab12-0100");
        older.machine_behaviour = 1;
        older.id = image_id("ab12-0100", 3, 1);
        m.upsert(older);
        let mut newer = image("ab12-0100");
        newer.machine_behaviour = 9;
        newer.id = image_id("ab12-0100", 3, 9);
        m.upsert(newer);
        let ids: Vec<&str> = m.of_build("ab12-0100", 3, 2).iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["ab12-0100-r3-m2", "ab12-0100-r3-m9", "ab12-0100-r3-m1"]);
        assert!(m.of_build("zz", 3, 2).is_empty());
    }
}
