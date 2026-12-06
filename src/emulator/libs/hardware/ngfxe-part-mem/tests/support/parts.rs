// SPDX-License-Identifier: MPL-2.0

//! The part facts the device tests use: the 128 Mbit top-boot sector map and the 1.8 V burst timing. Their home, with
//! evidence, is `ngfxe-parts` (`GEOM_128M_TOP_BOOT`, `TIMING_1V8_BURST_128M`). A model crate's tests cannot depend on
//! the catalogue (the descriptor rule), so the values are restated here and the tests check them against the firmware's
//! PMM page table.

#![allow(dead_code, unreachable_pub)]

use ngfxe_emu_bus::Stores;
use ngfxe_emu_core::{Access, AccessCtx, AccessKind, AddrSpace, Effects, Width};
use ngfxe_part_mem::nor::cmd::{
    AMD_AUTOSELECT, AMD_RESET, AMD_UNLOCK1, AMD_UNLOCK2, INTEL_CFI_QUERY, INTEL_READ_ARRAY, INTEL_READ_ID, MFR_ST,
};
use ngfxe_part_mem::nor::{Nor, NorGeometry, NorJedec, NorRegion, NorTiming};

/// 255 × 64 KiB main sectors, then 8 × 8 KiB parameter sectors at the top; sixteen 1 MiB read-while-write banks (the
/// map \[C\] from the firmware's PMM page table, the banks \[D\]).
pub fn geom_128m_top_boot() -> NorGeometry {
    NorGeometry::new(
        "128 Mbit x16 boot-block NOR (top parameter block)",
        &[
            NorRegion {
                first_off: 0x00_0000,
                sector_bytes: 0x1_0000,
                count: 255,
            },
            NorRegion {
                first_off: 0xFF_0000,
                sector_bytes: 0x2000,
                count: 8,
            },
        ],
        0x100_0000,
        0x10_0000,
    )
}

/// The typical column of the K8S2815E datasheet \[D\].
pub const TIMING_1V8_BURST_128M: NorTiming = NorTiming {
    basis: "[D] Samsung K8S2815E datasheet, typical",
    program_ns: 11_500,
    erase_us: 700_000,
    erase_small_us: 200_000,
    suspend_ns: 20_000,
};

/// The UPP boards' master ticks per system-clock tick (2.34 GHz / 26 MHz): an access's time is `now × 90`.
pub const MASTER_PER_TICK: u64 = 90;

/// Replays RH-20's `hw_flash_read_id` against the die at machine tick `now` and returns what the firmware would have
/// stored at RAM 0x00063550: `(1, triple)` when a device answered, `(0, zeros)` when none did. It is the boot's flash
/// identity check with no CPU, transcribed from RAM 0x0650 (flash 0x016E2E04 in 04.08) and checked against 06.34's
/// copy. `cmd_off` is the die offset the commands and reads go to. A reconstruction of the firmware's driver, not part
/// of the model: every cycle goes through the die's access path, a halfword each.
pub fn probe_id(nor: &mut Nor, stores: &mut Stores, fx: &mut Effects, now: u64, cmd_off: u32) -> (u16, NorJedec) {
    let ac = AccessCtx::harness(nor.time_of(now));
    let rd = |n: &mut Nor, stores: &mut Stores, fx: &mut Effects, off: u32| {
        let a = Access::new(&ac, AddrSpace::Data, off, Width::W16, AccessKind::Read);
        n.read(&a, stores, fx) as u16
    };
    let wr = |n: &mut Nor, stores: &mut Stores, fx: &mut Effects, off: u32, v: u16| {
        let a = Access::new(&ac, AddrSpace::Data, off, Width::W16, AccessKind::Write);
        n.write(&a, u32::from(v), stores, fx);
    };
    let mut id = NorJedec::default();
    if cmd_off.wrapping_add(0xAAAA + 2) > nor.cfg.geom.total_bytes {
        return (0, id);
    }
    // The array words the probe compares against: the detection asks whether these two words change
    // (RAM 0x065A/0x065C) [C].
    let a0 = rd(nor, stores, fx, cmd_off);
    let a1 = rd(nor, stores, fx, cmd_off.wrapping_add(2));

    // Intel/Sharp first: a bare 0x90 must leave an AMD die in read-array (RAM 0x0654..0x066C) [C].
    wr(nor, stores, fx, cmd_off, INTEL_READ_ARRAY);
    wr(nor, stores, fx, cmd_off, INTEL_READ_ARRAY);
    wr(nor, stores, fx, cmd_off, INTEL_READ_ID);
    if rd(nor, stores, fx, cmd_off) != a0 || rd(nor, stores, fx, cmd_off.wrapping_add(2)) != a1 {
        id.mfr = rd(nor, stores, fx, cmd_off);
        id.dev = rd(nor, stores, fx, cmd_off.wrapping_add(2));
        if id.mfr == MFR_ST {
            // ST parts alone answer the third word from the read-id plane; the firmware then drops the other bank
            // to read array at `0x20 << 19` (RAM 0x0680) [C].
            id.ext = rd(nor, stores, fx, cmd_off.wrapping_add(6));
            wr(nor, stores, fx, 0, INTEL_READ_ARRAY);
        } else {
            // The CFI query, the Primary Extended Query pointer, "PRI", the extended id at P + 0x3D
            // (RAM 0x068A..0x06AC in 04.08, 0x023A..0x027C in 06.34) [C].
            wr(nor, stores, fx, cmd_off, INTEL_READ_ARRAY);
            wr(nor, stores, fx, cmd_off, INTEL_CFI_QUERY);
            let mut p = u32::from(rd(nor, stores, fx, cmd_off.wrapping_add(0x2A))); // 0x15
            p |= u32::from(rd(nor, stores, fx, cmd_off.wrapping_add(0x2C))) << 8; // 0x16
            let q = cmd_off.wrapping_add(p.wrapping_mul(2));
            if rd(nor, stores, fx, q) == 0x0050
                && rd(nor, stores, fx, q.wrapping_add(2)) == 0x0052
                && rd(nor, stores, fx, q.wrapping_add(4)) == 0x0049
            {
                id.ext = rd(nor, stores, fx, q.wrapping_add(0x7A));
            }
            wr(nor, stores, fx, cmd_off, INTEL_READ_ARRAY);
        }
        return (1, id);
    }

    // AMD/JEDEC, the first unlock pair: byte 0xAAA / 0x554 (RAM 0x06B2) [C].
    wr(nor, stores, fx, cmd_off, INTEL_READ_ARRAY);
    wr(nor, stores, fx, cmd_off.wrapping_add(0x0AAA), AMD_UNLOCK1);
    wr(nor, stores, fx, cmd_off.wrapping_add(0x0554), AMD_UNLOCK2);
    wr(nor, stores, fx, cmd_off.wrapping_add(0x0AAA), AMD_AUTOSELECT);
    if rd(nor, stores, fx, cmd_off) != a0 || rd(nor, stores, fx, cmd_off.wrapping_add(2)) != a1 {
        id.mfr = rd(nor, stores, fx, cmd_off);
        id.dev = rd(nor, stores, fx, cmd_off.wrapping_add(2));
        id.ext = rd(nor, stores, fx, cmd_off.wrapping_add(6)); // word 3 [C]
        wr(nor, stores, fx, cmd_off, AMD_RESET);
        return (1, id);
    }

    // AMD/JEDEC, the alternate pair: byte 0xAAAA / 0x5554; a part answering only here gets ext = 0, the
    // firmware's own choice (RAM 0x0714) [C].
    wr(nor, stores, fx, cmd_off.wrapping_add(0xAAAA), AMD_UNLOCK1);
    wr(nor, stores, fx, cmd_off.wrapping_add(0x5554), AMD_UNLOCK2);
    wr(nor, stores, fx, cmd_off.wrapping_add(0xAAAA), AMD_AUTOSELECT);
    if rd(nor, stores, fx, cmd_off) != a0 || rd(nor, stores, fx, cmd_off.wrapping_add(2)) != a1 {
        id.mfr = rd(nor, stores, fx, cmd_off);
        id.dev = rd(nor, stores, fx, cmd_off.wrapping_add(2));
        id.ext = 0;
        wr(nor, stores, fx, cmd_off, AMD_RESET);
        return (1, id);
    }

    wr(nor, stores, fx, cmd_off, INTEL_READ_ARRAY);
    (0, NorJedec::default())
}
