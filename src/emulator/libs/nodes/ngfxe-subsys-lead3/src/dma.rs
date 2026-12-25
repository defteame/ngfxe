// SPDX-License-Identifier: MPL-2.0

//! The words of the megacell's DMA. The model (`ngfxe_ip_lead3::dma`) holds the registers and times a transfer; at its
//! end the node moves the words here, through the DSP's memory view, and completes it.
//!
//! The words move as a device's write \[S\]: through the stores, without the DSP's counts, stalls or observers. Each
//! write marks its store ([`Stores::mark_dirty`]), as a bus write does. A word the view does not map or may not write
//! (the flash window) is refused and counted, and the transfer still completes \[S: the DMA's error bits and the bus
//! error are not modelled\]. A die that answers its status gives its array \[S\].

use ngfxe_emu_bus::{Stores, words};
use ngfxe_ip_lead3::dma::Transfer;

use crate::instance::{Lead3Instance, MEM};

/// What a transfer's words came to.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Moved {
    /// Words moved.
    pub moved: u64,
    /// Words with no place to read or to write.
    pub refused: u64,
    /// Whether one went into memory another master reaches: such a write ends the quiet window.
    pub shared: bool,
}

/// Moves transfer `t`'s words through `d`'s memory view, first to last. `le` says which program bytes lie in a store of
/// a little-endian MCU's halfwords (a data word is the MCU's halfword there, as for `crate::bus::read_le`), and `wrote`
/// is told the program byte of each word written.
pub fn carry(
    d: &mut Lead3Instance,
    stores: &mut Stores,
    t: &Transfer,
    le: impl Fn(u32) -> bool,
    mut wrote: impl FnMut(&mut Lead3Instance, u32),
) -> Moved {
    let mut m = Moved::default();
    if t.src.is_none() || t.dst.is_none() {
        m.refused = u64::from(t.count);
        return m;
    }
    for k in 0..u32::from(t.count) {
        let (from, to) = t.word(k);
        let v = from.and_then(|w| read(d, stores, words::byte_of(w), &le));
        let to = to.map(words::byte_of);
        match v.zip(to).and_then(|(v, b)| write(d, stores, b, v, &le).map(|s| (b, s))) {
            Some((b, shared)) => {
                m.moved += 1;
                m.shared |= shared;
                wrote(d, b);
            }
            None => m.refused += 1,
        }
    }
    m
}

/// The data word at program byte `b`.
fn read(d: &Lead3Instance, stores: &Stores, b: u32, le: impl Fn(u32) -> bool) -> Option<u16> {
    // the region the DSP's bus last found, tried first
    let r = d.views[MEM].region(d.mem_region_peek(b)?)?;
    let back = r.backing?;
    let at = back.offset.wrapping_add(b - r.base) as usize;
    let two = *stores.bytes(back.store).get(at..)?.first_chunk()?;
    Some(if le(b) {
        u16::from_le_bytes(two)
    } else {
        u16::from_be_bytes(two)
    })
}

/// Writes `v` at program byte `b`: whether another master reaches it, `None` when refused.
fn write(d: &mut Lead3Instance, stores: &mut Stores, b: u32, v: u16, le: impl Fn(u32) -> bool) -> Option<bool> {
    // the region the DSP's bus last found, tried first, then remembered
    let i = d.mem_region(b)?;
    let shared = d.role(i).is_some_and(|x| x.shared());
    let r = d.views[MEM].region(i).filter(|r| r.writable)?;
    let back = r.backing?;
    let off = back.offset.wrapping_add(b - r.base);
    let at = off as usize;
    let to = stores.bytes_mut(back.store).get_mut(at..)?.first_chunk_mut()?;
    *to = if le(b) { v.to_le_bytes() } else { v.to_be_bytes() };
    stores.mark_dirty(back.store, off, 2);
    Some(shared)
}
