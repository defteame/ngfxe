// SPDX-License-Identifier: MPL-2.0

//! TIKU images (the Nokia 6230's chip and its siblings): a little-endian MCU image with two Lead3 DSP programs in it
//! and the chip's own tables in its data, read from the decrypted image.
//!
//! | Module | Facts |
//! |---|---|
//! | [`header`] | the header's layout facts at their fixed offsets: the window, the entry word, the first code region's end, the C-DSP program's range, the exception handlers |
//! | [`ident`] | the identity block: the DCT-4 grammar's, else the block whose designator field is spelled as the flash files are named (`RH12_28_-`), and the products that field names |
//! | [`dsp`] | the two DSP programs: where each lies, what the MCU hands each DSP (its vector page, its boot block and the place of its program), what each DSP's own loaders place where (read by walking their code, [`dsp::load`]), and the map of every program byte by who claims it |
//! | [`chip`] | the chip's own tables: the register blocks with their extents, the interrupt banks and the interrupt numbering, the hardware timers with their clocks, the early pad settings; the draft of a chip table, with the region, pin, slot and flash-part tables |
//! | [`pins`] | the pin table: every GenIO, UIF and GPIO line the software drives by number, its port's registers and its bit |
//! | [`ueme`] | the power chip's slot table: each slot's CBUS device, address, width and access |
//! | [`flash`] | the flash-part table: the NOR parts the start-up accepts, with the memory controller's word, the PLLs' pairs and the STI byte of each |
//! | [`mmu`] | the MMU's section table: the megabytes the image maps one to one (flash, SDRAM and so its size, the on-chip RAM, the register blocks) and how |
//!
//! Every value here is an address, a length, a count, a class or a value the code names as a constant (public); no
//! firmware byte is kept or returned.

pub mod chip;
pub mod dsp;
pub mod flash;
pub mod header;
pub mod ident;
pub mod mmu;
pub mod pins;
pub mod ueme;

use ngfxe_bytes::endian::{le_u16, le_u32};

/// The little-endian words of an image.
#[derive(Clone, Copy, Debug)]
struct Le<'a>(&'a [u8]);

impl Le<'_> {
    fn u32(&self, at: usize) -> Option<u32> {
        le_u32(self.0, at)
    }

    fn u16(&self, at: usize) -> Option<u16> {
        le_u16(self.0, at)
    }

    fn u8(&self, at: usize) -> Option<u8> {
        self.0.get(at).copied()
    }

    /// Word `i` (byte offset `4 i`).
    fn w(&self, i: usize) -> Option<u32> {
        self.u32(i.checked_mul(4)?)
    }

    fn words(&self) -> usize {
        self.0.len() / 4
    }

    fn len(&self) -> usize {
        self.0.len()
    }
}

/// The longest run of table rows among the word indices `0..n`, as `(first word, rows)`: from each start, rows `stride`
/// words apart while `row` holds of the row's first word. A run of at least `min` rows, which `end` accepts at the word
/// after its last row, is kept when it is longer than the best so far (the first of equals stays). Each of the
/// `phases` alignments `0..phases` is scanned in turn, stepping `phases` words past a start that holds no row and to
/// the run's end past one that does.
fn longest_run(
    n: usize,
    stride: usize,
    phases: usize,
    min: usize,
    row: impl Fn(usize) -> bool,
    end: impl Fn(usize) -> bool,
) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for phase in 0..phases {
        let mut i = phase;
        while i < n {
            let mut j = i;
            while row(j) {
                j = j.saturating_add(stride);
            }
            let rows = j.saturating_sub(i).checked_div(stride).unwrap_or(0);
            if rows >= min && end(j) && best.is_none_or(|(_, r)| rows > r) {
                best = Some((i, rows));
            }
            i = if rows > 0 { j } else { i.saturating_add(phases) };
        }
    }
    best
}
