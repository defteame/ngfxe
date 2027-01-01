// SPDX-License-Identifier: MPL-2.0

//! Level L9: the **build** (one software release of a product), the **variant** (a sales package: a product code with
//! its language and content packs) and how far a build is trusted. A **die** is a build × variant laid on a board; its
//! id is the build's for the product's reference variant ([`Product::reference_variant`]), else
//! `<build id>-<variant slug>`.
//!
//! **Rules on the pairing, facts on the build.** A [`FirmwarePairing`] says how every build of its designator is read
//! ([`PackageRule`], landmark set, DSP rule); a [`Build`] carries what was measured of one release, and may override
//! those rules with evidence.
//!
//! **The DSP implementation is firmware data, per slot** ([`SlotPath`]): a slot runs what the session is told, else the
//! build's override, else the pairing's rule. What can run is the die's ([`DspFacts`](crate::DspFacts)) and the
//! catalogue's offer (`ngfxe_catalogue::dsp`).
//!
//! [`Product::reference_variant`]: crate::Product::reference_variant
//! [`FirmwarePairing`]: crate::FirmwarePairing

use crate::board::Board;
use crate::content::ContentCaps;
use crate::fact::{Ev, Fact, FactValue};
use crate::product::{ImageRole, SwVersion};
use crate::silicon::Endian;

/// What a build is among a product's releases: an outlier is never "the latest".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BuildKind {
    /// A public release.
    Retail,
    /// A field-test build (a netmonitor set, an operator's trial).
    FieldTest,
    /// An engineering build (its version outside the retail sequence).
    Engineering,
}

/// One image of a build: the type designator and version it carries.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImageVersion {
    /// Which image.
    pub role: ImageRole,
    /// The type designator, verbatim (`"RH-20"`).
    pub designator: &'static str,
    /// Its version.
    pub version: SwVersion,
}

impl FactValue for ImageVersion {}

impl ImageVersion {
    /// A DCT-4 MCU image: its type designator (`"RH-20"`) and MCU SW `major.minor`.
    pub const fn mcu(designator: &'static str, major: u16, minor: u16) -> Self {
        ImageVersion {
            role: ImageRole::Mcu,
            designator,
            version: SwVersion::MajorMinor { major, minor },
        }
    }
}

/// How a build names itself, one row per image (DCT-4: the MCU image; APE+CMT boards: the CMT's and the APE's).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BuildIdentity {
    /// The images.
    Images(&'static [ImageVersion]),
    /// Those of a phone with an application engine, whose version is the one a person knows the firmware by.
    WithEngine {
        /// The images a session tells the build by: the modem's.
        images: &'static [ImageVersion],
        /// The engine's version as its own software writes it, without a `V` (`05.22(07)`), which the phone's packages
        /// are named by. It is for people alone: nothing is told apart or found by it. Known as the build is
        /// ([`Build::ev`]).
        engine: &'static str,
    },
}

impl FactValue for BuildIdentity {}

impl BuildIdentity {
    /// The image of `role`.
    pub fn image(&self, role: ImageRole) -> Option<&'static ImageVersion> {
        match self {
            BuildIdentity::Images(v) | BuildIdentity::WithEngine { images: v, .. } => v.iter().find(|i| i.role == role),
        }
    }

    /// The application engine's version ([`BuildIdentity::WithEngine`]).
    pub fn engine(&self) -> Option<&'static str> {
        match self {
            BuildIdentity::Images(_) => None,
            BuildIdentity::WithEngine { engine, .. } => Some(engine),
        }
    }

    /// The version the image of `role` carries.
    pub fn version(&self, role: ImageRole) -> Option<SwVersion> {
        self.image(role).map(|i| i.version)
    }
}

/// A sales package (Nokia's "variant", L9). A regional designator is not a variant but a product with a
/// [`parent`](crate::Product::parent).
#[derive(Clone, Copy, Debug)]
pub struct Variant {
    /// The product code (`"0510966"`), as in the product file's record `4/4` and the package's `<code>.ini`.
    pub code: Fact<&'static str>,
    /// Its group in the package's manifest (`"Euro G"`).
    pub group: Fact<&'static str>,
    /// The operator a customised package was made for; `None` for retail.
    pub operator: Option<&'static str>,
    /// The pack it lays per image (`(Ppm, "g")`, `(Ucp, "g")`).
    pub packs: &'static [(ImageRole, Fact<&'static str>)],
    /// Its packs' own version, if apart from the build's.
    pub version: Option<SwVersion>,
    /// How the variant is known.
    pub ev: Ev,
}

impl Variant {
    /// The pack it lays for the image of `role`.
    pub fn pack(&self, role: ImageRole) -> Option<&'static str> {
        self.packs.iter().find(|(r, _)| *r == role).and_then(|(_, f)| f.value())
    }

    /// Its slug in a die id: its product code.
    pub fn slug(&self) -> Option<&'static str> {
        self.code.value()
    }
}

/// A file's size and SHA-256: how a host's library finds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Digest {
    /// Size in bytes.
    pub size: u64,
    /// SHA-256, lower-case hex.
    pub sha256: &'static str,
}

impl FactValue for Digest {}

/// A file a die is made from, by name and digest.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FilePin {
    /// Its name as the package ships it (`"rh20_408.exe"`, `"6220.pm"`).
    pub name: &'static str,
    /// Its size and SHA-256.
    pub digest: Digest,
}

impl FactValue for FilePin {}

/// What a build's reference die is made from, as the factory measured it. A host finds each file by its digest, so a
/// person's own copy may have any name.
#[derive(Clone, Copy, Debug)]
pub struct BuildPins {
    /// The package: a data package installer.
    pub package: FilePin,
    /// The package that holds the variant's members, where [`BuildPins::package`] lacks them: Nokia's later, smaller
    /// packages of a version hold variants alone, and are installed over the one with the main image. `None` where one
    /// package holds every member.
    pub variant_package: Option<FilePin>,
    /// The solid archive in the package holding its members (`flashfiles.dpc` in the EMEA/APAC 9.x packages).
    pub container: Option<&'static str>,
    /// The members the die is laid from, by image, as the package names them. An image of several files has one entry
    /// for each, in the order they are written (the application engine's: its core, its variant, its user disk).
    pub members: &'static [(ImageRole, &'static str)],
    /// The size and SHA-256 of each member laid beside the main image, in the order of [`BuildPins::members`]. Another
    /// package of the version may hold files of these names that differ, and what it makes is another variant. Empty
    /// where none is recorded.
    pub pack_digests: &'static [Digest],
    /// The product file (`.pm`) the permanent memory is written from. **`None` where the reference die is laid without
    /// one** ([`PmSource::Bare`]), for a build no product file of the corpus fits (the 3220's 06.22 refuses the
    /// corpus's `3220.pm`); that die is then the build's only one.
    pub product_file: Option<FilePin>,
    /// The step node's main image, decrypted: **the build's key** ([`Build::key`]). A library may hold it decrypted;
    /// otherwise the factory decrypts it from the package.
    pub mcu: Option<Digest>,
    /// The board the reference die is laid on.
    pub board: &'static Board,
    /// ngfxe's own settings, which the factory writes on every die of the build (the reference die and the one laid
    /// without a product file) after its factory set: each a whole record, written again over the one of its id and
    /// sub-index as the phone writes it. Where ngfxe chooses otherwise than Nokia's factory did: Auto-update of date
    /// and time On, the firmware's own record with the one item set. And what a new phone has and the factory set does
    /// not write: the 8310's record of the card whose names have voice tags, none yet. Never a phone's; empty where
    /// there is none, unknown where none is measured.
    pub settings: Fact<&'static [MadeRecord]>,
    /// How the pins are known.
    pub ev: Ev,
}

impl BuildPins {
    /// Its packages: the one with the main image, then the variant's own where there is one.
    pub fn packages(&self) -> impl Iterator<Item = &FilePin> {
        core::iter::once(&self.package).chain(self.variant_package.as_ref())
    }

    /// The member laid for the image of `role`.
    pub fn member(&self, role: ImageRole) -> Option<&'static str> {
        self.members_of(role).next()
    }

    /// The members laid for the image of `role`, in the order they are written.
    pub fn members_of(&self, role: ImageRole) -> impl Iterator<Item = &'static str> {
        self.members.iter().filter(move |(r, _)| *r == role).map(|(_, m)| *m)
    }

    /// The members laid beside the main image whose digests are recorded ([`BuildPins::pack_digests`]), each with its image
    /// and its name.
    pub fn digested(&self) -> impl Iterator<Item = (ImageRole, &'static str, &'static Digest)> {
        let beside = self.members.iter().filter(|(r, _)| *r != ImageRole::Mcu);
        beside.zip(self.pack_digests).map(|((r, m), d)| (*r, *m, d))
    }
}

/// How far a build is trusted: from `Verified` on, a behaviour change is a golden move
/// (`CONTRIBUTING.md#golden-moves`). SHA-256s are lower-case hex.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BuildStatus {
    /// Being brought up: its goldens (in a shard of their own) change without a golden move.
    Bringup {
        /// The SHA-256 of the die its goldens were recorded on, where the factory's trial pins one.
        die: Option<&'static str>,
        /// The SHA-256 of its die laid without a product file ([`PmSource::Bare`]), where the factory's trial pins one
        /// beside a reference die laid with one.
        bare_die: Option<&'static str>,
        /// The SHA-256s of what `die`'s board has beside it, each with its slot (`ape.nand`): the die's own says nothing
        /// of them. Empty for a phone of one memory, and where none is pinned.
        media: &'static [(&'static str, &'static str)],
    },
    /// Resolvable and laid by the factory, never verified: a person's own package of a modelled product.
    Unverified,
    /// Verified, with the die, shard and DSP its goldens were recorded on.
    Verified {
        /// The SHA-256 of its reference die.
        die: &'static str,
        /// The golden shard its trials hold (repository-relative).
        shard: &'static str,
        /// The SHA-256 of its die laid without a product file ([`PmSource::Bare`]), where the factory's trial pins one;
        /// held to the same shard, and a person's die from the package alone must match it byte for byte.
        bare_die: Option<&'static str>,
        /// **The DSP its goldens and dies were recorded on**, per slot. Not a default: a session told nothing runs
        /// [`Build::dsp`], else the pairing's rule. The six reference builds were recorded on the stand-in
        /// (`All(Hle)`), every later build on the DSP's own code (`All(Lle)`); the stand-in is offered only for a build
        /// recorded on it (`ngfxe_catalogue::support::dsp_offer`).
        dsp: DspDefaults,
    },
}

impl FactValue for BuildStatus {}

/// The DSP implementation a slot runs; the session resolves it into its `DspChoice`.
pub use ngfxe_emu_core::DspImpl;

impl FactValue for DspImpl {}

/// A DSP slot: `<node id>.<agent>`, the agent being the DSP's id on its die ([`DspFacts::id`](crate::DspFacts::id)), as
/// in `"upp.dsp"` or `"tiku.cdsp"`. `ngfxe_catalogue::dsp::slots` resolves one against a board.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SlotPath(pub &'static str);

impl FactValue for SlotPath {}

impl SlotPath {
    /// The node's id: before the last dot (empty if none).
    pub fn node(&self) -> &'static str {
        self.0.rsplit_once('.').map_or("", |(n, _)| n)
    }

    /// The agent's id: after the last dot.
    pub fn agent(&self) -> &'static str {
        self.0.rsplit_once('.').map_or(self.0, |(_, a)| a)
    }
}

/// A DSP implementation per slot: a pairing's rule or a build's override. A default is `Lle`, `Hle` or `Null`;
/// `Replay` and `Shadow` are instruments, never a default (`ngfxe_catalogue::dsp::check`). **`Null` is a
/// declaration**: the DSP's core is held in reset (the megacell's peripherals and memories stay live), so the board
/// resolves though no core crate runs that DSP; what the phone loses is the known-limitations row `dsp-null`
/// (`docs/reference/known-limitations.md`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DspDefaults {
    /// Every slot.
    All(DspImpl),
    /// Per slot; a slot not listed runs the pairing's rule (in a pairing's own rule: the DSP's own code).
    PerSlot(&'static [(SlotPath, DspImpl)]),
}

impl FactValue for DspDefaults {}

impl DspDefaults {
    /// The implementation `slot` runs under these defaults, if they name it.
    pub fn slot(&self, slot: &str) -> Option<DspImpl> {
        match self {
            DspDefaults::All(i) => Some(*i),
            DspDefaults::PerSlot(v) => v.iter().find(|(p, _)| p.0 == slot).map(|(_, i)| *i),
        }
    }
}

/// Where a build's image holds a DSP program, as an offset into the flash the image is laid on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DspPlace {
    /// Its first byte in the flash.
    pub flash: u32,
    /// Its length in bytes; `None` when nothing in the image bounds it.
    pub bytes: Option<u32>,
}

impl FactValue for DspPlace {}

/// A DSP program's identity: the SHA-256 of its bytes as the image holds them.
pub use ngfxe_digest::CodeId;

impl FactValue for CodeId {}

/// **A DSP program's mailbox layout (the MDI)** in the API RAM, as byte offsets from the first byte of the die's API
/// RAM window with a DSP address ([`DspWindow`](crate::DspWindow)): the m2d ring of 16-bit elements from offset 0, the
/// d2m ring right after it, four 16-bit cursors (m2d head, m2d tail, d2m head, d2m tail, in that order \[S\]) and the
/// two halves of the frame counter.
///
/// **A fact of the program, not of the die**: two builds on one die lay it out two ways, and each falls silent under
/// the other's (measured). The machine maps [`MailboxLayout::window`]; the silicon's own size is \[U\].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MailboxLayout {
    /// Elements in the m2d ring.
    pub m2d_slots: u16,
    /// Elements in the d2m ring.
    pub d2m_slots: u16,
    /// Offset of the first cursor (m2d head); the other three follow, two bytes apart.
    pub cursors: u32,
    /// Offset of the frame counter's high half; the low half follows.
    pub frame_counter: u32,
    /// Bytes of API RAM the layout needs: the window the machine maps.
    pub window: u32,
}

impl FactValue for MailboxLayout {}

/// One DSP program of a build. An HLE keys what it knows on its identity (digests only: no firmware byte enters the
/// tree). On a die whose DSP flash a register selects ([`DspFlash::Selected`](crate::DspFlash::Selected)), the place is
/// the build's, not the die's.
#[derive(Clone, Copy, Debug)]
pub struct DspProgram {
    /// The slot that runs it.
    pub slot: SlotPath,
    /// Where the image holds it.
    pub place: Fact<DspPlace>,
    /// Its identity, copied from the catalog's `builds.yaml` as a constant ([`CodeId::of_hex`]: anything but 64 hex
    /// digits does not compile); `ngfxe-catalogue`'s `tests/product_catalog.rs` holds it to that row.
    pub code: Fact<CodeId>,
    /// Its mailbox layout on an MDI slot; unknown on another interface, or not read.
    pub mailbox: Fact<MailboxLayout>,
    /// How the program is known to be this slot's.
    pub ev: Ev,
}

/// A landmark set's key in the tools' built-in sets (`ngfxe_fw_mcu::sig::BUILTIN`: `"dct4"`, `"dct4_uem"`,
/// `"dct4_0622"`, `"dct4_0620"`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SetKey(pub &'static str);

impl FactValue for SetKey {}

/// A lay procedure's id: the image platform, and the way where it has several (`"dct4"`, `"dct4-image"`). A row of
/// `ngfxe_emu_factory::procedure`; revisions in `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ProcedureId(pub &'static str);

impl FactValue for ProcedureId {}

/// How a package is read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PackageForm {
    /// A data package: Phoenix's installer, read as data and never run, holding the product folder (the product-type
    /// INI's flash templates, a `<code>.ini` per product code, the flash files; in a solid `.dpc` in the EMEA/APAC 9.x
    /// packages). Its members are what Phoenix's variant resolver names (`ngfxe-fmt-dp`'s `resolve`).
    DataPackage,
}

impl FactValue for PackageForm {}

/// How the variant a die lays is chosen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VariantBy {
    /// By the product code the product file (`.pm`, record `4/4`) carries.
    ProductFile,
}

impl FactValue for VariantBy {}

/// Where the product file's SW-type record (`4/15`) comes from, when the builds need one written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SwTypeRule {
    /// From the image's own `ST_SW_TYPE_VALIDITY_TEST` (`ngfxe-fw pm import --sw-type auto`).
    FromImage,
}

impl FactValue for SwTypeRule {}

/// What a die's permanent memory starts from. [`PackageRule::pm_sources`] lists the sources a trial has started the
/// product's phone from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PmSource {
    /// A product file (`.pm`) saved from a phone by service software: its records written into the image's store, plus
    /// what [`PackageRule::sw_type`] adds.
    ProductFile,
    /// No product file: only [`PackageRule::sw_type`]'s record and [`PackageRule::made`]; with neither, the area stays
    /// erased and the phone writes its own content at first start, as a new one does. Not the tools' "virgin" set
    /// (`ngfxe-fw pm import --virgin`), which does not start the phones.
    Bare,
}

impl FactValue for PmSource {}

/// A source a product's dies may be laid from, and the DSP implementations such a die **runs fully** with (reaches the
/// network and meets the scenario goldens), as the trials measured. Under another, the die runs but does not reach the
/// network.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PmSourceUse {
    /// The source.
    pub source: PmSource,
    /// The DSP implementations it runs fully with.
    pub dsp: &'static [DspImpl],
}

impl FactValue for PmSourceUse {}

/// A permanent-memory record the factory **makes** for a die laid without a product file ([`PmSource::Bare`]): content
/// the code needs at first start and does not write itself, or a setting Nokia's factory writes over the firmware's
/// default (the 5140's product profile, whose default names the 5140b). Values are derived (from the board's model, the
/// firmware's defaults or a documented nominal figure, each with its basis), never copied from a phone. **A phone's
/// identity (IMEI, serial numbers), locks, certificates and keys are never made.**
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MadeRecord {
    /// The PM record id.
    pub id: u16,
    /// Its sub-index.
    pub sub: u16,
    /// Its payload.
    pub payload: MadePayload,
}

/// A made record's payload, as the record holds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MadePayload {
    /// 16-bit words, written in the phone's byte order ([`MadeRecord::bytes_in`]).
    Words(&'static [u16]),
    /// Bytes as they are (an odd-length record, or one the firmware reads as bytes).
    Bytes(&'static [u8]),
}

impl FactValue for MadeRecord {}

/// A press of the factory's at a new phone's first start, as a person's would be ([`PackageRule::first_start`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FirstKey {
    /// How long after the press before it, or after the start, in the phone's milliseconds.
    pub after_ms: u32,
    /// What is pressed.
    pub press: FirstPress,
    /// The page it is meant for, as the build's own variant shows it. The factory leaves the start out where another
    /// stands as the press comes, and the phone asks its person. `None`: not looked at.
    pub on: Option<Shown>,
}

impl FactValue for FirstKey {}

/// What a [`FirstKey`] presses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FirstPress {
    /// A key, as the board names it.
    Key(&'static str),
    /// The board's touch screen, at a point of its display in pixels.
    Touch {
        /// The column.
        x: u16,
        /// The row.
        y: u16,
    },
    /// The same, at a place that holds nothing, to light a display gone dark: the picture stays as it is.
    Light {
        /// The column.
        x: u16,
        /// The row.
        y: u16,
    },
    /// The same, at the middle of the field, wherever it stands as the press comes.
    TouchField(Field),
}

impl FactValue for FirstPress {}

/// A field of one colour in a part of the display, a box or a button: the text before it, another in each language and
/// version, moves it, and its colour finds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Field {
    /// The first column of the part it is looked for in, and the one behind its last.
    pub columns: (u16, u16),
    /// The part's first row, and the one behind its last.
    pub rows: (u16, u16),
    /// Its colour, which nothing else in that part has: red, green and blue.
    pub rgb: [u8; 3],
}

impl FactValue for Field {}

/// A page of a phone's, known by a part of its display: one without the time, a date or a cursor, whose pixels are the
/// same whenever the page stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shown {
    /// The part's first column, and the one behind its last.
    pub columns: (u16, u16),
    /// Its first row, and the one behind its last.
    pub rows: (u16, u16),
    /// The SHA-256 of its pixels, row by row, each its red, green and blue.
    pub sha256: &'static str,
}

impl FactValue for Shown {}

impl FirstKey {
    /// The key `name`, `after_ms` after the press before it.
    #[must_use]
    pub const fn key(after_ms: u32, name: &'static str) -> Self {
        Self::new(after_ms, FirstPress::Key(name))
    }

    /// The touch screen at `x`, `y`, `after_ms` after the press before it.
    #[must_use]
    pub const fn touch(after_ms: u32, x: u16, y: u16) -> Self {
        Self::new(after_ms, FirstPress::Touch { x, y })
    }

    /// The touch screen at the empty place `x`, `y`, only to light the display.
    #[must_use]
    pub const fn light(after_ms: u32, x: u16, y: u16) -> Self {
        Self::new(after_ms, FirstPress::Light { x, y })
    }

    /// The touch screen at the middle of `field`, `after_ms` after the press before it.
    #[must_use]
    pub const fn touch_field(after_ms: u32, field: Field) -> Self {
        Self::new(after_ms, FirstPress::TouchField(field))
    }

    const fn new(after_ms: u32, press: FirstPress) -> Self {
        Self {
            after_ms,
            press,
            on: None,
        }
    }

    /// The same press, meant for the page `on`.
    #[must_use]
    pub const fn on(mut self, on: Shown) -> Self {
        self.on = Some(on);
        self
    }
}

/// A new phone's first start in the factory ([`PackageRule::first_start`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FirstStartRule {
    /// The presses, in their order.
    pub keys: &'static [FirstKey],
    /// The presses for another version or another variant of the phone, whose pages have other texts: none of them is
    /// held to a page. Empty where [`keys`](Self::keys) serve them too.
    pub others: &'static [FirstKey],
    /// What this start leaves in the power chip's clock, on a phone that asks its person for the time and the date
    /// where that chip is new: it is no part of the die, so an app gives it to a phone made from one, which then takes
    /// the time from its network. `None` on a phone that asks nothing with a new chip either.
    pub clock: Option<ClockLeft>,
    /// The phone's desk, where the presses bring it: what stands at the end, or before the phone is switched off.
    /// `None`: not looked at.
    pub desk: Option<Shown>,
    /// Whether the last press switches the phone off, so that its display shows nothing at the end.
    pub switches_off: bool,
    /// What a person then does with a phone made from the die in its first minutes, in its order: the blocks of code the
    /// translators' profile of its published image names are those of such a session. Empty where none is written down.
    pub first_use: &'static [FirstUse],
}

impl FactValue for FirstStartRule {}

/// One thing a person does with a new phone ([`FirstStartRule::first_use`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FirstUse {
    /// When, in the phone's milliseconds from its start.
    pub at_ms: u32,
    /// What.
    pub what: UseOf,
}

impl FactValue for FirstUse {}

/// What a [`FirstUse`] does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UseOf {
    /// A key, as the board names it, held for so many milliseconds.
    Key(&'static str, u32),
    /// The board's touch screen touched at a point of its display in pixels, the column and the row.
    Touch(u16, u16),
    /// The pen put down at a point and drawn to another row within a second, then lifted.
    Draw {
        /// The column.
        x: u16,
        /// The row it is put down at.
        y: u16,
        /// The row it is lifted at.
        to: u16,
    },
    /// The phone brought in the position of this id ([`Pose::id`](crate::pose::Pose::id)).
    Pose(&'static str),
}

impl FactValue for UseOf {}

/// What a phone that has run leaves in the clock of its power chip ([`FirstStartRule::clock`]), the counter apart: a
/// new phone's counts from 0.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ClockLeft {
    /// `RTCMAR`, the alarm's minute.
    pub alarm_minute: u8,
    /// `RTCHAR`, the alarm's hour.
    pub alarm_hour: u8,
    /// `RTCCALR`, the calibration.
    pub calibration: u8,
}

impl FactValue for ClockLeft {}

impl FactValue for MadePayload {}

impl MadeRecord {
    /// The payload's bytes, as a big-endian phone's record holds them.
    pub fn bytes(&self) -> impl Iterator<Item = u8> + '_ {
        self.bytes_in(Endian::Be32)
    }

    /// The payload's bytes, as the record of a phone whose core is `endian` holds them.
    pub fn bytes_in(&self, endian: Endian) -> impl Iterator<Item = u8> + '_ {
        let (words, bytes): (&[u16], &[u8]) = match self.payload {
            MadePayload::Words(w) => (w, &[]),
            MadePayload::Bytes(b) => (&[], b),
        };
        words
            .iter()
            .flat_map(move |w| match endian {
                Endian::Be32 => w.to_be_bytes(),
                Endian::Le => w.to_le_bytes(),
            })
            .chain(bytes.iter().copied())
    }

    /// The payload's length in bytes.
    #[must_use]
    pub const fn len(&self) -> usize {
        match self.payload {
            MadePayload::Words(w) => w.len() * 2,
            MadePayload::Bytes(b) => b.len(),
        }
    }

    /// Whether the payload is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A program a lay needs beside the phone's own files: the maker's flash loader of a medium, from the phone's own
/// package or from another type's ([`PackageRule::loader`]). This one file is taken from there, by its digest, and
/// nothing else.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LoaderPin {
    /// The packages known to hold it, any of which serves, the one a person is asked for first.
    pub packages: &'static [FilePin],
    /// The phone those packages are for, as a person knows it.
    pub of: &'static str,
    /// The names it has in them.
    pub members: &'static [&'static str],
    /// Its size and SHA-256.
    pub digest: Digest,
    /// What it divides an erased chip into before it writes one.
    pub area: ChipArea,
    /// Of the files it writes and their modem's images, those some packages of the phone name and lack: each by its
    /// name, with a package known to hold it. For a person's words alone ([`LoaderPin::holder`]): nothing is refused or
    /// built by it.
    pub elsewhere: &'static [(&'static str, &'static str)],
}

impl FactValue for LoaderPin {}

impl LoaderPin {
    /// A package of the phone known to hold the flash file `name`, which another of its packages names and lacks.
    #[must_use]
    pub fn holder(&self, name: &str) -> Option<&'static str> {
        let of = self.elsewhere.iter().find(|(file, _)| file.eq_ignore_ascii_case(name));
        of.map(|(_, package)| *package)
    }
}

/// The image area of a chip a flash loader divides: what the loader is told once, before the first file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ChipArea {
    /// The bytes of images it holds.
    pub image: u32,
    /// The bytes of the chip it takes for them.
    pub raw: u32,
}

impl FactValue for ChipArea {}

/// How a package of a designator's builds is read. Members and variant are found by structure and the tools' identity,
/// never by a file's name.
#[derive(Clone, Copy, Debug)]
pub struct PackageRule {
    /// The package's form.
    pub form: PackageForm,
    /// How the variant is chosen.
    pub variant: VariantBy,
    /// The SW-type record the product file needs written, if any.
    pub sw_type: Option<SwTypeRule>,
    /// The sources a trial proved the phone starts from; the catalog's `firmware.product_file` says `optional` where
    /// [`PmSource::Bare`] is listed. Unknown: a product file only, with nothing stated on what runs fully.
    pub pm_sources: Fact<&'static [PmSourceUse]>,
    /// The records the factory makes for a die laid without a product file, beside [`PackageRule::sw_type`]'s; empty
    /// where the firmware writes all it needs at first start.
    pub made: Fact<&'static [MadeRecord]>,
    /// ngfxe's own settings of a version no product lists, written on its die as a listed build's
    /// ([`BuildPins::settings`]) are. `None` where no record is known to be right for a version not measured: it gets
    /// none.
    pub settings: Option<Fact<&'static [MadeRecord]>>,
    /// The keys the factory presses at the first start: what the phone asks a person there, answered as it stands, then,
    /// on an S60 phone, the network's time switched on in its own menu, on which it restarts itself. `None` where a new
    /// phone asks nothing at its first start, or takes the setting as a record ([`PackageRule::settings`]).
    pub first_start: Option<Fact<FirstStartRule>>,
    /// The flash loader the lay writes a medium with, from the type's own package or, where that holds none, another
    /// type's ([`PackageRule::loader_apart`]). `None` where the lay needs none.
    pub loader: Option<Fact<LoaderPin>>,
    /// The lay procedure.
    pub procedure: ProcedureId,
    /// The id a retail content pack's file name carries, `?` in the place of the letters of the language pack it goes
    /// with (`x?1`: content `xb1` with pack `b`). `None` where the id is those letters.
    pub content_id: Option<Fact<&'static str>>,
    /// How the rule is known.
    pub ev: Ev,
}

impl PackageRule {
    /// The flash loader a person gives another type's package for, beside the package of `pins`; `None` where the lay
    /// needs none, or the build's own package holds it.
    #[must_use]
    pub fn loader_apart(&self, pins: &BuildPins) -> Option<LoaderPin> {
        let pin = self.loader.as_ref().and_then(Fact::value)?;
        let own = pin.packages.iter().any(|p| p.digest == pins.package.digest);
        (!own).then_some(pin)
    }

    /// The letters of the language pack the retail content pack of id `id` goes with ([`PackageRule::content_id`]):
    /// `None` for an id of another shape, an operator's content, which only a product code's file pairs with a pack.
    #[must_use]
    pub fn content_letters<'a>(&self, id: &'a str) -> Option<&'a str> {
        let shape = self.content_id.as_ref().and_then(Fact::value).unwrap_or("?");
        let (before, after) = shape.split_once('?')?;
        let rest = id.len().checked_sub(after.len()).filter(|n| *n >= before.len())?;
        let (start, end) = (id.get(..before.len())?, id.get(rest..)?);
        let letters = id.get(before.len()..rest)?;
        let is = (1..=2).contains(&letters.len()) && letters.bytes().all(|b| b.is_ascii_alphabetic());
        (is && start.eq_ignore_ascii_case(before) && end.eq_ignore_ascii_case(after)).then_some(letters)
    }

    /// The keys the factory presses at the first start ([`PackageRule::first_start`]); none where it has no rule of one.
    #[must_use]
    pub fn first_keys(&self) -> &'static [FirstKey] {
        self.first_start.as_ref().and_then(Fact::value).map_or(&[], |f| f.keys)
    }

    /// The keys for the first start of another version or another variant than the tested ([`FirstStartRule::others`]).
    #[must_use]
    pub fn first_keys_of_others(&self) -> &'static [FirstKey] {
        match self.first_start.as_ref().and_then(Fact::value) {
            Some(f) if !f.others.is_empty() => f.others,
            _ => self.first_keys(),
        }
    }

    /// Whether the first start ends with the phone switched off ([`FirstStartRule::switches_off`]).
    #[must_use]
    pub fn first_start_switches_off(&self) -> bool {
        self.first_start
            .as_ref()
            .and_then(Fact::value)
            .is_some_and(|f| f.switches_off)
    }

    /// What a person does with a new phone in its first minutes ([`FirstStartRule::first_use`]); nothing where the rule
    /// writes none down.
    #[must_use]
    pub fn first_use(&self) -> &'static [FirstUse] {
        self.first_start
            .as_ref()
            .and_then(Fact::value)
            .map_or(&[], |f| f.first_use)
    }

    /// The desk the first start brings the phone to ([`FirstStartRule::desk`]).
    #[must_use]
    pub fn first_desk(&self) -> Option<Shown> {
        self.first_start.as_ref().and_then(Fact::value)?.desk
    }

    /// What the first start leaves in the power chip's clock, where a phone with a new one asks for the time and the
    /// date ([`FirstStartRule::clock`]).
    #[must_use]
    pub fn clock_left(&self) -> Option<ClockLeft> {
        self.first_start.as_ref().and_then(Fact::value)?.clock
    }

    /// Whether a die may be laid from `source`. An unknown fact allows a product file only.
    pub fn lays_from(&self, source: PmSource) -> bool {
        match self.pm_sources.value() {
            Some(uses) => uses.iter().any(|u| u.source == source),
            None => source == PmSource::ProductFile,
        }
    }

    /// The DSP implementations a die laid from `source` runs fully with; `None` if the fact is unknown or does not list
    /// the source.
    pub fn runs_fully_with(&self, source: PmSource) -> Option<&'static [DspImpl]> {
        self.pm_sources
            .value()
            .and_then(|uses| uses.iter().find(|u| u.source == source))
            .map(|u| u.dsp)
    }
}

/// One software release of a product (L9).
#[derive(Clone, Copy, Debug)]
pub struct Build {
    /// The die id of its reference variant. The six reference builds' ids are frozen (`"rh20-0408"`); a new one is
    /// `<product slug>-v<fragment>` (`ngfxe_catalogue::ids::build_id`: `"rh20-v0515"`).
    pub id: &'static str,
    /// What it is among the product's releases.
    pub kind: BuildKind,
    /// For people (`"6220 RH-20, MCU 04.08"`).
    pub title: &'static str,
    /// How it names itself.
    pub identity: BuildIdentity,
    /// The sales packages the library holds for it.
    pub variants: &'static [&'static Variant],
    /// What it takes as content, where measured.
    pub content: Option<&'static ContentCaps>,
    /// What its reference die is made from, where measured.
    pub pins: Option<&'static BuildPins>,
    /// An override of the pairing's landmark set.
    pub landmarks: Option<SetKey>,
    /// An override of the pairing's DSP rule, with its evidence. The six reference builds have none: they default to
    /// their own DSP code, though recorded on the stand-in ([`BuildStatus::Verified`]'s `dsp`).
    pub dsp: Option<DspDefaults>,
    /// Its DSP programs, one per measured slot.
    pub dsp_programs: &'static [DspProgram],
    /// The accessory identities in its firmware's own Pop-Port table: an identified accessory is fitted only if listed.
    /// `None`: not read, and none is fitted.
    pub accessory_ids: Option<&'static crate::AccessoryTable>,
    /// How far it is trusted.
    pub status: BuildStatus,
    /// How the build is known.
    pub ev: Ev,
}

impl Build {
    /// The version its MCU image carries.
    pub fn mcu_version(&self) -> Option<SwVersion> {
        self.identity.version(ImageRole::Mcu)
    }

    /// The designator its MCU image carries.
    pub fn mcu_designator(&self) -> Option<&'static str> {
        self.identity.image(ImageRole::Mcu).map(|i| i.designator)
    }

    /// **Its key**: the digest of its step node's main image **as plaintext** ([`BuildPins::mcu`]), the catalog's
    /// `build:` key; never an encrypted file's digest. A version does not identify a build (92 (type, version) pairs in
    /// the catalog name two or more); the key does, and a build under several product types has one key and an id
    /// under each. The other nodes' images are members by (node, role).
    pub fn key(&self) -> Option<&'static Digest> {
        self.pins.and_then(|p| p.mcu.as_ref())
    }

    /// The SHA-256 of its reference die, where pinned (verified, or [`BuildStatus::Bringup`] with a `die`).
    pub fn reference_die(&self) -> Option<&'static str> {
        match self.status {
            BuildStatus::Verified { die, .. } => Some(die),
            BuildStatus::Bringup { die, .. } => die,
            BuildStatus::Unverified => None,
        }
    }

    /// The SHA-256s of its reference die's other memories, each with its slot, where pinned ([`BuildStatus::Bringup`]'s
    /// `media`).
    pub fn reference_media(&self) -> &'static [(&'static str, &'static str)] {
        match self.status {
            BuildStatus::Bringup { media, .. } => media,
            BuildStatus::Verified { .. } | BuildStatus::Unverified => &[],
        }
    }

    /// The DSP its goldens were recorded on ([`BuildStatus::Verified`]'s `dsp`); `None` if not verified (its runs take
    /// its default).
    pub fn recorded_dsp(&self) -> Option<DspDefaults> {
        match self.status {
            BuildStatus::Verified { dsp, .. } => Some(dsp),
            BuildStatus::Bringup { .. } | BuildStatus::Unverified => None,
        }
    }

    /// The SHA-256 of its second die, laid without a product file (`<build id>-bare`), where a verified build, or one
    /// being brought up, pins one.
    pub fn bare_die(&self) -> Option<&'static str> {
        match self.status {
            BuildStatus::Verified { bare_die, .. } | BuildStatus::Bringup { bare_die, .. } => bare_die,
            BuildStatus::Unverified => None,
        }
    }

    /// Whether its reference die, then its only die, is laid without a product file ([`BuildPins::product_file`]
    /// `None`).
    pub fn laid_without_product_file(&self) -> bool {
        self.pins.is_some_and(|p| p.product_file.is_none())
    }

    /// The SHA-256 of **the die to run without a product file**: the reference die if it is laid without one, else
    /// [`Build::bare_die`]. Every reader uses this.
    pub fn die_without_product_file(&self) -> Option<&'static str> {
        if self.laid_without_product_file() {
            self.reference_die()
        } else {
            self.bare_die()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MadePayload, MadeRecord};
    use crate::silicon::Endian;

    /// A made record's words are written in the phone's byte order, its bytes as they are.
    #[test]
    fn a_made_record_s_bytes() {
        let made = |payload| MadeRecord { id: 1, sub: 0, payload };
        let words = made(MadePayload::Words(&[0x0102, 0x0304]));
        assert!(words.bytes().eq([1, 2, 3, 4]));
        assert!(words.bytes_in(Endian::Be32).eq([1, 2, 3, 4]));
        assert!(words.bytes_in(Endian::Le).eq([2, 1, 4, 3]));
        let bytes = made(MadePayload::Bytes(&[1, 2, 3]));
        assert!(bytes.bytes_in(Endian::Le).eq([1, 2, 3]));
    }
}
