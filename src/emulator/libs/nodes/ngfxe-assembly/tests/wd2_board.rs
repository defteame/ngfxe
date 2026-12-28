// SPDX-License-Identifier: MPL-2.0

//! Two WD2 boards on the same synthetic ARM program. The code writes the timer and display over the MCU bus,
//! then keeps the PUP and GPIO input levels in SDRAM. No firmware, card image or other external input.

#![cfg(all(feature = "wd2", feature = "node-upp"))]

use ngfxe_assembly::runner::BasicRunner;
use ngfxe_assembly::{AnyNode, Assembled, LaidImage, NodeKnobs, Request, assemble};
use ngfxe_catalogue::FirmwareIdentity;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::LaidMedia;
use ngfxe_emu_core::surface::{Applied, HostPort, Input, PhoneIo, RtcBackup};
use ngfxe_emu_machine::RunStop;
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_wd2::{BoardFacts, NOR_SLOT, Wd2Node, board_facts};
use ngfxe_pmic_uem::RtcState;

// Device addresses and widths from the v3.2E register map [C:fw]. Use independent bus transactions here
// to catch an offset or access-width mistake in the wiring.
const TIMER: u32 = 0x0C12_0A00;
const GPIO_INPUT: u32 = 0x0C12_0C04;
const DIF: u32 = 0x0C12_1200;
const PLL: u32 = 0x0C14_9000;
const PUP_STATUS: u32 = 0x0C15_020A;
const RAM: u32 = 0x0A00_0000;
const PROGRAM: usize = 0x2000;
const RELEASE: u64 = 2_000;

#[derive(Clone, Default)]
struct Program(Vec<u32>);

impl Program {
    // LDR Rn, [PC], then B past the literal.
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

    fn read_half_into_ram(&mut self, address: u32, offset: u32) {
        self.literal(0, address);
        self.0.push(0xE1D0_10B0); // LDRH R1, [R0]
        self.0.push(0xE588_1000 | offset); // STR R1, [R8, #offset]
    }

    fn display(&mut self, command: u8, data: &[u8]) {
        // Parallel 8080 command and short data settings [C:run: the display port's transport tests].
        self.write(DIF, 0x0228_0000);
        self.write(DIF + 8, u32::from(command));
        if !data.is_empty() {
            assert!(data.len() <= 4);
            let mut word = [0; 4];
            word[..data.len()].copy_from_slice(data);
            self.write(DIF, 0x022C_0000 | (data.len() as u32 - 1));
            self.write(DIF + 8, u32::from_le_bytes(word));
        }
    }

    fn sample_keys(&mut self) {
        self.literal(3, PUP_STATUS);
        self.literal(4, GPIO_INPUT);
        self.literal(8, RAM);
        self.0.extend([
            0xE1D3_10B0, // LDRH R1, [R3]
            0xE588_1000, // STR R1, [R8]
            0xE594_1000, // LDR R1, [R4]
            0xE588_1004, // STR R1, [R8, #4]
            0xEAFF_FFFA, // B back to LDRH
        ]);
    }

    fn wait(&mut self) {
        self.0.extend([
            0xEE07_0F90, // MCR p15, 0, R0, c7, c0, 4: wait for an interrupt
            0xEAFF_FFFD, // B back to it
        ]);
    }

    fn lay(self, facts: &BoardFacts, code_bank: usize) -> LaidMedia {
        let base = facts.banks[code_bank].base + PROGRAM as u32;
        let start = facts.slot_offset(base).unwrap();
        let mut nor = vec![0xFF; facts.nor_bytes()];
        nor[..4].copy_from_slice(&0xE51F_F004u32.to_le_bytes()); // LDR PC, [PC, #-4]
        nor[4..8].copy_from_slice(&base.to_le_bytes());
        for (i, word) in self.0.into_iter().enumerate() {
            let offset = start + 4 * i;
            nor[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
        }
        LaidMedia::one(NOR_SLOT, nor.into_boxed_slice())
    }
}

/// The clock, a timer and two display pixels set up.
fn set_up(pll: u32) -> Program {
    let mut p = Program::default();
    p.write(PLL, pll);
    p.write(TIMER + 4, 2);
    p.write(TIMER + 0x18, 1_024);
    p.write(TIMER + 0x10, 1_024);
    p.display(0x3A, &[5]); // RGB565
    p.display(0x2A, &[0, 17, 0, 18]); // columns 17 and 18
    p.display(0x2B, &[0, 42, 0, 42]); // row 42
    p.display(0x2C, &[0xF8, 0x00, 0x07, 0xE0]); // red, green
    p
}

fn start(id: &str, pll: u32, release: u64) -> Assembled {
    let mut p = set_up(pll);
    p.sample_keys();
    on_board(id, p, 0, release)
}

fn on_board(id: &str, program: Program, code_bank: usize, release: u64) -> Assembled {
    on_media(id, program, code_bank, release, None)
}

fn on_media(id: &str, program: Program, code_bank: usize, release: u64, card: Option<ngfxe_card::Image>) -> Assembled {
    let resolved = ngfxe_catalogue::resolve(&FirmwareIdentity::default(), Some(id)).unwrap();
    let node = ResolvedNode::of(resolved.board, resolved.board.step_node.id).unwrap();
    let facts = board_facts(&node).unwrap();
    let mut media = program.lay(&facts, code_bank);
    if let Some(card) = card {
        media.media.push(ngfxe_emu_core::build::LaidMedium {
            slot: ngfxe_node_wd2::MMC_SLOT,
            bytes: card.to_file().into_boxed_slice(),
        });
    }
    let mut req = Request::new(resolved, media, LaidImage::default());
    req.power_hold = Some(release);
    req.world.cell = None;
    let NodeKnobs::Wd2(k) = &mut req.knobs else {
        panic!("WD2")
    };
    k.osmo = false;
    k.run.quiet = true;
    k.mic_sample = false;
    assemble(req).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn board(a: &Assembled) -> &Wd2Node {
    let AnyNode::Wd2(n) = a.machine.step_node() else {
        panic!("WD2")
    };
    n
}

fn run(a: &mut Assembled, until: u64) {
    let mut runner = BasicRunner {
        quiet: true,
        ..BasicRunner::default()
    };
    assert_eq!(a.machine.run(&mut runner, until), RunStop::Reached);
    assert_eq!(a.machine.steps(), until);
}

fn press(a: &mut Assembled, name: &str, down: bool) {
    let keys = a.resolved.board.keys.keys;
    let id = keys.iter().position(|k| k.name == name).expect("the key") as u16;
    assert!(matches!(
        a.machine.step_node_mut().input(&Input::Key { id, down }),
        Applied::Done { .. }
    ));
    let until = a.machine.steps() + 100;
    run(a, until);
}

/// A synthetic NOR on each select. The MCU executes from another die, selects the part registers, reads the
/// catalogue's manufacturer and device words, then returns to array reads. The AMD part's two additional
/// words are at word addresses 14 and 15 [C:doc: S29NS-J A11, Table 8.11].
#[test]
fn the_mcu_can_read_the_public_part_registers_on_each_flash_select() {
    for (id, count) in [("nhl10-8414", 4u32), ("rh51-r1", 3)] {
        for cs in 0..count {
            let base = cs * 0x0200_0000;
            let mut p = Program::default();
            p.literal(8, RAM);
            p.write_half(base, 0xF0);
            p.write_half(base + 0xAAA, 0xAA);
            p.write_half(base + 0x554, 0x55);
            p.write_half(base + 0xAAA, 0x90);
            p.read_half_into_ram(base, 0);
            p.read_half_into_ram(base + 2, 4);
            if count == 4 {
                p.read_half_into_ram(base + 0x1C, 8);
                p.read_half_into_ram(base + 0x1E, 12);
            }
            p.write_half(base, 0xF0);
            p.read_half_into_ram(base + 0x200, 16);
            p.0.push(0xEAFF_FFFE); // B .
            let mut a = on_board(id, p, usize::from(cs == 0), RELEASE);
            run(&mut a, 1_000);
            let fab = board(&a).fab();
            let recorded = |offset| fab.word(RAM + offset).unwrap();
            let expected = if count == 4 {
                (0x0001, 0x277E)
            } else if cs == 2 {
                (0x00EC, 0x22FA)
            } else {
                (0x00EC, 0x22F8)
            };
            assert_eq!((recorded(0), recorded(4)), expected, "{id} CS{cs}");
            if count == 4 {
                assert_eq!((recorded(8), recorded(12)), (0x2702, 0x2700), "{id} CS{cs}");
            }
            assert_eq!(recorded(16), 0xFFFF, "{id} CS{cs}: erased array");
        }
    }
}

/// Each board's radio chain has its own times: the 6600's Mjoelner its part's transmit lead and receive delay (104
/// quarter bits of 24 node ticks), the 7610's Helgo the first chain's lead and no delay line.
#[test]
fn each_board_has_its_radio_chain_s_times() {
    for (id, pll, lead, delay) in [
        ("nhl10-8414", 0x6210, 29, Some(104 * 24)),
        ("rh51-r1", 0x69F0, 118, None),
    ] {
        let a = start(id, pll, RELEASE);
        let l = board(&a).fab().devs().lle.as_deref().expect("the DSP's side");
        assert_eq!(l.mfi.tx.lead, lead, "{id}");
        assert_eq!(l.rx_delay.as_deref().map(|d| d.ticks), delay, "{id}");
    }
}

#[test]
fn the_two_boards_release_power_draw_and_sample_their_own_keys() {
    // The four-way key and centre presses, in up, right, down, left, centre order, by the wiring records.
    for (id, pll, pins, port, second_bank, size, reloads) in [
        ("nhl10-8414", 0x6210, [1, 2, 10, 13, 11], RAM, false, (640, 480), 4),
        ("rh51-r1", 0x69F0, [3, 4, 5, 6, 7], RAM + 4, true, (1152, 864), 5),
    ] {
        let mut a = start(id, pll, RELEASE);
        assert!(board(&a).fab().devs().uem.power_key_down);
        run(&mut a, RELEASE - 1);
        assert!(board(&a).fab().devs().uem.power_key_down);
        run(&mut a, RELEASE);
        let d = board(&a).fab().devs();
        assert!(!d.uem.power_key_down);
        assert_eq!(d.uem.uemek().is_some(), second_bank);
        assert_eq!(d.pll.pllcr, pll as u16);
        assert!(d.pll.locked);
        assert_eq!(d.pll.n_pllcr_writes, 1);
        assert_eq!(d.panel.lcd.n_pixels, 2);
        assert_eq!(d.panel.lcd.ram_cell(42, 17), 0xF800);
        assert_eq!(d.panel.lcd.ram_cell(42, 18), 0x07E0);
        let camera = board(&a).camera(0).expect("the board's camera");
        assert_eq!((camera.width, camera.height), size);
        for (name, pin) in ["up", "right", "down", "left", "select"].into_iter().zip(pins) {
            for down in [true, false] {
                press(&mut a, name, down);
                let n = board(&a);
                assert_eq!(n.fab().word(port).unwrap() & (1 << pin) == 0, down, "{id}: {name}");
                if port == RAM && name == "down" {
                    assert_eq!(n.fab().word(RAM + 4).unwrap() & (1 << 23) == 0, down);
                    assert_eq!(n.fab().devs().icv.input[2] & (1 << (75 - 64)) != 0, down);
                }
            }
        }
        run(&mut a, 5_000);
        let t = &board(&a).fab().devs().timers.t[0];
        assert_eq!(t.period, 1_024);
        assert_eq!(t.zeros, reloads);
        press(&mut a, "power", true);
        assert!(board(&a).fab().devs().uem.power_key_down);
        press(&mut a, "power", false);
        assert!(!board(&a).fab().devs().uem.power_key_down);
    }
}

/// Two guest seconds of the power key held, the core in its wait for an interrupt once the program is done.
#[test]
fn two_guest_seconds_of_synthetic_power_hold() {
    const AT: u64 = 52_000_000;
    for (id, pll) in [("nhl10-8414", 0x6210), ("rh51-r1", 0x69F0)] {
        let mut p = set_up(pll);
        p.wait();
        let mut a = on_board(id, p, 0, AT);
        assert!(board(&a).fab().devs().uem.power_key_down);
        run(&mut a, AT - 1);
        assert!(board(&a).fab().devs().uem.power_key_down, "{id}: held");
        run(&mut a, AT);
        assert!(!board(&a).fab().devs().uem.power_key_down, "{id}: released");
        run(&mut a, AT + 1);
        assert!(!board(&a).fab().devs().uem.power_key_down, "{id}: stays up");
    }
}

/// A kept phone's clock goes on from what the session gives of it, days and alarm included, and is what the next
/// session is given; a phone with none starts at 0. The run's options reach the node as a frontend's do.
#[test]
fn a_kept_phone_s_clock_goes_on() {
    const SECOND: u64 = 26_000_000;
    let kept = RtcState {
        seconds: 3 * 86_400 + 9 * 3_600 + 59,
        mar: 30,
        har: 7,
        cal: 5,
    };
    for id in ["nhl10-8414", "rh51-r1"] {
        for (rtc, was) in [(Some(kept), RtcBackup::from(kept)), (None, RtcBackup::default())] {
            let mut p = set_up(0x69F0);
            p.wait();
            let resolved = ngfxe_catalogue::resolve(&FirmwareIdentity::default(), Some(id)).unwrap();
            let node = ResolvedNode::of(resolved.board, resolved.board.step_node.id).unwrap();
            let media = p.lay(&board_facts(&node).unwrap(), 0);
            let soc = resolved.node.silicon.soc;
            let mut req = Request::new(resolved, media, LaidImage::default());
            req.world.cell = None;
            let mut o = UppOptions {
                rtc,
                ..UppOptions::default()
            };
            o.run.quiet = true;
            o.run.wdt_strict = false;
            req.knobs = NodeKnobs::of_line(soc, o);
            let mut a = assemble(req).unwrap_or_else(|e| panic!("{id}: {e}"));
            let seconds = |a: &Assembled| board(a).rtc().expect("a clock").seconds;
            assert_eq!(seconds(&a), was.seconds, "{id}: at the start");
            run(&mut a, 2 * SECOND + SECOND / 2);
            assert_eq!(seconds(&a), was.seconds + 2, "{id}: two seconds and a half on");
            let now = board(&a).rtc().unwrap();
            if rtc.is_some() {
                assert_eq!((now.mar, now.har, now.cal), (was.mar, was.har, was.cal), "{id}");
            }
        }
    }
}

/// The card itself can be powered even when no answer reaches the port. Drive all combinations of GPIO 1
/// and GenIO 12 and 15 over the MCU bus. Send CMD1 through the host, then check power at the card itself.
#[test]
fn the_card_supply_and_return_path_follow_the_board() {
    const PUP: u32 = 0x0C15_0200;
    const GPIO: u32 = 0x0C12_0C00;
    const MMC: u32 = 0x0C12_0600;
    for (id, separate) in [("rh51-r1", false), ("nhl10-8414", true)] {
        for gpio in [false, true] {
            for (en1, en2) in [(false, false), (false, true), (true, false), (true, true)] {
                let mut p = Program::default();
                p.write(GPIO + 0x14, !2); // GPIO 1 output
                p.write(GPIO + if gpio { 12 } else { 16 }, 2);
                p.write_half(PUP + 0x0E, (1 << 12) | (1 << 15)); // GenIO 12 and 15 outputs
                p.write_half(PUP + if en1 { 2 } else { 4 }, 1 << 12);
                p.write_half(PUP + if en2 { 2 } else { 4 }, 1 << 15);
                p.write(MMC + 0x1C, 1);
                p.write(MMC + 0x20, 0x8001_8000);
                p.write(MMC + 4, 9); // start, operating conditions
                p.0.push(0xEAFF_FFFE);
                let card = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap();
                let mut a = on_media(id, p, 0, RELEASE, Some(card));
                run(&mut a, 32_000);
                let AnyNode::Wd2(n) = a.machine.step_node_mut() else {
                    panic!("WD2")
                };
                let d = &mut n.fab_mut().d;
                assert_eq!(d.gpio.driven(1), Some(gpio));
                assert_eq!((d.pup.driven(12), d.pup.driven(15)), (Some(en1), Some(en2)));
                let slot = &mut *d.slot;
                let card = slot.card.as_mut().expect("a card in the slot");
                let answered = if separate { en1 && !en2 } else { gpio };
                let powered = if separate { en1 || en2 } else { gpio };
                let case = format!("{id}, GPIO1={gpio}, EN1={en1}, EN2={en2}");
                assert_eq!(slot.run.n_commands, 1, "{case}");
                assert_eq!(slot.run.n_timeouts, u64::from(!answered), "{case}");
                assert_eq!(card.n_commands, u64::from(!separate || answered), "{case}");
                let _ = card.command(0, 0);
                assert_eq!(card.command(1, 0x8001_8000).is_some(), powered, "{case}");
            }
        }
    }
}

/// With no card in the slot the port runs its commands all the same, and nobody answers. CMD0 has no response, so it
/// ends without an error; CMD1 ends by the response time-out. By these two the phones' driver tells an empty slot from
/// a card it can't read.
#[test]
fn an_empty_slot_answers_nothing_and_a_command_without_a_response_is_no_error() {
    const PUP: u32 = 0x0C15_0200;
    const GPIO: u32 = 0x0C12_0C00;
    const MMC: u32 = 0x0C12_0600;
    const STATUS: u32 = 0x18;
    const COMMAND_RUNS: u32 = 1 << 3;
    const NO_RESPONSE: u32 = 1 << 6;
    for id in ["rh51-r1", "nhl10-8414"] {
        for (command, control, status, timeouts) in [
            (0, 1, 0, 0),           // start, no response
            (1, 9, NO_RESPONSE, 1), // start, operating conditions
        ] {
            let mut p = Program::default();
            // the slot's supply on, by each board's own line
            p.write(GPIO + 0x14, !2);
            p.write(GPIO + 12, 2);
            p.write_half(PUP + 0x0E, (1 << 12) | (1 << 15));
            p.write_half(PUP + 2, 1 << 12);
            p.write_half(PUP + 4, 1 << 15);
            p.write(MMC + 0x14, 100); // the response time-out, in clocks of the bus
            p.write(MMC + 0x1C, command);
            p.write(MMC + 0x20, 0);
            p.write(MMC + 4, control);
            p.0.push(0xEAFF_FFFE); // B .
            let mut a = on_board(id, p, 0, RELEASE);
            let case = format!("{id}, CMD{command}");
            let port = |a: &Assembled| {
                let d = board(a).fab().devs();
                assert!(d.slot.card.is_none(), "{case}");
                (d.slot.run.n_commands, d.mmc.value(STATUS), d.slot.run.n_timeouts)
            };
            run(&mut a, RELEASE);
            assert_eq!(port(&a), (1, COMMAND_RUNS, 0), "{case}: it takes its time");
            run(&mut a, 100_000);
            assert_eq!(port(&a), (1, status, timeouts), "{case}");
        }
    }
}

/// The flash of a snapshot, read without a machine: every die of the board, each over its part of the image, as the
/// machine has them, a word the program has written into the last die included.
#[test]
fn a_snapshot_gives_the_flash_of_every_die() {
    for id in ["rh51-r1", "nhl10-8414"] {
        let resolved = ngfxe_catalogue::resolve(&FirmwareIdentity::default(), Some(id)).unwrap();
        let node = ResolvedNode::of(resolved.board, resolved.board.step_node.id).unwrap();
        let banks = board_facts(&node).unwrap().banks;
        assert!(banks.len() > 1, "{id}: {} banks", banks.len());
        let last = banks[banks.len() - 1].base;
        let mut p = Program::default();
        for (at, v) in [(0xAAA, 0xAA), (0x554, 0x55), (0xAAA, 0xA0), (0x2_0000, 0x1234)] {
            p.write_half(last + at, v); // unlock, unlock, program, the word
        }
        p.0.push(0xEAFF_FFFE);
        let image = p.clone().lay(&board_facts(&node).unwrap(), 0).media[0].bytes.clone();
        let mut a = on_board(id, p, 0, RELEASE);
        run(&mut a, 32_000);
        let has = a
            .machine
            .step_node()
            .medium(0)
            .expect("the NOR")
            .whole()
            .expect("its bytes")
            .into_owned();
        assert!(has[..] != image[..], "{id}: the word is not in the die");
        let snap = a.machine.snapshot(ngfxe_emu_state::d4sn::SnapId::default()).unwrap();
        let file = ngfxe_emu_state::d4sn::File::parse(&snap, "a.snap").expect("a snapshot");
        let read = ngfxe_assembly::media::of(&file, &image, &mut |_| None).expect("its media");
        assert_eq!(read.len(), 1, "{id}");
        assert_eq!(read[0].slot, format!("{}.{NOR_SLOT}", ngfxe_node_wd2::NODE), "{id}");
        assert!(read[0].bytes == has, "{id}: another flash than the machine's");
        let other = ngfxe_assembly::media::of(&file, &image[2..], &mut |_| None);
        assert_eq!(other.unwrap_err(), "it was not taken on this flash image", "{id}");
    }
}

/// A snapshot holds the behaviour number it was taken under (D4SN version 3), so a machine of another number refuses it by
/// that name, and one of the same number goes on from it.
#[test]
fn a_snapshot_of_another_behaviour_number_is_refused() {
    use ngfxe_emu_state::d4sn::{self, SnapId};
    const NUMBER: &str = "the machine's behaviour";
    for (id, pll) in [("rh51-r1", 0x69F0), ("nhl10-8414", 0x6210)] {
        let of = |number: u32| {
            let mut a = start(id, pll, RELEASE);
            a.machine.set_identity(vec![(NUMBER, u64::from(number))]);
            a
        };
        let (now, same) = (ngfxe_node_wd2::BEHAVIOUR, SnapId::default());
        let mut before = of(now - 1);
        run(&mut before, 4_000);
        let snap = before.machine.snapshot(same).unwrap();
        assert_eq!(d4sn::version_of(&snap), Some(d4sn::VERSION_3), "{id}");
        let refused = of(now).machine.restore(&snap, &same, "a.snap").unwrap_err().to_string();
        assert!(refused.contains(NUMBER), "{id}: {refused}");
        let mut again = of(now - 1);
        again
            .machine
            .restore(&snap, &same, "a.snap")
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(again.machine.steps(), 4_000, "{id}");
    }
}

/// The 6600's infrared, its ring opened as its driver opens it: with the transceiver's shutdown (GPIO 18) low a byte
/// each way passes the second host port, and the CTSI's group 1 has the ring's interrupts, sent (bit 4), heard (5) and
/// received (3); with the shutdown high, or left an input, nothing passes. The 7610 has no transceiver and no such port.
#[test]
fn the_infrared_passes_while_the_transceiver_is_on() {
    const CTSI_GROUP1: u32 = 0x0C15_00BA;
    const ACCIF: u32 = 0x0C15_0500;
    const GPIO: u32 = 0x0C12_0C00;
    const SD: u32 = 1 << 18;
    // a byte-time at 115,200 bit/s
    const BYTE: u64 = 2_260;
    let program = |sd: Option<bool>| {
        let mut p = Program::default();
        if let Some(high) = sd {
            p.write(GPIO + if high { 0x0C } else { 0x10 }, SD);
            p.write(GPIO + 0x14, !SD);
        }
        p.write_half(ACCIF + 0x18, 0x200E); // the rate
        p.write_half(ACCIF + 0x6C, 0x001E); // the ring to infrared
        p.write_half(ACCIF + 0x10, 0x020B); // a byte a word, deaf to its own light, switched on
        p.write_half(ACCIF + 0x60, 0); // every byte's interrupt
        p.write_half(ACCIF + 0x3C, 0x0002); // slow infrared on
        p.write_half(CTSI_GROUP1, 0x0138);
        p.write_half(ACCIF + 0x54, 0x4100);
        p.0.push(0xEAFF_FFFE); // B .
        p
    };
    let ports = |a: &mut Assembled| {
        let mut out: Vec<HostPort> = Vec::new();
        a.machine.step_node_mut().host_ports(&mut out);
        out.iter().map(|p| p.name).collect::<Vec<_>>()
    };
    for (sd, on) in [(Some(false), true), (Some(true), false), (None, false)] {
        let mut a = on_board("nhl10-8414", program(sd), 0, RELEASE);
        assert_eq!(ports(&mut a), ["fbus", "ir", "bt"]);
        assert_eq!(a.facts.ir, Some("TFDU5102"));
        let group1 = |a: &Assembled| board(a).fab().devs().ctsi.pending_of(1) & 0x0138;
        run(&mut a, RELEASE + 2 * BYTE);
        let live = [0, 1, 2].map(|k| a.machine.step_node().port_live(k));
        assert_eq!(live, [true, on, false], "{sd:?}");
        let mut got = [0; 4];
        assert_eq!(
            a.machine.step_node_mut().port_recv(1, &mut got),
            usize::from(on),
            "{sd:?}"
        );
        assert_eq!(got[0], if on { 0x41 } else { 0 }, "{sd:?}");
        assert_eq!(group1(&a), if on { 0x0010 } else { 0 }, "{sd:?}");
        assert_eq!(a.machine.step_node_mut().port_send(1, &[0x42]), 1);
        assert_eq!(a.machine.step_node_mut().port_pending(1), 1);
        run(&mut a, RELEASE + 4 * BYTE);
        assert_eq!(a.machine.step_node_mut().port_pending(1), 0);
        assert_eq!(group1(&a), if on { 0x0038 } else { 0 }, "{sd:?}");
        let ir = &board(&a).fab().devs().accif.ir;
        assert_eq!(
            (ir.n_rx_bytes, ir.n_rx_dropped),
            if on { (1, 0) } else { (0, 1) },
            "{sd:?}"
        );
    }
    let mut a = on_board("rh51-r1", program(Some(false)), 0, RELEASE);
    assert_eq!(ports(&mut a), ["fbus", "bt", "usb"]);
    assert_eq!(a.facts.ir, None);
}

/// Read and both WD2 write forms on every CBUS select. Both boards have a power chip and gauge. The UEME has a second
/// address, and the 6600 its Bluetooth module at 5.
#[test]
fn the_assembled_cbus_reaches_each_fitted_target() {
    const DLR: u32 = 0x0C15_0420;
    const AR: u32 = 0x0C15_0422;
    const LDR: u32 = 0x0C15_0426;
    for (id, second, module) in [("rh51-r1", true, None), ("nhl10-8414", false, Some(5))] {
        for target in 0u8..8 {
            let answered = matches!(target, 1 | 4) || (target == 2 && second) || Some(target) == module;
            let expected = if answered { RunStop::Reached } else { RunStop::ModelStop };
            for start in [0x0100, 0x0200, 0] {
                let write = start != 0x0100;
                let mut p = Program::default();
                p.write_half(DLR, 15);
                p.write_half(AR, start | (u16::from(target) << 5));
                if write {
                    p.write_half(LDR, 0);
                }
                p.0.push(0xEAFF_FFFE);
                let mut a = on_board(id, p, 0, RELEASE);
                let mut runner = BasicRunner {
                    quiet: true,
                    ..BasicRunner::default()
                };
                let result = a.machine.run(&mut runner, 1500);
                let cb = &board(&a).fab().devs().uif.cbus;
                assert_eq!((cb.n_retired, cb.ready()), (1, true), "{id}: device {target}");
                assert_eq!((cb.last.device, cb.last.is_write), (target, write));
                assert_eq!(cb.last.had_target, answered);
                assert_eq!(cb.n_no_target, u64::from(!answered), "{id}: device {target}");
                assert_eq!(result, expected, "{id}: device {target}, start {start}");
            }
        }
    }
}
