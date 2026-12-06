// SPDX-License-Identifier: MPL-2.0

//! The bare harness's peripherals and calls, on programs built in code (not cut from firmware): a polling loop that the
//! table's rule ends and log-and-latch does not; the latch keeps what was written while a rule changes what a read
//! returns; answered reads are counted; a function called from the trampoline returns, stops or runs out of its
//! budget.

mod support;

use ngfxe_c55x_deltas::Tag;
use ngfxe_c55x_kit::dct4::BARE_PERIPHERALS;
use ngfxe_c55x_kit::dct4::call::{Ended, TRAMPOLINE, call, trampoline};
use ngfxe_cpu_c55x::harness::periph::{Answer, PortRule};
use ngfxe_cpu_c55x::{BareBus, C55xBus, Config, Mode, Step};
use ngfxe_emu_core::Origin;
use support::{Asm, CODE, PORT16, core_with};

const NOP: &str = "0010000E";

/// A poll as the firmware writes them: `loop: BTST #bit, port(#p), TC1; BCC loop, TC1` (until the bit reads 0) or
/// `!TC1` (until it reads 1).
fn poll(a: &mut Asm, port: u16, bit: u8, until_set: bool) {
    let at = a.here(CODE);
    a.ins(
        "11011100 MMMMMMMM kkkkxx00",
        &[(b'M', PORT16), (b'k', u32::from(bit))],
        Some(u32::from(port)),
        &[],
    ); // BTST #bit, port(#p), TC1
    let end = a.here(CODE) + 3;
    let back = (at.wrapping_sub(end)) & 0xFF;
    a.ins(
        "0000010E xCCCCCCC LLLLLLLL",
        &[(b'C', if until_set { 0x74 } else { 0x64 }), (b'L', back)],
        None,
        &[],
    ); // BCC loop, !TC1 or TC1
}

const LOCK: [PortRule; 1] = [PortRule {
    port: 0x4000,
    block: "DSPPLL",
    offset: 0,
    register: "PLLCR",
    answer: Answer::Lock { bit: 0, settle: 2 },
    tag: Tag::S,
    evidence: "the test",
    machine: "the test",
}];

#[test]
fn a_pll_poll_ends_with_its_rule_and_not_without() {
    // write the register, wait for the lock to drop, then for it to come back (the shape `init` has)
    let mut a = Asm::default();
    a.ins(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', PORT16), (b'K', 0x4A50)],
        Some(0x4000),
        &[],
    ); // MOV #4A50h, port(#4000h)
    poll(&mut a, 0x4000, 0, false); // until bit 0 reads 0
    poll(&mut a, 0x4000, 0, true); // until bit 0 reads 1
    let len = a.bytes.len() as u32;
    for (rules, ends) in [(&LOCK[..], true), (&[][..], false)] {
        let (mut c, bus) = core_with(Config::lead3(), &a.bytes);
        let mut bus = bus.with_peripherals(rules);
        let mut steps = 0;
        while steps < 200 && c.regs().pc < CODE + len {
            assert_eq!(c.step(&mut bus), Step::Ran);
            steps += 1;
        }
        assert_eq!(c.regs().pc >= CODE + len, ends, "rules {}", rules.len());
        if ends {
            assert_eq!(bus.ports()[&0x4000].value, 0x4A50, "the latch keeps what was written");
            assert_eq!(
                bus.answered(0x4000),
                3,
                "two unlocked reads (the settle), then a locked one"
            );
        }
    }
}

#[test]
fn a_ready_rule_sets_its_bit_on_every_read_and_the_rest_stays_log_and_latch() {
    let mut bus = BareBus::new().with_peripherals(&BARE_PERIPHERALS);
    let o = Origin::default();
    bus.io_write(0x8490, 0x0305, o).unwrap();
    assert_eq!(bus.io_read(0x8490, o).unwrap(), 0x1305);
    assert_eq!(bus.io_read(0x8381, o).unwrap(), 0x1000, "ready before any write");
    bus.io_write(0x8491, 0x0305, o).unwrap();
    assert_eq!(bus.io_read(0x8491, o).unwrap(), 0x0305, "no rule: the latch");
    assert_eq!(
        (bus.answered(0x8490), bus.answered(0x8381), bus.answered(0x8491)),
        (1, 1, 0)
    );
    assert_eq!(bus.ports()[&0x8490].value, 0x0305);
    // the PLL: locked before a write, unlocked for the settle after one
    assert_eq!(bus.io_read(0x4000, o).unwrap() & 1, 1);
    bus.io_write(0x4000, 0x4A50, o).unwrap();
    assert_eq!(bus.io_read(0x4000, o).unwrap(), 0x4A50);
    assert_eq!(bus.io_read(0x4000, o).unwrap(), 0x4A51);
    // the log records what the reads returned
    let log = bus.io_log();
    assert_eq!(log[1].value, 0x1305);
    assert!(!log[1].write);
}

/// A function of `kind`: 0 is `MOV #5, AR1; RET`, 1 a stop, any other a loop.
fn function(kind: u8) -> Vec<u8> {
    let mut a = Asm::default();
    match kind {
        0 => {
            a.ins("0011110E kkkkDDDD", &[(b'k', 5), (b'D', 9)], None, &[]); // MOV #5, AR1
            a.ins("0100100E xxxxx100", &[], None, &[]); // RET
        }
        1 => a.bytes.push(0x8A), // an unassigned head: a stop
        _ => {
            a.ins(NOP, &[], None, &[]);
            a.ins("0100101E 0LLLLLLL", &[(b'L', 0x7D)], None, &[]); // B back to the NOP
        }
    }
    a.bytes
}

#[test]
fn a_call_returns_stops_or_runs_out() {
    let entry = CODE + 0x40;
    for (kind, want) in [(0u8, "returned"), (1, "stopped"), (2, "budget")] {
        let (mut c, mut bus) = core_with(Config::lead3(), &[]);
        bus.load(entry, &function(kind));
        let r = c.regs_mut();
        (r.sp, r.ssp, r.sp_init, r.ssp_init) = (0x3000, 0x3800, true, true);
        c.set_mode(Mode::Intm, true);
        let rep = call(&mut c, &mut bus, entry, 1000);
        let got = match rep.ended {
            Ended::Returned => "returned",
            Ended::Stopped(_) => "stopped",
            Ended::Budget => "budget",
            Ended::Idle => "idle",
        };
        assert_eq!(got, want, "kind {kind}");
        if kind == 0 {
            assert_eq!(c.regs().ar[1], 5);
            assert_eq!(rep.instructions, 3, "CALL, MOV, RET");
            assert_eq!(
                (c.regs().sp, c.regs().ssp),
                (0x3000, 0x3800),
                "the stacks back where they were"
            );
            assert_eq!(rep.pc, TRAMPOLINE + 4);
        }
    }
    // the trampoline: CALL P24 (four bytes) and a branch to itself
    let t = trampoline(0x12_3456);
    assert_eq!(t.len(), 6);
    assert_eq!(&t[1..4], &[0x12, 0x34, 0x56]);
}
