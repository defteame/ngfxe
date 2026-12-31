// SPDX-License-Identifier: MPL-2.0

//! The chip's reset and the phone's power on the WD2 boards, on synthetic ARM programs that look at what the phones'
//! boot looks at: `CTSIARR`, whose bits tell a reset of the chip from a power-up, then the power chip's status and
//! events, which tell what switched the phone on. No firmware or other external input.

// `assemble` and its request are built with the UPP node
#![cfg(all(feature = "wd2", feature = "node-upp"))]

use std::hash::{DefaultHasher, Hasher};

use ngfxe_assembly::runner::BasicRunner;
use ngfxe_assembly::{AnyNode, Assembled, LaidImage, Request, assemble};
use ngfxe_catalogue::FirmwareIdentity;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{LaidMedia, LaidMedium};
use ngfxe_emu_core::surface::{Applied, Input, PhoneIo, PlugHow, Switch};
use ngfxe_emu_core::{Diag, DiagEvent, NodeId, PowerMode, StepNode};
use ngfxe_emu_machine::{Audit, Fire, Flow, MachineEvent, RunStop, Runner};
use ngfxe_node_wd2::levers::ALL;
use ngfxe_node_wd2::{MMC_SLOT, NOR_SLOT, Wd2Node, board_facts};

/// The boards.
const BOARDS: [&str; 2] = ["rh51-r1", "nhl10-8414"];
/// Steps a guest second.
const SECOND: u64 = 26_000_000;
/// The power chip's power-up sequence, in steps.
const SEQUENCE: u64 = SECOND * 2_405 / 10_000;
/// Steps a program needs from its start to its end, with room.
const ROOM: u64 = 4_000;

// The registers, by the v3.2E register map [C:fw].
const TIMER: u32 = 0x0C12_0A00;
const GPIO: u32 = 0x0C12_0C00;
const DIF: u32 = 0x0C12_1200;
const PLL: u32 = 0x0C14_9000;
const CTSIARR: u32 = 0x0C15_0000;
const PUP: u32 = 0x0C15_0200;
const CBUS: u32 = 0x0C15_0400;
/// The byte in on-chip RAM the cellular software leaves its reason to reset in.
const REASON: u32 = 0x0C00_428E;
/// Where the programs leave what they saw: their starts since the memory was last lost, `CTSIARR`, the power chip's
/// status and its events, one word each; and a routine laid in the SDRAM with the sum it counts.
const RAM: u32 = 0x0A00_0000;
const STARTS: u32 = RAM;
const ARR_SEEN: u32 = RAM + 4;
const STATUS_SEEN: u32 = RAM + 8;
const EVENTS_SEEN: u32 = RAM + 12;
const SUM: u32 = RAM + 16;
const ROUTINE: u32 = RAM + 0x4000;
// The power chip's registers: the alarm's minute and hour, the watchdog, the events and their mask, the status.
const ALARM_MINUTE: u16 = 0x02;
const ALARM_HOUR: u16 = 0x03;
const WATCHDOG: u16 = 0x12;
const EVENTS: u16 = 0x15;
const MASK: u16 = 0x16;
const STATUS: u16 = 0x1F;
// Its events: the clock's alarm, the charger, the power key.
const ALARM: u32 = 1 << 3;
const CHARGER: u32 = 1 << 4;
const POWER_KEY: u32 = 1 << 9;
/// Its status bit of the power key held.
const KEY_HELD: u32 = 1 << 1;

const EQ: u32 = 0x0;
const NE: u32 = 0x1;

/// An ARM program from the reset vector. `R8` holds [`RAM`].
#[derive(Default)]
struct Program(Vec<u32>);

impl Program {
    /// The program's start: counted, with what the boot looks at left in the SDRAM.
    fn new() -> Program {
        let mut p = Program::default();
        p.literal(8, RAM);
        p.0.extend([
            0xE598_1000, // LDR R1, [R8]
            0xE281_1001, // ADD R1, R1, #1
            0xE588_1000, // STR R1, [R8]
        ]);
        p.half_into_ram(CTSIARR, ARR_SEEN);
        p.power_chip_into_ram(STATUS, STATUS_SEEN);
        // a masked event does not read: the phones' boot opens the mask for its look, and closes it again
        p.power_chip(MASK, !(ALARM | CHARGER | POWER_KEY) as u16);
        p.power_chip_into_ram(EVENTS, EVENTS_SEEN);
        p.power_chip(MASK, 0xFFFF);
        p
    }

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

    fn half_into_ram(&mut self, address: u32, to: u32) {
        self.literal(0, address);
        self.0.push(0xE1D0_10B0); // LDRH R1, [R0]
        self.0.push(0xE588_1000 | (to - RAM)); // STR R1, [R8, #to]
    }

    /// A CBUS transfer with the power chip started at `UIFCBAR`, and its end awaited.
    fn transfer(&mut self, start: u16, register: u16) {
        self.write_half(CBUS + 0x22, start | 1 << 5 | register);
        self.0.extend([
            0xE1D0_10B0, // LDRH R1, [R0]
            0xE311_0B01, // TST R1, #0x400: READY
            0x0AFF_FFFC, // BEQ back to the LDRH
        ]);
    }

    fn power_chip_into_ram(&mut self, register: u16, to: u32) {
        self.write_half(CBUS + 0x20, 0x0F);
        self.transfer(0x0100, register);
        self.half_into_ram(CBUS + 0x26, to);
    }

    fn power_chip(&mut self, register: u16, value: u16) {
        self.write_half(CBUS + 0x20, 0xEF);
        self.write_half(CBUS + 0x26, value);
        self.transfer(0x0200, register);
    }

    /// `block`, run unless the word at `at` `cond` after the test `test` of `R1`.
    fn unless(&mut self, at: u32, test: u32, cond: u32, block: impl FnOnce(&mut Program)) {
        self.0.extend([0xE598_1000 | (at - RAM), test, 0]);
        let branch = self.0.len() - 1;
        block(self);
        let over = (self.0.len() - branch - 2) as u32;
        self.0[branch] = cond << 28 | 0x0A00_0000 | over;
    }

    /// The program's end.
    fn stay(&mut self) {
        self.0.push(0xEAFF_FFFE); // B .
    }

    fn display(&mut self, command: u8, data: [u8; 4]) {
        self.write(DIF, 0x0228_0000);
        self.write(DIF + 8, u32::from(command));
        self.write(DIF, 0x022C_0003);
        self.write(DIF + 8, u32::from_le_bytes(data));
    }

    /// The chip set up, and what is beside it: its clock, a timer at work, outputs, a pixel on the display, the power
    /// chip's watchdog at 17 s.
    fn set_up(&mut self) {
        self.write(PLL, 0x69F0);
        self.write(TIMER + 4, 2);
        self.write(TIMER + 0x18, 1_024);
        self.write(TIMER + 0x10, 1_024);
        self.write(GPIO + 0x14, !2); // GPIO 1 output
        self.write(GPIO + 12, 2); // high
        self.write_half(PUP + 0x0E, 1 << 12); // GenIO 12 output
        self.write_half(PUP + 2, 1 << 12); // high
        self.write(DIF, 0x0228_0000);
        self.write(DIF + 8, 0x3A);
        self.write(DIF, 0x022C_0000);
        self.write(DIF + 8, 5); // RGB565
        self.display(0x2A, [0, 17, 0, 18]); // columns 17 and 18
        self.display(0x2B, [0, 42, 0, 42]); // row 42
        self.display(0x2C, [0xF8, 0x00, 0x07, 0xE0]); // red, green
        self.power_chip(WATCHDOG, 17);
    }

    /// `value` stored to `CTSIARR`, `reason` left before it: the store's address in the program.
    fn reset(&mut self, value: u16, reason: u16) -> u32 {
        self.write_half(REASON, reason);
        self.write_half(CTSIARR, value);
        4 * (self.0.len() as u32 - 1)
    }

    /// A program that resets the chip by `value` at its first start and stays at its second, and the store's address.
    fn resets_once(value: u16) -> (Program, u32) {
        Program::resets_once_for(value, 0x04)
    }

    /// ... with `reason` left before the reset.
    fn resets_once_for(value: u16, reason: u16) -> (Program, u32) {
        let mut p = Program::new();
        let mut at = 0;
        p.unless(STARTS, 0xE351_0002, EQ, |p| {
            // CMP R1, #2
            p.set_up();
            at = p.reset(value, reason);
            p.stay();
        });
        p.stay();
        (p, at)
    }

    /// A program as the phones' boot: with no cause to be on, neither the key held nor an event of the power chip's, it
    /// switches the phone off, `first` done before; else it stays.
    fn boot(first: impl FnOnce(&mut Program)) -> Program {
        let mut p = Program::new();
        // TST R1, #2; TST R1, #0x18
        p.unless(STATUS_SEEN, 0xE311_0002, NE, |p| {
            p.unless(EVENTS_SEEN, 0xE311_0018, NE, |p| {
                p.set_up();
                first(p);
                p.power_chip(WATCHDOG, 0);
                p.stay();
            });
        });
        p.stay();
        p
    }
}

/// `board`'s machine with `program` at its reset vector and the power key up, in a session that waits for the power key
/// (`waits`) or a run that ends where nothing switches the phone on.
fn machine(board: &str, program: &Program, waits: bool) -> Assembled {
    machine_on(board, program, waits, None, &[])
}

/// ... with `card` in its slot and the halfwords `laid` in its flash, each at its bus address.
fn machine_on(
    board: &str,
    program: &Program,
    waits: bool,
    card: Option<ngfxe_card::Image>,
    laid: &[(u32, u16)],
) -> Assembled {
    let resolved = ngfxe_catalogue::resolve(&FirmwareIdentity::default(), Some(board)).unwrap();
    let node = ResolvedNode::of(resolved.board, resolved.board.step_node.id).unwrap();
    let facts = board_facts(&node).unwrap();
    let mut nor = vec![0xFF; facts.nor_bytes()];
    for (i, word) in program.0.iter().enumerate() {
        nor[4 * i..4 * i + 4].copy_from_slice(&word.to_le_bytes());
    }
    for &(at, value) in laid {
        let at = facts.slot_offset(at).unwrap();
        nor[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    let mut media = LaidMedia::one(NOR_SLOT, nor.into_boxed_slice());
    if let Some(card) = card {
        media.media.push(LaidMedium {
            slot: MMC_SLOT,
            bytes: card.to_file().into_boxed_slice(),
        });
    }
    let mut req = Request::new(resolved, media, LaidImage::default());
    req.power_hold = Some(0);
    req.world.cell = None;
    req.cadences.window = waits;
    assemble(req).unwrap_or_else(|e| panic!("{board}: {e}"))
}

/// ... with every speed switch on.
fn switched(board: &str, program: &Program, waits: bool) -> Assembled {
    let mut a = machine(board, program, waits);
    all_switches(&mut a);
    a
}

fn all_switches(a: &mut Assembled) {
    for name in ALL {
        assert!(a.machine.step_node_mut().set_speed(name, true), "{name}");
    }
}

fn node(a: &Assembled) -> &Wd2Node {
    let AnyNode::Wd2(n) = a.machine.step_node() else {
        panic!("a WD2 board")
    };
    n
}

fn seen(a: &Assembled, at: u32) -> u32 {
    node(a).fab().word(at).expect("the SDRAM")
}

/// Runs to step `until`: why it stopped, and the machine's lines of the power and of resets.
fn run(a: &mut Assembled, until: u64) -> (RunStop, Vec<String>) {
    let mut runner = BasicRunner {
        quiet: true,
        ..BasicRunner::default()
    };
    let stop = a.machine.run(&mut runner, until);
    let said = |l: &&str| l.starts_with("power  ") || l.starts_with("reset  ");
    (stop, runner.stdout().filter(said).map(String::from).collect())
}

/// Moves `board`'s key or plug `name`.
fn input(a: &mut Assembled, name: &str, down: bool) {
    let keys = a.resolved.board.keys.keys;
    let id = keys.iter().position(|k| k.name == name).expect("the key") as u16;
    let i = if name == "power" {
        Input::Key { id, down }
    } else {
        Input::Plug {
            id,
            how: PlugHow::Edge(down),
        }
    };
    assert!(matches!(a.machine.step_node_mut().input(&i), Applied::Done { .. }));
}

/// A store of 4 or 8 to `CTSIARR` resets the chip at the step's end and the run goes on: the program starts again with
/// its memory as it was and the value in `CTSIARR`, the chip's blocks are at reset, and the power chip and the display
/// have not noticed. The machine says so once, with the store's place and the reason left in on-chip RAM.
#[test]
fn a_reset_of_the_chip_starts_the_program_again() {
    for board in BOARDS {
        for value in [4, 8] {
            let (p, store) = Program::resets_once(value);
            let mut a = machine(board, &p, false);
            let (stop, said) = run(&mut a, 2 * ROOM);
            assert_eq!(stop, RunStop::Reached, "{board}: {said:?}");
            let [line] = &said[..] else { panic!("{board}: {said:?}") };
            assert!(
                line.contains(&format!(
                    ": CTSIARR={value} at pc 0x{store:08X}, reason 0x04 SW_RESET -- "
                )),
                "{board}: {line}"
            );
            assert_eq!(
                [STARTS, ARR_SEEN].map(|w| seen(&a, w)),
                [2, u32::from(value)],
                "{board}: the memory kept, the cause read"
            );
            let d = node(&a).fab().devs();
            assert_eq!(
                (d.timers.t[0].period, d.timers.t[0].zeros, d.pll.locked),
                (0, 0, false),
                "{board}: the chip's blocks at reset"
            );
            assert_eq!((d.gpio.driven(1), d.pup.driven(12)), (None, None), "{board}");
            assert_eq!(
                (d.panel.lcd.ram_cell(42, 17), d.panel.lcd.ram_cell(42, 18)),
                (0xF800, 0x07E0),
                "{board}: the picture"
            );
            assert!(node(&a).powered(), "{board}");
            assert_eq!(
                (d.uem.wd_timeout_s, d.uem.n_power_ons),
                (17, 0),
                "{board}: the power chip"
            );
        }
    }
}

/// What a run hands the rewind ring: each failure with its step and whether an app starts the phone anew for it, and the
/// steps of its resets.
#[derive(Default)]
struct Failures {
    said: Vec<(String, u64, bool)>,
    resets: Vec<u64>,
}

impl Failures {
    /// Those of a run of `a` to step `until`, the ring armed or not.
    fn of(a: &mut Assembled, armed: bool, until: u64) -> Failures {
        assert!(a.machine.step_node_mut().set_switch(Switch::RewindTriggers(armed)));
        let mut f = Failures::default();
        assert_eq!(a.machine.run(&mut f, until), RunStop::Reached);
        f
    }
}

impl Runner<AnyNode> for Failures {
    fn fire(&mut self, _: &mut [AnyNode], _: &mut Fire<'_>) -> Flow {
        Flow::Go
    }

    fn diag(&mut self, _: NodeId, d: &DiagEvent) {
        if let Diag::Rewind { what, step, reset, .. } = &d.diag {
            self.said.push((what.clone(), *step, *reset));
        }
    }

    fn event(&mut self, e: &MachineEvent<'_>) {
        if let MachineEvent::Reset { step, .. } = e {
            self.resets.push(*step);
        }
    }
}

/// With the rewind ring armed, a reset the software did not plan is a failure the ring goes back before, named by its
/// reason, and a state saved before it, loaded into a new machine, runs into the same one. The phone's own restart goes
/// on after it. The resets the software plans, to start in another mode or after its settings were put back, are none;
/// without the ring no reset is, and the run ends in the same state.
#[test]
fn an_unplanned_reset_is_a_failure_for_the_rewind_ring() {
    let end = 2 * ROOM;
    for board in BOARDS {
        for (reason, armed, what) in [
            (0x1A, true, Some("reset 0x1A")),
            (0x0D, true, Some("reset 0x0D ASSERTION_FAILED")),
            (0x0C, true, None),
            (0x02, true, None),
            (0x15, true, None),
            (0x1A, false, None),
        ] {
            let case = format!("{board}: reason 0x{reason:02X}, armed {armed}");
            let (p, _) = Program::resets_once_for(8, reason);
            let mut a = machine(board, &p, false);
            let f = Failures::of(&mut a, armed, end);
            assert_eq!(seen(&a, STARTS), 2, "{case}: the run goes on");
            let [at] = f.resets[..] else {
                panic!("{case}: {:?}", f.resets)
            };
            let want: Vec<_> = what.map(|w| (String::from(w), at, false)).into_iter().collect();
            assert_eq!(f.said, want, "{case}");
            // the ring is no part of the run: a recording, replayed without one, ends in the same state
            let mut plain = machine(board, &p, false);
            assert!(Failures::of(&mut plain, false, end).said.is_empty(), "{case}");
            assert!(
                state(&mut a) == state(&mut plain),
                "{case}: the same end without the ring"
            );

            let mut saver = machine(board, &p, false);
            assert!(Failures::of(&mut saver, armed, at / 2).resets.is_empty(), "{case}");
            let saved = state(&mut saver);
            let mut again = machine(board, &p, false);
            again.machine.load(&saved).unwrap();
            assert_eq!(
                Failures::of(&mut again, armed, end).said,
                want,
                "{case}: from a saved state"
            );
        }
    }
}

/// The card port's registers.
const MMC: u32 = 0x0C12_0600;
/// Its `STATUS`: a command runs; no response came in time.
const COMMAND_RUNS: u32 = 1 << 3;
const NO_RESPONSE: u32 = 1 << 6;
/// Turns of [`Program::pause`] past the end of a card's command of the longest time-out used here.
const PAST_THE_COMMAND: u32 = 40_000;
/// Turns of [`Program::wait_for`]: some five times what the flash takes to suspend an erase or to program a word.
const TURNS: u32 = 1_000;

impl Program {
    /// `turns` turns of a count, two steps each.
    fn pause(&mut self, turns: u32) {
        self.literal(2, turns);
        self.0.extend([
            0xE252_2001, // SUBS R2, R2, #1
            0x1AFF_FFFD, // BNE back to it
        ]);
    }

    /// The halfword at `address` read until `test` of it in R1 sets the condition `ends`, at most [`TURNS`] times; the
    /// turns left go into the SDRAM, none where it never did.
    fn wait_for(&mut self, address: u32, test: u32, ends: u32, to: u32) {
        self.literal(0, address);
        self.literal(2, TURNS);
        self.0.extend([
            0xE1D0_10B0,                // LDRH R1, [R0]
            test,                       // sets the flags by R1
            (ends << 28) | 0x0A00_0001, // B<ends> to the STR
            0xE252_2001,                // SUBS R2, R2, #1
            0x1AFF_FFFA,                // BNE back to the LDRH
            0xE588_2000 | (to - RAM),   // STR R2, [R8, #to]
        ]);
    }

    /// The card port's command `index`, started by `control`, its response awaited for `clocks` of the card's bus.
    fn card_command(&mut self, index: u32, control: u32, clocks: u32) {
        self.write(MMC + 0x14, clocks);
        self.write(MMC + 0x1C, index);
        self.write(MMC + 0x20, 0);
        self.write(MMC + 4, control);
    }

    /// The card port's `STATUS` into the SDRAM once no command runs.
    fn card_status_into_ram(&mut self, to: u32) {
        self.literal(0, MMC + 0x18);
        self.0.extend([
            0xE590_1000,                // LDR R1, [R0]
            0xE311_0000 | COMMAND_RUNS, // TST R1, #a command runs
            0x1AFF_FFFC,                // BNE back to the LDR
            0xE588_1000 | (to - RAM),   // STR R1, [R8, #to]
        ]);
    }

    /// The flash's command `cycles` at the die at [`DRIVE`], each a halfword.
    fn flash(&mut self, cycles: &[(u32, u16)]) {
        for &(at, v) in cycles {
            self.write_half(DRIVE + at, v);
        }
    }

    /// The word 0x1234 programmed at `at` of the die at [`DRIVE`].
    fn flash_word(&mut self, at: u32) {
        self.flash(&[(0xAAA, 0xAA), (0x554, 0x55), (0xAAA, 0xA0), (at, 0x1234)]);
    }
}

/// A reset of the chip while a command of the card's runs, with a card in the slot and with none: the port is at reset
/// and the old command never ends in the new start, whose own commands go as after a power-up. The card's supply falls
/// with the lines that switch it.
#[test]
fn a_reset_ends_a_card_s_command() {
    let mut p = Program::new();
    // CMP R1, #2
    p.unless(STARTS, 0xE351_0002, EQ, |p| {
        p.write(GPIO + 0x14, !2);
        p.write(GPIO + 12, 2);
        p.write_half(PUP + 0x0E, 1 << 12 | 1 << 15);
        p.write_half(PUP + 2, 1 << 12);
        p.write_half(PUP + 4, 1 << 15);
        p.card_command(1, 9, 100);
        p.reset(4, 0x04);
        p.stay();
    });
    p.pause(PAST_THE_COMMAND);
    p.card_status_into_ram(RAM + 0x20);
    p.card_command(0, 1, 100);
    p.card_status_into_ram(RAM + 0x24);
    p.card_command(1, 9, 100);
    p.card_status_into_ram(RAM + 0x28);
    p.stay();
    for board in BOARDS {
        for card in [None, Some(ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap())] {
            let what = format!("{board}, a card: {}", card.is_some());
            let mut ends = Vec::new();
            for switches in [false, true] {
                let mut a = machine_on(board, &p, false, card.clone(), &[]);
                if switches {
                    all_switches(&mut a);
                }
                let (stop, said) = run(&mut a, 200_000);
                assert_eq!((stop, said.len()), (RunStop::Reached, 1), "{what}: {said:?}");
                assert_eq!(
                    [STARTS, RAM + 0x20, RAM + 0x24, RAM + 0x28].map(|w| seen(&a, w)),
                    [2, 0, 0, NO_RESPONSE],
                    "{what}: the starts, and STATUS before a command, after CMD0 and after CMD1"
                );
                let AnyNode::Wd2(n) = a.machine.step_node_mut() else {
                    panic!("a WD2 board")
                };
                let slot = &n.fab().d.slot;
                assert_eq!(
                    (slot.run.n_commands, slot.run.n_timeouts, slot.run.due()),
                    (3, 1, u64::MAX),
                    "{what}: the commands, those with no response, and nothing under way"
                );
                assert_eq!(slot.card.is_some(), card.is_some(), "{what}: the slot");
                ends.push(digest(&state(&mut a)));
                let AnyNode::Wd2(n) = a.machine.step_node_mut() else {
                    panic!("a WD2 board")
                };
                if let Some(c) = n.fab_mut().d.slot.card.as_mut() {
                    let _ = c.command(0, 0);
                    assert!(c.command(1, 0x8001_8000).is_none(), "{what}: the card's supply is off");
                }
            }
            assert_eq!(ends[0], ends[1], "{what}: the speed switches");
        }
    }
}

/// The die the phones keep the user's drive on, the 7610's own and one of the 6600's four, and places in one bank of it:
/// the sector that is erased, one beside it, and one a word goes into.
const DRIVE: u32 = 0x0400_0000;
const ERASED: u32 = 0x0001_0000;
const BESIDE: u32 = 0x0002_0000;
const WORD: u32 = 0x0003_0000;
/// The die's status in the sector it erases: DQ7 stands once the erase is suspended, and from read to read DQ2 alone
/// toggles then. While the erase runs DQ7 is clear and DQ6 toggles; the array toggles nothing.
const DQ2: u32 = 1 << 2;
const DQ7: u32 = 1 << 7;

/// A reset of the chip while a sector of the flash is erased, while the erase is suspended, and while a word is
/// programmed with the erase waiting behind it: the new start finds the die reading its array, the sector beside the
/// erased one whole, and programs a word at once. A die left in the erase answers its status there.
#[test]
fn a_reset_ends_an_erase_of_the_flash() {
    const ERASE: [(u32, u16); 6] = [
        (0xAAA, 0xAA),
        (0x554, 0x55),
        (0xAAA, 0x80),
        (0xAAA, 0xAA),
        (0x554, 0x55),
        (ERASED, 0x30),
    ];
    for (case, suspended, behind) in [
        ("the erase at work", false, false),
        ("the erase suspended", true, false),
        ("a word before the waiting erase", true, true),
    ] {
        let mut p = Program::new();
        // CMP R1, #2
        p.unless(STARTS, 0xE351_0002, EQ, |p| {
            p.flash(&ERASE);
            p.half_into_ram(DRIVE + BESIDE, RAM + 0x20);
            if suspended {
                p.flash(&[(ERASED, 0xB0)]);
                p.wait_for(DRIVE + ERASED, 0xE311_0000 | DQ7, NE, RAM + 0x34); // TST R1, #DQ7
                p.half_into_ram(DRIVE + ERASED, RAM + 0x38);
                p.half_into_ram(DRIVE + ERASED, RAM + 0x3C);
                p.half_into_ram(DRIVE + BESIDE, RAM + 0x20);
            }
            if behind {
                p.flash_word(WORD);
            }
            p.reset(8, 0x04);
            p.stay();
        });
        p.half_into_ram(DRIVE + BESIDE, RAM + 0x24);
        p.half_into_ram(DRIVE + ERASED, RAM + 0x28);
        p.half_into_ram(DRIVE + ERASED, RAM + 0x2C);
        p.flash_word(WORD + 0x100);
        p.literal(3, 0x1234);
        p.wait_for(DRIVE + WORD + 0x100, 0xE151_0003, EQ, RAM + 0x30); // CMP R1, R3
        p.stay();
        for board in BOARDS {
            let what = format!("{board}, {case}");
            let mut ends = Vec::new();
            for switches in [false, true] {
                let mut a = machine_on(board, &p, false, None, &[(DRIVE + BESIDE, 0x5AA5)]);
                if switches {
                    all_switches(&mut a);
                }
                let (stop, said) = run(&mut a, 3 * ROOM);
                assert_eq!((stop, said.len()), (RunStop::Reached, 1), "{what}: {said:?}");
                assert_eq!(seen(&a, STARTS), 2, "{what}");
                if suspended {
                    let (left, first, then) = (seen(&a, RAM + 0x34), seen(&a, RAM + 0x38), seen(&a, RAM + 0x3C));
                    assert!(
                        left != 0 && first & DQ7 != 0 && first ^ then == DQ2,
                        "{what}: the die says its erase is suspended: {left} turns left, {first:#x}, {then:#x}"
                    );
                }
                assert_eq!(
                    seen(&a, RAM + 0x20) == 0x5AA5,
                    suspended,
                    "{what}: the first start read the status while the erase ran, the array once it was suspended"
                );
                assert_eq!(
                    seen(&a, RAM + 0x24),
                    0x5AA5,
                    "{what}: the sector beside, at the new start"
                );
                assert_eq!(seen(&a, RAM + 0x28), seen(&a, RAM + 0x2C), "{what}: no status toggles");
                assert_ne!(seen(&a, RAM + 0x30), 0, "{what}: a word programmed");
                ends.push(digest(&state(&mut a)));
            }
            assert_eq!(ends[0], ends[1], "{what}: the speed switches");
        }
    }
}

/// Any other value of `CTSIARR` asks no reset.
#[test]
fn another_value_resets_nothing() {
    for board in BOARDS {
        for value in [0, 1, 2, 12] {
            let mut p = Program::new();
            p.reset(value, 0);
            p.stay();
            let mut a = machine(board, &p, false);
            assert_eq!(run(&mut a, ROOM), (RunStop::Reached, vec![]), "{board}: {value}");
            assert_eq!(seen(&a, STARTS), 1, "{board}: {value}");
        }
    }
}

/// A phone that switches itself off waits in a session for what switches it on: the power key held, or a charger put in.
/// It starts at the end of the power chip's sequence with its memory lost, `CTSIARR` clear and the cause among the
/// power chip's events, the display dark meanwhile and its picture gone. In a run that has no one to press a key the run
/// ends there.
#[test]
fn the_power_key_and_a_charger_switch_the_phone_on_again() {
    let p = Program::boot(|_| {});
    for board in BOARDS {
        let mut a = machine(board, &p, false);
        let (stop, said) = run(&mut a, SECOND);
        assert_eq!(stop, RunStop::PoweredOff, "{board}: {said:?}");
        assert!(
            matches!(&said[..], [off] if off.contains(" OFF at step ") && off.ends_with(" -- the run ends here")),
            "{board}: {said:?}"
        );
        for (name, cause, event) in [
            ("power", "the power key", POWER_KEY),
            ("charger", "the charger", CHARGER),
        ] {
            let mut a = machine(board, &p, true);
            let (stop, said) = run(&mut a, SECOND);
            assert_eq!(stop, RunStop::Reached, "{board}: {said:?}");
            assert!(
                matches!(&said[..], [off] if off.contains("the firmware wrote WDR = 0")
                    && off.ends_with(" -- off; the phone's power key or the charger switches it on")),
                "{board}: {said:?}"
            );
            assert!(!node(&a).powered(), "{board}: off");
            assert_eq!(node(&a).fab().devs().panel.lcd.ram_cell(42, 17), 0, "{board}: dark");
            input(&mut a, name, true);
            assert_eq!(run(&mut a, SECOND + SEQUENCE - 1).1, [""; 0], "{board}: the sequence");
            assert!(!node(&a).powered(), "{board}: off until its end");
            let (stop, said) = run(&mut a, SECOND + SEQUENCE + ROOM);
            assert_eq!(stop, RunStop::Reached, "{board}: {said:?}");
            assert!(
                matches!(&said[..], [on] if on.contains(&format!(
                    " ON  at step {}: {cause} -- ",
                    SECOND + SEQUENCE
                ))),
                "{board}: {said:?}"
            );
            assert!(node(&a).powered(), "{board}: on");
            let held = if name == "power" { KEY_HELD } else { 0 };
            assert_eq!(
                (
                    seen(&a, STARTS),
                    seen(&a, ARR_SEEN),
                    seen(&a, STATUS_SEEN) & KEY_HELD,
                    seen(&a, EVENTS_SEEN) & (ALARM | CHARGER | POWER_KEY),
                ),
                (1, 0, held, event),
                "{board}: {name}"
            );
            let d = node(&a).fab().devs();
            assert_eq!((d.uem.n_power_offs, d.uem.n_power_ons), (1, 1), "{board}");
            assert_eq!(d.timers.t[0].period, 0, "{board}: the chip at reset");
        }
    }
}

/// A charger that is in when the phone switches itself off starts it again at once; the clock's alarm starts it at its
/// time, in a run with no one to press a key too, and the clock has run on.
#[test]
fn a_charger_that_is_in_and_the_clock_s_alarm_switch_the_phone_on_again() {
    for board in BOARDS {
        let p = Program::boot(|_| {});
        let mut a = machine(board, &p, false);
        input(&mut a, "charger", true);
        // the event of the plug itself is not one the start left
        let AnyNode::Wd2(n) = a.machine.step_node_mut() else {
            panic!("a WD2 board")
        };
        n.fab_mut().d.uem.int_raw1 = 0;
        let (stop, said) = run(&mut a, SEQUENCE + 2 * ROOM);
        assert_eq!(stop, RunStop::Reached, "{board}: {said:?}");
        assert!(
            matches!(&said[..], [off, on] if off.ends_with(" -- and the charger starts the power-up sequence at once")
                && on.contains(": the charger -- ")),
            "{board}: {said:?}"
        );
        assert_eq!(
            (seen(&a, STARTS), seen(&a, EVENTS_SEEN) & CHARGER),
            (1, CHARGER),
            "{board}"
        );

        let p = Program::boot(|p| {
            p.power_chip(ALARM_MINUTE, 2);
            p.power_chip(ALARM_HOUR, 0);
        });
        let mut a = machine(board, &p, false);
        let at = 120 * SECOND;
        let (stop, said) = run(&mut a, at + SEQUENCE + ROOM);
        assert_eq!(stop, RunStop::Reached, "{board}: {said:?}");
        assert!(
            matches!(&said[..], [off, on] if off.ends_with(&format!(" -- off until the RTC alarm at step {at}"))
                && on.contains(&format!(" ON  at step {}: the RTC alarm -- ", at + SEQUENCE))),
            "{board}: {said:?}"
        );
        assert_eq!((seen(&a, STARTS), seen(&a, EVENTS_SEEN) & ALARM), (1, ALARM), "{board}");
        assert_eq!(node(&a).fab().devs().uem.rtc_now(at + SECOND), (0, 2, 1), "{board}");
    }
}

/// A program that lays a routine of its start's own number in the SDRAM, runs it `ROUNDS` times, then resets the chip:
/// four times by turns of 4 and 8, then the phone off. The sum is what every start's routine added; a start whose
/// memory was lost begins again.
fn resets_and_switches_off() -> Program {
    let mut p = Program::new();
    p.literal(3, ROUTINE);
    p.literal(4, 0xE282_2000); // ADD R2, R2, #0
    p.0.extend([
        0xE598_1000, // LDR R1, [R8]: the starts
        0xE084_4001, // ADD R4, R4, R1: ADD R2, R2, #starts
        0xE583_4000, // STR R4, [R3]
    ]);
    p.literal(4, 0xE12F_FF1E); // BX LR
    p.0.extend([
        0xE583_4004,               // STR R4, [R3, #4]
        0xE598_2000 | (SUM - RAM), // LDR R2, [R8, #SUM]
        0xE3A0_5000 | 200,         // MOV R5, #200
        0xE1A0_E00F,               // MOV LR, PC
        0xE12F_FF13,               // BX R3
        0xE255_5001,               // SUBS R5, R5, #1
        0x1AFF_FFFB,               // BNE back to the MOV LR
        0xE588_2000 | (SUM - RAM), // STR R2, [R8, #SUM]
    ]);
    p.set_up();
    // the power key held: the program's last start
    p.unless(STATUS_SEEN, 0xE311_0002, NE, |p| {
        for (start, value) in [(1, 4), (2, 8), (3, 4), (4, 8)] {
            // CMP R1, #start
            p.unless(STARTS, 0xE351_0000 | start, NE, |p| {
                p.reset(value, 0x04);
                p.stay();
            });
        }
        p.power_chip(WATCHDOG, 0);
        p.stay();
    });
    p.stay();
    p
}

/// The five starts of [`resets_and_switches_off`] and its power-off are over by `PRESSED`, where the power key is pressed
/// for one start more, over by `END`.
const PRESSED: u64 = 100_003;
const END: u64 = PRESSED + SEQUENCE + 40_000;

/// Runs `a` from where it stands to the last of `points`, `look` called at each, the power key pressed at [`PRESSED`]
/// once that is looked at.
fn through(a: &mut Assembled, points: &[u64], look: &mut dyn FnMut(&mut Assembled, u64)) {
    let from = a.machine.steps();
    let last = *points.last().expect("a point");
    let mut stops: Vec<u64> = points.iter().copied().chain([PRESSED]).collect();
    stops.sort_unstable();
    stops.dedup();
    for at in stops.into_iter().filter(|&at| (from..=last).contains(&at)) {
        let (stop, said) = run(a, at);
        assert_eq!(stop, RunStop::Reached, "{said:?}");
        if points.contains(&at) {
            look(a, at);
        }
        if at == PRESSED {
            input(a, "power", true);
        }
    }
}

/// The program's four resets, its power-off and its start by the power key leave the same bytes however the machine takes
/// them: step by step, with every speed switch, under the audit, and from a state saved at any point, loaded into a new
/// machine or back into one that has gone on or not come there yet, whose code in the SDRAM is another start's.
#[test]
fn resets_and_starts_are_the_same_with_every_switch_and_from_a_saved_state() {
    const EVERY: u64 = 10_007;
    const AUDITED: u64 = 20;
    let p = resets_and_switches_off();
    let on = PRESSED + SEQUENCE;
    for board in BOARDS {
        // where the resets and the power-off fall
        let mut a = machine(board, &p, true);
        let (stop, said) = run(&mut a, PRESSED);
        assert_eq!(stop, RunStop::Reached, "{board}: {said:?}");
        let falls: Vec<u64> = said.iter().map(|l| step_of(l)).collect();
        assert_eq!(falls.len(), 5, "{board}: {said:?}");
        assert!(!node(&a).powered(), "{board}: off by {PRESSED}");
        assert_eq!(
            (seen(&a, STARTS), seen(&a, SUM)),
            (5, 200 * (1 + 2 + 3 + 4 + 5)),
            "{board}: every start ran the routine it laid"
        );
        let around: Vec<u64> = falls.iter().flat_map(|&s| [s - 1, s, s + 1]).collect();
        let mut points: Vec<u64> = (1..PRESSED / EVERY).map(|k| k * EVERY).collect();
        points.extend(around.iter().copied());
        points.extend([on - SEQUENCE / 2, on - 1, on, on + 1, END]);
        points.sort_unstable();
        points.dedup();

        let mut want = Vec::new();
        let mut plain = machine(board, &p, true);
        through(&mut plain, &points, &mut |a, at| want.push((at, digest(&state(a)))));
        assert!(node(&plain).powered(), "{board}: on again");
        assert_eq!(
            (seen(&plain, STARTS), seen(&plain, SUM)),
            (1, 200),
            "{board}: a new memory"
        );

        let check = |a: &mut Assembled, what: &str, points: &[u64]| {
            through(a, points, &mut |a, at| {
                let w = want.iter().find(|w| w.0 == at).unwrap().1;
                assert!(digest(&state(a)) == w, "{board}: {what}: differs at step {at}");
            });
        };
        check(&mut switched(board, &p, true), "the switches", &points);
        check(&mut switched(board, &p, true), "the switches in long runs", &[END]);
        let mut audited = switched(board, &p, true);
        for at in falls.iter().copied().chain([on]) {
            through(&mut audited, &[at - AUDITED], &mut |_, _| {});
            audited.machine.audit_mode(Audit::Full);
            through(&mut audited, &[at + AUDITED], &mut |_, _| {});
            audited.machine.audit_mode(Audit::Off);
        }
        check(&mut audited, "the audit", &[END]);

        let mut saver = machine(board, &p, true);
        let mut from = around;
        from.extend([falls[1] + 2_000, falls[3] + 2_000, on - SEQUENCE / 2, on + 1]);
        from.sort_unstable();
        from.dedup();
        // a machine at the end, and one still at its first start
        let mut ahead = switched(board, &p, true);
        through(&mut ahead, &[END], &mut |_, _| {});
        for at in from {
            let mut saved = Vec::new();
            through(&mut saver, &[at], &mut |a, _| saved = state(a));
            let mut behind = switched(board, &p, true);
            through(&mut behind, &[falls[0] / 2], &mut |_, _| {});
            let mut new = switched(board, &p, true);
            for (what, a) in [
                ("a new machine", &mut new),
                ("one ahead", &mut ahead),
                ("one behind", &mut behind),
            ] {
                a.machine.load(&saved).unwrap();
                assert!(state(a) == saved, "{board}: {what}: saved again at step {at}");
                check(a, &format!("{what}, from step {at}"), &[END]);
            }
        }
    }
}

fn state(a: &mut Assembled) -> Vec<u8> {
    a.machine.save().unwrap()
}

fn digest(bytes: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    h.write(bytes);
    h.finish()
}

/// The step a line of the power or of a reset names.
fn step_of(line: &str) -> u64 {
    let after = line.split("step ").nth(1).expect("a step");
    after.split(':').next().unwrap().parse().unwrap()
}

/// The phone's mode as the machine reads it through a power-off and a start.
#[test]
fn the_power_mode_follows_the_power_chip() {
    for board in BOARDS {
        let mut a = machine(board, &Program::boot(|_| {}), true);
        assert_eq!(node(&a).power_mode(), PowerMode::On, "{board}");
        assert_eq!(run(&mut a, SECOND).0, RunStop::Reached);
        assert_eq!(node(&a).power_mode(), PowerMode::Off, "{board}");
        assert_eq!(node(&a).clock().steps, SECOND, "{board}: the time goes on");
        input(&mut a, "power", true);
        assert_eq!(run(&mut a, SECOND + 1).0, RunStop::Reached);
        assert_eq!(node(&a).power_mode(), PowerMode::PowerUp, "{board}");
        // let go before the sequence ends: the program finds no cause and switches the phone off again
        input(&mut a, "power", false);
        let (stop, said) = run(&mut a, 2 * SECOND);
        assert_eq!(stop, RunStop::Reached, "{board}");
        assert!(
            matches!(&said[..], [on, off] if on.contains(" ON  at step ") && off.contains(" OFF at step ")),
            "{board}: {said:?}"
        );
    }
}
