// SPDX-License-Identifier: MPL-2.0

//! The API control words: the doorbell between the MCU and a Lead3 DSP, beside its API RAM (the memory they share).
//! `API_IR` is at `+0x00` and `API_SR` at `+0x02`, one pair per DSP, placed by its node (TIKU's map,
//! `ngfxe_node_tiku::map`) \[C:fw: Nokia's register tool, its device "TikuEdge v1.1"; the 6230's register-block
//! table\]. The UPP has no such words: its node derives the DSPs' mail from the rings' cursors.
//!
//! The tool lists `API_IR` as written only (access code 2, a command's) and `API_SR` as read and written \[C:fw\]. On
//! the MCU side one routine read-modify-writes each DSP's `API_SR`, or-ing in 0, with interrupts off, and no literal
//! the code loads reaches `API_IR` \[C:fw: the 6230's 05.50\]. The DSP's use is not read \[U\].
//!
//! `API_SR` is a latch. A write to `API_IR` rings the doorbell: the ring is counted, its value kept for the report, and
//! the net the node wires raised ([`Api::irq`], the DSP's API interrupt) \[S: the name, an interrupt request; its bits
//! are not read\]. A read of `API_IR` is the register table's write-only read. Reset values are 0 \[S\].

use ngfxe_emu_bus::{Device, Fidelity, Rung, Side, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, NetId, ResetKind, Width};
use ngfxe_emu_state::Visit;

/// The window: two words.
pub const SIZE: u32 = 4;
/// `API_IR`'s offset: the doorbell.
pub const IR: u32 = 0x00;
/// `API_SR`'s offset: the status.
pub const SR: u32 = 0x02;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf; the node adds the DSP as its instance.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lead3.api", STATE_VERSION);

/// One DSP's API control words.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Api {
    /// The DSP agent's bus master (wiring: the node's master table).
    #[skip(wiring)]
    pub dsp: MasterId,
    /// The net a ring raises, where the node wires one (wiring: the node's interrupt table).
    #[skip(wiring)]
    pub irq: Option<NetId>,
    /// `API_SR`'s latch.
    #[state]
    pub sr: u16,
    /// The last word written to `API_IR`.
    #[state]
    pub ir: u16,
    /// Rings: the MCU's, the DSP's.
    #[state]
    pub n_rings: [u64; 2],
    /// `API_SR`'s reads: the MCU's, the DSP's.
    #[state]
    pub n_sr_rd: [u64; 2],
    /// `API_SR`'s writes: the MCU's, the DSP's.
    #[state]
    pub n_sr_wr: [u64; 2],
}

impl Api {
    /// The words at their reset, for a node whose DSP agent is bus master `dsp`, a ring raising `irq`.
    #[must_use]
    pub const fn new(dsp: MasterId, irq: Option<NetId>) -> Api {
        Api {
            dsp,
            irq,
            sr: 0,
            ir: 0,
            n_rings: [0; 2],
            n_sr_rd: [0; 2],
            n_sr_wr: [0; 2],
        }
    }

    fn ring(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.n_rings[Side::of(a, self.dsp).index()] += 1;
        self.ir = v as u16;
        if let Some(net) = self.irq {
            fx.raise(net);
        }
    }

    fn sr_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.n_sr_rd[Side::of(a, self.dsp).index()] += 1;
        u32::from(self.sr)
    }

    fn sr_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.n_sr_wr[Side::of(a, self.dsp).index()] += 1;
        self.sr = v as u16;
    }

    /// One report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "api        SR=0x{:04X}; rings by the MCU {}, by the DSP {} (last 0x{:04X}); SR's accesses by the MCU {}, \
             by the DSP {}",
            self.sr,
            self.n_rings[0],
            self.n_rings[1],
            self.ir,
            self.n_sr_rd[0] + self.n_sr_wr[0],
            self.n_sr_rd[1] + self.n_sr_wr[1]
        )
    }
}

regs! {
    /// The API control words (the register tool's names \[C:fw\]).
    pub const REGS: RegTable<Api> = "lead3.api" {
        0x00 API_IR L0 off w(Api::ring);
        0x02 API_SR L0 off rw(Api::sr_rd, Api::sr_wr);
    }
}

impl Device for Api {
    // what the status bits mean and how the DSP acknowledges a ring are not read
    const FIDELITY: Fidelity = Fidelity {
        device: "lead3.api",
        rung: Rung::L0,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        REGS.write(self, a, value, fx);
    }

    /// `API_SR`'s latch; `API_IR` (written only) and past the words 0.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(if off == SR { u32::from(self.sr) } else { 0 })
    }

    /// The latches to 0 \[S\]; the counters stay.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.sr = 0;
        self.ir = 0;
    }
}
