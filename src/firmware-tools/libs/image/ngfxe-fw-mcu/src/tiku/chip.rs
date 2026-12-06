// SPDX-License-Identifier: MPL-2.0

//! The chip's own tables in a decrypted TIKU image: what the software says about the chip's blocks, read into the draft
//! of a chip table. Each table is found by its shape, never by an address or a byte pattern: a run of rows whose fields
//! hold device addresses (the chip's register space, [`is_device`]), small sizes, masks or clocks, ended as the
//! software ends it \[C:fw: the 6230's 03.14, 04.44 and 05.50, each table found once in each\].
//!
//! | Table | Rows | Found by |
//! |---|---|---|
//! | [`BlockTable`]: the register tool's list of blocks: a base, an extent in bytes, a kind | three little-endian words, a zero row after the last | the longest run of at least [`MIN_BLOCKS`] rows of a device base, an extent of 1 to 64 KiB and a kind under 256 |
//! | [`InterruptTables`]: the interrupt banks (per bank three register addresses, read as the pending word and the mask's pair \[D\]), then the sources, each a bank and a bit | the banks as consecutive words; the sources as halfwords, `bank << 8 \| bit` | the longest run of at least [`MIN_BANK_WORDS`] consecutive device-address words, a multiple of three; the sources from its end while a halfword names a bank of the run and a bit under 32 |
//! | [`TimerTable`]: the hardware timers: a number, the block's base, the counter's mask (its width) and its clock as an IEEE-754 single | eight words a timer, a row of another shape after the last | the longest run of at least two rows with a device base in the fourth word, a mask `2^n − 1` (8 ≤ n ≤ 32) in the sixth and a clock between `0.001` and `1000.0` in the eighth |
//! | [`PadTable`]: the early initialisation's pad settings: a register and the halfword written to it | two words a row, a zero row after the last | the longest run of at least [`MIN_PADS`] rows of an even device address and a value under `0x10000` that a zero row ends |
//!
//! The draft also takes the tables of their own modules: the linker's region table (`crate::regions`), the pin table
//! ([`super::pins`]), the power chip's slot table ([`super::ueme`]) and the flash-part table ([`super::flash`]).
//!
//! What each table means is not decided here: the readers say where a table lies and what its rows hold. The
//! timer's number is printed as the image has it: on the builds read it falls in the range of the interrupt sources,
//! but its join to them is not settled (it moves by one between the two software lines while the sources do not)
//! \[U\]. The interrupt source list repeats some entries \[C:fw\]: an order of dispatch more than a
//! numbering \[S\].

use alloc::vec::Vec;

use ngfxe_bytes::endian::{Order, Words};

use super::flash::PartTable;
use super::pins::PinTable;
use super::ueme::SlotTable;
use super::{Le, longest_run};
use crate::regions::RegionTable;

/// The fewest rows a block table needs.
pub const MIN_BLOCKS: usize = 16;
/// The fewest consecutive words an interrupt bank table needs (three banks).
pub const MIN_BANK_WORDS: usize = 9;
/// The fewest rows a pad table needs.
pub const MIN_PADS: usize = 8;

/// Whether `a` is an address in TIKU's register space: the chip's on-die blocks from `0x0C000000` to `0x0C3FFFFF`,
/// or the memory controller's page at `0x08000000` \[C:fw: the linker's region table and the block table\].
#[must_use]
pub const fn is_device(a: u32) -> bool {
    (a >= 0x0C00_0000 && a < 0x0C40_0000) || (a >= 0x0800_0000 && a < 0x0800_1000)
}

/// One block of the block table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Block {
    /// Its base.
    pub base: u32,
    /// Its extent in bytes.
    pub extent: u32,
    /// The row's third word (`3` in every row of the builds read).
    pub kind: u32,
}

/// The register tool's list of blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockTable {
    /// The image offset of its first row.
    pub at: u32,
    /// Its rows, in the table's order.
    pub blocks: Vec<Block>,
}

/// One interrupt bank: its three register addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bank {
    /// The first address (read as the pending word \[D\]).
    pub pending: u32,
    /// The second (one of the mask's pair \[D\]).
    pub mask_a: u32,
    /// The third.
    pub mask_b: u32,
}

/// One interrupt source: a bank (an index into the banks) and a bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Source {
    /// The bank's index.
    pub bank: u8,
    /// The bit.
    pub bit: u8,
}

/// The interrupt banks and the source list after them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterruptTables {
    /// The image offset of the first bank.
    pub at: u32,
    /// The banks, in order.
    pub banks: Vec<Bank>,
    /// The image offset of the first source.
    pub sources_at: u32,
    /// The sources, in order.
    pub sources: Vec<Source>,
}

impl InterruptTables {
    /// The sources that repeat an earlier one.
    #[must_use]
    pub fn repeats(&self) -> usize {
        let mut seen: Vec<Source> = Vec::new();
        let mut n = 0usize;
        for s in &self.sources {
            if seen.contains(s) {
                n = n.saturating_add(1);
            } else {
                seen.push(*s);
            }
        }
        n
    }
}

/// One hardware timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Timer {
    /// The row's first word: a number in the interrupt sources' range \[U: its meaning\].
    pub number: u32,
    /// The block's base.
    pub base: u32,
    /// The counter's mask.
    pub mask: u32,
    /// The clock, as the IEEE-754 single's bits.
    pub clock_bits: u32,
}

impl Timer {
    /// The counter's width in bits.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.mask.count_ones()
    }

    /// The clock as the image states it (the unit is not stated: 20.5833 for the timers and 32.768 for the real-time
    /// clocks on the builds read, read as MHz and kHz \[D\]).
    #[must_use]
    pub fn clock(&self) -> f32 {
        f32::from_bits(self.clock_bits)
    }

    /// The clock in thousandths of its stated unit, rounded.
    #[must_use]
    pub fn clock_milli(&self) -> u32 {
        let x = self.clock() * 1000.0;
        // a positive number under 1e6 (the reader's range): its rounding
        if x > 0.0 && x < 1.0e9 { (x + 0.5) as u32 } else { 0 }
    }
}

/// The hardware timers' table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimerTable {
    /// The image offset of its first row.
    pub at: u32,
    /// Its rows.
    pub timers: Vec<Timer>,
}

/// One pad setting: a register and the value the early initialisation writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pad {
    /// The register.
    pub register: u32,
    /// The value.
    pub value: u16,
}

/// The early initialisation's pad settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PadTable {
    /// The image offset of its first row.
    pub at: u32,
    /// Its rows.
    pub pads: Vec<Pad>,
}

/// Every table the image carries, each `None` when no run has its shape.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChipTables {
    /// The linker's region table (`crate::regions`, read little-endian).
    pub regions: Option<RegionTable>,
    /// The register tool's list of blocks.
    pub blocks: Option<BlockTable>,
    /// The interrupt banks and sources.
    pub interrupts: Option<InterruptTables>,
    /// The hardware timers.
    pub timers: Option<TimerTable>,
    /// The early pad settings.
    pub pads: Option<PadTable>,
    /// The pin table ([`super::pins`]).
    pub pins: Option<PinTable>,
    /// The power chip's slot table ([`super::ueme`]).
    pub ueme: Option<SlotTable>,
    /// The flash-part table ([`super::flash`]).
    pub flash: Option<PartTable>,
}

/// Reads every table of a decrypted TIKU image (linked at 0).
#[must_use]
pub fn tables(image: &[u8]) -> ChipTables {
    ChipTables {
        regions: crate::regions::find(&Words::new(image, Order::Little), 0),
        blocks: blocks(image),
        interrupts: interrupts(image),
        timers: timers(image),
        pads: pads(image),
        pins: super::pins::pins(image),
        ueme: super::ueme::slots(image),
        flash: super::flash::parts(image),
    }
}

fn off(i: usize) -> u32 {
    u32::try_from(i.saturating_mul(4)).unwrap_or(u32::MAX)
}

/// The register tool's list of blocks.
#[must_use]
pub fn blocks(image: &[u8]) -> Option<BlockTable> {
    let le = Le(image);
    let n = le.words();
    let row = |i: usize| -> Option<Block> {
        let (base, extent, kind) = (le.w(i)?, le.w(i.checked_add(1)?)?, le.w(i.checked_add(2)?)?);
        (is_device(base) && extent > 0 && extent <= 0x1_0000 && kind < 0x100).then_some(Block { base, extent, kind })
    };
    let zero = |i: usize| (0..3).all(|k| le.w(i.saturating_add(k)) == Some(0));
    let (first, rows) = longest_run(n, 3, 3, MIN_BLOCKS, |i| row(i).is_some(), zero)?;
    Some(BlockTable {
        at: off(first),
        blocks: (0..rows)
            .filter_map(|k| row(first.saturating_add(k.saturating_mul(3))))
            .collect(),
    })
}

/// The interrupt banks and their sources.
#[must_use]
pub fn interrupts(image: &[u8]) -> Option<InterruptTables> {
    let le = Le(image);
    let n = le.words();
    let dev = |i: usize| le.w(i).is_some_and(is_device);
    let mut best: Option<(usize, usize)> = None;
    let mut i = 0usize;
    while i < n {
        if !dev(i) {
            i = i.saturating_add(1);
            continue;
        }
        let mut j = i;
        while dev(j) {
            j = j.saturating_add(1);
        }
        let len = j.saturating_sub(i);
        if len >= MIN_BANK_WORDS && len.is_multiple_of(3) && best.is_none_or(|(_, l)| len > l) {
            best = Some((i, len));
        }
        i = j;
    }
    let (first, len) = best?;
    let nb = len / 3;
    let banks: Vec<Bank> = (0..nb)
        .filter_map(|k| {
            let b = first.saturating_add(k.saturating_mul(3));
            Some(Bank {
                pending: le.w(b)?,
                mask_a: le.w(b.saturating_add(1))?,
                mask_b: le.w(b.saturating_add(2))?,
            })
        })
        .collect();
    let s0 = first.saturating_add(len).saturating_mul(4);
    let mut sources = Vec::new();
    let mut at = s0;
    while let Some(h) = le.u16(at) {
        let (bank, bit) = ((h >> 8) as u8, (h & 0xFF) as u8);
        if usize::from(bank) >= nb || bit >= 32 {
            break;
        }
        sources.push(Source { bank, bit });
        at = at.saturating_add(2);
    }
    Some(InterruptTables {
        at: off(first),
        banks,
        sources_at: u32::try_from(s0).unwrap_or(u32::MAX),
        sources,
    })
}

/// Whether `bits` is an IEEE-754 single between 0.001 and 1000.0.
fn clock_like(bits: u32) -> bool {
    let x = f32::from_bits(bits);
    x.is_finite() && (0.001..=1000.0).contains(&x)
}

/// The hardware timers' table.
#[must_use]
pub fn timers(image: &[u8]) -> Option<TimerTable> {
    let le = Le(image);
    let n = le.words();
    let row = |i: usize| -> Option<Timer> {
        let w = |k: usize| le.w(i.checked_add(k)?);
        let (number, base, mask, clock_bits) = (w(0)?, w(3)?, w(5)?, w(7)?);
        let width = mask.count_ones();
        let mask_ok = (8..=32).contains(&width) && mask.trailing_ones() == width;
        (is_device(base) && mask_ok && clock_like(clock_bits)).then_some(Timer {
            number,
            base,
            mask,
            clock_bits,
        })
    };
    let (first, rows) = longest_run(n, 8, 1, 2, |i| row(i).is_some(), |_| true)?;
    Some(TimerTable {
        at: off(first),
        timers: (0..rows)
            .filter_map(|k| row(first.saturating_add(k.saturating_mul(8))))
            .collect(),
    })
}

/// The early initialisation's pad settings.
#[must_use]
pub fn pads(image: &[u8]) -> Option<PadTable> {
    let le = Le(image);
    let n = le.words();
    let row = |i: usize| -> Option<Pad> {
        let (register, value) = (le.w(i)?, le.w(i.checked_add(1)?)?);
        (is_device(register) && register & 1 == 0 && value <= 0xFFFF).then_some(Pad {
            register,
            value: (value & 0xFFFF) as u16,
        })
    };
    let zero = |i: usize| le.w(i) == Some(0) && le.w(i.saturating_add(1)) == Some(0);
    let (first, rows) = longest_run(n, 2, 1, MIN_PADS, |i| row(i).is_some(), zero)?;
    Some(PadTable {
        at: off(first),
        pads: (0..rows)
            .filter_map(|k| row(first.saturating_add(k.saturating_mul(2))))
            .collect(),
    })
}
