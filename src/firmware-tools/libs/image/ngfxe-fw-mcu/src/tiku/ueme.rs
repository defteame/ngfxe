// SPDX-License-Identifier: MPL-2.0

//! The power chip's slot table in a decrypted TIKU image: the access layer's map from a register's slot number to the
//! CBUS device, the register's address there, its width, how it is reached.
//!
//! What the layer does \[C:fw: the 6230's 03.14, 04.44 and 05.50; the boot block's read and write accessors\]: every
//! power-chip register the software names is a *slot*: the accessors bound the slot by the table's length, look its
//! entry up, and pass the CBUS master the device (1 below a split slot, 2 from it), the register's address and its
//! width in bits less one. An entry's access says how: [`Access::ReadOnly`] (a write traps), [`Access::Shadowed`] (a
//! read is answered from a RAM copy, its entry's shadow index; a write goes to the chip), [`Access::ReadWrite`] (both
//! over the bus), [`Access::WriteOnly`] (a write does not read the register first). An empty entry is a slot no
//! register has.
//!
//! Two forms of one table: the line up to 04.44 packs an entry into a word (the width less one in bits 0–4, the access
//! in bits 5–7, the shadow index in bits 8–12, the address in bits 13–18) and splits the devices at slot `0x25` of 56;
//! 05.50 gives an entry four bytes in that order and splits at `0x30` of 66 \[C:fw\].
//!
//! Found from the accessors' code: a Thumb `LDR` of the table's address from a literal, after a `CMP` of the slot with
//! the table's length and a branch below it, and before a `CMP` of the slot with the split. The table is taken when
//! each of its entries is empty or of one form: a width of 8 or 16 bits, an access of 1 to 4.

use alloc::vec::Vec;

use super::Le;
use crate::thumb;

/// The fewest entries with a register a table needs.
pub const MIN_DEFINED: usize = 16;
/// The halfwords looked at before an accessor's load for the bound, and after it for the split.
const REACH: usize = 16;

/// How an entry's register is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Access {
    /// Read over the bus; a write traps.
    ReadOnly,
    /// Read from its RAM shadow; written over the bus.
    Shadowed,
    /// Read and written over the bus.
    ReadWrite,
    /// Written without reading it first.
    WriteOnly,
}

impl Access {
    /// The access of code `c` (1 to 4).
    #[must_use]
    pub const fn of(c: u8) -> Option<Access> {
        match c {
            1 => Some(Access::ReadOnly),
            2 => Some(Access::Shadowed),
            3 => Some(Access::ReadWrite),
            4 => Some(Access::WriteOnly),
            _ => None,
        }
    }

    /// Its code in the table.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Access::ReadOnly => 1,
            Access::Shadowed => 2,
            Access::ReadWrite => 3,
            Access::WriteOnly => 4,
        }
    }
}

/// The table's entry form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    /// A word of bit fields (the line up to 04.44).
    Packed,
    /// Four bytes (05.50).
    Bytes,
}

/// A slot with a register.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Slot {
    /// The slot number.
    pub slot: u8,
    /// The CBUS device: 1 or 2.
    pub device: u8,
    /// The register's address on its device.
    pub address: u8,
    /// Its width in bits.
    pub bits: u8,
    /// How it is reached.
    pub access: Access,
    /// Its RAM shadow's index (the entry's field; meaningful for [`Access::Shadowed`]).
    pub shadow: u8,
}

/// The slot table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotTable {
    /// The image offset of slot 0.
    pub at: u32,
    /// Its form.
    pub form: Form,
    /// Its slots: the accessors' bound.
    pub count: u8,
    /// The first slot of device 2.
    pub split: u8,
    /// The slots with a register, in slot order.
    pub slots: Vec<Slot>,
}

/// Entry `k` of a table at `at` in `form`: `None` when it is of neither shape, `Some(None)` when empty.
fn entry(le: &Le<'_>, at: usize, form: Form, k: usize) -> Option<Option<(u8, u8, u8, u8)>> {
    let o = at.checked_add(k.checked_mul(4)?)?;
    let w = le.u32(o)?;
    if w == 0 {
        return Some(None);
    }
    let [b0, b1, b2, b3] = w.to_le_bytes();
    // (width less one, access, shadow, address)
    let (wm1, access, shadow, address) = match form {
        Form::Bytes => (b0, b1, b2, b3),
        Form::Packed => {
            if w >> 19 != 0 {
                return None;
            }
            let f = |shift: u32, mask: u32| u8::try_from((w >> shift) & mask).unwrap_or(u8::MAX);
            (f(0, 0x1F), f(5, 7), f(8, 0x1F), f(13, 0x3F))
        }
    };
    let ok = matches!(wm1, 7 | 15) && Access::of(access).is_some() && shadow < 32 && address < 64;
    ok.then_some(Some((wm1, access, shadow, address)))
}

/// The table at `at` read in `form` for `count` slots split at `split`, when every entry has a shape and at least
/// [`MIN_DEFINED`] have a register.
fn read(le: &Le<'_>, at: usize, form: Form, count: u8, split: u8) -> Option<SlotTable> {
    let mut slots = Vec::new();
    for k in 0..count {
        if let Some((wm1, access, shadow, address)) = entry(le, at, form, usize::from(k))? {
            slots.push(Slot {
                slot: k,
                device: if k < split { 1 } else { 2 },
                address,
                bits: wm1.saturating_add(1),
                access: Access::of(access)?,
                shadow,
            });
        }
    }
    (slots.len() >= MIN_DEFINED).then_some(SlotTable {
        at: u32::try_from(at).ok()?,
        form,
        count,
        split,
        slots,
    })
}

/// The slot table.
#[must_use]
pub fn slots(image: &[u8]) -> Option<SlotTable> {
    let le = Le(image);
    let half = |at: usize| le.u16(at);
    let mut found: Option<SlotTable> = None;
    let mut pc = 0usize;
    while pc.saturating_add(2) <= le.len() {
        let at = pc;
        pc = pc.saturating_add(2);
        let Some(h) = half(at) else { break };
        // LDR Rt, [PC, #imm8 * 4]
        let Some(lit) = u32::try_from(at).ok().and_then(|va| thumb::ldr_literal(h, va)) else {
            continue;
        };
        let Some(table) = le.u32(lit as usize).map(|t| t as usize) else {
            continue;
        };
        if table & 3 != 0 || table >= le.len() || found.as_ref().is_some_and(|f| f.at as usize == table) {
            continue;
        }
        // the bound: a CMP followed by a branch if lower (BCC), before the load
        let bound = (1..=REACH).find_map(|k| {
            let c = at.checked_sub(k.checked_mul(2)?)?;
            let (rn, imm) = thumb::cmp_imm(half(c)?)?;
            thumb::is_bcc(half(c.checked_add(2)?)?).then_some((rn, imm))
        });
        let Some((rn, count)) = bound else { continue };
        // the split: a CMP of the same register with a smaller immediate, after the load
        let split = (1..=REACH).find_map(|k| {
            let (r, imm) = thumb::cmp_imm(half(at.checked_add(k.checked_mul(2)?)?)?)?;
            (r == rn && imm > 0 && imm < count).then_some(imm)
        });
        let Some(split) = split else { continue };
        let t = [Form::Bytes, Form::Packed]
            .into_iter()
            .find_map(|form| read(&le, table, form, count, split));
        if let Some(t) = t
            && found.as_ref().is_none_or(|f| t.slots.len() > f.slots.len())
        {
            found = Some(t);
        }
    }
    found
}
