// SPDX-License-Identifier: MPL-2.0

//! The stamp: what a die was built from and how (`stamp.json` beside `final.nor`), and the cache key inside it.
//!
//! The key decides whether a cached die is still this recipe's. It holds the recipe's die-deciding fields, the size and
//! SHA-256 of each input file the recipe names (installer, `.pm`, corpus MCU; a die laid without a product file keys
//! `pm: null` in its recipe and no `pm` input), the revision the procedure's dies are keyed by
//! ([`crate::revision_of_record`]: [`crate::FACTORY_REV`] for the DCT-4 S40 procedures), and the machine-behaviour
//! number of the die's board ([`crate::behaviour_of`]: its node kind's, which its node crate bumps with every golden
//! move of its machines). The die is a function of the machine, so a cache keyed without that number would serve a
//! stale die; a change to one line's machines moves only that line's dies. A die laid on a board outside the four
//! reference boards also keys its board's machine digest
//! (`docs/architecture/phones-as-data.md#stable-ids-and-the-machine-digest`: a descriptor fixed during bring-up
//! rebuilds the dies it reaches); the reference boards' keys carry none, so the six builds' dies keep their keys.
//! `recipe_digest` is the SHA-256 of the key's canonical JSON.
//!
//! The record keeps every intermediate die's SHA-256 (the laid stage-A input, stage A's die, FINAL's, stage C's), the
//! steps of each answer and the inputs' digests, so a die that moves names the stage it moved in.
//!
//! A bring-up die, laid for a node's bring-up with no stage run (the TIKU procedure's first revision made one), has no
//! `stage_c` and carries `bringup` ([`BringupStamp`]), which `ngfxe factory publish` refuses. Every die this factory
//! makes has `stage_c` and no `bringup`.

use std::collections::BTreeMap;

use ngfxe_digest::sha256_hex;
use serde::{Deserialize, Serialize};

use crate::recipe::KeyFields;

/// The stamp's schema id (`ngfxe_emu_proto::FACTORY_STAMP_SCHEMA`, for hosts that do not link the factory).
pub use ngfxe_emu_proto::FACTORY_STAMP_SCHEMA as SCHEMA;

/// A file's size and SHA-256 (lower-case hex).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fingerprint {
    /// Its size in bytes.
    pub size: u64,
    /// Its SHA-256.
    pub sha256: String,
}

/// The fingerprint of `b`.
#[must_use]
pub fn fingerprint(b: &[u8]) -> Fingerprint {
    Fingerprint {
        size: b.len() as u64,
        sha256: sha256_hex(b).to_string(),
    }
}

/// The cache key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    /// The recipe's die-deciding fields.
    pub recipe: KeyFields,
    /// The input files by role (`installer`, `pm`, `corpus-mcu`), each when the recipe names it; a set's files each as
    /// `set/<name>`, in place of `installer`.
    pub inputs: BTreeMap<String, Fingerprint>,
    /// The revision the procedure's dies are keyed by ([`crate::revision_of_record`]).
    pub factory: u32,
    /// The machine-behaviour number of the die's board ([`crate::behaviour_of`]).
    pub machine: u32,
    /// The board the die is laid on and its machine digest, for a board outside the four reference boards (absent from
    /// the JSON otherwise).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<BoardKey>,
    /// What ran the DSP when the factory booted the die, when not the HLE (`lle`, `null`); absent for the HLE, so the
    /// six builds' dies keep their keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dsp: Option<String>,
}

/// A board as a die's key holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardKey {
    /// Its id.
    pub id: String,
    /// Its machine digest as the catalogue pins it (`ngfxe_catalogue::pinned_digest`), 16 hex digits.
    pub machine_digest: String,
}

impl Key {
    /// The SHA-256 of the key's canonical JSON (fields in declaration order, maps sorted): the recipe digest.
    #[must_use]
    pub fn digest(&self) -> String {
        sha256_hex(&serde_json::to_vec(self).unwrap_or_default()).to_string()
    }
}

/// Who built the die.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Producer {
    /// The crate.
    pub name: String,
    /// Its version (the workspace's, lockstep).
    pub version: String,
}

impl Producer {
    /// This crate.
    #[must_use]
    pub fn this() -> Producer {
        Producer {
            name: String::from(env!("CARGO_PKG_NAME")),
            version: String::from(env!("CARGO_PKG_VERSION")),
        }
    }
}

/// The MCU image as laid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McuStamp {
    /// How it was obtained: `corpus`, or `decrypted, key <method>, checksum = stored`.
    pub how: String,
    /// Its size and SHA-256.
    pub image: Fingerprint,
}

/// The laid inputs besides the MCU.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Laid {
    /// The content: the UCP window, the content image (`dct4-image`), or the content pack's window (`dct4-tiku`).
    pub ucp: Fingerprint,
    /// The PPM window.
    pub ppm: Fingerprint,
    /// The flat PMM, when a store was laid; absent otherwise (the area was left erased and the phone wrote its own
    /// content at its first start).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pmm: Option<Fingerprint>,
    /// Where the PMM is laid (`0x01A00000` for a product file's store), when one was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pmm_base: Option<String>,
    /// The NAI file, deciphered, where one was laid (a Series 30 package's); absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nai: Option<Fingerprint>,
}

/// Stage A: the first boot and the content extraction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageA {
    /// The step the extraction was sent at.
    pub send_at: u64,
    /// The package's `BeforeExtractDelay` (ms).
    pub before_extract_ms: u32,
    /// Where it was read (an INI's name, or `default`).
    pub before_extract_from: String,
    /// The SHA-256 of the die stage A starts from (MCU + UCP + PMM laid).
    pub laid_sha256: String,
    /// The step of the phone's `0x45`.
    pub step_0x45: u64,
    /// Its result byte (1: extracted).
    pub result: u8,
    /// The `0x45` message, hex.
    pub answer: String,
    /// The step count at the end of the stage.
    pub steps: u64,
    /// The SHA-256 of the die stage A left.
    pub sha256: String,
    /// UCP files found byte-identical in the FileManager (`dct4-tiku`: found in the media the phone wrote).
    pub files: usize,
    /// Their bytes.
    pub bytes: u64,
    /// UCP folders expected.
    pub folders: usize,
}

/// FINAL: the window erased, the language pack laid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Final {
    /// The SHA-256 of the laid die.
    pub sha256: String,
}

/// A die laid at once by its layout: the image lay's (stage C's input), and the areas' and the TIKU procedure's first
/// die (stage A's input).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayStamp {
    /// The procedure and its revision.
    pub procedure: String,
    /// The window's base and size (`0x…` and bytes) and where it was read (`header`, `containers`, `record`).
    pub window: String,
    /// The content image's base and length, and its area.
    pub content: String,
    /// The permanent memory's area and where it was read.
    pub pmm_area: String,
    /// The SHA-256 of the laid die.
    pub sha256: String,
}

/// One answer of stage C.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerStamp {
    /// What it is.
    pub what: String,
    /// Its step.
    pub at: u64,
    /// Its payload, hex.
    pub bytes: String,
}

/// Stage C: the factory set and the switch-off.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageC {
    /// Every answer was there.
    pub answered: bool,
    /// The answers, in order.
    pub answers: Vec<AnswerStamp>,
    /// The step the phone went off at.
    pub off_at: u64,
    /// Why (the runner's words).
    pub off_reason: String,
    /// The SHA-256 of the die stage C left: the die.
    pub sha256: String,
}

/// A bring-up die: laid for the node's bring-up with no stage run, never published. No procedure of this factory makes
/// one now (the TIKU procedure's first revision did).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BringupStamp {
    /// What its lay leaves out.
    pub lacks: String,
    /// What the NAND holds.
    pub nand: String,
}

/// The die: its image's medium (the NOR, `final.nor`) and the board's other media where its procedure made them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DieStamp {
    /// Its size and SHA-256.
    pub image: Fingerprint,
    /// How it compares with the recipe's reference die (the die the goldens were recorded on, their shards' `_dies`;
    /// for a die laid without a product file, the digest its build pins): `equal` or `differs`, or `unverified` for a
    /// recipe with none.
    pub golden: String,
    /// Its other media (the 6230's NAND, `crate::procedure::dct4_tiku`'s), each in its file beside the die
    /// (`final.<slot>`, `crate::medium_path`); absent for a die of one medium. The cache reads and clears what a stamp
    /// names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<MediumStamp>,
}

/// One of a die's other media ([`DieStamp::media`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediumStamp {
    /// Its slot as the board names it (`tiku.nand`).
    pub slot: String,
    /// Its size and SHA-256.
    pub image: Fingerprint,
}

/// What the host measured (informational, never part of the key).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostStamp {
    /// When the build finished (UTC), when the host has a clock.
    pub built: String,
    /// How long it took, ms.
    pub millis: u64,
}

/// The stamp.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// [`SCHEMA`].
    pub schema: String,
    /// The build.
    pub build: String,
    /// Its title.
    pub title: String,
    /// The cache key.
    pub key: Key,
    /// The key's digest.
    pub recipe_digest: String,
    /// Who built it.
    pub producer: Producer,
    /// The MCU image.
    pub mcu: McuStamp,
    /// The other laid inputs.
    pub laid: Laid,
    /// The laying by the die's layout (`dct4-image`, `dct4-areas`, `dct4-tiku`; absent from a `dct4` die's stamp).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lay: Option<LayStamp>,
    /// Stage A (`dct4`, `dct4-areas`, `dct4-tiku`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_a: Option<StageA>,
    /// FINAL (`dct4`, `dct4-areas`, `dct4-tiku`).
    #[serde(rename = "final", default, skip_serializing_if = "Option::is_none")]
    pub final_lay: Option<Final>,
    /// Stage C (absent from a bring-up die's stamp: nothing ran).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_c: Option<StageC>,
    /// A bring-up die's mark; absent from every other die's stamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bringup: Option<BringupStamp>,
    /// The die.
    pub die: DieStamp,
    /// The variant it lays, where not the product's reference one; absent from a reference die's stamp (boxed: a
    /// stamp is read onto its readers' stacks).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Box<crate::variant::VariantStamp>>,
    /// The host's measurements.
    pub host: HostStamp,
}

impl Stamp {
    /// The stamp as `stamp.json` holds it (pretty, a trailing newline).
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut s = serde_json::to_string_pretty(self).unwrap_or_default();
        s.push('\n');
        s
    }

    /// Whether the die is a bring-up die, which is never published.
    #[must_use]
    pub fn is_bringup(&self) -> bool {
        self.bringup.is_some()
    }

    /// A stamp read back; `None` for anything that is not one of this schema.
    #[must_use]
    pub fn from_json(b: &[u8]) -> Option<Stamp> {
        serde_json::from_slice::<Stamp>(b).ok().filter(|s| s.schema == SCHEMA)
    }
}
