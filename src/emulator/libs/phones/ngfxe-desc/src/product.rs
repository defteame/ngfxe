// SPDX-License-Identifier: MPL-2.0

//! Levels L0, L8 and L9: the family, the product, the firmware pairing (which boards a build runs on and how its
//! packages are read) and the legality rules. Builds and variants are in [`crate::build`].
//!
//! A build's identity is parsed from its images (`ngfxe-fw-mcu` for DCT-4). A build of a pairing's designator that no
//! product lists still resolves, runs under the pairing's rules and is laid as an `Unverified` die.
//!
//! **A build may serve several products** (222 of the catalog's 785 distinct DCT-4 builds are listed under two or more
//! types): two products' pairings name its designator, or a twin shares its [`parent`](Product::parent)'s builds. The
//! catalogue's resolver picks the product an image runs as (the product the board belongs to, else a product-type
//! hint, else a refusal naming every board), never the first match.

use core::cmp::Ordering;

use crate::board::{Board, HwidRange};
use crate::build::{Build, DspDefaults, PackageRule, ProcedureId, SetKey, Variant};
use crate::digest::digest_keys;
use crate::fact::{Ev, Fact, FactValue};
use crate::part::{CompanionLineage, CompanionPart, ModelKey, PartRef};
use crate::radio::{Band, RadioSystem};
use crate::silicon::{CoreKind, DspInterface, DspKind, Endian, MegacellKind, SiliconRev, SocKind};

/// The image of a build set a fact is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageRole {
    /// The MCU image (on DCT-4 it carries the identity block: type designator and MCU SW version).
    Mcu,
    /// The application engine's image set on a two-node board (the Communicators' `0x28` partition records: an EKA1
    /// core ROM, ROFS, FAT16 user disks, boot loaders), beside the modem's MCU image.
    Ape,
    /// The language pack (PPM) a variant lays in the MCU image's PPM window.
    Ppm,
    /// The content pack (UCP) a variant's first boot extracts into the file system.
    Ucp,
    /// A content image a variant lays at its own address with its content in place (the 3220's at `0x01A40000`); no
    /// first boot extracts it (procedure `dct4-image`).
    ContentImage,
    /// The NAI file a Series 30 package lays at its own address beside the main image and the language pack (the
    /// 1600's `NaiFile1`, at `0x01380000`): the main menu's look and its items are in it.
    Nai,
}

// Machine digest keys (`crate::digest`): the image a media slot is laid from.
digest_keys!(ImageRole {
    Mcu => "mcu",
    Ape => "ape",
    Ppm => "ppm",
    Ucp => "ucp",
    ContentImage => "content-image",
    Nai => "nai",
});

/// A software version in its identity form. A form is named by its shape, never by a generation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum SwVersion {
    /// `MAJOR.MINOR` (every DCT-3 build, most DCT-4 and Series 40 BB5 builds): leading letters dropped, each number of
    /// 1–4 digits compared as an integer, so `5.02 < 5.15 < 5.20` and `"a4.08"` is 4.08.
    MajorMinor {
        /// The major number.
        major: u16,
        /// The minor number.
        minor: u16,
    },
}

impl FactValue for SwVersion {}

impl SwVersion {
    /// Parses `MAJOR.MINOR` as the identity block and service bulletins spell it (`"a4.08"`, `"6.34"`, `"03.10"`,
    /// `"G4.63"`): ASCII letters, 1–4 digits, `.`, 1–4 digits, then nothing up to the first NUL. `None` otherwise.
    pub const fn parse_major_minor(s: &str) -> Option<SwVersion> {
        let all = s.as_bytes();
        let mut len = 0;
        while len < all.len() && all[len] != 0 {
            len += 1;
        }
        let mut i = 0;
        while i < len && all[i].is_ascii_alphabetic() {
            i += 1;
        }
        let mut v = [0u16; 2];
        let mut k = 0;
        while k < 2 {
            if i >= len || !all[i].is_ascii_digit() {
                return None;
            }
            let mut digits = 0;
            while i < len && all[i].is_ascii_digit() {
                digits += 1;
                if digits > 4 {
                    return None;
                }
                v[k] = v[k] * 10 + (all[i] - b'0') as u16;
                i += 1;
            }
            if k == 0 {
                if i >= len || all[i] != b'.' {
                    return None;
                }
                i += 1;
            }
            k += 1;
        }
        if i != len {
            return None;
        }
        Some(SwVersion::MajorMinor {
            major: v[0],
            minor: v[1],
        })
    }

    /// The version's fragment in a new build id: each number with at least two digits (4.08 → `0408`, so
    /// `rh20-v0408`).
    pub const fn id_fragment(self) -> IdFragment {
        IdFragment(self)
    }

    /// Orders two versions of one form (`None` across forms).
    pub const fn compare(&self, other: &SwVersion) -> Option<Ordering> {
        let (SwVersion::MajorMinor { major: am, minor: an }, SwVersion::MajorMinor { major: bm, minor: bn }) =
            (*self, *other);
        Some(if am != bm {
            if am < bm { Ordering::Less } else { Ordering::Greater }
        } else if an != bn {
            if an < bn { Ordering::Less } else { Ordering::Greater }
        } else {
            Ordering::Equal
        })
    }
}

/// A version's fragment in a build id ([`SwVersion::id_fragment`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct IdFragment(pub SwVersion);

impl FactValue for IdFragment {}

impl core::fmt::Display for IdFragment {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            SwVersion::MajorMinor { major, minor } => write!(f, "{major:02}{minor:02}"),
        }
    }
}

/// A component a composition rule names.
#[derive(Clone, Copy, Debug)]
pub enum Component {
    /// A silicon revision.
    Silicon(&'static SiliconRev),
    /// A companion part.
    Companion(&'static CompanionPart),
    /// Another part.
    Part(PartRef),
}

/// A legality rule. The resolver judges firmware rules against the build's identity; the catalogue's tests check
/// composition rules on the board literals.
#[derive(Clone, Copy, Debug)]
pub enum Legality {
    /// Firmware rule (on a board): a build of `image` older than `version` must not run here (a bulletin's "MCU SW
    /// version 3.62 or later must be used with Combo Memory 4347029").
    MinSw {
        /// The image whose version is judged.
        image: ImageRole,
        /// The part the bulletin names, if it names one.
        part: Option<PartRef>,
        /// The minimum.
        version: SwVersion,
        /// The minimum as the bulletin spells it (refusals quote it).
        spelled: &'static str,
        /// The bulletin.
        ev: Ev,
    },
    /// Composition rule (on a board): `a` is fitted only together with `b` (UPP8M v6.11 only with UEMEK 3.0).
    Pairing {
        /// The component that needs the other.
        a: Component,
        /// The component it needs.
        b: Component,
        /// The bulletin.
        ev: Ev,
    },
    /// Composition rule (on a board): a strap that selects a die option is fitted only with that die.
    Strap {
        /// The strap part as fitted.
        strap: PartRef,
        /// The die it is fitted for.
        die: &'static SiliconRev,
        /// The bulletin.
        ev: Ev,
    },
    /// Firmware rule (on a product): builds of `image` run only on boards whose HWID lies in `range`.
    HwidRange {
        /// The image the rule is about.
        image: ImageRole,
        /// The HWIDs its builds support.
        range: HwidRange,
        /// The bulletin.
        ev: Ev,
    },
    /// Firmware rule (on a product): builds of `image` do not support boards fitting `die` (NHL-8 SB-027: "3650 SW
    /// does not support UPP_WD2 v3.2").
    SoftwareUnsupportedDie {
        /// The image the rule is about.
        image: ImageRole,
        /// The die.
        die: &'static SiliconRev,
        /// The bulletin.
        ev: Ev,
    },
}

impl Legality {
    /// A minimum software version as the bulletin spells it. In a `static`, a spelling that is not a version fails to
    /// compile.
    pub const fn min_sw(image: ImageRole, part: Option<PartRef>, spelled: &'static str, ev: Ev) -> Legality {
        match SwVersion::parse_major_minor(spelled) {
            Some(version) => Legality::MinSw {
                image,
                part,
                version,
                spelled,
                ev,
            },
            None => panic!("a minimum software version must read as MAJOR.MINOR"),
        }
    }
}

/// The identity one image of a build carries.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImageIdentity {
    /// Which image.
    pub role: ImageRole,
    /// The type designator, verbatim (`"RH-20"`).
    pub designator: &'static str,
}

/// A firmware pairing: a build set whose images carry these identities runs on these boards, under these rules.
#[derive(Clone, Copy, Debug)]
pub struct FirmwarePairing {
    /// The identity each image of the set carries.
    pub images: &'static [ImageIdentity],
    /// The boards its builds may run on, by preference: without `--board`, a build runs on the first it is legal on.
    /// There is no default board beyond this list.
    pub boards: &'static [&'static Board],
    /// How a package of its builds is read; `None`: none is read.
    pub package: Option<&'static PackageRule>,
    /// Its builds' built-in landmark set (a key of `ngfxe_fw_mcu::sig::BUILTIN`), loaded at the caller's choice.
    pub landmarks: Option<SetKey>,
    /// The landmark set's path as the run prints it in its `landmarks` line, kept byte for byte for the reference
    /// boards' recorded output.
    pub landmarks_path: Option<&'static str>,
    /// The DSP implementation per slot of its builds ([`Build::dsp`] overrides it): `All(Lle)`, the DSP's own code,
    /// for every new pairing.
    pub dsp: DspDefaults,
    /// How the identities, the board list and the rules are known.
    pub ev: Ev,
}

impl FirmwarePairing {
    /// The designator the image of `role` carries.
    pub fn designator(&self, role: ImageRole) -> Option<&'static str> {
        self.images.iter().find(|i| i.role == role).map(|i| i.designator)
    }

    /// Whether the pairing lists the board `board_id`.
    pub fn runs_on(&self, board_id: &str) -> bool {
        self.boards.iter().any(|b| b.id == board_id)
    }
}

/// Another spelling of a product's designator that its images carry.
#[derive(Clone, Copy, Debug)]
pub struct Alias {
    /// The spelling, verbatim.
    pub designator: &'static str,
    /// Where it was read.
    pub ev: Ev,
}

/// A product (L8): one type designator.
#[derive(Clone, Copy, Debug)]
pub struct Product {
    /// The type designator (`"RH-20"`).
    pub designator: &'static str,
    /// The marketing names.
    pub names: &'static [&'static str],
    /// Nokia's generation label as its documents print it (`"DCT-4"`, `"DCT4.5"`, `"BB5.0"`): shown, never keyed on.
    /// Copied from the catalog's `identity.label` and held to it by `ngfxe-catalogue`'s `tests/product_catalog.rs`;
    /// `Unknown` where none was read.
    pub label: Fact<&'static str>,
    /// The product whose builds this one **shares** ([`Product::shared_builds`]), for a regional or suffix designator
    /// (RH-52 → RH-51, `NPM-6X` → `NPM-6`; MAME's parent/clone). **Nothing else is inherited**: the regional types
    /// differ in bands and parts. `None` for a standalone product.
    pub parent: Option<&'static Product>,
    /// Other spellings of the designator its images carry; an image spelling one is this product's
    /// ([`Product::answers_to`]).
    pub aliases: &'static [Alias],
    /// The boards, one per PCB revision.
    pub boards: &'static [&'static Board],
    /// The firmware pairings.
    pub pairings: &'static [FirmwarePairing],
    /// The registered builds.
    pub builds: &'static [&'static Build],
    /// Its known sales packages.
    pub variants: &'static [&'static Variant],
    /// The variant whose dies are verified and published (the English/Euro one); a build's id names its die.
    pub reference_variant: Option<&'static Variant>,
    /// The look a phone of it shows first: `package/look` (`modules/ngfxe-assets/skins/<package>/`), or a package's id
    /// for its first look; `None`: the built-in Generic skin.
    pub default_skin: Option<&'static str>,
    /// The radio systems it speaks, as a set: the catalogue runs it when the world serves one of them and names those
    /// served only in part.
    pub radio: Fact<&'static [RadioSystem]>,
    /// What its own software can do that not every phone's can ([`Abilities`]).
    pub abilities: Abilities,
    /// Product-level legality (rules that would otherwise repeat on every board).
    pub legality: &'static [Legality],
}

/// What a phone's own software can do that not every phone's can, the same in every version of it. An app leaves out
/// the actions a phone can never use, and offers those a fact is unknown for. No machine reads them; the network reads
/// the browser's (a phone without one is sent no settings).
///
/// What else an app's offers go by is read where it is recorded: the board's parts (a camera), and the routes by which
/// its builds take content ([`Product::takes_content`]).
#[derive(Clone, Copy, Debug)]
pub struct Abilities {
    /// Multimedia messages: it receives, shows and sends them.
    pub multimedia: Fact<bool>,
    /// Java apps: it installs and runs MIDlet suites.
    pub java: Fact<bool>,
    /// A browser: it opens WAP pages, WML at least, and takes the operator's settings for them over the air. One
    /// without is sent none.
    pub browser: Fact<bool>,
    /// HTML pages: its browser reads them, XHTML's among them. One that reads WML alone opens hardly a site of
    /// today's web as served, so an app starts a new phone of it with pages converted.
    pub html: Fact<bool>,
    /// Files: it has a file system, which a computer lists and reads. One without keeps its contacts, texts and notes
    /// as records of its permanent memory.
    pub files: Fact<bool>,
}

impl Abilities {
    /// Nothing read of them, for the reason `why` (a sketch's, a product's nobody has looked at).
    pub const fn unread(why: &'static str) -> Self {
        Abilities {
            multimedia: Fact::Unknown(why),
            java: Fact::Unknown(why),
            browser: Fact::Unknown(why),
            html: Fact::Unknown(why),
            files: Fact::Unknown(why),
        }
    }
}

/// How many parents [`Product::shared_builds`] follows; the catalogue's tests refuse a longer chain (a twin's parent is
/// a standalone product).
pub const PARENT_DEPTH: usize = 4;

impl Product {
    /// Its name for people: its first marketing name (`Nokia 6220`), else its designator (`RH-20`).
    pub const fn model_name(&self) -> &'static str {
        match self.names {
            [name, ..] => name,
            [] => self.designator,
        }
    }

    /// The build of id `id`.
    pub fn build(&self, id: &str) -> Option<&'static Build> {
        self.builds.iter().copied().find(|b| b.id == id)
    }

    /// Its pairing for `build` (one of [`Product::shared_builds`]): the one whose MCU designator matches the build's (a
    /// twin's names its parent's designator).
    pub fn pairing_of(&self, build: &Build) -> Option<&'static FirmwarePairing> {
        let d = build.mcu_designator()?;
        self.pairings.iter().find(|f| f.designator(ImageRole::Mcu) == Some(d))
    }

    /// [`Product::pairing_of`] with its [`FirmwarePairing::package`]; `None` if either is missing.
    pub fn package_of(&self, build: &Build) -> Option<(&'static FirmwarePairing, &'static PackageRule)> {
        let f = self.pairing_of(build)?;
        Some((f, f.package?))
    }

    /// Whether `designator` names this product: its designator, or one of its [`aliases`](Product::aliases).
    pub fn answers_to(&self, designator: &str) -> bool {
        self.designator == designator || self.aliases.iter().any(|a| a.designator == designator)
    }

    /// Every build its images may be: its own [`builds`](Product::builds), then its [`parent`](Product::parent)'s and
    /// theirs, up to [`PARENT_DEPTH`] parents.
    pub fn shared_builds(&self) -> impl Iterator<Item = &'static Build> + '_ {
        let parents = core::iter::successors(self.parent, |p| p.parent).take(PARENT_DEPTH);
        self.builds
            .iter()
            .copied()
            .chain(parents.flat_map(|p| p.builds.iter().copied()))
    }

    /// Whether a person can put content on it from a computer: a build of its ([`Product::shared_builds`]) takes some
    /// kind by a route (`ContentCaps::routes`).
    pub fn takes_content(&self) -> bool {
        self.shared_builds()
            .filter_map(|b| b.content)
            .any(|c| !c.routes.is_empty())
    }
}

/// How far a family is brought up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FamilyStatus {
    /// Descriptors only: no node crate models it.
    Sketch,
    /// Being brought up: its builds are `Bringup`.
    Bringup,
    /// Supported: its products' verified builds run.
    Supported,
}

/// A family (L0): a grouping for navigation, docs and build features. No behaviour keys on it (the family-feature
/// rule).
#[derive(Clone, Copy, Debug)]
pub struct Family {
    /// Its name, as the build feature spells it (`"upp"`).
    pub name: &'static str,
    /// Its products, sorted by module name (generated by `cargo xtask gen products`).
    pub products: &'static [&'static Product],
    /// How far it is brought up.
    pub status: FamilyStatus,
    /// What its crates model.
    pub capabilities: Capabilities,
    /// Its boards' machine digests, from each product folder's `machine-digests.tsv`. The catalogue reads a board's pin
    /// here (`ngfxe_catalogue::pinned_digest`), and its tests hold every registered board's digest to it; a family with
    /// no registered boards (a test's, the sketches) pins none.
    pub machine_digests: &'static [DigestPins],
}

/// One product folder's `machine-digests.tsv`: a fact record whose evidence says how the digests were taken.
#[derive(Clone, Copy, Debug)]
pub struct DigestPins {
    /// The table: `board<TAB>16 hex digits` lines, `#` comments.
    pub table: &'static str,
    /// How the pins are known.
    pub ev: Ev,
}

impl DigestPins {
    /// Pins as `cargo xtask new-product --pin` records them, with the computation as their evidence (what
    /// `gen products` writes for each folder).
    pub const fn recorded(table: &'static str) -> Self {
        DigestPins {
            table,
            ev: Ev::c(
                "design:architecture: ngfxe_catalogue::machine_digest over the boards' descriptors, recorded by \
                 cargo xtask new-product --pin and held by ngfxe-catalogue's tests/machine_digest.rs [C:run]",
            ),
        }
    }
}

/// **What a family's crates model** (L0): every kind a board may fit that a crate of the family handles, declared as
/// data beside the family's products.
///
/// The catalogue judges a board against **the union over the enabled families** (`ngfxe_catalogue::modelled`), so a
/// kind two families share (the ARM7TDMI of the UPP and MAD lines) is served by either, and no catalogue code names a
/// family's crates or feature. The test [`Capabilities::ev`] names holds each node crate's tables to its family's row.
#[derive(Clone, Copy, Debug)]
pub struct Capabilities {
    /// The SoC lines its node crates build.
    pub socs: &'static [SocKind],
    /// The dies its node crates have a revision row for, by [`SiliconRev`] id. A die of a line in
    /// [`Capabilities::socs`] that is missing here is refused, never built as another die of its line.
    pub silicon: &'static [&'static str],
    /// The cores its core crates run, each with a byte order a crate variant fetches by.
    pub cores: &'static [(CoreKind, Endian)],
    /// The DSP megacells its crates build around a core.
    pub megacells: &'static [MegacellKind],
    /// The DSP core types its core crates run.
    pub dsps: &'static [DspKind],
    /// The DSP slots a stand-in is compiled into, by SoC line and DSP interface: such a slot is offered the stand-in
    /// (`ngfxe_catalogue::dsp::offered`) where the node crate knows the build's program.
    pub stand_ins: &'static [(SocKind, DspInterface)],
    /// The companion lineages its PMIC models cover.
    pub companions: &'static [CompanionLineage],
    /// The part models its node crates provide, by key (companion register models, panels, camera accelerators, RF
    /// dies).
    pub models: &'static [ModelKey],
    /// The bands its radio models tune.
    pub bands: &'static [Band],
    /// The lay procedures its factory steps run (a [`PackageRule`]'s).
    pub procedures: &'static [ProcedureId],
    /// The most nodes a machine of it holds.
    pub max_nodes: u8,
    /// The test that holds each node crate's tables to this row.
    pub ev: Ev,
}

impl Capabilities {
    /// A family no crate models (a sketch).
    pub const NONE: Capabilities = Capabilities {
        socs: &[],
        silicon: &[],
        cores: &[],
        megacells: &[],
        dsps: &[],
        stand_ins: &[],
        companions: &[],
        models: &[],
        bands: &[],
        procedures: &[],
        max_nodes: 0,
        ev: Ev::c("design:architecture: a family no crate models answers for nothing"),
    };
}

#[cfg(test)]
mod tests {
    use super::{Abilities, Product};
    use crate::fact::Fact;

    const fn product(names: &'static [&'static str]) -> Product {
        Product {
            designator: "TP-1",
            names,
            label: Fact::Unknown("a test product"),
            parent: None,
            aliases: &[],
            boards: &[],
            pairings: &[],
            builds: &[],
            variants: &[],
            reference_variant: None,
            default_skin: None,
            radio: Fact::Unknown("a test product"),
            abilities: Abilities::unread("a test product"),
            legality: &[],
        }
    }

    /// A product for people: its first marketing name, else its designator.
    #[test]
    fn a_product_is_named_by_its_first_name_else_its_designator() {
        assert_eq!(product(&["Test 1", "Test 1i"]).model_name(), "Test 1");
        assert_eq!(product(&[]).model_name(), "TP-1");
    }
}
