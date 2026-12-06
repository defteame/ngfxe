// SPDX-License-Identifier: MPL-2.0

//! What `ngfxe-fw identify` says of a node: one record of its `--json` document (`ngfxe.fw.identify/1`): the node's
//! format and outcome, length and SHA-256, a Phoenix container's facts, and a DCT-4 MCU image's or die's facts with
//! their canonical texts. The command line prints the value the facade builds (`ngfxe_fw_facade::identify::record`),
//! and the studio shows it.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

/// One identified input.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct IdentifyRecord {
    /// The input as named (private: a host path or a VFS path).
    pub input: String,
    /// The format id of the chosen interpretation (public).
    pub format: Option<String>,
    /// The outcome as the core prints it (`Supported`, `Partial { … }`; `Unknown` without its bytes) (public).
    pub outcome: String,
    /// The node's class (public).
    pub privacy: String,
    /// Its length, when it has bytes (public).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub size: Option<u64>,
    /// Their SHA-256, lower-case hex (public).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub sha256: Option<String>,
    /// A Phoenix container's facts.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub phoenix: Option<PhoenixFacts>,
    /// A DCT-4 MCU image's or die's facts.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub mcu: Option<McuFacts>,
    /// A decrypted TIKU MCU image's facts.
    // boxed for the dispatcher's frame, as `pack`
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub tiku: Option<Box<TikuFacts>>,
    /// A language pack's or a content pack's facts: what its window says of itself.
    // boxed: a record is built on the dispatcher's stack (`ngfxe_fw_facade::rpc`), whose frame clippy bounds
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub pack: Option<Box<PackFacts>>,
}

/// What a PPM-area window says of itself as a pack (public): a language pack's letter, banner and languages; a content
/// pack's count of files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PackFacts {
    /// `language` (a language pack: its header carries a banner and a letter) or `content` (a content pack: both
    /// zero).
    pub kind: String,
    /// The letter, as the header spells it (`E`): a language pack's.
    pub letter: Option<String>,
    /// The banner's fields (the version, the date, the type designator): a language pack's.
    pub banner: Vec<String>,
    /// The languages, in the pack's order (the order of the phone's language list).
    pub languages: Vec<LanguageFacts>,
    /// The files of its content list: a content pack's.
    pub files: Option<u64>,
}

/// One language of a pack (public): the pack's own name for it and Nokia's number, with the names the tools' table
/// (`ngfxe-fw-kb`'s `languages`) gives it, if any.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LanguageFacts {
    /// As the pack names it, in either spelling (`UK00`, `UKRA`).
    pub name: String,
    /// Nokia's language number: the `TEXT` sub-entry's id.
    pub id: u32,
    /// The language's tag (BCP 47, `uk`).
    pub tag: Option<String>,
    /// Its name in English (`Ukrainian`).
    pub english: Option<String>,
    /// Its own name (`Українська`).
    pub own: Option<String>,
}

/// A Phoenix container's facts (public).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoenixFacts {
    /// Its role (`Mcu`, `Ppm`, …).
    pub role: String,
    /// Its record count.
    pub records: u64,
    /// Its outcome, as the core prints it.
    pub outcome: String,
    /// The `C2` token's text.
    pub c2: Option<String>,
    /// The `C3` tokens' texts.
    pub c3: Vec<String>,
    /// The CPU space's base, `0x` hex.
    pub cpu_base: Option<String>,
    /// The CPU space's length.
    pub cpu_len: Option<u64>,
    /// The `C8` erase areas, inclusive, `0x` hex.
    pub erase_areas: Vec<[String; 2]>,
}

/// The identity block, or why there is none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(untagged)]
pub enum IdentityFacts {
    /// Found.
    Found {
        /// Its address, `0x` hex.
        va: String,
        /// The software version (public).
        version: String,
        /// Its date (public).
        date: String,
        /// The type designator (public).
        product: String,
    },
    /// Not found.
    Error {
        /// Why.
        error: String,
    },
}

/// The entry word and its target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EntryFacts {
    /// The word at `+0x100`, `0x` hex.
    pub word: Option<String>,
    /// The decoded target, `0x` hex.
    pub target: Option<String>,
}

/// The MCU checksum, or why it could not be computed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(untagged)]
pub enum ChecksumFacts {
    /// Computed.
    Computed {
        /// The stored BE16 at `+0x26`, `0x` hex.
        stored: String,
        /// The sum over the range, `0x` hex.
        computed: String,
        /// The inclusive range summed, image offsets, `0x` hex.
        range: [String; 2],
        /// `Match`, `Mismatch` or `NotProgrammed`.
        verdict: String,
    },
    /// Not computed.
    Error {
        /// Why.
        error: String,
    },
}

/// An image's canonical texts (the MCU facts golden's): `identify --json`'s `mcu.e1`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FactTexts {
    /// `OK|va|version|date|product`, `FORMAT` or `MISMATCH`.
    pub ident: String,
    /// `OK|word|target`, `OTHER|word` or `FORMAT|word`.
    pub entry: String,
    /// The PPM base, `0x` hex, or `NONE`.
    pub ppm: String,
}

/// A decrypted TIKU MCU image's facts (public): its identity block, its little-endian header's layout facts and its two
/// DSP programs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TikuFacts {
    /// The identity block's software version (`05.50`).
    pub version: Option<String>,
    /// Its build date, as spelled.
    pub date: Option<String>,
    /// Its designator field, as spelled (`RH12_28_-`).
    pub product: Option<String>,
    /// The type designators the image names, normalised (`RH-12`, `RH-28`).
    pub designators: Vec<String>,
    /// The enciphered window `[start, end)`, `0x` hex.
    pub window: Option<[String; 2]>,
    /// The entry word, `0x` hex.
    pub entry: Option<String>,
    /// The first code region's last byte, `0x` hex.
    pub end: Option<String>,
    /// The C-DSP program's range the header names: its first byte and its last word, `0x` hex.
    pub cdsp_range: Option<[String; 2]>,
    /// The DSP programs, lowest first.
    pub programs: Vec<TikuProgramFacts>,
}

/// One DSP program of a TIKU image (public).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TikuProgramFacts {
    /// `adsp` or `cdsp`.
    pub slot: String,
    /// Its first flash byte, `0x` hex.
    pub start: String,
    /// One past its last, `0x` hex.
    pub end: String,
    /// Its bytes.
    pub len: u32,
    /// How its place was found: `heads`, `heads-by-place`.
    pub rule: String,
}

/// A DCT-4 MCU image's or die's facts (public).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct McuFacts {
    /// The identity block in the MCU span.
    pub identity: IdentityFacts,
    /// The entry.
    pub entry: EntryFacts,
    /// The MCU span in bytes (the end-pointer rule).
    pub span: u32,
    /// Header `+0x8C`, `0x` hex.
    pub ppm_base: Option<String>,
    /// The MCU checksum over the span.
    pub checksum: ChecksumFacts,
    /// The facts' canonical texts (the field `e1` of the record's first version).
    pub e1: FactTexts,
}
