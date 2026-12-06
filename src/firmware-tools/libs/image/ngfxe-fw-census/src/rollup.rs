// SPDX-License-Identifier: MPL-2.0

//! The census rolled up per product type: its packages, its builds, their image digests, their DSP programs and the
//! silicon evidence they carry. `ngfxe-fw census --summary` prints it, the export for the catalog holds it and `cargo
//! xtask gen census` writes it into `ngfxe_fw_kb::census`.
//!
//! Which product a package belongs to, in order:
//!
//! - the product types its own product-type files name (\[C:fw\]: `RH_28.ini` makes a package the 6230b's, whatever
//!   image it carries), then those a BB5 Care package's packing lists name (\[C:fw\]: `TypeDesignator`); without
//!   either, the designators its software images name, and without software (a language or a variant update) those its
//!   other images' identities name;
//! - for a package that was not opened (listed from its archive's directory, or a CDMA package whose members are
//!   enciphered), the designators its own name spells (`[D]`: [`PackageAttribution::basis`] says `name`);
//! - a package that names no type (language packs, content, loaders, the packages that did not open, a package whose
//!   name spells a model number and no designator) is counted apart under the designators its shelf is named for (`6600
//!   NHL-10.zip`): where the library keeps it, not what it says of itself (`[D]`, [`ProductRow::shelf_packages`]). A
//!   build only such packages carry (an image left encrypted names nothing) is listed under the shelf's product too;
//! - last, a model number (`[D]`: the basis `model`): a package that no designator names, neither its own nor its
//!   shelf's, belongs to the product types the tools' product table lists its name's model under
//!   (`BPT_A100V0400_6385_E1.NFP.exe`: the 6385's two types). A designator names a type and a model a product line,
//!   which the table may list under several types, so a model never overrules a shelf that names one. The table is read
//!   whole, every generation's rows: a model number does not say its generation, and a library keeps packages of other
//!   generations' product types (of the packages the DCT-3 collection attributes by model, three in four are of `dct4`
//!   product types and the rest of `dct3` ones). What neither a designator nor a model names stays in
//!   [`Rollup::unattributed`].
//!
//! A software image (an MCU image or a WD2 core) belongs to every product whose package carries it, and to every
//! designator its identity names. So a shared build is counted under each product it serves (the 6230's image under
//! `RH-12` and `RH-28`), and the count of distinct builds over the library is [`Rollup::builds`]'s length, not the sum
//! of the rows.
//!
//! A build is a distinct plaintext (two containers with one plaintext are one build released twice); an image that did
//! not decrypt counts by its container. A BB5 core is plaintext as its file holds it: its build is the file. A DCT-3
//! MCU image's build is the image its flash file assembles.
//!
//! Depth ([`ProductRow::depth`]): `full` when a package of the product was walked as part of its library, `sampled`
//! when the packages walked are a sample staged out of a larger library, `listed` when its packages are known by their
//! archives' directories alone. A listed package and a walked one are the same file when their names and sizes agree
//! ([`ProductRow::listed_scanned`]).
//!
//! A WD2 core's version is its own ROM's version file's (`sw.txt`), where the core carries one \[C:fw\]. A core that
//! carries none takes the version, the date and the designators its packages' variants state (their extension ROMs'
//! `sw.txt`) by a vote, because a package may carry older cores beside its own: each package gives its variants'
//! version twelve votes shared among the cores it carries, and the version with the most votes is the core's. Such a
//! version is `[D]` ([`Build::version_from_variants`]); a core whose packages' variants state none either has no
//! version.
//!
//! The silicon set ([`SiliconSet`]) is what an image tells of its hardware, reduced to what identifies a hardware
//! arrangement: the ASIC ids its container accepts, the core class and architecture level its code implies (`[D]`), the
//! control-register values it loads, its hardware block address table (the linker's empty regions in the device space:
//! `probe::regions::device_rows`), its RAM marks (a DCT-4 table's) or its RAM as its MMU table or boot map sizes it,
//! the flash parts it lists and its DSP PLL pair. Two builds with one set were built for one hardware arrangement, as
//! far as an image can say.
//!
//! Submodules (this file keeps the shared types and the tests' helpers; [`rollup`] and [`products_tsv`] are
//! re-exported):
//!
//! | Part | What |
//! |---|---|
//! | `silicon` | what an image tells of its hardware, read from its record; the block table's digest |
//! | `roll` | the roll-up: the cores' versions, the builds by plaintext, each package attributed, the rows gathered |
//! | `row` | the row of one product type, with the ranges it widens |
//! | `tsv` | the export for the catalog, one row per product type |
//! | [`cells`] | what the BB5 and DCT-3 records add to a product's row: the two generations' cells, and their columns of the export |
//! | `tests` | the roll-up's tests |

pub mod cells;
mod roll;
mod row;
mod silicon;
mod tsv;

pub use roll::rollup;
pub use tsv::products_tsv;

use cells::GenerationCells;
use row::product_row;

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_digest::sha256_hex;
use ngfxe_fw_kb::census::{Plain, Slot};

use crate::jsonl::read_all;
use crate::probe::{arch, cp15, regions};
use crate::push_unique;
use crate::record::{Depth, ImageKind, ImageRecord, PackageRecord, Platform, Silicon};

/// Every record of a census.
#[derive(Clone, Debug, Default)]
pub struct Library {
    /// The image records by key.
    pub images: BTreeMap<String, ImageRecord>,
    /// The package records, in file order.
    pub packages: Vec<PackageRecord>,
}

impl Library {
    /// The library of an image file's and a package file's text.
    ///
    /// # Errors
    /// The first line that is not a record, with the file it is in.
    pub fn read(images: &str, packages: &str) -> Result<Library, String> {
        let images: Vec<ImageRecord> = read_all(images).map_err(|e| format!("images: {e}"))?;
        let packages: Vec<PackageRecord> = read_all(packages).map_err(|e| format!("packages: {e}"))?;
        Ok(Library {
            images: images.into_iter().map(|r| (r.key.clone(), r)).collect(),
            packages,
        })
    }
}

/// What an image tells of its hardware.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SiliconSet {
    /// The image's platform.
    pub platform: Platform,
    /// The ASIC ids the container accepts, sorted.
    pub asic_ids: Vec<String>,
    /// The core class (`cp15::core_class`), `[D]`.
    pub core: String,
    /// The architecture level (`arch::level`), `[D]`.
    pub arch: String,
    /// The control-register values loaded.
    pub control_values: Vec<u32>,
    /// The part numbers the main id register is tested against.
    pub midr_parts: Vec<u32>,
    /// The hardware block address table: the linker's empty regions in the device space, in table order.
    pub blocks: Vec<u32>,
    /// The RAM marks of a DCT-4 image's table: where its RAM areas end (`probe::regions::ram_marks`).
    pub ram_marks: Vec<u32>,
    /// RAM sizes in bytes: TIKU's SDRAM as its MMU table maps it, WD2's as each boot map's RAM row sizes it.
    pub ram: Vec<u64>,
    /// The flash parts listed.
    pub flash: Vec<[u16; 2]>,
    /// The DSP PLL pair.
    pub pll: Option<[u8; 2]>,
    /// A BB5 file's application engine: its algorithm token (it names the processor) and the hardware ids it
    /// accepts.
    pub ape: Vec<String>,
    /// The devices a BB5 file writes (`CMT:NOR`, `APE:NAND`).
    pub devices: Vec<String>,
    /// The SoC and companion-chip names a BB5 file spells.
    pub soc_names: Vec<String>,
}

/// The Thumb call pairs below which a DCT-3 image is not taken as ARM code: the generation's MCU images hold
/// twenty thousand and more, an image of another processor a few hundred by chance.
pub const NOT_ARM_BELOW: u32 = 4096;

/// One DSP program of a build.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProgramRef {
    /// The slot (its order is its word's: `adsp`, `cdsp`, `dsp`).
    pub slot: Slot,
    /// The `CodeId`.
    pub code_id: String,
    /// The program's length.
    pub len: u32,
}

/// One build: a distinct plaintext of the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    /// The build's key: its plaintext's SHA-256, or its container's when it did not decrypt.
    pub key: String,
    /// The containers that carry it (image record keys), sorted.
    pub images: Vec<String>,
    /// What it is.
    pub kind: ImageKind,
    /// Its platform.
    pub platform: Platform,
    /// Its version, as spelled; empty when the image names none.
    pub version: String,
    /// Its date, as spelled.
    pub date: String,
    /// Whether the version, the date and the designators are its packages' variants' (a WD2 core), not its own.
    pub version_from_variants: bool,
    /// Whether the version is the one its packages' manifests state (a BB5 core that carries no version file of
    /// its own, where every package that carries it states one version and the same).
    pub version_from_package: bool,
    /// How far its packages were read: the deepest of them (full or sampled); `None` when no package carries it.
    pub depth: Option<Depth>,
    /// The designators it names.
    pub designators: Vec<String>,
    /// The designator fields of its identity blocks, as spelled (`RH12_28_-`, `RH-30/31`).
    pub identity_fields: Vec<String>,
    /// The ASIC-id lists its containers accept, each sorted; more than one when a build was released twice with
    /// different lists.
    pub asic_lists: Vec<Vec<String>>,
    /// The model names it spells, each with its designator.
    pub models: Vec<[String; 2]>,
    /// How its plaintext was reached, as its first image's record states it; `None` for an image whose record states
    /// none.
    pub decrypt: Option<Plain>,
    /// Its DSP programs.
    pub programs: Vec<ProgramRef>,
    /// Its silicon set.
    pub silicon: Option<SiliconSet>,
}

/// A version's sort key: its numbers, then its spelling.
fn version_key(v: &str) -> (Vec<u32>, String) {
    let mut nums = Vec::new();
    let mut cur: Option<u32> = None;
    for c in v.chars() {
        match c.to_digit(10) {
            Some(d) => cur = Some(cur.unwrap_or(0).saturating_mul(10).saturating_add(d)),
            None => {
                if let Some(n) = cur.take() {
                    nums.push(n);
                }
            }
        }
    }
    if let Some(n) = cur {
        nums.push(n);
    }
    (nums, v.to_owned())
}

/// A date's sort key (`DD-MM-YY`, `DD.MM.YY`, `DD-MM-YYYY`, `DD-Mon-YY`): year, month, day; zeros when it does not
/// read.
fn date_key(d: &str) -> (u32, u32, u32) {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let p: Vec<u32> = d
        .split(['-', '.'])
        .filter_map(|x| {
            x.parse().ok().or_else(|| {
                MONTHS
                    .iter()
                    .position(|m| *m == x)
                    .and_then(|i| u32::try_from(i.saturating_add(1)).ok())
            })
        })
        .collect();
    match p.as_slice() {
        [day, month, year] => {
            let y = if *year < 70 {
                year.saturating_add(2000)
            } else if *year < 100 {
                year.saturating_add(1900)
            } else {
                *year
            };
            (y, *month, *day)
        }
        _ => (0, 0, 0),
    }
}

/// One product type's row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProductRow {
    /// The type designator.
    pub designator: String,
    /// The model names its builds spell beside it.
    pub models: Vec<String>,
    /// The image platforms of its builds.
    pub platforms: Vec<String>,
    /// Its packages by outcome (`"ok"`, `"partial"`, `"empty"`, `"locked"`, `"failed"`).
    pub packages: BTreeMap<String, u32>,
    /// The package keys, sorted.
    pub package_keys: Vec<String>,
    /// The packages that name no product themselves and lie on a shelf named for this one, by outcome (`[D]`).
    pub shelf_packages: BTreeMap<String, u32>,
    /// The distinct images its packages carry, by kind.
    pub image_kinds: BTreeMap<String, u32>,
    /// Indices into [`Rollup::builds`], by date then version.
    pub builds: Vec<usize>,
    /// The distinct versions, in that order.
    pub versions: Vec<String>,
    /// The builds by decryption outcome.
    pub decrypt: BTreeMap<String, u32>,
    /// The distinct silicon sets of its builds, each an index into [`Rollup::silicon`], in first-seen order.
    pub silicon: Vec<usize>,
    /// The distinct DSP programs per slot: indices into [`Rollup::programs`], in first-seen order.
    pub programs: BTreeMap<String, Vec<usize>>,
    /// The MCU↔DSP interfaces its builds name.
    pub dsp_interfaces: Vec<String>,
    /// The DSP heads' signatures (`count/first/padding`), distinct.
    pub dsp_heads: Vec<String>,
    /// The self-tests of its builds: the union of the names.
    pub selftests: Vec<String>,
    /// The fewest and the most self-tests a build lists.
    pub selftest_counts: Option<(u32, u32)>,
    /// The fewest and the most OS tasks a build names.
    pub task_counts: Option<(u32, u32)>,
    /// The fewest and the most hardware drivers a build names.
    pub driver_counts: Option<(u32, u32)>,
    /// The parts by kind: the union over its builds.
    pub parts: BTreeMap<String, Vec<String>>,
    /// The makers named.
    pub makers: Vec<String>,
    /// MIDP versions.
    pub midp: Vec<String>,
    /// CLDC versions.
    pub cldc: Vec<String>,
    /// Platform tokens.
    pub ua: Vec<String>,
    /// The versions the identity blocks of its WD2 cores' first 4 MiB state (`Software::core_block`), in build order.
    pub core_blocks: Vec<String>,
    /// A Symbian ROM's device drivers: the union over its builds.
    pub rom_drivers: Vec<String>,
    /// The separate DSP-file templates its packages' manifests carry.
    pub adsp_files: Vec<String>,
    /// The product codes its packages list (the most in one package).
    pub product_codes: u32,
    /// The generations its builds and images are of (`dct4`, `bb5`, `dct3`), sorted; from its packages' own form
    /// where no image was read (`[D]`: [`ProductRow::generation_derived`]).
    pub generations: Vec<String>,
    /// Whether the generation is its packages' form's (a CDMA package: `dct4`), not an image's.
    pub generation_derived: bool,
    /// How far it was read: the deepest of its packages and builds; `None` when nothing of it was.
    pub depth: Option<Depth>,
    /// Its packages that were listed and not opened.
    pub listed: u32,
    /// Those among them that a walked package matches by name and size.
    pub listed_scanned: u32,
    /// The files of its packages that were walked as a sample.
    pub sampled: Vec<String>,
    /// The versions its listed packages' names spell (`[D]`), by number.
    pub listed_versions: Vec<String>,
    /// The variant words its listed packages' names spell (`[D]`), sorted.
    pub listed_groups: Vec<String>,
    /// What its BB5 and DCT-3 records add.
    pub cells: GenerationCells,
    /// Its packages that are its own by their names alone (`[D]`: the basis `name` or `model`).
    pub by_name: u32,
    /// The shelves its packages lie on, as the library names them (`N95 RM-159_part1`; a loose package's folder):
    /// where the library files the product, and the marketing model its name gives (`[D]`).
    pub shelves: Vec<String>,
}

/// Where a package belongs, in the order of [`Library::packages`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackageAttribution {
    /// The product types it belongs to.
    pub types: Vec<String>,
    /// How they were found, in the order they are asked: `"manifest"` (its product-type files), `"care"` (its packing
    /// lists), `"images"` (its software images' identities), `"identities"` (its other images': a variant's version
    /// file), `"name"` (the designators its own name spells, `[D]`), `"shelf"` (the shelf's name, `[D]`), `"model"`
    /// (the product types of the model number its name carries, where no designator names a type: `[D]`), or empty.
    pub basis: &'static str,
    /// The builds it carries: indices into [`Rollup::builds`], each once.
    pub builds: Vec<usize>,
}

/// The census rolled up.
#[derive(Clone, Debug, Default)]
pub struct Rollup {
    /// Where each package belongs, in the order of [`Library::packages`].
    pub packages: Vec<PackageAttribution>,
    /// Every build of the library, by key.
    pub builds: Vec<Build>,
    /// Every distinct DSP program: `(slot, CodeId, length)`, sorted.
    pub programs: Vec<ProgramRef>,
    /// Every distinct silicon set, sorted.
    pub silicon: Vec<SiliconSet>,
    /// The rows, by designator.
    pub products: Vec<ProductRow>,
    /// The packages that belong to no product type (nothing in them names one, and no shelf does), by outcome.
    pub unattributed: BTreeMap<String, u32>,
}

/// A package's own file name: its member's last segment, or its archive's.
fn file_name(p: &PackageRecord) -> &str {
    let path = if p.locator.member.is_empty() {
        &p.locator.archive
    } else {
        &p.locator.member
    };
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The product types the tools' product table lists the model `model` under (`6385` → `NHP-2AX`, `NHP-2FX`): the rows
/// whose names carry it as a whole name, ASCII case ignored; where none does, the rows that carry its four digits with
/// any letters after (`8280I` → the `8280`'s row, `2115` → the `2115i`'s): the same number with another variant letter
/// is the same product line, as far as a name can say. Every generation's rows are read: a model number does not say
/// its generation.
fn types_of_model(model: &str) -> Vec<String> {
    let names = |p: &'static ngfxe_fw_kb::products::KbProduct| p.names.iter().copied();
    let rows = || ngfxe_fw_kb::products::PRODUCTS.iter();
    let exact: Vec<String> = rows()
        .filter(|p| names(p).any(|n| n.eq_ignore_ascii_case(model)))
        .map(|p| p.designator.to_owned())
        .collect();
    let digits = model.get(..4).filter(|d| d.bytes().all(|c| c.is_ascii_digit()));
    match digits {
        Some(d) if exact.is_empty() => rows()
            .filter(|p| {
                names(p).any(|n| {
                    n.strip_prefix(d)
                        .is_some_and(|rest| rest.len() <= 2 && rest.bytes().all(|c| c.is_ascii_alphabetic()))
                })
            })
            .map(|p| p.designator.to_owned())
            .collect(),
        _ => exact,
    }
}

/// The model strings a Symbian image's `model.txt` carries in place of a model on 14 BB5 product types (the 5800, 5530,
/// E75, C5-00 and their kin): the platform's defaults, not a product's name. `[D]` from the census's run: each spelled
/// by several unrelated products, none a model of the record.
const PLACEHOLDER_MODELS: [&str; 3] = ["N00", "NXX", "S60"];

/// A model the roll-up takes from an image: not one of the platform's placeholders.
fn is_model(m: &str) -> bool {
    !PLACEHOLDER_MODELS.contains(&m)
}

/// What a product's row is gathered from: the roll-up's builds, programs and silicon sets, and which builds and
/// packages each designator has.
struct Gathered<'a> {
    lib: &'a Library,
    builds: &'a [Build],
    programs: &'a [ProgramRef],
    silicon: &'a [SiliconSet],
    product_builds: &'a BTreeMap<String, BTreeSet<usize>>,
    product_packages: &'a BTreeMap<String, Vec<&'a PackageRecord>>,
    shelf_packages: &'a BTreeMap<String, BTreeMap<String, u32>>,
    shelf_records: &'a BTreeMap<String, Vec<&'a PackageRecord>>,
    named_packages: &'a BTreeMap<String, u32>,
    /// The files that were walked, by lower-case name and size.
    walked: &'a BTreeSet<(String, u64)>,
}

/// The export's header: one name per column.
pub const TSV_COLUMNS: &[&str] = &[
    "product_type",
    "models",
    "platform",
    "packages",
    "packages_by_shelf",
    "image_roles",
    "builds",
    "versions",
    "version_first_last",
    "date_first_last",
    "decrypt",
    "asic_ids",
    "asic_id_lists",
    "identity_fields",
    "arm_core",
    "arm_level",
    "control_values",
    "hw_blocks",
    "hw_block_tables",
    "ram_marks",
    "ram",
    "flash_parts",
    "dsp_pll",
    "dsp_interface",
    "dsp_programs",
    "dsp_program_bytes",
    "dsp_code_ids",
    "dsp_heads",
    "selftests",
    "selftest_names",
    "os_tasks",
    "hw_drivers",
    "parts",
    "makers",
    "midp",
    "cldc",
    "platform_tokens",
    "core_identity_blocks",
    "rom_drivers",
    "product_codes",
    "adsp_files",
    "source",
    // Appended, so the columns before them keep their places
    "generation",
    "depth",
    "listed_packages",
    "scanned_of_listed",
    "sampled_from",
    "listed_versions",
    "listed_groups",
    "bb5_asic_ids",
    "bb5_ape",
    "bb5_ape_hw",
    "bb5_devices",
    "bb5_partitions",
    "bb5_security_partitions",
    "bb5_os_images",
    "bb5_loaders",
    "bb5_load_map",
    "soc_names",
    "bb5_flash_algorithms",
    "care_versions",
    "care_groups",
    "dct3_flash_extents",
    "dct3_version_block",
    "dct3_ppm_bases",
    "dct3_ppm_letters",
    "dct3_markets",
    "dct3_erase_limits",
    "packages_by_name",
    "shelves",
];

/// A count map as one cell: `key:count` pairs, space-separated, in key order.
pub(crate) fn counts(m: &BTreeMap<String, u32>) -> String {
    m.iter().map(|(k, n)| format!("{k}:{n}")).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests;
