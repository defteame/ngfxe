// SPDX-License-Identifier: MPL-2.0

//! *Phone instances* and the flash image rows: the cards both hosts send in the library
//! ([`ngfxe_app_proto::library::Model`]'s `phones` and `images`), made here from what each host read of its storage
//! (the web's origin storage, the desktop's folders), so a phone and an image read the same on both. The hosts handle
//! bytes; this is facts in, cards out.
//!
//! A phone is a phone folder: one made by `make_phone` has its record (`phone.toml`: its name, its DSP, the image it
//! was made from) and, until it first runs keeping its memory, no die of its own, starting from its image; one without
//! a record (named by its image's hash, or imported) has a die and is named from its firmware.

use crate::image::{PhoneImage, firmware_words, model_words, revision_words};
use crate::intake::not_here_words;
use ngfxe_app_model::folder::{self, ImageStamp, PhoneRecord};
use ngfxe_app_model::options::PhoneOptions;
use ngfxe_app_proto::library::{CardSlot, ImageCard, ImageSource, ImageVariant, PhoneCard, Trial};
use ngfxe_emu_proto::SIM_SLOT;

/// The key prefix of a phone's row (`phone:<folder>`).
const PHONE_KEY: &str = "phone:";
/// The key prefix of an installed skin package's row (`skin:<id>`).
const SKIN_KEY: &str = "skin:";

/// What a library row's key names: the protocol carries a key as a string (`remove`, `open`, `export` …), and each
/// host's handler reads it here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKey<'a> {
    /// A phone (`phone:<slug>`), its slug as the key spells it; [`RowKey::folder`] says whether it can name a folder.
    Phone(&'a str),
    /// An installed skin package, by its id (`skin:<id>`).
    Skin(&'a str),
    /// A firmware image, by the path the host lists it by: any other key.
    Image(&'a str),
}

impl<'a> RowKey<'a> {
    /// The row a key names.
    #[must_use]
    pub fn parse(key: &'a str) -> RowKey<'a> {
        if let Some(slug) = key.strip_prefix(PHONE_KEY) {
            RowKey::Phone(slug)
        } else if let Some(id) = key.strip_prefix(SKIN_KEY) {
            RowKey::Skin(id)
        } else {
            RowKey::Image(key)
        }
    }

    /// Whether it names a phone.
    #[must_use]
    pub fn is_phone(self) -> bool {
        matches!(self, RowKey::Phone(_))
    }

    /// The slug of the phone folder it names: a phone key whose slug is one name, the rule for what a key may reach
    /// (not empty, no `/` or `\`, not `.` or `..`).
    #[must_use]
    pub fn folder(self) -> Option<&'a str> {
        match self {
            RowKey::Phone(slug) if !slug.is_empty() && !slug.contains(['/', '\\']) && slug != "." && slug != ".." => {
                Some(slug)
            }
            _ => None,
        }
    }
}

/// The key of the phone in folder `slug`.
#[must_use]
pub fn phone_key(slug: &str) -> String {
    format!("{PHONE_KEY}{slug}")
}

/// A phone folder as a host read it.
#[derive(Clone, Debug, Default)]
pub struct FolderFacts {
    /// Its name (the slug).
    pub slug: String,
    /// Its record, when it has one.
    pub record: Option<PhoneRecord>,
    /// Its source image's stamp, when it has one.
    pub stamp: Option<ImageStamp>,
    /// Its own die, identified, when it has one (its memory).
    pub die: Option<PhoneImage>,
    /// Its options.
    pub options: PhoneOptions,
    /// Its snapshots (the person's, not the rewind ring's).
    pub snapshots: u32,
    /// Its memory card and the one taken out, by their files' sizes; none of either on a phone without the slot.
    pub cards: CardSlot,
}

/// A firmware image as a host read it.
#[derive(Clone, Debug, Default)]
pub struct ImageFacts {
    /// Its key: the path the host lists it by.
    pub key: String,
    /// It, identified.
    pub img: PhoneImage,
    /// Where it came from.
    pub source: ImageSource,
    /// The size of the medium kept beside it (the 6230's NAND beside its NOR), where one is.
    pub media: Option<u64>,
}

impl FolderFacts {
    /// Its key.
    #[must_use]
    pub fn key(&self) -> String {
        phone_key(&self.slug)
    }

    /// The flash image it starts from when it has no memory: its record's (by key, then by SHA-256), else the one whose
    /// content its folder is named by (a phone without a record), else its stamp's (by SHA-256).
    #[must_use]
    pub fn image<'a>(&self, images: &'a [ImageFacts]) -> Option<&'a ImageFacts> {
        if let Some(r) = &self.record {
            if let Some(i) = images.iter().find(|i| !r.image.is_empty() && i.key == r.image) {
                return Some(i);
            }
            if let Some(i) = images
                .iter()
                .find(|i| !r.image_sha256.is_empty() && i.img.sha256_hex() == r.image_sha256)
            {
                return Some(i);
            }
        }
        if let Some(i) = images.iter().find(|i| i.img.ok && i.img.slug() == self.slug) {
            return Some(i);
        }
        let sha = self.stamp.as_ref().map(|s| s.sha256.as_str()).unwrap_or_default();
        images.iter().find(|i| !sha.is_empty() && i.img.sha256_hex() == sha)
    }

    /// What it runs: its own die, else its image's.
    #[must_use]
    pub fn machine<'a>(&'a self, images: &'a [ImageFacts]) -> Option<&'a PhoneImage> {
        self.die.as_ref().or_else(|| self.image(images).map(|i| &i.img))
    }
}

/// A phone's name when its record gives none: its model and firmware (`Nokia 6220 (RH-20) V 04.08`) for a folder named
/// by its image's content, else the folder's name.
#[must_use]
fn default_name(slug: &str, img: Option<&PhoneImage>) -> String {
    match img {
        Some(i) if i.ok && i.slug() == slug => new_name(i),
        _ => slug.to_owned(),
    }
}

/// A new phone's proposed name: its model and firmware (`Nokia 6220 (RH-20) V 04.08`).
#[must_use]
pub fn new_name(img: &PhoneImage) -> String {
    format!("{} {}", model_words(&img.product), firmware_words(&img.version))
}

/// The cards: the phones by name, the images by model and firmware, each image with the phones made from it.
#[must_use]
pub fn cards(folders: &[FolderFacts], images: &[ImageFacts]) -> (Vec<PhoneCard>, Vec<ImageCard>) {
    let mut phones: Vec<PhoneCard> = folders.iter().map(|f| phone_card(f, images)).collect();
    phones.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.key.cmp(&b.key))
    });
    let mut cards: Vec<ImageCard> = images
        .iter()
        .map(|i| {
            let img = &i.img;
            let board = img.machine.as_ref().map(|m| m.board_id.clone()).unwrap_or_default();
            ImageCard {
                key: i.key.clone(),
                model: model_words(model_of(img)),
                product: model_of(img).to_owned(),
                revision: revision_words(&board),
                board,
                firmware: firmware_words(&img.version),
                source: i.source,
                size: img.size,
                sha256: img.sha256_hex(),
                build: img.factory.as_ref().map(|(b, _, _)| b.clone()).unwrap_or_default(),
                used_by: folders
                    .iter()
                    .filter(|f| f.image(images).is_some_and(|x| x.key == i.key))
                    .map(FolderFacts::key)
                    .collect(),
                whole: img.whole_die,
                why: (!img.ok).then(|| img.held.map_or_else(|| img.why.clone(), not_here_words)),
                refusal: img.refusal.filter(|_| !img.ok && img.held.is_none()),
                dsp: (!img.dsp.is_empty()).then(|| img.dsp.clone()),
                variant: variant_of(img),
                media: i.media,
            }
        })
        .collect();
    cards.sort_by(|a, b| {
        (a.why.is_some(), &a.model, &a.firmware, &a.key).cmp(&(b.why.is_some(), &b.model, &b.firmware, &b.key))
    });
    (phones, cards)
}

/// The type designator the image `img` is listed by: its identity's, else that of the model this build leaves out it is
/// of ([`PhoneImage::held`]); empty for none.
fn model_of(img: &PhoneImage) -> &str {
    if img.product.is_empty() {
        img.held.map_or("", |h| h.product)
    } else {
        &img.product
    }
}

/// The variant an image the factory made is of, and how far the tests know it: its mark by its die id (the catalogue's
/// rule, `ngfxe_catalogue::support::trial`: another variant of a reference build is an untested variant, a version no
/// build registers an untested version), its name from its stamp ([`crate::image::factory_variant_of`]), else (a stamp
/// that names none) its product's reference variant's group; `None` for an image the tests run, or one no factory made.
fn variant_of(img: &PhoneImage) -> Option<ImageVariant> {
    let (build, _, _) = img.factory.as_ref()?;
    let trial = match ngfxe_catalogue::support::trial(build) {
        Some(ngfxe_catalogue::support::Trial::NotTrialled) => Trial::NotTrialled,
        Some(ngfxe_catalogue::support::Trial::NotTested) => Trial::NotTested,
        Some(ngfxe_catalogue::support::Trial::NotFullyTested) => Trial::NotFullyTested,
        // of the variant that was the reference one when it was made
        None if img.variant.is_some() => Trial::NotTrialled,
        None => return None,
    };
    let name = img
        .variant
        .clone()
        .or_else(|| reference_group(build))
        .unwrap_or_default();
    Some(ImageVariant { name, trial })
}

/// The group of the reference variant of the product a die id's build is of (`rh20-v0515` → `Euro G`), where the die is
/// of its reference variant (no slug).
fn reference_group(die: &str) -> Option<String> {
    let d = ngfxe_catalogue::ids::read_die_id(die);
    if d.variant.is_some() {
        return None;
    }
    let (slug, _) = ngfxe_catalogue::ids::parse_build_id(d.build)?;
    ngfxe_catalogue::CATALOGUE
        .products()
        .find(|p| ngfxe_catalogue::ids::slug(p.designator) == slug)?
        .reference_variant?
        .group
        .value()
        .map(str::to_owned)
}

/// The board a phone with `options` is: the person's choice, else the one its image `img` resolves to; empty when
/// neither says.
#[must_use]
pub fn board_of(options: &PhoneOptions, img: Option<&PhoneImage>) -> String {
    if options.board.is_empty() {
        img.and_then(|i| i.machine.as_ref())
            .map(|m| m.board_id.clone())
            .unwrap_or_default()
    } else {
        options.board.clone()
    }
}

fn phone_card(f: &FolderFacts, images: &[ImageFacts]) -> PhoneCard {
    let image = f.image(images);
    let img = f.machine(images);
    // where nothing here identifies its image (a family this host's machine does not run), the board it was made as
    let board = Some(board_of(&f.options, img))
        .filter(|b| !b.is_empty())
        .or_else(|| f.record.as_ref().map(|r| r.board.clone()))
        .unwrap_or_default();
    let name = f
        .record
        .as_ref()
        .map(|r| r.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| default_name(&f.slug, image.map(|i| &i.img)));
    let why = match img {
        None => Some("its flash image is no longer here, and it has no memory of its own yet".to_owned()),
        Some(i) if !i.ok => Some(
            i.held
                .map_or_else(|| format!("its flash image cannot run: {}", i.why), not_here_words),
        ),
        Some(_) => None,
    };
    PhoneCard {
        key: f.key(),
        name,
        model: model_words(img.map_or("", model_of)),
        product: img.map_or("", model_of).to_owned(),
        revision: revision_words(&board),
        board,
        firmware: img.map_or_else(|| "?".to_owned(), |i| firmware_words(&i.version)),
        image: image.map(|i| i.key.clone()),
        made: f.record.as_ref().map_or(0, |r| r.made),
        started: f.record.as_ref().map_or(0, |r| r.started),
        snapshots: f.snapshots,
        lle: f.record.as_ref().is_some_and(PhoneRecord::lle),
        memory: f.die.is_some(),
        why,
        dsp: img.filter(|i| !i.dsp.is_empty()).map(|i| i.dsp.clone()),
        files: img.and_then(|i| i.machine.as_ref()).is_some_and(|m| m.face.files),
        card_slot: img
            .and_then(|i| i.machine.as_ref())
            .filter(|m| m.face.card_slot)
            .map(|m| CardSlot {
                drive: m.face.card_drive,
                ..f.cards
            }),
    }
}

/// Whether a snapshot file is the person's (`snap-…`), not the rewind ring's (`rewind-…`).
#[must_use]
pub fn persons_snapshot(name: &str) -> bool {
    name.starts_with("snap-") && name.ends_with(".snap")
}

/// The files a duplicate of a phone takes, both hosts' rule (`rel`: a `/`-separated path in its folder): the memory,
/// the clock, the configuration, the image record, the list of its pre-built files, the machine behaviour its memory
/// was written under, the snapshots (and their names) with the flash images kept for them, the mailbox, LLE mode's DSP
/// translator profile (the duplicate's warm start); not its logs, replays, screenshots or sounds. Of the replays it
/// takes the starts its snapshots need too ([`crate::startdie::starts_duplicated`]).
#[must_use]
pub fn duplicated(rel: &str) -> bool {
    match rel.split_once('/') {
        None => matches!(
            rel,
            folder::RTC_FILE
                | folder::OPTIONS_FILE
                | folder::STAMP_FILE
                | folder::PREBUILT_FILE
                | crate::kept::FILE
                | folder::XLAT_PROFILE
        ),
        // and what is kept beside it (the SIM card's contents, the 6230's NAND)
        Some((folder::MEDIA_DIR, name)) if folder::beside_die(name) => true,
        Some((folder::MEDIA_DIR, name)) => name == folder::NOR_FILE,
        Some((folder::SNAPSHOTS_DIR | folder::MAILBOX_DIR, name)) => !name.contains('/'),
        Some((folder::REPLAYS_DIR, name)) => name
            .split_once('/')
            .is_some_and(|(dir, file)| dir == crate::startdie::KEPT_IMAGES && !file.contains('/')),
        Some(_) => false,
    }
}

/// The files a phone made from the memory in another's snapshot takes of that phone, both hosts' rule: what a duplicate
/// takes ([`duplicated`]), without the phone's own memory, its snapshots and its mailbox. The SIM card is the phone's: a
/// snapshot holds it as the machine does, not as a file.
#[must_use]
pub fn taken_beside_a_snapshot(rel: &str) -> bool {
    duplicated(rel)
        && match rel.split_once('/') {
            None => true,
            Some((folder::MEDIA_DIR, name)) => folder::beside_die(name) && name.rsplit('.').next() == Some(SIM_SLOT),
            Some(_) => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_app_model::store::layout;
    use ngfxe_app_proto::library::ImageRefusal;

    #[test]
    fn a_rows_key_reads_as_what_it_names() {
        assert_eq!(RowKey::parse("phone:my-phone"), RowKey::Phone("my-phone"));
        assert_eq!(RowKey::parse("skin:my-skin"), RowKey::Skin("my-skin"));
        assert_eq!(RowKey::parse("images/a.nor"), RowKey::Image("images/a.nor"));
        assert_eq!(RowKey::parse(""), RowKey::Image(""));
        assert_eq!(RowKey::parse(&phone_key("x")), RowKey::Phone("x"));
        assert!(
            RowKey::parse("phone:..").is_phone(),
            "a phone's, though it reaches no folder"
        );
        assert!(!RowKey::parse("skin:x").is_phone());
        assert!(!RowKey::parse("Phone:x").is_phone());
        assert_eq!(RowKey::Skin("x").folder(), None);
        assert_eq!(RowKey::Image("x").folder(), None);
    }

    #[test]
    fn a_phones_slug_reaches_a_folder_when_it_is_one_name() {
        for slug in ["x", "my-phone", "AB-12-v1.00-01020304", ".x", "x.", "a..b", "..."] {
            assert_eq!(RowKey::Phone(slug).folder(), Some(slug), "{slug}");
        }
        for slug in ["", ".", "..", "a/b", r"a\b", "/", r"\", "../x", r"..\x", "x/"] {
            assert_eq!(RowKey::Phone(slug).folder(), None, "{slug}");
        }
        // what an import makes of one part of a picked path, whatever its spelling
        let parts = ["", "a", ".", "/", "\\"];
        for x in parts {
            for y in parts {
                for z in parts {
                    let slug = format!("{x}{y}{z}");
                    assert_eq!(
                        RowKey::Phone(&slug).folder().is_some(),
                        layout::clean(&slug).as_deref() == Some(slug.as_str()) && !slug.contains('/'),
                        "{slug}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_phones_board_is_the_persons_else_its_images() {
        let resolved = PhoneImage {
            machine: Some(crate::image::MachineInfo {
                board_id: "from-image".into(),
                ..Default::default()
            }),
            ..PhoneImage::default()
        };
        let chosen = PhoneOptions {
            board: "chosen".into(),
            ..PhoneOptions::default()
        };
        let none = PhoneOptions::default();
        assert_eq!(board_of(&chosen, Some(&resolved)), "chosen");
        assert_eq!(board_of(&chosen, None), "chosen");
        assert_eq!(board_of(&none, Some(&resolved)), "from-image");
        assert_eq!(board_of(&none, Some(&PhoneImage::default())), "");
        assert_eq!(board_of(&none, None), "");
        assert_eq!(revision_words(""), "", "no board has no revision");
    }

    #[test]
    fn a_phone_from_a_snapshot_takes_the_sim_card_and_none_of_the_phones_memory() {
        let media = |name: &str| taken_beside_a_snapshot(&format!("{}/{name}", folder::MEDIA_DIR));
        let beside = |slot: &str| folder::NOR_FILE.replace("nor", slot);
        assert!(media(&beside(SIM_SLOT)));
        for name in [folder::NOR_FILE, &beside("nand"), folder::CARD_FILE] {
            assert!(!media(name), "{name}");
        }
        assert!(taken_beside_a_snapshot(folder::RTC_FILE) && taken_beside_a_snapshot("options.toml"));
        assert!(!taken_beside_a_snapshot("snapshots/snap-1.snap"));
        assert!(!taken_beside_a_snapshot("mailbox/list.toml"));
    }

    #[test]
    fn a_duplicate_takes_the_memory_the_snapshots_and_the_translators_profile() {
        let card = |name: &str| duplicated(&format!("{}/{name}", folder::MEDIA_DIR));
        assert!(
            card(folder::CARD_FILE) && !card(folder::CARD_OUT_FILE),
            "the memory card that is in"
        );
        for rel in [
            "media/upp.nor",
            "media/upp.sim",
            "media/upp.nand",
            "rtc.txt",
            "options.toml",
            "image.stamp",
            "machine.txt",
            "dsp-xlat.xlp",
            "snapshots/snap-lle-2026-10-02.snap",
            "snapshots/snap-lle-2026-10-02.snap.name",
            "replays/images/00000000000000ab.nor.gz",
            "mailbox/list.toml",
            "mailbox/851526732.eml",
        ] {
            assert!(duplicated(rel), "{rel} is taken");
        }
        for rel in [
            "session.log",
            "phone.toml",
            "replays/1/session.ngrl",
            "replays/1/dsp-xlat.xlp",
            "replays/images/old/00000000000000ab.nor.gz",
            "replays/cards/64-00000000000000ab.mmc",
            "snapshots/old/snap-1.snap",
            "mail/20261226-1/text.txt",
            "screenshots/shot-1.png",
            "sounds/sound-lle-1.wav",
            "/rtc.txt",
            "media/rtc.txt",
        ] {
            assert!(!duplicated(rel), "{rel} is not");
        }
    }

    fn img(product: &str, version: &str, sha: u8, ok: bool) -> PhoneImage {
        PhoneImage {
            product: product.into(),
            version: version.into(),
            sha256: [sha; 32],
            ok,
            why: if ok {
                String::new()
            } else {
                "has no identity block".into()
            },
            size: 16 << 20,
            ..PhoneImage::default()
        }
    }

    #[test]
    fn a_phone_is_named_and_finds_its_image() {
        let a = ImageFacts {
            key: "dies/b/r3/final.nor".into(),
            img: img("AB-12", "01.08", 1, true),
            source: ImageSource::ReadyMade,
            media: None,
        };
        let images = vec![a.clone()];
        let made = FolderFacts {
            slug: "my-phone".into(),
            record: Some(PhoneRecord {
                name: "My phone".into(),
                image: a.key.clone(),
                dsp: "lle".into(),
                made: 5,
                ..PhoneRecord::default()
            }),
            snapshots: 2,
            ..FolderFacts::default()
        };
        // an old folder, named by its image's content, with a die of its own
        let old = FolderFacts {
            slug: a.img.slug(),
            die: Some(img("AB-12", "01.08", 7, true)),
            ..FolderFacts::default()
        };
        // a phone whose image is gone and that never ran
        let lost = FolderFacts {
            slug: "lost".into(),
            record: Some(PhoneRecord {
                name: "Lost".into(),
                image: "images/gone.nor".into(),
                image_sha256: "00".repeat(32),
                ..PhoneRecord::default()
            }),
            ..FolderFacts::default()
        };
        let (phones, cards) = cards(&[made, old.clone(), lost], &images);
        let names: Vec<&str> = phones.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            ["AB-12 V 01.08", "Lost", "My phone"],
            "by name; the old one from its model and firmware (a designator the catalogue does not name as it is)"
        );
        let m = &phones[2];
        assert_eq!(
            (m.key.as_str(), m.lle, m.memory, m.snapshots, m.made),
            ("phone:my-phone", true, false, 2, 5)
        );
        assert_eq!(m.image.as_deref(), Some("dies/b/r3/final.nor"));
        assert_eq!(m.firmware, "V 01.08");
        assert!(m.why.is_none());
        assert!(phones[0].memory && phones[0].image.as_deref() == Some("dies/b/r3/final.nor"));
        assert!(phones[1].why.as_deref().is_some_and(|w| w.contains("no longer here")));
        assert_eq!(phones[1].board, "", "its record names no board");
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].used_by, ["phone:my-phone", &format!("phone:{}", old.slug)]);
        assert_eq!(cards[0].source, ImageSource::ReadyMade);
        assert!(persons_snapshot("snap-20260930-101500.snap") && !persons_snapshot("rewind-lle-1.snap"));
        assert_eq!(
            new_name(&img("AB-12", "1.0", 3, true)),
            "AB-12 V 1.0",
            "a designator the catalogue does not name stays"
        );
    }

    /// An image replaced in its place by another of its build (made again, or of another variant): a phone that has run
    /// goes on from its own memory, one that never ran starts from the image there now.
    #[test]
    fn a_phone_that_ran_keeps_its_memory_when_its_image_is_replaced() {
        let key = "dies/b/r3/final.nor";
        let made = |slug: &str, die: Option<PhoneImage>| FolderFacts {
            slug: slug.into(),
            record: Some(PhoneRecord {
                name: slug.into(),
                image: key.into(),
                image_sha256: "01".repeat(32),
                ..PhoneRecord::default()
            }),
            die,
            ..FolderFacts::default()
        };
        let ran = made("ran", Some(img("AB-12", "01.08", 7, true)));
        let new = made("new", None);
        for sha in [1, 2] {
            let there = vec![ImageFacts {
                key: key.into(),
                img: img("AB-12", "01.08", sha, true),
                source: ImageSource::ReadyMade,
                media: None,
            }];
            let runs = |f: &FolderFacts| f.machine(&there).map(|i| i.sha256[0]);
            assert_eq!((runs(&ran), runs(&new)), (Some(7), Some(sha)));
            let (phones, _) = cards(&[ran.clone(), new.clone()], &there);
            assert!(phones.iter().all(|p| p.why.is_none()), "{phones:?}");
            assert_eq!(phones.iter().map(|p| p.memory).collect::<Vec<_>>(), [false, true]);
        }
    }

    /// A phone whose own die nothing here identifies (one brought in from a host that runs its family's machine) keeps the
    /// board its record says it was made as, which tells a page that offers the family which module runs it; one that
    /// identifies keeps its own.
    #[test]
    fn a_phone_this_host_cannot_identify_keeps_the_board_it_was_made_as() {
        let record = |board: &str| PhoneRecord {
            name: "Brought in".into(),
            image: "dies/zz37-0100/r3/final.nor".into(),
            board: board.into(),
            imported: true,
            ..PhoneRecord::default()
        };
        let brought = FolderFacts {
            slug: "brought-in".into(),
            record: Some(record("zz37-0100")),
            die: Some(img("", "", 9, false)),
            ..FolderFacts::default()
        };
        let (phones, _) = cards(&[brought], &[]);
        let p = &phones[0];
        assert_eq!((p.board.as_str(), p.revision.as_str()), ("zz37-0100", "zz37-0100"));
        assert!(
            p.why.as_deref().is_some_and(|w| w.contains("has no identity block")),
            "{:?}",
            p.why
        );
        assert_eq!((p.model.as_str(), p.product.as_str()), ("?", ""));
        // an empty board in the record: none
        let blank = FolderFacts {
            slug: "blank".into(),
            record: Some(record("")),
            die: Some(img("", "", 9, false)),
            ..FolderFacts::default()
        };
        assert_eq!(cards(&[blank], &[]).0[0].board, "");
    }

    /// A phone and an image of a model this build leaves out keep the model's name and type designator, which tell a page
    /// that offers the family which module runs them, and say that the model is not in this version, never that they
    /// are no flash image.
    #[test]
    fn a_phone_and_an_image_of_a_model_this_build_leaves_out_keep_its_name() {
        for h in ngfxe_catalogue::held::HELD_BACK {
            let of_it = PhoneImage {
                held: Some(*h),
                refusal: Some(ImageRefusal::NoIdentity),
                ..img("", "", 9, false)
            };
            let kept = FolderFacts {
                slug: "kept".into(),
                die: Some(of_it.clone()),
                ..FolderFacts::default()
            };
            let image = ImageFacts {
                key: "images/mine.nor".into(),
                img: of_it,
                source: ImageSource::File,
                media: None,
            };
            let (phones, images) = cards(&[kept], &[image]);
            let (p, i) = (&phones[0], &images[0]);
            let named = format!("{} ({})", h.model, h.product);
            let short = h.model.strip_prefix("Nokia ").unwrap_or(h.model);
            let why = format!("The {short} isn't available in this version of ngfxe yet.");
            assert_eq!((&p.model, p.product.as_str()), (&named, h.product));
            assert_eq!((&i.model, i.product.as_str()), (&named, h.product));
            assert_eq!(p.why.as_ref(), Some(&why));
            assert_eq!((i.why.as_ref(), i.refusal), (Some(&why), None));
        }
    }

    /// An image's mark by its die id: none for a reference build's reference die, untested variant for its other
    /// variants (named by their stamps), untested version for a version no build registers (named by its stamp, else
    /// its product's reference variant's group); none for an image no factory made.
    #[test]
    fn an_image_s_mark_is_its_die_s() {
        let (p, b) = ngfxe_catalogue::CATALOGUE
            .builds()
            .find(|(p, b)| b.reference_die().is_some() && p.reference_variant.is_some())
            .expect("a build of record");
        let made = |build: &str, variant: Option<&str>| PhoneImage {
            factory: Some((build.to_owned(), 3, String::new())),
            variant: variant.map(str::to_owned),
            ..img(p.designator, "01.00", 1, true)
        };
        assert_eq!(variant_of(&made(b.id, None)), None);
        assert_eq!(
            variant_of(&img(p.designator, "01.00", 1, true)),
            None,
            "no factory made it"
        );
        assert_eq!(
            variant_of(&made(&format!("{}-0599999", b.id), Some("Euro Z"))),
            Some(ImageVariant {
                name: "Euro Z".into(),
                trial: Trial::NotTrialled
            })
        );
        assert_eq!(
            variant_of(&made(b.id, Some("Euro Y"))).map(|v| (v.name, v.trial)),
            Some(("Euro Y".to_owned(), Trial::NotTrialled)),
            "made while another variant was the reference one"
        );
        let slug = ngfxe_catalogue::ids::slug(p.designator);
        let unlisted = format!("{slug}-v9998");
        assert_eq!(
            variant_of(&made(&unlisted, Some("Euro Y"))).map(|v| (v.name, v.trial)),
            Some(("Euro Y".to_owned(), Trial::NotTested))
        );
        let group = p.reference_variant.and_then(|v| v.group.value()).unwrap_or_default();
        assert_eq!(
            variant_of(&made(&format!("{unlisted}-bare"), None)).map(|v| (v.name, v.trial)),
            Some((group.to_owned(), Trial::NotTested)),
            "an older stamp names none: its product's reference variant's group"
        );
    }
}
