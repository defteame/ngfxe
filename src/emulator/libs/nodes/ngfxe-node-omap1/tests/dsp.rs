// SPDX-License-Identifier: MPL-2.0

//! The chip's DSP runs small programs beside the MPU: it starts where its boot mode says, its timer wakes it, the
//! mailboxes carry commands both ways, and an access its memory management unit has no entry for waits for the MPU.
//! Neither the cuts of a run nor a save change what the two do.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::{ArmBus as _, Data};
use ngfxe_emu_core::{Node as _, NodeRun, Origin, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::{Omap1Node, SDRAM_BASE};
use support::{bytes, ms};

/// Where the MPU's program lies and starts, and where it leaves the last command it had.
const CODE: u32 = SDRAM_BASE + 0x8000;
const RESULT: u32 = SDRAM_BASE + 0x1000;
/// The word the DSP counts in, in the SDRAM: its byte address `0x100020` behind a section entry.
const COUNT: u32 = SDRAM_BASE + 0x20;
/// The subsystem's RAM as the MPU sees it, and the word the DSP's timer handler counts in there.
const RAM: u32 = 0xE000_0000;
const TICKS: u32 = RAM + 0x400;

/// The MPU's registers: `ARM_RSTCT1`, `ARM_SYSST`, the port's boot mode, the DSP's memory management unit, the
/// mailboxes.
const RSTCT1: u32 = 0xFFFE_CE10;
const SYSST: u32 = 0x18;
const BOOT: u32 = 0xFFFE_C918;
const MMU: u32 = 0xFFFE_D200;
const MAILBOX: u32 = 0xFFFC_F000;
/// The MPU's first interrupt handler: its requests, and the setting of source 10, the DSP's first mailbox.
const REQUESTS: u32 = 0xFFFE_CB00;
const SOURCE_10: u32 = REQUESTS + 0x44;

/// The DSP's program from its byte address `0x10000`, where boot mode 5 goes.
const START: &[u8] = &[
    0xFB, 0x92, 0x01, 0x08, 0x98, // MOV #0108h, mmap(@IVPD): the vectors at 0x10800
    0xFB, 0x00, 0x01, 0x20, 0x98, // MOV #0120h, mmap(@IER0): mailbox 1 and timer 3
    0xFB, 0x51, 0x00, 0x01, 0x00, 0x01, // MOV #1, port(#0001h): IDLE stops the core alone
    0xFB, 0x51, 0x00, 0x20, 0x40, 0x04, // MOV #20h, port(#4004h): the timers' clock on
    0xFB, 0x51, 0x00, 0x00, 0x30, 0x02, // MOV #0, port(#3002h)
    0xFB, 0x51, 0x17, 0x6F, 0x30, 0x03, // MOV #5999, port(#3003h)
    0xFB, 0x51, 0x00, 0x23, 0x30, 0x00, // MOV #23h, port(#3000h): 12 MHz over 2, 6,000 of them, again and again
    0xFB, 0x51, 0x00, 0x01, 0xF8, 0x06, // MOV #1, port(#0F806h): the first command to the MPU
    0x46, 0xB2, // BCLR INTM
    0x7A, 0x00, 0x00, 0x0C, // IDLE
    0xF7, 0x31, 0x00, 0x01, 0x08, 0x00, 0x10, // ADD #1, *(#080010h)
    0x06, 0xFF, 0xF2, // B to IDLE
];
/// Its handler of timer 3, at `0x10400`.
const ON_TIMER: &[u8] = &[
    0xF7, 0x31, 0x00, 0x01, 0x00, 0x02, 0x00, // ADD #1, *(#000200h)
    0x48, 0x05, // RETI
];
/// Its handler of the MPU's first mailbox, at `0x10480`: the command and one more goes back.
const ON_MAIL: &[u8] = &[
    0xA4, 0x51, 0xF8, 0x02, // MOV port(#0F802h), T0
    0x40, 0x14, // ADD #1, T0
    0xC4, 0x51, 0xF8, 0x06, // MOV T0, port(#0F806h)
    0x48, 0x05, // RETI
];
/// A vector: its handler's address, and the instruction the core runs on the way, `MOV #n, mmap(@37h)`.
const fn vector(n: u8, to: u16) -> [u8; 8] {
    [0, 1, (to >> 8) as u8, to as u8, 0xE6, 0x6E, n, 0x98]
}

/// `DMA_CCR` for one block: both ends post-incremented, no event, on.
const ONCE: u16 = 0x5080;
/// The same for one block after another without end.
const EVER: u16 = ONCE | 0x0300;

/// A program that has the DMA's channel 1 copy a frame of four elements from the byte address `0x12000` to `to`, by the
/// type and the ports `csdp` names, with an interrupt at the block's end.
fn copies(csdp: u16, to: u32, ccr: u16) -> Vec<u8> {
    let mut code = vec![
        0xFB, 0x92, 0x01, 0x08, 0x98, // MOV #0108h, mmap(@IVPD)
        0xFB, 0x00, 0x02, 0x00, 0x98, // MOV #0200h, mmap(@IER0): the DMA's channel 1
    ];
    for (port, v) in [
        (0x0001, 1),
        (0x0C20, csdp),
        (0x0C22, 0x20),
        (0x0C24, 0x2000),
        (0x0C25, 0x0001),
        (0x0C26, to as u16),
        (0x0C27, (to >> 16) as u16),
        (0x0C28, 4),
        (0x0C29, 1),
        (0x0C21, ccr),
    ] {
        let [vh, vl] = u16::to_be_bytes(v);
        let [ph, pl] = u16::to_be_bytes(port);
        code.extend([0xFB, 0x51, vh, vl, ph, pl]); // MOV #v, port(#port)
    }
    code.extend([
        0x46, 0xB2, // BCLR INTM
        0x7A, 0x00, 0x00, 0x0C, // IDLE
        0x06, 0xFF, 0xF9, // B to IDLE
    ]);
    code
}

/// A program that calls a function in the SDRAM, at the byte address `0x100080`, stores the AR1 it returns at
/// [`TICKS`], sleeps until the MPU's next command, runs the two bytes `then` and begins again.
fn calls(then: [u8; 2]) -> Vec<u8> {
    let mut code = vec![
        0xFB, 0x92, 0x01, 0x08, 0x98, // MOV #0108h, mmap(@IVPD)
        0xFB, 0x00, 0x00, 0x20, 0x98, // MOV #0020h, mmap(@IER0): mailbox 1
        0xFB, 0x51, 0x00, 0x01, 0x00, 0x01, // MOV #1, port(#0001h): IDLE stops the core alone
        0xFB, 0x51, 0x00, 0x01, 0xF8, 0x06, // MOV #1, port(#0F806h): the first command to the MPU
        0x46, 0xB2, // BCLR INTM
        0x6C, 0x10, 0x00, 0x80, // CALL #100080h
        0xC9, 0x31, 0x00, 0x02, 0x00, // MOV AR1, *(#000200h)
        0x7A, 0x00, 0x00, 0x0C, // IDLE
    ];
    code.extend(then);
    code.extend([0x06, 0xFF, 0xEE]); // B to the CALL
    code
}

/// `value` at the register `pa`, as the MPU writes it.
fn poke(n: &mut Omap1Node, pa: u32, value: u16) {
    let _ = n.fab_mut().write16(pa, value, &Origin::default());
}

/// Entry 0 of the memory management unit: the DSP's megabyte at `0x100000` is the SDRAM's first.
fn map_sdram(n: &mut Omap1Node) {
    for (off, v) in [
        (0x24, 0),
        (0x2C, 0),
        (0x30, 0x4008),
        (0x34, (SDRAM_BASE >> 16) as u16),
        (0x38, 0x0300),
        (0x28, 1),
    ] {
        poke(n, MMU + off, v);
    }
}

/// A node with the DSP's program laid, its DSP let out of reset in boot mode 5, its memory management unit on. The MPU
/// sends each command of the DSP's back to it.
fn node(mapped: bool) -> Omap1Node {
    node_with(START, 8, mapped)
}

/// The same with `program`, whose interrupt `counted` counts at [`TICKS`].
fn node_with(program: &[u8], counted: u8, mapped: bool) -> Omap1Node {
    let words = [
        0xE59F_0020, // LDR r0, =MAILBOX
        0xE59F_1020, // LDR r1, =RESULT
        0xE59F_4020, // LDR r4, =REQUESTS
        0xE594_2000, // LDR r2, [r4]
        0xE312_0B01, // TST r2, #400h: the first of the DSP's mailboxes
        0x0AFF_FFFC, // BEQ to the LDR
        0xE1D0_30BC, // LDRH r3, [r0, #0x0C]
        0xE581_3000, // STR r3, [r1]
        0xE1C0_30B4, // STRH r3, [r0, #4]
        0xEAFF_FFF8, // B to the LDR
        MAILBOX,
        RESULT,
        REQUESTS,
    ];
    let mut n = support::node_of(Start {
        pieces: vec![
            (CODE, bytes(&words)),
            (RAM + 0x1_0000, program.into()),
            (RAM + 0x1_0400, ON_TIMER.into()),
            (RAM + 0x1_0480, ON_MAIL.into()),
            (RAM + 0x1_0800 + 8 * 5, vector(5, 0x0480).into()),
            (RAM + 0x1_0800 + 8 * u32::from(counted), vector(counted, 0x0400).into()),
            (RAM + 0x1_2000, (1..=16).collect::<Vec<u8>>().into()),
        ],
        entry: CODE,
        regs: Vec::new(),
        at_reset: false,
    });
    poke(&mut n, MMU + 0x08, 1);
    if mapped {
        map_sdram(&mut n);
    }
    poke(&mut n, MMU + 0x08, 3);
    poke(&mut n, BOOT, 5);
    poke(&mut n, RSTCT1, 6);
    poke(&mut n, SOURCE_10, 2);
    settle(&mut n);
    n
}

/// What the test wrote takes effect, as the node's next device phase has it.
fn settle(n: &mut Omap1Node) {
    let t = n.now().0 + 1;
    run(n, Time(t));
}

/// Runs `n` to `h`.
fn run(n: &mut Omap1Node, h: Time) {
    while n.now() < h {
        let exit = n.run_to(h);
        assert!(
            matches!(exit, RunExit::Limit | RunExit::Yield),
            "{exit:?}: {:?}",
            n.take_halt()
        );
    }
}

/// The MPU's halfword at `at`.
fn half(n: &Omap1Node, at: u32) -> u16 {
    u16::from_le_bytes(n.fab().peek(at, 2).unwrap().try_into().unwrap())
}

/// Every section's name and bytes.
fn saved(n: &mut Omap1Node) -> Vec<(String, Vec<u8>)> {
    let names: Vec<String> = n.sections().iter().map(|s| s.name.to_string()).collect();
    names
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let mut w = Saver::new("a node's section");
            n.visit_section(i, &mut w);
            (name, w.finish().unwrap())
        })
        .collect()
}

fn same(a: &mut Omap1Node, b: &mut Omap1Node) {
    for ((name, a), (_, b)) in saved(a).into_iter().zip(saved(b)) {
        assert!(a == b, "{name} differs");
    }
}

#[test]
fn the_boot_mode_chooses_the_start() {
    let mut n = node(true);
    poke(&mut n, RSTCT1, 4);
    settle(&mut n);
    // the idle mode: every domain idles, which ARM_SYSST tells the MPU, and nothing of the program runs
    poke(&mut n, BOOT, 2);
    poke(&mut n, RSTCT1, 6);
    run(&mut n, ms(2));
    assert_eq!(n.fab().d.clkm.value(SYSST) & 0x40, 0x40);
    assert_eq!(half(&n, TICKS), 0);
    // held again, and let go to the program
    poke(&mut n, RSTCT1, 4);
    settle(&mut n);
    assert_eq!(n.fab().d.clkm.value(SYSST) & 0x40, 0);
    poke(&mut n, BOOT, 5);
    poke(&mut n, RSTCT1, 6);
    run(&mut n, Time(ms(5).0 + ms(1).0 / 2));
    assert_eq!(half(&n, TICKS).swap_bytes(), 3, "one a millisecond");
}

#[test]
fn the_timer_wakes_the_dsp_and_its_word_reaches_the_mpu() {
    let mut n = node(true);
    run(&mut n, Time(ms(10).0 + ms(1).0 / 2));
    // the subsystem's RAM through the port as it is out of a reset, each halfword's bytes exchanged
    assert_eq!(half(&n, TICKS).swap_bytes(), 10);
    // the SDRAM with no conversion of the traffic controller's: every wake counts there, the mailbox's too
    assert!(half(&n, COUNT) >= 10);
}

#[test]
fn the_dma_copies_and_interrupts_at_the_end() {
    // four elements of 8, 16 and 32 bits, to the dual-access RAM and to the SDRAM
    for (kind, bytes) in [(0, 4), (1, 8), (2, 16)] {
        for (port, to, at) in [(1, 0x0600, RAM + 0x600), (2, 0x10_0040, SDRAM_BASE + 0x40)] {
            let mut n = node_with(&copies(port << 9 | kind, to, ONCE), 9, true);
            run(&mut n, ms(1));
            let got = n.fab().peek(at, 16).unwrap().to_vec();
            // a word's bytes stand exchanged where the SDRAM keeps the word's value
            let mut want: Vec<u8> = (1..=16).map(|b| if b <= bytes { b } else { 0 }).collect();
            if port == 2 {
                want.chunks_exact_mut(2).for_each(|w| w.swap(0, 1));
            }
            assert_eq!(got, want, "kind {kind} to {at:#x}");
            assert_eq!(half(&n, TICKS).swap_bytes(), 1, "one block, one interrupt");
            assert_eq!(n.fab().d.side.dma.n_elements, 4);
        }
    }
}

#[test]
fn a_port_the_address_is_not_behind_stops_the_dma() {
    // the dual-access RAM's port with an address of the SDRAM's
    let mut n = node_with(&copies(1 << 9 | 1, 0x10_0040, ONCE), 24, true);
    run(&mut n, ms(1));
    let dma = &n.fab().d.side.dma;
    assert_eq!((dma.n_elements, dma.n_refused), (0, 1));
    assert_eq!(half(&n, SDRAM_BASE + 0x40), 0);
}

#[test]
fn a_command_goes_to_and_fro() {
    let mut n = node(true);
    run(&mut n, ms(5));
    let first = half(&n, RESULT);
    assert!(first > 100, "{first} commands in 5 ms");
    run(&mut n, ms(10));
    assert!(half(&n, RESULT) > first + 100);
}

#[test]
fn a_cache_clear_shows_the_dsp_the_code_the_mpu_loaded() {
    // BSET CACLR, and NOP_16 in its place
    for (then, seen) in [([0x46, 0xD7], 2), ([0x5E, 0x80], 1)] {
        let mut n = node_with(&calls(then), 8, true);
        // MOV #1, AR1 and RET: with no conversion an instruction's 32 bits have the MPU's value
        poke(&mut n, SDRAM_BASE + 0x82, 0x3C19);
        poke(&mut n, SDRAM_BASE + 0x80, 0x4804);
        run(&mut n, ms(1));
        assert_eq!(half(&n, TICKS).swap_bytes(), 1);
        // MOV #2, AR1 in the first one's place
        poke(&mut n, SDRAM_BASE + 0x82, 0x3C29);
        run(&mut n, ms(2));
        assert_eq!(half(&n, TICKS).swap_bytes(), seen, "{then:X?}");
    }
}

#[test]
fn an_access_without_an_entry_waits_for_the_mpu() {
    let mut n = node(false);
    run(&mut n, ms(2));
    let mmu = &n.fab().d.side.mmu;
    assert!(mmu.held());
    assert_eq!(mmu.n_faults, 1);
    // the fault's cause, no entry, and its address
    let fab = n.fab_mut();
    let read = |fab: &mut ngfxe_node_omap1::fabric::Fab, off| fab.read16(MMU + off, &Origin::default());
    assert_eq!(read(fab, 0x14), Data::ok(2));
    assert_eq!((read(fab, 0x0C), read(fab, 0x10)), (Data::ok(0x10), Data::ok(0x20)));
    let ticks = half(&n, TICKS);
    run(&mut n, ms(4));
    assert_eq!((half(&n, TICKS), half(&n, COUNT)), (ticks, 0), "it stands");
    // the entry, then the acknowledgement: the access is made, once
    map_sdram(&mut n);
    poke(&mut n, MMU + 0x18, 1);
    run(&mut n, ms(8));
    assert_eq!(n.fab().d.side.mmu.n_faults, 1);
    // written without the valid bit, it is valid, and preserved it outlives a global flush
    poke(&mut n, MMU + 0x3C, 1);
    poke(&mut n, MMU + 0x28, 2);
    let fab = n.fab_mut();
    assert_eq!((read(fab, 0x30), read(fab, 0x48)), (Data::ok(0x4008), Data::ok(0x400C)));
    assert!(half(&n, TICKS).swap_bytes() > ticks.swap_bytes());
    assert!(half(&n, COUNT) > 0);
}

/// The program with the timer and the mailbox, and the one whose DMA copies to the SDRAM without end.
const STARTS: [fn() -> Omap1Node; 2] = [
    || node(true),
    || node_with(&copies(2 << 9 | 1, 0x10_0040, EVER), 9, true),
];

#[test]
fn the_cuts_of_a_run_do_not_change_the_two() {
    for start in STARTS {
        let (mut whole, mut cut) = (start(), start());
        run(&mut whole, ms(3));
        let mut t = 0;
        for step in (0u64..).map(|k| 1 + (k * 7_919) % 10_007) {
            t = (t + step).min(ms(3).0);
            run(&mut cut, Time(t));
            if t == ms(3).0 {
                break;
            }
        }
        same(&mut whole, &mut cut);
    }
}

#[test]
fn a_saved_node_goes_on_with_its_dsp() {
    for start in STARTS {
        for t in [Time(ms(1).0 + 12_345), Time(ms(2).0 + 777), ms(3)] {
            let mut a = start();
            run(&mut a, t);
            let mut b = start();
            for (i, (_, s)) in saved(&mut a).iter().enumerate() {
                let mut r = Loader::new("a node's section", s);
                b.visit_section(i, &mut r);
                assert_eq!((r.remaining(), r.into_error()), (0, None));
            }
            b.loaded();
            run(&mut a, ms(5));
            run(&mut b, ms(5));
            same(&mut a, &mut b);
        }
    }
}
