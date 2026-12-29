// SPDX-License-Identifier: MPL-2.0

//! A bundle left out at a node's word ([`Lead3::leave_out`]): the core stops at an instruction whose effect it does not
//! know, then goes on behind it with the registers the bundle began with. Repeats, loops and conditions count as if it
//! had run. Bytes that are no instruction, an access that failed and a bundle that had already written are not left out.

mod support;

use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, Lead3, Mode, Step, Stop, StopReport};
use ngfxe_emu_core::Origin;
use ngfxe_isa_c55x::operand::ar_indirect as ar;
use support::{Asm, CODE, core_with};

/// `MOV #40h, MDP05`, a row of the Lead3's alone: three bytes revision 2 knows the length of and nothing more.
const DELTA: [u8; 3] = [0x16, 0x04, 0x01];
const NOP: u8 = 0x20;
const MOV_SRC_SMEM: &str = "1100SSSS MMMMMMMM"; // not-a-model-name: an opcode bit pattern
const RPT_K8: &str = "0100110E kkkkkkkk";
const XCC: &str = "10010110 0CCCCCCC";

/// The RAM harness as a bus that may stall, as one behind a memory management unit does, or (`false`) says it can't.
struct Kept(BareBus, bool);

impl ngfxe_emu_core::StepCrossing for Kept {}

impl C55xBus for Kept {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.0.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        self.0.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.0.write(word, value, at)
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        self.0.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.0.io_write(port, value, at)
    }
    fn may_stall(&mut self) -> bool {
        self.1
    }
}

/// A core of revision 2 at `code`.
fn at(code: &[u8]) -> (Lead3<Kept>, Kept) {
    let mut bus = Kept(core_with(Config::rev2(), code).1, true);
    let mut c = Lead3::new(Config::rev2());
    c.force_pc(CODE);
    assert!(c.set_mode(Mode::C54cm, false));
    bus.0.load(0x0400 << 1, &[0; 16]);
    (c, bus)
}

/// The stop the next step meets, and what the core says of leaving it out.
fn stops(c: &mut Lead3<Kept>, bus: &mut Kept) -> (StopReport, Option<StopReport>) {
    assert_eq!(c.step(bus), Step::Stopped);
    let report = c.stopped().copied().unwrap();
    (report, c.leave_out(bus))
}

#[test]
fn an_instruction_without_an_effect_is_left_out_whole() {
    // found by its decode: the next instruction follows, everything else is as it was but the counts
    let (mut c, mut bus) = at(&[DELTA[0], DELTA[1], DELTA[2], NOP]);
    c.regs_mut().ar[3] = 0x1234;
    let before = *c.regs();
    let (report, left) = stops(&mut c, &mut bus);
    assert!(matches!(report.stop, Stop::NotInModel(_)), "{report}");
    assert_eq!(left, Some(report));
    let mut want = before;
    want.pc = CODE + 3;
    assert_eq!((*c.regs(), c.instret(), c.cycles()), (want, 1, 1));
    assert_eq!(c.stopped(), None);
    assert_eq!((c.step(&mut bus), c.regs().pc), (Step::Ran, CODE + 4));
    // found while it runs: MOV AR1, *AR3+ to data word 5, a register that is none; its pointer stays
    let mut a = Asm::default();
    a.ins(MOV_SRC_SMEM, &[(b'S', 9), (b'M', ar(3, 1))], None, &[]);
    a.bytes.push(NOP);
    let (mut c, mut bus) = at(&a.bytes);
    c.regs_mut().ar[3] = 5;
    let (report, left) = stops(&mut c, &mut bus);
    assert_eq!(report.stop, Stop::UnknownMmr { addr: 5, write: true });
    assert_eq!(left, Some(report));
    assert_eq!((c.regs().ar[3], c.regs().pc), (5, CODE + 2));
}

#[test]
fn repeats_and_conditions_go_on_round_it() {
    // RPT #2 and the instruction three times
    let mut a = Asm::default();
    a.ins(RPT_K8, &[(b'k', 2)], None, &[]);
    a.bytes.extend(DELTA);
    a.bytes.push(NOP);
    let (mut c, mut bus) = at(&a.bytes);
    assert_eq!(c.step(&mut bus), Step::Ran);
    for pc in [CODE + 2, CODE + 2, CODE + 5] {
        let (report, left) = stops(&mut c, &mut bus);
        assert_eq!((report.pc, left), (CODE + 2, Some(report)));
        assert_eq!(c.regs().pc, pc);
    }
    assert_eq!((c.step(&mut bus), c.instret()), (Step::Ran, 5));
    // XCC with a reserved condition: no verdict on what follows, which runs
    let mut a = Asm::default();
    a.ins(XCC, &[(b'C', 0x67)], None, &[]);
    a.bytes.extend([0x22, 0x9A]); // MOV AR1, AR2
    let (mut c, mut bus) = at(&a.bytes);
    c.regs_mut().ar[1] = 0x55AA;
    let (report, left) = stops(&mut c, &mut bus);
    assert_eq!((report.stop, left), (Stop::Condition(0x67), Some(report)));
    assert_eq!((c.step(&mut bus), c.regs().ar[2]), (Step::Ran, 0x55AA));
}

#[test]
fn a_failed_access_and_bytes_that_are_none_stay() {
    // no instruction; an access nothing answers; an instruction on a bus that keeps nothing
    let mut a = Asm::default();
    a.ins(MOV_SRC_SMEM, &[(b'S', 9), (b'M', ar(3, 1))], None, &[]);
    for (code, keeps) in [(&[0xFF, 0, 0, 0][..], true), (&a.bytes[..], true), (&DELTA[..], false)] {
        let (mut c, mut bus) = at(code);
        bus.1 = keeps;
        (c.regs_mut().ar[3], c.regs_mut().arh[3]) = (0, 0x7E);
        let (report, left) = stops(&mut c, &mut bus);
        assert_eq!((left, c.stopped().copied()), (None, Some(report)), "{report}");
        assert_eq!(c.regs().pc, CODE);
    }
    assert!(Stop::Invalid("").leaves_out() && !Stop::StackConfig.leaves_out());
}
