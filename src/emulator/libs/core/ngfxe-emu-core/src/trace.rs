// SPDX-License-Identifier: MPL-2.0

//! The MMIO trace record: what the DR4T trace (`--trace`) holds, one per access that reached a device or wrote memory,
//! and one per OSMO message closed. The file format (header, framing, reader) is `ngfxe-emu-instruments`'s. The record
//! lives here because it is written from inside the machine: by the bus observer at each access and by a device from
//! its own callback (the OSMO window). Both go through the context's trace channel, which keeps them in order
//! ([`Effects::trace`](crate::Effects::trace)).

/// The record's tags: the DR4T format's numbers. Reserved ones stay listed so no new tag takes them.
pub mod tag {
    /// An access that reached a device.
    pub const MMIO: u8 = 0;
    /// A write to backed memory (and a write to the NOR while it is not in command mode).
    pub const MEM: u8 = 1;
    /// A fetch (reserved, not written).
    pub const FETCH: u8 = 2;
    /// An interrupt (reserved, not written).
    pub const IRQ: u8 = 3;
    /// An abort (reserved, not written).
    pub const ABORT: u8 = 4;
    /// An OSMO message closed.
    pub const OSMO: u8 = 5;
    /// A note (reserved, not written).
    pub const NOTE: u8 = 6;

    /// Each tag's name, by its number, as `ngfxe trace` prints a record.
    pub const NAMES: [&str; 7] = ["MMIO", "MEM", "FETCH", "IRQ", "ABORT", "OSMO", "NOTE"];
    // every tag named, at its own number
    const _: () = assert!(NAMES.len() == NOTE as usize + 1);
}

/// One trace record (32 bytes little-endian on disk; DR4T version 2 adds the master).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct TraceRec {
    /// The node's time in its ticks (the context's `now`) during the access.
    pub ts: u64,
    /// The access context's pc (the core's r15 during the instruction; 0 for DMA units and the runner's accesses).
    pub pc: u32,
    /// The address.
    pub addr: u32,
    /// The value read or written; for an OSMO record, the message's length.
    pub value: u32,
    /// 1, 2 or 4; 0 for a tag-only record.
    pub size: u8,
    /// A write.
    pub is_write: bool,
    /// The tag ([`tag`]).
    pub tag: u8,
    /// Tag-specific flags (OSMO: the class, `0x80` a model bug, `0x40` truncated).
    pub flags: u8,
    /// Tag-specific: the OSMO channel.
    pub aux: u32,
    /// The link register at the access.
    pub lr: u32,
    /// The bus master whose access it was (the node's table names it): DR4T version 2's column. Version 1 has none
    /// (it holds only the MCU's and the DMA units' accesses) and reads back as the MCU's.
    pub master: crate::access::MasterId,
}
