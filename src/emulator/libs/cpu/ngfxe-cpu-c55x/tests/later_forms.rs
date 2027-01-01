// SPDX-License-Identifier: MPL-2.0

//! An instruction with a reserved bit set that a later core's manual gives a meaning (`ngfxe_isa_c55x::later`, the delta
//! register's `R2-LATER-FORMS`): the core stops when it is about to run it and not before, in both page models, alone,
//! in a pair, in a soft-dual packet and in an interrupt vector's slot; a bus may have it go on with the older manual's
//! instruction or leave it out.

mod support;

use ngfxe_cpu_c55x::{
    BareBus, BusFault, C55xBus, Config, CoreFacts, LaterForm, Lead3, Mode, Step, Stop, VectorSlot, int_line,
};
use ngfxe_emu_core::{Origin, Processor};
use ngfxe_isa_c55x::ROWS;
use ngfxe_isa_c55x::decode::{RowId, decode};
use ngfxe_isa_c55x::later::{LATER, reserved};
use support::{Asm, CODE, core_with};

const NOP: u8 = 0x20;
/// `AMOV AR1, AR2` by its row, and the bytes of it with `low` in its reserved bits.
const AMOV: RowId = 30;
const fn amov(low: u8) -> [u8; 3] {
    [0x14, 0x90 | low, 0xA1]
}
/// The rows, each once.
fn rows() -> impl Iterator<Item = RowId> {
    (0..ROWS.len() as RowId).filter(|r| reserved(*r) != 0)
}

/// Row `r` with `set` of its reserved bits and every field 0, but for `*AR0` as an operand byte and AR1, AR2 as the
/// address-phase rows' registers.
fn bytes_of(r: RowId, set: u64) -> Vec<u8> {
    let row = &ROWS[usize::from(r)];
    let fields = match (row.mem, row.bits.contains("SSSS")) {
        (Some(m), _) => 1 << (56 - 8 * u32::from(m)),
        (None, true) => 0x0090_A000_0000_0000,
        (None, false) => 0,
    };
    let word = row.value | fields | set;
    word.to_be_bytes()[..usize::from(row.len)].to_vec()
}

/// A core of `cfg` at `code` that can call, trap and be interrupted; AR0 points at RAM.
fn ready(cfg: Config, code: &[u8]) -> (Lead3<BareBus>, BareBus) {
    let (mut c, mut bus) = core_with(cfg, code);
    for n in 0..32 {
        support::p_unit::vector(&mut bus, 0x0100, n, 0x1800);
    }
    bus.load(0x1800, &[NOP; 4]);
    let r = c.regs_mut();
    (r.sp, r.ssp, r.sp_init, r.ssp_init) = (0x3000, 0x3800, true, true);
    (r.ivpd, r.ivph) = (0x0100, 0x0100);
    (r.ar, r.cdp, r.ac[0]) = ([0x2000; 8], 0x2100, 0x1900);
    (c, bus)
}

fn models() -> [Config; 2] {
    [Config::lead3(), Config::rev2()]
}

#[test]
fn the_core_stops_at_each_reserved_bit_and_runs_without() {
    assert_eq!(rows().count(), 11);
    for cfg in models() {
        for r in rows() {
            let (mut c, mut bus) = ready(cfg, &bytes_of(r, 0));
            assert_eq!(c.step(&mut bus), Step::Ran, "row {r}: {:?}", c.stopped());
            for bit in (0..64).map(|b| 1u64 << b).filter(|b| reserved(r) & b != 0) {
                let (mut c, mut bus) = ready(cfg, &bytes_of(r, bit));
                let before = *c.regs();
                assert_eq!(c.step(&mut bus), Step::Stopped, "row {r}, {bit:016X}");
                let at = c.stopped().copied().unwrap();
                assert_eq!((at.stop, at.pc, at.instret), (Stop::Later(r), CODE, 0), "{at}");
                assert!(at.to_string().contains("R2-LATER-FORMS"), "{at}");
                assert_eq!((*c.regs(), c.cycles()), (before, 0), "nothing of it ran");
                assert_eq!(c.step(&mut bus), Step::Stopped, "and it stays");
            }
        }
    }
}

/// Every instruction the later manual prints in those bits, in three settings of its own fields.
#[test]
fn the_core_stops_at_every_later_instruction() {
    for cfg in models() {
        for l in LATER {
            for fields in [0x5555_5555_5555_5555, 0xAAAA_AAAA_AAAA_AAAA, u64::MAX] {
                let mut w: u64 = 0;
                for (at, b) in (0..64).rev().zip(l.bits.bytes().filter(|b| *b != b' ')) {
                    w |= match b {
                        b'0' | b'E' => 0,
                        b'1' => 1 << at,
                        _ => fields & 1 << at,
                    };
                }
                // an operand byte that needs no extension
                if l.row == 238 {
                    w = (w & !(0xFF << 48)) | (0x21 << 48);
                }
                if w & reserved(l.row) == 0 {
                    continue;
                }
                let (mut c, mut bus) = ready(cfg, &w.to_be_bytes());
                assert_eq!(c.step(&mut bus), Step::Stopped, "{l:?}");
                let row = decode(&w.to_be_bytes()).known().unwrap().row;
                // where the byte behind the older instruction reads as a pair's second, one that pairs with nothing
                // stops for that
                let second = w >> (56 - 8 * u32::from(ROWS[usize::from(row)].len)) & 1 != 0;
                match c.stopped().unwrap().stop {
                    Stop::Pair(_) => assert!(second && matches!(row, 214..=216), "{l:?}"),
                    stop => assert_eq!(stop, Stop::Later(row), "{l:?}"),
                }
            }
        }
    }
}

#[test]
fn a_pair_s_second_and_a_packet_s_stop_the_bundle() {
    for cfg in models() {
        // AMOV AR1, AR2 || AMOV AR1, AR3, the second's bits set; the stop names the pair's address and the second's row
        let second = [0x15, 0x91, 0xB1];
        let (mut c, mut bus) = ready(cfg, &[&amov(0)[..], &second].concat());
        assert_eq!(c.step(&mut bus), Step::Stopped);
        assert_eq!(c.stopped().map(|s| (s.pc, s.stop)), Some((CODE, Stop::Later(AMOV))));
        // MOV *AR1, T0 with the same AMOV in one soft-dual packet
        for (low, want) in [(0, None), (1, Some(Stop::Later(AMOV))), (8, Some(Stop::Later(AMOV)))] {
            let (mut c, mut bus) = ready(cfg, &[0x8A, 0x21, 0xA4, 0x11, 0x90 | low]);
            let step = c.step(&mut bus);
            assert_eq!(c.stopped().map(|s| s.stop), want, "{low}");
            assert_eq!(step, if want.is_some() { Step::Stopped } else { Step::Ran });
            assert_eq!(c.regs().pc, if want.is_some() { CODE } else { CODE + 5 });
        }
        // a rule the pair breaks besides comes first: RESET pairs with nothing
        let (mut c, mut bus) = ready(cfg, &[0x94, 0x01, 0x15, 0x91, 0xB1]);
        assert_eq!(c.step(&mut bus), Step::Stopped);
        assert!(matches!(c.stopped().unwrap().stop, Stop::Pair(_)));
    }
}

#[test]
fn reading_over_such_bytes_stops_nothing() {
    // B over six bytes that are data, each pair of them such an instruction; decoding them stops nothing, and a pass
    // that goes on behind them runs to the end
    let data = [&amov(0x0F)[..], &[0x92, 0xFC, 0x94, 0xFF]].concat();
    let mut a = Asm::default();
    a.ins("0100101E 0LLLLLLL", &[(b'L', data.len() as u32)], None, &[]);
    a.bytes.extend(&data);
    a.bytes.extend([NOP, NOP]);
    for cfg in models() {
        let (mut c, mut bus) = ready(cfg, &a.bytes);
        for at in [CODE + 2 + data.len() as u32, CODE + 3 + data.len() as u32] {
            assert_eq!(c.step(&mut bus), Step::Ran);
            assert_eq!(c.regs().pc, at);
        }
        // the instruction before them, which reads the next one's bytes for the pair it may be
        let (mut c, mut bus) = ready(cfg, &[NOP, amov(1)[0], amov(1)[1], amov(1)[2]]);
        assert_eq!(c.step(&mut bus), Step::Ran);
        assert_eq!(c.step(&mut bus), Step::Stopped);
        assert_eq!(c.stopped().map(|s| (s.pc, s.instret)), Some((CODE + 1, 1)));
    }
}

#[test]
fn a_condition_that_lets_it_pass_stops_it_too() {
    // XCC TC1, TC1 = 0, then AMOV: with the bits 0 it is passed over; with one set its length is not known to be
    let xcc = |low| [&[0x96, 0x64][..], &amov(low)].concat();
    for cfg in models() {
        for (low, want) in [(0, Step::Ran), (1, Step::Stopped)] {
            let (mut c, mut bus) = ready(cfg, &xcc(low));
            assert!(c.set_mode(Mode::Tc1, false));
            assert_eq!(c.step(&mut bus), Step::Ran);
            assert_eq!(c.step(&mut bus), want, "{:?}", c.stopped());
            assert_eq!(c.regs().ar[2], 0x2000);
        }
    }
}

#[test]
fn a_bus_may_have_it_go_on_with_the_older_instruction() {
    for cfg in models() {
        for r in rows() {
            let (mut want, mut plain) = ready(cfg, &bytes_of(r, 0));
            assert_eq!(want.step(&mut plain), Step::Ran);
            for bit in (0..64).map(|b| 1u64 << b).filter(|b| reserved(r) & b != 0) {
                let (mut c, mut bus) = ready(cfg, &bytes_of(r, bit));
                bus.goes_on = true;
                assert_eq!(c.step(&mut bus), Step::Ran, "row {r}: {:?}", c.stopped());
                assert_eq!((*c.regs(), c.cycles()), (*want.regs(), want.cycles()), "row {r}");
                let told = LaterForm {
                    pc: CODE,
                    row: r,
                    instret: 0,
                    at_entry: false,
                };
                assert_eq!(bus.went_on, [told], "row {r}");
                assert!(told.to_string().starts_with("goes on at 001000h"), "{told}");
            }
        }
        // asked each time it comes up
        let (mut c, mut bus) = ready(cfg, &[&[0x4C, 0x02][..], &amov(1), &[NOP]].concat());
        bus.goes_on = true;
        support::run(&mut c, &mut bus, 5);
        assert_eq!((c.regs().pc, bus.went_on.len()), (CODE + 6, 3));
        // an instruction that is none stops all the same
        let (mut c, mut bus) = ready(cfg, &[0x93, 0, 0, 0]);
        bus.goes_on = true;
        assert_eq!(c.step(&mut bus), Step::Stopped);
        assert!(matches!(c.stopped().unwrap().stop, Stop::Unknown(_)));
    }
}

/// A bus that answers as told: once with a stall, as one that runs the bundle again elsewhere does.
struct Stalls {
    ram: BareBus,
    stall: bool,
}

impl ngfxe_emu_core::StepCrossing for Stalls {}

impl C55xBus for Stalls {
    const CORE: CoreFacts = CoreFacts {
        vector_slot: VectorSlot::Executed,
        ..CoreFacts::REFERENCE
    };

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.ram.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        self.ram.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.ram.write(word, value, at)
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        self.ram.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.ram.io_write(port, value, at)
    }
    fn may_stall(&mut self) -> bool {
        true
    }
    fn reads_on(&mut self, f: &LaterForm) -> Result<bool, BusFault> {
        if core::mem::take(&mut self.stall) {
            return Err(BusFault::Stall);
        }
        self.ram.reads_on(f)
    }
}

/// [`ready`]'s core on such a bus.
fn stalling(code: &[u8], stall: bool) -> (Lead3<Stalls>, Stalls) {
    let (c, ram) = ready(Config::rev2(), code);
    let mut mine = Lead3::new(Config::rev2());
    *mine.regs_mut() = *c.regs();
    mine.force_pc(CODE);
    (mine, Stalls { ram, stall })
}

#[test]
fn a_stall_there_runs_the_bundle_again() {
    for goes_on in [false, true] {
        let (mut c, mut bus) = stalling(&amov(1), true);
        bus.ram.goes_on = goes_on;
        let before = *c.regs();
        assert_eq!((c.step(&mut bus), *c.regs(), c.instret()), (Step::Idle, before, 0));
        let want = if goes_on { Step::Ran } else { Step::Stopped };
        assert_eq!(c.step(&mut bus), want);
        assert_eq!(bus.ram.went_on.len(), usize::from(goes_on));
    }
}

#[test]
fn it_may_be_left_out() {
    let (mut c, mut bus) = stalling(&[&amov(1)[..], &[NOP]].concat(), false);
    c.regs_mut().ar[1] = 0x1234;
    let mut want = *c.regs();
    assert_eq!(c.step(&mut bus), Step::Stopped);
    let report = c.stopped().copied();
    assert_eq!(report.map(|r| r.stop), Some(Stop::Later(AMOV)));
    assert_eq!(c.leave_out(&mut bus), report);
    want.pc = CODE + 3;
    assert_eq!((*c.regs(), c.instret()), (want, 1));
    assert_eq!(c.step(&mut bus), Step::Ran);
}

#[test]
fn a_vector_s_slot_stops_or_goes_on_alike() {
    for goes_on in [false, true] {
        let (mut c, mut bus) = stalling(&[NOP], false);
        bus.ram.goes_on = goes_on;
        bus.ram
            .load(0x01_0000 + 5 * 8 + 4, &[amov(1)[0], amov(1)[1], amov(1)[2], NOP]);
        c.regs_mut().ar[1] = 0x1234;
        c.regs_mut().ier = [1 << 5, 0];
        assert!(c.set_mode(Mode::Intm, false));
        Processor::set_irq_inputs(&mut c, int_line(5).unwrap());
        let step = c.step(&mut bus);
        let at = 0x01_0000 + 5 * 8 + 4;
        if goes_on {
            assert_eq!((step, c.regs().ar[2]), (Step::Ran, 0x1234));
            assert_eq!(
                bus.ram.went_on.iter().map(|f| (f.pc, f.at_entry)).collect::<Vec<_>>(),
                [(at, true)]
            );
        } else {
            assert_eq!(step, Step::Stopped);
            assert_eq!(c.stopped().map(|s| (s.pc, s.stop)), Some((at, Stop::Later(AMOV))));
        }
    }
}
