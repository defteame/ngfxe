// SPDX-License-Identifier: MPL-2.0

//! The two cores at work beside one another, on programs made here: the MCU releases the DSP and both run their own code,
//! meeting at the memory they share, at ports and at interrupts; and the node's sections compared at points of a run.

#![allow(dead_code, reason = "not every test binary meets the cores in every way")]

use ngfxe_desc::Part;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions, Spawner};
use ngfxe_emu_core::line::Lines;
use ngfxe_emu_core::{AgentId, IrqInputs, Node, PhoneIo, Plain, RunExit, StepNode, Time};
use ngfxe_emu_state::{Visitor, save};
use ngfxe_ip_wd2::sysicv::{IRQ_BASE, reg};
use ngfxe_ip_wd2::systimer::{self, COUNT, MODE, PERIOD, RELOAD, STATE, STRIDE};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::soft_dual::encode_memory;
use ngfxe_node_wd2::dsp_views::{FLASH_WINDOW, LARGE_RAM, MCU_WINDOW_AT, RESET_IN_RAM, SDRAM_WINDOW, SDRAM_WINDOW_AT};
use ngfxe_node_wd2::levers;
use ngfxe_node_wd2::{ENTRY, MMC_SLOT, NOR_SLOT, TIME_BASE, Wd2Builder, Wd2Node, Wd2Options, board_facts};
use ngfxe_node_wd2::{pipe, serve};
use ngfxe_pmic_uem::uemek;
use ngfxe_subsys_lead3::instance::MEM;
use ngfxe_xlat::exec::Safe;

use super::Quiet;
use super::asm::Asm;

/// A thread for a part of the machine that asks for a processor core of its own.
#[allow(clippy::disallowed_methods, reason = "the test is the host here")]
pub(crate) fn core() -> Spawner {
    Spawner::new(|job| {
        let b = std::thread::Builder::new().stack_size(8 << 20);
        b.spawn(job).expect("a thread");
    })
}

pub(crate) const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// Where the DSP's program lies in its large RAM, and the program byte it is there.
pub(crate) const CODE_IN_RAM: usize = 0x100;
pub(crate) const CODE: u32 = LARGE_RAM + CODE_IN_RAM as u32;
/// The data word the two share: the first of the large RAM the MCU reaches, and the MCU's word there.
pub(crate) const SHARED: u32 = (LARGE_RAM + MCU_WINDOW_AT) / 2 + 0x800;
pub(crate) const SHARED_MCU: u32 = 0x0C03_0000 + 0x1000;
/// The interface's second control register, the DSP's PLL and the CTSI through the MCU's window.
pub(crate) const DSP_CTRL2: u32 = 0x0C14_B004;
pub(crate) const DSPPLL: u32 = 0x0C14_8000;
pub(crate) const CTSI: u32 = 0x0C15_0000;
/// The CTSI's fifth group's requests and their mask-clear, as the DSP's ports.
pub(crate) const CTSI_IIDR5: u32 = 0x8082;
pub(crate) const CTSI_DSPIMCR5: u32 = 0x8032;
/// The DSP's data word at the SDRAM's address `pa`, which both reach: the MCU's halfword there.
pub(crate) const fn dsp_word(pa: u32) -> u32 {
    (SDRAM_WINDOW + (pa - 0x0A00_0000 - SDRAM_WINDOW_AT)) / 2
}

/// The codec interface's start (`UIFCRCR`) as the DSP's port, and the steps of its frames.
pub(crate) const UIFCRCR: u32 = 0x821D;
pub(crate) const FRAME_STEPS: u64 = 3_250;
/// The audio request, bit 5 of the CTSI's fifth group: vector 4.
pub(crate) const AUDIO: u32 = 1 << 5;
/// The first port of the DSP's own DMA, and the end of its transfers: bit 4 of the CTSI's fifth group, vector 6.
pub(crate) const DMA: u32 = 0x1800;
pub(crate) const DMA_END: u32 = 1 << 4;
/// The data words [`at_its_dma`] counts the ends it met in, and keeps the last one's channels in.
pub(crate) const ENDS: u32 = 0x3012;
pub(crate) const ENDED: u32 = 0x3013;
/// The first word of the MDI's ring towards the MCU, and its head and tail, the DSP's cell and the MCU's: the first
/// layout's (`ngfxe_mdi::Layout::RINGS_250_250`), as the DSP's words.
pub(crate) const D2M: u32 = 0x60FA;
pub(crate) const D2M_HEAD: u32 = 0x61F6;
/// The four cursors through the MCU's window; the head and the tail of that ring are at `+4` and `+6`.
pub(crate) const CURSORS_MCU: u32 = 0x0C10_03E8;
/// The mail's interrupt, bit 10 of the CTSI's third group, and the CTSI's output at the interrupt controllers.
pub(crate) const MAIL: u32 = 1 << 10;
pub(crate) const CTSI_SOURCE: u32 = 1 << 25;
/// The data word [`at_the_codec`] counts its frames in.
pub(crate) const FRAMES: u32 = 0x3010;

// an absolute data word, and a port, as operands
pub(crate) const ABS23: u32 = 0x31;
pub(crate) const PORT16: u32 = 0x51;

pub(crate) fn ins(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
    out.extend_from_slice(
        encode_bits(bits, fields, false, ext, &[])
            .unwrap_or_else(|e| panic!("{bits}: {e:?}"))
            .bytes(),
    );
}

/// `MOV #v, *(#word)`.
pub(crate) fn put(p: &mut Vec<u8>, word: u32, v: u32) {
    ins(
        p,
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', ABS23), (b'K', v)],
        Some(word),
    );
}

/// `ADD #1, *AR2` and beside it, in the same bundle, `PSH AR1`.
pub(crate) fn add_and_push(p: &mut Vec<u8>) {
    let at = ngfxe_isa_c55x::operand::ar_indirect(2, 0);
    ins(p, "11110111 MMMMMMMM KKKKKKKK KKKKKKKK", &[(b'M', at), (b'K', 1)], None);
    let push = encode_bits("0101000E SSSSx110", &[(b'S', 9)], true, None, &[]).unwrap();
    p.extend_from_slice(push.bytes());
}

/// `ADD #1, *(#word)`.
pub(crate) fn add_one(p: &mut Vec<u8>, word: u32) {
    ins(
        p,
        "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', ABS23), (b'K', 1)],
        Some(word),
    );
}

/// `MOV #3, AR2`, then `MOV *AR2, T0 || MOV *AR2, T1`: the second member's `Ymem` at an MMR, a bus error the core goes
/// on from (`ngfxe_cpu_c55x::BusError`). The packet's place.
pub(crate) fn bus_error(p: &mut Vec<u8>) -> u32 {
    ins(p, "0011110E kkkkDDDD", &[(b'k', 3), (b'D', 10)], None);
    let at = CODE + p.len() as u32;
    let load = |t| encode_bits("1010DDDD MMMMMMMM", &[(b'D', t)], false, None, &[]).unwrap();
    p.extend_from_slice(encode_memory(&load(4), &load(5), 2 << 3, 2 << 3).unwrap().bytes());
    at
}

/// `AMOV AR1, AR3` with one of its reserved bits set, in which a later core's manual has another instruction
/// (`ngfxe_cpu_c55x::LaterForm`). Its
/// place.
pub(crate) fn later_form(p: &mut Vec<u8>) -> u32 {
    let at = CODE + p.len() as u32;
    p.extend_from_slice(&[0x14, 0x91, 0xB1]);
    at
}

/// `MOV *(#from), AR1`, then AR1 to `*(#to)`.
pub(crate) fn copy(p: &mut Vec<u8>, from: u32, to: u32) {
    ins(p, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', ABS23)], Some(from));
    ins(p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(to));
}

/// `MOV #v, port(#port)`, of eight bits and of sixteen.
pub(crate) fn port(p: &mut Vec<u8>, port: u32, v: u32) {
    ins(
        p,
        "11100110 MMMMMMMM KKKKKKKK",
        &[(b'M', PORT16), (b'K', v)],
        Some(port),
    );
}

pub(crate) fn port16(p: &mut Vec<u8>, port: u32, v: u32) {
    ins(
        p,
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', PORT16), (b'K', v)],
        Some(port),
    );
}

/// `MOV port(#port), AR1`, then AR1 to `*(#to)`.
pub(crate) fn from_port(p: &mut Vec<u8>, port: u32, to: u32) {
    port_read(p, port);
    ins(p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', ABS23)], Some(to));
}

/// `MOV *(#from), AR1`, then AR1 to `port(#port)`.
pub(crate) fn to_port(p: &mut Vec<u8>, from: u32, port: u32) {
    ins(p, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', ABS23)], Some(from));
    ins(p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', PORT16)], Some(port));
}

/// `MOV port(#port), AR1`.
pub(crate) fn port_read(p: &mut Vec<u8>, port: u32) {
    ins(p, "1010DDDD MMMMMMMM", &[(b'D', 9), (b'M', PORT16)], Some(port));
}

/// The word of port `now` and `k` more to port `to`, through AR1.
pub(crate) fn time_from(p: &mut Vec<u8>, now: u32, k: u32, to: u32) {
    port_read(p, now);
    ins(
        p,
        "01111011 KKKKKKKK KKKKKKKK DDDDSSSS",
        &[(b'K', k), (b'D', 9), (b'S', 9)],
        None,
    );
    ins(p, "1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', PORT16)], Some(to));
}

/// A loop of `n` + 1 times 16 `NOP`s: some hundred steps with nothing anyone sees.
pub(crate) fn work(p: &mut Vec<u8>, n: u32) {
    over(p, n, |p| {
        for _ in 0..15 {
            ins(p, "0010000E", &[], None);
        }
    });
}

/// `n` + 1 `NOP`s as one repeat, some six a step: time the core passes without a look at each.
pub(crate) fn rest(p: &mut Vec<u8>, n: u32) {
    ins(p, "0000110E kkkkkkkk kkkkkkkk", &[(b'k', n)], None);
    ins(p, "0010000E", &[], None);
}

/// `n` + 1 times what `body` puts, and a `NOP` after it.
pub(crate) fn over(p: &mut Vec<u8>, n: u32, body: impl FnOnce(&mut Vec<u8>)) {
    let mut b = Vec::new();
    body(&mut b);
    ins(p, "0001011E kkkkkkkk kkkk1001", &[(b'k', n)], None);
    ins(p, "0000111E llllllll llllllll", &[(b'l', b.len() as u32)], None);
    p.append(&mut b);
    ins(p, "0010000E", &[], None);
}

/// `B` to program byte `to`.
pub(crate) fn far(to: u32) -> [u8; 4] {
    [0x6A, (to >> 16) as u8, (to >> 8) as u8, to as u8]
}

/// `IDLE`, its CPU domain set first.
pub(crate) fn idle(p: &mut Vec<u8>) {
    port(p, 1, 1);
    ins(p, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None);
}

/// The MCU releases the DSP: its PLL started, the interface's hold bits cleared, the rings' gate open.
pub(crate) fn release(m: &mut Asm) {
    let pll = u32::from(ngfxe_ip_upp::pll::pllcr_encode(12, 0, true));
    for (at, v) in [(DSPPLL, pll), (DSP_CTRL2, 0x0500), (CTSI + 2, 1)] {
        m.lit(0, at).lit(1, v).op(0xE1C0_10B0); // STRH r1, [r0]
    }
}

/// The MCU releases the DSP ([`release`]), then for good: `turns` + 1 rounds of a count in the SDRAM, and a look at the
/// word the DSP writes ([`SHARED`]) and a word for it, both on the bus's full path.
pub(crate) fn mcu(turns: u32) -> Vec<u32> {
    let mut m = Asm::default();
    release(&mut m);
    m.lit(2, 0x0A00_1000)
        .lit(11, SHARED_MCU)
        .label("turn")
        .op(0xE3A0_3000 | (turns & 0xFF)) // MOV r3, #turns
        .label("round")
        .op(0xE592_6000) // LDR r6, [r2]
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round")
        .op(0xE1DB_A0B0) // LDRH r10, [r11]
        .op(0xE088_800A) // ADD r8, r8, r10
        .op(0xE582_8008) // STR r8, [r2, #8]
        .op(0xE1CB_51B0) // STRH r5, [r11, #0x10]
        .op(0xE285_5001) // ADD r5, r5, #1
        .b(0xEA, "turn");
    m.done()
}

/// How the MCU meets an interrupt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Meets {
    /// Taken where it falls.
    Taken,
    /// Masked, the controller's source read until it is there.
    Polled,
    /// Waited for (CP15's wait), then taken.
    Waited,
    /// Its source not enabled: it reaches no line.
    Never,
}

/// The MCU beside the DSP with Timer1's zeros every `period` counts, met as `how`, `turns` rounds of a count between.
pub(crate) fn at_the_timer(period: u32, turns: u32, how: Meets) -> Vec<u32> {
    at_the_timer_and(period, turns, how, |_| {})
}

/// ... and what `last` adds at each turn's end.
pub(crate) fn at_the_timer_and(period: u32, turns: u32, how: Meets, last: impl FnOnce(&mut Asm)) -> Vec<u32> {
    let mut m = Asm::default();
    let nop = 0xE1A0_0000;
    m.b(0xEA, "start");
    for _ in 0..5 {
        m.op(nop);
    }
    // 0x18: the interrupt's vector; its handler acknowledges the timer and counts
    m.label("irq")
        .op(0xE58C_9000 | (STRIDE + STATE)) // STR r9, [r12, #STATE1]
        .op(0xE287_7001) // ADD r7, r7, #1
        .op(0xE582_7020) // STR r7, [r2, #0x20]
        .op(0xE25E_F004) // SUBS pc, lr, #4
        .label("start");
    release(&mut m);
    m.lit(2, 0x0A00_1000).lit(11, IRQ_BASE).lit(12, systimer::BASE);
    m.lit(1, period)
        .op(0xE58C_1000 | (STRIDE + PERIOD))
        .op(0xE58C_1000 | (STRIDE + COUNT))
        .op(0xE3A0_1000 | RELOAD)
        .op(0xE58C_1000 | (STRIDE + MODE))
        .op(0xE3A0_1002); // Timer1's source, bit 1
    if how != Meets::Never {
        m.op(0xE58B_1000 | reg::ENABLE);
    }
    if how != Meets::Polled {
        m.op(0xE321_F013); // MSR CPSR_c, #0x13
    }
    m.label("turn")
        .op(0xE3A0_3000 | (turns & 0xFF)) // MOV r3, #turns
        .label("round")
        .op(0xE592_6000) // LDR r6, [r2]
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round");
    match how {
        Meets::Taken | Meets::Never => {}
        Meets::Polled => {
            m.label("poll")
                .op(0xE59B_6000 | reg::SOURCE) // LDR r6, [r11, #SOURCE]
                .op(0xE356_0000) // CMP r6, #0
                .b(0x0A, "poll")
                .op(0xE58C_9000 | (STRIDE + STATE))
                .op(0xE287_7001)
                .op(0xE582_7020);
        }
        Meets::Waited => {
            m.op(0xEE07_9F90); // MCR p15, 0, r9, c7, c0, 4
        }
    }
    last(&mut m);
    m.b(0xEA, "turn");
    m.done()
}

/// Timer1 set to end every `period` counts, then from the label `turn` a wait for its next zero, `r7` the zeros so far.
pub(crate) fn at_each_zero(m: &mut Asm, period: u32) {
    m.lit(11, IRQ_BASE)
        .lit(12, systimer::BASE)
        .lit(1, period)
        .op(0xE58C_1000 | (STRIDE + PERIOD))
        .op(0xE58C_1000 | (STRIDE + COUNT))
        .op(0xE3A0_1000 | RELOAD)
        .op(0xE58C_1000 | (STRIDE + MODE))
        .op(0xE3A0_1002) // Timer1's source, bit 1
        .op(0xE58B_1000 | reg::ENABLE)
        .op(0xE3A0_7000) // MOV r7, #0
        .label("turn")
        .op(0xEE07_9F90) // MCR p15, 0, r9, c7, c0, 4
        .op(0xE58C_9000 | (STRIDE + STATE)) // STR r9, [r12, #STATE1]
        .op(0xE287_7001); // ADD r7, r7, #1
}

/// A loop of the DSP's in the part of the large RAM the MCU's window shows, and the words it counts in: its turns, and
/// the sum of the number each adds.
pub(crate) const LOOP: u32 = LARGE_RAM + MCU_WINDOW_AT + 0x2000;
pub(crate) const TURNS: u32 = 0x3000;
pub(crate) const SUM: u32 = 0x3001;

/// The node whose DSP runs [`LOOP`], adding 1 a turn, while the MCU writes another number, 9 to 16, into the loop's code
/// at each of Timer1's zeros, every `period` counts.
pub(crate) fn rewritten(period: u32) -> Wd2Node {
    let mut p = Vec::new();
    work(&mut p, 20);
    // ADD #1, *(#SUM): its number in bytes 2 and 3, a halfword of the MCU's
    let number = LOOP - LARGE_RAM - MCU_WINDOW_AT + p.len() as u32 + 2;
    assert!(number.is_multiple_of(2));
    add_one(&mut p, SUM);
    add_one(&mut p, TURNS);
    p.extend_from_slice(&far(LOOP));
    let mut m = Asm::default();
    release(&mut m);
    m.lit(0, (0x0C03_0000 + number) ^ 2); // the window exchanges a word's halfwords
    at_each_zero(&mut m, period);
    m.op(0xE207_1007) // AND r1, r7, #7
        .op(0xE281_1009) // ADD r1, r1, #9
        .op(0xE1C0_10B0) // STRH r1, [r0]
        .b(0xEA, "turn");
    let mut n = build(&m.done(), &far(LOOP));
    let f = n.fab_mut();
    f.mem.stores.bytes_mut(f.dsp_ram)[(LOOP - LARGE_RAM) as usize..][..p.len()].copy_from_slice(&p);
    n
}

/// The DSP's loop in its flash window: program byte and place in the die.
pub(crate) const FLASH_LOOP: u32 = FLASH_WINDOW + FLASH_LOOP_AT as u32;
const FLASH_LOOP_AT: usize = 0x10_0000;

/// The node whose DSP is to run [`FLASH_LOOP`], filling its instruction cache anew each turn, while the MCU, its code in
/// the SDRAM, programs a halfword of the same die at each of Timer1's zeros, every `period` counts: the die answers its
/// status until the program ends.
pub(crate) fn beside_a_program(period: u32) -> Wd2Node {
    const IN_SDRAM: u32 = 0x0A01_0000;
    let mut m = Asm::default();
    release(&mut m);
    at_each_zero(&mut m, period);
    m.lit(4, 0xAAA)
        .lit(5, 0x554)
        .lit(6, 0x00F0_0000)
        .op(0xE3A0_80AA) // MOV r8, #0xAA
        .op(0xE3A0_A055) // MOV r10, #0x55
        .op(0xE3A0_30A0) // MOV r3, #0xA0
        .op(0xE1C4_80B0) // STRH r8, [r4]
        .op(0xE1C5_A0B0) // STRH r10, [r5]
        .op(0xE1C4_30B0) // STRH r3, [r4]
        .op(0xE1C6_70B0) // STRH r7, [r6]
        .b(0xEA, "turn");
    let code = m.done();
    // LDR pc, =IN_SDRAM; NOP
    let mut n = build(&Asm::default().lit(15, IN_SDRAM).op(0xE1A0_0000).done(), &[]);
    let mut p = Vec::new();
    ins(&mut p, "0100011E kkkk0111", &[(b'k', 13)], None); // BSET CACLR
    work(&mut p, 20);
    add_one(&mut p, TURNS);
    p.extend_from_slice(&far(FLASH_LOOP));
    let f = n.fab_mut();
    let sdram = f.view.region(f.view.region_at(IN_SDRAM).unwrap()).unwrap();
    let (store, at) = (sdram.backing.unwrap().store, (IN_SDRAM - sdram.base) as usize);
    for (k, w) in code.iter().enumerate() {
        f.mem.stores.bytes_mut(store)[at + 4 * k..][..4].copy_from_slice(&w.to_le_bytes());
    }
    in_the_flash(&mut n, FLASH_LOOP_AT, &p);
    n
}

/// The MCU beside the DSP's [`posts`], `turns` rounds of a count between: their interrupt met as `how`, or none and the
/// ring's head read each turn. A post met is acknowledged, taken to its end (the tail set to the head) and counted at
/// `0x0A001020`.
pub(crate) fn at_the_mail(turns: u32, how: Option<Meets>) -> Vec<u32> {
    let serve = |m: &mut Asm| {
        m.op(0xE1CC_90B0) // STRH r9, [r12]
            .op(0xE1DA_40B4) // LDRH r4, [r10, #4]
            .op(0xE1CA_40B6) // STRH r4, [r10, #6]
            .op(0xE287_7001) // ADD r7, r7, #1
            .op(0xE582_7020); // STR r7, [r2, #0x20]
    };
    let mut m = Asm::default();
    m.b(0xEA, "start");
    for _ in 0..5 {
        m.op(0xE1A0_0000);
    }
    serve(m.label("irq")); // 0x18
    m.op(0xE25E_F004).label("start"); // SUBS pc, lr, #4
    release(&mut m);
    m.lit(2, 0x0A00_1000)
        .lit(9, MAIL)
        .lit(10, CURSORS_MCU)
        .lit(11, IRQ_BASE)
        .lit(12, CTSI + 0x100) // the group's requests
        .lit(1, CTSI_SOURCE)
        .op(0xE58B_1000 | reg::ENABLE)
        .lit(0, CTSI + 0x12) // its mask-clear
        .op(0xE1C0_90B0); // STRH r9, [r0]
    if matches!(how, Some(Meets::Taken | Meets::Waited)) {
        m.op(0xE321_F013); // MSR CPSR_c, #0x13
    }
    m.label("turn")
        .op(0xE3A0_3000 | (turns & 0xFF)) // MOV r3, #turns
        .label("round")
        .op(0xE592_6000) // LDR r6, [r2]
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round");
    match how {
        Some(Meets::Taken | Meets::Never) => {}
        Some(Meets::Waited) => {
            m.op(0xEE07_9F90); // MCR p15, 0, r9, c7, c0, 4
        }
        Some(Meets::Polled) => {
            m.label("poll")
                .op(0xE59B_6000 | reg::SOURCE) // LDR r6, [r11, #SOURCE]
                .op(0xE356_0000) // CMP r6, #0
                .b(0x0A, "poll");
            serve(&mut m);
        }
        None => {
            m.op(0xE1DA_40B4) // LDRH r4, [r10, #4]
                .op(0xE154_0008) // CMP r4, r8
                .op(0xE1A0_8004) // MOV r8, r4
                .b(0x0A, "turn");
            serve(&mut m);
        }
    }
    m.b(0xEA, "turn");
    m.done()
}

/// The DSP in its `IDLE`, with nothing that wakes it.
pub(crate) fn idles() -> Vec<u8> {
    let mut p = Vec::new();
    idle(&mut p);
    p.extend_from_slice(&far(CODE));
    p
}

/// The DSP posting to the MCU: half the ring's records at a time, each after `n` + 1 rounds of its own work, its head
/// moved, which the node answers with the MCU's interrupt ([`MAIL`]).
pub(crate) fn posts(n: u32) -> Vec<u8> {
    let mut p = Vec::new();
    // 42 records with nothing behind their headers (3 words each), then one with 2 bytes and 40 such: the ring's 250
    put(&mut p, D2M + 126 + 2, 2);
    let top = CODE + p.len() as u32;
    for head in [126, 0] {
        work(&mut p, n);
        add_one(&mut p, 0x3000);
        put(&mut p, D2M_HEAD, head);
    }
    p.extend_from_slice(&far(top));
    p
}

/// The DSP at work: counts in its own memory, a count the MCU reads, the word the MCU writes, and a port, each with
/// its own steps between.
pub(crate) fn dsp() -> Vec<u8> {
    let mut p = Vec::new();
    for k in 0..4 {
        work(&mut p, 40 + 9 * k);
        add_one(&mut p, 0x3000);
        work(&mut p, 3);
        add_one(&mut p, 0x3001 + k);
    }
    add_one(&mut p, SHARED ^ 1);
    work(&mut p, 5);
    copy(&mut p, (SHARED + 8) ^ 1, 0x3008);
    work(&mut p, 60);
    port(&mut p, CTSI_DSPIMCR5, 0);
    p.extend_from_slice(&far(CODE));
    p
}

/// The node with the MCU's `code` and the DSP's `program`, entered from its reset vector.
pub(crate) fn build(code: &[u32], program: &[u8]) -> Wd2Node {
    build_with(code, program, None)
}

/// ... with a memory card in its slot.
pub(crate) fn build_with(code: &[u32], program: &[u8], card: Option<&ngfxe_card::Image>) -> Wd2Node {
    build_set(code, program, card, &Wd2Options::default())
}

/// ... and the node's options `o`.
pub(crate) fn build_set(code: &[u32], program: &[u8], card: Option<&ngfxe_card::Image>, o: &Wd2Options) -> Wd2Node {
    build_on(code, program, card, o, Some(core()))
}

/// ... on a host that lends it `core`.
pub(crate) fn build_on(
    code: &[u32],
    program: &[u8],
    card: Option<&ngfxe_card::Image>,
    o: &Wd2Options,
    core: Option<Spawner>,
) -> Wd2Node {
    let r = super::board::node(None, false, &[]);
    let mut die = vec![0xFF; board_facts(&r).unwrap().nor_bytes()];
    for (k, w) in code.iter().enumerate() {
        die[ENTRY as usize + 4 * k..][..4].copy_from_slice(&w.to_le_bytes());
    }
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    if let Some(card) = card {
        media.media.push(LaidMedium {
            slot: MMC_SLOT,
            bytes: card.to_file().into_boxed_slice(),
        });
    }
    let mut n = Wd2Builder::build(
        &r,
        &NodeBuildOptions::default(),
        o,
        Box::new(Quiet),
        media,
        &Accel::default().with_core(core),
    )
    .unwrap();
    let f = n.fab_mut();
    let ram = f.mem.stores.bytes_mut(f.dsp_ram);
    ram[CODE_IN_RAM..][..program.len()].copy_from_slice(program);
    ram[RESET_IN_RAM as usize..][..4].copy_from_slice(&far(CODE));
    n
}

/// Runs to step `until` as the machine does, batches where it would ask for one.
pub(crate) fn run(n: &mut Wd2Node, until: u64) {
    reports(n, until);
}

/// ... and the lines the machine printed meanwhile, each with the step after which it was there.
pub(crate) fn said(n: &mut Wd2Node, until: u64) -> Vec<(u64, String)> {
    let mut lines = Vec::new();
    run_looking(n, until, &mut |n, _| {
        let mut out = Vec::new();
        n.take_diags(&mut out);
        lines.extend(out.iter().map(|d| (n.clock().steps, d.to_string())));
    });
    lines
}

/// ... and the steps after which the machine had something to report.
pub(crate) fn reports(n: &mut Wd2Node, until: u64) -> Vec<u64> {
    let mut at = Vec::new();
    run_looking(n, until, &mut |n, _| {
        let mut said = Vec::new();
        n.take_diags(&mut said);
        if !said.is_empty() {
            at.push(n.clock().steps);
        }
    });
    at
}

/// ... and the steps at whose end the MCU stood at its breakpoint `pc`, with its registers there.
pub(crate) fn breakpoints(n: &mut Wd2Node, until: u64, pc: u32) -> Vec<(u64, [u32; 16])> {
    let mut at = Vec::new();
    run_looking(n, until, &mut |n, stopped| {
        if stopped && n.core().pc() == pc {
            at.push((n.clock().steps, n.core().regs().r));
        }
    });
    at
}

/// ... `look` called after each batch and each step, with whether its last step may have stopped at a breakpoint.
fn run_looking(n: &mut Wd2Node, until: u64, look: &mut dyn FnMut(&mut Wd2Node, bool)) {
    while n.clock().steps < until {
        let (stopped, stop) = turn(n, until);
        assert_eq!(stop, None);
        look(n, stopped);
    }
    assert_eq!((n.clock().steps, n.clock().now.0), (until, until * TPS));
}

/// Runs to the step at whose end the machine stops, `until` at the latest; what stopped it.
pub(crate) fn run_to_stop(n: &mut Wd2Node, until: u64) -> Option<String> {
    while n.clock().steps < until {
        if let (_, Some(stop)) = turn(n, until) {
            return Some(stop);
        }
    }
    None
}

/// A batch or a step: whether its last step may have stopped at a breakpoint, and the machine's stop.
fn turn(n: &mut Wd2Node, until: u64) -> (bool, Option<String>) {
    let gated = !n.agents()[1].gate().is_open();
    let waits = n.core().waiting() && n.core().irq_lines() == IrqInputs::NONE;
    let p = if waits {
        n.run_plain(AgentId(1), until, &[])
    } else if gated || n.plain_interleaves() {
        n.run_plain(AgentId(0), until, &[])
    } else {
        Plain::default()
    };
    let mut stopped = p.tail;
    if p.steps == 0 {
        let b = Time(n.clock().now.0 + TPS);
        stopped = matches!(n.run_agent(AgentId(0), b), RunExit::Breakpoint { .. });
        if n.agents()[1].gate().is_open() {
            let _ = n.run_agent(AgentId(1), b);
        }
        n.device_phase(b);
    }
    // the step's tail: a reset of the chip the software asked, which a batch ends for
    if n.sw_reset().is_some() {
        assert!(
            p.steps == 0 || p.tail,
            "a batch that ends at a reset asks the step's tail"
        );
        n.end_quiet(true);
    }
    let stop = n.take_stop();
    assert!(p.halt.is_none() || stop.is_some(), "{:?}", p.halt);
    (stopped, stop)
}

struct Section<'a>(&'a mut Wd2Node, usize);

impl ngfxe_emu_state::Visit for Section<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.0.visit_section(self.1, v);
    }
}

/// Section `k`'s bytes, or why the node refuses them.
pub(crate) fn section(n: &mut Wd2Node, k: usize) -> Result<Vec<u8>, String> {
    save("test", &mut Section(n, k)).map_err(|e| e.why)
}

/// Every section's bytes but the NOR's, which no program here writes, as the machine saves them: what runs apart home
/// first.
pub(crate) fn state(n: &mut Wd2Node) -> Vec<(String, Vec<u8>)> {
    n.settle();
    let names: Vec<String> = n.sections().iter().map(|d| format!("{:?}", d.name)).collect();
    names
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let bytes = section(n, i).unwrap();
            (name, bytes)
        })
        .collect()
}

/// How often the DSP went to sleep, woke and was stopped: counts for the report, in no section.
pub(crate) fn slept(n: &Wd2Node) -> [u64; 3] {
    let s = n.dsp().lead3().expect("the DSP").agent.stats();
    [s.idles, s.wakes, s.stops]
}

/// How many instructions of the DSP's ran in blocks, of how many, and how many blocks were made.
pub(crate) fn ran(n: &Wd2Node) -> (u64, u64, u64) {
    let r = n.dsp_xlat_report().expect("a translator");
    let count = |end: &str| {
        r.split(end)
            .next()
            .and_then(|t| t.rsplit(' ').next())
            .and_then(|t| t.parse().ok())
            .unwrap_or_else(|| panic!("{r}"))
    };
    (
        count(" instruction(s) run translated"),
        n.dsp().lead3().unwrap().agent.core().instret(),
        count(" block(s) made"),
    )
}

/// The node with the DSP's two stacks laid and its instruction cache on before it enters `at`: no block is entered while a
/// stack pointer was never written, and none is made of code in memory that waits but through the cache.
pub(crate) fn stacked(mut n: Wd2Node, at: u32) -> Wd2Node {
    const FIRST: usize = 0x1_0000;
    let mut p = Vec::new();
    put(&mut p, 0x18, 0x1000); // SP
    put(&mut p, 0x4C, 0x1100); // SSP
    ins(&mut p, "0100011E kkkk0111", &[(b'k', 14)], None); // BSET CAEN
    ins(&mut p, "0100011E kkkk0111", &[(b'k', 13)], None); // BSET CACLR
    p.extend_from_slice(&far(at));
    let f = n.fab_mut();
    let ram = f.mem.stores.bytes_mut(f.dsp_ram);
    ram[FIRST..][..p.len()].copy_from_slice(&p);
    ram[RESET_IN_RAM as usize..][..4].copy_from_slice(&far(LARGE_RAM + FIRST as u32));
    n
}

/// In [`same`]'s switches: the host lends the DSP a line to memory of its own (`ngfxe_node_wd2::pipe`) in place of a thread
/// beside this one's.
pub(crate) const LINE: &str = "line";

/// ... whose processor core goes after so many of its calls on the line, the number after it.
pub(crate) const GOES: &str = "line.goes.";

/// [`LINE`] of a board with `more` parts.
pub(crate) fn line(more: &'static [&'static Part]) -> Lines {
    line_that_goes(more, u32::MAX)
}

fn line_that_goes(more: &'static [&'static Part], calls: u32) -> Lines {
    Lines::new(move || {
        // a ring of a few items, so that it fills
        Some(pipe::line_that_goes(&core(), 64, calls, move |l| {
            let mut order = Vec::new();
            l.order(&mut order);
            let r = super::board::node(None, false, more);
            serve(
                l,
                &order,
                |id| (id == r.board.id).then_some(r),
                |_| Some(Box::new(Quiet)),
            )
        }))
    })
}

/// In [`same`]'s switches: the DSP's translator over the safe executor, a block made at an address's first meeting.
pub(crate) const BLOCKS: &str = "blocks";

/// The node of `make` step by step, against others with the app's switches and those of `more` each, every section the same
/// at each of `points`; the others at the last. A switch of the app's of which `more` names a row is left to that row, and
/// the DSP is interpreted but where `more` has [`BLOCKS`].
pub(crate) fn same<const N: usize>(make: &dyn Fn() -> Wd2Node, more: [&[&str]; N], points: &[u64]) -> [Wd2Node; N] {
    same_doing(make, more, points, &[])
}

/// `n` with the app's switches and those of `more` ([`same`]).
pub(crate) fn switched(mut n: Wd2Node, more: &[&str]) -> Wd2Node {
    let left_out = |all: &str| {
        all == levers::DSP_XLAT
            || more
                .iter()
                .any(|m| m.strip_prefix(all).is_some_and(|row| row.starts_with('.')))
    };
    for &name in levers::ALL.iter().filter(|all| !left_out(all)).chain(more) {
        let set = match name {
            LINE => n.lend_line(line(&[])),
            goes if goes.starts_with(GOES) => {
                let calls = goes[GOES.len()..].parse().unwrap();
                n.lend_line(line_that_goes(&[], calls))
            }
            BLOCKS => n.use_dsp_executor(Safe::new(), 1),
            _ => n.set_speed(name, true),
        };
        assert!(set, "{name}");
    }
    n
}

/// What the host does to a node, and at which step.
pub(crate) type Deed<'a> = (u64, &'a dyn Fn(&mut Wd2Node));

/// ... the host doing `deeds` to each, whose steps come one after another; nothing is compared there, so what runs apart
/// stays there.
pub(crate) fn same_doing<const N: usize>(
    make: &dyn Fn() -> Wd2Node,
    more: [&[&str]; N],
    points: &[u64],
    deeds: &[Deed<'_>],
) -> [Wd2Node; N] {
    let run = |n: &mut Wd2Node, until: u64| {
        let from = n.clock().steps;
        for &(at, deed) in deeds.iter().filter(|d| (from..until).contains(&d.0)) {
            run(n, at);
            deed(n);
        }
        run(n, until);
    };
    let mut slow = make();
    let mut fast = more.map(|more| switched(make(), more));
    for &p in points {
        run(&mut slow, p);
        let want = state(&mut slow);
        for (i, n) in fast.iter_mut().enumerate() {
            run(n, p);
            for (w, g) in want.iter().zip(state(n)) {
                assert!(*w == g, "section {} differs at step {p}, run {i} {:?}", w.0, more[i]);
            }
            if slow.dsp().lead3().is_some() {
                assert_eq!(slept(&slow), slept(n), "its sleeps at step {p}, run {i} {:?}", more[i]);
            }
            let [a, b] = [&slow, &*n].map(|n| &n.fab().obs.poll);
            assert!(
                a.seq == b.seq && a.sites() == b.sites(),
                "the polls counted differ at step {p}, run {i} {:?}",
                more[i]
            );
        }
    }
    fast
}

/// The DSP's data word `word`.
pub(crate) fn own(n: &Wd2Node, word: u32) -> u16 {
    let f = n.fab();
    let v = &f.dsp.as_deref().unwrap().views[MEM];
    let r = v.region(v.region_at(2 * word).unwrap()).unwrap();
    let b = r.backing.unwrap();
    let at = (b.offset + 2 * word - r.base) as usize;
    let ram = f.mem.stores.bytes(b.store);
    u16::from_be_bytes([ram[at], ram[at + 1]])
}

/// The DSP at the codec interface's frames as its firmware's handler is: the interface started, then a loop: in its
/// `IDLE` until a frame's request (vector 4, which with INTM set ends it), the request cleared, the frame counted, `CSR`
/// + 1 `NOP`s and one more each turn, and the source acknowledged.
pub(crate) fn at_the_codec(delay: u32) -> Vec<u8> {
    at_the_codec_from(CODE, delay)
}

/// ... laid at program byte `at`.
pub(crate) fn at_the_codec_from(at: u32, delay: u32) -> Vec<u8> {
    at_the_codec_with(at, delay, &|_| {})
}

/// ... with `more` to do at each frame.
pub(crate) fn at_the_codec_with(at: u32, delay: u32, more: &dyn Fn(&mut Vec<u8>)) -> Vec<u8> {
    let mut a = Vec::new();
    put(&mut a, 0x18, 0x1000); // SP
    put(&mut a, 0x4C, 0x1100); // SSP
    put(&mut a, 0x00, 1 << 4); // IER0: vector 4
    put(&mut a, 0x3B, delay); // CSR
    port16(&mut a, CTSI_DSPIMCR5, AUDIO);
    port16(&mut a, UIFCRCR, 0x3C00);
    idle(&mut a);
    let top = at + a.len() as u32;
    put(&mut a, 0x01, 1 << 4); // IFR0
    add_one(&mut a, FRAMES);
    more(&mut a);
    ins(&mut a, "0100100E xxxxx000", &[], None); // RPT CSR
    ins(&mut a, "0010000E", &[], None);
    add_one(&mut a, 0x3B);
    port16(&mut a, CTSI_IIDR5, AUDIO);
    ins(&mut a, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None); // IDLE
    a.extend_from_slice(&far(top));
    a
}

/// The cycles of a codec frame at the rate the DSP has once its PLL is locked.
pub(crate) fn frame_cycles() -> u64 {
    let mut n = codec(0);
    run(&mut n, 100_000);
    let k = *n.dsp().lead3().unwrap().agent.core().clock();
    FRAME_STEPS * TPS * k.den / k.num
}

/// The DSP's `CSR`.
pub(crate) fn csr(n: &Wd2Node) -> u64 {
    u64::from(n.dsp().lead3().unwrap().agent.core().regs().csr)
}

/// A transfer of the DSP's own DMA on channel `ch`, started as the firmware's driver starts one: `count` words between the
/// local address `local` and the data word `ext`, which way by the control `ctrl`.
pub(crate) fn transfer(p: &mut Vec<u8>, ch: u32, count: u32, local: u32, ext: u32, ctrl: u32) {
    let at = DMA + 0x10 + 0x10 * ch;
    for (reg, v) in [
        (0, 4),
        (2, count),
        (4, local),
        (6, ext & 0xFFFF),
        (5, ext >> 16),
        (0, ctrl),
    ] {
        port16(p, at + reg, v);
    }
}

/// The DSP at its own DMA as its firmware is: the ends let through, then a loop: `starts`, its `IDLE` until an end's
/// request (vector 6, which with INTM set ends it), the request cleared, the channels that ended read, the end counted
/// and the source acknowledged.
pub(crate) fn at_its_dma(starts: &dyn Fn(&mut Vec<u8>)) -> Vec<u8> {
    let mut a = Vec::new();
    put(&mut a, 0x18, 0x1000); // SP
    put(&mut a, 0x4C, 0x1100); // SSP
    put(&mut a, 0x00, 1 << 6); // IER0: vector 6
    port16(&mut a, CTSI_DSPIMCR5, DMA_END);
    port16(&mut a, DMA + 3, 0x0F);
    let top = CODE + a.len() as u32;
    starts(&mut a);
    idle(&mut a);
    put(&mut a, 0x01, 1 << 6); // IFR0
    from_port(&mut a, DMA + 2, ENDED);
    add_one(&mut a, ENDS);
    port16(&mut a, CTSI_IIDR5, DMA_END);
    a.extend_from_slice(&far(top));
    a
}

/// Lays `bytes`, in the DSP's order, in the die from byte `at`, as the MCU's halfwords there, and as written there: what a
/// save of the node holds has them.
pub(crate) fn in_the_flash(n: &mut Wd2Node, at: usize, bytes: &[u8]) {
    let f = n.fab_mut();
    let die = f.mem.banks[0].0;
    for (k, b) in bytes.iter().enumerate() {
        f.mem.stores.bytes_mut(die)[at + (k ^ 1)] = *b;
    }
    f.mem
        .stores
        .mark_dirty(die, at as u32, bytes.len().next_multiple_of(2) as u32);
}

/// The node with the MCU's `code` and the DSP's `program` at the codec interface, the sound's converter powered and
/// the interface's clock on.
pub(crate) fn sounding(code: &[u32], program: &[u8]) -> Wd2Node {
    powered(build(code, program))
}

/// The node with the sound's converter powered and the codec interface's clock on.
pub(crate) fn powered(mut n: Wd2Node) -> Wd2Node {
    n.fab_mut().d.uem.uemek_mut().unwrap().reg[uemek::CODEC_REG] |= uemek::CODEC_SOUND;
    n.fab_mut().d.ctsi.cc2 |= 0x0010; // the codec interface's clock, as the cellular software sets it before a sound
    n
}

/// The node with the DSP [`at_the_codec`].
pub(crate) fn codec(delay: u32) -> Wd2Node {
    codec_beside(&mcu(57), delay)
}

/// ... beside the MCU's `code`.
pub(crate) fn codec_beside(code: &[u32], delay: u32) -> Wd2Node {
    sounding(code, &at_the_codec(delay))
}

/// The node with the DSP at work of its own and interrupted by the codec interface's frames, each counted, its stacks at
/// the words `sp` and `ssp` (of page 0, as its core has them).
pub(crate) fn interrupted(sp: u32, ssp: u32) -> Wd2Node {
    interrupted_beside(&mcu(57), sp, ssp)
}

/// ... beside the MCU's `code`.
pub(crate) fn interrupted_beside(code: &[u32], sp: u32, ssp: u32) -> Wd2Node {
    interrupted_at(code, sp, ssp, &|a| {
        work(a, 21);
        add_one(a, 0x3000);
    })
}

/// ... with `turn` its own work, again and again.
pub(crate) fn interrupted_at(code: &[u32], sp: u32, ssp: u32, turn: &dyn Fn(&mut Vec<u8>)) -> Wd2Node {
    let mut a = Vec::new();
    put(&mut a, 0x18, sp); // SP
    put(&mut a, 0x4C, ssp); // SSP
    put(&mut a, 0x00, 1 << 4); // IER0: vector 4
    port16(&mut a, CTSI_DSPIMCR5, AUDIO);
    port16(&mut a, UIFCRCR, 0x3C00);
    ins(&mut a, "0100011E kkkk0010", &[(b'k', 10)], None); // BCLR INTM
    let top = CODE + a.len() as u32;
    turn(&mut a);
    a.extend_from_slice(&far(top));
    let handler = CODE + a.len() as u32;
    add_one(&mut a, FRAMES);
    port16(&mut a, CTSI_IIDR5, AUDIO);
    ins(&mut a, "0100100E xxxxx101", &[], None); // RETI
    let mut n = sounding(code, &a);
    // the vector's record beside the reset's: its handler in bytes 1-3, NOPs behind
    let f = n.fab_mut();
    let record = &mut f.mem.stores.bytes_mut(f.dsp_ram)[RESET_IN_RAM as usize + 4 * 8..][..8];
    record[..4].copy_from_slice(&far(handler));
    record[4..].fill(0x20);
    n
}
