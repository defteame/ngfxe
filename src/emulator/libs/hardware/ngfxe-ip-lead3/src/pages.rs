// SPDX-License-Identifier: MPL-2.0

//! The Lead3 megacell's private I/O pages: DSP ports `0x0800`, `0x1800`, `0x2800` and `0x3800` onwards. No MCU block
//! maps them; their MCU bytes (`0x06001000`, `0x06003000`, `0x06005000`, `0x06007000` by `o = 2p`) fall between the
//! UPP8M's declared blocks.
//!
//! The DSP's use \[C: runs of the 04.08 and RM-37 03.10 boots\]: `init` writes `0x0801` once (04.08 `0x01E949`);
//! `main`'s initialisation reads `0x1802` and `0x1804`, then writes `0x1803`, `0x1805` and `0x1801`, and later writes
//! `0x2802` and `0x3802` between two writes of the idle configuration. Each happens once, in that order, on both
//! builds. None is polled, so the boots reach their first idle with plain latches.
//!
//! Which block each page is \[U\]:
//! - The Brain's megacell names DSPTIM, DSPSIO, the DMA and MEMIF are the candidates \[S\]. TI's C5510 puts its EMIF at
//!   I/O `0x0800`, McBSP0 at `0x2800` and its die id at `0x3800` \[C:doc, SPRS076\], an analogy only.
//! - `0x1800` is the DMA's: \[S\] because v6, `HW_DSPDMAInt`'s vector (`0x424`), reads `1802h` twice (the routes,
//!   `ngfxe_node_upp::lle::rhea::DSP_ROUTES`), and \[D\] from its driver. LLE mode's node models it as [`crate::dma`]
//!   in this page's place; the other three stay latches.
//! - `0x0800` is the instruction cache's slot \[D\]. The Lead 3 megacell's cache keeps its configuration registers in a
//!   4 KB slot of the peripheral bus, its burst configuration at word 1 (US 6,658,578 §14.17, Tables 109–110 \[R\]).
//!   `init`'s one write of `0x0801` sits between its `BSET CAEN` and `BSET CACLR` with a legal burst code, and the
//!   node's one-fabric bus reads that latch for the cache's fills (its cache burst port, `0x0801`).
//!
//! No source names these registers beyond `0x0801`'s role, so each is named by its port (`0x1802`) \[U\].
//!
//! The model is [`PAGE_WORDS`] logged latches from each page's base, one per port. A port past them belongs to the
//! node's RHEA bus, which logs and latches the rest. Reset values are 0 \[S\]. Each page is a separate device (a region
//! sees only its own offsets) and section ([`Page::instance`]), in LLE mode only.

use ngfxe_emu_bus::{Device, Fidelity, Rung, Side};
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, ResetKind, Stream, Width};
use ngfxe_emu_state::Visit;

/// The pages' first ports \[C: the census\].
pub const PAGES: [u16; 4] = [0x0800, 0x1800, 0x2800, 0x3800];
/// The latches a page holds \[S\]: the firmware's ports sit in each page's first six words.
pub const PAGE_WORDS: usize = 16;
/// The pages' section instances, by page: each base in four hex digits.
pub const PAGE_INSTANCES: [&str; 4] = ["0800", "1800", "2800", "3800"];
/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// A page's section leaf; the node adds the page as its instance ([`Page::instance`]; `lead3.page.0800` on the UPP
/// node, a flat name its format keeps).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lead3.page", STATE_VERSION);

/// One private page.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Page {
    /// The DSP agent's bus master (wiring: the node's master table).
    #[skip(wiring)]
    pub dsp: MasterId,
    /// The page's first port.
    #[fact("a private page's first port")]
    pub base: u16,
    /// The latches.
    #[state]
    pub word: [u16; PAGE_WORDS],
    /// Reads per latch: the MCU's, the DSP's.
    #[state]
    pub n_rd: [[u64; 2]; PAGE_WORDS],
    /// Writes per latch: the MCU's, the DSP's.
    #[state]
    pub n_wr: [[u64; 2]; PAGE_WORDS],
    /// Accesses past the page's latches (answered 0, dropped).
    #[state]
    pub n_past: u64,
}

impl Page {
    /// The page at port `base` at its reset, for a node whose DSP agent is bus master `dsp`.
    #[must_use]
    pub const fn new(base: u16, dsp: MasterId) -> Page {
        Page {
            dsp,
            base,
            word: [0; PAGE_WORDS],
            n_rd: [[0; 2]; PAGE_WORDS],
            n_wr: [[0; 2]; PAGE_WORDS],
            n_past: 0,
        }
    }

    /// The four pages.
    #[must_use]
    pub const fn all(dsp: MasterId) -> [Page; 4] {
        [
            Page::new(PAGES[0], dsp),
            Page::new(PAGES[1], dsp),
            Page::new(PAGES[2], dsp),
            Page::new(PAGES[3], dsp),
        ]
    }

    /// Its section's instance: its base in four hex digits (`0800`), or empty for a base that is none of [`PAGES`].
    #[must_use]
    pub fn instance(&self) -> &'static str {
        PAGES
            .iter()
            .position(|&b| b == self.base)
            .map_or("", |k| PAGE_INSTANCES[k])
    }

    /// The latch of port `port`, as written.
    #[must_use]
    pub fn latch(&self, port: u16) -> Option<u16> {
        let i = usize::from(port.checked_sub(self.base)?);
        self.word.get(i).copied()
    }

    /// Reads and writes of port `port` by side: `(mcu reads, dsp reads, mcu writes, dsp writes)`.
    #[must_use]
    pub fn counts(&self, port: u16) -> Option<[u64; 4]> {
        let i = usize::from(port.checked_sub(self.base)?);
        let (r, w) = (self.n_rd.get(i)?, self.n_wr.get(i)?);
        Some([r[0], r[1], w[0], w[1]])
    }

    fn slot(&self, a: &Access) -> Option<usize> {
        let i = (a.off >> 1) as usize;
        (i < PAGE_WORDS).then_some(i)
    }

    /// One report line: the ports either side reached.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        write!(f, "page {:04X}  ", self.base)?;
        let mut any = false;
        for i in 0..PAGE_WORDS {
            let (r, w) = (self.n_rd[i], self.n_wr[i]);
            if r[0] + r[1] + w[0] + w[1] == 0 {
                continue;
            }
            any = true;
            write!(
                f,
                " {:04X}=0x{:04X} (dsp r{} w{}, mcu r{} w{})",
                self.base as usize + i,
                self.word[i],
                r[1],
                w[1],
                r[0],
                w[0]
            )?;
        }
        if !any {
            f.write_str(" untouched")?;
        }
        writeln!(f)
    }
}

/// The pages' fidelity (every instance's).
impl Device for Page {
    // latches named by port
    const FIDELITY: Fidelity = Fidelity {
        device: "lead3.page",
        rung: Rung::L0,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        let Some(i) = self.slot(a) else {
            self.n_past += 1;
            fx.count_unknown(false);
            return fx.fault_value(a.size());
        };
        self.n_rd[i][Side::of(a, self.dsp).index()] += 1;
        u32::from(self.word[i])
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        let Some(i) = self.slot(a) else {
            self.n_past += 1;
            fx.count_unknown(true);
            fx.print(
                Stream::Stderr,
                format_args!(
                    "LATCH  page {:04X}+0x{:03X}: past the page's {} latches (pc=0x{:08X})",
                    self.base, a.off, PAGE_WORDS, a.origin.pc
                ),
            );
            return;
        };
        self.n_wr[i][Side::of(a, self.dsp).index()] += 1;
        self.word[i] = value as u16;
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(self.word.get((off >> 1) as usize).map_or(0, |&v| u32::from(v)))
    }

    /// The UPP reset: the latches to 0 \[S\]; the counters stay.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.word = [0; PAGE_WORDS];
    }
}
