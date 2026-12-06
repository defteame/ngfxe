// SPDX-License-Identifier: MPL-2.0

//! The census records: one [`ImageRecord`] per distinct image (keyed by the SHA-256 of the file as the package holds
//! it) and one [`PackageRecord`] per package (keyed by the SHA-256 of the package file).
//!
//! Every field is a fact of the kinds the crate's documentation lists: an address, a size, a count, a digest, a
//! register-block base, an id, or a short identifier as the image spells it. Addresses and sizes are numbers; digests
//! are 64 lower-case hexadecimal digits; a 16-bit id is four upper-case hexadecimal digits (`"1052"`), as the
//! container's token lists it. Absent parts are left out of the line, so a language pack's record is a few fields and
//! an MCU image's is the whole census.
//!
//! A new optional field is additive (the schema keeps its number); a changed meaning or a removed field moves it.

use std::collections::BTreeMap;

use ngfxe_fw_kb::census::{Plain, Slot};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The schema of an [`ImageRecord`] line.
pub const IMAGE_SCHEMA: &str = "ngfxe.fw.census.image/1";
/// The schema of a [`PackageRecord`] line.
pub const PACKAGE_SCHEMA: &str = "ngfxe.fw.census.package/1";

/// What an image is to the census.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImageKind {
    /// An MCU image: the DCT-4 line's (the UPP dies) or TIKU's, the DSP program(s) inside it; a DCT-3 MCU image.
    Mcu,
    /// A UPP_WD2 core: the boot code, the cellular software's window (the DSP program inside it) and the Symbian ROM.
    /// A BB5 core: the file that carries the cellular engine's software partition (`MCUSW`) or an OS core (`SOS*CORE`,
    /// `SOS+CORE`); on a two-engine product one file may carry both.
    Core,
    /// A UPP_WD2 variant file: the core's first block rewritten and an extension ROM (languages, operator content).
    /// A BB5 variant file: an extension file system (ROFx) written over the core's.
    Variant,
    /// A language pack (PPM).
    Ppm,
    /// A content image.
    Content,
    /// Permanent-memory pages.
    Pmm,
    /// A mass-memory image (a pack laid into NAND or a card).
    MassMemory,
    /// An application processor's disk partitions.
    ApeDisk,
    /// Bluetooth chip firmware only.
    Bluetooth,
    /// A flashing loader or an erase algorithm.
    Loader,
    /// A BB5 file of no other kind here (a file with a security partition alone, an empty one).
    Bb5,
    /// A BB5 file-system image flashed beside the core: a ROFS (`SOS+ROFS2`, `SOS+ROFS3`: languages, customisation).
    Rofs,
    /// A BB5 user-area image: the FAT image a user data area is laid from.
    UserArea,
    /// A file a package's manifest names as a separate DSP's image (`AdspFile`): not a flash container; recorded by
    /// its name, length and digest.
    AuxDsp,
    /// A container that only erases.
    EraseOnly,
    /// A data file whose content the container's reader does not name.
    DataFile,
    /// A flash file of another generation or an unreadable one.
    Other,
}

impl ImageKind {
    /// Its name as the record spells it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            ImageKind::Mcu => "mcu",
            ImageKind::Core => "core",
            ImageKind::Variant => "variant",
            ImageKind::Ppm => "ppm",
            ImageKind::Content => "content",
            ImageKind::Pmm => "pmm",
            ImageKind::MassMemory => "mass-memory",
            ImageKind::ApeDisk => "ape-disk",
            ImageKind::Bluetooth => "bluetooth",
            ImageKind::Loader => "loader",
            ImageKind::Bb5 => "bb5",
            ImageKind::Rofs => "rofs",
            ImageKind::UserArea => "user-area",
            ImageKind::AuxDsp => "aux-dsp",
            ImageKind::EraseOnly => "erase-only",
            ImageKind::DataFile => "data-file",
            ImageKind::Other => "other",
        }
    }

    /// Whether the image carries the phone's software (the kinds the per-product roll-up counts as builds).
    #[must_use]
    pub const fn is_software(self) -> bool {
        matches!(self, ImageKind::Mcu | ImageKind::Core)
    }
}

/// The image platform a container's tokens name (`C2`), by family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    /// The DCT-4 line: a UPP die's MCU image (big-endian, linked at `0x01000000`).
    Dct4,
    /// TIKU (little-endian, linked at 0).
    Tiku,
    /// UPP_WD2 (little-endian, linked at 0, Symbian above the cellular software's window).
    Wd2,
    /// BB5.
    Bb5,
    /// DCT-3: a FIASCO flash file or a raw image, big-endian, flash at `0x00200000`.
    Dct3,
    /// No token names it, or one the census does not know.
    Unknown,
}

impl Platform {
    /// Its name as the record spells it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Platform::Dct4 => "dct4",
            Platform::Tiku => "tiku",
            Platform::Wd2 => "wd2",
            Platform::Bb5 => "bb5",
            Platform::Dct3 => "dct3",
            Platform::Unknown => "unknown",
        }
    }

    /// The tools' image platform (`ngfxe_fw_core::ImagePlatform`); `None` for [`Platform::Unknown`].
    #[must_use]
    pub const fn image_platform(self) -> Option<ngfxe_fw_core::ImagePlatform> {
        use ngfxe_fw_core::ImagePlatform as P;
        match self {
            Platform::Dct4 => Some(P::Dct4),
            Platform::Tiku => Some(P::Dct4Tiku),
            Platform::Wd2 => Some(P::Dct4Wd2),
            Platform::Bb5 => Some(P::Bb5),
            Platform::Dct3 => Some(P::Dct3),
            Platform::Unknown => None,
        }
    }

    /// The generation a product of this image platform is filed under in the product catalog
    /// (`src/product-catalog/data/`), as the record spells it: the slug of its `ngfxe_fw_core::Generation`
    /// (`ImagePlatform::generation`; `"dct4"` for the UPP dies, TIKU and WD2 alike, `"bb5"`, `"dct3"`), empty for
    /// [`Platform::Unknown`].
    #[must_use]
    pub const fn generation(self) -> &'static str {
        match self.image_platform() {
            Some(p) => match p.generation() {
                Some(g) => g.slug(),
                None => "",
            },
            None => "",
        }
    }
}

/// One address space of a container.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpaceFacts {
    /// The space (`"Cpu"`, `"MassMemory(1)"`, `"Bt(0)"`), as the container's reader names it.
    pub id: String,
    /// Its base address.
    pub base: u64,
    /// Its extent: the highest written byte, less the base, plus one.
    pub len: u64,
    /// The bytes its records carry.
    pub data: u64,
    /// Its data runs.
    pub runs: u32,
}

/// What a flash container says of itself (its header's tokens and its records): `[C:fw]`, read without decrypting.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContainerFacts {
    /// The format (`"phoenix.a2"`).
    pub format: String,
    /// The role its reader gives it (`"McuDct4"`, `"PpmLe"`).
    pub role: String,
    /// The platform token `C2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c2: Option<String>,
    /// The algorithm tokens `C3`, in container order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub c3: Vec<String>,
    /// The ASIC ids the container accepts (`D4`), four hexadecimal digits each, in container order: the dies the
    /// flashing tool will write this image to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asic_ids: Vec<String>,
    /// Its records by type (two hexadecimal digits → count).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub records: BTreeMap<String, u32>,
    /// Its address spaces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spaces: Vec<SpaceFacts>,
    /// The areas it erases, inclusive `[first, last]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub erase: Vec<[u64; 2]>,
}

/// One step of the verification ladder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LadderStep {
    /// The check (`"McuChecksum"`, `"WindowSum"`, `"EntryArm"`).
    pub check: String,
    /// Its verdict (`"Pass"`, `"Fail"`, `"NotApplicable"`, `"Unverifiable"`).
    pub verdict: String,
}

/// How the image's plaintext was reached (the mechanics are the crypt crate's and are not recorded).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecryptFacts {
    /// The cipher profile the container's tokens select (`"dct4crypt"`, `"tiku.mcu"`, `"tiku.wd2-isa"`).
    pub profile: String,
    /// The kb's word for it: `"supported"` (a stored checksum closes), `"partial"` (decrypted, nothing stored to hold
    /// it to), `"plaintext"` (the container holds the image in the clear) or `"failed"`.
    #[serde(serialize_with = "write_word", deserialize_with = "read_word")]
    pub outcome: Plain,
    /// The ladder's checks and verdicts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ladder: Vec<LadderStep>,
    /// Why not, when it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The plaintext of a software image: what its decryption gives (an image the container holds in the clear: its bytes).
/// A WD2 core's is the part its cipher covers (the boot code and the window); the probes read that core whole, the
/// plaintext laid over the container's bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlainFacts {
    /// The flash address of its first byte.
    pub base: u32,
    /// Its length.
    pub len: u64,
    /// Its SHA-256: equal for two containers that carry one build (a same-version re-release).
    pub sha256: String,
}

/// Which firmware the image is, as the image says it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    /// Where it was read: `"identity-block"` (the `V <version>` block of an MCU image or of the cellular software),
    /// `"sw.txt"` (a Symbian ROM's version file).
    pub source: String,
    /// The version, as spelled (`"05.50"`, `"a4.08"`, `"7.0642.0"`).
    pub version: String,
    /// The build date, as spelled (`"11-07-05"`).
    pub date: String,
    /// The type designator field, as spelled (`"RH-12"`, `"RH-30/31"`).
    pub product: String,
    /// Every type designator the image names, normalised (`"RH-30"`, `"RH-31"`): the identity field's, and those of
    /// the image's product strings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub designators: Vec<String>,
    /// The model names the image's product strings spell, each with the designator beside it:
    /// `["Nokia 6230", "RH-12"]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<[String; 2]>,
}

/// The image's own header: layout facts only.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeaderFacts {
    /// The entry the header names (the DCT-4 branch's target; TIKU's and WD2's entry word).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<u32>,
    /// The inclusive last byte of the MCU software, when the header names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u32>,
    /// The DCT-4 header's language-pack window base.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ppm_base: Option<u32>,
    /// The enciphered window `[start, end)` a TIKU or WD2 header names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<[u32; 2]>,
    /// Whether the reset vector is zero (an on-chip boot stage enters the image; TIKU).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_zero: Option<bool>,
    /// The eight exception handler addresses of a little-endian image's vector table (reset first).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handlers: Vec<u32>,
}

/// The linker's region table: every execution region the image was linked with (where initialised data is copied, and
/// the empty regions at fixed addresses, which are the RAM areas, the flash windows and the hardware blocks).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionTable {
    /// The image offset of the run of empty regions.
    pub at: u32,
    /// The initialised regions before the run: `[execution address, bytes copied]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub init: Vec<[u32; 2]>,
    /// The empty regions' execution addresses, in table order.
    pub empty: Vec<u32>,
}

/// One row of an MMU section table: megabytes mapped one to one with a section descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MmuRow {
    /// The first megabyte.
    pub start_mb: u16,
    /// One past the last megabyte.
    pub end_mb: u16,
    /// The section descriptor's low 16 bits (type, B, C, domain, AP).
    pub desc: u16,
}

/// A boot memory map: the physical regions the boot code maps.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BootMap {
    /// The image offset of its first row.
    pub at: u32,
    /// The rows: `[physical base, size, attributes]`.
    pub rows: Vec<[u32; 3]>,
}

/// One coprocessor-15 operation and how often the code holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cp15Op {
    /// `true` for `MRC` (a read), `false` for `MCR`.
    pub read: bool,
    /// `opc1`.
    pub opc1: u8,
    /// `CRn`.
    pub crn: u8,
    /// `CRm`.
    pub crm: u8,
    /// `opc2`.
    pub opc2: u8,
    /// The sites.
    pub n: u32,
}

/// The coprocessor-15 census: which system-control operations the code holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cp15 {
    /// Always-condition `MRC`/`MCR p15` sites.
    pub sites: u32,
    /// The operations, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ops: Vec<Cp15Op>,
    /// The values the code loads into the control register from a literal (the core's should-be-one pattern).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub control_values: Vec<u32>,
    /// Reads of the main id register followed by a test of its part number.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub midr_part_tests: u32,
    /// The part numbers those tests compare against (`0x920`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub midr_parts: Vec<u32>,
}

/// Instruction-form counts that tell the architecture level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchCounts {
    /// Thumb `BL` pairs.
    pub thumb_bl: u32,
    /// Thumb `BLX` pairs (ARMv5T).
    pub thumb_blx: u32,
    /// ARM `BX` (ARMv4T interworking).
    pub arm_bx: u32,
    /// ARM `BLX` register (ARMv5T).
    pub arm_blx: u32,
    /// ARM `CLZ` (ARMv5).
    pub arm_clz: u32,
}

/// The flash parts the image's driver tables list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlashIds {
    /// The tables found.
    pub tables: u32,
    /// The parts: `[JEDEC manufacturer id, device id]`, sorted, each once.
    pub ids: Vec<[u16; 2]>,
    /// The PLL multiplier and divider the rows carry, when the table is of the form that carries one and every row
    /// agrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pll: Option<[u8; 2]>,
}

/// One 256-byte bucket of the static device-address census.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MmioBucket {
    /// The bucket's base address.
    pub base: u32,
    /// The code sites that load an address in it from a literal.
    pub sites: u32,
}

/// The silicon evidence of an image.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Silicon {
    /// The image's header.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<HeaderFacts>,
    /// The linker's region table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regions: Option<RegionTable>,
    /// The MMU section table.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mmu: Vec<MmuRow>,
    /// The boot memory maps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boot_maps: Vec<BootMap>,
    /// The coprocessor-15 census.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cp15: Option<Cp15>,
    /// The architecture-level counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arch: Option<ArchCounts>,
    /// The flash parts listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flash: Option<FlashIds>,
    /// The device addresses the code loads, by 256-byte bucket (two sites or more), sorted by base.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mmio: Vec<MmioBucket>,
}

/// The head of a DSP program: its vector table's signature.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VectorSig {
    /// The bytes between the program's start and the count: none on most images, six on the late Series 30 builds
    /// (three halfwords the classic head does not have).
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub prefix: u8,
    /// The halfword before the first record: the bytes the MCU copies into the DSP's boot window.
    pub count: u16,
    /// The reset record's first byte (the stack configuration).
    pub first: u8,
    /// The reset handler's program address.
    pub reset: u32,
    /// The reset record's last four bytes, hexadecimal (the padding every record repeats).
    pub filler: String,
    /// The distinct handler addresses of the table's records.
    pub targets: u32,
}

/// What walking a DSP program's reset handler found (the DCT-4 line's reader, `ngfxe_fw_mcu::dsp`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DspWalk {
    /// Whether the walk completed.
    pub ok: bool,
    /// The sections the handler copies into RAM.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub sections: u32,
    /// Their bytes.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub section_bytes: u32,
    /// `main`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<u32>,
    /// The vectors whose handlers do something.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub live_vectors: u32,
    /// Why the walk stopped, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One DSP program of an image.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DspProgram {
    /// The slot it runs in, by its agent id, the kb's word: `"dsp"` (the one DSP of a die: a UPP's or UPP_WD2's Lead3,
    /// a RAP's DSP, a MAD's C54x), `"adsp"`, `"cdsp"` (TIKU's two). Never where the program lies or what it is written
    /// in: those are `rule`'s.
    #[serde(serialize_with = "write_word", deserialize_with = "read_word")]
    pub slot: Slot,
    /// Its first flash byte.
    pub at: u32,
    /// Its length.
    pub len: u32,
    /// Its `CodeId`: the SHA-256 of the program as the image holds it.
    pub code_id: String,
    /// How its bounds were found: `"entry"` (the DCT-4 header's entry branch ends it, `[C:fw]`), `"tiku-heads"`
    /// (the two program heads found by their shape, `[D]`), `"tiku-heads-by-place"` (two heads of one shape: the
    /// slots are theirs by place, `[D]`), `"page-gap"` (ended at the gap after its last page, `[D]`), `"partition"`
    /// (a BB5 flash file's DSP partition, whole, `[C:fw]`), `"c54x-density"` (the one run of C54x code a DCT-3 MCU
    /// image carries for upload, found by its density, `[D]`).
    pub rule: String,
    /// Its vector table's signature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vec: Option<VectorSig>,
    /// The reset handler's walk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walk: Option<DspWalk>,
}

impl DspProgram {
    /// Its `CodeId`, typed; `None` when the record's text is not a digest.
    #[must_use]
    pub fn id(&self) -> Option<ngfxe_fw_core::CodeId> {
        ngfxe_fw_core::CodeId::from_hex(&self.code_id)
    }
}

/// The DSP side of an image.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dsp {
    /// The MCU↔DSP interfaces the MCU side names (`"MDI"`, `"MADI"`), from its OS task and driver names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interfaces: Vec<String>,
    /// The programs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub programs: Vec<DspProgram>,
}

/// The short identifiers an image carries: drivers, tasks, self-tests, parts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Names {
    /// The hardware drivers' source names (`hw_lcd_color_lds172.c`), lower case, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hw: Vec<String>,
    /// The OS task names (`CAMERA_TASK`), sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<String>,
    /// The power-up self-tests (`ST_NAND_FLASH_ID_TEST`), sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selftests: Vec<String>,
    /// A Symbian ROM's device drivers and telephony modules (`mmc.pdd`, `lcd.ldd`), lower case, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rom_drivers: Vec<String>,
    /// The makers the image names as whole strings (`SHARP`), sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub makers: Vec<String>,
    /// The recognisable parts by kind (`"display"` → `["lds172"]`), from the drivers' names.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, Vec<String>>,
}

/// A Symbian ROM's listing, summarised.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SymbianFacts {
    /// The ROM's kind (`"rom.eka1"`).
    pub kind: String,
    /// Files listed.
    pub files: u32,
    /// Directories listed.
    pub dirs: u32,
    /// The version files' first lines (`sw.txt` → `"V 7.0642.0"`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub versions: BTreeMap<String, String>,
}

/// The software platform of an image.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Software {
    /// The MIDP versions the image names (`"1.0"`, `"2.0"`), sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub midp: Vec<String>,
    /// The CLDC versions the image names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cldc: Vec<String>,
    /// The platform tokens the image's user-agent strings carry (`"Series60/2.1"`, `"SymbianOS/7.0s"`), and the
    /// platforms a Symbian image's install stubs name (`Series60v3.1.sis` → `"Series60v3.1"`), sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ua: Vec<String>,
    /// The Symbian ROM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbian: Option<SymbianFacts>,
    /// The identity block a WD2 core holds in its first 4 MiB (the boot code and the cellular software), when it holds
    /// one. The phone's version is the record's identity (its `sw.txt`); this block states a label of its own on some
    /// cores (`RD7.8`) and the phone's version again on others, and what it versions is not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_block: Option<Identity>,
}

/// One device of a BB5 file: an engine's flash, as the file's blocks address it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bb5Device {
    /// The engine: `"CMT"` (the cellular engine) or `"APE"` (the application engine), as the block headers' ASIC
    /// byte says.
    pub asic: String,
    /// The device type: `"NOR"`, `"NAND"`, `"MuxOneNAND"`, `"MMC"`.
    pub device: String,
    /// The device's index.
    pub index: u8,
    /// The lowest address the file writes.
    pub base: u64,
    /// The extent it writes: the highest written byte, less the base, plus one.
    pub len: u64,
    /// The bytes its data blocks carry.
    pub data: u64,
    /// Its data blocks.
    pub blocks: u32,
}

/// One partition of a BB5 file, by name and size. A security partition (keys, certificates, the per-handset areas)
/// is named and nothing else of it is recorded ([`bb5_security_partition`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bb5Partition {
    /// The name, as the file spells it (`MCUSW`, `SOS*CORE`).
    pub name: String,
    /// The engine it lies on (`"CMT"`, `"APE"`); empty for a table entry whose device the file does not say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub asic: String,
    /// Whether it is a security partition: then the name is all that is recorded.
    #[serde(default, skip_serializing_if = "is_false")]
    pub security: bool,
    /// Its address in its device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
    /// Its size as the table of contents states it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// The bytes the file writes inside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<u64>,
    /// `"deflated"` for a partition compressed in place; left out for a plain one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stored: String,
    /// The bytes a compressed partition inflates to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inflated: Option<u64>,
    /// What it holds, where the reader names it: `"rom.eka1"`, `"rom.eka2"`, `"rofs"`, `"rofx"`, `"fat"`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub holds: String,
    /// Whether it is listed by the table of contents only (the file writes nothing of it).
    #[serde(default, skip_serializing_if = "is_false")]
    pub toc_only: bool,
}

/// An OS image or a file system a BB5 file writes outside every partition (a variant's ROFx, a user area's FAT).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bb5Loose {
    /// The engine it lies on.
    pub asic: String,
    /// Its address in its device.
    pub at: u64,
    /// Its length.
    pub len: u64,
    /// Its kind (`"rofs"`, `"rofx"`, `"fat"`, `"rom.eka2"`).
    pub holds: String,
}

/// One row of a loader's memory layout table: a named area and where it is loaded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoadRow {
    /// The area's name (`SOS+CORE`, `HEAP_START`).
    pub name: String,
    /// Its address; left out for a security partition's row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u32>,
    /// The word after the address (attributes or a size); left out for a security partition's row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word: Option<u32>,
}

/// What the probes read in one plain code partition of a BB5 file (a loader, the update application).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bb5Code {
    /// The partition.
    pub name: String,
    /// The engine it runs on.
    pub asic: String,
    /// Its length.
    pub len: u64,
    /// Its SHA-256.
    pub sha256: String,
    /// The coprocessor-15 census of its code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cp15: Option<Cp15>,
    /// Its instruction-form counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arch: Option<ArchCounts>,
    /// Its memory layout table, where it carries one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub load_map: Vec<LoadRow>,
    /// The SoC and companion-chip names it spells ([`crate::probe::socnames`]), sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub soc_names: Vec<String>,
}

/// A BB5 flash file as an inventory: its tokens' platform facts, its devices, its partitions by name and size, the OS
/// images it holds. A security partition is named and no more ([`bb5_security_partition`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bb5Facts {
    /// The build time the file's token states (`E6`), Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built: Option<u32>,
    /// The ASIC ids the file accepts (`D4`): each entry's eight bytes as 16 upper-case hexadecimal digits, in file
    /// order (the tail of the cellular engine's system ASIC id the flashing tool compares).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asic_ids: Vec<String>,
    /// The application engine's phone type (`E7`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ape_type: Option<String>,
    /// The application engine's algorithm (`E8`): it names the processor and the NAND layer
    /// (`OMAP1710 UNISTORE-II-1.2.1  ALG`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ape_algorithm: Option<String>,
    /// The application engine's hardware ids the file accepts (`E1`), each entry as upper-case hexadecimal.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ape_hw: Vec<String>,
    /// The image builder's lines (`F4`), each once: a tool and its version (`Elf2flash 07.10.000`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// The devices the file writes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<Bb5Device>,
    /// The areas it erases per device: `[asic, device, first, last]` with the engine and device as their bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub erase: Vec<[u64; 4]>,
    /// Where the table of contents is, when the file carries one: `[address, entries]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toc: Option<[u64; 2]>,
    /// The engine the table of contents lies on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub toc_asic: String,
    /// The partitions: those the file writes, then those only its table of contents lists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partitions: Vec<Bb5Partition>,
    /// The OS images and file systems outside every partition.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loose: Vec<Bb5Loose>,
    /// The embedded flashing loader's name and length (`F3`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<(String, u64)>,
    /// The embedded flash algorithm's name and length (`FA`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub algorithm: Option<(String, u64)>,
    /// What the probes read in the plain code partitions beside the cellular software (the loaders).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<Bb5Code>,
    /// The SoC and companion-chip names the file's plain parts and its partition names spell, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub soc_names: Vec<String>,
    /// The role its package's packing list gives it (`Mcu`, `Ppm`, `Content`), when one names the file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub listed_as: String,
}

/// The partitions of a BB5 flash that hold keys, certificates or per-handset data: named by the census, never read and
/// never described (the catalog's hard rule).
pub const BB5_SECURITY_PARTITIONS: &[&str] = &[
    "KEYS",
    "PRIMAPP",
    "PRIMAAPP",
    "PASUBTOC",
    "PAPUBKEYS",
    "NPC",
    "CCC",
    "HWC",
    "R&D",
    "VARIANT",
    "SIMLOCK",
    "PARTNERC",
    "MIDC",
    "WMDRM",
];

/// Whether the BB5 partition `name` is a security partition: one of [`BB5_SECURITY_PARTITIONS`], or a name that says so
/// itself (a protected-application entry, `PA…` with `KEY` or `TOC`, `PA_…`; the primary application under any
/// spelling, `PRIMA…`; anything of keys, certificates, locks or signatures). The rule errs to the side of naming too
/// many: a partition taken for one loses its address and size in the records, nothing else.
#[must_use]
pub fn bb5_security_partition(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    BB5_SECURITY_PARTITIONS.contains(&up.as_str())
        || up.starts_with("PA_")
        || up.starts_with("PRIMA")
        || ["KEY", "CERT", "LOCK", "SIGN", "SECURE", "SECURITY", "IMEI"]
            .iter()
            .any(|w| up.contains(w))
}

/// A run of C54x code found in a DCT-3 MCU image by its opcode density ([`crate::probe::c54x`], `[D]`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct C54xRegion {
    /// Its first flash address.
    pub at: u32,
    /// Its length (whole windows of the scan).
    pub len: u32,
    /// The opcode words that matched: `[NOP, RET, B, CALL, RETE]`.
    pub hits: [u32; 5],
    /// The SHA-256 of the region's bytes as the image holds them.
    pub code_id: String,
}

/// A DCT-3 language pack's header.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dct3Ppm {
    /// The pack's letter (`A`, `B`, …).
    pub letter: String,
    /// The flash address the pack is written at.
    pub base: u32,
}

/// A DCT-3 flash file's layout, and what its image holds beside the MCU's code.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dct3Facts {
    /// `"fiasco"` for a flash file of address blocks, `"raw"` for a flat image.
    pub form: String,
    /// The flash address of image offset 0 (`0x00200000`).
    pub base: u32,
    /// The address runs the file writes, `[first, one past the last]`, merged, in address order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<[u32; 2]>,
    /// Its blocks.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub blocks: u32,
    /// Blocks whose sums do not close.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bad_blocks: u32,
    /// Where the version block was found (an image offset) and how: `"fixed"` (at `0x1FC`) or `"searched"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_at: Option<(u32, String)>,
    /// The firmware id: FNV-1a-32 over the version block's 32 bytes, eight upper-case hexadecimal digits.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fw_id: String,
    /// A language pack's header.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ppm: Option<Dct3Ppm>,
    /// The runs of C54x code in the image.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub c54x: Vec<C54xRegion>,
}

/// One image of the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageRecord {
    /// [`IMAGE_SCHEMA`].
    pub schema: String,
    /// The SHA-256 of the file as the package holds it: the record's key.
    pub key: String,
    /// The file's length.
    pub size: u64,
    /// The file's name where it was first seen.
    pub name: String,
    /// What it is.
    pub kind: ImageKind,
    /// Its image platform.
    pub platform: Platform,
    /// The container's own facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<ContainerFacts>,
    /// How its plaintext was reached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decrypt: Option<DecryptFacts>,
    /// The plaintext.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain: Option<PlainFacts>,
    /// Which firmware it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<Identity>,
    /// The silicon evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silicon: Option<Silicon>,
    /// The DSP side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dsp: Option<Dsp>,
    /// The short identifiers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<Names>,
    /// The software platform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software: Option<Software>,
    /// A BB5 file's structure, as an inventory (boxed: the record stays small on the stack).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bb5: Option<Box<Bb5Facts>>,
    /// A DCT-3 flash file's layout and what its image holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dct3: Option<Box<Dct3Facts>>,
}

impl ImageRecord {
    /// A record of `kind` with its key, size and name, nothing probed.
    #[must_use]
    pub fn new(key: String, size: u64, name: String, kind: ImageKind, platform: Platform) -> ImageRecord {
        ImageRecord {
            schema: IMAGE_SCHEMA.to_owned(),
            key,
            size,
            name,
            kind,
            platform,
            container: None,
            decrypt: None,
            plain: None,
            identity: None,
            silicon: None,
            dsp: None,
            names: None,
            software: None,
            bb5: None,
            dct3: None,
        }
    }
}

/// Where a package sits in the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Locator {
    /// The host file under the library root, as a POSIX path relative to it (`"6230 RH-12.zip"`).
    pub archive: String,
    /// The member inside it, as the archive names it (`"RH-12_dp_v_174.0_mcusw05.50.exe"`); empty when the host
    /// file is the package.
    pub member: String,
    /// The package's length.
    pub size: u64,
    /// The label of the library root it was read under, when the run gave one (`"q-stage"`): a census directory
    /// may hold the records of several roots.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub root: String,
}

/// One image a package carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageRef {
    /// The image record's key.
    pub key: String,
    /// The file's name in this package.
    pub name: String,
    /// What it is.
    pub kind: ImageKind,
    /// Its length.
    pub size: u64,
}

/// What a package's own manifests say (the product-type and product-code files of a data package).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageManifest {
    /// The product types its product-type files name, normalised, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub product_types: Vec<String>,
    /// The MCU software versions those files state.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<String>,
    /// The product-code files (one per sales variant).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub product_codes: u32,
    /// The separate DSP-file templates the product-type files carry (`AdspFile`, `AdspCpFile`, `AdspCp2File`), as
    /// spelled: an external DSP's image would be named here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub adsp_files: Vec<String>,
    /// The flash offsets a DCT-3 package's market file tells the tool to erase: `[low limit, high limit]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erase_limits: Option<[u32; 2]>,
    /// The markets a DCT-3 package's market file lists (a market is a language pack with its profile).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub markets: u32,
    /// The distinct language-pack files those markets name.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub market_packs: u32,
}

/// A member the walk could not open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unopened {
    /// The member's name.
    pub name: String,
    /// Why.
    pub why: String,
}

/// The most locked members a package record names.
pub const MAX_LOCKED_MEMBERS: usize = 64;

/// How a package's walk ended ([`PackageRecord::outcome`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PackageOutcome {
    /// Opened to its files.
    Ok,
    /// Opened, with members it could not open.
    Partial,
    /// Opened, and no flash file a reader knows inside.
    Empty,
    /// Opened, its members enciphered with a key the run was not given (a CDMA package).
    Locked,
    /// Not opened ([`PackageRecord::error`] says why).
    Failed,
    /// Listed from its archive's directory and not opened ([`Depth::Listed`]).
    Listed,
}

impl PackageOutcome {
    /// Every value, in declaration order.
    pub(crate) const ALL: &'static [PackageOutcome] = &[
        PackageOutcome::Ok,
        PackageOutcome::Partial,
        PackageOutcome::Empty,
        PackageOutcome::Locked,
        PackageOutcome::Failed,
        PackageOutcome::Listed,
    ];

    /// Its name as the records and the exports spell it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            PackageOutcome::Ok => "ok",
            PackageOutcome::Partial => "partial",
            PackageOutcome::Empty => "empty",
            PackageOutcome::Locked => "locked",
            PackageOutcome::Failed => "failed",
            PackageOutcome::Listed => "listed",
        }
    }
}

/// How far a package was read ([`PackageRecord::depth`]); deeper is greater.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Depth {
    /// Its archive's directory alone was read: its name, its size and its CRC-32, nothing of its data.
    Listed,
    /// Walked as a sample of a product's many (a staged selection of a larger library).
    Sampled,
    /// Walked to its images as part of its library: what a record that names no depth says.
    #[default]
    Full,
}

impl Depth {
    /// Its name as the records and the exports spell it (`full` is a record's field left out).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Depth::Listed => "listed",
            Depth::Sampled => "sampled",
            Depth::Full => "full",
        }
    }

    // serde's `skip_serializing_if` hands the field by reference
    const fn is_full(&self) -> bool {
        matches!(self, Depth::Full)
    }
}

/// A member the census could not read for want of a key: what the archive's directory says of it, and no more.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockedMember {
    /// Its name.
    pub name: String,
    /// Its size, as stored.
    pub size: u64,
}

/// One package of the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageRecord {
    /// [`PACKAGE_SCHEMA`].
    pub schema: String,
    /// The SHA-256 of the package file: the record's key.
    pub key: String,
    /// Where it sits.
    pub locator: Locator,
    /// Its format (`"installer.pe"`), when one was recognised.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// How its walk ended ([`PackageOutcome`], by name: `"ok"`, `"partial"`, `"empty"`, `"locked"`, `"failed"`,
    /// `"listed"`).
    #[serde(serialize_with = "write_word", deserialize_with = "read_word")]
    pub outcome: PackageOutcome,
    /// Why it failed, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The files it holds, at every depth.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub files: u32,
    /// The files among them that need a key the run was not given.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub locked: u32,
    /// Those members, by name and size (at most [`MAX_LOCKED_MEMBERS`] of them).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locked_members: Vec<LockedMember>,
    /// Its manifests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<PackageManifest>,
    /// The images it carries, in the order found.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ImageRef>,
    /// The members it could not open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unopened: Vec<Unopened>,
    /// How far the package was read ([`Depth`], by name): left out for [`Depth::Full`].
    #[serde(
        default,
        skip_serializing_if = "Depth::is_full",
        serialize_with = "write_word",
        deserialize_with = "read_word"
    )]
    pub depth: Depth,
    /// A listed member's CRC-32 as its archive's directory states it, eight upper-case hexadecimal digits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crc32: Option<String>,
    /// What the package's own name spells (`[D]`: a name is where a library files a package, not what it holds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named: Option<NameFacts>,
    /// The packing lists of a BB5 Care package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub care: Option<CareFacts>,
    /// What the package's own form says of it where no image of it could be read: `"diego-nfp"` for a CDMA NFP
    /// package (the tools' image platform of that name: its members are enciphered with the user's key),
    /// `"crypted"` for a package of enciphered images of the `crypted V` form (the TDMA and CDMA phones' of the
    /// DCT-3 years: no profile serves them).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
}

impl PackageRecord {
    /// The record of the package at `locator`, its key and its outcome: nothing else read, a full depth.
    #[must_use]
    pub fn new(key: String, locator: Locator, outcome: PackageOutcome) -> PackageRecord {
        PackageRecord {
            schema: PACKAGE_SCHEMA.to_owned(),
            key,
            locator,
            format: None,
            outcome,
            error: None,
            files: 0,
            locked: 0,
            locked_members: Vec::new(),
            manifest: None,
            images: Vec::new(),
            unopened: Vec::new(),
            depth: Depth::Full,
            crc32: None,
            named: None,
            care: None,
            form: None,
        }
    }
}

/// What a package's or an archive member's own name spells ([`crate::named`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NameFacts {
    /// The name read (the package file's, or the member's that names the package: an `.NFP` archive's).
    pub name: String,
    /// The type designators it spells, normalised.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub designators: Vec<String>,
    /// The software versions it spells, as spelled (`30.0.011`, `5.0705.3.0.1`, `05.50`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<String>,
    /// The data package's own version (`v7.02`), as spelled without the `v`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub package_version: String,
    /// The variant or region words it spells (`EMEA`, `APAC`, `EURO`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    /// The model numbers it spells (an NFP package's name carries its model: `6385`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    /// An NFP package's software id (`A100V0400`) and operator code (`BPT`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nfp: Option<(String, String)>,
}

/// The packing lists (VPL) of a BB5 Care package, rolled up: what the package says of its own contents.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CareFacts {
    /// The packing lists read (one per sales variant).
    pub lists: u32,
    /// The type designators they name, normalised, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub product_types: Vec<String>,
    /// The software versions they state, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sw_versions: Vec<String>,
    /// The variant groups they name (`EMEA`), sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    /// The distinct product codes.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub product_codes: u32,
    /// The files they list by sub-type (`Mcu` → 2, `Ppm` → 40): distinct file names.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, u32>,
    /// The platforms the product configurations' use cases name (`BB5`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<String>,
}

/// A word of the census's vocabulary as a record's field: written as its name and read back by [`Word::of`], so a word
/// the type lacks fails the line's parse. The words the kb owns (`ngfxe_fw_kb::census`) are its types, which have no
/// serde of their own (their `name()` and `from_name`); a word of the records' own reads only what a line may spell.
trait Word: Copy + 'static {
    /// What the word is, as a refused line names it.
    const WHAT: &'static str;
    /// Its name as the records spell it.
    fn word(self) -> &'static str;
    /// The value a record's word names.
    fn of(word: &str) -> Option<Self>;
}

impl Word for Slot {
    const WHAT: &'static str = "a DSP slot";
    fn word(self) -> &'static str {
        self.name()
    }
    fn of(word: &str) -> Option<Self> {
        Slot::from_name(word)
    }
}

impl Word for Plain {
    const WHAT: &'static str = "decrypt outcome";
    fn word(self) -> &'static str {
        self.name()
    }
    fn of(word: &str) -> Option<Self> {
        Plain::from_name(word)
    }
}

impl Word for PackageOutcome {
    const WHAT: &'static str = "outcome";
    fn word(self) -> &'static str {
        self.name()
    }
    fn of(word: &str) -> Option<Self> {
        PackageOutcome::ALL.iter().copied().find(|o| o.name() == word)
    }
}

impl Word for Depth {
    const WHAT: &'static str = "depth";
    fn word(self) -> &'static str {
        self.name()
    }
    // a full depth is the field left out, never spelled
    fn of(word: &str) -> Option<Self> {
        match word {
            "sampled" => Some(Depth::Sampled),
            "listed" => Some(Depth::Listed),
            _ => None,
        }
    }
}

fn write_word<W: Word, S: Serializer>(w: &W, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(w.word())
}

fn read_word<'de, W: Word, D: Deserializer<'de>>(d: D) -> Result<W, D::Error> {
    let word = String::deserialize(d)?;
    W::of(&word).ok_or_else(|| D::Error::custom(format!("{} `{word}`", W::WHAT)))
}

// serde's `skip_serializing_if` hands the field by reference
fn is_zero(v: &u32) -> bool {
    *v == 0
}

// the same, for a flag
fn is_false(v: &bool) -> bool {
    !*v
}

// the same, for a byte
fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

/// Four upper-case hexadecimal digits of a 16-bit id.
#[must_use]
pub fn id4(v: u16) -> String {
    format!("{v:04X}")
}
