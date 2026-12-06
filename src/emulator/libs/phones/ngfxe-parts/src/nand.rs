// SPDX-License-Identifier: MPL-2.0

//! NAND-class parts (L6): a medium a node attaches through a controller or an adapter, never memory the CPU decodes.

use ngfxe_desc::{Fact, NandKind, NandPart};

/// NAND 4347157: 64 Mbit of NAND and its adapter in one package, on the flash interface's chip select 1 beside the
/// NOR. The die sees the adapter's registers and buffers on a NOR-like bus, not the NAND's latches.
pub static NAND_4347157: NandPart = NandPart {
    title: "COMBO ADAPTER + 64M NAND TBGA44",
    nokia_code: Fact::c(4_347_157, crate::tiku::ROW),
    kind: Fact::c(
        NandKind::BehindAdapter,
        "survey:tiku-wd2: the parts list's 'COMBO ADAPTER + 64M NAND'; the schematics' block reaches the die by sixteen \
         multiplexed address and data lines, the NOR's control lines, a ready line, chip select 1 and an interrupt -- \
         no command or address latch line",
    ),
    bytes: Fact::c(0x0080_0000, crate::tiku::ROW),
    model: Fact::Unknown("the node builds ngfxe-part-mem's NAND adapter itself; no model key names it"),
};
