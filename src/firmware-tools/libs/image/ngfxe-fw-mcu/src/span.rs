// SPDX-License-Identifier: MPL-2.0

//! The MCU span: where the MCU software ends in an image or a whole die.
//!
//! Why the span comes from the header: the C2 flash digest, the identity and the signature resolver must cover the
//! firmware and nothing else. For a bare MCU image the file's length is the span; a whole 16 MiB die also holds a PPM
//! and a PMM that change from run to run, and a digest over them would move every golden whenever a language pack did.
//! Header `+0xFC` holds the address of the inclusive last MCU byte; for both corpus images `end - base + 1` equals
//! the file length exactly \[C\], so the rule changes nothing for a bare image.
//!
//! Where the laying puts the language pack's window and the permanent memory on a die is the writer's
//! (`ngfxe-fw-write`'s `layout`), which reads this span and the header's PPM base.

/// The MCU header offset of the end pointer (the inclusive last MCU byte).
pub const DIE_HDR_END: usize = 0xFC;

/// How the span was decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpanSource {
    /// Header `+0xFC` lands inside what was loaded: `end - base + 1`.
    EndPointer,
    /// No usable end pointer: everything loaded is taken as firmware.
    Loaded,
}

/// The MCU span of an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct McuSpan {
    /// Bytes of MCU software from the start of the image.
    pub bytes: u32,
    /// How it was decided.
    pub source: SpanSource,
}

impl McuSpan {
    /// The span as a slice of `image` (the image it was taken of): its first [`McuSpan::bytes`], or the whole of it
    /// when it is shorter.
    #[must_use]
    pub fn slice<'a>(&self, image: &'a [u8]) -> &'a [u8] {
        image.get(..self.bytes as usize).unwrap_or(image)
    }
}

/// The bytes of MCU software at the start of an image of which `loaded` bytes were read and whose first `header.len()`
/// bytes are `header`: `end - die_base + 1` when the end pointer at `+0xFC` lands inside `[die_base, die_base +
/// loaded)`, else `loaded`. (`header` may be the whole image, or only its first `0x100` bytes as the launcher reads
/// it.)
#[must_use]
pub fn mcu_bytes(header: &[u8], die_base: u32, loaded: u32) -> McuSpan {
    let whole = McuSpan {
        bytes: loaded,
        source: SpanSource::Loaded,
    };
    // fewer than DIE_HDR_END + 4 bytes loaded: the whole of it (and the header must hold the field)
    if (loaded as usize) < DIE_HDR_END.saturating_add(4) {
        return whole;
    }
    let Some(end) = ngfxe_bytes::endian::be_u32(header, DIE_HDR_END) else {
        return whole;
    };
    match end.checked_sub(die_base) {
        Some(off) if off < loaded => McuSpan {
            bytes: off.wrapping_add(1),
            source: SpanSource::EndPointer,
        },
        _ => whole,
    }
}

/// The MCU span of a whole image in memory loaded at `base` ([`mcu_bytes`] with `loaded` = its length, clamped to
/// `u32`).
#[must_use]
pub fn mcu_span(image: &[u8], base: u32) -> McuSpan {
    mcu_bytes(image, base, u32::try_from(image.len()).unwrap_or(u32::MAX))
}
