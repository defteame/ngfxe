// SPDX-License-Identifier: MPL-2.0

//! LLE mode on a registered board with a synthetic die. Every DSP program is built with `ngfxe-isa-c55x`'s encoder;
//! every die and record byte is synthetic.
//!
//! This file holds the rig: the board, the DSP's program and its d2m record, the node built with it, agent 1's start,
//! release and steps as the machine drives them, the MCU's programs and the die out of its array. The tests are in
//! `lle/`, each named under its part (`timing::the_dsp_clock_follows_dsppll`): `composition`, `batches`, `mcu_wait`,
//! `busy_chip`, `timing`, `radio`, `codec`, `voice`, `xlat` (both translators) and `bus_copy` (the node's DSP bus held
//! equal to `ngfxe_subsys_lead3::bus`).

mod support;

#[path = "lle/batches.rs"]
mod batches;
#[path = "lle/bus_copy.rs"]
mod bus_copy;
#[path = "lle/busy_chip.rs"]
mod busy_chip;
#[path = "lle/codec.rs"]
mod codec;
#[path = "lle/composition.rs"]
mod composition;
#[path = "lle/held_banks.rs"]
mod held_banks;
#[path = "lle/mcu_wait.rs"]
mod mcu_wait;
#[path = "lle/radio.rs"]
mod radio;
#[path = "lle/timing.rs"]
mod timing;
#[path = "lle/voice.rs"]
mod voice;
// the translators' tests: each needs the desktop executor
#[cfg(feature = "xlat-native")]
#[path = "lle/xlat.rs"]
mod xlat;

use ngfxe_emu_core::build::{Accel, BootState, LaidMedia, NodeBuildOptions};
use ngfxe_emu_core::{AgentId, DiagEvent, GateReasons, MasterId, Node, RunExit, StepNode, Time};
use ngfxe_emu_instruments::trace::{self, Header};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_mdi::mdit;
use ngfxe_mdi::transcript::{Dir, Item};
use ngfxe_node_upp::board::BoardFacts;
use ngfxe_node_upp::config::{DspSetup, MemoryMap, UppOptions};
use ngfxe_node_upp::devs::id;
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::one_fabric::{DspAccess, DspAccessKind, DspFabricConfig, DspTiming, RingsGate, Role};
use ngfxe_node_upp::surface::NOR;
use ngfxe_node_upp::{UppNode, lle};
use ngfxe_part_mem::nor::Cmdset;
use ngfxe_part_mem::nor::cmd::{
    AMD_AUTOSELECT, AMD_ERASE_SECTOR, AMD_ERASE_SETUP, AMD_UNLOCK_ADDR1, AMD_UNLOCK_ADDR2, AMD_UNLOCK1, AMD_UNLOCK2,
    INTEL_CONFIRM, INTEL_ERASE_SETUP, INTEL_READ_ID,
};
use ngfxe_pmic_uem::{audio, reg};
use support::net::Quiet;
use support::{carry, facts, lay, load_section, reset_cpu, save_section, sections_of, words};

const BOARD: &str = "rh20-0901";

/// Master ticks a step (the UPP's).
const TPS: u64 = 90;

/// The DSP program's first byte: die offset `0x100` in the flash window (program byte `0x800000` is die offset 0).
const CODE: u32 = 0x0080_0100;

const CODE_DIE: usize = 0x100;

/// The boot window as the MCU sees it (the small banks' top), aliased at the reset page `0xFFFF00`.
const BOOT: u32 = 0x007F_FF00;

/// DSPMIF.
const DSPMIF: u32 = 0x0600_B000;

/// The CTSI (`CTSISSSR` at `+0x02`, `CTSISSCR` at `+0x04`).
const CTSI: u32 = 0x0601_0000;

/// The MCU's pc for its accesses.
const MCU_PC: u32 = 0x0100_0100;

/// The d2m ring's first element and the d2m head cursor, as DSP data words.
const D2M_RING: u32 = 0x60FA;

const D2M_HEAD: u32 = 0x61F6;

fn lle_options() -> UppOptions {
    UppOptions {
        memory: MemoryMap::OneFabric(DspFabricConfig::default()),
        dsp: DspSetup::Lle,
        nor_instant: true,
        dsp_log: true,
        ..UppOptions::default()
    }
}

fn ins(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
    out.extend_from_slice(
        encode_bits(bits, fields, false, ext, &[])
            .unwrap_or_else(|e| panic!("{bits}: {e:?}"))
            .bytes(),
    );
}

const MOV_K16_SMEM: &str = "11111011 MMMMMMMM KKKKKKKK KKKKKKKK";

const ABS23: u32 = 0x31;

const PORT16: u32 = 0x51;

/// A synthetic d2m record of 5 ring elements: the ISI header of a 4-byte message from device `0x7C` on resource
/// `0xDA`, id 1.
const RECORD: [u16; 5] = [0x1200, 0x7CDA, 0x0004, 0x0000, 0x0001];

/// The DSP's program and the program byte after its `IDLE`: `MOV #1, port(#1)` (`RHEA_ICR`'s CPU domain); with
/// `post`, the record into the d2m ring and the head moved past it; `IDLE`; `MOV #1, AR1`; `B $`.
fn program(post: bool) -> (Vec<u8>, u32) {
    program_heading(post, D2M_HEAD)
}

/// [`program`] with its d2m head at data word `head`.
fn program_heading(post: bool, head: u32) -> (Vec<u8>, u32) {
    let mut p = Vec::new();
    ins(
        &mut p,
        "11100110 MMMMMMMM KKKKKKKK",
        &[(b'M', PORT16), (b'K', 1)],
        Some(1),
    );
    if post {
        for (k, w) in RECORD.iter().enumerate() {
            ins(
                &mut p,
                MOV_K16_SMEM,
                &[(b'M', ABS23), (b'K', u32::from(*w))],
                Some(D2M_RING + k as u32),
            );
        }
        ins(
            &mut p,
            MOV_K16_SMEM,
            &[(b'M', ABS23), (b'K', RECORD.len() as u32)],
            Some(head),
        );
    }
    ins(&mut p, "01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None);
    let after_idle = CODE + p.len() as u32;
    ins(&mut p, "0011110E kkkkDDDD", &[(b'k', 1), (b'D', 9)], None);
    ins(&mut p, "0100101E 0LLLLLLL", &[(b'L', 0x7E)], None);
    (p, after_idle)
}

/// A node on `bf` with `o`, the DSP's program in the die and the rails up.
fn node(bf: &BoardFacts, o: &UppOptions, post: bool) -> UppNode {
    node_laid(bf, o, &program(post).0)
}

/// [`node`] with no cell on the air (the network built with `--net off`).
fn node_off(bf: &BoardFacts, o: &UppOptions, post: bool) -> UppNode {
    node_laid_on(bf, o, &program(post).0, Quiet::off())
}

/// [`node`] with the program `p` laid, the default cell on the air.
fn node_laid(bf: &BoardFacts, o: &UppOptions, p: &[u8]) -> UppNode {
    node_laid_on(bf, o, p, Quiet::on())
}

/// [`node`] with the program `p` laid, handed the network `net`.
fn node_laid_on(bf: &BoardFacts, o: &UppOptions, p: &[u8], net: Box<Quiet>) -> UppNode {
    let mut die = vec![0xFFu8; bf.flash_bytes as usize];
    die[CODE_DIE..CODE_DIE + p.len()].copy_from_slice(p);
    let mut n = UppNode::build(
        bf,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        o,
        net,
        LaidMedia::one(NOR, die.into_boxed_slice()),
        BootState::at(MCU_PC),
        &Accel::default(),
    )
    .expect("LLE mode builds");
    n.fab_mut().power_mut().on = true;
    // the stack pointers, as the firmware's handler sets them first (a debugger's write): the core takes no request,
    // and so wakes no IDLE, before both are set
    let r = n.lle_mut().unwrap().agent.core_mut().regs_mut();
    r.sp = 0x3000;
    r.ssp = 0x3800;
    r.sp_init = true;
    r.ssp_init = true;
    n
}

fn now(n: &UppNode) -> Time {
    Time(n.fab().ctx().now * TPS)
}

/// The MCU's start as `hw_conf_start_dsp`'s first mode does it, the rings ready first ([`rings_ready`]): the reset
/// vector into the boot window (the 32-bit stack, the handler at [`CODE`]), the banks' owners, the start, then the
/// device phase. The rings' gate's own tests use [`release`].
fn start(n: &mut UppNode) {
    rings_ready(n);
    release(n);
}

/// [`start`] without the rings ready.
fn release(n: &mut UppNode) {
    let vector = [0x6A, (CODE >> 16) as u8, (CODE >> 8) as u8, CODE as u8];
    for (k, b) in vector.iter().enumerate() {
        n.fab_mut().write(By::Cpu(MCU_PC), 1, BOOT + k as u32, u32::from(*b));
    }
    n.fab_mut().write(By::Cpu(MCU_PC), 2, DSPMIF + 4, 0x50FC);
    n.fab_mut().write(By::Cpu(MCU_PC), 2, DSPMIF + 2, 0x0AA9);
    let t = now(n);
    n.device_phase(t);
}

/// `hw_mdi_reset`'s last write, "the rings are ready" (`CTSISSSR ← 1`, SSSR bit 0), then the device phase.
fn rings_ready(n: &mut UppNode) {
    n.fab_mut().write(By::Cpu(MCU_PC), 2, CTSI + 2, 1);
    let t = now(n);
    n.device_phase(t);
}

/// `k` steps as the machine takes them with the MCU gated: item 16b to each step's boundary, then its device phase.
/// Returns the last run's exit.
fn steps(n: &mut UppNode, k: u64) -> RunExit {
    let mut last = RunExit::Gated;
    for _ in 0..k {
        let b = Time(now(n).0 + TPS);
        if n.agents()[1].gate().is_open() {
            last = n.run_agent(AgentId(1), b);
        }
        n.device_phase(b);
    }
    last
}

fn names(n: &UppNode) -> Vec<String> {
    n.sections().iter().map(|d| d.name.to_string()).collect()
}

/// The MCU's program, laid in the PDRAM with the MCU reset into it: with `release`, the DSP's start then `B .` (as in
/// `batches::a_plain_batch_ends_at_the_release_with_item_16b_run`); else `B .` alone.
fn mcu_program(n: &mut UppNode, release: bool) {
    let base = n.fab().pdram_base() + 0x1000;
    let prog = if release {
        words(&[
            0xE59F_0010,
            0xE59F_1010,
            0xE59F_2010,
            0xE1C0_20B4,
            0xE1C0_10B2,
            0xEAFF_FFFE,
            DSPMIF,
            0x0000_0AA9,
            0x0000_50FC,
        ])
    } else {
        words(&[0xEAFF_FFFE])
    };
    lay(n, base, &prog);
    reset_cpu(n, base);
}

/// A node whose MCU runs: with `None` it starts the DSP into the handler in flash, else it spins while the DSP, already
/// started, runs `code` from the boot window (a reset vector, then its loop).
fn running_mcu(bf: &BoardFacts, code: Option<&[u8]>) -> UppNode {
    running_mcu_with(bf, code, &lle_options())
}

/// [`running_mcu`] with options `o`.
fn running_mcu_with(bf: &BoardFacts, code: Option<&[u8]>, o: &UppOptions) -> UppNode {
    let mut n = node(bf, o, false);
    rings_ready(&mut n);
    let vector = [0x6A, (CODE >> 16) as u8, (CODE >> 8) as u8, CODE as u8];
    let boot: &[u8] = code.unwrap_or(&vector);
    for (k, b) in boot.iter().enumerate() {
        n.fab_mut().write(By::Runner(0), 1, BOOT + k as u32, u32::from(*b));
    }
    if code.is_some() {
        n.fab_mut().write(By::Cpu(MCU_PC), 2, DSPMIF + 4, 0x50FC);
        n.fab_mut().write(By::Cpu(MCU_PC), 2, DSPMIF + 2, 0x0AA9);
        let t = now(&n);
        n.device_phase(t);
        assert!(n.agents()[1].gate().is_open(), "the DSP running");
    }
    mcu_program(&mut n, code.is_none());
    let mut lines = Vec::new();
    n.take_diags(&mut lines);
    n
}

/// `k` steps of `n` as the machine takes them when the node interleaves: item 5's plain batch (the MCU's and agent 1's
/// steps), or the general step where the node declines one. Returns how many steps the batches took.
fn interleaved_steps(n: &mut UppNode, k: u64) -> u64 {
    interleaved_said(n, k, &mut Vec::new())
}

/// ... and what the machine printed meanwhile.
fn interleaved_said(n: &mut UppNode, k: u64, lines: &mut Vec<DiagEvent>) -> u64 {
    let to = n.clock().steps + k;
    let mut batched = 0;
    while n.clock().steps < to {
        let p = n.run_plain(AgentId(0), to, &[]);
        assert!(!p.tail && p.halt.is_none(), "{p:?}");
        batched += p.steps;
        if p.steps == 0 {
            gated_steps(n, 1);
        }
        n.take_diags(lines);
    }
    batched
}

/// Puts the die in its identifier mode, which holds until a read-array command, in either command set; the flash window
/// then answers the die, not its array (`Fab::nor_busy`).
fn die_out_of_array(n: &mut UppNode) {
    let (cmdset, base) = (n.fab().devs().nor().nor.cfg.cmdset, n.fab().devs().nor().cfg.base);
    let mut wr = |a: u32, v: u16| n.fab_mut().write(By::Cpu(MCU_PC), 2, base + a, u32::from(v));
    match cmdset {
        Cmdset::Intel => wr(0, INTEL_READ_ID),
        Cmdset::Amd => {
            wr(AMD_UNLOCK_ADDR1 << 1, AMD_UNLOCK1);
            wr(AMD_UNLOCK_ADDR2 << 1, AMD_UNLOCK2);
            wr(AMD_UNLOCK_ADDR1 << 1, AMD_AUTOSELECT);
        }
    }
    assert!(n.fab().nor_busy(), "the flash window answers the die, not its array");
}

/// Starts an erase of the sector at the die's middle, in either command set; the die answers its status until the
/// erase's time has passed. Returns the status's address in the window.
fn die_erasing(n: &mut UppNode) -> u32 {
    let (cmdset, base) = (n.fab().devs().nor().nor.cfg.cmdset, n.fab().devs().nor().cfg.base);
    let off = n.fab().devs().nor().nor.cfg.geom.total_bytes / 2;
    let mut wr = |a: u32, v: u16| n.fab_mut().write(By::Cpu(MCU_PC), 2, base + a, u32::from(v));
    match cmdset {
        Cmdset::Intel => {
            wr(off, INTEL_ERASE_SETUP);
            wr(off, INTEL_CONFIRM);
        }
        Cmdset::Amd => {
            wr(AMD_UNLOCK_ADDR1 << 1, AMD_UNLOCK1);
            wr(AMD_UNLOCK_ADDR2 << 1, AMD_UNLOCK2);
            wr(AMD_UNLOCK_ADDR1 << 1, AMD_ERASE_SETUP);
            wr(AMD_UNLOCK_ADDR1 << 1, AMD_UNLOCK1);
            wr(AMD_UNLOCK_ADDR2 << 1, AMD_UNLOCK2);
            wr(off, AMD_ERASE_SECTOR);
        }
    }
    assert!(n.fab().nor_busy(), "the flash window answers the die's status");
    base + off
}

/// `k` steps as the machine's sleeping loop takes them with the MCU gated: the MCU's items 6–16, item 16b for agent 1
/// while it runs, the device phase.
fn gated_steps(n: &mut UppNode, k: u64) {
    for _ in 0..k {
        let b = Time(now(n).0 + TPS);
        let _ = n.run_agent(AgentId(0), b);
        if n.agents()[1].gate().is_open() {
            let _ = n.run_agent(AgentId(1), b);
        }
        n.device_phase(b);
    }
}

/// A node whose MCU is gated (`CTSIMCUCCCR1 ← 0x10` clears CC1 bit 4, the clock) and whose DSP was released into
/// `code` in the boot window (a reset vector, then its loop), or with `None` into the handler in flash.
fn gated_mcu_running_dsp(bf: &BoardFacts, code: Option<&[u8]>) -> UppNode {
    let mut n = node(bf, &lle_options(), false);
    match code {
        Some(code) => {
            rings_ready(&mut n);
            for (k, b) in code.iter().enumerate() {
                n.fab_mut().write(By::Cpu(MCU_PC), 1, BOOT + k as u32, u32::from(*b));
            }
            // the banks' owners, then the start ([`release`]'s)
            n.fab_mut().write(By::Cpu(MCU_PC), 2, DSPMIF + 4, 0x50FC);
            n.fab_mut().write(By::Cpu(MCU_PC), 2, DSPMIF + 2, 0x0AA9);
        }
        None => start(&mut n),
    }
    n.fab_mut().write(By::Cpu(MCU_PC), 2, CTSI + 0x32, 0x0010);
    let t = now(&n);
    n.device_phase(t);
    assert!(n.agents()[0].gate().holds(GateReasons::CLOCK_CONTROL), "the MCU gated");
    assert!(n.agents()[1].gate().is_open(), "the DSP running");
    // take the lines so far, as the machine does after every call (a batch ends at a step that printed)
    let mut lines = Vec::new();
    n.take_diags(&mut lines);
    n
}

/// A DSP port write through the DSP's bus (its master, the RHEA dual view), the DSP itself held.
fn dsp_wr(n: &mut UppNode, port: u16, v: u16) {
    ngfxe_cpu_c55x::C55xBus::io_write(n.fab_mut(), port, v, ngfxe_emu_core::Origin::default()).unwrap();
}

/// A DSP port read as the DSP makes it.
fn dsp_rd(n: &mut UppNode, port: u16) -> u16 {
    ngfxe_cpu_c55x::C55xBus::io_read(n.fab_mut(), port, ngfxe_emu_core::Origin::default()).unwrap()
}

/// Steps until `f` holds (at most `max`): the step it first held at.
fn step_until(n: &mut UppNode, max: u64, f: impl Fn(&UppNode) -> bool) -> Option<u64> {
    for _ in 0..max {
        let _ = steps(n, 1);
        if f(n) {
            return Some(n.fab().ctx().now);
        }
    }
    None
}

/// The UIF block's MCU byte (the DSP reaches its port `p` at `o = 2p`).
const UIF: u32 = 0x0601_0400;

/// `CTSIDSPIMCR5` as a DSP port (MCU byte `0x06010064`): its write clears the DSP's mask bits of group 5.
const P_DSPIMCR5: u16 = 0x8032;

/// `HW_AudioInt` (`0x423`: CTSI group index 4, bit 5) pending in the CTSI.
fn audio_pending(n: &UppNode) -> bool {
    n.fab().devs().ctsi().pending_of(4) & 0x20 != 0
}

/// A DSP data word as the DSP reads it.
fn dsp_word(n: &mut UppNode, word: u32) -> u16 {
    ngfxe_cpu_c55x::C55xBus::read(n.fab_mut(), word, ngfxe_emu_core::Origin::default()).unwrap()
}

/// `UIFCSTR` as a DSP port (MCU byte `0x0601043E`, `o = 2p`).
const P_CSTR: u16 = 0x821F;

/// The poll tests' boot window: the reset vector to byte 4, then a spin.
fn poll_boot() -> Vec<u8> {
    let mut c = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut c, "0100101E 0LLLLLLL", &[(b'L', 0x7E)], None);
    c
}

/// Lays the later DSP generation's frame-sync wait in the internal RAM at program byte 0x10000 (fetched at no cost, as
/// the poll wait requires) and sends the core there: `BAND port(#821Fh), #4, TC1` and a `BCC` back while high, the
/// same while low, a port write, then back.
fn lay_poll(n: &mut UppNode) {
    const LOOP: u32 = 0x1_0000;
    let mut c = Vec::new();
    let band = "11110010 MMMMMMMM kkkkkkkk kkkkkkkk";
    let bcc = "0000010E xCCCCCCC LLLLLLLL";
    ins(&mut c, band, &[(b'M', PORT16), (b'k', 4)], Some(u32::from(P_CSTR)));
    ins(&mut c, bcc, &[(b'C', 0x64), (b'L', 0xF7)], None);
    ins(&mut c, band, &[(b'M', PORT16), (b'k', 4)], Some(u32::from(P_CSTR)));
    ins(&mut c, bcc, &[(b'C', 0x74), (b'L', 0xF7)], None);
    ins(
        &mut c,
        "11100110 MMMMMMMM KKKKKKKK",
        &[(b'M', PORT16), (b'K', 1)],
        Some(1),
    );
    let back = (c.len() + 2) as u32;
    ins(&mut c, "0100101E 0LLLLLLL", &[(b'L', 0x80 - back)], None);
    if c.len() % 2 == 1 {
        ins(&mut c, "0010000E", &[], None);
    }
    for (k, w) in c.chunks(2).enumerate() {
        let v = u16::from_be_bytes([w[0], w[1]]);
        let word = LOOP / 2 + k as u32;
        ngfxe_cpu_c55x::C55xBus::write(n.fab_mut(), word, v, ngfxe_emu_core::Origin::default()).unwrap();
    }
    n.lle_mut().unwrap().agent.core_mut().force_pc(LOOP);
}
