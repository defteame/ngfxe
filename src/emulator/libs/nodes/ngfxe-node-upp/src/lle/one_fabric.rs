// SPDX-License-Identifier: MPL-2.0

//! The one fabric: LLE mode's memory map ([`crate::config::MemoryMap::OneFabric`]), with each store both masters reach
//! held once and the DSP's views of them. HLE mode keeps `MemoryMap::Hle`. A build without LLE mode refuses the one
//! fabric and compiles none of this in.
//!
//! The DSP's side, the layout plan and the MCU's bank windows are the Lead3 subsystem's
//! (`ngfxe_subsys_lead3::instance`, `ngfxe_subsys_lead3::fabric`), re-exported here. The node's parts: `plan` (the plan
//! from the board), `bus` (the DSP's bus over the node's blocks), `code` (the code the node owes), `banks` (the bank
//! windows), `attach` (the RHEA dual view as the DSP's I/O view), `report` (the end-of-run lines), and here the
//! accessors on [`Fab`] and the codec's poll port.

mod attach;
pub(crate) mod banks;
mod bus;
mod code;
mod plan;
mod report;

use alloc::format;
use alloc::string::String;
use core::fmt;

use ngfxe_emu_bus::{Region, kind, words};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::{AddrRange, Processor, StoreId};

pub(crate) use bus::CACHE_BURST_PORT;
pub(crate) use ngfxe_subsys_lead3::fabric::{ANNOUNCE, Plan};
pub(crate) use ngfxe_subsys_lead3::instance::{
    Ahead, DspIoSection, DspSpaceSection, IO, IO_SECTION, Lead3Instance, MCU_SPACE, MEM, NopKnob, PROGRAM_SPACE,
    PollHint, RINGS_READY, SPACE_SECTION,
};
pub use ngfxe_subsys_lead3::instance::{
    CacheRegions, DspAccess, DspAccessKind, DspFabricConfig, DspTiming, IO_VIEW, RingsGate, Role,
};
pub(crate) use plan::plan_of;

use crate::board::BoardFacts;
use crate::fabric::Fab;
use crate::node::UppNode;

fn refuse(why: impl Into<String>) -> NodeRefusal {
    NodeRefusal(format!("the one fabric: {}", why.into()))
}

/// The names of the MCU's own PDRAM pieces, in order (the first is HLE mode's region name).
pub(crate) const PDRAM_PIECES: [&str; 4] = ["pdram", "pdram.1", "pdram.2", "pdram.3"];

/// The I/O port of the codec interface's `UIFCSTR` in the DSP's I/O view of `d`, when a UIF region holds it: the port
/// whose read the bus may hold steady (`C55xBus::port_steady`) and whose polls the translator leaves to the core.
#[must_use]
pub(crate) fn poll_port(d: &Lead3Instance) -> Option<u16> {
    let off = ngfxe_ip_upp::uif::codec::CSTR;
    d.io_view()
        .regions()
        .iter()
        .find(|r| r.dev == Some(crate::devs::id::UIF) && r.kind == kind::MMIO && off < r.size)
        .and_then(|r| u16::try_from(words::word_of(r.base.wrapping_add(off))).ok())
}

impl Fab {
    /// The one fabric's DSP side, when the node has it ([`crate::config::MemoryMap::OneFabric`]).
    #[must_use]
    pub fn dsp_fabric(&self) -> Option<&Lead3Instance> {
        self.dsp.as_deref()
    }

    /// A debugger's read of the DSP's program bytes from `addr` into `buf`: what a fetch there reads, with nothing
    /// counted, reported or announced. Returns the bytes read, fewer than `buf` where the fetchable regions end.
    #[must_use]
    pub fn dsp_peek_program(&self, addr: u32, buf: &mut [u8]) -> usize {
        let Some(d) = self.dsp.as_deref() else { return 0 };
        let view = &d.views[MEM];
        let mut n = 0;
        while n < buf.len() {
            let a = addr.wrapping_add(n as u32) & ngfxe_cpu_c55x::regs::PROG_MASK;
            let Some(i) = view.region_fast(a) else { break };
            if !d.roles.get(usize::from(i)).is_some_and(|r| r.fetchable()) {
                break;
            }
            let Some((base, size, b)) = view.region(i).and_then(|r| r.backing.map(|b| (r.base, r.size, b))) else {
                break;
            };
            let off = a - base;
            let take = ((size - off) as usize).min(buf.len() - n);
            let at = b.offset.wrapping_add(off) as usize;
            let Some(src) = self.stores.bytes(b.store).get(at..at + take) else {
                break;
            };
            buf[n..n + take].copy_from_slice(src);
            n += take;
        }
        n
    }
}
