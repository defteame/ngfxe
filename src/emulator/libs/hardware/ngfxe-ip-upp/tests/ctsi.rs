// SPDX-License-Identifier: MPL-2.0

//! The CTSI's device tests: the interrupt controller (`irq`), the MCU timer (`timer`), the registered event, the
//! source audit and the call timer (`regevent`), UEMINT, the MCU clock gate, the saved state and the ports (`rest`),
//! and TIKU's revision (`tiku`).
//!
//! The fixture holds a context, the controller as its own interrupt fabric (a raise from inside an access is deferred
//! and drained after the access; a raise from a tick or from outside lands at once), every register access through the
//! device bracket, and the ports (`Wiring`: what the block called, in order).

#[path = "ctsi/irq.rs"]
mod irq;
#[path = "ctsi/regevent.rs"]
mod regevent;
#[path = "ctsi/rest.rs"]
mod rest;
#[path = "ctsi/tiku.rs"]
mod tiku;
#[path = "ctsi/timer.rs"]
mod timer;

use ngfxe_emu_bus::{Contract, Device, Slot};
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, AccessKind, AddrSpace, BusChange, Ctx, EffectSink, Effects, FaultPolicy, MasterId,
    NetId, Origin, ResetKind, Width,
};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_upp::clock;
use ngfxe_ip_upp::ctsi::{self, AckPort, Ctsi, CtsiPorts, RegEvents};
use ngfxe_ip_upp::reset_latch::ResetLatch;

/// `HW_UEMInt`, group 2 bit 15: the source the UEM's line drives on the UPP8M (the node's wiring,
/// `ngfxe_node_upp::wiring::UEM_INT`).
const UEM_INT: u32 = 0x400;
/// `HW_D2MInt`, group 2 bit 10: the MDI's d2m interrupt on the UPP8M (`ngfxe_node_upp::wiring::MDI`).
const MDI_D2M: u32 = 0x405;

/// The fixture's spy on the raises that reach the fabric.
#[derive(Default)]
struct Spy {
    n_raise: u32,
    last_src: u32,
    unknown: Vec<u32>,
}

/// The fabric: the CTSI's own `raise_source`/`lower_source`, behind the spy.
struct Fabric<'a> {
    ctsi: &'a mut Ctsi,
    spy: &'a mut Spy,
}

impl EffectSink for Fabric<'_> {
    fn raise(&mut self, net: NetId) {
        self.spy.n_raise += 1;
        self.spy.last_src = u32::from(net.0);
        if let Err(u) = self.ctsi.raise_source(u32::from(net.0)) {
            self.spy.unknown.push(u.0);
        }
    }
    fn lower(&mut self, net: NetId) {
        self.ctsi.lower_source(u32::from(net.0));
    }
    fn bus_change(&mut self, _: BusChange) {}
}

/// A call the block made through its ports.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Hook {
    Ack { group: u32, bits: u16 },
    Clock { now: u64, sfs: u16, cc1: u16 },
    Arr { pc: u32, value: u32 },
}

/// The ports, recorded: the acknowledge, the SIM clock and the reset path as [`Hook`]s, the DSP's registered events as
/// the RET of each. One recorder stands for all four peers.
#[derive(Default)]
struct Wiring {
    hooks: Vec<Hook>,
    regev: Vec<u32>,
}

impl CtsiPorts for Wiring {
    fn ack(&mut self, group: u32, bits: u16) {
        self.hooks.push(Hook::Ack { group, bits });
    }
    fn sim_clock(&mut self, _: &mut Effects, now: u64, sfs: u16, cc1: u16) {
        self.hooks.push(Hook::Clock { now, sfs, cc1 });
    }
    fn regevent(&mut self, ret: u32) {
        self.regev.push(ret);
    }
    fn arr_write(&mut self, pc: u32, value: u32) {
        self.hooks.push(Hook::Arr { pc, value });
    }
}

struct Fix {
    ctx: Ctx,
    ctsi: Ctsi,
    spy: Spy,
    pc: u32,
    lr: u32,
    ports: Wiring,
}

impl Fix {
    /// A fresh controller, bound as the fabric, with the access context of the firmware's `hw_irq_enable` (a real call
    /// site).
    fn new(name: &'static str) -> Fix {
        Fix {
            ctx: Ctx::new(name),
            ctsi: Ctsi::new(),
            spy: Spy::default(),
            pc: 0x0134_BEB6,
            lr: 0x0134_BE1A,
            ports: Wiring::default(),
        }
    }

    /// The timer's fixture: the clock at 32 machine ticks per 32,768 Hz edge, MTPLR ← 0x9F as the firmware's
    /// `wos_upp.c` writes it.
    fn timer(name: &'static str) -> Fix {
        let mut f = Fix::new(name);
        f.ctsi.set_clock(T_MACHINE_HZ, T_INPUT_HZ).unwrap();
        f.wr16(ctsi::MTPLR, ctsi::PRESCALER_9F);
        f
    }

    fn access(&self, off: u32, kind: AccessKind) -> Access {
        let ac = AccessCtx {
            master: MasterId::MCU,
            origin: Origin {
                pc: self.pc,
                lr: self.lr,
                mode: 0,
            },
            attrs: AccessAttrs::CPU,
            time: clock::time(self.ctx.now),
        };
        Access::new(&ac, AddrSpace::Data, off, Width::W16, kind)
    }

    fn drain(&mut self) {
        let mut fab = Fabric {
            ctsi: &mut self.ctsi,
            spy: &mut self.spy,
        };
        self.ctx.drain(&mut fab);
    }

    fn rd16(&mut self, off: u32) -> u16 {
        let a = self.access(off, AccessKind::Read);
        let cb = self.ctx.fx.enter_callback(false);
        let v = self.ctsi.read_with(&a, &mut self.ctx.fx, &mut self.ports);
        if self.ctx.fx.leave_callback(cb) {
            self.drain();
        }
        (v & 0xFFFF) as u16
    }

    fn wr16(&mut self, off: u32, v: u16) {
        let a = self.access(off, AccessKind::Write);
        let cb = self.ctx.fx.enter_callback(true);
        self.ctsi
            .write_with(&a, u32::from(v), &mut self.ctx.fx, &mut self.ports);
        if self.ctx.fx.leave_callback(cb) {
            self.drain();
        }
    }

    /// A raise from the ordinary path: acts at once.
    fn raise(&mut self, id: u32) {
        self.ctx.fx.raise(NetId(id as u16));
        self.drain();
    }

    fn lower(&mut self, id: u32) {
        self.ctx.fx.lower(NetId(id as u16));
        self.drain();
    }

    /// The device phase at `ctx.now`: raises applied at once.
    fn tick(&mut self) {
        let now = self.ctx.now;
        self.ctsi.tick(now, &mut self.ctx.fx, &mut self.ports);
        self.drain();
    }

    /// The DSP's side (`Ctsi::dsp_*`, outside any access): the arrivals its sync returns go to the recorder (`Wiring`).
    fn dsp_read_scc(&mut self) -> u32 {
        let now = self.ctx.now;
        let (scc, ev) = self.ctsi.dsp_read_scc(now, &mut self.ctx.fx);
        self.drain();
        self.take_arrivals(ev);
        scc
    }

    fn dsp_write_ret(&mut self, ret: u32) {
        let now = self.ctx.now;
        let ev = self.ctsi.dsp_write_ret(now, &mut self.ctx.fx, ret);
        self.drain();
        self.take_arrivals(ev);
    }

    fn take_arrivals(&mut self, ev: RegEvents) {
        for _ in 0..ev.count {
            self.ports.regev.push(ev.ret);
        }
    }

    fn reset(&mut self) {
        self.ctsi.reset(ResetKind::Purx, &mut self.ctx);
    }

    fn peek(&self, off: u32) -> u32 {
        self.ctsi.peek_at(off, self.ctx.now)
    }

    /// Group 2's pending word without the four level-high software interrupts.
    fn latched2(&mut self) -> u16 {
        self.rd16(0x0100) & (0xFFFF ^ ctsi::SWINT_MASK)
    }

    /// The arrivals the DSP's port saw, and the RET of the last.
    fn rg_spy(&self) -> (usize, u32) {
        (self.ports.regev.len(), self.ports.regev.last().copied().unwrap_or(0))
    }
}

/// The firmware's own group-descriptor table: `{pending, mask_set, mask_clear}` \[C\].
const GROUPS: [(u32, u32, u32); 7] = [
    (0x00B8, 0x0008, 0x000A),
    (0x00BA, 0x000C, 0x000E),
    (0x0100, 0x0010, 0x0012),
    (0x0102, 0x0014, 0x0016),
    (0x0104, 0x0018, 0x001A),
    (0x0106, 0x001C, 0x001E),
    (0x0108, 0x0020, 0x0022),
];

fn pending(g: usize) -> u32 {
    GROUPS[g].0
}
fn mask_set(g: usize) -> u32 {
    GROUPS[g].1
}
fn mask_clear(g: usize) -> u32 {
    GROUPS[g].2
}

fn reg_name(off: u32) -> Option<&'static str> {
    match ctsi::REGS.slot(off) {
        Some(Slot::Reg(s)) => Some(s.name),
        Some(Slot::Reserved) => Some("(reserved)"),
        _ => None,
    }
}

const T_INPUT_HZ: u32 = ctsi::TIMER_INPUT_HZ_DEFAULT;
const T_PERIOD: u64 = 32;
const T_MACHINE_HZ: u64 = T_INPUT_HZ as u64 * T_PERIOD;
const DIV: u64 = ctsi::DIVIDE_9F as u64;
