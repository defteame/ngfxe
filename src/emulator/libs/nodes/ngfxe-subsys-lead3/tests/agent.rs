// SPDX-License-Identifier: MPL-2.0

//! The agent on the bare harness: each gate reason, the local time when the gate opens, and the section. Programs are
//! built with `ngfxe-isa-c55x`'s encoder; no firmware byte is used.

#![allow(clippy::disallowed_methods)]

use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, int_line};
use ngfxe_emu_core::{GateReasons, IrqInputs, Origin, RunExit, Time};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_subsys_lead3::agent::{Agent, Inputs, SECTION, STALL};

/// The reset handler's program byte (internal RAM, past the MMR window).
const CODE: u32 = 0x1000;
/// The boot window: the reset vector's page after a hardware reset (IVPD = `0xFFFF`).
const WINDOW: u32 = 0x00FF_FF00;

fn ins(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
    out.extend_from_slice(
        encode_bits(bits, fields, false, ext, &[])
            .unwrap_or_else(|e| panic!("{bits}: {e:?}"))
            .bytes(),
    );
}

/// `MOV #1, port(#1)` (ICR's CPU domain), `IDLE`, `MOV #1, AR1`, `B $`; and where the `IDLE` ends.
fn program() -> (Vec<u8>, u32) {
    let mut p = Vec::new();
    ins(
        &mut p,
        "11100110 MMMMMMMM KKKKKKKK",
        &[(b'M', 0x51), (b'K', 1)],
        Some(1),
    );
    ins(&mut p, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None);
    let after_idle = CODE + p.len() as u32;
    ins(&mut p, "0011110E kkkkDDDD", &[(b'k', 1), (b'D', 9)], None);
    ins(&mut p, "0100101E 0LLLLLLL", &[(b'L', 0x7E)], None);
    (p, after_idle)
}

/// Sets both stack pointers, as the firmware's reset handler does first; until then the core takes no request and
/// wakes from no `IDLE`.
fn stacks<B: C55xBus>(a: &mut Agent<B>) {
    let r = a.core_mut().regs_mut();
    r.sp = 0x3000;
    r.ssp = 0x3800;
    r.sp_init = true;
    r.ssp_init = true;
}

/// 128 KiB of internal RAM with the program at [`CODE`], and the boot window holding the reset vector (32-bit stack,
/// [`CODE`]).
fn bus() -> BareBus {
    let mut b = BareBus::new();
    b.map_ram("internal RAM", 0, 0x2_0000);
    b.map_ram("boot window", WINDOW, 0x100);
    b.load(CODE, &program().0);
    b.load(
        WINDOW,
        &[
            0x6A,
            (CODE >> 16) as u8,
            (CODE >> 8) as u8,
            CODE as u8,
            0x20,
            0x20,
            0x20,
            0x20,
        ],
    );
    b
}

fn released() -> Inputs {
    Inputs {
        hold: false,
        ..Inputs::POWER_ON
    }
}

/// Held from power-on until the hold drops; then the local time is the node's and the handler runs to its `IDLE`.
#[test]
fn held_until_the_start_then_boots_to_its_idle() {
    let mut b = bus();
    let mut a: Agent<BareBus> = Agent::new(Config::lead3());
    assert_eq!(a.gate(), GateReasons::HOLD);
    assert_eq!(a.run(&mut b, Time(10_000)), RunExit::Gated);
    assert_eq!(a.core().instret(), 0, "a held agent runs nothing");
    // the start at node time 900
    assert!(a.sample(&released(), Time(900)));
    assert!(a.gate().is_open());
    assert_eq!(a.local(), Time(900), "the node's time when the gate opens");
    assert_eq!(a.run(&mut b, Time(900 + 90)), RunExit::Gated, "MOV ICR, then IDLE");
    assert!(a.gate().holds(GateReasons::IDLE));
    assert_eq!(a.core().regs().pc & 0x00FF_FFFF, program().1, "past the IDLE");
    assert_eq!(a.core().last().entry, None);
    assert_eq!((a.stats().releases, a.stats().idles), (1, 1));
    // no line change: it stays idle
    assert!(!a.sample(&released(), Time(2_000)));
    assert_eq!(a.run(&mut b, Time(3_000)), RunExit::Gated);
}

/// `IDLE` ends on a line change: an enabled request wakes the core at the node's time (INTM set, so not taken); a
/// request not enabled idles it again at once.
#[test]
fn idle_until_a_line_changes() {
    let mut b = bus();
    let mut a: Agent<BareBus> = Agent::new(Config::lead3());
    stacks(&mut a);
    a.sample(&released(), Time(0));
    assert_eq!(a.run(&mut b, Time(1_000)), RunExit::Gated);
    // a request IER does not enable
    let v6 = Inputs {
        lines: int_line(6).unwrap(),
        ..released()
    };
    assert!(a.sample(&v6, Time(5_000)));
    assert!(a.gate().is_open());
    assert_eq!(a.run(&mut b, Time(6_000)), RunExit::Gated);
    assert!(a.gate().holds(GateReasons::IDLE));
    assert_eq!(a.core().regs().ar[1], 0);
    // an enabled one wakes it
    a.core_mut().regs_mut().ier[0] |= 1 << 5;
    let v5 = Inputs {
        lines: int_line(5).unwrap(),
        ..released()
    };
    assert!(a.sample(&v5, Time(7_000)));
    assert_eq!(a.local(), Time(7_000));
    assert_eq!(a.run(&mut b, Time(7_500)), RunExit::Limit);
    assert_eq!(a.core().regs().ar[1], 1, "the code after IDLE ran");
    assert!(a.local() >= Time(7_500));
    assert_eq!(a.stats().wakes, 2);
}

/// A reset pulse is a hardware reset (the handler runs again to its `IDLE`); the hold, the clock control and the power
/// each hold the agent.
#[test]
fn a_reset_pulse_and_the_other_reasons() {
    let mut b = bus();
    let mut a: Agent<BareBus> = Agent::new(Config::lead3());
    stacks(&mut a);
    a.sample(&released(), Time(0));
    a.core_mut().regs_mut().ier[0] |= 1 << 5;
    assert_eq!(a.run(&mut b, Time(1_000)), RunExit::Gated);
    let woke = Inputs {
        lines: int_line(5).unwrap(),
        ..released()
    };
    a.sample(&woke, Time(1_000));
    assert_eq!(a.run(&mut b, Time(2_000)), RunExit::Limit);
    assert_eq!(a.core().regs().ar[1], 1);
    // the pulse
    let pulsed = Inputs { resets: 1, ..woke };
    a.sample(&pulsed, Time(2_000));
    assert_eq!(a.resets_seen(), 1);
    assert_eq!(a.core().regs().ar[1], 0, "the reset's registers");
    assert_eq!(
        a.run(&mut b, Time(3_000)),
        RunExit::Gated,
        "the handler again, to its IDLE"
    );
    assert_eq!(a.stats().resets, 1);
    // clock control, power, hold: each holds it until it goes
    for (i, reason) in [
        (
            Inputs {
                clock_stopped: true,
                ..pulsed
            },
            GateReasons::CLOCK_CONTROL,
        ),
        (
            Inputs {
                powered: false,
                ..pulsed
            },
            GateReasons::POWER,
        ),
        (Inputs { hold: true, ..pulsed }, GateReasons::HOLD),
    ] {
        a.sample(&i, Time(4_000));
        assert!(a.gate().holds(reason), "{reason:?}");
        let n = a.core().instret();
        assert_eq!(a.run(&mut b, Time(9_000)), RunExit::Gated);
        assert_eq!(a.core().instret(), n);
        a.sample(&pulsed, Time(5_000));
        assert!(!a.gate().holds(reason));
    }
}

/// The data word `Gate` holds, like the node's gate on the shared MDI RAM.
const HELD: u32 = 0x6010;

/// The harness with one held word: every access to [`HELD`] stalls while `held`.
struct Gate {
    inner: BareBus,
    held: bool,
}

impl C55xBus for Gate {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.inner.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        if self.held && word == HELD {
            return Err(BusFault::Stall);
        }
        self.inner.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        if self.held && word == HELD {
            return Err(BusFault::Stall);
        }
        self.inner.write(word, value, at)
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        self.inner.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.io_write(port, value, at)
    }
    fn irq_inputs(&mut self) -> Option<IrqInputs> {
        self.inner.irq_inputs()
    }
    fn may_stall(&mut self) -> bool {
        self.held
    }
}

impl ngfxe_emu_core::StepCrossing for Gate {}

/// The harness with the handler `MOV *(#HELD), T3; MOV #1, port(#1); IDLE; …` in place of [`program`]'s, held.
fn gate() -> Gate {
    let mut b = bus();
    let mut p = Vec::new();
    ins(&mut p, "1010DDDD MMMMMMMM", &[(b'M', 0x31), (b'D', 7)], Some(HELD));
    p.extend_from_slice(&program().0);
    b.load(CODE, &p);
    b.put_words(HELD, &[0x0C0D]);
    Gate { inner: b, held: true }
}

/// Set back to an earlier point, what the agent does again from there counts once.
#[test]
fn what_it_does_again_counts_once() {
    let mut b = bus();
    let mut a: Agent<BareBus> = Agent::new(Config::lead3());
    stacks(&mut a);
    a.sample(&released(), Time(0));
    let before = a.save();
    assert_eq!(a.run(&mut b, Time(100_000)), RunExit::Gated);
    let once = *a.stats();
    assert_eq!((once.releases, once.idles), (1, 1));
    a.restore(&before);
    assert_eq!(a.stats().idles, 0);
    assert_eq!(a.run(&mut b, Time(100_000)), RunExit::Gated);
    assert_eq!(*a.stats(), once);
}

/// An access to a held word gates the agent by [`STALL`] (not `IDLE`; no line wakes it) until the bus lets it through;
/// the wait is then charged as whole cycles and the bundle reruns. A reset pulse abandons the access; the section
/// carries a stall.
#[test]
fn a_stall_gates_the_agent_until_the_bus_lets_the_access_through() {
    let mut b = gate();
    let mut a: Agent<Gate> = Agent::new(Config::lead3());
    stacks(&mut a);
    a.sample(&released(), Time(900));
    assert_eq!(a.run(&mut b, Time(10_000)), RunExit::Gated);
    assert_eq!(a.gate(), STALL, "the stall, not IDLE");
    assert!(a.core().stalled());
    assert_eq!((a.core().instret(), a.stats().stalls, a.stats().idles), (0, 1, 0));
    let held = Inputs {
        bus_held: true,
        lines: int_line(5).unwrap(),
        ..released()
    };
    a.sample(&held, Time(5_000));
    assert_eq!(a.gate(), STALL, "held on; a line wakes no stall");
    assert_eq!(
        a.run(&mut b, Time(10_000)),
        RunExit::Gated,
        "a gated agent runs nothing"
    );
    // the section carries it
    struct Pair<'a>(&'a mut Agent<Gate>);
    impl Visit for Pair<'_> {
        fn visit(&mut self, v: &mut dyn Visitor) {
            Visit::visit(self.0, v);
            ngfxe_emu_core::Processor::visit(self.0.core_mut(), v);
        }
    }
    let saved = ngfxe_emu_state::save(SECTION.name, &mut Pair(&mut a)).unwrap();
    let mut back: Agent<Gate> = Agent::new(Config::lead3());
    ngfxe_emu_state::load(SECTION.name, &mut Pair(&mut back), &saved).unwrap();
    back.loaded();
    assert_eq!(back.gate(), STALL);
    assert!(back.core().stalled());
    // let through at 90,037: 90,037 − 900 master ticks, whole 18-tick cycles
    let (local, cycles) = (a.local(), a.core().cycles());
    b.held = false;
    let through = Inputs {
        bus_held: false,
        ..held
    };
    assert!(a.sample(&through, Time(90_037)));
    assert!(a.gate().is_open());
    let waited = (90_037 - local.0).div_ceil(18);
    assert_eq!(a.core().cycles(), cycles + waited, "the stall's cycles");
    assert_eq!(a.local(), Time(local.0 + waited * 18), "its time, to the cycle");
    assert_eq!(a.run(&mut b, Time(200_000)), RunExit::Gated);
    assert!(a.gate().holds(GateReasons::IDLE), "the handler on to its IDLE");
    assert_eq!(a.core().regs().t[3], 0x0C0D, "the held read, done");
    // a reset pulse abandons a stalled access
    let mut c = gate();
    let mut r: Agent<Gate> = Agent::new(Config::lead3());
    stacks(&mut r);
    r.sample(&released(), Time(0));
    assert_eq!(r.run(&mut c, Time(1_000)), RunExit::Gated);
    assert_eq!(r.gate(), STALL);
    r.sample(
        &Inputs {
            resets: 1,
            bus_held: true,
            ..released()
        },
        Time(2_000),
    );
    assert!(r.gate().is_open(), "the reset ends the stall");
    assert!(!r.core().stalled(), "the reset vector's fetch pending instead");
}

/// The section with the core's (`lead3`): a restore runs on as the run would have; a gate bit no reason names is
/// refused.
#[test]
fn the_section_restores_the_agent() {
    struct Pair<'a>(&'a mut Agent<BareBus>);
    impl Visit for Pair<'_> {
        fn visit(&mut self, v: &mut dyn Visitor) {
            Visit::visit(self.0, v);
            ngfxe_emu_core::Processor::visit(self.0.core_mut(), v);
        }
    }
    let mut b = bus();
    let mut a: Agent<BareBus> = Agent::new(Config::lead3());
    stacks(&mut a);
    a.sample(&released(), Time(0));
    assert_eq!(a.run(&mut b, Time(1_000)), RunExit::Gated);
    let saved = ngfxe_emu_state::save(SECTION.name, &mut Pair(&mut a)).unwrap();
    let mut back: Agent<BareBus> = Agent::new(Config::lead3());
    ngfxe_emu_state::load(SECTION.name, &mut Pair(&mut back), &saved).unwrap();
    back.loaded();
    assert_eq!(
        (back.gate(), back.resets_seen(), back.lines(), back.local()),
        (a.gate(), a.resets_seen(), a.lines(), a.local())
    );
    assert_eq!(back.core().regs().pc, a.core().regs().pc);
    // both woken by the same line at the same time run the same way
    let mut b2 = bus();
    for (x, bus) in [(&mut a, &mut b), (&mut back, &mut b2)] {
        x.core_mut().regs_mut().ier[0] |= 1 << 5;
        x.sample(
            &Inputs {
                lines: int_line(5).unwrap(),
                ..released()
            },
            Time(2_000),
        );
        assert_eq!(x.run(bus, Time(2_600)), RunExit::Limit);
    }
    assert_eq!(back.core().regs().ar[1], a.core().regs().ar[1]);
    assert_eq!(back.local(), a.local());
    // a gate bit no reason names
    let mut bad = saved.clone();
    bad[8] = 0x80; // the gate's low byte, after the reset count
    let e = ngfxe_emu_state::load(SECTION.name, &mut Pair(&mut back), &bad).unwrap_err();
    assert!(e.why.contains("a reason this agent never holds"), "{}", e.why);
}
