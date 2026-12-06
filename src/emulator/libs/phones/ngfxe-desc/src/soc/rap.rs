// SPDX-License-Identifier: MPL-2.0

//! The RAP line ([`SocKind::Rap`](crate::silicon::SocKind::Rap)), BB5's engine: a revision's die line and facts, and
//! the attachment points the BB5 sketch boards use. No node crate models the die while BB5's security model is out of
//! scope (`scope:bb5-security`); the catalogue refuses a board that fits one.
//!
//! RAP is its own IP family, not a UPP respin (Phoenix's register tool names `nnd`, `pl175`, `ipc001`, `dspcpu_ad001`
//! …): one SoC line of several **die lines** ([`RapDieLine`]), for one node crate with a SoC table per die line and the
//! revisions as its rows. The cores are read by class on the images: ARM926 on RAPGSM, RAP3G, RAP3GS and RAPS, ARM11
//! on RAPIDO, RAPIDO YAWE and RAPUYAMA ([`CoreKind`](crate::silicon::CoreKind) names no ARMv6 core). The images are
//! plaintext but certificate-signed.
//!
//! **The table of contents is no fact of the die**: one die carries it at `0x400` on one board and at `0x80000` on
//! another, and the library's builds put it in ten places. It is the build's layout on its medium, which a sketch's
//! media slot describes. The DSP's program is a partition of that layout
//! ([`DspProgramHome::Partition`](crate::silicon::DspProgramHome::Partition)), never a media slot.

use crate::digest::{digest_fields, digest_keys};
use crate::fact::Fact;
use crate::part::{FlashBase, Role};

/// A die line of the RAP SoC line: a die design and its revisions, as the product catalog lists them
/// (data/hardware.yaml, kind `soc`). It picks the node crate's SoC table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RapDieLine {
    /// RAPGSM: the GSM/EDGE die of the first one-node BB5 phones.
    RapGsm,
    /// RAP3G: the first WCDMA die, the modem of the first two-node BB5 phones (beside HELEN3).
    Rap3g,
    /// RAP3GS: RAP3G stacked with its memory.
    Rap3gs,
    /// RAPS: the "single-mode RAP".
    Raps,
    /// RAPS2 (RAP3GS2): the late "single-chip solution".
    Raps2,
    /// RAPIDO.
    Rapido,
    /// RAPIDO YAWE: RAPIDO with the YAWE HSDPA logic stacked on it.
    RapidoYawe,
    /// RAPUYAMA.
    Rapuyama,
}

/// A RAP revision's facts.
#[derive(Clone, Copy, Debug)]
pub struct RapRevFacts {
    /// Its die line: which of the node crate's SoC tables it is a row of.
    pub line: RapDieLine,
    /// Whether the die carries the "secure modules" (ROM, single-port SRAM, eFUSE cells) named for RAP3G.
    pub secure_modules: Fact<bool>,
}

/// An attachment point of a RAP node: where a board part meets the die.
///
/// Each side of the memory interface is a point, since a package attaches at one point per die (a stacked NOR + DRAM
/// package at two, like the UPP's combo at chip select 0 and the RAM chip select). Each side's pins, chip selects and
/// bases are not read.
#[derive(Clone, Copy, Debug)]
pub enum RapPoint {
    /// The memory interface's NOR side.
    MemNor,
    /// The memory interface's DRAM side.
    MemDram,
    /// The memory interface's NAND side: the MuxOneNAND ("M3") die of a one-node NAND phone's memory package, on the
    /// multiplexed bus it boots from.
    MemNand,
    /// A memory-card socket.
    Card,
    /// The video serial interface (ViSSI, with LoSSI for the commands): a display, or the display buffer in front of
    /// one (which block owns that buffer is not known).
    Vissi,
}

impl RapPoint {
    /// Where the point decodes a flash die ([`Attach::flash_base`](crate::part::Attach::flash_base)): the NOR side,
    /// whose base is not described; else none (the NAND side is a medium, not memory the CPU decodes in place).
    pub const fn flash_base(&self) -> FlashBase {
        match self {
            RapPoint::MemNor => FlashBase::NotDescribed {
                name: "the memory interface's NOR base",
            },
            _ => FlashBase::NotFlash,
        }
    }

    /// What the point does on the node ([`Attach::role`](crate::part::Attach::role)); the display's view of its glass
    /// is not recorded, so its role has none.
    pub const fn role(&self) -> Role {
        match self {
            RapPoint::MemNor => Role::Flash,
            RapPoint::MemDram => Role::Ram,
            RapPoint::MemNand => Role::Nand,
            RapPoint::Card => Role::Card,
            RapPoint::Vissi => Role::Display { view: None },
        }
    }
}

// The machine digest's entries (`crate::digest`).

digest_keys!(RapDieLine {
    RapGsm => "rapgsm",
    Rap3g => "rap3g",
    Rap3gs => "rap3gs",
    Raps => "raps",
    Raps2 => "raps2",
    Rapido => "rapido",
    RapidoYawe => "rapido-yawe",
    Rapuyama => "rapuyama",
});

digest_fields!(RapRevFacts { line => "line", secure_modules => "secure-modules" });

digest_keys!(RapPoint {
    MemNor => "mem-nor",
    MemDram => "mem-dram",
    MemNand => "mem-nand",
    Card => "card",
    Vissi => "vissi",
});
