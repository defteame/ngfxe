// SPDX-License-Identifier: MPL-2.0

//! The UEM driver's two firmware tables, found in the image: `uem_bits[]`, one row per descriptor index that
//! `hw_uem_read`/`hw_uem_write` decode (width, access class, shadow slot, wire register), and `hw_uem_init`'s power-on
//! table, `{u32 descriptor; u16 value; u16 pad}` walked until the descriptor reads zero. `ngfxe-fw mcu tables` prints
//! them. No product code hands them to the PMIC model: the table walker the PMIC crate's tests drive the model with
//! (`ngfxe-pmic-uem`'s `tests/support/desc.rs`) takes rows of this form. No firmware table is in git
//! (`docs/decisions.md#no-firmware-in-git`), so each build's own are read here.
//!
//! How: three landmarks of [`crate::sig::DCT4_UEM`] resolve the PC-relative load of each table's address:
//! [`LDR_BITS_WORD`] or [`LDR_BITS_BYTE`] in `hw_uem_read` (which one resolves gives the [`Layout`]), and
//! [`LDR_BOOT`] in `hw_uem_init`. The load is decoded (Thumb `LDR Rd,[PC,#imm8×4]` reads the word at
//! `((va + 4) & !3) + imm8 × 4`) and the table read at the address that word holds. The row count is the bound the
//! driver checks before the load, `cmp rN,#count` then `bcc` to the load, where the build carries the check; the
//! release builds do not, and there the rows are the ones the power-on table indexes.
//!
//! What the corpus holds \[C: measured on the 30 decrypted images and the six dies\]: word rows in 24 images, 37 of
//! them where the build states its bound; byte rows in 6 (6020-RM30-03.52, RH-20 06.29 and 06.34, RH-30 05.29 to
//! 05.34), 66 where stated, with a seven-bit descriptor index and rows from 48 up on a second CBUS device. Packed, the
//! first 37 rows equal 04.08's as recorded on the reference implementation in every image located. The power-on table
//! equals 04.08's recorded one in 24 images and five of the six dies; 06.29 and 06.34 widen two masks (indexes `0x0F`
//! and `0x24` to `0xFFFF`, the same writes); RH-30 05.x adds a sixteenth entry (index `0x26`) to those, and 6020's
//! sixteen write three second-device rows in place of indexes `0x0A` and `0x17`. 7250-03.12 is not located: its
//! `hw_uem_read` loads an address past the table and subtracts, a shape no landmark takes.

use alloc::vec::Vec;

use ngfxe_bytes::endian::{be_u16, be_u32};

use crate::sig::{SigResult, SigSet, Status};
use crate::thumb;

/// The landmark of `hw_uem_read`'s load of `uem_bits[]` in a build whose rows are packed words.
pub const LDR_BITS_WORD: &str = "uem_bits_ldr_word";
/// The landmark of `hw_uem_read`'s load of `uem_bits[]` in a build whose rows are four bytes.
pub const LDR_BITS_BYTE: &str = "uem_bits_ldr_byte";
/// The landmark of `hw_uem_init`'s load of the power-on table.
pub const LDR_BOOT: &str = "uem_boot_ldr";

/// How far before the load the bound check is looked for, in bytes (the asserting builds put it 8 or 16 bytes
/// before).
pub const BOUND_REACH: u32 = 0x40;
/// The most power-on entries walked before the table is called unterminated (the corpus's longest holds 16).
pub const BOOT_MAX: usize = 64;
/// One power-on entry: `{u32 descriptor; u16 value; u16 pad}`.
pub const BOOT_STRIDE: u32 = 8;
/// In a byte-row build, the first descriptor index on the second CBUS device: `hw_uem_read` passes device 2 from
/// index 48 up \[C: 06.34 `0x0122DFD6`, 6020 `0x010934EE`, RH-30 05.34 `0x012EB7B4`\].
pub const BYTE_DEVICE2_FROM: u16 = 48;

/// How `uem_bits[]` stores a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layout {
    /// One big-endian word: width − 1 in bits 31..27, the access class in 26..24, the shadow slot in 23..19, the wire
    /// register in 18..13 (the form `ngfxe_pmic_uem::Desc::decode` reads). The descriptor index is six bits.
    Word,
    /// Four bytes: width − 1, access class, shadow slot, wire register. The descriptor index is seven bits, and rows
    /// from [`BYTE_DEVICE2_FROM`] up address the second CBUS device.
    Byte,
}

impl Layout {
    /// Its name, as the tools print it (`Word`, `Byte`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Layout::Word => "Word",
            Layout::Byte => "Byte",
        }
    }
}

/// One power-on entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BootEntry {
    /// `(index << 16) | mask`.
    pub descriptor: u32,
    /// The value, shifted into the mask by the driver.
    pub value: u16,
}

/// The two tables of one image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UemTables {
    /// How the image stores the rows.
    pub layout: Layout,
    /// The address of `hw_uem_read`'s load.
    pub bits_ldr: u32,
    /// The address of `uem_bits[]`.
    pub bits_va: u32,
    /// The row count the driver checks before the load, when the build carries the check.
    pub bound: Option<u16>,
    /// The rows in the [`Layout::Word`] form (byte rows packed): `bound` of them, or without a bound the ones the
    /// power-on table indexes.
    pub bits: Vec<u32>,
    /// The address of `hw_uem_init`'s load.
    pub boot_ldr: u32,
    /// The address of the power-on table.
    pub boot_va: u32,
    /// The power-on entries before the terminating zero descriptor.
    pub boot: Vec<BootEntry>,
}

/// Why the tables were not found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UemError {
    /// The set lacks one of the three landmarks.
    #[error("the signature set has no landmark `{name}`")]
    NoLandmark {
        /// The missing name.
        name: &'static str,
    },
    /// Neither `hw_uem_read` load resolved.
    #[error("no uem_bits load resolves (word form {word:?}, byte form {byte:?})")]
    NoBitsLoad {
        /// [`LDR_BITS_WORD`]'s status.
        word: Status,
        /// [`LDR_BITS_BYTE`]'s status.
        byte: Status,
    },
    /// Both forms resolved: the image does not say which layout it has.
    #[error("both uem_bits loads resolve")]
    BothLayouts,
    /// The power-on load did not resolve.
    #[error("the power-on table load does not resolve ({status:?})")]
    NoBootLoad {
        /// [`LDR_BOOT`]'s status.
        status: Status,
    },
    /// The resolved address holds no PC-relative load.
    #[error("{va:#010X} is not a PC-relative LDR")]
    NotLiteralLoad {
        /// The address.
        va: u32,
    },
    /// A read fell outside the image.
    #[error("{va:#010X} lies outside the image")]
    Outside {
        /// The address read.
        va: u32,
    },
    /// The power-on table has no zero descriptor within [`BOOT_MAX`] entries.
    #[error("the power-on table at {va:#010X} does not end within {BOOT_MAX} entries")]
    Unterminated {
        /// The table's address.
        va: u32,
    },
    /// A byte row has a field too wide for the word form.
    #[error("the byte row {index} at {va:#010X} does not pack into a word")]
    RowRange {
        /// The row.
        index: u16,
        /// Its address.
        va: u32,
    },
    /// A power-on entry indexes past the bound the driver checks.
    #[error("the power-on descriptor {descriptor:#010X} indexes past the {bound} rows")]
    IndexPastBound {
        /// The descriptor.
        descriptor: u32,
        /// The bound.
        bound: u16,
    },
}

/// Finds both tables in `image`, a flat flash image at `set.flash_base`, resolving the set's three UEM landmarks.
///
/// # Errors
/// [`UemError`]: a landmark missing, unresolved or ambiguous, or a table that does not read.
pub fn locate(image: &[u8], set: &SigSet) -> Result<UemTables, UemError> {
    let one = |name: &'static str| -> Result<SigResult, UemError> {
        let idx = set.index(name).ok_or(UemError::NoLandmark { name })?;
        Ok(set.resolve_one(idx, image))
    };
    let (word, byte, boot) = (one(LDR_BITS_WORD)?, one(LDR_BITS_BYTE)?, one(LDR_BOOT)?);
    locate_resolved(image, set.flash_base, word, byte, boot)
}

/// [`locate`] from the three landmarks' results, already resolved over `image` at `flash_base`.
///
/// # Errors
/// As [`locate`].
pub fn locate_resolved(
    image: &[u8],
    flash_base: u32,
    word: SigResult,
    byte: SigResult,
    boot: SigResult,
) -> Result<UemTables, UemError> {
    let (layout, bits_ldr) = match (word.status, byte.status) {
        (Status::Resolved, Status::Resolved) => return Err(UemError::BothLayouts),
        (Status::Resolved, _) => (Layout::Word, word.value),
        (_, Status::Resolved) => (Layout::Byte, byte.value),
        (w, b) => return Err(UemError::NoBitsLoad { word: w, byte: b }),
    };
    if boot.status != Status::Resolved {
        return Err(UemError::NoBootLoad { status: boot.status });
    }
    let img = Image {
        bytes: image,
        base: flash_base,
    };
    let bits_va = img.literal_load(bits_ldr)?;
    let boot_va = img.literal_load(boot.value)?;
    let entries = img.boot_table(boot_va)?;
    let bound = img.bound_check(bits_ldr);
    let rows = match bound {
        Some(n) => {
            if let Some(e) = entries.iter().find(|e| e.descriptor >> 16 >= u32::from(n)) {
                return Err(UemError::IndexPastBound {
                    descriptor: e.descriptor,
                    bound: n,
                });
            }
            n
        }
        None => entries
            .iter()
            .map(|e| (e.descriptor >> 16).saturating_add(1))
            .max()
            .map_or(0, |m| u16::try_from(m).unwrap_or(u16::MAX)),
    };
    let bits = img.rows(layout, bits_va, rows)?;
    Ok(UemTables {
        layout,
        bits_ldr,
        bits_va,
        bound,
        bits,
        boot_ldr: boot.value,
        boot_va,
        boot: entries,
    })
}

/// Packs a byte row `{width − 1, access class, shadow slot, wire register}` into the word form; `None` when a field
/// is wider than the word form's.
#[must_use]
pub fn pack_row(row: [u8; 4]) -> Option<u32> {
    let [w, rw, sh, reg] = row;
    (w < 32 && rw < 8 && sh < 32 && reg < 64)
        .then(|| (u32::from(w) << 27) | (u32::from(rw) << 24) | (u32::from(sh) << 19) | (u32::from(reg) << 13))
}

struct Image<'a> {
    bytes: &'a [u8],
    base: u32,
}

impl Image<'_> {
    fn off(&self, va: u32) -> Result<usize, UemError> {
        va.checked_sub(self.base)
            .and_then(|o| usize::try_from(o).ok())
            .ok_or(UemError::Outside { va })
    }

    fn u16(&self, va: u32) -> Result<u16, UemError> {
        be_u16(self.bytes, self.off(va)?).ok_or(UemError::Outside { va })
    }

    fn u32(&self, va: u32) -> Result<u32, UemError> {
        be_u32(self.bytes, self.off(va)?).ok_or(UemError::Outside { va })
    }

    /// The word the Thumb `LDR Rd,[PC,#imm8×4]` at `va` loads.
    fn literal_load(&self, va: u32) -> Result<u32, UemError> {
        let h = self.u16(va)?;
        if !thumb::is_ldr_literal(h) {
            return Err(UemError::NotLiteralLoad { va });
        }
        // a literal past 4 GiB lies outside every image
        let lit = thumb::ldr_literal(h, va).ok_or(UemError::Outside { va })?;
        self.u32(lit)
    }

    /// The bound of `cmp rN,#count; bcc <load>` within [`BOUND_REACH`] bytes before the load, the nearest first.
    fn bound_check(&self, load: u32) -> Option<u16> {
        (4..=BOUND_REACH).step_by(2).find_map(|back| {
            let cmp = load.checked_sub(back)?;
            let h = self.u16(cmp).ok()?;
            let bcc_at = cmp.wrapping_add(2);
            let b = self.u16(bcc_at).ok()?;
            let (_, count) = thumb::cmp_imm(h)?;
            (thumb::bcc_target(b, bcc_at) == Some(load)).then_some(u16::from(count))
        })
    }

    /// The power-on entries from `va` to the zero descriptor.
    fn boot_table(&self, va: u32) -> Result<Vec<BootEntry>, UemError> {
        let mut out = Vec::new();
        let mut at = va;
        for _ in 0..BOOT_MAX {
            let descriptor = self.u32(at)?;
            if descriptor == 0 {
                return Ok(out);
            }
            let value = self.u16(at.wrapping_add(4))?;
            out.push(BootEntry { descriptor, value });
            at = at.wrapping_add(BOOT_STRIDE);
        }
        Err(UemError::Unterminated { va })
    }

    /// `n` rows from `va`, in the word form.
    fn rows(&self, layout: Layout, va: u32, n: u16) -> Result<Vec<u32>, UemError> {
        (0..n)
            .map(|index| {
                let at = va.wrapping_add(u32::from(index) << 2);
                let w = self.u32(at)?;
                match layout {
                    Layout::Word => Ok(w),
                    Layout::Byte => pack_row(w.to_be_bytes()).ok_or(UemError::RowRange { index, va: at }),
                }
            })
            .collect()
    }
}
