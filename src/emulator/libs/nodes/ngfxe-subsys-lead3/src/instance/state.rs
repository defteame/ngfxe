// SPDX-License-Identifier: MPL-2.0

//! The fabric's sections, registered only when the node has it (LLE state lives in LLE-only sections; HLE mode's
//! registry is untouched):
//!
//! - `lead3.space`: the DSP's memory view as a `space` section ([`SpaceState`]; RAM bytes, not the flash window's),
//!   the ownership monitor's counts (the DSP's and the MCU's), and the timing ([`super::DspTiming`]) and the rings'
//!   gate ([`super::RingsGate`]) as build facts: a snapshot taken under another is refused (MISMATCH), like the core's
//!   cost model in `lead3`. The banks' bytes are saved here and nowhere else: the MCU reaches them through the bank
//!   windows, MMIO regions its `space` section does not save. The API RAM's bytes are in the MCU's `space` too; this
//!   section, loaded later, restores the same bytes.
//! - `lead3.io`: the I/O view as a `space` section with no RAM: its region list as facts (the RHEA dual view's blocks
//!   once attached, so a snapshot loads only into a node attached alike), counters and unmapped windows. The ports'
//!   contents are their models' state; the undeclared ports' are the RHEA latch's (`upp.rhea`).
//! - `lead3.mem` ([`MEM_SECTION`]): `lead3.space` without the MCU's bank windows.
//!
//! The code the node owes a processor is not state: a load owes everything.

use alloc::format;

use ngfxe_emu_bus::{SpaceState, Stores};
use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{Skip, Visit, Visitor};

use super::{IO, Lead3Instance, MEM};
use crate::fabric::banks::{BankWindows, Masters};

/// The memory view's section's leaf (`lead3.space`, a flat name).
pub const SPACE_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lead3.space", SPACE_VERSION);
/// The I/O view's section's leaf (`lead3.io`, a flat name).
pub const IO_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lead3.io", STATE_VERSION);
/// The I/O view's section's version.
pub const STATE_VERSION: u32 = 1;
/// The memory view's section's version.
pub const SPACE_VERSION: u32 = 4;

/// What `lead3.space` and `lead3.mem` save first: the DSP's memory view and its counts.
fn dsp_side(dsp: &mut Lead3Instance, stores: &mut Stores, v: &mut dyn Visitor) {
    SpaceState {
        view: &mut dsp.views[MEM],
        stores,
    }
    .visit(v);
    for f in &mut dsp.foreign {
        v.field("dsp.foreign[i].reads");
        v.u64(&mut f.reads);
        v.field("dsp.foreign[i].writes");
        v.u64(&mut f.writes);
    }
    v.field("dsp.announced");
    v.u32(&mut dsp.announced);
    v.field("dsp.n_flash_fetch_busy");
    v.u64(&mut dsp.n_flash_fetch_busy);
    v.field("dsp.n_flash_read_busy");
    v.u64(&mut dsp.n_flash_read_busy);
}

/// What both memory sections close with: what the node owes the DSP, named and not saved.
fn owed(v: &mut dyn Visitor) {
    v.skip(Skip::Derived); // the code owed the processors: a load owes everything
    v.skip(Skip::Transient); // the data accesses' waits the core takes after each bundle
}

/// The `lead3.space` section.
#[derive(Debug)]
pub struct DspSpaceSection<'a, M: Masters> {
    /// The DSP's side.
    pub dsp: &'a mut Lead3Instance,
    /// The MCU's windows onto the banks.
    pub banks: Option<&'a mut BankWindows<M>>,
    /// The node's stores.
    pub stores: &'a mut Stores,
}

impl<M: Masters> Visit for DspSpaceSection<'_, M> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        dsp_side(self.dsp, self.stores, v);
        let Some(b) = self.banks.as_deref_mut() else {
            v.fail(
                ResultCode::ErrState,
                format!("{}: the MCU's bank windows are missing", v.section()),
            );
            return;
        };
        for f in &mut b.foreign {
            v.field("banks.foreign[i].mcu_reads");
            v.u64(&mut f.mcu_reads);
            v.field("banks.foreign[i].mcu_writes");
            v.u64(&mut f.mcu_writes);
            v.field("banks.foreign[i].dma");
            v.u64(&mut f.dma);
        }
        v.field("banks.announced");
        v.u32(&mut b.announced);
        v.field("banks.n_access");
        v.u64(&mut b.n_access);
        v.field("banks.n_moved");
        v.u64(&mut b.n_moved);
        let t = self.dsp.timing;
        v.field("dsp.timing.bypass");
        v.fact(u64::from(t.bypass), "the DSP's clock while DSPPLL is unlocked");
        v.field("dsp.timing.nor");
        v.fact(u64::from(t.nor), "the DSP's wait on the NOR");
        v.field("dsp.timing.shared");
        v.fact(u64::from(t.shared), "the DSP's wait on a shared RAM");
        v.field("dsp.rings");
        v.fact(self.dsp.rings.code(), "the rings' gate");
        v.field("dsp.n_stalled");
        v.u64(&mut self.dsp.n_stalled);
        v.field("dsp.timing.nor_burst");
        v.fact(
            u64::from(t.nor_burst),
            "the DSP's wait on a further word of a NOR burst",
        );
        v.field("dsp.timing.cache");
        v.fact(t.cache.code(), "the memory the DSP's instruction cache serves");
        owed(v);
    }
}

/// The `lead3.io` section.
#[derive(Debug)]
pub struct DspIoSection<'a> {
    /// The DSP's side.
    pub dsp: &'a mut Lead3Instance,
    /// The node's stores.
    pub stores: &'a mut Stores,
}

impl Visit for DspIoSection<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        SpaceState {
            view: &mut self.dsp.views[IO],
            stores: self.stores,
        }
        .visit(v);
    }
}

/// The memory view's section for an instance with no MCU bank windows (`lead3.mem`, a flat name): for a node whose MCU
/// reaches its DSPs' memories through its own views, not through banks an ownership register hands over (two DSPs on
/// one fabric, each saved alike). It saves what `lead3.space` saves of the DSP's side; a snapshot taken under another
/// timing or gate is refused.
pub const MEM_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lead3.mem", MEM_VERSION);
/// The section's version.
pub const MEM_VERSION: u32 = 1;

/// The `lead3.mem` section ([`MEM_SECTION`]).
#[derive(Debug)]
pub struct DspMemSection<'a> {
    /// The DSP's side.
    pub dsp: &'a mut Lead3Instance,
    /// The node's stores.
    pub stores: &'a mut Stores,
}

impl Visit for DspMemSection<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        dsp_side(self.dsp, self.stores, v);
        let t = self.dsp.timing;
        v.field("dsp.timing.bypass");
        v.fact(u64::from(t.bypass), "the DSP's clock while DSPPLL is unlocked");
        v.field("dsp.timing.nor");
        v.fact(u64::from(t.nor), "the DSP's wait on the NOR");
        v.field("dsp.timing.nor_burst");
        v.fact(
            u64::from(t.nor_burst),
            "the DSP's wait on a further word of a NOR burst",
        );
        v.field("dsp.timing.shared");
        v.fact(u64::from(t.shared), "the DSP's wait on a shared RAM");
        v.field("dsp.timing.cache");
        v.fact(t.cache.code(), "the memory the DSP's instruction cache serves");
        v.field("dsp.rings");
        v.fact(self.dsp.rings.code(), "the rings' gate");
        v.field("dsp.n_stalled");
        v.u64(&mut self.dsp.n_stalled);
        owed(v);
    }
}
