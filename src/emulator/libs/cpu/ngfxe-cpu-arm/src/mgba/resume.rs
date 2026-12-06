// SPDX-License-Identifier: MPL-2.0

//! Setting the core where a runner other than its step left it: a translated run's end ([`Arm7tdmi::land`],
//! `ngfxe-node-upp`'s `mcu_xlat`) and a waiting loop's recorded step ([`Arm7tdmi::set_iteration`], its `mcu_wait`).
//! The core writes what the runner wrote and counted, in the runner's order, then derives the rest as a step would,
//! `nextEvent = cycles + 1` included (as the binding's event hook leaves it).

use crate::mgba::MgbaBus;
use crate::mgba::cpu::{Arm7tdmi, MgbaCore};
use crate::mgba::tripwire::TRIP_N;
use crate::variant::CoreVariant;

/// Where a translated run left the core.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Landing {
    /// r0–r14 of the current mode (r15 follows from [`Landing::pc`]).
    pub r: [u32; 15],
    /// N, Z, C and V as the CPSR's bits 31–28 (every other bit clear); the rest of the CPSR is the core's.
    pub nzcv: u32,
    /// mGBA's `shifterOperand`.
    pub shifter_operand: u32,
    /// mGBA's `shifterCarryOut` (0, 1 or −1).
    pub shifter_carry_out: i32,
    /// The cycles the run counted: `cycles` moves by them (mGBA's `int32_t`, wrapping).
    pub cycles: i32,
    /// The ARM instructions it ran: the tripwire's checked ARM instructions move by them.
    pub arm_insns: u64,
    /// The Thumb instructions it ran: the tripwire's checked Thumb instructions move by them.
    pub thumb_insns: u64,
    /// The next instruction's address.
    pub pc: u32,
    /// Thumb state.
    pub thumb: bool,
}

/// The tripwire's counts and carry taint at the top of a recorded step, which [`Arm7tdmi::set_iteration`] puts back.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TripCounts {
    /// ARM instructions checked.
    pub n_arm: u64,
    /// Thumb instructions checked.
    pub n_thumb: u64,
    /// Thumb MULs whose C flag was left tainted.
    pub n_thumb_mul: u64,
    /// Executions of each form.
    pub n: [u64; TRIP_N],
    /// The C a MUL left is live.
    pub c_taint: bool,
    /// The MUL that set it.
    pub c_taint_pc: u32,
}

impl<V: CoreVariant, B: MgbaBus> Arm7tdmi<V, B> {
    /// Sets the core where a translated run `l` left it, then the state at `l.pc` as a step leaves it
    /// (`Arm7tdmi::xlat_land`): the T bit and fetch mask as `_ARMSetMode` leaves them, the fetch window, the pipeline
    /// refilled at no cost in cycles (the run counted them).
    #[inline]
    pub fn land(&mut self, bus: &mut B, l: &Landing) {
        let c = &mut self.core;
        c.gprs[..15].copy_from_slice(&l.r);
        c.cpsr = (c.cpsr & 0x0FFF_FFFF) | l.nzcv;
        c.shifter_operand = l.shifter_operand;
        c.shifter_carry_out = l.shifter_carry_out;
        c.cycles = c.cycles.wrapping_add(l.cycles);
        c.next_event = c.cycles.wrapping_add(1);
        let t = &mut self.bind.trip;
        t.n_arm += l.arm_insns;
        t.n_thumb += l.thumb_insns;
        self.xlat_land(bus, l.pc, l.thumb);
    }

    /// Sets the core to a waiting loop's recorded step: `core`, `cycles` with `nextEvent = cycles + 1`, and the
    /// tripwire's `counts`. The fetch window is kept but for the mask's bit 1, set as the Thumb state needs it.
    ///
    /// That bit is derived state outside [`MgbaCore`] (mGBA's `_ARMSetMode` keeps it for Thumb's halfword fetches and
    /// drops it for ARM's words), and can be stale: a parked loop resumes wherever the steps since left it (the 3220's
    /// idle spin runs an ARM routine within its Thumb pass), and a Thumb refill over an ARM mask would read its second
    /// halfword at the first's address. ARM fetches never read the bit.
    pub fn set_iteration(&mut self, core: &MgbaCore, cycles: i32, counts: &TripCounts) {
        self.core.clone_from(core);
        self.core.cycles = cycles;
        self.core.next_event = self.core.cycles + 1;
        if self.core.thumb && self.win.mask & 2 == 0 {
            let (r, m) = (self.win.region, self.win.mask | 2);
            self.set_fetch_window(r, m);
        }
        let t = &mut self.bind.trip;
        t.n_arm = counts.n_arm;
        t.n_thumb = counts.n_thumb;
        t.n_thumb_mul = counts.n_thumb_mul;
        t.n = counts.n;
        (t.c_taint, t.c_taint_pc) = (counts.c_taint, counts.c_taint_pc);
    }
}
