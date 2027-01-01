// SPDX-License-Identifier: MPL-2.0

//! The instance's queries for the bus and the node.

use ngfxe_emu_bus::{Fidelity, Region, Rung, Stores};
use ngfxe_emu_core::Stream;

use super::*;
use crate::fabric::ANNOUNCE;

/// The known-limitations row of [`Lead3Instance::later_form`].
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // an instruction in whose reserved bits a later core's manual has another: stopped at, or read as the older has it
    Fidelity {
        device: "later-forms",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

impl Lead3Instance {
    /// The memory view's region holding byte `b`, the last region found tried first while the view's generation stands
    /// (regions never overlap).
    #[inline]
    pub fn mem_region(&mut self, b: u32) -> Option<u8> {
        if let Some(i) = self.mem_region_known(b) {
            return Some(i);
        }
        let view = &self.views[MEM];
        let region = view.region_fast(b)?;
        self.mem_memo = IoMemo {
            byte: b,
            region,
            generation: view.generation(),
        };
        Some(region)
    }

    /// The region [`Lead3Instance::mem_region`] remembers, if it holds `b`.
    #[inline]
    pub fn mem_region_known(&self, b: u32) -> Option<u8> {
        let (view, m) = (&self.views[MEM], self.mem_memo);
        (m.generation == view.generation() && view.region(m.region).is_some_and(|r| r.contains(b))).then_some(m.region)
    }

    /// [`Lead3Instance::mem_region`] without remembering.
    #[inline]
    pub fn mem_region_peek(&self, b: u32) -> Option<u8> {
        self.mem_region_known(b).or_else(|| self.views[MEM].region_fast(b))
    }

    /// [`Lead3Instance::io_region`] without remembering.
    #[cfg(feature = "dsp-lle")]
    #[inline]
    pub fn io_region_peek(&self, b: u32) -> Option<u8> {
        let slot = self.io_memo[((b >> 1) as usize) & (IO_MEMO - 1)];
        if slot.generation == self.views[IO].generation() && slot.byte == b {
            return Some(slot.region);
        }
        self.views[IO].region_fast(b)
    }

    /// The I/O view's region holding byte `b`, remembered per port while the view's generation stands (the view's own
    /// look-up scans the RHEA dual view's pages). A port no region decodes is not remembered.
    #[inline]
    pub fn io_region(&mut self, b: u32) -> Option<u8> {
        let generation = self.views[IO].generation();
        let slot = &mut self.io_memo[((b >> 1) as usize) & (IO_MEMO - 1)];
        if slot.generation == generation && slot.byte == b {
            return Some(slot.region);
        }
        let region = self.views[IO].region_fast(b)?;
        *slot = IoMemo {
            byte: b,
            region,
            generation,
        };
        Some(region)
    }

    /// Whether the rings' gate stalls the DSP's API RAM accesses, with SSSR at `sssr`.
    #[must_use]
    pub const fn rings_stall(&self, sssr: u16) -> bool {
        matches!(self.rings, RingsGate::Access) && sssr & RINGS_READY == 0
    }

    /// Whether the rings' gate holds the whole DSP, with SSSR at `sssr`.
    #[must_use]
    pub const fn rings_hold(&self, sssr: u16) -> bool {
        matches!(self.rings, RingsGate::Run) && sssr & RINGS_READY == 0
    }

    /// Records a completed access for the step observer, if one is set.
    #[inline]
    pub fn observed(&mut self, kind: DspAccessKind, addr: u32, value: u16) {
        if let Some(s) = self.steps.as_mut() {
            s.push(DspAccess { kind, addr, value });
        }
    }

    /// The master ticks one 16-bit access to the memory view's region `i` waits under [`DspTiming`].
    pub fn wait_of(&self, i: u8) -> u64 {
        match self.roles.get(usize::from(i)) {
            Some(Role::Flash) => u64::from(self.timing.nor),
            Some(Role::Api | Role::Bank(_)) => u64::from(self.timing.shared),
            _ => 0,
        }
    }

    /// The master ticks a burst read (a cache fill) of `words` 16-bit words from region `i` waits: on the NOR, one
    /// random access, then [`DspTiming::nor_burst`] per further word; on a shared RAM, each word's wait.
    pub fn burst_of(&self, i: u8, words: u64) -> u64 {
        match self.roles.get(usize::from(i)) {
            Some(Role::Flash) if words > 0 => {
                u64::from(self.timing.nor) + (words - 1) * u64::from(self.timing.nor_burst)
            }
            Some(Role::Api | Role::Bank(_)) => words * u64::from(self.timing.shared),
            _ => 0,
        }
    }

    /// The memory view (program bytes; data word `w` at byte `2w`).
    #[must_use]
    pub fn mem(&self) -> &View {
        &self.views[MEM]
    }

    /// The I/O view (port `p` at byte `2p`): the RHEA dual view once attached ([`Lead3Instance::set_io_view`]), else
    /// empty.
    #[must_use]
    pub fn io_view(&self) -> &View {
        &self.views[IO]
    }

    /// Whether the I/O view holds the RHEA dual view.
    #[must_use]
    pub fn io_attached(&self) -> bool {
        !self.views[IO].regions().is_empty()
    }

    /// The role of the memory view's region `i`.
    #[must_use]
    pub fn role(&self, i: u8) -> Option<Role> {
        self.roles.get(usize::from(i)).copied()
    }

    /// The memory view's regions with their roles.
    pub fn regions(&self) -> impl Iterator<Item = (&Region, Role)> + '_ {
        self.views[MEM].regions().iter().zip(self.roles.iter().copied())
    }

    /// Watches the bytes every fetchable region reads, for the DSP's code.
    pub fn watch(&self, stores: &mut Stores) {
        let mut seen: Vec<(StoreId, u32, u32)> = Vec::new();
        for (r, role) in self.regions() {
            if let Some(b) = r.backing
                && role.fetchable()
                && !seen.contains(&(b.store, b.offset, r.size))
            {
                seen.push((b.store, b.offset, r.size));
                stores.watch(b.store, b.offset, r.size);
            }
        }
    }

    /// The MCU address of the byte at program address `a` of region `i`, where the MCU reaches it.
    pub fn mcu_of(&self, i: u8, a: u32) -> Option<u32> {
        let base = self.views[MEM].region(i)?.base;
        self.mcu_at
            .get(usize::from(i))
            .copied()
            .flatten()
            .map(|m| m + (a - base))
    }

    /// The MCU address where the ARM executes the byte at program address `a` of region `i`, if it does.
    pub fn arm_of(&self, i: u8, a: u32) -> Option<u32> {
        let base = self.views[MEM].region(i)?.base;
        self.arm_at
            .get(usize::from(i))
            .copied()
            .flatten()
            .map(|m| m + (a - base))
    }

    /// Whether the node owes the DSP's core code.
    #[inline]
    #[must_use]
    pub fn code_owed(&self) -> bool {
        self.dsp_code.owed()
    }

    /// Code ranges handed to the DSP and to the ARM since the node was built (not state).
    #[must_use]
    pub fn code_handed(&self) -> (u64, u64) {
        (self.dsp_code.handed, self.arm_code.handed)
    }

    /// Counts the DSP's access to bank `bank`, which the MCU holds, and announces the first [`ANNOUNCE`].
    #[inline]
    pub fn foreign_access(&mut self, fx: &mut ngfxe_emu_core::Effects, bank: u8, write: bool, a: u32, pc: u32) {
        self.events += 1;
        let f = &mut self.foreign[usize::from(bank & 15)];
        if write {
            f.writes += 1;
        } else {
            f.reads += 1;
        }
        if self.announced < ANNOUNCE {
            self.announced += 1;
            fx.print(
                Stream::Stderr,
                format_args!(
                    "BANK     bank {bank} {} by cdsp at pc=0x{pc:06X}, program byte 0x{a:06X}: the MCU holds it \
                     (DSP_DMIfCtrlR2); reported, not enforced",
                    if write { "written" } else { "read" },
                ),
            );
        }
    }

    /// The bus error `e` DSP `who`'s core raised and goes on from: counted by its place for the report, the first
    /// [`ANNOUNCE`] at a place a line each (a program may meet one over and over), and an event, which ends the core's
    /// run in its step.
    #[cold]
    pub fn bus_error(&mut self, fx: &mut ngfxe_emu_core::Effects, who: &str, e: &ngfxe_cpu_c55x::BusError) {
        self.events += 1;
        let n = match self.bus_errors.iter_mut().find(|(pc, _)| *pc == e.pc) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                self.bus_errors.push((e.pc, 1));
                1
            }
        };
        let last = u64::from(ANNOUNCE);
        if n <= last {
            let more = if n == last { "; more here are only counted" } else { "" };
            fx.print(Stream::Stderr, format_args!("lead3     {who} {e}{more}"));
        }
    }

    /// Whether DSP `who`'s core goes on with the instruction `f`, a reserved bit of which a later core's manual gives a
    /// meaning (`ngfxe_cpu_c55x::LaterForm`), as the older manual reads it. `false` unless the node was told to
    /// (`Switch::DspReadsOn`): the core stops there. The first time at an address is a line and an event, which ends the
    /// core's run in its step; such code may run over and over.
    #[cold]
    pub fn later_form(&mut self, fx: &mut ngfxe_emu_core::Effects, who: &str, f: &ngfxe_cpu_c55x::LaterForm) -> bool {
        if self.reads_on && !self.read_on.contains(&f.pc) {
            self.read_on.push(f.pc);
            self.events += 1;
            fx.print(Stream::Stderr, format_args!("lead3     {who} {f}"));
        }
        self.reads_on
    }

    /// Replaces the I/O view with `io` (a node's RHEA dual view, attached once) and forgets both views' remembered
    /// regions.
    pub fn set_io_view(&mut self, io: View<Be32>) {
        self.views[IO] = io;
        self.io_memo = [IoMemo::EMPTY; IO_MEMO];
        self.mem_memo = IoMemo::EMPTY;
    }
}
