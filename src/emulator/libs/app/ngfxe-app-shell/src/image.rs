// SPDX-License-Identifier: MPL-2.0

//! An image identified the way the machine identifies it (`ngfxe identify`'s facts), with no machine built or linked:
//! the image staged and its identity block read in its MCU span by the firmware tools (`ngfxe-fw-write`,
//! `ngfxe-fw-mcu`), paired with a board by the catalogue (its pairing and legality), that board's card read from its
//! descriptors' roles (`ngfxe_catalogue::card`), the die's base checked against the address the image is linked for,
//! its entry decoded as `ngfxe identify` decodes it, its size against the board's NOR: the steps `Session::open` takes
//! first, in its order and with its words. Tests hold the two equal: every registered board's card against the facts
//! its node builds from, the registered builds' dies against the assembly's resolution
//! (`tests/tests/app_shell_card.rs`). Every name shown comes from the image or the catalogue; a refusal reads as the
//! launcher's words for `ngfxe run`'s.
//!
//! Bytes in, facts out: the caller reads the file (natively `crate::native::images` reads the die caches and the recent
//! list; on the web the machine worker reads OPFS). The die caches' names are here too as pure functions of a path:
//! each build's current die is `<cache>/<build>/r<N>/final.nor` of its newest factory revision (a die of an older
//! revision is not the build's), else `<cache>/<build>/final.nor`.

use std::path::{Path, PathBuf};

use ngfxe_catalogue::card::BoardCard;
use ngfxe_catalogue::{FirmwareIdentity, Refusal, RefusalKind};
use ngfxe_desc::content::{ContentCaps, ContentKind, InstallRecipe, Transport, UserStep};
use ngfxe_desc::{Board, ImageRole, NandKind, PartRef, Product, Role};
use ngfxe_fw_mcu::ident::{FwIdent, IdentError};
use ngfxe_fw_write::lay::{Content, Input as LayInput};

use crate::face;
use ngfxe_app_model::content::received::PC_NAME;
use ngfxe_app_model::content::{SendWay, SendsFiles, Via};
use ngfxe_app_model::folder::ImageStamp;
use ngfxe_app_model::options::BoardTraits;
use ngfxe_app_proto::face::Face;
use ngfxe_app_proto::library::ImageRefusal;
use ngfxe_catalogue::held::{HeldBack, held_back};
use ngfxe_emu_proto::factory::{self, rev_number};
use ngfxe_emu_proto::options::PdchSlots;
use ngfxe_emu_proto::smart::Smart;

/// The largest file the machine stages (the laying's, [`ngfxe_fw_write::lay::STAGE_MAX`]).
pub const STAGE_MAX: u64 = ngfxe_fw_write::lay::STAGE_MAX as u64;

/// An image, identified.
#[derive(Clone, Debug, Default)]
pub struct PhoneImage {
    /// The file.
    pub path: PathBuf,
    /// Shown: the build's folder for a die of a cache, else the file's name.
    pub name: String,
    /// Found in a die cache.
    pub from_cache: bool,
    /// Its length.
    pub size: u64,
    /// Identified, paired, decodes: it can run.
    pub ok: bool,
    /// A whole die (`--flash`), else an MCU image (`--firmware`: no language pack, no content).
    pub whole_die: bool,
    /// The identity block's product (`RH-20`).
    pub product: String,
    /// Its MCU SW version.
    pub version: String,
    /// Its date.
    pub date: String,
    /// The decoded entry.
    pub entry: Option<u32>,
    /// Why it cannot run (when not `ok`).
    pub why: String,
    /// The kind of that refusal, where a page words it by kind.
    pub refusal: Option<ImageRefusal>,
    /// The model it is of, where this build is built without that model's family (`crate::intake::held_image`): it
    /// cannot run here, and the build that has the family runs it.
    pub held: Option<HeldBack>,
    /// Whether what it is was judged from the file itself: its bytes identified ([`identify_bytes`]), or its size, read
    /// from the file, one no image has ([`size_refusal`]). `false` where the file could not be read (gone, held
    /// elsewhere, not opened): its `why` then says so, and nothing of what it holds
    /// (`crate::intake::Models::unusable`).
    pub judged: bool,
    /// The SHA-256 of its content (the phone folder's hash).
    pub sha256: [u8; 32],
    /// The machine it resolves to (when `ok`).
    pub machine: Option<MachineInfo>,
    /// The factory's stamp beside it (`stamp.json`), when there is one: its build, revision and SHA-256.
    pub factory: Option<(String, u32, String)>,
    /// The variant its stamp names, where the factory made it of another than the product's reference variant: the
    /// variant's name ([`factory_variant_of`]).
    pub variant: Option<String>,
    /// The DSP choices a launcher offers (`hle`, `lle`), its default first (when `ok`): its registered build's offer,
    /// the stand-in only for a program it admits; for an image no registered build names, the DSP's own code alone
    /// (`ngfxe_catalogue::support::dsp_offer`).
    pub dsp: Vec<String>,
}

/// The machine an image resolves to, for the machine panel.
#[derive(Clone, Debug, Default)]
pub struct MachineInfo {
    /// The board's id.
    pub board_id: String,
    /// Its title.
    pub board_title: String,
    /// The silicon, id and title.
    pub silicon: String,
    /// The companion, id and title.
    pub companion: String,
    /// What is fitted (`screen 130 x 130, 23 keys, a camera`; a board with signalling lights adds
    /// `…, 4 signal lights`).
    pub fitted: String,
    /// The machine configuration and its hash (`ngfxe identify`'s).
    pub config: String,
    /// What the options need to know of the board.
    pub traits: BoardTraits,
    /// The phone as the window draws it.
    pub face: Face,
}

impl PhoneImage {
    /// An image at `path` not identified yet: its name from the path (`image_name`).
    #[must_use]
    pub fn at(path: &Path) -> PhoneImage {
        PhoneImage {
            path: path.to_path_buf(),
            name: image_name(path),
            ..PhoneImage::default()
        }
    }

    /// The SHA-256, hex.
    #[must_use]
    pub fn sha256_hex(&self) -> String {
        ngfxe_digest::HexDigits::<64>::of(&self.sha256).to_string()
    }

    /// The phone folder's name for it.
    #[must_use]
    pub fn slug(&self) -> String {
        ngfxe_app_model::folder::slug(&self.product, &self.version, &self.sha256)
    }

    /// The record a phone folder made from it keeps.
    #[must_use]
    pub fn stamp(&self) -> ImageStamp {
        let (build, factory, factory_stamp) = self.factory.clone().unwrap_or_default();
        ImageStamp {
            source: self.path.display().to_string(),
            size: self.size,
            sha256: self.sha256_hex(),
            product: self.product.clone(),
            version: self.version.clone(),
            build,
            factory,
            factory_stamp,
            imported_from: String::new(),
        }
    }
}

/// The build folder of a die in a cache: the folder above a revision's (`<cache>/<build>/r<N>/final.nor`), else the
/// die's own folder (`<cache>/<build>/final.nor`).
#[must_use]
fn build_dir(die: &Path) -> Option<PathBuf> {
    let d = die.parent()?;
    let named = d.file_name()?.to_string_lossy().into_owned();
    if rev_number(&named).is_some() {
        d.parent().map(Path::to_path_buf)
    } else {
        Some(d.to_path_buf())
    }
}

/// The name shown for an image: a cache's die is named by its build.
#[must_use]
fn image_name(path: &Path) -> String {
    let base = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    if factory::is_die(&base)
        && let Some(b) = build_dir(path).and_then(|b| b.file_name().map(|n| n.to_string_lossy().into_owned()))
    {
        return b;
    }
    base
}

/// A model's marketing name from the catalogue, by the type designator an image's identity block carries (`RH-20` →
/// `Nokia 6220`); the designator itself where the catalogue names none.
#[must_use]
pub fn model_name(designator: &str) -> String {
    ngfxe_catalogue::CATALOGUE
        .products()
        .find(|p| p.designator == designator)
        .map(|p| p.model_name())
        .or_else(|| held_back(designator).map(|h| h.model))
        .unwrap_or(designator)
        .to_owned()
}

/// A model for people: its marketing name and its type designator (`Nokia 6220 (RH-20)`); `?` for none.
#[must_use]
pub fn model_words(designator: &str) -> String {
    if designator.is_empty() {
        return "?".to_owned();
    }
    let name = model_name(designator);
    if name == designator {
        name
    } else {
        format!("{name} ({designator})")
    }
}

/// A hardware revision for people, by its board's id (`rh20-0901` → `HWID 0901`, or `HWID 0901–0903` for a range): the
/// catalogue's HWID (`ngfxe_catalogue::support::revision_name`); nothing where none is known, or for no board.
#[must_use]
pub fn revision_words(board_id: &str) -> String {
    ngfxe_catalogue::CATALOGUE
        .board(board_id)
        .map_or_else(|| board_id.to_owned(), ngfxe_catalogue::support::revision_name)
}

/// The firmware for people (`V 04.08`): the MCU SW version as the identity block spells it, keeping its leading letter
/// (a build's `a4.08`).
#[must_use]
pub fn firmware_words(version: &str) -> String {
    if version.is_empty() {
        "?".to_owned()
    } else {
        format!("V {version}")
    }
}

/// The factory's `stamp.json` bytes read: its build, its revision (`key.factory`) and its SHA-256.
#[must_use]
pub fn factory_stamp_of(bytes: &[u8]) -> Option<(String, u32, String)> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let build = v.get("build")?.as_str()?.to_owned();
    let rev = v
        .get("key")
        .and_then(|k| k.get("factory"))
        .and_then(serde_json::Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0);
    Some((build, rev, ngfxe_digest::sha256_hex(bytes).to_string()))
}

/// The variant the factory's `stamp.json` bytes name: the stamp's `variant.name`, else its group, else its language
/// pack's letter; `None` for a stamp of the product's reference variant (which names none). A stamp that names none of
/// an image made while another variant was the reference is named by the language pack it was laid from
/// (`earlier_reference`).
#[must_use]
pub fn factory_variant_of(bytes: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let Some(variant) = v.get("variant") else {
        return earlier_reference(&v);
    };
    let text = |k: &str| variant.get(k).and_then(serde_json::Value::as_str).map(str::to_owned);
    text("name")
        .or_else(|| text("group"))
        .or_else(|| text("letter").map(|l| format!("language pack {l}")))
        .or_else(|| Some(String::from("another variant")))
}

/// On how many timeslots the operator network carries the downloads of the phone on `board_id`: as many as its product
/// says ([`ngfxe_desc::Abilities::download_slots`]), one where it says nothing.
#[must_use]
pub fn slots_of_board(board_id: &str) -> PdchSlots {
    ngfxe_catalogue::CATALOGUE
        .product_of(board_id)
        .and_then(|p| p.abilities.download_slots.value())
        .and_then(|n| PdchSlots::from_number(i64::from(n)))
        .unwrap_or_default()
}

/// The variant of an image whose build had another reference variant when it was made, by the stamp's own record of the
/// language pack it was laid from (`key.recipe.ppm`): the product's variant of that pack, else the pack by its letters.
/// `None` for today's reference variant, and where the stamp or the build's pins do not say.
fn earlier_reference(stamp: &serde_json::Value) -> Option<String> {
    let (product, build) = ngfxe_catalogue::CATALOGUE.build(stamp.get("build")?.as_str()?)?;
    let laid = stamp.get("key")?.get("recipe")?.get("ppm")?.as_str()?;
    let reference = product.reference_variant?.pack(ImageRole::Ppm)?;
    // the packs of one version differ in their letters alone
    let stem = build.pins?.member(ImageRole::Ppm)?.strip_suffix(reference)?;
    let letters = laid.strip_prefix(stem).filter(|l| !l.is_empty() && *l != reference)?;
    product
        .variants
        .iter()
        .find(|v| v.pack(ImageRole::Ppm) == Some(letters))
        .and_then(|v| v.group.value())
        .map_or_else(|| Some(format!("language pack {letters}")), |g| Some((*g).to_owned()))
}

/// The machine panel's facts of a board.
#[must_use]
fn machine_info(facts: &BoardCard, config: String, ident: Option<(&str, &str, &str)>, image: &str) -> MachineInfo {
    let face = face::face_of(facts, ident, image);
    let mut fitted = format!("screen {} x {}, {} keys", face.lcd_w, face.lcd_h, face.key_count());
    if facts.camera {
        fitted.push_str(", a camera");
    }
    if facts.ir {
        fitted.push_str(", IrDA");
    }
    // its signalling lights, which make the stage offer Phone lights, counted by group (a grip's two colours are one)
    let mut groups: Vec<&str> = face
        .lights
        .iter()
        .filter(|l| l.signals)
        .map(|l| l.group.as_str())
        .collect();
    groups.sort_unstable();
    groups.dedup();
    match groups.len() {
        0 => {}
        1 => fitted.push_str(", a signal light"),
        n => fitted.push_str(&format!(", {n} signal lights")),
    }
    if let Some(p) = facts.panels.first() {
        fitted.push_str(&format!(", panel {p}"));
    }
    MachineInfo {
        board_id: facts.board_id.to_owned(),
        board_title: facts.board_title.to_owned(),
        silicon: format!("{} -- {}", facts.silicon_id, facts.silicon_title),
        companion: format!("{} -- {}", facts.companion_id, facts.companion_title),
        fitted,
        config,
        traits: BoardTraits {
            battery_pack: facts.battery,
            camera: facts.camera,
            ir: facts.ir,
            cover: facts.cover,
            cover_shell: facts.cover_shell,
            pop_port: facts.pop_port,
            mail: face.abilities.mail != ngfxe_app_proto::face::FaceProgram::No,
            stream: face.abilities.stream != ngfxe_app_proto::face::FaceProgram::No,
            packet_slots: slots_of_board(facts.board_id),
            sync: face.abilities.sync != ngfxe_app_proto::face::FaceProgram::No,
        },
        face,
    }
}

/// Why a file of `size` bytes cannot be an image, before it is read (the staging limits): its kind and words, or `None`.
#[must_use]
pub fn size_refusal(size: u64) -> Option<(ImageRefusal, String)> {
    if size == 0 {
        return Some((ImageRefusal::Unreadable, "cannot be read".to_owned()));
    }
    if !(0x200..=STAGE_MAX).contains(&size) {
        return Some((ImageRefusal::NotAnImage, format!("is {size} bytes: not a phone image")));
    }
    None
}

/// The machine an image resolves to.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ImageMachine {
    /// A whole die's length on its board: its NOR's (the card's), or the boot slot's where the board lays its NOR dies
    /// end to end (a WD2 board's).
    pub die_bytes: u64,
    /// The board and its machine.
    pub card: BoardCard,
    /// The image's identity, when it carries one.
    pub ident: Option<FwIdent>,
    /// The machine configuration's id (`board+silicon+companion`).
    pub config_id: String,
    /// Its hash.
    pub config_hash: u64,
    /// The image's decoded entry, when it decodes.
    pub entry: Option<u32>,
    /// What a launcher offers to run its DSP, its default first ([`PhoneImage::dsp`]).
    pub dsp: Vec<String>,
    /// The identified accessories its board's connectors take that its build's own table holds, by id: the ones its
    /// firmware identifies (none where the image is no reference build, or its build's table is not read).
    pub identified: Vec<&'static str>,
    /// The way its menus take its browser to the operator's home page: its build's content caps' measured fact
    /// (`ContentCaps::browser_home`); `None` for a build the catalogue does not list, or one not measured.
    pub browser_home: Option<&'static str>,
    /// The ways its build takes content by ([`send_ways`]); none for a build the catalogue does not list.
    pub send_ways: Vec<SendWay>,
    /// How its software sends files to a computer that is there for it ([`sends_files`]); `None` where it does not.
    pub sends: Option<SendsFiles>,
    /// What its build takes from a computer, in words ([`takes`]); `None` for a build the catalogue does not list.
    pub takes: Option<String>,
    /// How it is synchronised with a computer ([`sync_way`]); `None` for a build that was not seen to.
    pub sync_way: Option<SendWay>,
    /// The further ways ([`sync_also`]).
    pub sync_also: Vec<SendWay>,
    /// It shows no result of that ([`sync_quiet`]).
    pub sync_quiet: bool,
    /// Why its own Sync program is not used over the network ([`ngfxe_catalogue::Resolved::sync_off`]).
    pub sync_off: Option<&'static str>,
    /// Its own files can be read from its flash (*Phone content*): a build whose content facts the catalogue lists and
    /// whose stores are read.
    pub files: bool,
    /// It has a slot for a memory card.
    pub card_slot: bool,
    /// The letter the phone has for that card's drive ([`card_letter`]).
    pub card_drive: Option<char>,
    /// The way its menus reach the files of its memory card: its product's fact (`Abilities::card_menu`); `None` where
    /// it is not known, or the image names no product.
    pub card_menu: Option<&'static str>,
    /// An app installed from its card can stand under a number: its product's fact too (`Abilities::card_apps_numbered`).
    pub card_apps_numbered: bool,
    /// Where its menus take cell broadcasts: its product's fact too (`Abilities::broadcast_menu`).
    pub broadcast_menu: Option<&'static str>,
    /// Where its menus clear the pages its browser keeps: its product's fact too (`Abilities::cache_menu`).
    pub cache_menu: Option<&'static str>,
    /// Where its gallery uploads pictures: its product's fact too (`Abilities::upload_menu`).
    pub upload_menu: Option<&'static str>,
    /// It shows only what came on the air after a topic was turned on there (`Abilities::broadcast_topic_first`).
    pub broadcast_topic_first: bool,
    /// The special texts it takes ([`special_texts`]); `None` where they are not known.
    pub special_texts: Option<Vec<Smart>>,
    /// It shows a flash text as it comes (`Abilities::flash_texts`).
    pub flash_texts: bool,
}

/// The special texts `product`'s software takes, by its fact (`Abilities::special_texts`).
#[must_use]
pub fn special_texts(product: &Product) -> Option<Vec<Smart>> {
    let names = product.abilities.special_texts.value()?;
    Some(names.iter().filter_map(|n| Smart::from_name(n)).collect())
}

/// The letter a phone's programs know its memory card's drive by (`E`), where files go onto the card by a route
/// ([`ContentCaps::card_drive`]).
#[must_use]
pub fn card_letter(caps: &ContentCaps) -> Option<char> {
    caps.card_drive()?.chars().next()
}

/// The ways a build's content caps take content by, the cable first, each with the person's steps on the phone first
/// (turning infrared or Bluetooth on), and what goes another way: what the face offers the install queue's *Send by*.
#[must_use]
pub fn send_ways(caps: &ContentCaps) -> Vec<SendWay> {
    let mut ways: Vec<SendWay> = caps
        .transports
        .iter()
        .map(|t| SendWay {
            others: others(caps, t.transport),
            ..way(t.transport, t.before)
        })
        .collect();
    ways.sort_by_key(|w| w.via != Via::Cable);
    ways
}

/// How a build's software sends files to a computer that is there for it, by its content caps; `None` for one of which
/// no file was seen to arrive.
#[must_use]
pub fn sends_files(caps: &ContentCaps) -> Option<SendsFiles> {
    (!caps.sends.is_empty()).then(|| SendsFiles {
        pc: PC_NAME.to_owned(),
        by: caps.sends.iter().map(|s| via(s.transport)).collect(),
    })
}

const fn via(t: Transport) -> Via {
    match t {
        Transport::Fbus => Via::Cable,
        Transport::Irda => Via::Infrared,
        Transport::Bluetooth => Via::Bluetooth,
        Transport::Usb => Via::Usb,
    }
}

/// What a build takes from a computer, as the page says it (`Java apps, ringtones, pictures and business cards`): every
/// kind the phone has a place of its own for ([`ContentCaps::has_a_place_for`]). `None` where there is none.
#[must_use]
pub fn takes(caps: &ContentCaps) -> Option<String> {
    in_words(|kinds| kinds.iter().any(|k| caps.has_a_place_for(*k)))
}

/// The kinds that are apps, each by itself.
const APPS: [ContentKind; 2] = [ContentKind::MidletSuite, ContentKind::SymbianApp];

/// The kinds that `has` says yes to, in the page's words, as a sentence begins; it is asked of those that share a word
/// together. `None` where there is none.
fn in_words(has: impl Fn(&[ContentKind]) -> bool) -> Option<String> {
    use ContentKind as K;
    let apps = match APPS.map(|k| has(&[k])) {
        [true, true] => Some("Java and Symbian apps"),
        [true, false] => Some("Java apps"),
        [false, true] => Some("Symbian apps"),
        [false, false] => None,
    };
    let files: [(&[K], &str); 7] = [
        (&[K::Mp3, K::Aac], "music"),
        (&[K::ThreeGp], "video clips"),
        (&[K::Midi, K::NokiaTone], "ringtones"),
        (&[K::Amr], "recordings"),
        (&[K::Jpeg, K::Gif, K::Png, K::Bmp, K::Wbmp], "pictures"),
        (&[K::VCard], "business cards"),
        (&[K::VCalendar], "calendar entries"),
    ];
    let files = files.iter().filter(|(kinds, _)| has(kinds));
    let mut said: Vec<&str> = apps.into_iter().chain(files.map(|(_, words)| *words)).collect();
    let last = said.pop()?;
    let mut text = if said.is_empty() {
        last.to_owned()
    } else {
        format!("{} and {last}", said.join(", "))
    };
    // it stands at the head of a sentence, and a phone may take no app
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Some(text)
}

/// What goes another way than by `chosen`, a sentence for each way: the kinds with a place on the phone that no route
/// takes by it. Each goes by its first route, as in the queue.
fn others(caps: &ContentCaps, chosen: Transport) -> Vec<String> {
    let instead = |kinds: &[ContentKind]| {
        let routes = kinds.iter().flat_map(|k| caps.routes_of(*k));
        let kept = routes.filter(|r| !matches!(r.recipe, InstallRecipe::FsPathInto));
        let mut links = kept.map(|r| r.transport);
        let first = links.next()?;
        (first != chosen && !links.any(|l| l == chosen)).then_some(first)
    };
    let sentence = |link: Transport| {
        let over = match link {
            Transport::Fbus => "over the cable",
            Transport::Irda => "by infrared",
            Transport::Bluetooth => "over Bluetooth",
            Transport::Usb => "over the USB cable",
        };
        let said = in_words(|kinds| instead(kinds) == Some(link))?;
        let apps = in_words(|kinds| kinds.iter().any(|k| APPS.contains(k)) && instead(kinds) == Some(link));
        let go = match said.as_str() {
            _ if apps.as_ref() == Some(&said) => "are installed",
            "Music" => "goes",
            _ => "go",
        };
        Some(format!("{said} {go} {over}."))
    };
    caps.transports.iter().filter_map(|t| sentence(t.transport)).collect()
}

/// The way a build's contacts and calendar are synchronised with a computer, with the person's steps on the phone first.
#[must_use]
pub fn sync_way(caps: &ContentCaps) -> Option<SendWay> {
    let t = caps.syncs.first()?.transport;
    Some(way(t, caps.transport(t).map_or(&[], |c| c.before)))
}

/// The further ways, of a build without the FBUS cable: with that one, the cable alone is offered.
#[must_use]
pub fn sync_also(caps: &ContentCaps) -> Vec<SendWay> {
    let before = |t| caps.transport(t).map_or(&[][..], |c| c.before);
    let also = caps.syncs.iter().skip(1).filter(|_| caps.in_order());
    also.map(|s| way(s.transport, before(s.transport))).collect()
}

/// Whether the phone shows nothing at the end of that.
#[must_use]
pub fn sync_quiet(caps: &ContentCaps) -> bool {
    caps.syncs.first().is_some_and(|s| s.quiet)
}

fn way(transport: Transport, before: &[UserStep]) -> SendWay {
    SendWay {
        via: via(transport),
        before: before.iter().map(|s| s.text.to_owned()).collect(),
        others: Vec::new(),
    }
}

/// Why an image resolves to no machine.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ResolveError {
    /// It carries identity blocks for two products, and no board names the machine.
    TwoProducts,
    /// The catalogue refused the board, in its words.
    Catalogue(Refusal),
    /// Any other refusal — the staging's, the silicon's link base, a fact the card needs — in its words.
    Other(String),
}

/// The machine the whole-die or MCU image `bytes` (named `name` in a refusal) resolves to, with no board named: the
/// refusals in their fixed order (the image's size, two products, the catalogue's refusal, a silicon that decodes the
/// flash elsewhere than the image is linked).
///
/// # Errors
///
/// [`ResolveError`]: why it resolves to none.
pub fn image_machine(name: &str, bytes: &[u8]) -> Result<ImageMachine, ResolveError> {
    let staged = ngfxe_fw_write::lay::stage(&LayInput {
        name,
        content: Content::Bytes(bytes),
    })
    .map_err(|r| ResolveError::Other(r.to_string()))?;
    #[cfg(feature = "tiku")]
    if let Some(m) = little_endian::image_machine(name, staged) {
        return m;
    }
    #[cfg(feature = "wd2")]
    if let Some(m) = wd2::image_machine(name, staged) {
        return m;
    }
    let facts = ngfxe_fw_mcu::image_facts(staged);
    let identity = match &facts.identity {
        Ok(id) => FirmwareIdentity {
            product: Some(&id.product),
            version: Some(&id.version),
            product_type: None,
            key: None,
        },
        Err(IdentError::TwoProducts { .. }) => return Err(ResolveError::TwoProducts),
        Err(_) => FirmwareIdentity::default(),
    };
    let r = ngfxe_catalogue::resolve(&identity, None).map_err(ResolveError::Catalogue)?;
    let card = ngfxe_catalogue::card::card(&r).map_err(ResolveError::Other)?;
    let linked = ngfxe_fw_mcu::DCT4_LINK_BASE;
    if card.flash_base != linked {
        return Err(ResolveError::Other(format!(
            "{name} is linked for flash at 0x{linked:08X}; silicon {} decodes it at 0x{:08X}",
            card.silicon_id, card.flash_base
        )));
    }
    Ok(ImageMachine {
        die_bytes: u64::from(card.flash_bytes),
        card,
        ident: facts.identity.ok(),
        config_id: r.machine_config_id(),
        config_hash: r.machine_config_hash(),
        entry: facts.entry.ok(),
        dsp: ngfxe_catalogue::support::dsp_offer(&ngfxe_catalogue::CATALOGUE, r.build, r.pairing, r.board),
        identified: r
            .board
            .connectors
            .iter()
            .flat_map(|c| c.options.iter())
            .filter(|a| {
                a.kind
                    .identity()
                    .is_some_and(|id| r.build.and_then(|b| b.accessory_ids).is_some_and(|t| t.holds(id)))
            })
            .map(|a| a.id)
            .collect(),
        browser_home: r.build.and_then(|b| b.content).and_then(|c| c.browser_home.value()),
        send_ways: r.build.and_then(|b| b.content).map(send_ways).unwrap_or_default(),
        sends: r.build.and_then(|b| b.content).and_then(sends_files),
        takes: r.build.and_then(|b| b.content).and_then(takes),
        sync_way: r.build.and_then(|b| b.content).and_then(sync_way),
        sync_also: r.build.and_then(|b| b.content).map(sync_also).unwrap_or_default(),
        sync_quiet: r.build.and_then(|b| b.content).is_some_and(sync_quiet),
        sync_off: r.sync_off().map(|s| s.why),
        // a phone that keeps none takes a card all the same; the drive on a DiskOnChip is read whatever a build's links
        // take
        files: has_disk(r.board) || r.build.and_then(|b| b.content).is_some_and(|c| !c.folders.is_empty()),
        card_slot: has_card_socket(r.board),
        card_drive: r.build.and_then(|b| b.content).and_then(card_letter),
        card_menu: r.product.and_then(|p| p.abilities.card_menu.value()),
        card_apps_numbered: r.product.and_then(|p| p.abilities.card_apps_numbered.value()) == Some(true),
        broadcast_menu: r.product.and_then(|p| p.abilities.broadcast_menu.value()),
        cache_menu: r.product.and_then(|p| p.abilities.cache_menu.value()).flatten(),
        upload_menu: r.product.and_then(|p| p.abilities.upload_menu.value()),
        broadcast_topic_first: r.product.and_then(|p| p.abilities.broadcast_topic_first.value()) == Some(true),
        special_texts: r.product.and_then(special_texts),
        flash_texts: r.product.and_then(|p| p.abilities.flash_texts.value()) == Some(true),
    })
}

/// Whether a node of `board` keeps its files on a DiskOnChip.
fn has_disk(board: &Board) -> bool {
    let parts = board.nodes.iter().flat_map(|n| n.parts);
    let mut kinds = parts.filter_map(|p| match p.fit.default_part() {
        Some(PartRef::Nand(n)) => n.kind.value(),
        _ => None,
    });
    kinds.any(|kind| matches!(kind, NandKind::DiskOnChipG3))
}

/// Whether a node of `board` has a memory card's socket, as its parts say: the socket's lines, or the card's supply.
fn has_card_socket(board: &Board) -> bool {
    let mut roles = board.nodes.iter().flat_map(|n| n.roles());
    roles.any(|(_, role)| matches!(role, Role::Card | Role::MmcInterface))
}

/// The identity block the image `bytes` (named `name`) carries in its MCU span, read as [`image_machine`] reads it, the
/// image staged first: what names an image's firmware whether or not a machine takes it; `None` for bytes the staging
/// refuses. A little-endian image (the TIKU family's) is read by its own rule in every build, the family's modules or
/// not (`ngfxe_fw_mcu::little_endian_identity`), so a build without the family still says whose it is.
#[must_use]
pub fn identity_of(name: &str, bytes: &[u8]) -> Option<Result<FwIdent, IdentError>> {
    let staged = ngfxe_fw_write::lay::stage(&LayInput {
        name,
        content: Content::Bytes(bytes),
    })
    .ok()?;
    ngfxe_fw_mcu::little_endian_identity(staged).or_else(|| Some(ngfxe_fw_mcu::image_facts(staged).identity))
}

/// The identified accessories `face` offers: those of `known` that the build's own table holds
/// ([`ImageMachine::identified`]), the only ones its firmware identifies and so the only ones that plug in.
fn known_accessories(face: &mut Face, known: &[&str]) {
    for c in &mut face.connectors {
        c.options.retain(|a| !a.identified || known.contains(&a.id.as_str()));
    }
}

/// Identifies a whole file's bytes into `out` (whose path and name are set), as a listing does: its size judged first
/// ([`size_refusal`]: nothing read of a size no image has), then its bytes ([`identify_bytes`]). Never fails (what
/// cannot run says why); the verdict is the file's own ([`PhoneImage::judged`]).
pub fn identify_file(out: &mut PhoneImage, bytes: &[u8]) {
    out.size = bytes.len() as u64;
    out.judged = true;
    match size_refusal(out.size) {
        Some((kind, why)) => (out.refusal, out.why) = (Some(kind), why),
        None => identify_bytes(out, bytes),
    }
}

/// Identifies an image's bytes into `out` (whose path and name are set). Never fails: an image that cannot run says
/// why.
#[inline(never)]
pub fn identify_bytes(out: &mut PhoneImage, bytes: &[u8]) {
    out.size = bytes.len() as u64;
    out.judged = true;
    out.sha256 = ngfxe_digest::sha256(bytes);
    let name = out.path.display().to_string();
    let res = match image_machine(&name, bytes) {
        Ok(r) => Box::new(r),
        Err(e) => {
            out.held = crate::intake::held_image(&name, bytes);
            out.why = match e {
                ResolveError::TwoProducts => {
                    "carries identity blocks for two different products (the runner needs --board)".to_owned()
                }
                ResolveError::Catalogue(refusal) if refusal.kind == RefusalKind::NoIdentity => {
                    out.refusal = Some(ImageRefusal::NoIdentity);
                    "has no identity block: not a DCT-4 MCU image, or an encrypted one".to_owned()
                }
                ResolveError::Catalogue(refusal) => refusal.why,
                ResolveError::Other(why) => why,
            };
            return;
        }
    };
    if let Some(id) = &res.ident {
        out.product.clone_from(&id.product);
        out.version.clone_from(&id.version);
        out.date.clone_from(&id.date);
    }
    out.entry = res.entry;
    if res.entry.is_none() {
        "does not decode as a DCT-4 MCU image (an encrypted image looks like this)".clone_into(&mut out.why);
        return;
    }
    let flash = res.die_bytes;
    if out.size > flash {
        out.why = format!("is {} bytes; board {}'s NOR is {flash}", out.size, res.card.board_id);
        return;
    }
    out.whole_die = out.size == flash;
    out.dsp.clone_from(&res.dsp);
    let config = format!("{} (hash {:016X})", res.config_id, res.config_hash);
    let ident = res
        .ident
        .as_ref()
        .map(|i| (i.product.as_str(), i.version.as_str(), i.date.as_str()));
    let mut machine = machine_info(&res.card, config, ident, &name);
    known_accessories(&mut machine.face, &res.identified);
    machine.face.browser_home = res.browser_home.map(str::to_owned);
    machine.face.broadcast_menu = res.broadcast_menu.map(str::to_owned);
    machine.face.broadcast_topic_first = res.broadcast_topic_first;
    machine.face.cache_menu = res.cache_menu.map(str::to_owned);
    machine.face.upload_menu = res.upload_menu.map(str::to_owned);
    machine.face.special_texts.clone_from(&res.special_texts);
    machine.face.flash_texts = res.flash_texts;
    machine.face.send_ways.clone_from(&res.send_ways);
    machine.face.sends.clone_from(&res.sends);
    machine.face.takes.clone_from(&res.takes);
    machine.face.sync_way.clone_from(&res.sync_way);
    machine.face.sync_also.clone_from(&res.sync_also);
    machine.face.sync_quiet = res.sync_quiet;
    if let Some(why) = res.sync_off {
        machine.face.sync_off = Some(why.to_owned());
        machine.face.abilities.sync = ngfxe_app_proto::face::FaceProgram::No;
    }
    machine.face.files = res.files;
    machine.face.card_slot = res.card_slot;
    machine.face.card_drive = res.card_drive;
    machine.face.card_menu = res.card_menu.map(str::to_owned);
    machine.face.card_apps_numbered = res.card_apps_numbered;
    out.machine = Some(machine);
    out.ok = true;
}

// the little-endian image platform's reading (the TIKU family's images), with the family
#[cfg(feature = "tiku")]
mod little_endian;

// the WD2 image platform's reading of a laid die (the WD2 family's), with the family
#[cfg(feature = "wd2")]
mod wd2;

#[cfg(test)]
mod tests {
    use super::*;

    /// The identified accessories a face offers are the ones the build's own table holds: the others go, and every
    /// accessory a key carries stays.
    #[test]
    fn a_face_offers_the_identified_accessories_its_build_knows() {
        let mut face = crate::launch::tests::three_connectors();
        known_accessories(&mut face, &["car-kit"]);
        let ids: Vec<&str> = face.connectors[1].options.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["headset", "car-kit"]);
        known_accessories(&mut face, &[]);
        assert_eq!(
            face.connectors[1].options.len(),
            1,
            "a build whose table is not read: none"
        );
        assert_eq!(face.connectors[0].options.len() + face.connectors[2].options.len(), 2);
    }

    /// The special texts a model takes are named as the network names them: none is left out of its face.
    #[test]
    fn the_special_texts_are_the_network_s() {
        for p in ngfxe_catalogue::CATALOGUE.products() {
            let named = p.abilities.special_texts.value().map(<[_]>::len);
            assert_eq!(special_texts(p).map(|t| t.len()), named, "{}", p.designator);
        }
    }

    #[test]
    fn revisions_and_build_names() {
        assert_eq!(rev_number("r3"), Some(3));
        assert_eq!(rev_number("R12"), Some(12));
        assert_eq!(rev_number("r"), None);
        assert_eq!(rev_number("rx"), None);
        assert_eq!(rev_number("work"), None);
        let p = Path::new("/c/ab12-0100/r3/final.nor");
        assert_eq!(image_name(p), "ab12-0100");
        assert_eq!(image_name(Path::new("/c/ab12-0100/final.nor")), "ab12-0100");
        assert_eq!(image_name(Path::new("/x/my.bin")), "my.bin");
        assert_eq!(build_dir(p).as_deref(), Some(Path::new("/c/ab12-0100")));
        assert_eq!(
            build_dir(Path::new("/c/ab12-0100/final.nor")).as_deref(),
            Some(Path::new("/c/ab12-0100"))
        );
    }

    #[test]
    fn a_factory_stamp_reads() {
        let s = br#"{"build":"ab12-0100","key":{"factory":3}}"#;
        let (b, r, h) = factory_stamp_of(s).unwrap();
        assert_eq!((b.as_str(), r, h.len()), ("ab12-0100", 3, 64));
        assert!(factory_stamp_of(b"{}").is_none());
        // a variant's stamp names it; a reference die's names none
        assert_eq!(factory_variant_of(s), None);
        let v = br#"{"build":"ab12-0100-0510960","variant":{"name":"Euro E","group":"Euro E","letter":"E"}}"#;
        assert_eq!(factory_variant_of(v).as_deref(), Some("Euro E"));
        let l = br#"{"build":"ab12-0100-pack-e","variant":{"letter":"E","languages":["EN00"]}}"#;
        assert_eq!(factory_variant_of(l).as_deref(), Some("language pack E"));
    }

    /// The machine panel's *Fitted* row names a board's signalling lights, by group, exactly where its face lists them,
    /// and some registered board has them.
    #[test]
    fn the_fitted_row_names_the_lights_that_signal() {
        let mut lit = 0;
        for b in ngfxe_catalogue::CATALOGUE.boards() {
            let card = ngfxe_catalogue::card::board_card(b.id).unwrap();
            let info = machine_info(&card, String::new(), None, "synthetic");
            let mut groups: Vec<&str> = info
                .face
                .lights
                .iter()
                .filter(|l| l.signals)
                .map(|l| l.group.as_str())
                .collect();
            groups.sort_unstable();
            groups.dedup();
            let named = info.fitted.contains("signal light");
            assert_eq!(named, !groups.is_empty(), "{}: {}", b.id, info.fitted);
            if groups.len() > 1 {
                assert!(
                    info.fitted.contains(&format!(", {} signal lights", groups.len())),
                    "{}",
                    info.fitted
                );
                lit += 1;
            }
        }
        assert!(lit > 0, "no registered board has lights that signal");
    }

    /// A registered board's downloads go on as many timeslots as its product names, on one where it names none; each
    /// number a product names is one a cell has.
    #[test]
    fn a_board_s_downloads_go_on_the_timeslots_its_product_names() {
        for b in ngfxe_catalogue::CATALOGUE.boards() {
            let card = ngfxe_catalogue::card::board_card(b.id).unwrap();
            let traits = machine_info(&card, String::new(), None, "synthetic").traits;
            let named = ngfxe_catalogue::CATALOGUE
                .product_of(b.id)
                .unwrap()
                .abilities
                .download_slots
                .value();
            assert_eq!(traits.packet_slots.number(), named.unwrap_or(1), "{}", b.id);
        }
        assert_eq!(slots_of_board("nope"), PdchSlots::One);
    }

    #[test]
    fn sizes_are_judged_before_reading() {
        assert_eq!(
            size_refusal(0),
            Some((ImageRefusal::Unreadable, "cannot be read".to_owned()))
        );
        assert_eq!(size_refusal(0x1FF).map(|r| r.0), Some(ImageRefusal::NotAnImage));
        assert!(size_refusal(0x1FF).is_some());
        assert!(size_refusal(STAGE_MAX + 1).is_some());
        assert!(size_refusal(0x100_0000).is_none());
    }
}
