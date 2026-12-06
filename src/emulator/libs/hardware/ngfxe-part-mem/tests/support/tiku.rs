// SPDX-License-Identifier: MPL-2.0

//! The TIKU EDGE firmware's NOR identification: its routine and its table of parts, from the 05.50 image. This is the
//! table's home with its evidence, which the routine's replay against the die proves. `ngfxe-parts`' `NOR_K8S2815ETA`
//! cites it for its candidate triples, and the 6230's product tests restate the rows to hold that die to them (a model
//! crate's tests cannot depend on the catalogue: the descriptor rule).

#![allow(dead_code, unreachable_pub)]

use ngfxe_emu_bus::Stores;
use ngfxe_emu_core::{Access, AccessCtx, AccessKind, AddrSpace, Effects, Width};
use ngfxe_part_mem::nor::cmd::{
    AMD_AUTOSELECT, AMD_RESET, AMD_UNLOCK1, AMD_UNLOCK2, INTEL_CFI_QUERY, INTEL_READ_ARRAY, INTEL_READ_ID, MFR_ST,
};
use ngfxe_part_mem::nor::{Nor, NorJedec};

/// The third id's wildcard in a row.
pub const ANY: u16 = 0xFFFF;

/// The flash-part table the identification is matched against, in the order the firmware walks it (05.50 flash
/// `0x75247C`, 20-byte rows: manufacturer, device, third id, then the row's script and words), the all-zero row last
/// \[C\].
pub const ROWS_0550: [(u16, u16, u16); 11] = [
    (0x0001, 0x007E, 0x0110),
    (0x0001, 0x007E, 0x0111),
    (0x0089, 0x8876, ANY),
    (0x00EC, 0x22F0, 0x0000),
    (0x00EC, 0x22F0, 0x00E0),
    (0x00EC, 0x22F8, 0x001E),
    (0x00EC, 0x22F8, 0x001D),
    (0x00EC, 0x22F8, 0x0011),
    (0x00EC, 0x22E8, 0x012E),
    (0x00EC, 0x22E8, 0x0121),
    (0x0000, 0x0000, ANY),
];

/// The row an identification matches, by the rule of 05.50 flash `0x8EC8`: the manufacturer and the device equal, the
/// third id equal or the row's [`ANY`]. The walk stops after the row whose manufacturer is 0, which the all-zero
/// identity of a part that answered nothing matches \[C\]. `None`: the firmware traps and resets.
#[must_use]
pub fn match_row(id: NorJedec) -> Option<usize> {
    for (i, &(mfr, dev, ext)) in ROWS_0550.iter().enumerate() {
        if mfr == id.mfr && dev == id.dev && (ext == ANY || ext == id.ext) {
            return Some(i);
        }
        if mfr == 0 {
            break;
        }
    }
    None
}

/// Replays 05.50's identification routine (RAM `0x0C122BF4`, its flash copy at `0x76DEE0`) against the die at machine
/// tick `now`, with the bank's base at die offset `base`, and returns what it returns and what it stores at RAM
/// `0x0C124C40`. A reconstruction of the firmware, not part of the model: every cycle goes through the die's access
/// path, a halfword each.
pub fn identify(nor: &mut Nor, stores: &mut Stores, fx: &mut Effects, now: u64, base: u32) -> (u16, NorJedec) {
    let ac = AccessCtx::harness(nor.time_of(now));
    let rd = |n: &mut Nor, stores: &mut Stores, fx: &mut Effects, off: u32| {
        let a = Access::new(&ac, AddrSpace::Data, base + off, Width::W16, AccessKind::Read);
        n.read(&a, stores, fx) as u16
    };
    let wr = |n: &mut Nor, stores: &mut Stores, fx: &mut Effects, off: u32, v: u16| {
        let a = Access::new(&ac, AddrSpace::Data, base + off, Width::W16, AccessKind::Write);
        n.write(&a, u32::from(v), stores, fx);
    };
    let mut id = NorJedec::default();
    // 0x0C122BF8..0x0C122C0A: read array twice, the two array words, then an Intel read-identifier.
    wr(nor, stores, fx, 0, INTEL_READ_ARRAY);
    wr(nor, stores, fx, 0, INTEL_READ_ARRAY);
    let (a0, a1) = (rd(nor, stores, fx, 0), rd(nor, stores, fx, 2));
    wr(nor, stores, fx, 0, INTEL_READ_ID);
    if rd(nor, stores, fx, 0) != a0 || rd(nor, stores, fx, 2) != a1 {
        // 0x0C122C18..: an Intel-set part; ST's third id is its word 3, every other's is taken from CFI.
        id.mfr = rd(nor, stores, fx, 0);
        id.dev = rd(nor, stores, fx, 2);
        if id.mfr == MFR_ST {
            id.ext = rd(nor, stores, fx, 6);
        } else {
            wr(nor, stores, fx, 0, INTEL_READ_ARRAY);
            wr(nor, stores, fx, 0, INTEL_CFI_QUERY);
            let p = u32::from(rd(nor, stores, fx, 0x2A)) * 2 + (u32::from(rd(nor, stores, fx, 0x2C)) << 9);
            if rd(nor, stores, fx, p) == 0x50
                && rd(nor, stores, fx, p + 2) == 0x52
                && rd(nor, stores, fx, p + 4) == 0x49
            {
                id.ext = if (0x8808..=0x880A).contains(&id.dev) {
                    rd(nor, stores, fx, 0xEC)
                } else {
                    rd(nor, stores, fx, p + 0x7A)
                };
            }
        }
        wr(nor, stores, fx, 0, INTEL_READ_ARRAY);
        return (1, id);
    }
    // 0x0C122C78..: an AMD-set part, unlocked at word addresses 0x555/0x2AA.
    wr(nor, stores, fx, 0, INTEL_READ_ARRAY);
    wr(nor, stores, fx, 0x0AAA, AMD_UNLOCK1);
    wr(nor, stores, fx, 0x0554, AMD_UNLOCK2);
    wr(nor, stores, fx, 0x0AAA, AMD_AUTOSELECT);
    if rd(nor, stores, fx, 0) != a0 || rd(nor, stores, fx, 2) != a1 {
        id.mfr = rd(nor, stores, fx, 0);
        id.dev = rd(nor, stores, fx, 2);
        id.ext = rd(nor, stores, fx, 6);
        wr(nor, stores, fx, 0, AMD_RESET);
        return (1, id);
    }
    // 0x0C122CB0..: the unlock at word addresses 0x5555/0x2AAA, with no third id.
    wr(nor, stores, fx, 0xAAAA, AMD_UNLOCK1);
    wr(nor, stores, fx, 0x5554, AMD_UNLOCK2);
    wr(nor, stores, fx, 0xAAAA, AMD_AUTOSELECT);
    if rd(nor, stores, fx, 0) != a0 || rd(nor, stores, fx, 2) != a1 {
        id.mfr = rd(nor, stores, fx, 0);
        id.dev = rd(nor, stores, fx, 2);
        wr(nor, stores, fx, 0, AMD_RESET);
        return (1, id);
    }
    // 0x0C122CE6: nothing answered.
    wr(nor, stores, fx, 0, INTEL_READ_ARRAY);
    (0, NorJedec::default())
}
