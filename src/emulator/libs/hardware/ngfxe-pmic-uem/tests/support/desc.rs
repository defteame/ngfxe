// SPDX-License-Identifier: MPL-2.0

//! The firmware's addressing layer, descriptors and the power-on table: a reconstruction of the firmware's driver that
//! the device tests drive the model with. It is not part of the model; the node reaches the UEM by wire register
//! through CBUS.
//!
//! The firmware passes `descriptor = (index << 16) | mask` to `hw_uem_read`/`hw_uem_write`; the index is a row of the
//! `uem_bits[]` table, which gives the wire register, the transfer width and the access class. Indices `0x20..0x24` are
//! second views of wire registers `0x11/0x12/0x13/0x1A/0x1B`, so the boot table's last entry, `0x002400FF := 0x38`,
//! sets wire register 0x1B to 0x38; there is no wire register 0x24 \[C\].
//!
//! The tables are the firmware's, so they are not here. The decode and the boot-table walk are code ([`Desc::decode`],
//! [`apply_poweron_table`]); a test hands the tables in (`ngfxe-fw mcu tables` prints them, found by `ngfxe-fw-mcu`'s
//! `uem`; no product code passes them to the model). `uem_bits[]` is at `0x016BB428` and `hw_uem_init`'s table at
//! `0x016E0DAC` in 04.08 (`0x015C2CC4` for the 6610i's 03.10) \[C\].

use ngfxe_emu_core::{AccessCtx, Ctx, EffectSink, ResultCode};
use ngfxe_pmic_uem::{CBUS_DEVICE, Transfer, Uem, UemPorts};

/// One row of `uem_bits[]`, decoded: `bits = (w >> 27) + 1`, `rw = (w >> 24) & 7`, `shadow = (w >> 19) & 0x1F`,
/// `reg = (w >> 13) & 0x3F`; 7250-03.12's code spells the shifts out \[C\].
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) struct Desc {
    /// The transfer width in bits: the stored field plus one.
    pub(crate) bits: u8,
    /// The access class as the driver records it ([`rw`]).
    pub(crate) rw: u8,
    /// The driver's shadow slot (not device state).
    pub(crate) shadow: u8,
    /// The wire register.
    pub(crate) reg: u8,
}

impl Desc {
    /// Decodes one packed row.
    #[must_use]
    pub(crate) const fn decode(w: u32) -> Desc {
        Desc {
            bits: ((w >> 27) & 0x1F) as u8 + 1,
            rw: ((w >> 24) & 0x07) as u8,
            shadow: ((w >> 19) & 0x1F) as u8,
            reg: ((w >> 13) & 0x3F) as u8,
        }
    }
}

/// The driver's access classes: how the driver uses each register [C: out of the ARM image].
pub(crate) mod rw {
    /// The null dummy at index 0.
    pub(crate) const NONE: u8 = 0;
    /// Read-only.
    pub(crate) const RO: u8 = 1;
    /// Write-only with a driver-side shadow.
    pub(crate) const WO_SH: u8 = 2;
    /// Read-write.
    pub(crate) const RW: u8 = 3;
    /// Write-only, no shadow; reads still reach the bus.
    pub(crate) const WO: u8 = 4;
}

/// A descriptor's table index.
#[must_use]
pub(crate) const fn desc_index(descriptor: u32) -> u16 {
    (descriptor >> 16) as u16
}

/// A descriptor's bit mask inside the register.
#[must_use]
pub(crate) const fn desc_mask(descriptor: u32) -> u16 {
    (descriptor & 0xFFFF) as u16
}

/// One row of `hw_uem_init`'s boot table: `{u32 descriptor; u16 value; u16 pad}`, walked until the descriptor reads
/// zero \[C\].
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) struct InitEntry {
    /// The descriptor, `(index << 16) | mask`.
    pub(crate) descriptor: u32,
    /// The value, shifted into the mask by the driver.
    pub(crate) value: u16,
}

/// Count trailing zeros of a non-zero 16-bit mask, as `hw_uem_write`'s shift loop does (`0x0134D63A`); 0 for 0.
#[must_use]
pub(crate) const fn ctz16(mask: u16) -> u8 {
    if mask == 0 {
        return 0;
    }
    mask.trailing_zeros() as u8
}

/// Replays `hw_uem_init`'s boot table through the CBUS write path, decoding each descriptor the way `hw_uem_write`
/// does: `table` and `desc` (the `uem_bits[]` rows as packed words) are the caller's, read from an image. Every entry
/// must be write-only with a driver-side shadow, whose shadow the driver cleared first, so the merge is
/// `value << ctz(mask)` masked.
///
/// # Errors
///
/// [`ResultCode::ErrFormat`] for an index past `desc` or an empty mask (`hw_uem_write` asserts both);
/// [`ResultCode::ErrUnsupported`] for an entry that is not `WO_SH`. The entries before it were applied.
#[allow(
    clippy::too_many_arguments,
    reason = "the CBUS write path's context, sink, ports and origin, plus the two firmware tables"
)]
pub(crate) fn apply_poweron_table<S, P>(
    u: &mut Uem,
    cx: &mut Ctx,
    sink: &mut S,
    ports: &mut P,
    origin: &AccessCtx,
    table: &[InitEntry],
    desc: &[u32],
) -> Result<(), ResultCode>
where
    S: EffectSink + ?Sized,
    P: UemPorts + ?Sized,
{
    for e in table {
        let idx = desc_index(e.descriptor);
        let mask = desc_mask(e.descriptor);
        let Some(&w) = desc.get(usize::from(idx)) else {
            return Err(ResultCode::ErrFormat);
        };
        if mask == 0 {
            return Err(ResultCode::ErrFormat);
        }
        let d = Desc::decode(w);
        if d.rw != rw::WO_SH {
            return Err(ResultCode::ErrUnsupported);
        }
        let merged = (u32::from(e.value) << ctz16(mask)) & u32::from(mask);
        let t = Transfer {
            origin: *origin,
            device: CBUS_DEVICE,
            reg: d.reg,
            bits: d.bits,
        };
        u.cbus_write(cx, sink, ports, &t, merged);
    }
    Ok(())
}
