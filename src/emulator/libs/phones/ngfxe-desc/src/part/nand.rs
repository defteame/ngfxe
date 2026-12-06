// SPDX-License-Identifier: MPL-2.0

//! NAND-class parts (L6): raw NAND, a DiskOnChip, a OneNAND, NAND behind an adapter. A node attaches one as a medium,
//! not as memory the CPU decodes; a media slot says which medium it is.

use crate::digest::{digest_fields, digest_keys};
use crate::fact::{Fact, FactValue};
use crate::part::ModelKey;

/// A NAND-class device's kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NandKind {
    /// Raw NAND: pages with a spare area; the host's controller does the rest.
    Raw,
    /// An M-Systems/Toshiba DiskOnChip G3: NAND behind a controller, the application engine's boot device and mass
    /// memory.
    DiskOnChipG3,
    /// A OneNAND: NAND behind a NOR-like interface with a boot RAM.
    OneNand,
    /// NAND behind an adapter on the flash interface: the host sees the adapter's register file and its data and spare
    /// buffers on a NOR-like bus, never the NAND's command and address latches.
    BehindAdapter,
}

impl FactValue for NandKind {}

/// A NAND-class part.
#[derive(Clone, Copy, Debug)]
pub struct NandPart {
    /// The parts list's words for it.
    pub title: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// Its kind.
    pub kind: Fact<NandKind>,
    /// Its capacity, in bytes.
    pub bytes: Fact<u64>,
    /// Its model.
    pub model: Fact<ModelKey>,
}

// The machine digest's entries (`crate::digest`).

digest_keys!(NandKind {
    Raw => "raw",
    DiskOnChipG3 => "diskonchip-g3",
    OneNand => "onenand",
    BehindAdapter => "behind-adapter",
});

digest_fields!(NandPart {
    nokia_code => "nokia-code",
    kind => "kind",
    bytes => "bytes",
    model => "model",
} skip { title });
