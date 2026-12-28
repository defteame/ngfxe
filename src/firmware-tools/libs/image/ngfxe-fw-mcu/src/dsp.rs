// SPDX-License-Identifier: MPL-2.0

//! The DSP image every DCT-4 MCU image carries: its region, the Lead3's 32-entry vector table and each vector's class,
//! the program and data views of the flash, and the reset handler's work (its copy, zero-fill and paint tables, the C
//! runtime's initialisation records, `IVPD`/`IVPH` and `main`), read by walking the handler's own code ([`boot`]): no
//! fixed address, no byte pattern.
//!
//! | Fact | Rule | Evidence |
//! |---|---|---|
//! | the region | `0x01000104` to the byte before the MCU entry | 30/30 images \[C\] |
//! | the vector table | a halfword (the table's byte count, `0x00FE`) at `0x01000104`, then 32 records of 8 bytes: a first byte (the stack-mode byte of the reset vector; `0x6A` in every image), a 24-bit target, four filler bytes | 30/30 \[C\]; the record layout SPRU371F §5.2 \[C:doc\] |
//! | the later form | a list of sections the MCU unpacks, then the vectors from `0x0100010C` ([`late`]) | the Series 30 builds \[C\] |
//! | the program view | DSP program byte `0x800000 + (flash - 0x01000000)`: the flash executed in place | the copy table's own sources \[C\] |
//! | the data view | DSP data word `0x400000 + (flash - 0x01000000) / 2`, most significant byte first | the handler reads its tables there \[C\] |
//! | the copied sections | the reset handler's copy table: `(src, dst, len)` records of three 32-bit words, program byte addresses and a byte count | [`boot`] |
//!
//! Every value here is an address, a length, a count or a class (public); no firmware byte is kept or returned.

pub mod boot;
pub mod code;
pub mod late;
pub mod mailbox;
pub(crate) mod walk;

use alloc::vec::Vec;

use ngfxe_bytes::endian::be_u16;
use ngfxe_isa_c55x::decode::{Form, decode};

use crate::facts::DCT4_LINK_BASE;

pub use boot::{Boot, BootError, Fill, Range, Section};
pub use mailbox::{Mailbox, mailbox};

/// Where the DSP region starts in flash: the vector table's byte count, then the table \[C\].
pub const REGION_START: u32 = 0x0100_0104;
/// The first vector record \[C\].
pub const VECTORS_AT: u32 = 0x0100_0106;
/// The vectors (SPRU371F §5.2: 32 interrupt vectors) \[C:doc\].
pub const N_VECTORS: usize = 32;
/// One vector record's bytes (SPRU371F §5.2) \[C:doc\].
pub const VECTOR_BYTES: u32 = 8;
/// The DSP program byte address of flash `0x01000000` \[C\].
pub const PROGRAM_BASE: u32 = 0x0080_0000;
/// The DSP data word address of flash `0x01000000` \[C\].
pub const DATA_BASE: u32 = 0x0040_0000;

/// The DSP program byte address at which the flash executed in place holds flash byte `flash` (32-bit arithmetic).
#[must_use]
pub const fn program_of_flash(flash: u32) -> u32 {
    flash.wrapping_sub(DCT4_LINK_BASE).wrapping_add(PROGRAM_BASE)
}

/// The flash byte that the flash executed in place shows at DSP program byte address `prog` (32-bit arithmetic).
#[must_use]
pub const fn flash_of_program(prog: u32) -> u32 {
    prog.wrapping_sub(PROGRAM_BASE).wrapping_add(DCT4_LINK_BASE)
}

/// The flash byte of DSP data word `word`'s most significant byte (32-bit arithmetic).
#[must_use]
pub const fn flash_of_word(word: u32) -> u32 {
    word.wrapping_sub(DATA_BASE)
        .wrapping_mul(2)
        .wrapping_add(DCT4_LINK_BASE)
}

/// [`flash_of_word`] where it is an address: `None` for a word below [`DATA_BASE`] or a byte past 4 GiB.
#[must_use]
pub fn checked_flash_of_word(word: u32) -> Option<u32> {
    word.checked_sub(DATA_BASE)?.checked_mul(2)?.checked_add(DCT4_LINK_BASE)
}

/// The DSP region of an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Region {
    /// Its first flash byte ([`REGION_START`]).
    pub start: u32,
    /// One past its last flash byte: the MCU entry.
    pub end: u32,
    /// The vector table's byte count: the halfword at its start, or in the later form the one before the vectors.
    pub table_bytes: u16,
    /// The first vector record: [`VECTORS_AT`], or [`late::VECTORS_AT`].
    pub vectors_at: u32,
    /// In the later form, the DSP program address of the list of sections the MCU unpacks ([`late`]).
    pub late_list: Option<u32>,
}

impl Region {
    /// Its length in bytes.
    #[must_use]
    pub const fn len(&self) -> u32 {
        self.end.saturating_sub(self.start)
    }

    /// Whether it is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The program byte addresses it covers, `[lo, hi)`: the flash executed in place.
    #[must_use]
    pub const fn program(&self) -> (u32, u32) {
        (program_of_flash(self.start), program_of_flash(self.end))
    }
}

/// What a vector's target does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VectorClass {
    /// Vector 0: the reset handler.
    Reset,
    /// A handler: its first instruction is not the start of a stub.
    Live,
    /// No-operations and a return from interrupt (`NOP; NOP; RETI`): nothing is handled.
    Stub,
    /// The target is in no copied section and outside the flash executed in place.
    Unmapped,
    /// The target's first instruction does not decode.
    Undecoded,
}

/// A vector record's fields as its bytes give them, most significant first (SPRU371F §5.2) \[C:doc\]: DCT-4's, and
/// each TIKU DSP's reset vector ([`crate::tiku::dsp`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VectorRecord {
    /// The first byte: for the reset vector, the stack-mode byte.
    pub first: u8,
    /// The 24-bit program address of the handler.
    pub target: u32,
    /// The four filler bytes.
    pub filler: [u8; 4],
}

/// The vector record of the [`VECTOR_BYTES`] bytes `r`.
#[must_use]
pub const fn vector_record(r: [u8; 8]) -> VectorRecord {
    let [first, t0, t1, t2, p0, p1, p2, p3] = r;
    VectorRecord {
        first,
        target: (t0 as u32) << 16 | (t1 as u32) << 8 | t2 as u32,
        filler: [p0, p1, p2, p3],
    }
}

/// One vector record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Vector {
    /// Its number, 0–31.
    pub index: u8,
    /// The flash address of its record.
    pub at: u32,
    /// The record's first byte: for vector 0 its bits 31..28 select the stack configuration (SPRU371F §4.2) \[C:doc\].
    pub first: u8,
    /// The 24-bit program address of the handler.
    pub target: u32,
    /// What the target does.
    pub class: VectorClass,
}

/// Why no DSP image was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DspError {
    /// The image has no decodable MCU entry, so the region's end is unknown.
    #[error("no MCU entry: the DSP region's end is unknown")]
    NoEntry,
    /// The entry lies before the end of the vector table, or past the image.
    #[error("the MCU entry {0:#010X} leaves no room for a DSP region")]
    Region(u32),
    /// The vector table's byte count is not 32 records' worth.
    #[error("the vector table's byte count is {0:#06X}, not 32 records")]
    TableBytes(u16),
    /// The reset handler could not be read.
    #[error("the reset handler: {0}")]
    Boot(BootError),
}

/// Where a DSP sees the flash its program lies in, and what is in its memory before its reset handler runs: DCT-4's
/// flash executed in place ([`Place::DCT4`]), or a program the MCU partly copies and the DSP reads through a window of
/// its own (`crate::wd2::dsp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    /// The flash address of the image's first byte.
    pub link: u32,
    /// The DSP program byte address of flash `link`.
    pub program: u32,
    /// The DSP data word address of flash `link`.
    pub data: u32,
    /// A block the MCU copies to the DSP's memory before its release, there at the reset: `(program byte, flash, len)`.
    pub copied: Option<(u32, u32, u32)>,
    /// Whether the walk follows a call into a section the handler copied from the flash window before it, as the DSP
    /// runs it (DCT-4's walk keeps such a call opaque).
    pub follow_copies: bool,
}

impl Place {
    /// DCT-4's: the flash executed in place at program byte `0x800000`, data word `0x400000`.
    pub const DCT4: Place = Place {
        link: DCT4_LINK_BASE,
        program: PROGRAM_BASE,
        data: DATA_BASE,
        copied: None,
        follow_copies: false,
    };

    /// The flash byte of DSP data word `word`'s most significant byte, where it is an address.
    #[must_use]
    pub fn flash_of_word(&self, word: u32) -> Option<u32> {
        word.checked_sub(self.data)?.checked_mul(2)?.checked_add(self.link)
    }

    /// The flash byte the window shows at DSP program byte `prog`.
    #[must_use]
    pub const fn flash_of_program(&self, prog: u32) -> u32 {
        prog.wrapping_sub(self.program).wrapping_add(self.link)
    }

    /// The DSP program byte at which the window shows flash byte `flash`.
    #[must_use]
    pub const fn program_of_flash(&self, flash: u32) -> u32 {
        flash.wrapping_sub(self.link).wrapping_add(self.program)
    }
}

/// The flash an image presents to the DSP: the region, program bytes (the flash executed in place and the sections the
/// reset handler copies) and data words (the flash window), by the image's [`Place`].
#[derive(Clone, Copy, Debug)]
pub struct Flash<'a> {
    image: &'a [u8],
    region: Region,
    place: Place,
}

impl<'a> Flash<'a> {
    /// The DSP region of `image` (an MCU image or a die linked at `0x01000000`).
    ///
    /// # Errors
    /// [`DspError::NoEntry`], [`DspError::Region`], [`DspError::TableBytes`].
    pub fn of(image: &'a [u8]) -> Result<Flash<'a>, DspError> {
        // the program's span (the region rule), then the vector table's byte count
        let (_, entry) = code::program_span(image)?;
        let off = REGION_START.wrapping_sub(DCT4_LINK_BASE) as usize;
        let table_bytes = be_u16(image, off).ok_or(DspError::Region(entry))?;
        // the count covers the 32 records of 8 bytes less the last two bytes (the MCU copies it into its 256-byte boot
        // window): 0x00FE in 30/30 images [C]; the later form starts with the address of its list instead
        let (table_bytes, vectors_at, late_list) =
            if table_bytes == (VECTOR_BYTES.wrapping_mul(N_VECTORS as u32).wrapping_sub(2)) as u16 {
                (table_bytes, VECTORS_AT, None)
            } else if let Some(list) = late::list_of(image) {
                (late::VECTOR_BYTES, late::VECTORS_AT, Some(list))
            } else {
                return Err(DspError::TableBytes(table_bytes));
            };
        Ok(Flash {
            image,
            region: Region {
                start: REGION_START,
                end: entry,
                table_bytes,
                vectors_at,
                late_list,
            },
            place: Place::DCT4,
        })
    }

    /// The flash of `image`, its program in `region` and seen by the DSP as `place` says; `image` holds the bytes in the
    /// DSP's order, each data word most significant byte first, from flash `place.link`.
    #[must_use]
    pub const fn placed(image: &'a [u8], region: Region, place: Place) -> Flash<'a> {
        Flash { image, region, place }
    }

    /// Where the DSP sees it.
    #[must_use]
    pub const fn place(&self) -> Place {
        self.place
    }

    /// The program byte addresses the region covers, `[lo, hi)`, through the window.
    #[must_use]
    pub const fn program(&self) -> (u32, u32) {
        (
            self.place.program_of_flash(self.region.start),
            self.place.program_of_flash(self.region.end),
        )
    }

    /// The region.
    #[must_use]
    pub const fn region(&self) -> Region {
        self.region
    }

    /// The image bytes from flash address `flash` to the end of the region.
    #[must_use]
    pub fn at_flash(&self, flash: u32) -> Option<&'a [u8]> {
        if flash < self.region.start || flash >= self.region.end {
            return None;
        }
        let lo = flash.wrapping_sub(self.place.link) as usize;
        let hi = self.region.end.wrapping_sub(self.place.link) as usize;
        self.image.get(lo..hi)
    }

    /// The code at program byte address `prog` as the DSP finds it before its handler copies anything: the block the
    /// MCU copied, where the place has one, else the flash executed in place.
    #[must_use]
    pub fn code_xip(&self, prog: u32) -> Option<&'a [u8]> {
        // the block the MCU copied, in the DSP's memory from its reset
        if let Some((dst, src, len)) = self.place.copied
            && prog >= dst
            && prog.wrapping_sub(dst) < len
        {
            let off = prog.wrapping_sub(dst);
            return self
                .at_flash(src.wrapping_add(off))
                .map(|b| b.get(..len.wrapping_sub(off) as usize).unwrap_or(b));
        }
        let (lo, hi) = self.program();
        if prog < lo || prog >= hi {
            return None;
        }
        self.at_flash(self.place.flash_of_program(prog))
    }

    /// The data word at data word address `word`, if it lies in the region's flash window.
    #[must_use]
    pub fn word(&self, word: u32) -> Option<u16> {
        be_u16(self.at_flash(self.place.flash_of_word(word)?)?, 0)
    }

    /// The 32 vector records, unclassified ([`VectorClass::Unmapped`] until [`classify`] runs).
    #[must_use]
    pub fn vectors(&self) -> Vec<Vector> {
        (0..N_VECTORS as u8)
            .map(|i| {
                let at = self
                    .region
                    .vectors_at
                    .wrapping_add(VECTOR_BYTES.wrapping_mul(u32::from(i)));
                // a record the region cuts short reads 0 past its end
                let r = self.at_flash(at).unwrap_or(&[]);
                let rec = vector_record(core::array::from_fn(|k| r.get(k).copied().unwrap_or(0)));
                Vector {
                    index: i,
                    at,
                    first: rec.first,
                    target: rec.target,
                    class: VectorClass::Unmapped,
                }
            })
            .collect()
    }
}

/// The program view once the reset handler's sections are known: a program address → the flash bytes that hold it,
/// and in the later form the sections the MCU unpacks, their bytes held here.
#[derive(Clone, Debug)]
pub struct Program<'a> {
    flash: Flash<'a>,
    sections: Vec<Section>,
    unpacked: Vec<late::Unpacked>,
}

impl<'a> Program<'a> {
    /// The view of `flash` with `sections` copied, and in the later form its list's sections unpacked (none where the
    /// list does not unpack).
    #[must_use]
    pub fn new(flash: Flash<'a>, sections: &[Section]) -> Program<'a> {
        let unpacked = flash
            .region
            .late_list
            .and_then(|list| late::sections(flash.image, list))
            .unwrap_or_default();
        Program {
            flash,
            sections: sections.to_vec(),
            unpacked,
        }
    }

    /// [`Program::new`] over `boot`'s copied sections, with the sections its handler's DSP unpacks itself
    /// ([`Boot::unpacked`]).
    #[must_use]
    pub fn of(flash: Flash<'a>, boot: &Boot) -> Program<'a> {
        let mut p = Program::new(flash, &boot.sections);
        p.unpacked.extend(boot.unpacked.iter().cloned());
        p
    }

    /// The sections the MCU unpacks (the later form) and those the DSP unpacks itself, at their DSP byte addresses.
    #[must_use]
    pub fn unpacked(&self) -> &[late::Unpacked] {
        &self.unpacked
    }

    /// The flash program address holding run-time program address `prog`: its section's source, or `prog` itself when
    /// the flash executes it in place. A copied section wins over the flash window (they never overlap: every
    /// destination lies below `0x800000` or in the top bank, past the DSP region's end, `boot`'s check). A byte the MCU
    /// unpacked (the later form) has no flash byte of its own, packed as its source is: it is `prog` itself, its
    /// run-time address, which lies outside the flash window, so a set of flash addresses keeps it apart.
    #[must_use]
    pub fn to_flash(&self, prog: u32) -> Option<u32> {
        if self
            .unpacked
            .iter()
            .any(|u| prog.checked_sub(u.dst).is_some_and(|k| (k as usize) < u.bytes.len()))
        {
            return Some(prog);
        }
        for s in &self.sections {
            if prog >= s.dst && prog.wrapping_sub(s.dst) < s.len {
                return Some(s.src.wrapping_add(prog.wrapping_sub(s.dst)));
            }
        }
        let (lo, hi) = self.flash.program();
        (prog >= lo && prog < hi).then_some(prog)
    }

    /// The bytes at run-time program address `prog`, to the end of its section or of the flash window. A section the
    /// MCU unpacked wins over both.
    #[must_use]
    pub fn code(&self, prog: u32) -> Option<&[u8]> {
        for u in &self.unpacked {
            if let Some(b) = prog.checked_sub(u.dst).and_then(|k| u.bytes.get(k as usize..))
                && !b.is_empty()
            {
                return Some(b);
            }
        }
        for s in &self.sections {
            if prog >= s.dst && prog.wrapping_sub(s.dst) < s.len {
                let src = s.src.wrapping_add(prog.wrapping_sub(s.dst));
                let left = s.len.wrapping_sub(prog.wrapping_sub(s.dst)) as usize;
                return self.flash.code_xip(src).map(|b| b.get(..left).unwrap_or(b));
            }
        }
        self.flash.code_xip(prog)
    }

    /// The flash view.
    #[must_use]
    pub const fn flash(&self) -> Flash<'a> {
        self.flash
    }

    /// The sections.
    #[must_use]
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }
}

/// Classifies each vector from its target's code: vector 0 [`VectorClass::Reset`]; a run of `NOP`/`NOP_16` ending in
/// `RETI` a [`VectorClass::Stub`]; anything else that decodes [`VectorClass::Live`].
pub fn classify(vectors: &mut [Vector], program: &Program<'_>) {
    for v in vectors.iter_mut() {
        v.class = if v.index == 0 {
            VectorClass::Reset
        } else {
            class_of(program, v.target)
        };
    }
}

fn class_of(program: &Program<'_>, target: u32) -> VectorClass {
    let Some(code) = program.code(target) else {
        return VectorClass::Unmapped;
    };
    let mut at = 0usize;
    let mut first = true;
    // a stub is at most a few no-operations before its return
    for _ in 0..8 {
        let Some(rest) = code.get(at..) else {
            return VectorClass::Undecoded;
        };
        let i = decode(rest);
        let Form::Known(_) = i.form else {
            return if first {
                VectorClass::Undecoded
            } else {
                VectorClass::Live
            };
        };
        first = false;
        let syntax = i.row().map_or("", |r| r.syntax);
        match syntax {
            "NOP" | "NOP_16" => at = at.saturating_add(usize::from(i.len)),
            "RETI" => return VectorClass::Stub,
            _ => return VectorClass::Live,
        }
    }
    VectorClass::Live
}

/// The DSP image of an MCU image: region, vectors, the reset handler's work.
#[derive(Clone, Debug)]
pub struct DspImage {
    /// The region.
    pub region: Region,
    /// The 32 vectors, classified.
    pub vectors: Vec<Vector>,
    /// What the reset handler does.
    pub boot: Boot,
}

/// Reads the DSP image of `image` (an MCU image or a die): the region, the vectors, the reset handler walked from
/// vector 0, the vectors classified through the sections it copies.
///
/// # Errors
/// [`DspError`].
pub fn dsp_image(image: &[u8]) -> Result<DspImage, DspError> {
    let flash = Flash::of(image)?;
    let mut vectors = flash.vectors();
    let reset = vectors.first().map_or(0, |v| v.target);
    let boot = boot::read(&flash, reset, &boot::Limits::DEFAULT).map_err(DspError::Boot)?;
    let program = Program::of(flash, &boot);
    classify(&mut vectors, &program);
    Ok(DspImage {
        region: flash.region(),
        vectors,
        boot,
    })
}
