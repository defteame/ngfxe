// SPDX-License-Identifier: MPL-2.0

//! A bus that holds an access ([`BusFault::Stall`]: the node's gate on the shared MDI RAM, SSSR bit 0). The core undoes
//! the bundle (registers, pointer modification and tripwires; no count, no cycle) and runs it again whole once the bus
//! lets it through, seeing the memory as it is then. No interrupt is taken ahead of a stalled bundle. A write before
//! the held access stops instead, since no undoing takes it back. The wait is charged as whole cycles, and the section
//! carries a stall.

mod support;

use ngfxe_cpu_c55x::{BareBus, BusError, BusFault, C55xBus, Config, LEAD3_SECTION, Lead3, Mode, Step, Stop, int_line};
use ngfxe_emu_core::{IrqInputs, Origin, Processor, Time};
use ngfxe_emu_state::{load, save};
use ngfxe_isa_c55x::operand::ar_indirect as ar;
use support::{Asm, CODE, core_with};

/// The held window, data words `[lo, hi)`: an odd first word, so a long word can straddle its edge.
const WINDOW: (u32, u32) = (0x2001, 0x2100);
/// A word inside it.
const IN: u32 = 0x2010;
/// A word before it, which no bus here holds.
const OUT: u32 = 0x2000;

const NOP: &str = "0010000E";
const MOV_SMEM_DST: &str = "1010DDDD MMMMMMMM";
const MOV_K16_SMEM: &str = "11111011 MMMMMMMM KKKKKKKK KKKKKKKK";
const MOV_AC_DBL: &str = "11101011 MMMMMMMM xxss10x0";
const RETI: &str = "0100100E xxxxx101";
/// `*(#k23)`.
const ABS23: u32 = 0x31;

/// A bus over the RAM harness whose [`WINDOW`] holds every data access while `held`, and says so before each bundle
/// ([`C55xBus::may_stall`]) unless `unannounced`. With `undoes`, it puts back the bundle's own writes before it answers
/// a stall ([`C55xBus::undoes_writes`]), from the old words it kept since the bundle began.
struct Gate {
    inner: BareBus,
    held: bool,
    stalls: u64,
    unannounced: bool,
    undoes: bool,
    kept: Vec<(u32, u16)>,
    /// A bus error heard is kept, not answered with a stall.
    tells: bool,
}

impl Gate {
    fn holds(&self, word: u32) -> bool {
        self.held && (WINDOW.0..WINDOW.1).contains(&word)
    }
}

impl C55xBus for Gate {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.inner.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        if self.holds(word) {
            return Err(self.stall());
        }
        self.inner.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        if self.holds(word) {
            return Err(self.stall());
        }
        if self.undoes {
            let old = self.inner.word(word).unwrap_or(0);
            self.kept.push((word, old));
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
        self.kept.clear();
        self.held && !self.unannounced
    }
    fn entry_may_stall(&mut self) -> bool {
        self.undoes && self.may_stall()
    }
    fn undoes_writes(&self) -> bool {
        self.undoes
    }
    fn bus_error(&mut self, e: &BusError) -> Result<(), BusFault> {
        if !self.tells {
            return Err(self.stall());
        }
        self.inner.bus_error(e)
    }
}

impl Gate {
    /// A stall: the bundle's own writes put back first when the bus undoes them.
    fn stall(&mut self) -> BusFault {
        self.stalls += 1;
        while let Some((w, old)) = self.kept.pop() {
            self.inner.put_words(w, &[old]);
        }
        BusFault::Stall
    }
}

impl ngfxe_emu_core::StepCrossing for Gate {}

/// `code` at [`CODE`] on a core in the firmware's configuration over a held [`Gate`].
fn gated(code: &[u8]) -> (Lead3<Gate>, Gate) {
    let (_, inner) = core_with(Config::lead3(), code);
    let mut c: Lead3<Gate> = Lead3::new(Config::lead3());
    c.force_pc(CODE);
    (
        c,
        Gate {
            inner,
            held: true,
            stalls: 0,
            unannounced: false,
            undoes: false,
            kept: Vec::new(),
            tells: true,
        },
    )
}

/// `MOV *AR1+, T3; NOP` with AR1 at [`IN`]; the word there reads `v`.
fn read_program(v: u16) -> (Lead3<Gate>, Gate, u32) {
    let mut a = Asm::default();
    a.ins(MOV_SMEM_DST, &[(b'M', ar(1, 1)), (b'D', 7)], None, &[]);
    let after = a.here(CODE);
    a.ins(NOP, &[], None, &[]);
    let (mut c, mut bus) = gated(&a.bytes);
    bus.inner.put_words(IN, &[v]);
    c.regs_mut().ar[1] = IN as u16;
    (c, bus, after)
}

#[test]
fn a_held_read_is_undone_and_runs_again_whole_once_let_through() {
    let (mut c, mut bus, after) = read_program(0x1234);
    for k in 1..=3 {
        assert_eq!(c.step(&mut bus), Step::Idle, "held: attempt {k}");
        assert!(c.stalled());
        assert_eq!(bus.stalls, k);
        let r = c.regs();
        assert_eq!(
            (r.pc, r.ar[1], r.t[3]),
            (CODE, IN as u16, 0),
            "undone: no pointer step, no load"
        );
        assert_eq!((c.instret(), c.cycles()), (0, 0), "no count, no cycle");
        assert!(c.stopped().is_none(), "a stall is no stop");
    }
    // another master writes the word while the core waits; then the bus lets the access through
    bus.inner.put_words(IN, &[0x5678]);
    bus.held = false;
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert!(!c.stalled());
    let r = c.regs();
    assert_eq!(r.t[3], 0x5678, "the access sees the memory as it is when it proceeds");
    assert_eq!((r.pc, r.ar[1]), (after, IN as u16 + 1), "the whole bundle, once");
    assert_eq!(c.instret(), 1);
    assert_eq!(c.step(&mut bus), Step::Ran, "and on");
}

/// `MOV T1, *AR2 || MOV *AR3, T0` with AR3 at MMR 12h, whose read is a bus error (`L3-SD-YMEM-MMR`), and AR2 at `to`.
fn stores_beside_a_bus_error(to: u32) -> (Lead3<Gate>, Gate) {
    use ngfxe_isa_c55x::encode::encode_bits;
    let store = encode_bits("1100SSSS MMMMMMMM", &[(b'S', 5)], false, None, &[]).unwrap();
    let load = encode_bits(MOV_SMEM_DST, &[(b'D', 4)], false, None, &[]).unwrap();
    let p = ngfxe_isa_c55x::soft_dual::encode_memory(&store, &load, 2 << 3, 3 << 3).unwrap();
    let (mut c, bus) = gated(&[p.bytes(), &[0x20, 0x20]].concat());
    let r = c.regs_mut();
    (r.ar[2], r.ar[3]) = (to as u16, 0x0012);
    (r.t[0], r.t[1]) = (0x0AAA, 0x0BBB);
    (c, bus)
}

/// Such a packet's bundle stalled twice, nothing of it left, then let through: the bus told of one bus error.
fn a_bus_error_undone_and_told_once(c: &mut Lead3<Gate>, bus: &mut Gate, to: u32) {
    for _ in 0..2 {
        assert_eq!(c.step(bus), Step::Idle);
        assert!(c.stalled() && bus.inner.bus_errors.is_empty());
        assert_eq!((c.regs().ifr[1], c.regs().t[0]), (0, 0x0AAA));
        assert_ne!(bus.inner.word(to), Some(0x0BBB));
    }
    (bus.held, bus.tells) = (false, true);
    assert_eq!(c.step(bus), Step::Ran);
    assert_eq!((c.regs().ifr[1], c.regs().t[0]), (1 << 8, 0));
    assert_eq!(bus.inner.word(to), Some(0x0BBB));
    let e = &bus.inner.bus_errors;
    assert_eq!(e.len(), 1, "once: {e:?}");
    assert_eq!((e[0].pc, e[0].mmr, e[0].instret), (CODE, 0x12, 0));
}

#[test]
fn a_bus_error_of_a_held_bundle_is_told_once_it_runs() {
    let (mut c, mut bus) = stores_beside_a_bus_error(IN);
    a_bus_error_undone_and_told_once(&mut c, &mut bus, IN);
}

/// A bus that has the bundle run again as it is told, its write already made: a first run apart's (`ngfxe-node-tiku`).
#[test]
fn a_bus_may_hold_the_bundle_as_it_hears_of_its_bus_error() {
    let (mut c, mut bus) = stores_beside_a_bus_error(OUT);
    (bus.undoes, bus.tells) = (true, false);
    a_bus_error_undone_and_told_once(&mut c, &mut bus, OUT);
}

#[test]
fn a_held_write_is_undone_too() {
    let mut a = Asm::default();
    a.ins(MOV_K16_SMEM, &[(b'M', ABS23), (b'K', 0xBEEF)], Some(IN), &[]);
    let (mut c, mut bus) = gated(&a.bytes);
    assert_eq!(c.step(&mut bus), Step::Idle);
    assert!(c.stalled());
    assert_eq!(bus.inner.word(IN), Some(0), "nothing written while held");
    bus.held = false;
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert_eq!(bus.inner.word(IN), Some(0xBEEF));
    assert_eq!(c.instret(), 1);
}

/// Arms `c` for interrupts: both stack pointers, IVPD page `0x0100`, `NOP; RETI` handlers at `0x011000 + n × 0x40`,
/// INTM clear, every maskable vector enabled. Returns vector 5's handler.
fn armed(c: &mut Lead3<Gate>, bus: &mut Gate) -> u32 {
    let mut h = Asm::default();
    h.ins(NOP, &[], None, &[]);
    h.ins(RETI, &[], None, &[]);
    for n in 0..32u32 {
        let target = 0x01_1000 + n * 0x40;
        let rec = [
            0x6A,
            (target >> 16) as u8,
            (target >> 8) as u8,
            target as u8,
            0x20,
            0x20,
            0x20,
            0x20,
        ];
        bus.inner.load(0x01_0000 | n << 3, &rec);
        bus.inner.load(target, &h.bytes);
    }
    let r = c.regs_mut();
    (r.sp, r.ssp, r.sp_init, r.ssp_init) = (0x3000, 0x3800, true, true);
    (r.ivpd, r.ivph) = (0x0100, 0x0100);
    r.ier = [0xFFFC, 0x07FF];
    let _placed = c.set_mode(Mode::Intm, false);
    0x01_1000 + 5 * 0x40
}

#[test]
fn nothing_is_taken_ahead_of_a_stalled_bundle() {
    let (mut c, mut bus, after) = read_program(0x1234);
    let v5 = armed(&mut c, &mut bus);
    assert_eq!(c.step(&mut bus), Step::Idle);
    // a request arrives while the core waits on its bus: the stalled bundle finishes first
    c.set_irq_inputs(int_line(5).unwrap());
    bus.held = false;
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert_eq!(c.regs().pc, after, "the stalled bundle ran, no interrupt ahead of it");
    assert_eq!(c.last().entry, None);
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert_eq!(c.regs().pc, v5 + 1, "then the interrupt, at the next boundary");
    // the control: the same request before an unheld bundle is taken at its boundary
    let (mut d, mut dbus, _) = read_program(0x1234);
    let _ = armed(&mut d, &mut dbus);
    dbus.held = false;
    d.set_irq_inputs(int_line(5).unwrap());
    assert_eq!(d.step(&mut dbus), Step::Ran);
    assert_eq!(d.regs().pc, v5 + 1);
}

#[test]
fn a_write_before_the_held_access_stops_instead() {
    // MOV AC0, dbl(*(#2000h)): the high word at 2000h (outside the window, written), the low at 2001h (held), so the
    // bundle cannot run again whole
    let mut a = Asm::default();
    a.ins(MOV_AC_DBL, &[(b'M', ABS23), (b's', 0)], Some(WINDOW.0 - 1), &[]);
    let (mut c, mut bus) = gated(&a.bytes);
    c.regs_mut().ac[0] = 0x0011_2233;
    assert_eq!(c.step(&mut bus), Step::Stopped);
    assert!(!c.stalled());
    let rep = c.take_stop().unwrap();
    assert!(matches!(rep.stop, Stop::Invalid(w) if w.contains("stalled")), "{rep}");
    assert_eq!(bus.inner.word(WINDOW.0 - 1), Some(0x0011), "the write that happened");
}

/// The same bundle on a bus that puts back the bundle's own write before it answers the stall: undone and run again
/// whole once let through, both words written then.
#[test]
fn a_write_before_the_held_access_the_bus_put_back_is_undone_too() {
    let mut a = Asm::default();
    a.ins(MOV_AC_DBL, &[(b'M', ABS23), (b's', 0)], Some(WINDOW.0 - 1), &[]);
    let (mut c, mut bus) = gated(&a.bytes);
    bus.undoes = true;
    c.regs_mut().ac[0] = 0x0011_2233;
    let at = c.regs().pc;
    assert_eq!(c.step(&mut bus), Step::Idle);
    assert!(c.stalled() && c.stopped().is_none());
    assert_eq!(bus.inner.word(WINDOW.0 - 1), Some(0), "the write put back");
    assert_eq!((c.regs().pc, c.instret(), c.cycles()), (at, 0, 0), "undone");
    bus.held = false;
    assert_eq!(c.step(&mut bus), Step::Ran);
    assert_eq!(
        (bus.inner.word(WINDOW.0 - 1), bus.inner.word(WINDOW.0)),
        (Some(0x0011), Some(0x2233)),
        "the whole bundle, once"
    );
    assert_eq!(c.instret(), 1);
}

/// An interrupt's entry whose context save meets the held window at its second pair of words, on a bus that puts back
/// what the entry wrote: a stop with the stall as its report and the registers as before the boundary. With the report
/// taken and the access let through, the entry is made whole, as it would have been.
#[test]
fn an_entry_the_bus_put_back_is_made_again_whole() {
    let run = |held: bool| {
        let (mut c, mut bus) = gated(&[0x20, 0x20]);
        let v5 = armed(&mut c, &mut bus);
        // the first pair of the save lies past the window, the second in it
        (c.regs_mut().sp, c.regs_mut().ssp) = (WINDOW.1 as u16 + 1, 0x3800);
        (bus.held, bus.undoes) = (held, true);
        c.set_irq_inputs(int_line(5).unwrap());
        if held {
            let before = *c.regs();
            for k in 1..=2 {
                assert_eq!(c.step(&mut bus), Step::Stopped, "held: attempt {k}");
                assert_eq!((*c.regs(), c.instret(), c.cycles()), (before, 0, 0), "undone");
                assert_eq!(bus.inner.word(WINDOW.1), Some(0), "the write put back");
                let rep = c.take_stop().unwrap();
                assert!(
                    matches!(
                        rep.stop,
                        Stop::Unmapped {
                            fault: BusFault::Stall,
                            write: true,
                            ..
                        }
                    ),
                    "{rep}"
                );
                assert!(!c.stalled());
            }
            bus.held = false;
        }
        assert_eq!(c.step(&mut bus), Step::Ran);
        assert_eq!((c.regs().pc, c.last().entry), (v5 + 1, Some((5, CODE))), "taken, once");
        assert_ne!(bus.inner.word(WINDOW.1), Some(0));
        let saved: Vec<_> = (0..4).map(|k| bus.inner.word(WINDOW.1 - k)).collect();
        (*c.regs(), c.instret(), c.cycles(), saved)
    };
    assert_eq!(run(true), run(false));
}

/// A stall the bus did not announce ([`C55xBus::may_stall`] false before the bundle): the core kept nothing to undo the
/// bundle with, so it stops and reports the held access.
#[test]
fn a_stall_the_bus_did_not_announce_stops() {
    let (mut c, mut bus, _) = read_program(0x1234);
    bus.unannounced = true;
    assert_eq!(c.step(&mut bus), Step::Stopped);
    assert!(!c.stalled());
    let rep = c.take_stop().unwrap();
    assert!(
        matches!(
            rep.stop,
            Stop::Unmapped {
                fault: BusFault::Stall,
                write: false,
                ..
            }
        ),
        "{rep}"
    );
    assert_eq!(bus.stalls, 1);
}

#[test]
fn a_bus_that_never_stalls_keeps_nothing_and_says_so() {
    let (_, mut bus) = core_with(Config::lead3(), &[]);
    assert!(!bus.may_stall());
    // an unheld gate costs what the plain harness does
    let (mut c, mut g, _) = read_program(7);
    g.held = false;
    assert_eq!(c.step(&mut g), Step::Ran);
    assert_eq!((c.cycles(), g.stalls), (1, 0));
}

#[test]
fn the_wait_is_whole_cycles_of_the_core() {
    let (mut c, _) = gated(&[]);
    c.set_local(Time(1_000));
    c.wait_until(Time(1_000 + 37)); // 18 master ticks a cycle: 37 ticks are 3 cycles
    assert_eq!((c.local(), c.cycles()), (Time(1_054), 3));
    c.wait_until(Time(900));
    assert_eq!(
        (c.local(), c.cycles()),
        (Time(1_054), 3),
        "nothing when the time is behind"
    );
}

#[test]
fn the_section_carries_a_stall() {
    let (mut c, mut bus, after) = read_program(0x1234);
    assert_eq!(c.step(&mut bus), Step::Idle);
    let s = save(LEAD3_SECTION.name, &mut c).unwrap();
    let (mut d, mut dbus, _) = read_program(0x1234);
    load(LEAD3_SECTION.name, &mut d, &s).unwrap();
    assert!(d.stalled(), "the stalled bundle, to run again");
    for (x, b) in [(&mut c, &mut bus), (&mut d, &mut dbus)] {
        b.held = false;
        assert_eq!(x.step(b), Step::Ran);
        assert_eq!(x.regs().pc, after);
    }
    assert_eq!(c.regs(), d.regs());
}
