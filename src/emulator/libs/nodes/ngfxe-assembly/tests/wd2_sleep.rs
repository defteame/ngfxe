// SPDX-License-Identifier: MPL-2.0

//! The MCU's sleep on the WD2 boards, on a synthetic ARM program: a store to the system controller's `CCR.CLEAR` naming
//! bit 25 stops the MCU until an interrupt, whatever raises it, and the machine passes the time to the same bytes step
//! by step, by the sleep skip and under the full audit. No firmware or other external input.

// `assemble` and its request are built with the UPP node
#![cfg(all(feature = "wd2", feature = "node-upp"))]

use ngfxe_assembly::runner::BasicRunner;
use ngfxe_assembly::{AnyNode, Assembled, LaidImage, Request, assemble};
use ngfxe_catalogue::FirmwareIdentity;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::NetId;
use ngfxe_emu_core::build::LaidMedia;
use ngfxe_emu_core::surface::{Applied, Input, PhoneIo};
use ngfxe_emu_machine::{Audit, RunStop};
use ngfxe_node_wd2::levers::{ALL, MCU_STRETCH, MCU_XLAT};
use ngfxe_node_wd2::{NOR_SLOT, Wd2Node, board_facts, mdi, wiring};

/// The boards: Timer0's counts in the kernel's tick, and a direct key of the five-way key's with the GPIO line it pulls
/// low.
const BOARDS: [(&str, u32, &str, u16); 2] = [("rh51-r1", 482_421, "select", 7), ("nhl10-8414", 406_250, "down", 23)];
/// Steps a guest second.
const SECOND: u64 = 26_000_000;
/// The kernel's tick, 15,625 µs, in steps.
const TICK: u64 = SECOND / 64;
/// Steps the program needs to its sleep, and from its wake to its mark, with room.
const ROOM: u64 = 2_000;

// The registers, by the v3.2E register map [C:fw], each as its driver reaches it.
const TIMER: u32 = 0x0C12_0A00;
const IRQ_ENABLE: u32 = 0x0C12_0108;
const FIQ_ENABLE: u32 = 0x0C12_01C8;
const CCR_SET: u32 = 0x0C12_0014;
const CCR_CLEAR: u32 = 0x0C12_0018;
/// The IRQ controller's `SOURCE` of its third bank, where nothing is enabled.
const IRQ_SOURCE_2: u32 = 0x0C12_0194;
const CTSI: u32 = 0x0C15_0000;
const PUP: u32 = 0x0C15_0200;
const RAM: u32 = 0x0A00_0000;
/// The MCU's stop in `CCR.CLEAR`.
const STOP: u32 = 1 << 25;

/// An ARM program from the reset vector.
#[derive(Default)]
struct Program(Vec<u32>);

impl Program {
    /// LDR Rn, \[PC\], then B past the literal.
    fn literal(&mut self, r: u32, value: u32) {
        self.0.extend([0xE59F_0000 | (r << 12), 0xEA00_0000, value]);
    }

    fn write(&mut self, address: u32, value: u32) {
        self.literal(0, address);
        self.literal(1, value);
        self.0.push(0xE580_1000); // STR R1, [R0]
    }

    fn write_half(&mut self, address: u32, value: u16) {
        self.literal(0, address);
        self.literal(1, u32::from(value));
        self.0.push(0xE1C0_10B0); // STRH R1, [R0]
    }

    fn read_half(&mut self, address: u32) {
        self.literal(0, address);
        self.0.push(0xE1D0_10B0); // LDRH R1, [R0]
    }

    /// Timer `n` run once for `count`.
    fn timer(&mut self, n: u32, count: u32) {
        let t = TIMER + 0x20 * n;
        self.write(t + 4, 1);
        self.write(t + 0x10, count);
        self.write(t + 8, 0);
    }

    /// Source `n` of a controller enabled, at its bank 0's `ENABLE` `at`.
    fn source(&mut self, at: u32, n: u16) {
        self.write(at + 0x40 * u32::from(n / 32), 1 << (n % 32));
    }

    /// The CTSI's IRQ source `net` (`0x400` on) let through, its output at the IRQ controller enabled.
    fn ctsi(&mut self, net: NetId) {
        let n = u32::from(net.0) - 0x400;
        self.write_half(CTSI + 0x0A + 4 * (2 + n / 16), 1 << (15 - n % 16));
        self.source(IRQ_ENABLE, wiring::CASCADE_IRQ);
    }

    /// The sleep as the cellular software makes it, the core's interrupts masked: the stop, its bit set again, then the
    /// mark in the RAM's first word.
    fn stop(&mut self) {
        self.write(RAM, 0);
        self.write(CCR_CLEAR, STOP);
        self.write(CCR_SET, STOP);
        self.write(RAM, 1);
    }

    /// The sleep, then a loop.
    fn sleep(&mut self) {
        self.stop();
        self.0.push(0xEAFF_FFFE); // B .
    }

    /// The word at `address` read for ever.
    fn poll(&mut self, address: u32) {
        self.literal(0, address);
        self.0.extend([0xE590_1000, 0xEAFF_FFFD]); // LDR R1, [R0]; B back to it
    }
}

/// `board`'s machine with `program` at its reset vector, the power key up.
fn machine(board: &str, program: &Program) -> Assembled {
    let resolved = ngfxe_catalogue::resolve(&FirmwareIdentity::default(), Some(board)).unwrap();
    let node = ResolvedNode::of(resolved.board, resolved.board.step_node.id).unwrap();
    let mut nor = vec![0xFF; board_facts(&node).unwrap().nor_bytes()];
    for (i, word) in program.0.iter().enumerate() {
        nor[4 * i..4 * i + 4].copy_from_slice(&word.to_le_bytes());
    }
    let mut req = Request::new(
        resolved,
        LaidMedia::one(NOR_SLOT, nor.into_boxed_slice()),
        LaidImage::default(),
    );
    req.power_hold = Some(0);
    req.world.cell = None;
    assemble(req).unwrap_or_else(|e| panic!("{board}: {e}"))
}

fn node(a: &Assembled) -> &Wd2Node {
    let AnyNode::Wd2(n) = a.machine.step_node() else {
        panic!("a WD2 board")
    };
    n
}

fn run(a: &mut Assembled, until: u64) {
    let mut runner = BasicRunner {
        quiet: true,
        ..BasicRunner::default()
    };
    assert_eq!(a.machine.run(&mut runner, until), RunStop::Reached);
}

/// The program's mark: 1 once the instruction after the stop has run.
fn mark(a: &Assembled) -> u32 {
    node(a).fab().word(RAM).expect("the SDRAM")
}

/// What ends a sleep.
enum Wake {
    /// A timer of the program's own, the steps it takes from the store that starts it.
    Timer(u32, u32, u64),
    /// Timer3 at the FIQ controller, its request masked in the core as the IRQs are.
    Fiq,
    /// The five-way key pressed, its GPIO line low.
    Key,
    /// A line of the 2G body's, through the CTSI.
    Ctsi(NetId),
}

/// The MCU stops at the store and runs on at each interrupt the controllers would deliver: Timer0, as the light sleep
/// sets it; Timer5, as the deep sleep does, 512 counts for each of the kernel's ticks; a FIQ; a key; the power chip; the
/// DSP's mailbox; the CTSI's sleep clock. Nothing runs before it, and a source left disabled ends nothing.
#[test]
fn every_interrupt_ends_the_mcu_s_sleep() {
    for (board, tick, key, line) in BOARDS {
        let light = tick * 5;
        for (what, wake) in [
            ("Timer0", Wake::Timer(0, light, 5 * TICK)),
            ("Timer5", Wake::Timer(5, 5 * 512, 5 * TICK)),
            ("a FIQ", Wake::Fiq),
            ("the five-way key", Wake::Key),
            ("the power chip", Wake::Ctsi(wiring::UEM_INT)),
            ("the DSP's mailbox", Wake::Ctsi(mdi::NETS.d2m)),
            ("the sleep clock's event", Wake::Ctsi(NetId(0x407))),
        ] {
            let mut p = Program::default();
            // another timer ends meanwhile, its source left disabled
            p.timer(4, 100_000);
            match wake {
                Wake::Timer(n, count, _) => {
                    p.source(IRQ_ENABLE, n as u16);
                    p.timer(n, count);
                }
                Wake::Fiq => {
                    p.source(FIQ_ENABLE, 3);
                    p.timer(3, light);
                }
                Wake::Key => p.source(IRQ_ENABLE, 29 + 2 * line), // IrqGPIO<line>Low
                Wake::Ctsi(net) => p.ctsi(net),
            }
            p.sleep();
            let mut a = machine(board, &p);
            run(&mut a, ROOM);
            assert!(node(&a).core().waiting(), "{board}, {what}: the MCU stops");
            let at = match wake {
                Wake::Timer(_, _, steps) => steps,
                _ => 5 * TICK,
            };
            run(&mut a, at - 1);
            assert!(node(&a).core().waiting(), "{board}, {what}: still stopped");
            assert_eq!(mark(&a), 0, "{board}, {what}: nothing ran");
            match wake {
                Wake::Key => {
                    let keys = a.resolved.board.keys.keys;
                    let id = keys.iter().position(|k| k.name == key).expect("the key") as u16;
                    assert!(matches!(
                        a.machine.step_node_mut().input(&Input::Key { id, down: true }),
                        Applied::Done { .. }
                    ));
                }
                Wake::Ctsi(net) => {
                    let AnyNode::Wd2(n) = a.machine.step_node_mut() else {
                        panic!("a WD2 board")
                    };
                    n.fab_mut().cx.fx.raise(net);
                    n.fab_mut().device_phase(true);
                }
                Wake::Timer(..) | Wake::Fiq => {}
            }
            run(&mut a, at + 2 * ROOM);
            assert!(!node(&a).core().waiting(), "{board}, {what}: the MCU runs on");
            assert_eq!(mark(&a), 1, "{board}, {what}: from the instruction after the store");
        }
    }
}

/// A frame leaves on the MBUS as the cellular software sends one, and the MCU sleeps on both sides of it: the bus is idle
/// as soon as the USART is on, and again after the idle interrupt's acknowledge, for its line stays high; a byte written
/// has gone out at the FIQ controller and is back, for the phone hears itself. With transmitting off, the byte read and
/// the idle interrupt masked, nothing more comes, nor does anything with the USART off.
#[test]
fn a_frame_on_the_mbus_ends_the_mcu_s_sleep_and_lets_it_sleep_again() {
    let idle = 1 << (15 - (wiring::MBUS.idle.0 - 0x400) % 16);
    for (board, ..) in BOARDS {
        for (what, on, steps, wakes) in [
            ("the USART off", false, 0, false),
            ("the idle bus", true, 0, true),
            ("the idle bus, acknowledged", true, 1, true),
            ("a byte sent", true, 2, true),
            ("the frame over", true, 3, false),
        ] {
            let mut p = Program::default();
            p.write_half(PUP + 0x1C, 0x8000); // CR2: the reset command
            p.write_half(PUP + 0x20, if on { 6 } else { 0 }); // CR1: the USART on
            p.ctsi(wiring::MBUS.idle);
            if steps > 0 {
                p.stop();
                p.write_half(CTSI + 0x100, idle); // acknowledged
            }
            if steps > 1 {
                p.write_half(CTSI + 0x10, idle); // masked
                p.write_half(CTSI + 0x0A, 1); // the USART's interrupt, group 0 bit 0, let through
                p.source(FIQ_ENABLE, wiring::CASCADE_FIQ);
                p.write_half(PUP + 0x1C, 0x1000); // CR2: receiving on
                p.write_half(PUP + 0x22, 0x1F); // DR: the byte
                p.write_half(PUP + 0x1C, 0x0800); // CR2: transmitting on
            }
            if steps > 2 {
                p.stop();
                p.write_half(PUP + 0x1C, 0x0008); // CR2: transmitting off
                p.read_half(PUP + 0x22); // the byte back
                p.write_half(CTSI + 0xB8, 1); // acknowledged
            }
            p.sleep();
            let mut a = machine(board, &p);
            run(&mut a, 2 * ROOM);
            assert_eq!(mark(&a), u32::from(wakes), "{board}, {what}");
            assert_eq!(node(&a).core().waiting(), !wakes, "{board}, {what}");
        }
    }
}

/// Three kernel ticks with a sleep of one in them: the sleep skip leaves the machine byte for byte as the general steps do,
/// taken one by one so that none is skipped, and as the full audit does, which checks a skip against the steps it
/// replaces: at the sleep's start, in it and at its end. A state saved asleep, loaded into a new machine, sleeps on to
/// the same bytes.
#[test]
fn the_sleep_skip_changes_nothing() {
    const AUDITED: u64 = 40;
    for (board, ..) in BOARDS {
        let mut p = Program::default();
        p.source(IRQ_ENABLE, 5);
        p.timer(5, 512);
        p.sleep();
        let mut skipped = machine(board, &p);
        run(&mut skipped, 3 * TICK);
        let st = *skipped.machine.stats();
        assert!(st.sleep_skipped > TICK * 9 / 10, "{board}: the sleep skipped, {st:?}");
        let mut audited = machine(board, &p);
        for from in [ROOM, TICK / 2, TICK - AUDITED / 2] {
            run(&mut audited, from);
            let before = audited.machine.stats().audited;
            audited.machine.audit_mode(Audit::Full);
            run(&mut audited, from + AUDITED);
            audited.machine.audit_mode(Audit::Off);
            assert!(audited.machine.stats().audited > before, "{board}: a skip checked");
        }
        run(&mut audited, 3 * TICK);
        let mut stepped = machine(board, &p);
        for s in 1..=TICK + ROOM {
            run(&mut stepped, s);
        }
        assert_eq!(stepped.machine.stats().sleep_skipped, 0, "{board}: none skipped");
        run(&mut stepped, 3 * TICK);
        let state = |a: &mut Assembled| a.machine.save().unwrap();
        let want = state(&mut stepped);
        assert!(state(&mut skipped) == want, "{board}: the skip against the steps");
        assert!(state(&mut audited) == want, "{board}: the audit against the steps");
        let mut first = machine(board, &p);
        run(&mut first, TICK / 2);
        let saved = state(&mut first);
        let mut second = machine(board, &p);
        second.machine.load(&saved).unwrap();
        assert!(node(&second).core().waiting(), "{board}: loaded asleep");
        assert!(state(&mut second) == saved, "{board}: the loaded state saved again");
        run(&mut second, 3 * TICK);
        assert!(
            state(&mut second) == want,
            "{board}: the loaded machine against the steps"
        );
    }
}

/// The app's speed switches over a sleep and a poll of an empty `SOURCE` after it: the batches of whole steps end at the
/// store that stops the MCU and start again after the wake, the poll's passes are replayed, and the machine is byte for
/// byte the one without the switches, under the full audit too; and so with the MCU's stretch beside them.
#[test]
fn the_speed_switches_change_nothing_about_a_sleep() {
    const AUDITED: u64 = 40;
    for (board, ..) in BOARDS {
        let mut p = Program::default();
        p.source(IRQ_ENABLE, 5);
        p.timer(5, 512);
        p.stop();
        // the request that ended the sleep answered: its line down, as the poll's replay wants it
        p.write(TIMER + 0x20 * 5 + 8, 0);
        p.poll(IRQ_SOURCE_2);
        let switched = |stretch: bool| {
            let mut a = machine(board, &p);
            for name in ALL
                .into_iter()
                .filter(|n| stretch || ![MCU_STRETCH, MCU_XLAT].contains(n))
            {
                assert!(a.machine.step_node_mut().set_speed(name, true), "{board}: {name}");
            }
            a
        };
        let state = |a: &mut Assembled| a.machine.save().unwrap();
        let mut plain = machine(board, &p);
        run(&mut plain, 3 * TICK);
        let want = state(&mut plain);
        for stretch in [false, true] {
            let mut fast = switched(stretch);
            run(&mut fast, TICK / 2);
            assert!(node(&fast).core().waiting(), "{board}: the MCU stops in a batch");
            run(&mut fast, 3 * TICK);
            let st = *fast.machine.stats();
            assert!(st.sleep_skipped > TICK * 9 / 10, "{board}: the sleep skipped, {st:?}");
            assert!(st.plain_steps > TICK, "{board}: batches after the wake, {st:?}");
            assert_eq!(node(&fast).mcu_stretches().1 > 0, stretch, "{board}: in stretches");
            assert!(node(&fast).poll_replays().0 > 0, "{board}: the poll's passes replayed");
            assert_eq!(mark(&fast), 1, "{board}: the MCU ran on");
            assert!(state(&mut fast) == want, "{board}: the switches on against off");
            let mut audited = switched(stretch);
            for from in [0, TICK - AUDITED / 2, 2 * TICK] {
                run(&mut audited, from);
                audited.machine.audit_mode(Audit::Full);
                run(&mut audited, from + AUDITED);
                audited.machine.audit_mode(Audit::Off);
            }
            run(&mut audited, 3 * TICK);
            assert!(state(&mut audited) == want, "{board}: under the audit");
        }
    }
}
