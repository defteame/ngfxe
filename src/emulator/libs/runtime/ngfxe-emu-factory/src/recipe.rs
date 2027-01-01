// SPDX-License-Identifier: MPL-2.0

//! A build's recipe (`BuildRecipe`): what the factory lays one die from, derived from the catalogue. A registered
//! build's [`Build`] carries its pins (its package and product file by name and digest, the members its package rule
//! found, the decrypted MCU image's digest, the board it is laid on) and its status; its pairing's
//! [`PackageRule`] says how a package is read and which lay procedure makes the die
//! ([`crate::procedure`]). A host keeps the files in its [`Library`], an index keyed by digest (`ngfxe-host`'s
//! `library`, a data file beside the data roots that `ngfxe library index` writes); a person's own package needs none.
//!
//! The cache key holds the die-deciding fields ([`KeyFields`]) as the reference stamps key them:
//! `tests/tests/factory.rs` holds each reference key's digest to its stamp's. A field only some recipes have (`made`,
//! `procedure`) is left out of every other key, so those keys do not move.
//!
//! Two recipes of one build: the reference recipe ([`of`]) names the product file its pins name. Where the product's
//! package rule lists [`PmSource::Bare`], the build has a second recipe, [`bare`], with no product file, so the
//! installer alone makes it. That is another die, with its own id (`<build id>-bare`, `ngfxe_catalogue::ids::die_id`),
//! key (`pm` is `null`) and pinned digest (`Build::bare_die`). It lays what the package rule derives from the image and
//! the records the factory makes for the product ([`MadeRecord`], `PackageRule::made`: RH-20's receiver tuning), which
//! its key names by their digest (`made`). A build whose pins name no product file (the 3220's) has one die: its
//! reference recipe is laid without one, and `<build id>-bare` names that same die (`Build::die_without_product_file`).
//! [`recipe`] takes either die id.

use ngfxe_desc::{
    Board, Build, BuildPins, Digest, FilePin, FirmwarePairing, FirstKey, FirstUse, ImageRole, LoaderPin, MadeRecord,
    PackageRule, PmSource, ProcedureId, Product, Shown, SwTypeRule,
};
use ngfxe_emu_proto::options::DspChoice;
use serde::{Deserialize, Serialize};

use crate::variant::Variant;

/// A root a host keeps files under.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Root {
    /// `NGFXE_FIRMWARES`: the packages as Nokia shipped them.
    Firmwares,
    /// `NGFXE_CORPUS`: the product files, the decrypted images.
    Corpus,
}

/// A host's index of the files it keeps, keyed by SHA-256 (a library's paths are the host's, never the descriptors').
pub trait Library: Sync {
    /// Where the file of SHA-256 `sha256` (lower-case hex) is: its root and its path under it.
    fn locate(&self, sha256: &str) -> Option<(Root, &str)>;
}

/// No library: a person's own files, given whole.
#[derive(Copy, Clone, Debug, Default)]
pub struct NoLibrary;

impl Library for NoLibrary {
    fn locate(&self, _sha256: &str) -> Option<(Root, &str)> {
        None
    }
}

/// How far the die a recipe makes is trusted: its build's status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trust {
    /// The SHA-256 of the recipe's pinned die: a verified build's reference die, its die without a product file
    /// (`Build::bare_die`), or the die a build being brought up pins (`BuildStatus::Bringup`'s `die`).
    Verified(String),
    /// No pinned die: a version no build registers, a registered `Unverified` build, or one being brought up with no
    /// die pinned.
    Unverified,
}

/// The flash loader a lay writes a medium with, which the phone's own package or another type's holds
/// ([`PackageRule::loader`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loader {
    /// The package it is taken from: the first of its pin's the host's library keeps, by its path under the firmwares
    /// root, else the first one's name. Which of them it is decides nothing: the file is held to its digest.
    pub installer: String,
    /// Its names, its digest and the packages known to hold it.
    pub pin: LoaderPin,
    /// The files of the phone's own package it writes, by name, in their order.
    pub files: Vec<String>,
}

/// One die's recipe.
#[derive(Clone, Debug)]
pub struct BuildRecipe {
    /// Its die id (the cache directory, its key in the scenario goldens' `_dies`): the build's id for the reference
    /// recipe, `<build id>-bare` for the second recipe without a product file.
    pub build: String,
    /// What it is.
    pub title: String,
    /// The product its image is of: the type designator its identity block carries (`RH-20`).
    pub product: String,
    /// Its firmware (MCU SW) version, for people (`04.08`).
    pub firmware: String,
    /// The data package installer: its path under the firmwares root in the host's library, else its name.
    pub installer: String,
    /// The variant's own installer, spelled as [`BuildRecipe::installer`] is, where that one holds the main image
    /// without the variant ([`BuildPins::variant_package`](ngfxe_desc::BuildPins::variant_package)); `None` where one
    /// installer holds every member, and for a set of files.
    pub variant_installer: Option<String>,
    /// The flash loader, from the phone's own package or another type's, where the package rule names one; `None` for
    /// every other lay.
    pub loader: Option<Box<Loader>>,
    /// A solid archive inside the installer that holds the payload (the EMEA/APAC 9.x packages).
    pub dpc: Option<String>,
    /// The MCU flash file inside the package.
    pub mcu: String,
    /// A decrypted MCU image the host's library holds, under the corpus root; when absent the factory decrypts `mcu`
    /// itself and requires the image's stored checksum to close.
    pub corpus_mcu: Option<String>,
    /// The variant's content member, by name: its content pack (UCP), which the first boot extracts (`dct4`), or its
    /// content image, laid at its own address (`dct4-image`). The key's `ucp` names either. Empty where the procedure
    /// lays no content (`lays_content`: `dct4-ppm`, `dct4-s30`).
    pub ucp: String,
    /// The language pack (PPM) for the variant.
    pub ppm: String,
    /// The NAI file, laid at its container's base beside the main image and the language pack, where the build's pins
    /// name one ([`ImageRole::Nai`]: the 1600's); `None` for every other lay.
    pub nai: Option<String>,
    /// The Phoenix product file: its path under the corpus root in the host's library, else its name. `None`: the die
    /// is laid without one ([`PmSource::Bare`]).
    pub pm: Option<String>,
    /// Where PM record `4/15`'s SW type comes from, where the recipe provisions it: the package rule's
    /// (`docs/reference/known-limitations.md#the-table`).
    pub sw_type: Option<SwTypeRule>,
    /// The records the factory makes for a die laid without a product file (`PackageRule::made`), laid with what
    /// [`BuildRecipe::sw_type`] derives; empty for a product file's recipe.
    pub made: &'static [MadeRecord],
    /// ngfxe's own settings (`BuildPins::settings`), each written again on the die after stage C, over the record of
    /// its id and sub-index that the factory set left (`crate::make::settings`): *Auto-update of date and time* On,
    /// and the 8310's record of its voice tags' SIM card, none yet. A version no build registers has its package rule's
    /// (`PackageRule::settings`). Empty for a build that pins none, and where the rule states none.
    pub settings: &'static [MadeRecord],
    /// The keys pressed at the die's first start (`PackageRule::first_start`), by a procedure that starts the phone for
    /// a person's part (`dct4-wd2`). Empty where the rule names none.
    pub first_start: &'static [FirstKey],
    /// The desk that start brings the phone to (`FirstStartRule::desk`).
    pub first_desk: Option<Shown>,
    /// Whether that start ends with the phone switched off (`FirstStartRule::switches_off`).
    pub switches_off: bool,
    /// What a person does with a phone made from the die in its first minutes (`FirstStartRule::first_use`), for the
    /// translators' profile its image brings ([`crate::profile`]). Empty where the rule writes none down.
    pub first_use: &'static [FirstUse],
    /// How far its die is trusted.
    pub trust: Trust,
    /// The board the die is laid on.
    pub board: &'static Board,
    /// What runs the board's DSP while the factory boots the die ([`factory_dsp`]): what a verified build was recorded
    /// on (the six reference builds: `All(Hle)`, the HLE behind the MDI), else the slots' default (a build no product
    /// lists: the pairing's `All(Lle)`).
    pub dsp: DspChoice,
    /// The lay procedure its package rule names ([`crate::procedure`]).
    pub procedure: ProcedureId,
    /// The variant it lays where it is not the product's reference one ([`for_variant`]). `None` for a registered
    /// build's reference recipe; a version no build registers always names its variant.
    pub variant: Option<Variant>,
}

/// A procedure other than the S40 lay, as a recipe's key names it; absent from every `dct4` key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcedureKey {
    /// The procedure's id (`dct4-image`).
    pub id: String,
    /// Its revision.
    pub revision: u32,
}

/// A medium written by a flash loader, as a recipe's key names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoaderKey {
    /// The loader's SHA-256, never its package's name: any package that holds it gives the same die.
    pub sha256: String,
    /// What it divides the erased chip into: the bytes of images, and the bytes of the chip they take.
    pub area: (u32, u32),
    /// The files it writes ([`Loader::files`]).
    pub files: Vec<String>,
}

/// The recipe's die-deciding fields, in the cache key's order (`null` for an absent field).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyFields {
    /// `installer`.
    pub installer: String,
    /// `variant-installer`: the variant's own installer; absent from every key whose recipe names one installer.
    #[serde(default, rename = "variant-installer", skip_serializing_if = "Option::is_none")]
    pub variant_installer: Option<String>,
    /// `dpc`.
    pub dpc: Option<String>,
    /// `mcu`.
    pub mcu: String,
    /// `corpus-mcu`.
    #[serde(rename = "corpus-mcu")]
    pub corpus_mcu: Option<String>,
    /// `ucp` (empty for a die laid without a content).
    pub ucp: String,
    /// `ppm`.
    pub ppm: String,
    /// `nai`: the NAI file; absent from every key whose recipe lays none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nai: Option<String>,
    /// `loader`: the flash loader taken from another type's package and what it writes; absent from every key whose
    /// recipe takes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<LoaderKey>,
    /// `pm` (`null` for a die laid without a product file).
    pub pm: Option<String>,
    /// `sw-type`.
    #[serde(rename = "sw-type")]
    pub sw_type: Option<String>,
    /// `made`: the SHA-256 of the records the factory makes ([`made_text`]); absent where it makes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<String>,
    /// `settings`: the SHA-256 of ngfxe's own settings written on the die ([`made_text`] of them); absent where there
    /// are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<String>,
    /// `procedure`: a procedure other than `dct4`, with its revision; absent from every `dct4` key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub procedure: Option<ProcedureKey>,
}

/// Two recipes are equal when every field is, the board by its id.
impl PartialEq for BuildRecipe {
    fn eq(&self, o: &Self) -> bool {
        (
            &self.build,
            &self.title,
            &self.product,
            &self.firmware,
            self.key_fields(),
            &self.trust,
            self.board.id,
            &self.dsp,
            &self.variant,
        ) == (
            &o.build,
            &o.title,
            &o.product,
            &o.firmware,
            o.key_fields(),
            &o.trust,
            o.board.id,
            &o.dsp,
            &o.variant,
        )
    }
}

impl Eq for BuildRecipe {}

impl BuildRecipe {
    /// Its installers in a line: the one, or the two (`a.exe and b.exe`).
    #[must_use]
    pub fn installers_text(&self) -> String {
        match &self.variant_installer {
            Some(v) => format!("{} and {v}", self.installer),
            None => self.installer.clone(),
        }
    }

    /// This recipe laid from its installer alone: a variant the package with the main image holds itself, or a person's
    /// file that holds every member.
    #[must_use]
    pub fn of_one_installer(self) -> BuildRecipe {
        BuildRecipe {
            variant_installer: None,
            ..self
        }
    }

    /// The flash loader another phone's package is given for; `None` where the lay needs none, or this one's own
    /// package holds it.
    #[must_use]
    pub fn loader_apart(&self) -> Option<&Loader> {
        self.loader.as_deref().filter(|l| l.installer != self.installer)
    }

    /// The flash loader the phone's own package holds; `None` where the lay needs none, or another phone's holds it.
    pub(crate) fn loader_within(&self) -> Option<&Loader> {
        self.loader.as_deref().filter(|l| l.installer == self.installer)
    }

    /// The files of the phone's own package this die is laid from, by name: its flash files, those a flash loader
    /// writes, and that loader where the package holds it.
    #[must_use]
    pub fn package_files(&self) -> Vec<&str> {
        let own = self.loader_within().and_then(|l| l.pin.members.first().copied());
        let written = self.loader.iter().flat_map(|l| &l.files).map(String::as_str);
        [&self.mcu, &self.ppm, &self.ucp]
            .into_iter()
            .chain(&self.nai)
            .map(String::as_str)
            .chain(written)
            .chain(own)
            .filter(|m| !m.is_empty())
            .collect()
    }

    /// This recipe laid from its package's files unpacked ([`BuildRecipe::package_files`]): a set, named after its main
    /// image as [`crate::set::recipe`] names one.
    #[must_use]
    pub(crate) fn of_unpacked(self) -> BuildRecipe {
        let within = self.loader_within().is_some();
        let loader = self.loader.map(|l| {
            let installer = if within { self.mcu.clone() } else { l.installer.clone() };
            Box::new(Loader { installer, ..*l })
        });
        BuildRecipe {
            installer: self.mcu.clone(),
            variant_installer: None,
            loader,
            dpc: None,
            ..self
        }
    }

    /// The die-deciding fields.
    #[must_use]
    pub fn key_fields(&self) -> KeyFields {
        KeyFields {
            installer: self.installer.clone(),
            variant_installer: self.variant_installer.clone(),
            dpc: self.dpc.clone(),
            mcu: self.mcu.clone(),
            corpus_mcu: self.corpus_mcu.clone(),
            ucp: self.ucp.clone(),
            ppm: self.ppm.clone(),
            nai: self.nai.clone(),
            loader: self.loader.as_ref().map(|l| LoaderKey {
                sha256: String::from(l.pin.digest.sha256),
                area: (l.pin.area.image, l.pin.area.raw),
                files: l.files.clone(),
            }),
            pm: self.pm.clone(),
            sw_type: self.sw_type.map(|s| sw_type_spelling(s).into()),
            made: (!self.made.is_empty()).then(|| crate::stamp::fingerprint(made_text(self.made).as_bytes()).sha256),
            settings: (!self.settings.is_empty())
                .then(|| crate::stamp::fingerprint(made_text(self.settings).as_bytes()).sha256),
            procedure: (self.procedure != crate::procedure::dct4::PROCEDURE).then(|| ProcedureKey {
                id: String::from(self.procedure.0),
                revision: crate::procedure_revision(self.procedure).unwrap_or(0),
            }),
        }
    }

    /// The SHA-256 of the recipe's pinned die ([`Trust::Verified`]): the die the goldens were recorded on, or for a
    /// recipe without a product file the die its build pins, which the same goldens are held on.
    #[must_use]
    pub fn die(&self) -> Option<&str> {
        match &self.trust {
            Trust::Verified(d) => Some(d),
            Trust::Unverified => None,
        }
    }
}

/// The records `made` as a product file's text (`[id]` sections, `sub=HEX` entries, CRLF): what the factory imports
/// over the image as it would a product file, and what the key's `made` digests. The text is made from the descriptor's
/// words, never a file saved from a phone.
#[must_use]
pub fn made_text(made: &[MadeRecord]) -> String {
    use core::fmt::Write as _;
    let mut out = String::new();
    let mut ids: Vec<u16> = made.iter().map(|r| r.id).collect();
    ids.dedup();
    for id in ids {
        let _ = write!(out, "[{id}]\r\n");
        for r in made.iter().filter(|r| r.id == id) {
            let _ = write!(out, "{}=", r.sub);
            for b in r.bytes() {
                let _ = write!(out, "{b:02X}");
            }
            out.push_str("\r\n");
        }
    }
    out
}

/// A SW-type rule's spelling in the cache key: the image's own `ST_SW_TYPE_VALIDITY_TEST` is `auto`.
const fn sw_type_spelling(rule: SwTypeRule) -> &'static str {
    match rule {
        SwTypeRule::FromImage => "auto",
    }
}

/// The implementation a die's factory run gives `board`'s DSP: what every DSP slot of a verified `build` was recorded
/// on (`Build::recorded_dsp`), so its dies are laid on the machine its goldens were; else each slot's default
/// (`build`'s override, else `pairing`'s rule) as a session told nothing resolves it (`ngfxe_emu_session::dsp`),
/// folded into one choice. `None` where the slots' values differ, which one choice cannot carry.
#[must_use]
pub fn factory_dsp(board: &Board, build: Option<&Build>, pairing: &FirmwarePairing) -> Option<DspChoice> {
    let machine = factory_machine(board, build, Some(pairing));
    // every slot named with what it was recorded on: a die is laid under its recorded implementation, never under the
    // default of an ngfxe build that cannot run it (`runs_here` refuses that build)
    let named: Vec<(String, DspChoice)> = ngfxe_catalogue::dsp::slots_run(board, Some(pairing))
        .into_iter()
        .filter_map(|s| {
            let r = ngfxe_catalogue::dsp::recorded_of(&s, build, Some(pairing));
            ngfxe_emu_session::dsp::choice_of(r).map(|c| (s.path, c))
        })
        .collect();
    let request = if named.is_empty() {
        ngfxe_emu_session::dsp::DspRequest::Default
    } else {
        ngfxe_emu_session::dsp::DspRequest::PerSlot(named)
    };
    ngfxe_emu_session::dsp::resolve_on(&request, &machine)
        .ok()
        .map(|e| e.choice)
}

/// The machine a die's factory run judges `board`'s DSP slots on: `build` (a registered build, or none) under
/// `pairing`, with no product and no medium beside the image (never a DSP's ROM).
fn factory_machine<'a>(
    board: &'a Board,
    build: Option<&'a Build>,
    pairing: Option<&'a FirmwarePairing>,
) -> ngfxe_emu_session::dsp::DspMachine<'a> {
    ngfxe_emu_session::dsp::DspMachine {
        board,
        product: None,
        pairing,
        build,
        media: &[],
    }
}

/// The registered build whose die `r` lays, with its product, by its die id; `None` for a build no product lists.
pub(crate) fn registered(r: &BuildRecipe) -> Option<(&'static Product, &'static Build)> {
    pinned(ngfxe_catalogue::ids::parse_die_id(&r.build).0)
}

/// The registered build `id` whose files are pinned, with its product. A build registered without pins (a version the
/// catalogue describes and nobody laid) is made from its package by its product's rule, as one no product lists is
/// ([`crate::unlisted`]).
pub(crate) fn pinned(id: &str) -> Option<(&'static Product, &'static Build)> {
    ngfxe_catalogue::CATALOGUE.build(id).filter(|(_, b)| b.pins.is_some())
}

/// Whether the files laid beside `build`'s main image are its tested image's: each one `file` gives, by its image and
/// its name in the pins, of the size and SHA-256 recorded for it ([`BuildPins::pack_digests`]). Two packages of one version may
/// hold files of one name that differ: the one that is not the tested one's makes another variant, under an id of its
/// own. A file not given says nothing.
pub(crate) fn packs_tested(build: &Build, mut file: impl FnMut(ImageRole, &str) -> Option<Vec<u8>>) -> bool {
    let same = |b: &[u8], d: &Digest| {
        b.len() as u64 == d.size && ngfxe_digest::sha256_hex(b).to_string().eq_ignore_ascii_case(d.sha256)
    };
    let mut recorded = build.pins.iter().flat_map(|p| p.digested());
    recorded.all(|(role, name, d)| file(role, name).is_none_or(|b| same(&b, d)))
}

/// Where `lib` keeps a file of `digest` under `root`, if it does.
pub(crate) fn located(lib: &dyn Library, digest: &Digest, root: Root) -> Option<String> {
    lib.locate(digest.sha256)
        .filter(|(r, _)| *r == root)
        .map(|(_, p)| String::from(p))
}

/// The installers `pins` names, each where `lib` keeps it, else by its name: the one with the main image, and the
/// variant's own where there is one.
pub(crate) fn installers(pins: &BuildPins, lib: &dyn Library) -> (String, Option<String>) {
    let at = |p: &FilePin| located(lib, &p.digest, Root::Firmwares).unwrap_or_else(|| String::from(p.name));
    (at(&pins.package), pins.variant_package.as_ref().map(at))
}

/// The flash loader `rule` names, its package where `lib` keeps one of those known to hold it, else the first by its
/// name, and the files of `pins` it writes (the application engine's); `None` where the rule names none.
pub(crate) fn loader(rule: &PackageRule, pins: &BuildPins, lib: &dyn Library) -> Option<Box<Loader>> {
    let pin = rule.loader.as_ref()?.value()?;
    let kept = pin
        .packages
        .iter()
        .find_map(|p| located(lib, &p.digest, Root::Firmwares));
    let named = || pin.packages.first().map(|p| String::from(p.name));
    Some(Box::new(Loader {
        installer: kept.or_else(named)?,
        pin,
        files: pins.members_of(ImageRole::Ape).map(String::from).collect(),
    }))
}

/// The image role of a procedure's content member ([`crate::procedure::Procedure::content`]); `None` for a lay that
/// lays no content and for a procedure this factory does not lay.
#[must_use]
pub(crate) fn content_role(procedure: ProcedureId) -> Option<ImageRole> {
    crate::procedure::procedure(procedure)?.content
}

/// Whether a die of `procedure` is laid with a content: a content pack or a content image. An early package holds none
/// (`dct4-ppm`), nor does a Series 30 one (`dct4-s30`), and their recipes name an empty one ([`BuildRecipe::ucp`]).
/// `true` for a procedure this factory does not lay.
#[must_use]
pub(crate) fn lays_content(procedure: ProcedureId) -> bool {
    crate::procedure::procedure(procedure).is_none_or(|p| p.content.is_some())
}

/// Whether a die of `procedure` can be laid from a product file (`crate::procedure::Procedure::product_file`). `true`
/// for a procedure this factory does not lay.
#[must_use]
pub(crate) fn takes_product_file(procedure: ProcedureId) -> bool {
    crate::procedure::procedure(procedure).is_none_or(|p| p.product_file)
}

/// The pack id `product`'s reference variant gives `role`, for a build laid by `procedure`: its language pack's letter
/// for [`ImageRole::Ppm`], its content's id for a content role ([`ImageRole::Ucp`], [`ImageRole::ContentImage`]; the
/// role the procedure lays, [`content_role`]). `None` where the variant names no such pack, for any other role, and for
/// a content role where `procedure` is `None` or not laid here.
pub(crate) fn reference_pack(
    product: &Product,
    procedure: Option<ProcedureId>,
    role: ImageRole,
) -> Option<&'static str> {
    let v = product.reference_variant?;
    match role {
        ImageRole::Ppm => v.pack(ImageRole::Ppm),
        ImageRole::Ucp | ImageRole::ContentImage => v.pack(content_role(procedure?)?),
        _ => None,
    }
}

/// `product`'s reference variant's pack ids for a build laid by `procedure` ([`reference_pack`]): its language pack's
/// letter and its content's id (`g`, `g`), an empty id where the procedure lays no content; `None` unless it names
/// each pack the procedure lays.
pub(crate) fn reference_packs(product: &Product, procedure: ProcedureId) -> Option<(&'static str, &'static str)> {
    let content = if lays_content(procedure) {
        reference_pack(product, Some(procedure), ImageRole::Ucp)?
    } else {
        ""
    };
    Some((reference_pack(product, Some(procedure), ImageRole::Ppm)?, content))
}

/// The recipe of a registered build (its pins and its pairing's package rule), its files where `lib` keeps them;
/// `None` for a build without pins or an MCU version, a product whose pairing reads no package, or a procedure this
/// factory does not lay.
#[must_use]
pub fn of(product: &'static Product, build: &'static Build, lib: &dyn Library) -> Option<BuildRecipe> {
    let pins = build.pins?;
    let designator = build.mcu_designator()?;
    let (pairing, rule) = product.package_of(build)?;
    let member = |role| pins.member(role).map(String::from);
    // pins with no product file: the reference die is laid without one, which only a rule that lists the source allows
    let without = pins.product_file.is_none();
    if without && !rule.lays_from(PmSource::Bare) {
        return None;
    }
    let (installer, variant_installer) = installers(pins, lib);
    Some(BuildRecipe {
        build: String::from(build.id),
        title: String::from(build.title),
        product: String::from(designator),
        firmware: ngfxe_catalogue::support::version_text(build.mcu_version()?),
        installer,
        variant_installer,
        loader: loader(rule, pins, lib),
        dpc: pins.container.map(String::from),
        mcu: member(ImageRole::Mcu)?,
        corpus_mcu: if without {
            None
        } else {
            pins.mcu.and_then(|d| located(lib, &d, Root::Corpus))
        },
        ucp: match crate::procedure::procedure(rule.procedure)?.content {
            Some(role) => member(role)?,
            None => String::new(),
        },
        ppm: member(ImageRole::Ppm)?,
        nai: member(ImageRole::Nai),
        pm: pins
            .product_file
            .map(|f| located(lib, &f.digest, Root::Corpus).unwrap_or_else(|| String::from(f.name))),
        sw_type: rule.sw_type,
        made: if without {
            rule.made.value().unwrap_or_default()
        } else {
            &[]
        },
        settings: pins.settings.value().unwrap_or_default(),
        first_start: rule.first_keys(),
        first_desk: rule.first_desk(),
        switches_off: rule.first_start_switches_off(),
        first_use: rule.first_use(),
        trust: build
            .reference_die()
            .map_or(Trust::Unverified, |d| Trust::Verified(String::from(d))),
        board: pins.board,
        dsp: factory_dsp(pins.board, Some(build), pairing)?,
        procedure: rule.procedure,
        variant: None,
    })
}

/// The recipe of a registered build's die laid without a product file ([`PmSource::Bare`]): the build's recipe with
/// its MCU image decrypted from the package, so the installer alone makes it and no corpus is asked; its die id
/// `<build id>-bare`, its trust the digest the build pins for that die (unverified where it pins none). Where the
/// build's pins name no product file, this is its reference recipe ([`of`]), under the build's id. `None` where [`of`]
/// gives none, or where the product's package rule does not list the source (its dies take a product file).
#[must_use]
pub fn bare(product: &'static Product, build: &'static Build, lib: &dyn Library) -> Option<BuildRecipe> {
    let (_, rule) = product.package_of(build)?;
    if !rule.lays_from(PmSource::Bare) {
        return None;
    }
    let r = of(product, build, lib)?;
    if build.laid_without_product_file() {
        return Some(r);
    }
    Some(BuildRecipe {
        build: ngfxe_catalogue::ids::die_id(build.id, PmSource::Bare),
        title: format!("{} (no product file)", r.title),
        corpus_mcu: None,
        pm: None,
        made: rule.made.value().unwrap_or_default(),
        trust: build
            .bare_die()
            .map_or(Trust::Unverified, |d| Trust::Verified(String::from(d))),
        ..r
    })
}

/// Whether this build of ngfxe makes `r`'s die: every DSP slot of its board offers [`BuildRecipe::dsp`]
/// (`ngfxe_emu_session::dsp::SlotInfo::offered`). The DSP's own code needs LLE mode, which the web's factory module
/// leaves out and the factory's LLE module has (`cargo xtask web` checks both graphs; the factory's worker loads the
/// second for a build the first refuses). A build whose DSP program the stand-in has not admitted is made under the
/// DSP's own code. [`crate::ensure`] asks this first, so no stage asks a session for a mode this build cannot run.
///
/// # Errors
///
/// The refusal, naming the die, the slot and the implementation (for the DSP's own code, also where the die is made).
pub fn runs_here(r: &BuildRecipe) -> Result<(), String> {
    // a lay that boots nothing asks no session for a mode
    if !crate::boots(r.procedure) {
        return Ok(());
    }
    let registered = registered(r);
    let machine = factory_machine(
        r.board,
        registered.map(|(_, b)| b),
        registered
            .and_then(|(p, b)| p.package_of(b))
            .map(|(pairing, _)| pairing),
    );
    let request = ngfxe_emu_session::dsp::DspRequest::All(r.dsp.clone());
    let edge = ngfxe_emu_session::dsp::resolve_on(&request, &machine)
        .map_err(|why| format!("{}: its factory runs --dsp {}: {why}", r.build, r.dsp.name()))?;
    not_offered(r, &edge.info).map_or(Ok(()), Err)
}

/// [`runs_here`]'s rule over the board's slots as this build offers them: the refusal for the first slot whose offer
/// lacks what the factory boots it with; `None` where every slot offers it.
fn not_offered(r: &BuildRecipe, slots: &[ngfxe_emu_session::dsp::SlotInfo]) -> Option<String> {
    let lacking = slots.iter().find(|s| {
        !s.offered
            .iter()
            .any(|&i| ngfxe_emu_session::dsp::choice_of(i).as_ref() == Some(&r.dsp))
    })?;
    let where_made = if r.dsp.runs_own_code() {
        format!(
            "the DSP's own code, which this build leaves out (the web's factory module has no LLE mode): the factory's \
             LLE module makes it in the browser, `ngfxe factory build {}` and the desktop app natively",
            r.build
        )
    } else {
        String::from("which this build of ngfxe does not offer there")
    };
    Some(format!(
        "{}: its factory boots {} with --dsp {}, {where_made}",
        r.build,
        lacking.path,
        r.dsp.name()
    ))
}

/// The recipe a die id names, its files where `lib` keeps them: a registered build's id names its reference recipe, or
/// for a build on the TIKU procedure its bring-up recipe, made by name only ([`crate::procedure::dct4_tiku::recipe`];
/// with the feature `wd2`, a WD2 build's, `dct4_wd2::recipe`); `<build id>-bare` names its recipe without a product
/// file. A variant's die id (`<build id>-<code>`) names none here:
/// its packs come from its package's table ([`for_variant`]).
#[must_use]
pub fn recipe(die: &str, lib: &dyn Library) -> Option<BuildRecipe> {
    let d = ngfxe_catalogue::ids::read_die_id(die);
    if d.variant.is_some() {
        return None;
    }
    let (p, b) = pinned(d.build)?;
    match d.source {
        PmSource::ProductFile => of_or_by_name(p, b, lib),
        PmSource::Bare => bare(p, b, lib),
    }
}

/// The recipe of the registered build `build` of `product`, its files where `lib` keeps them: its reference recipe
/// ([`of`]), or where it has none, the recipe its procedure makes by name only
/// ([`crate::procedure::Procedure::by_name`]); `None` where it has neither.
#[must_use]
pub(crate) fn of_or_by_name(
    product: &'static Product,
    build: &'static Build,
    lib: &dyn Library,
) -> Option<BuildRecipe> {
    of(product, build, lib).or_else(|| by_name(product, build, lib))
}

/// The recipe of `product`'s `build` that its package rule's procedure makes by name only
/// ([`crate::procedure::Procedure::by_name`]), its files where `lib` keeps them; `None` for a build whose procedure has
/// none.
fn by_name(product: &'static Product, build: &'static Build, lib: &dyn Library) -> Option<BuildRecipe> {
    let (_, rule) = product.package_of(build)?;
    (crate::procedure::procedure(rule.procedure)?.by_name?)(product, build, lib)
}

/// [`by_name`]'s recipe of a build that has no reference recipe ([`of`]): the files of its package are taken by their
/// names, unpacked too. `None` for every other build, whose files unpacked are known by what they state
/// ([`crate::set`]).
pub(crate) fn only_by_name(product: &'static Product, build: &'static Build) -> Option<BuildRecipe> {
    if of(product, build, &NoLibrary).is_some() {
        return None;
    }
    by_name(product, build, &NoLibrary)
}

/// [`by_name`]'s recipe where the build's procedure lays no content ([`content_role`] `None`: its variant is the whole
/// pack, the WD2 procedure's); `None` otherwise, so a procedure that lays content keeps its variants to its
/// registered recipes.
fn whole_pack(product: &'static Product, build: &'static Build, lib: &dyn Library) -> Option<BuildRecipe> {
    let r = by_name(product, build, lib)?;
    content_role(r.procedure).is_none().then_some(r)
}

/// The recipe of `build`'s die of the variant `v` laid from `source`, its files where `lib` keeps them: the build's own
/// recipe of that source ([`of`], [`bare`]; for a procedure that lays no content, the recipe it makes by name, whose
/// variant is the whole pack) with the variant's language pack and content, its die id `<build id>-<code>[-bare]`
/// (`ngfxe_catalogue::ids::variant_die_id`), its title naming the variant, its trust [`Trust::Unverified`] and
/// [`BuildRecipe::variant`] set. A `v` that lays the build's own packs gives the build's own recipe, field for field.
/// `None` where the build has no recipe of the source, `v` has no slug, `v` names another main image (another build; on
/// a phone with an application engine the modem's is the variant's own), or the build lays a NAI file and `v` has none.
#[must_use]
pub fn for_variant(
    product: &'static Product,
    build: &'static Build,
    v: &Variant,
    source: PmSource,
    lib: &dyn Library,
) -> Option<BuildRecipe> {
    let base = base_of(product, build, source, lib)?;
    if lays_engine(&base, v) {
        return Some(base);
    }
    if base.loader.is_some() {
        return of_engine(build, v, base);
    }
    if !lays_main(&base, v) {
        return None;
    }
    if v.ppm.eq_ignore_ascii_case(&base.ppm) && v.content.eq_ignore_ascii_case(&base.ucp) {
        return Some(base);
    }
    another(build, base, v)
}

/// [`for_variant`] for a variant that is not the build's tested one, whatever its files' names: a package may give other
/// files the tested ones' names ([`packs_tested`]).
pub(crate) fn for_another(
    product: &'static Product,
    build: &'static Build,
    v: &Variant,
    source: PmSource,
    lib: &dyn Library,
) -> Option<BuildRecipe> {
    let base = base_of(product, build, source, lib)?;
    if base.loader.is_some() {
        return of_engine(build, v, base);
    }
    if !lays_main(&base, v) {
        return None;
    }
    another(build, base, v)
}

/// The recipe of `build` laid from `source` that a variant's is made of.
fn base_of(
    product: &'static Product,
    build: &'static Build,
    source: PmSource,
    lib: &dyn Library,
) -> Option<BuildRecipe> {
    match source {
        PmSource::ProductFile => of(product, build, lib).or_else(|| whole_pack(product, build, lib)),
        PmSource::Bare => bare(product, build, lib),
    }
}

/// Whether the variant `v` is laid beside `base`'s main image: it names no other.
fn lays_main(base: &BuildRecipe, v: &Variant) -> bool {
    v.mcu.as_deref().is_none_or(|m| m.eq_ignore_ascii_case(&base.mcu))
}

/// `build`'s recipe `base` with the variant `v`'s files, under its own id.
fn another(build: &Build, base: BuildRecipe, v: &Variant) -> Option<BuildRecipe> {
    // the variant's own NAI file, where the build lays one
    let nai = match &base.nai {
        Some(_) => Some(v.nai.clone()?),
        None => None,
    };
    // the source the base's id spells: a build laid without a product file has one die, under its build's id
    let spelled = ngfxe_catalogue::ids::read_die_id(&base.build).source;
    Some(BuildRecipe {
        build: ngfxe_catalogue::ids::variant_die_id(build.id, Some(&v.slug()?), spelled),
        title: format!("{} · {}", base.title, v.name()),
        ucp: v.content.clone(),
        ppm: v.ppm.clone(),
        nai,
        trust: Trust::Unverified,
        variant: Some(v.clone()),
        ..base
    })
}

/// Whether the variant `v` names the files `base` lays on a phone with an application engine: the engine's and the
/// modem's.
fn lays_engine(base: &BuildRecipe, v: &Variant) -> bool {
    let (files, mcu) = (v.engine(), v.mcu.as_deref());
    base.loader.as_deref().is_some_and(|own| {
        files.len() == own.files.len()
            && files.iter().zip(&own.files).all(|(a, b)| a.eq_ignore_ascii_case(b))
            && mcu.is_some_and(|m| m.eq_ignore_ascii_case(&base.mcu))
    })
}

/// `base`, `build`'s own recipe on a phone with an application engine, with the variant `v`'s files of the engine in place
/// of the base's, and the modem's image its product code names (one engine's version goes with several). `None` where `v`
/// names no file of an engine's, or has no slug.
fn of_engine(build: &Build, v: &Variant, base: BuildRecipe) -> Option<BuildRecipe> {
    let own = base.loader.as_deref()?;
    let files = v.engine();
    let mcu = v.mcu.as_deref().filter(|_| !files.is_empty())?;
    Some(BuildRecipe {
        build: ngfxe_catalogue::ids::variant_die_id(build.id, Some(&v.slug()?), PmSource::ProductFile),
        title: format!("{} · {}", base.title, v.name()),
        mcu: String::from(mcu),
        loader: Some(Box::new(Loader { files, ..own.clone() })),
        trust: Trust::Unverified,
        variant: Some(v.clone()),
        ..base
    })
}

/// The reference recipes of every registered build with pins, in the catalogue's order, their files where `lib` keeps
/// them. A build on the TIKU procedure or the WD2 procedure is made by name only ([`recipe`]).
#[must_use]
pub fn recipes(lib: &dyn Library) -> Vec<BuildRecipe> {
    ngfxe_catalogue::CATALOGUE
        .builds()
        .filter_map(|(p, b)| of(p, b, lib))
        .collect()
}

/// Every registered build's recipe without a product file, in the catalogue's order, where its product's package rule
/// lists that source ([`bare`]): its `<build id>-bare` recipe, or the reference recipe of a build whose pins name no
/// product file.
#[must_use]
pub fn recipes_bare(lib: &dyn Library) -> Vec<BuildRecipe> {
    ngfxe_catalogue::CATALOGUE
        .builds()
        .filter_map(|(p, b)| bare(p, b, lib))
        .collect()
}

/// The recipe the die id `die` names from a person's own files (no library: the package and the product file by
/// their names, the MCU decrypted from the package).
#[must_use]
pub fn find(die: &str) -> Option<BuildRecipe> {
    recipe(die, &NoLibrary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_catalogue::dsp::{NOT_ADMITTED, limit_note, runs_fully_with};
    use ngfxe_desc::{DspImpl, MadePayload};

    /// The factory's table names the package's files of the builds made by name only, and of no other: the ones their
    /// recipes are laid from.
    #[test]
    fn the_table_names_the_files_of_the_builds_made_by_name() {
        for (p, b) in ngfxe_catalogue::CATALOGUE.builds() {
            let recipe = only_by_name(p, b);
            let files = recipe.as_ref().map(BuildRecipe::package_files).unwrap_or_default();
            // a build whose procedure this factory was made without has a row and no recipe
            if recipe.is_some() || of(p, b, &NoLibrary).is_some() {
                assert_eq!(ngfxe_catalogue::support::package_files(p, b), files, "{}", b.id);
            }
        }
    }

    /// A library that keeps one package, by its digest, at a fixed path.
    struct OnePackage(&'static str);

    impl Library for OnePackage {
        fn locate(&self, sha256: &str) -> Option<(Root, &str)> {
            (sha256 == self.0).then_some((Root::Firmwares, "held/package.exe"))
        }
    }

    fn leak<T>(v: T) -> &'static T {
        Box::leak(Box::new(v))
    }

    /// A build whose files the library's index lacks still has its recipe, its package and product file named by its
    /// pins for the person to give; a build the index holds is found there.
    #[test]
    fn a_build_the_library_does_not_hold_is_the_person_s_to_give() {
        let (product, reference) = ngfxe_catalogue::CATALOGUE
            .reference()
            .builds()
            .next()
            .expect("a registered build");
        let pins = reference.pins.expect("its pins");
        let lib = OnePackage(pins.package.digest.sha256);
        let held = of(product, reference, &lib).expect("its recipe");
        assert_eq!(held.installer, "held/package.exe");
        let added: &'static Build = leak(Build {
            id: "xx4jx-v0541",
            pins: Some(leak(BuildPins {
                package: FilePin {
                    name: "XX-4JX_dp.exe",
                    digest: Digest {
                        size: 1,
                        sha256: "0101010101010101010101010101010101010101010101010101010101010101",
                    },
                },
                product_file: Some(FilePin {
                    name: "XX4JX.PM",
                    digest: Digest {
                        size: 1,
                        sha256: "0202020202020202020202020202020202020202020202020202020202020202",
                    },
                }),
                ..*pins
            })),
            ..*reference
        });
        let r = of(product, added, &lib).expect("its recipe, the library holding none of its files");
        assert_eq!(
            (r.installer.as_str(), r.pm.as_deref(), r.build.as_str()),
            ("XX-4JX_dp.exe", Some("XX4JX.PM"), "xx4jx-v0541")
        );
    }

    /// The made records' text is a product file's grammar (a section per record id, a `sub=HEX` entry per record,
    /// CRLF), which `ngfxe_fw_facade::pm::read` takes as well formed.
    #[test]
    fn made_text_is_a_product_file_s_grammar() {
        static W: [u16; 2] = [0x1234, 0x00AB];
        let made = [
            MadeRecord {
                id: 1,
                sub: 0,
                payload: MadePayload::Words(&W),
            },
            MadeRecord {
                id: 1,
                sub: 4,
                payload: MadePayload::Words(&W[..1]),
            },
        ];
        let t = made_text(&made);
        assert_eq!(t, "[1]\r\n0=123400AB\r\n4=1234\r\n");
        let pm = ngfxe_fw_facade::pm::read(t.as_bytes());
        assert!(pm.is_well_formed());
        assert_eq!(pm.record_count(), 2);
    }

    /// The key's `pm` serialises as the product file's name, or `null` without one, so the reference keys do not move
    /// (`tests/tests/factory.rs` holds their digests).
    #[test]
    fn the_key_s_pm_is_the_name_or_null() {
        let key = |pm: Option<&str>| KeyFields {
            installer: "a.exe".into(),
            variant_installer: None,
            dpc: None,
            mcu: "m".into(),
            corpus_mcu: None,
            ucp: "u".into(),
            ppm: "p".into(),
            nai: None,
            loader: None,
            pm: pm.map(String::from),
            sw_type: Some("auto".into()),
            made: None,
            settings: None,
            procedure: None,
        };
        let json = |k: &KeyFields| serde_json::to_string(k).unwrap_or_default();
        assert_eq!(
            json(&key(Some("x.pm"))),
            r#"{"installer":"a.exe","dpc":null,"mcu":"m","corpus-mcu":null,"ucp":"u","ppm":"p","pm":"x.pm","sw-type":"auto"}"#
        );
        assert_eq!(
            json(&key(None)),
            r#"{"installer":"a.exe","dpc":null,"mcu":"m","corpus-mcu":null,"ucp":"u","ppm":"p","pm":null,"sw-type":"auto"}"#
        );
        // a procedure other than the S40 lay is named with its revision; the S40 lay's keys name none
        let image = KeyFields {
            procedure: Some(ProcedureKey {
                id: "dct4-image".into(),
                revision: crate::procedure::dct4_image::REVISION,
            }),
            ..key(None)
        };
        assert_eq!(
            json(&image),
            r#"{"installer":"a.exe","dpc":null,"mcu":"m","corpus-mcu":null,"ucp":"u","ppm":"p","pm":null,"sw-type":"auto","procedure":{"id":"dct4-image","revision":1}}"#
        );
        // every key names its procedure, with its revision, exactly where it is not the S40 lay (the 3220's builds
        // are laid by `dct4-image`, the 5140's by `dct4-areas`)
        for r in recipes(&NoLibrary).iter().chain(&recipes_bare(&NoLibrary)) {
            let named = r.key_fields().procedure;
            if r.procedure == crate::procedure::dct4::PROCEDURE {
                assert_eq!(named, None, "{}", r.build);
            } else {
                assert_eq!(
                    named.map(|p| (p.id, p.revision)),
                    Some((
                        String::from(r.procedure.0),
                        crate::procedure_revision(r.procedure).unwrap_or(0)
                    )),
                    "{}",
                    r.build
                );
            }
        }
        assert_eq!(
            content_role(crate::procedure::dct4_image::PROCEDURE),
            Some(ImageRole::ContentImage)
        );
        assert_eq!(
            content_role(crate::procedure::dct4_areas::PROCEDURE),
            Some(ImageRole::Ucp)
        );
        assert_eq!(content_role(ProcedureId("dct3")), None);
        // a recipe names a content exactly where its procedure lays one
        assert!(!lays_content(crate::procedure::dct4_ppm::PROCEDURE) && lays_content(ProcedureId("dct3")));
        for r in recipes(&NoLibrary) {
            assert_eq!(r.ucp.is_empty(), !lays_content(r.procedure), "{}", r.build);
        }
    }

    /// A bare recipe differs from its build's reference recipe only in its name, title, product file, MCU source, trust
    /// and made records; a product whose rule does not list the source has none; a die id names either recipe.
    #[test]
    fn a_bare_recipe_is_the_build_s_without_a_product_file() {
        for (p, b) in ngfxe_catalogue::CATALOGUE.builds() {
            let Some(reference) = of(p, b, &NoLibrary) else {
                continue;
            };
            assert_eq!(recipe(b.id, &NoLibrary).as_ref(), Some(&reference), "{}", b.id);
            let id = ngfxe_catalogue::ids::die_id(b.id, PmSource::Bare);
            let listed = p.package_of(b).is_some_and(|(_, rule)| rule.lays_from(PmSource::Bare));
            let Some(r) = bare(p, b, &NoLibrary) else {
                assert!(!listed, "{}: the rule lists the source", b.id);
                assert_eq!(recipe(&id, &NoLibrary), None, "{id}");
                continue;
            };
            assert!(listed, "{}: a bare recipe only where the rule lists the source", b.id);
            assert_eq!(recipe(&id, &NoLibrary).as_ref(), Some(&r), "{id}");
            // pins with no product file: one die, the bare recipe is the reference recipe, with the rule's records,
            // and runs fully with what the rule states
            if b.laid_without_product_file() {
                let made = p
                    .package_of(b)
                    .and_then(|(_, rule)| rule.made.value())
                    .unwrap_or_default();
                assert_eq!(r, reference, "{id}: the build's one die");
                assert_eq!(
                    (r.pm.as_ref(), r.corpus_mcu.as_ref(), r.made),
                    (None, None, made),
                    "{id}"
                );
                let ok = p
                    .package_of(b)
                    .and_then(|(_, rule)| rule.runs_fully_with(PmSource::Bare));
                assert_eq!((runs_fully_with(&id), runs_fully_with(b.id)), (ok, ok), "{id}");
                continue;
            }
            assert_eq!(
                (r.build.as_str(), r.pm.as_ref(), r.corpus_mcu.as_ref()),
                (id.as_str(), None, None)
            );
            assert_eq!(r.die(), b.bare_die(), "{id}: its pinned digest");
            // it lays the records its rule makes, and its key names them; the reference recipe makes none
            let made = p
                .package_of(b)
                .and_then(|(_, rule)| rule.made.value())
                .unwrap_or_default();
            assert_eq!((r.made, reference.made), (made, &[][..]), "{id}");
            assert_eq!(r.key_fields().made.is_some(), !made.is_empty(), "{id}");
            assert_eq!(reference.key_fields().made, None, "{}", b.id);
            // it runs fully with what its rule lists, with a limit note exactly for an implementation the rule omits
            let ok = p
                .package_of(b)
                .and_then(|(_, rule)| rule.runs_fully_with(PmSource::Bare));
            assert_eq!(runs_fully_with(&id), ok, "{id}");
            for dsp in [DspImpl::Hle, DspImpl::Lle] {
                let note = limit_note(&id, dsp);
                assert_eq!(note.is_some(), ok.is_some_and(|ok| !ok.contains(&dsp)), "{id} {dsp:?}");
                assert!(
                    note.as_ref()
                        .is_none_or(|n| n.contains("laid without a product file") && n.contains(dsp.name())),
                    "{id}"
                );
                // the stand-in on a program it has not admitted: refused, never "runs"
                let offer = b
                    .pins
                    .map(|x| {
                        ngfxe_catalogue::support::dsp_offer(
                            &ngfxe_catalogue::CATALOGUE,
                            Some(b),
                            p.pairing_of(b),
                            x.board,
                        )
                    })
                    .unwrap_or_default();
                if dsp == DspImpl::Hle && !offer.iter().any(|d| d == "hle") {
                    assert!(
                        note.as_deref()
                            .is_none_or(|n| n.contains(NOT_ADMITTED) && !n.contains("starts and runs")),
                        "{id}"
                    );
                }
            }
            assert_eq!(
                limit_note(b.id, DspImpl::Lle),
                None,
                "{}: the reference die runs fully",
                b.id
            );
            assert_ne!(r.die(), reference.die(), "{id}: another die");
            assert_eq!(
                BuildRecipe {
                    build: reference.build.clone(),
                    title: reference.title.clone(),
                    pm: reference.pm.clone(),
                    corpus_mcu: reference.corpus_mcu.clone(),
                    trust: reference.trust.clone(),
                    made: reference.made,
                    ..r
                },
                reference,
                "{id}: nothing else differs"
            );
        }
    }

    /// A recipe runs only where its board's slots offer what the factory boots them with. Where every slot offers it,
    /// [`runs_here`] lets it through. Without the DSP's own code in the offer (the web's factory module, as
    /// `ngfxe_assembly::dsp_slots_on` makes it there), a recipe made under it is refused, naming the slot and the
    /// factory's LLE module in the browser, and one made under the stand-in is not; without the stand-in, a recipe made
    /// under it is refused.
    #[test]
    fn a_recipe_runs_only_where_its_board_offers_its_dsp() {
        let all: Vec<BuildRecipe> = recipes(&NoLibrary)
            .into_iter()
            .chain(recipes_bare(&NoLibrary))
            .collect();
        let mut lle = 0;
        for r in &all {
            let (p, b) = registered(r).expect("a registered build");
            let machine = factory_machine(r.board, Some(b), p.package_of(b).map(|(x, _)| x));
            let slots = ngfxe_emu_session::dsp::resolve_on(&ngfxe_emu_session::dsp::DspRequest::Default, &machine)
                .expect("the recipe's machine resolves")
                .info;
            let here = slots.iter().all(|s| {
                s.offered
                    .iter()
                    .any(|&i| ngfxe_emu_session::dsp::choice_of(i).as_ref() == Some(&r.dsp))
            });
            assert_eq!(runs_here(r).is_ok(), here, "{}: {:?}", r.build, runs_here(r));
            // the web's factory module: the offers without the DSP's own code
            let web: Vec<_> = slots
                .iter()
                .cloned()
                .map(|mut s| {
                    s.offered.retain(|&i| i != DspImpl::Lle);
                    s
                })
                .collect();
            let refused = not_offered(r, &web);
            if r.dsp == DspChoice::Lle {
                lle += 1;
                let why = refused.unwrap_or_default();
                assert!(
                    slots
                        .iter()
                        .any(|s| why.starts_with(&format!("{}: its factory boots {} with --dsp lle", r.build, s.path)))
                        && why.contains("no LLE mode")
                        && why.contains("the factory's LLE module makes it in the browser")
                        && why.contains(&format!("`ngfxe factory build {}`", r.build)),
                    "{}: {why}",
                    r.build
                );
            } else {
                assert_eq!(refused, None, "{}", r.build);
            }
            // the stand-in left out: a recipe made under it is refused
            let no_hle: Vec<_> = slots
                .iter()
                .cloned()
                .map(|mut s| {
                    s.offered.retain(|&i| i != DspImpl::Hle);
                    s
                })
                .collect();
            if r.dsp == DspChoice::Hle {
                assert!(not_offered(r, &no_hle).is_some(), "{}", r.build);
            }
        }
        // the catalogue makes a die under the DSP's own code (the 7250i's two)
        assert!(lle > 0, "no recipe made under the DSP's own code");
    }

    /// A variant's recipe: the reference variant's packs give the build's own recipe, field for field; another
    /// variant's differs only in its packs, die id, title, trust and variant, without a product file too; a variant
    /// that names another main image has none; and `recipe(die)` names no variant's die.
    #[test]
    fn a_variant_s_recipe_is_its_build_s_with_its_packs() {
        let mut n = 0;
        for (p, b) in ngfxe_catalogue::CATALOGUE.builds() {
            let Some(reference) = of(p, b, &NoLibrary) else {
                continue;
            };
            n += 1;
            let own = Variant {
                code: p.reference_variant.and_then(|v| v.code.value()).map(String::from),
                group: None,
                letter: None,
                languages: Vec::new(),
                mcu: None,
                core: None,
                ppm: reference.ppm.to_ascii_uppercase(),
                content: reference.ucp.clone(),
                nai: None,
            };
            assert_eq!(
                for_variant(p, b, &own, PmSource::ProductFile, &NoLibrary).as_ref(),
                Some(&reference),
                "{}: the reference variant's packs, the build's own recipe",
                b.id
            );
            let other = Variant {
                code: Some(String::from("0599999")),
                group: Some(String::from("Euro Z")),
                letter: Some(String::from("Z")),
                languages: vec![String::from("EN00"), String::from("UK00")],
                mcu: Some(reference.mcu.clone()),
                core: None,
                ppm: String::from("pack.z"),
                content: String::from("content.z"),
                // a build that lays a NAI file lays the variant's own
                nai: reference.nai.as_ref().map(|_| String::from("nai.z")),
            };
            let r = for_variant(p, b, &other, PmSource::ProductFile, &NoLibrary).expect("a variant's recipe");
            // nor without the variant's own NAI file, never with none laid
            let lacking = Variant {
                nai: None,
                ..other.clone()
            };
            assert_eq!(
                for_variant(p, b, &lacking, PmSource::ProductFile, &NoLibrary).is_none(),
                reference.nai.is_some(),
                "{}",
                b.id
            );
            let spelled = ngfxe_catalogue::ids::read_die_id(&reference.build).source;
            assert_eq!(
                r.build,
                ngfxe_catalogue::ids::variant_die_id(b.id, Some("0599999"), spelled),
                "{}",
                b.id
            );
            assert_eq!(r.title, format!("{} · Euro Z", reference.title));
            assert_eq!((r.trust.clone(), r.variant.as_ref()), (Trust::Unverified, Some(&other)));
            assert_eq!(
                BuildRecipe {
                    build: reference.build.clone(),
                    title: reference.title.clone(),
                    ucp: reference.ucp.clone(),
                    ppm: reference.ppm.clone(),
                    nai: reference.nai.clone(),
                    trust: reference.trust.clone(),
                    variant: None,
                    ..r.clone()
                },
                reference,
                "{}: nothing else differs",
                b.id
            );
            let (rk, k) = (r.key_fields(), reference.key_fields());
            assert_eq!((rk.ucp.as_str(), rk.ppm.as_str()), ("content.z", "pack.z"));
            assert_eq!(
                KeyFields {
                    ucp: k.ucp.clone(),
                    ppm: k.ppm.clone(),
                    nai: k.nai.clone(),
                    ..rk
                },
                k,
                "{}: the key differs in the packs alone",
                b.id
            );
            assert_eq!(
                recipe(&r.build, &NoLibrary),
                None,
                "{}: no variant's die by its id",
                r.build
            );
            if let Some(bare) = bare(p, b, &NoLibrary) {
                let rb = for_variant(p, b, &other, PmSource::Bare, &NoLibrary).expect("its recipe without one");
                let spelled = ngfxe_catalogue::ids::read_die_id(&bare.build).source;
                assert_eq!(
                    rb.build,
                    ngfxe_catalogue::ids::variant_die_id(b.id, Some("0599999"), spelled)
                );
                assert_eq!((rb.pm.as_ref(), rb.made), (bare.pm.as_ref(), bare.made));
            }
            let elsewhere = Variant {
                mcu: Some(String::from("another.mcu")),
                ..other
            };
            assert_eq!(
                for_variant(p, b, &elsewhere, PmSource::ProductFile, &NoLibrary),
                None,
                "{}: another main image is another build",
                b.id
            );
        }
        assert!(n >= 8, "the registered builds' recipes: {n}");
    }
}
