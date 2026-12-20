// SPDX-License-Identifier: MPL-2.0

//! TESTIF, the UPP's test-interface register file at `0x0600F000` (0x014 bytes): the connection-test lines
//! `TIFCTLPC`/`TIFCTHPC` at `+0x0C`/`+0x0E` that the self-test wiring reads ([`crate::stwire`]).
//!
//! The model is ten halfword latches, dispatched by hand (no register table, so nothing is counted as unknown). A read
//! past the window answers 0, and only a 16-bit write lands: a byte write is dropped. The reset values are Nokia's
//! model's \[S\]. TESTIF is a model only on a board whose self-test wiring is given; elsewhere the node leaves the block
//! scratch (`ngfxe_node_upp::scratch`). Its state is in the `upp.stwire` section.
//!
//! # The DSP's side (LLE mode)
//!
//! [`TestIf::with_lle`] adds the DSP's side ([`crate::lle`]): ports `0x7800`–`0x7809` through [`DSP_REGS`], with
//! Nokia's names from ESIM's list \[C: name and offset, block `TESTIf`; `+0x012` is past the list, named by offset\],
//! its state in [`LLE_SECTION`]. Both masters share the latches; the DSP's I/O accesses are halfwords, so each lands.
//!
//! The DSP's use \[C\]: `TIFPFMSR1` and `TIFPFMSR2` written once each in reached code, and `TIFPFMSR4` twice
//! (read-modify-write forms, 04.08 `0x01E558`, `0x01E562`, reached through pair-relative labels only). By their names
//! these are the pin-function-mode selects; which pins they route, and whether the self-test wiring sees it, is \[U\].
//! RM-37's boot reads and writes `TIFPFMSR1` and `TIFPFMSR2` once each before `main`'s first idle; RH-20's touches none.
//!
//! WD2's revision ([`wd2`]) is a block of its own beside this one: a wider window, its connection-test lines at other
//! offsets.

pub mod wd2;

use ngfxe_emu_bus::{Device, Fidelity, Rung, Side, regs};
use ngfxe_emu_core::lle::LlePart;
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, ResetKind, Width};
use ngfxe_emu_state::Visit;

use crate::lle::DspCounts;

/// TESTIF's base \[C\] (the firmware's access-control table).
pub const BASE: u32 = 0x0600_F000;
/// Its window \[C\].
pub const SIZE: u32 = 0x14;
/// Halfword latches.
pub const NREGS: usize = (SIZE / 2) as usize;
/// `TIFCTLPC`: connection-test lines 0..11 (bit n = line n).
pub const TIFCTLPC: u32 = 0x0C;
/// `TIFCTHPC`: connection-test lines 12.. (bit n = line 12 + n).
pub const TIFCTHPC: u32 = 0x0E;
/// The reset values \[S\] (Nokia's model).
pub const RESET: [u16; NREGS] = [0x8000, 0xC000, 0x8000, 0x0080, 0, 0, 0, 0, 0, 0];

/// The DSP side's section leaf (LLE mode only).
pub const LLE_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("testif", "lle", crate::lle::LLE_STATE_VERSION);

/// TESTIF's DSP side (LLE mode): the DSP's accesses per latch; section [`LLE_SECTION`].
pub type TestIfLle = DspCounts<NREGS>;

/// The TESTIF register file.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Visit)]
#[schema(prefix = "w->")]
pub struct TestIf {
    /// The ten latches.
    #[state]
    pub tif: [u16; NREGS],
    /// The DSP's side, LLE mode only: wiring here; its state is [`LLE_SECTION`].
    #[skip(wiring)]
    pub lle: Option<LlePart<TestIfLle>>,
}

impl Default for TestIf {
    fn default() -> Self {
        TestIf::new()
    }
}

impl TestIf {
    /// The block at its reset values, as HLE mode builds it.
    #[must_use]
    pub const fn new() -> TestIf {
        TestIf { tif: RESET, lle: None }
    }

    /// The block as LLE mode builds it, with its DSP side for a node whose DSP agent is bus master `dsp`.
    #[must_use]
    pub fn with_lle(dsp: MasterId) -> TestIf {
        TestIf {
            tif: RESET,
            lle: ngfxe_emu_core::lle::part(TestIfLle::new(dsp)),
        }
    }

    /// The side `a` comes from: the DSP's only in LLE mode ([`Side::of_part`]).
    fn side(&self, a: &Access) -> Side {
        Side::of_part(a, self.lle.as_deref().map(|l| l.dsp))
    }

    /// A latch read by the DSP, counted on its side.
    fn dsp_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        if let Some(l) = self.lle.as_deref_mut() {
            l.count_read((a.off >> 1) as usize);
        }
        u32::from(self.latch(a.off))
    }

    /// A latch written by the DSP: [`TestIf::store`] (a halfword lands), counted on its side.
    fn dsp_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        if let Some(l) = self.lle.as_deref_mut() {
            l.count_write((a.off >> 1) as usize);
        }
        self.store(a.off, a.size(), v);
    }

    /// The latches back to their reset values (the board side is not the UPP's to reset).
    pub fn reset_regs(&mut self) {
        self.tif = RESET;
    }

    /// The latch at `off`, 0 past the window (a read and a peek alike).
    #[must_use]
    pub const fn latch(&self, off: u32) -> u16 {
        if off < SIZE { self.tif[(off / 2) as usize] } else { 0 }
    }

    /// A 16-bit write inside the window lands; anything else is dropped.
    pub fn store(&mut self, off: u32, size: u8, v: u32) {
        if off < SIZE && size == 2 {
            self.tif[(off / 2) as usize] = v as u16;
        }
    }
}

regs! {
    /// The DSP's rows (LLE mode): ESIM's names over the MCU's latches; no contract.
    pub const DSP_REGS: RegTable<TestIf> = "TESTIF/dsp" {
        0x00 TIFPFMSR1      L1 off rw(TestIf::dsp_rd, TestIf::dsp_wr);
        0x02 TIFPFMSR2      L1 off rw(TestIf::dsp_rd, TestIf::dsp_wr);
        0x04 TIFPFMSR3      L1 off rw(TestIf::dsp_rd, TestIf::dsp_wr);
        0x06 TIFPFMSR4      L1 off rw(TestIf::dsp_rd, TestIf::dsp_wr);
        0x08 TIFINTM1       L1 off rw(TestIf::dsp_rd, TestIf::dsp_wr);
        0x0A TIFINTM2       L1 off rw(TestIf::dsp_rd, TestIf::dsp_wr);
        0x0C TIFCTLPC       L1 off rw(TestIf::dsp_rd, TestIf::dsp_wr);
        0x0E TIFCTHPC       L1 off rw(TestIf::dsp_rd, TestIf::dsp_wr);
        0x10 TIFPUDCTRL     L1 off rw(TestIf::dsp_rd, TestIf::dsp_wr);
        0x12 "TESTIF+0x012" L0 off rw(TestIf::dsp_rd, TestIf::dsp_wr);
    }
}

impl Device for TestIf {
    const FIDELITY: Fidelity = Fidelity {
        device: "TESTIF",
        rung: Rung::L1,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        if self.side(a) == Side::Dsp {
            return DSP_REGS.read(self, a, fx);
        }
        u32::from(self.latch(a.off))
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        if self.side(a) == Side::Dsp {
            DSP_REGS.write(self, a, v, fx);
            return;
        }
        self.store(a.off, a.size(), v);
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(u32::from(self.latch(off)))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_regs();
    }
}
