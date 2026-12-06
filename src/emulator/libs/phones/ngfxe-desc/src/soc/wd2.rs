// SPDX-License-Identifier: MPL-2.0

//! The WD2 line ([`SocKind::Wd2`](crate::silicon::SocKind::Wd2)): the revision facts and attachment points the sketch
//! board uses. No node crate models the die, so the catalogue refuses a board that fits one.
//!
//! UPP_WD2 is "a PDA version of the DCT4 UPP ASIC": the UPP's IP blocks at new bases (`0x0600X000` → `0x0C14X000`)
//! under a little-endian ARM9 with an MMU (a TI925T on the v2.x dies, an ARM926EJ-S on v3.2 and v3.2E \[D\]), plus
//! Nokia's PDA generation: a system controller with its interrupt banks, an SDRAM controller and an MMC host (measured
//! on the images). Where blocks sit is the node crate's code (L3); what differs between dies is here (L4), reached only
//! through enum variants ([`SocFacts::Wd2`](crate::silicon::SocFacts::Wd2), [`Attach::Wd2`](crate::part::Attach::Wd2);
//! the chip-names rule).

use crate::digest::{DigestRecord, DigestWriter, digest_fields, digest_record};
use crate::fact::Fact;
use crate::part::{FlashBase, Role};

/// A UPP_WD2 revision's facts.
#[derive(Clone, Copy, Debug)]
pub struct Wd2RevFacts {
    /// Its ASIC id. Nokia's flashing engine names `0x0082` "UPP_WD2 v2.x" and `0x1080` "UPP_WD2 v3.0"; no die's read
    /// is on record.
    pub asic_id: Fact<u16>,
    /// The core supply the die wants, in mV. The board sets it with a strap (R263/R264 on one product); a strap that
    /// disagrees with the die is a board fault the legality rules must catch.
    pub core_mv: Fact<u16>,
}

/// An attachment point of a UPP_WD2 node: where a board part meets the die.
#[derive(Clone, Copy, Debug)]
pub enum Wd2Point {
    /// A NOR die on the flash interface, decoded at `base` (the boot table's banks sit at `0`, `0x02000000`,
    /// `0x04000000` and `0x06000000`).
    FlashBank {
        /// Where the die decodes.
        base: Fact<u32>,
    },
    /// The SDRAM controller's chip select, decoded at `base`.
    Sdram {
        /// Where the SDRAM decodes.
        base: Fact<u32>,
    },
    /// The MMC/RS-MMC host: a card socket.
    Mmc,
}

impl Wd2Point {
    /// Where the point decodes a flash die ([`Attach::flash_base`](crate::part::Attach::flash_base)): a flash bank's
    /// base, else none.
    pub const fn flash_base(&self) -> FlashBase {
        match self {
            Wd2Point::FlashBank { base } => FlashBase::At {
                base: *base,
                name: "a flash bank",
            },
            _ => FlashBase::NotFlash,
        }
    }

    /// What the point does on the node ([`Attach::role`](crate::part::Attach::role)).
    pub const fn role(&self) -> Role {
        match self {
            Wd2Point::FlashBank { .. } => Role::Flash,
            Wd2Point::Sdram { .. } => Role::Ram,
            Wd2Point::Mmc => Role::Card,
        }
    }
}

// The machine digest's entries (`crate::digest`).

digest_fields!(Wd2RevFacts { asic_id => "asic-id", core_mv => "core-mv" });

impl DigestRecord for Wd2Point {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            Wd2Point::FlashBank { base } => {
                w.variant("flash-bank");
                w.field("base", base);
            }
            Wd2Point::Sdram { base } => {
                w.variant("sdram");
                w.field("base", base);
            }
            Wd2Point::Mmc => w.variant("mmc"),
        }
    }
}

digest_record!(Wd2Point);
