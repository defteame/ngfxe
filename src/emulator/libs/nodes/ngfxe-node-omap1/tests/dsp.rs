// SPDX-License-Identifier: MPL-2.0

//! The chip's DSP runs small programs beside the MPU: it starts where its boot mode says, its timer wakes it, the
//! mailboxes carry commands both ways, and an access its memory management unit has no entry for waits for the MPU. Its
//! extensions for image and video find the differences of a coder's motion search. An instruction whose effect its core
//! does not know ends the run, or is left out where the phone is to go on. Neither the cuts of a run nor a save change
//! what the two do.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::{ArmBus as _, Data};
use ngfxe_cpu_c55x::C55xBus as _;
use ngfxe_emu_core::build::Spawner;
use ngfxe_emu_core::line::{FarLine, Lines};
use ngfxe_emu_core::surface::Switch;
use ngfxe_emu_core::xlat::store::Key;
use ngfxe_emu_core::{LinkItem, Node as _, NodeRun, Origin, PhoneIo as _, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_ip_omap::omap1::{mcbsp, mcsi};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::{ar_indirect, dual_indirect};
use ngfxe_isa_c55x::table::Qual;
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::links::port;
use ngfxe_node_omap1::{Omap1Node, SDRAM_BASE};
use ngfxe_subsys_lead3::pipe;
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
const PORT: u32 = 0xFFFE_C900;
const MMU: u32 = 0xFFFE_D200;
const MAILBOX: u32 = 0xFFFC_F000;
/// The traffic controller's `ENDIANISM`.
const ENDIANISM: u32 = 0xFFFE_CC34;
/// The MPU's first interrupt handler: its requests, and the setting of source 10, the DSP's first mailbox.
const REQUESTS: u32 = 0xFFFE_CB00;
const SOURCE_10: u32 = REQUESTS + 0x44;
/// Its masks, a bit a source, and the clock manager, whose `ARM_IDLECT1` puts the MPU to sleep.
const MASKS: u32 = REQUESTS + 0x04;
const CLOCKS: u32 = 0xFFFE_CE00;

/// The DSP's program from its byte address `0x10000`, where boot mode 5 goes. As the phones' it leaves the mode of the
/// older family's core, which a reset sets and in which the core is interpreted.
const START: &[u8] = &[
    0x46, 0x52, // BCLR C54CM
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
/// The same with the answer 4,096 cycles later: an MPU that sleeps until then is asleep before it.
const ON_MAIL_LATE: &[u8] = &[
    0xA4, 0x51, 0xF8, 0x02, // MOV port(#0F802h), T0
    0x0C, 0x0F, 0xFF, // RPT #4095
    0x20, // NOP
    0x40, 0x14, // ADD #1, T0
    0xC4, 0x51, 0xF8, 0x06, // MOV T0, port(#0F806h)
    0x48, 0x05, // RETI
];
/// A program that counts at [`TICKS`] round three bytes that are an instruction of the Lead3's alone: revision 2's core
/// knows their length and not what they do.
const UNKNOWN: &[u8] = &[
    0xF7, 0x31, 0x00, 0x01, 0x00, 0x02, 0x00, // ADD #1, *(#000200h)
    0x16, 0x04, 0x01, // MOV #40h, MDP05
    0x46, 0x52, // BCLR C54CM
    0x06, 0xFF, 0xF1, // B to the start
];
/// A program that counts in the subsystem's RAM past its first 128 KiB, which a data page's pointers do not reach: at
/// three words by a pointer, at the last, at the first behind the core's registers, and at [`TICKS`].
const PAST_THE_PAGE: &[u8] = &[
    0x46, 0x52, // BCLR C54CM
    0xEC, 0x31, 0x9E, 0x01, 0x20, 0x00, // AMAR *(#012000h), XAR1
    0xF7, 0x23, 0x00, 0x01, // ADD #1, *AR1+
    0xF7, 0x23, 0x00, 0x01, // ADD #1, *AR1+
    0xF7, 0x23, 0x00, 0x01, // ADD #1, *AR1+
    0xF7, 0x31, 0x00, 0x01, 0x01, 0x3F, 0xFF, // ADD #1, *(#013FFFh)
    0xF7, 0x31, 0x00, 0x01, 0x01, 0x00, 0x60, // ADD #1, *(#010060h)
    0xF7, 0x31, 0x00, 0x01, 0x00, 0x02, 0x00, // ADD #1, *(#000200h)
    0x06, 0xFF, 0xD6, // B to the AMAR
];
/// Where the three bytes are, as the DSP has it.
const UNKNOWN_AT: u32 = 0x1_0007;
/// A program that reads a word of the boot ROM's, the first start value of the AMR coder's spectral pairs, into
/// [`TICKS`], sets MPNMC and reads it again.
const READS_ROM: &[u8] = &[
    0xA9, 0x31, 0x7F, 0xEF, 0xD4, // MOV *(#7FEFD4h), AR1
    0xC9, 0x31, 0x00, 0x02, 0x00, // MOV AR1, *(#000200h)
    0x46, 0x67, // BSET MPNMC
    0xA9, 0x31, 0x7F, 0xEF, 0xD4, // MOV *(#7FEFD4h), AR1
    0xC9, 0x31, 0x00, 0x02, 0x01, // MOV AR1, *(#000201h)
    0x4A, 0x7E, // B to itself
];
/// A program that reads the boot ROM's tables again and again, as the coders do, six words a round and one of them
/// twice, a pair at once among them, copies them from the word `0x201` on, takes the ROM out of its map and back, and
/// counts at [`TICKS`].
const COPIES_ROM: &[u8] = &[
    0x46, 0x52, // BCLR C54CM
    0xA9, 0x31, 0x7F, 0xEF, 0xD4, // MOV *(#7FEFD4h), AR1
    0xC9, 0x31, 0x00, 0x02, 0x01, // MOV AR1, *(#000201h)
    0xA9, 0x31, 0x7F, 0xF2, 0xBA, // MOV *(#7FF2BAh), AR1
    0xC9, 0x31, 0x00, 0x02, 0x02, // MOV AR1, *(#000202h)
    0xA9, 0x31, 0x7F, 0xF0, 0x81, // MOV *(#7FF081h), AR1
    0xC9, 0x31, 0x00, 0x02, 0x03, // MOV AR1, *(#000203h)
    0xED, 0x31, 0x08, 0x7F, 0xF2, 0xBA, // MOV dbl(*(#7FF2BAh)), AC0
    0xEB, 0x31, 0x08, 0x00, 0x02, 0x04, // MOV AC0, dbl(*(#000204h))
    0xA9, 0x31, 0x7F, 0xF3, 0xF1, // MOV *(#7FF3F1h), AR1
    0xC9, 0x31, 0x00, 0x02, 0x06, // MOV AR1, *(#000206h)
    0xA9, 0x31, 0x7F, 0xF5, 0x1E, // MOV *(#7FF51Eh), AR1
    0xC9, 0x31, 0x00, 0x02, 0x07, // MOV AR1, *(#000207h)
    0x46, 0x67, // BSET MPNMC
    0x46, 0x66, // BCLR MPNMC
    0xF7, 0x31, 0x00, 0x01, 0x00, 0x02, 0x00, // ADD #1, *(#000200h)
    0x06, 0xFF, 0xB4, // B to the first MOV
];
/// A program that reads a word of the boot ROM's that is not known.
const READS_A_GAP: &[u8] = &[
    0xA9, 0x31, 0x7F, 0xEF, 0xDE, // MOV *(#7FEFDEh), AR1
    0x4A, 0x7E, // B to itself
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
    copies_from(csdp, 0x1_2000, to, (4, 1), ccr)
}

/// The same from `from`, with `count` elements a frame and frames.
fn copies_from(csdp: u16, from: u32, to: u32, count: (u16, u16), ccr: u16) -> Vec<u8> {
    let mut code = vec![
        0x46, 0x52, // BCLR C54CM
        0xFB, 0x92, 0x01, 0x08, 0x98, // MOV #0108h, mmap(@IVPD)
        0xFB, 0x00, 0x02, 0x00, 0x98, // MOV #0200h, mmap(@IER0): the DMA's channel 1
    ];
    for (port, v) in [
        (0x0001, 1),
        (0x0C20, csdp),
        (0x0C22, 0x20),
        (0x0C24, from as u16),
        (0x0C25, (from >> 16) as u16),
        (0x0C26, to as u16),
        (0x0C27, (to >> 16) as u16),
        (0x0C28, count.0),
        (0x0C29, count.1),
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

/// The same that lays the channel's registers anew for each block, once the one before has interrupted.
fn copies_again(csdp: u16, to: u32) -> Vec<u8> {
    let mut code = copies(csdp, to, ONCE);
    let end = code.len() - 3; // in place of the branch back to IDLE
    code.truncate(end);
    code.extend([0x06, 0xFF, 0xBB]); // B to the first of the ten to a port
    code
}

/// A program whose DMA has a word for McBSP1's transmitter at each of its events, on channel 1, and which lays registers
/// of channel 0, which is off, without end.
fn paced() -> Vec<u8> {
    let mut code = vec![0x46, 0x52]; // BCLR C54CM
    let mut lay = |port: u16, v: u16| {
        let ([vh, vl], [ph, pl]) = (v.to_be_bytes(), port.to_be_bytes());
        code.extend([0xFB, 0x51, vh, vl, ph, pl]); // MOV #v, port(#port)
    };
    for (port, v) in [
        (0x0C20, 3 << 9 | 1),
        (0x0C22, 0),
        (0x0C24, 0x2000),
        (0x0C25, 1),
        (0x0C26, 0x1806), // `DXR1`, a byte's address
        (0x0C27, 1),
        (0x0C28, 4),
        (0x0C29, 1),
        (0x0C21, 0x1388), // the source post-incremented, block after block, by event 8
    ] {
        lay(port, v);
    }
    for v in 0..8 {
        lay(0x0C08, v);
    }
    code.extend([0x06, 0xFF, 0xCD]); // B to the first of the eight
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
    node_beside(Mpu::Polls, program, counted, mapped)
}

/// What the MPU does between two commands of the DSP's.
#[derive(Clone, Copy, Debug)]
enum Mpu {
    /// It asks for the next again and again.
    Polls,
    /// It sleeps until the next one's request, its clock stopped.
    Sleeps,
    /// The same by its coprocessor's wait.
    Waits,
    /// It asks a register of the mailboxes' again and again, some of its instructions apart, and answers nothing.
    Asks,
    /// It reads the SDRAM's word at `0x2000` again and again and keeps a sum of all it saw.
    Looks,
    /// The same, and it asks the mailboxes' register after each eighth look.
    LooksAndAsks,
    /// It counts in the SDRAM's halfword at `0x1020`, and with each second number in that at `0x80` too, a while later.
    Counts,
}

/// The same beside an MPU that waits as `mpu` says.
fn node_beside(mpu: Mpu, program: &[u8], counted: u8, mapped: bool) -> Omap1Node {
    let_go(support::node_of(start_beside(mpu, program, counted)), mapped)
}

/// What lies in its memories.
fn start_beside(mpu: Mpu, program: &[u8], counted: u8) -> Start {
    let sleeps = |how| {
        [
            0xE59F_0038, // LDR r0, =MAILBOX
            0xE59F_1038, // LDR r1, =RESULT
            0xE59F_4038, // LDR r4, =REQUESTS
            0xE59F_5038, // LDR r5, =CLOCKS
            0xE59F_6038, // LDR r6, =SETARM_IDLE
            0xE594_2000, // LDR r2, [r4]
            0xE312_0B01, // TST r2, #400h: the first of the DSP's mailboxes
            0x0A00_0005, // BEQ to the one that sleeps
            0xE1D0_30BC, // LDRH r3, [r0, #0x0C]
            0xE581_3000, // STR r3, [r1]
            0xE1C0_30B4, // STRH r3, [r0, #4]
            0xE3A0_7001, // MOV r7, #1
            0xE584_7018, // STR r7, [r4, #0x18]: the next interrupt may come
            0xEAFF_FFF6, // B to the LDR
            how,
            0xEAFF_FFF4, // B to the LDR
            MAILBOX,
            RESULT,
            REQUESTS,
            CLOCKS,
            0x0800,
        ]
    };
    let polls = [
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
    let asks = [
        0xE59F_0010, // LDR r0, =MAILBOX
        0xE1D0_31B8, // LDRH r3, [r0, #0x18]
        0xE3A0_101E, // MOV r1, #30
        0xE251_1001, // SUBS r1, r1, #1
        0x1AFF_FFFD, // BNE to the SUBS
        0xEAFF_FFFA, // B to the LDRH
        MAILBOX,
    ];
    let looks = [
        0xE59F_0018, // LDR r0, =SDRAM_BASE + 0x2000
        0xE3A0_5000, // MOV r5, #0
        0xEE11_1F10, // MRC p15, 0, r1, c1, c0, 0
        0xE381_1A01, // ORR r1, r1, #0x1000: the instructions' cache on
        0xEE01_1F10, // MCR p15, 0, r1, c1, c0, 0
        0xE1D0_20B0, // LDRH r2, [r0]
        0xE022_5DE5, // EOR r5, r2, r5, ROR #27
        0xEAFF_FFFC, // B to the LDRH
        SDRAM_BASE + 0x2000,
    ];
    let looks_and_asks = || {
        let mut code = looks[..5].to_vec();
        code[0] = 0xE59F_0058; // LDR r0, =SDRAM_BASE + 0x2000
        code.insert(1, 0xE59F_3058); // LDR r3, =MAILBOX
        for _ in 0..8 {
            code.extend(&looks[5..7]);
        }
        code.extend([
            0xE1D3_61B8, // LDRH r6, [r3, #0x18]
            0xEAFF_FFED, // B to the first LDRH
            SDRAM_BASE + 0x2000,
            MAILBOX,
        ]);
        code
    };
    let counts = [
        0xE59F_004C, // LDR r0, =SDRAM_BASE + 0x80
        0xE59F_304C, // LDR r3, =SDRAM_BASE + 0x1020
        0xE3A0_2000, // MOV r2, #0
        0xEE11_1F10, // MRC p15, 0, r1, c1, c0, 0
        0xE381_1A01, // ORR r1, r1, #0x1000: the instructions' cache on
        0xEE01_1F10, // MCR p15, 0, r1, c1, c0, 0
        0xE282_2001, // ADD r2, r2, #1
        0xE1C3_20B0, // STRH r2, [r3]
        0xE3A0_1014, // MOV r1, #20
        0xE251_1001, // SUBS r1, r1, #1
        0x1AFF_FFFD, // BNE to the SUBS
        0xE282_2001, // ADD r2, r2, #1
        0xE1C3_20B0, // STRH r2, [r3]
        0xE3A0_100F, // MOV r1, #15
        0xE251_1001, // SUBS r1, r1, #1
        0x1AFF_FFFD, // BNE to the SUBS
        0xE1C0_20B0, // STRH r2, [r0]
        0xE3A0_1F4B, // MOV r1, #300
        0xE251_1001, // SUBS r1, r1, #1
        0x1AFF_FFFD, // BNE to the SUBS
        0xEAFF_FFF0, // B to the first ADD
        SDRAM_BASE + 0x80,
        SDRAM_BASE + 0x1020,
    ];
    let (code, on_mail) = match mpu {
        Mpu::Polls => (bytes(&polls), ON_MAIL),
        Mpu::Asks => (bytes(&asks), ON_MAIL),
        Mpu::Looks => (bytes(&looks), ON_MAIL),
        Mpu::LooksAndAsks => (bytes(&looks_and_asks()), ON_MAIL),
        Mpu::Counts => (bytes(&counts), ON_MAIL),
        // STR r6, [r5, #4]
        Mpu::Sleeps => (bytes(&sleeps(0xE585_6004)), ON_MAIL_LATE),
        // MCR p15, 0, r0, c7, c0, 4
        Mpu::Waits => (bytes(&sleeps(0xEE07_0F90)), ON_MAIL_LATE),
    };
    Start {
        pieces: vec![
            (CODE, code),
            (RAM + 0x1_0000, program.into()),
            (RAM + 0x1_0400, ON_TIMER.into()),
            (RAM + 0x1_0480, on_mail.into()),
            (RAM + 0x1_0800 + 8 * 5, vector(5, 0x0480).into()),
            (RAM + 0x1_0800 + 8 * u32::from(counted), vector(counted, 0x0400).into()),
            (RAM + 0x1_2000, (1..=16).collect::<Vec<u8>>().into()),
        ],
        entry: CODE,
        regs: Vec::new(),
        at_reset: false,
    }
}

/// `n` with its DSP let out of reset.
fn let_go(mut n: Omap1Node, mapped: bool) -> Omap1Node {
    poke(&mut n, MMU + 0x08, 1);
    if mapped {
        map_sdram(&mut n);
    }
    poke(&mut n, MMU + 0x08, 3);
    poke(&mut n, BOOT, 5);
    poke(&mut n, RSTCT1, 6);
    poke(&mut n, SOURCE_10, 2);
    poke(&mut n, MASKS, !(1 << 10));
    settle(&mut n);
    n
}

/// `n` with the MPU's port giving halfwords their values, as the phones' software sets it: `BYTE_SWAP` off.
fn by_value(mut n: Omap1Node) -> Omap1Node {
    let at = Origin::default();
    let ctrl = n.fab_mut().read32(PORT, &at).value;
    let _ = n.fab_mut().write32(PORT, ctrl & !(3 << 16), &at);
    settle(&mut n);
    n
}

/// What the test wrote takes effect, as the node's next device phase has it.
fn settle(n: &mut Omap1Node) {
    let t = n.now().0 + 1;
    run(n, Time(t));
}

/// Runs `n` to `h`; what it sends goes nowhere.
fn run(n: &mut Omap1Node, h: Time) {
    while n.now() < h {
        let exit = n.run_to(h);
        n.take_sends(&mut Vec::new());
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

/// `n` as `sections` have it.
fn set_back(n: &mut Omap1Node, sections: &[(String, Vec<u8>)]) {
    for (i, (_, s)) in sections.iter().enumerate() {
        let mut r = Loader::new("a node's section", s);
        n.visit_section(i, &mut r);
        assert_eq!((r.remaining(), r.into_error()), (0, None));
    }
    n.loaded();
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

/// A frame of elements one behind the other goes in one go, frames of one element each go one by one: both leave the
/// same memory.
#[test]
fn a_frame_leaves_what_its_elements_do_one_by_one() {
    const COUNT: u16 = 24;
    // each end's port and address: the two RAMs; the SDRAM, over the ends of its pages; places that overlap, where an
    // element reads what one before it wrote; the RAM from one memory into the other
    let ways = [
        ((0, 0x1_2000), (1, 0x1000)),
        ((0, 0x1_2000), (2, 0x10_3FF0)),
        ((2, 0x10_3FE4), (0, 0x1_4000)),
        ((2, 0x10_3FF4), (2, 0x10_5FE8)),
        ((0, 0x1_2000), (0, 0x1_2004)),
        ((0, 0x1_2004), (0, 0x1_2000)),
        ((2, 0x10_3FF8), (2, 0x10_3FFC)),
        ((1, 0xFFA0), (0, 0x1_4000)),
    ];
    // what the traffic controller makes of the SDRAM's bytes
    for order in [0, 1, 3] {
        for kind in [1, 2] {
            for ((from_port, from), (to_port, to)) in ways {
                let csdp = to_port << 9 | from_port << 2 | kind;
                let [whole, single] = [(COUNT, 1), (1, COUNT)].map(|count| {
                    let mut n = node_with(&copies_from(csdp, from, to, count, ONCE), 9, true);
                    let _ = n.fab_mut().write32(ENDIANISM, order, &Origin::default());
                    for i in 0..0x40 {
                        for at in [RAM + 0xFF80, RAM + 0x1_2000, SDRAM_BASE + 0x3FC0] {
                            poke(&mut n, at + 2 * i, 0x0101 * i as u16 + (at >> 8) as u16);
                        }
                    }
                    run(&mut n, ms(1));
                    assert_eq!(n.fab().d.side.dma.n_elements, u64::from(COUNT));
                    assert_eq!(half(&n, TICKS).swap_bytes(), 1, "one block");
                    let memory = [(RAM, 0x1_0000), (RAM + 0x1_1000, 0x4000), (SDRAM_BASE + 0x2000, 0x5000)];
                    memory.map(|(at, len)| n.fab().peek(at, len).unwrap().to_vec())
                });
                assert!(whole == single, "order {order}, kind {kind}, {from:#x} to {to:#x}");
            }
        }
    }
}

/// A channel whose registers are laid again for each block goes on, block after block.
#[test]
fn the_dma_takes_block_after_block() {
    let mut n = node_with(&copies_again(2 << 9 | 1, 0x10_0040), 9, true);
    run(&mut n, ms(1));
    let blocks = half(&n, TICKS).swap_bytes();
    let dma = &n.fab().d.side.dma;
    assert!(blocks > 50, "{blocks} blocks in 1 ms");
    assert!(
        matches!(dma.n_blocks - u64::from(blocks), 0 | 1),
        "{} and {blocks}",
        dma.n_blocks
    );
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

/// A program that clears its cache, waits for a word of the MPU's in the SDRAM and only then calls the function at the byte
/// address `0x100080`, whose AR1 it stores at [`TICKS`]; once the word is 0 again it begins anew.
const WAITS_TO_CALL: &[u8] = &[
    0x46, 0x52, // BCLR C54CM
    0x46, 0xD7, // BSET CACLR
    0xA9, 0x31, 0x08, 0x00, 0x10, // MOV *(#080010h), AR1
    0x04, 0x09, 0xF8, // BCC to the MOV, AR1 == #0
    0x6C, 0x10, 0x00, 0x80, // CALL #100080h
    0xC9, 0x31, 0x00, 0x02, 0x00, // MOV AR1, *(#000200h)
    0xA9, 0x31, 0x08, 0x00, 0x10, // MOV *(#080010h), AR1
    0x04, 0x19, 0xF8, // BCC to the MOV, AR1 != #0
    0x06, 0xFF, 0xE2, // B to the BSET
];

/// The MPU writes a function while the DSP, its cache cleared, still waits for the word that it is there. The DSP gets to
/// the function after the write and runs what the MPU wrote, with its blocks as without: none of them takes the
/// function in when the wait begins. Ten functions one after another, each written over the one before.
#[test]
fn code_written_while_the_dsp_waits_for_it_runs_as_it_stands() {
    for on in [false, true] {
        let mut n = node_with(WAITS_TO_CALL, 8, true);
        n.set_dsp_xlat(on).unwrap();
        // MOV #1, AR1 and RET: with no conversion an instruction's 32 bits have the MPU's value
        poke(&mut n, SDRAM_BASE + 0x80, 0x4804);
        poke(&mut n, SDRAM_BASE + 0x82, 0x3C19);
        for k in 2..12 {
            // the wait's blocks are made, and run
            let t = n.now().0;
            run(&mut n, Time(t + ms(1).0));
            // MOV #k, AR1 in the last one's place, then the word
            poke(&mut n, SDRAM_BASE + 0x82, 0x3C09 | k << 4);
            poke(&mut n, COUNT, 1);
            run(&mut n, Time(t + 2 * ms(1).0));
            assert_eq!(half(&n, TICKS).swap_bytes(), k, "function {k}, blocks {on}");
            poke(&mut n, COUNT, 0);
        }
        assert!(!on || blocks_entered(&n) > 1_000, "{:?}", n.dsp_xlat_report());
    }
}

/// A function in the subsystem's RAM that the DSP has called often, its block made: the DSP's DMA lays another over it,
/// and the next call runs that.
#[test]
fn the_dsp_runs_the_code_its_dma_brought() {
    const FUNCTION: u32 = 0x0600;
    let mut code = [0x6C, 0x00, 0x06, 0x00].repeat(200); // CALL #000600h
    code.extend(copies(1 << 9 | 1, FUNCTION, ONCE));
    let end = code.len() - 3; // in place of the branch back to IDLE
    code.truncate(end);
    code.extend([
        0x6C, 0x00, 0x06, 0x00, // CALL #000600h
        0xC9, 0x31, 0x00, 0x02, 0x10, // MOV AR1, *(#000210h)
        0x4A, 0x7E, // B to itself
    ]);
    assert!(code.len() <= 0x400);
    for on in [false, true] {
        let mut n = node_with(&code, 9, true);
        n.set_dsp_xlat(on).unwrap();
        // MOV #k, AR1 and RET, their bytes in the DSP's order: the one that is there, the one the DMA reads
        for (at, k) in [(RAM + FUNCTION, 0x1900), (RAM + 0x1_2000, 0x2900)] {
            poke(&mut n, at, 0x003C | k);
            poke(&mut n, at + 2, 0x0448);
            // NOPs behind them: a byte of the DMA's test data would run beside the RET
            poke(&mut n, at + 4, 0x2020);
            poke(&mut n, at + 6, 0x2020);
        }
        run(&mut n, ms(2));
        assert_eq!(half(&n, TICKS).swap_bytes(), 1, "one block of the DMA's");
        assert_eq!(half(&n, RAM + 0x420).swap_bytes(), 2, "blocks {on}");
    }
}

/// The functions [`turns`] calls in the subsystem's RAM, each with its count's low half at the start of a page: the MPU
/// writes the first, the DSP itself the second and its DMA the third.
const FUNCTIONS: [u32; 3] = [0x16FE, 0x1AFE, 0x1EFE];
/// The word the DSP stores in the second, and where the DMA reads the third.
const STORED: u32 = 0x600;
const COPIED: u32 = 0x1_2000;
/// The functions' own sums, from the word 0x210 on; the fourth is that of the one in the SDRAM.
const ADDED: u32 = 0x420;

/// The function that adds `k` to the sum `i`, 12 bytes.
fn adds(k: u16, i: u8) -> Vec<u8> {
    let [h, l] = k.to_be_bytes();
    let mut code = vec![0xF7, 0x31, h, l, 0x00, 0x02, 0x10 + i]; // ADD #k, *(#000210h + i)
    code.extend([0x48, 0x04, 0x20, 0x20, 0x20]); // RET, and NOPs
    code
}

/// The node whose DSP turns through calls of the three functions in its RAM and of one in the SDRAM, `threads` or not to
/// make its blocks on.
fn turns(threads: bool) -> Omap1Node {
    let mut code = copies(1 << 9 | 1, FUNCTIONS[2], EVER);
    code.truncate(code.len() - 9); // in place of BCLR INTM and the IDLE
    let top = code.len();
    code.extend([
        0xA9, 0x31, 0x00, 0x03, 0x00, // MOV *(#000300h), AR1
        0xC9, 0x31, 0x00, 0x0D, 0x80, // MOV AR1, *(#000D80h)
    ]);
    for at in [FUNCTIONS[0], FUNCTIONS[1], FUNCTIONS[2], 0x10_0080] {
        for _ in 0..3 {
            let [_, a, b, c] = at.to_be_bytes();
            code.extend([0x6C, a, b, c]); // CALL
        }
    }
    code.extend([0xF7, 0x31, 0x00, 0x01, 0x00, 0x02, 0x00]); // ADD #1, *(#000200h)
    let back = (top as i32 - code.len() as i32 - 3) as i16;
    let [h, l] = back.to_be_bytes();
    code.extend([0x06, h, l]); // B to the top
    assert!(code.len() <= 0x400);
    // the SDRAM keeps an instruction's 32 bits as the MPU's word
    let far: Vec<u8> = adds(1, 3)
        .chunks_exact(4)
        .flat_map(|w| [w[3], w[2], w[1], w[0]])
        .collect();
    let mut pieces: Vec<(u32, Box<[u8]>)> = vec![
        (CODE, bytes(&[0xEAFF_FFFE])), // B to itself
        (RAM + 0x1_0000, code.into()),
        (RAM + COPIED, adds(1, 2).into()),
        (SDRAM_BASE + 0x80, far.into()),
        (RAM + STORED, [0, 1].into()),
    ];
    for (i, at) in FUNCTIONS.into_iter().enumerate() {
        pieces.push((RAM + at, adds(1, i as u8).into()));
    }
    let start = Start {
        pieces,
        entry: CODE,
        regs: Vec::new(),
        at_reset: false,
    };
    let mut n = if threads {
        support::node_with_threads(start)
    } else {
        support::node_of(start)
    };
    poke(&mut n, MMU + 0x08, 1);
    map_sdram(&mut n);
    poke(&mut n, MMU + 0x08, 3);
    poke(&mut n, BOOT, 5);
    poke(&mut n, RSTCT1, 6);
    settle(&mut n);
    n
}

/// Who writes the next `k` of [`turns`].
fn write(n: &mut Omap1Node, who: u64, k: u16) {
    match who {
        0 => poke(n, RAM + FUNCTIONS[0] + 2, k.swap_bytes()),
        1 => poke(n, RAM + STORED, k.swap_bytes()),
        2 => poke(n, RAM + COPIED + 2, k.swap_bytes()),
        3 => {
            poke(n, SDRAM_BASE + 0x80, k);
            // an entry written again: all the core holds goes
            map_sdram(n);
        }
        _ => {}
    }
}

/// The DSP's counts: the turns, and the four sums.
fn counts(n: &Omap1Node) -> [u16; 5] {
    core::array::from_fn(|i| {
        let at = if i == 0 {
            TICKS
        } else {
            RAM + ADDED + 2 * (i as u32 - 1)
        };
        half(n, at).swap_bytes()
    })
}

/// Code written again and again by the MPU, by the DSP, by its DMA and in the SDRAM, at any time beside the makings of its
/// blocks, here or on threads: the DSP does as with none, step by step, and also once it is set back to an earlier state.
#[test]
fn written_code_runs_as_it_stands_whoever_wrote_it() {
    const STEPS: u32 = 60;
    for threads in [false, true] {
        let (mut a, mut b) = (turns(false), turns(threads));
        b.set_dsp_xlat(true).unwrap();
        let mut r = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = |n: u64| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            (r >> 20) % n
        };
        let mut kept = Vec::new();
        for step in 0..STEPS {
            let (who, k) = (next(5), next(200) as u16);
            for n in [&mut a, &mut b] {
                write(n, who, k);
            }
            let t = Time(a.now().0 + ms(1).0 * (1 + next(40)) / 100);
            run(&mut a, t);
            run(&mut b, t);
            assert_eq!(
                counts(&a),
                counts(&b),
                "threads {threads}, step {step}, by {who}\n{}",
                b.dsp_xlat_report().unwrap()
            );
            if step == STEPS / 3 {
                kept = saved(&mut a);
            }
            if step == STEPS * 2 / 3 {
                set_back(&mut a, &kept);
                set_back(&mut b, &kept);
            }
        }
        same(&mut a, &mut b);
        let c = counts(&a);
        assert!(c.iter().all(|&c| c != 0), "{c:?}");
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

/// SPRU098's searches at a distance of 2, 4 and 8 pixels (`HWE_ME_2`, `_4`, `_8`): the steps before the block, those
/// after it, and the pixels their three candidates begin at. A step is its code (two hex digits) and how AR0, AR1 and
/// CDP move after it: `+` by one, `T` by T0, `.` not at all; `xN` repeats it.
const SEARCHES: [(&str, &str, [usize; 3]); 3] = [
    (
        "58+.+ 43+.+ 47+.+ 4F+.+x5 4F+++",
        "4E+++x8 4D.+. 49.+. 40...",
        [0, 2, 4],
    ),
    (
        "5A+.+ 43+.+x2 47+.+x2 4F+.+x3 4F+++",
        "4E+++x8 4D.+.x2 49.+.x2 40...",
        [0, 4, 8],
    ),
    (
        "5C+.+ 43+.+x4 47+.+x3 47+++",
        "4E+++x8 4D.+.x4 49.+.x4 40...",
        [0, 8, 16],
    ),
];
/// Their block, two lines, seven times.
const TWO_LINES: &str = "4E+++x6 4ET++ 4E+++ 4F+++x6 4F+T+ 4F+++";
/// The window's pixels a line, and its byte address, the reference's 16 by 16 and the result's in the subsystem's RAM.
const LINE: usize = 48;
const WINDOW: u32 = 0x1_4000;
const REFERENCE: u32 = 0x1_5000;
const SUMS: u32 = 0x1_6000;

/// A program that runs the search `before`, the block, `after`, stores AC0 and AC1 at [`SUMS`] and begins anew, or
/// (`once`) stays there.
fn searches(before: &str, after: &str, once: bool) -> Vec<u8> {
    const TO_A: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
    const TO_CDP: &str = "01111000 kkkkkkkk kkkkkkkk xxx0010x";
    const STORE: &str = "11101011 MMMMMMMM xxss10x0";
    let mut code = vec![0x46, 0x52]; // BCLR C54CM
    let mut ins = |bits, fields: &[(u8, u32)], quals: &[Qual]| {
        code.extend(encode_bits(bits, fields, false, None, quals).unwrap().bytes());
    };
    // AR1 a line below AR0; T0 a line on from its last word but one
    let line = LINE as u32 / 2;
    for (to, v) in [
        (8, WINDOW / 2),
        (9, WINDOW / 2 + line),
        (11, SUMS / 2),
        (4, line * 2 - 15),
    ] {
        ins(TO_A, &[(b'K', v), (b'D', to)], &[]);
    }
    ins(TO_CDP, &[(b'k', REFERENCE / 2)], &[]);
    let block = [TWO_LINES; 7].join(" ");
    for step in [before, &block, after].iter().flat_map(|s| s.split_whitespace()) {
        let (step, n) = step.split_once('x').map_or((step, 1), |(s, n)| (s, n.parse().unwrap()));
        let k = u32::from_str_radix(&step[..2], 16).unwrap();
        let by = |i: usize| match &step[i..=i] {
            "+" => 1,
            "T" => 3,
            _ => 0,
        };
        // the dual MAC whose head has the code's bit 4, its option bits the rest
        let bits = if k & 0x10 == 0 {
            "10000100 mmmmmmnn nnnn00cc uwddbbgr"
        } else {
            "10000101 mmmmmmnn nnnn01cc uwddbbgr"
        };
        let fields = [
            (b'm', dual_indirect(0, by(2))),
            (b'n', dual_indirect(1, by(3))),
            (b'c', by(4)),
            (b'b', 1),
            (b'u', k >> 3 & 1),
            (b'w', k >> 2 & 1),
            (b'g', k >> 1 & 1),
            (b'r', k & 1),
        ];
        for _ in 0..n {
            ins(bits, &fields, &[Qual::Copr]);
        }
    }
    ins(STORE, &[(b'M', ar_indirect(3, 1)), (b's', 0)], &[]);
    ins(STORE, &[(b'M', ar_indirect(3, 1)), (b's', 1)], &[]);
    if once {
        code.extend([0x4A, 0x7E]); // B to itself
    } else {
        let [h, l] = (-3 - code.len() as i16).to_be_bytes();
        code.extend([0x06, h, l]); // B to the start
    }
    code
}

#[test]
fn the_extensions_find_the_differences_of_a_motion_search() {
    let mut seed = 7u32;
    let mut pixels = |n: usize| -> Vec<u8> {
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        };
        (0..n).map(|_| next()).collect()
    };
    for (before, after, places) in SEARCHES {
        let (window, reference) = (pixels(LINE * 17), pixels(16 * 16));
        let mut n = node_with(&searches(before, after, true), 8, true);
        assert!(n.fab_mut().lay(RAM + WINDOW, &window) && n.fab_mut().lay(RAM + REFERENCE, &reference));
        run(&mut n, ms(1));
        let sums = n.fab().peek(RAM + SUMS, 8).unwrap();
        let word = |k: usize| u32::from(u16::from_be_bytes([sums[2 * k], sums[2 * k + 1]]));
        let want = places.map(|x| -> u32 {
            let line = |y: usize| window[LINE * y + x..].iter().zip(&reference[16 * y..16 * y + 16]);
            (0..16).flat_map(line).map(|(a, b)| u32::from(a.abs_diff(*b))).sum()
        });
        // AC0's low half, its high half and AC1's low half
        assert_eq!([word(1), word(0), word(3)], want, "{places:?}");
        let hwe = &n.fab().d.side.hwe;
        assert!(hwe.n_ops > 100 && hwe.n_nops == 0, "{} and {}", hwe.n_ops, hwe.n_nops);
    }
}

/// A coder's search made again and again leaves the same with its blocks as without them, the extensions' own registers
/// among it, and the blocks hold it: next to none of its operations is the interpreter's.
#[test]
fn the_extensions_run_in_the_blocks() {
    for (before, after, _) in SEARCHES {
        let start = || node_with(&searches(before, after, false), 8, true);
        let (mut plain, mut with) = (start(), start());
        with.set_dsp_xlat(true).unwrap();
        for t in [ms(1), Time(ms(5).0 + 777), ms(12)] {
            run(&mut plain, t);
            run(&mut with, t);
            same(&mut plain, &mut with);
        }
        let ops = with.fab().d.side.hwe.n_ops;
        let entries = blocks_entered(&with);
        assert!(
            ops > 50_000 && entries < ops / 20,
            "{entries} entries for {ops} operations"
        );
    }
}

/// How often `n`'s DSP went into a translated block.
fn blocks_entered(n: &Omap1Node) -> u64 {
    let report = n.dsp_xlat_report().unwrap();
    report.split_whitespace().nth(1).and_then(|n| n.parse().ok()).unwrap()
}

/// A node whose DSP meets what its core does not know ([`UNKNOWN`]), and whose phone is to go on.
fn leaving(mpu: Mpu) -> Omap1Node {
    let mut n = node_beside(mpu, UNKNOWN, 8, true);
    assert!(n.set_switch(Switch::DspLeavesOut(true)));
    n
}

/// Runs `n` until its DSP ends the run, within a millisecond, and gives the words.
fn ends(n: &mut Omap1Node) -> String {
    let exit = loop {
        match n.run_to(ms(1)) {
            RunExit::Yield => {}
            exit => break exit,
        }
    };
    assert_eq!(exit, RunExit::Stop);
    n.take_halt().unwrap()
}

/// The lines of `n`'s log with `part` in them.
fn log(n: &mut Omap1Node, part: &str) -> Vec<String> {
    let mut diags = Vec::new();
    n.take_diags(&mut diags);
    let lines = diags.iter().map(ToString::to_string);
    lines.filter(|l| l.contains(part)).collect()
}

#[test]
fn an_instruction_of_unknown_effect_ends_the_run() {
    let mut n = node_with(UNKNOWN, 8, true);
    let why = ends(&mut n);
    for part in [
        "the application processor's DSP: stop at 010007h",
        "not in the revision-2 model",
        ", bytes 16 04 01",
    ] {
        assert!(why.contains(part), "{why}");
    }
    assert_eq!(n.left_out(), Some(0));
}

#[test]
fn or_is_left_out_with_a_line_and_a_count() {
    let mut n = leaving(Mpu::Polls);
    run(&mut n, ms(1));
    let counted = u64::from(half(&n, TICKS).swap_bytes());
    let left = n.left_out().unwrap();
    assert!(counted > 100 && counted.abs_diff(left) <= 1, "{counted} and {left}");
    let side = &n.fab().d.side;
    assert_eq!(
        (side.s.left_first, side.left_named.as_slice()),
        (UNKNOWN_AT, [UNKNOWN_AT].as_slice())
    );
    // the program goes on by itself: no fault is told to the MPU, and no register has changed
    assert_eq!(n.fab().d.side.mmu.n_faults, 0);
    assert_eq!(n.fab().dsp.as_ref().unwrap().regs().mdp05, 0);
    let lines = log(&mut n, "dsp       leaves out");
    assert_eq!(lines.len(), 1, "{lines:?}");
    for part in ["stop at 010007h", ", bytes 16 04 01"] {
        assert!(lines[0].contains(part), "{lines:?}");
    }
}

/// A reserved bit a later core's manual gives a meaning (`ngfxe_cpu_c55x::Stop::Later`): which instruction it makes on
/// this core is not known, which is an effect not known like any other. The modem's switch for it is not this DSP's.
#[test]
fn a_later_core_s_form_ends_the_run_or_is_left_out() {
    let code: &[u8] = &[
        0x14, 0x91, 0xB1, // AMOV AR1, AR3 with one of its reserved bits
        0x4A, 0x7E, // B to itself
    ];
    let mut n = node_with(code, 8, true);
    assert!(!n.set_switch(Switch::DspReadsOn(true)));
    let why = ends(&mut n);
    assert!(
        why.contains("stop at 010000h") && why.contains("R2-LATER-FORMS"),
        "{why}"
    );
    let mut n = node_with(code, 8, true);
    assert!(n.set_switch(Switch::DspLeavesOut(true)));
    run(&mut n, ms(1));
    assert_eq!(n.left_out(), Some(1));
    let lines = log(&mut n, "dsp       leaves out");
    assert!(matches!(&lines[..], [l] if l.contains("R2-LATER-FORMS")), "{lines:?}");
}

#[test]
fn bytes_that_are_no_instruction_end_the_run_all_the_same() {
    let mut n = node_with(&[0x0B, 0x00], 8, true);
    assert!(n.set_switch(Switch::DspLeavesOut(true)));
    assert!(!n.sound_stopped());
    let why = ends(&mut n);
    assert!(why.contains("stop at 010000h") && why.contains("head 0Bh"), "{why}");
    assert_eq!((n.left_out(), n.sound_stopped()), (Some(0), true));
}

#[test]
fn a_saved_node_still_tells_what_was_left_out() {
    // the program leaves its one instruction out once and waits
    let once: &[u8] = &[
        0x16, 0x04, 0x01, // MOV #40h, MDP05
        0x4A, 0x7E, // B to itself
    ];
    let start = || {
        let mut n = node_with(once, 8, true);
        assert!(n.set_switch(Switch::DspLeavesOut(true)));
        n
    };
    let mut a = start();
    run(&mut a, ms(1));
    assert_eq!(a.left_out(), Some(1));
    let sections = saved(&mut a);
    // a node as built, whose DSP has left nothing out and may not
    let mut b = node_with(once, 8, true);
    assert_eq!(b.left_out(), Some(0));
    for (i, (_, s)) in sections.iter().enumerate() {
        let mut r = Loader::new("a node's section", s);
        b.visit_section(i, &mut r);
        assert_eq!((r.remaining(), r.into_error()), (0, None));
    }
    b.loaded();
    run(&mut b, ms(2));
    assert_eq!((b.left_out(), b.fab().d.side.s.left_first), (Some(1), 0x1_0000));
    // nor does a reset of the DSP take it away
    poke(&mut b, RSTCT1, 4);
    settle(&mut b);
    assert_eq!((b.left_out(), b.fab().d.side.s.left_first), (Some(1), 0x1_0000));
}

#[test]
fn the_boot_rom_answers_while_the_cores_bit_lets_it() {
    let mut n = node_with(READS_ROM, 8, true);
    poke(&mut n, TICKS + 2, 0x1234);
    run(&mut n, ms(1));
    assert_eq!(half(&n, TICKS).swap_bytes(), 30000, "lsp_init_data[0]");
    // with MPNMC set the address leaves the subsystem, where the memory management unit has no entry for it
    let side = &n.fab().d.side;
    assert!(side.mmu.held());
    assert_eq!((side.mmu.n_faults, side.s.rom_gaps), (1, 0));
    assert_eq!(half(&n, TICKS + 2), 0x1234, "the second read has not ended");
}

/// Blocks read the ROM's tables themselves: the same words and the same state as without them, and most rounds pass
/// without a way out of the blocks at each word.
#[test]
fn the_boot_roms_tables_are_read_in_the_blocks() {
    let start = || node_with(COPIES_ROM, 8, true);
    let (mut plain, mut with) = (start(), start());
    with.set_dsp_xlat(true).unwrap();
    for t in [ms(1), Time(ms(4).0 + 777), ms(9)] {
        run(&mut plain, t);
        run(&mut with, t);
        same(&mut plain, &mut with);
    }
    let words: Vec<u16> = (0..8).map(|k| half(&with, TICKS + 2 * k).swap_bytes()).collect();
    assert_eq!(words[1..], [30000, 32728, 4, 32728, 11904, 32729, 206]);
    assert_eq!(with.fab().d.side.s.rom_gaps, 0);
    let (rounds, entries) = (u64::from(words[0]), blocks_entered(&with));
    assert!(
        rounds > 1_000 && entries < 5 * rounds,
        "{entries} entries for {rounds} rounds\n{}",
        with.dsp_xlat_report().unwrap()
    );
}

#[test]
fn a_word_of_the_boot_rom_that_is_not_known_is_no_value() {
    let mut n = node_with(READS_A_GAP, 8, true);
    let why = ends(&mut n);
    assert!(
        why.contains("the application processor's DSP: stop at 010000h"),
        "{why}"
    );
    assert_eq!(n.fab().d.side.s.rom_gaps, 1);
    assert_eq!(log(&mut n, "boot ROM at word 0x7FEFDE, which is not known").len(), 1);
}

/// Many bytes of the program fetched together are what each is by itself, up to the first that has none: over the end
/// of the subsystem's RAM, of a page, of a page in parts, of the last entry and at the boot ROM, in every byte order.
#[test]
fn a_fetch_of_many_bytes_is_that_of_each() {
    let mut n = node(true);
    for at in (0..0x3000).step_by(2) {
        poke(&mut n, SDRAM_BASE + at, (at as u16).wrapping_mul(0x9E37));
    }
    for at in (0x2_7F00..0x2_8000).step_by(2) {
        poke(&mut n, RAM + at, (at as u16).wrapping_mul(0x9E37));
    }
    // entry 1: the DSP's KiB at 0x200400 is the SDRAM's sixth
    for (off, v) in [
        (0x24, 1 << 4),
        (0x2C, 0),
        (0x30, 0x801B),
        (0x34, (SDRAM_BASE >> 16) as u16),
        (0x38, 0x1700),
        (0x28, 1),
    ] {
        poke(&mut n, MMU + off, v);
    }
    let mut ends = [0; 3];
    for (k, order) in [0, 1, 3].into_iter().enumerate() {
        poke(&mut n, ENDIANISM, order);
        settle(&mut n);
        let f = n.fab_mut();
        for first in [
            0x2_7FC0, 0x10_0000, 0x10_0FC0, 0x1F_FFC0, 0x20_03C0, 0x20_0400, 0x20_07C0, 0xFF_7FC0, 0,
        ] {
            for at in first..first + 0x48 {
                let mut each = Vec::new();
                for i in 0..64 {
                    let mut one = [0];
                    if f.fetch(at + i, &mut one) == 0 {
                        break;
                    }
                    each.push(one[0]);
                }
                let mut all = [0; 64];
                let got = f.fetch(at, &mut all);
                assert_eq!(all[..got], each, "{at:06X}h in order {order}");
                ends[k] += usize::from(got < 64);
            }
        }
    }
    // 72 by the ROM, 64 before the page in parts, 71 at each of three ends
    assert_eq!(ends, [72 + 64 + 3 * 71; 3], "how many were cut short");
}

/// The program with the timer and the mailbox, the one whose DMA copies to the SDRAM without end, the one that lays the
/// DMA's registers for each block, a motion search, the one that counts past the first page, and the one that leaves an
/// instruction out.
const STARTS: [fn(Mpu) -> Omap1Node; 6] = [
    |mpu| node_beside(mpu, START, 8, true),
    |mpu| node_beside(mpu, &copies(2 << 9 | 1, 0x10_0040, EVER), 9, true),
    |mpu| node_beside(mpu, &copies_again(2 << 9 | 1, 0x10_0040), 9, true),
    |mpu| node_beside(mpu, &searches(SEARCHES[0].0, SEARCHES[0].1, true), 8, true),
    |mpu| node_beside(mpu, PAST_THE_PAGE, 8, true),
    leaving,
];

/// Each of them beside an MPU that polls and beside one that sleeps or waits, whose port exchanges bytes and does not.
fn starts() -> impl Iterator<Item = impl Fn() -> Omap1Node> {
    let ways = [
        (Mpu::Polls, false),
        (Mpu::Sleeps, false),
        (Mpu::Polls, true),
        (Mpu::Waits, true),
    ];
    let each = move |start: fn(Mpu) -> Omap1Node| {
        ways.map(|(mpu, values)| {
            move || {
                let n = start(mpu);
                if values { by_value(n) } else { n }
            }
        })
    };
    STARTS.into_iter().flat_map(each)
}

/// The words of the DSP's at the memory's bytes 1, 2, 3 and on, as the MPU's port gives and takes them.
#[test]
fn the_port_exchanges_a_halfword_s_bytes_or_not() {
    const AT: u32 = RAM + 0x1_2000;
    let o = Origin::default();
    let reads = |n: &mut Omap1Node| {
        let f = n.fab_mut();
        [
            f.read8(AT, &o).value,
            f.read8(AT + 1, &o).value,
            f.read16(AT + 2, &o).value,
            f.read32(AT + 4, &o).value,
        ]
    };
    let mut n = node(true);
    assert_eq!(reads(&mut n), [1, 2, 0x0403, 0x0807_0605]);
    let mut n = by_value(n);
    assert_eq!(reads(&mut n), [2, 1, 0x0304, 0x0708_0506]);
    let f = n.fab_mut();
    let _ = f.write16(AT, 0x1234, &o);
    let _ = f.write8(AT + 2, 0x5A, &o);
    let _ = f.write32(AT + 4, 0x5678_9ABC, &o);
    let words = [0x12, 0x34, 0x03, 0x5A, 0x9A, 0xBC, 0x56, 0x78];
    assert_eq!(n.fab().peek(AT, 8), Some(&words[..]));
}

#[test]
fn a_sleeping_mpu_answers_the_dsp() {
    for mpu in [Mpu::Sleeps, Mpu::Waits] {
        let mut n = node_beside(mpu, START, 8, true);
        run(&mut n, ms(5));
        let (first, slept) = (half(&n, RESULT), n.waited_us());
        assert!(first > 10, "{mpu:?}: {first} commands in 5 ms");
        assert!(
            slept.is_some_and(|us| us > 1_000),
            "{mpu:?}: {slept:?} us asleep of 5,000"
        );
    }
}

#[test]
fn the_cuts_of_a_run_do_not_change_the_two() {
    for start in starts() {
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

/// A phase that looks at few of the chip's blocks, or brings the DSP to an access and no more, leaves what a whole one
/// at each access does.
#[test]
fn near_phases_leave_what_whole_ones_do() {
    for start in starts() {
        let (mut near, mut whole) = (start(), start());
        whole.fab_mut().quiet = false;
        let mut t = near.now().0;
        for k in 0..40 {
            t += 1 + (k * 7_919_011) % (ms(3).0 / 20);
            run(&mut near, Time(t));
            run(&mut whole, Time(t));
            same(&mut near, &mut whole);
        }
    }
}

/// An event of the DMA's that came between two runs is served at the DSP's next access to a port, one to a register of a
/// channel that is off too: not later where such an access ends no run.
#[test]
fn an_event_between_two_runs_is_served_as_soon() {
    let sender = mcbsp::DSP_BASES[0] + mcbsp::SPCR2;
    for mpu in [Mpu::Polls, Mpu::Sleeps, Mpu::Waits] {
        let start = || node_beside(mpu, &paced(), 9, true);
        let (mut near, mut whole) = (start(), start());
        whole.fab_mut().quiet = false;
        let mut t = near.now().0 + ms(1).0;
        for k in 0..16 {
            t += ms(1).0 / 500 + (k * 7_919) % 10_007;
            for n in [&mut near, &mut whole] {
                run(n, Time(t));
                // out of its reset the transmitter wants a word
                poke(n, sender, 0);
                poke(n, sender, mcbsp::RST | 3 << 4);
            }
            let t = Time(t + ms(1).0 / 500);
            run(&mut near, t);
            run(&mut whole, t);
            same(&mut near, &mut whole);
        }
        assert_eq!(near.fab().d.side.dma.n_elements, 16, "{mpu:?}");
    }
}

/// The words of [`PAST_THE_PAGE`] are the RAM's, for the interpreter and for the translated blocks, which reach them
/// themselves.
#[test]
fn the_ram_past_the_first_page_is_reached() {
    for on in [false, true] {
        let mut n = node_beside(Mpu::Sleeps, PAST_THE_PAGE, 8, true);
        n.set_dsp_xlat(on).unwrap();
        run(&mut n, ms(3));
        let word = |at: u32| {
            let b = n.fab().peek(RAM + 2 * at, 2).unwrap();
            u16::from_be_bytes([b[0], b[1]])
        };
        let ticks = word(0x200);
        assert!(ticks > 1_000, "{ticks} rounds in 3 ms");
        for at in [0x1_2000, 0x1_2001, 0x1_2002, 0x1_3FFF, 0x1_0060] {
            assert!(
                matches!(word(at) - ticks, 0 | 1),
                "{at:#x}: {} after {ticks} rounds",
                word(at)
            );
        }
    }
}

#[test]
fn the_dsp_s_translator_changes_nothing() {
    let mut ran = Vec::new();
    for start in starts() {
        let (mut plain, mut with) = (start(), start());
        with.set_dsp_xlat(true).unwrap();
        // long enough for the program that sleeps most to meet an address as often as a block needs
        for t in [ms(1), ms(6)] {
            run(&mut plain, t);
            run(&mut with, t);
            same(&mut plain, &mut with);
        }
        let report = with.dsp_xlat_report().unwrap();
        let entries = report.split_whitespace().nth(1).and_then(|n| n.parse().ok());
        ran.push(entries.unwrap_or(0u64));
    }
    assert!(ran.iter().all(|n| *n > 0), "blocks entered by program: {ran:?}");
}

/// The DSP's translator with its blocks goes to another machine, and their records to a store, whether the switch is set
/// before or after; the machines go on as one that has neither.
#[test]
fn the_dsp_s_translator_goes_to_another_machine() {
    let key = Key::new("a build", "a firmware");
    let start = || node_beside(Mpu::Sleeps, START, 8, true);
    let (mut from, mut plain, mut carried, mut taken) = (start(), start(), start(), start());
    from.set_xlat_recording(true);
    from.set_dsp_xlat(true).unwrap();
    run(&mut from, ms(2));
    let store = from.xlat_store(&key).unwrap();
    let caches = from.take_xlat_caches().unwrap();
    assert!(from.dsp_xlat_report().is_none() && from.take_xlat_caches().is_none());
    carried.put_xlat_caches(caches).unwrap();
    carried.set_dsp_xlat(true).unwrap();
    taken.set_dsp_xlat(true).unwrap();
    taken.put_xlat_store(&store, &key).unwrap();
    let mut read = start();
    read.put_xlat_store(&store, &key).unwrap();
    read.set_dsp_xlat(true).unwrap();
    run(&mut plain, ms(3));
    for n in [&mut carried, &mut taken, &mut read] {
        run(n, ms(3));
        same(&mut plain, n);
        assert!(n.dsp_xlat_report().is_some());
    }
    taken.put_xlat_caches(carried.take_xlat_caches().unwrap()).unwrap();
    run(&mut plain, ms(4));
    run(&mut taken, ms(4));
    same(&mut plain, &mut taken);
}

/// A node saved while the DSP's RAM lay as the MPU's port gave it: the DSP's section has version 1, and where the port
/// gives halfwords their values the RAM's bytes are exchanged in each. It goes on as the one it was.
#[test]
fn a_node_of_the_first_version_has_its_memory_put_in_order() {
    for given in [false, true] {
        let start = || {
            let n = node_beside(Mpu::Sleeps, PAST_THE_PAGE, 8, true);
            if given { by_value(n) } else { n }
        };
        let (mut a, mut b) = (start(), start());
        run(&mut a, Time(ms(2).0 + 777));
        assert_eq!(a.fab().d.side.s.swapped, !given);
        let ram = a.fab().peek(RAM, 160 << 10).unwrap().to_vec();
        let mut as_given = ram.clone();
        if given {
            as_given.as_chunks_mut::<2>().0.iter_mut().for_each(|w| w.reverse());
        }
        let mut found = 0;
        for (i, (name, mut s)) in saved(&mut a).into_iter().enumerate() {
            if let Some(at) = s.windows(ram.len()).position(|w| w == ram) {
                s[at..at + ram.len()].copy_from_slice(&as_given);
                found += 1;
            }
            let mut r = Loader::new("a node's section", &s);
            if name == "dsp" {
                r = r.of_version(1);
                found += 1;
            }
            b.visit_section(i, &mut r);
            assert_eq!((r.remaining(), r.into_error()), (0, None));
        }
        assert_eq!(found, 2, "the RAM and the DSP's section");
        b.loaded();
        for t in [ms(3), ms(5)] {
            run(&mut a, t);
            run(&mut b, t);
            same(&mut a, &mut b);
        }
    }
}

#[test]
fn a_saved_node_goes_on_with_its_dsp() {
    for start in starts() {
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

/// What the switch for the DSP's second fabric is told besides: how far it goes ahead, in microseconds, and which of
/// its times it is set back or brought home for no reason. Here it runs by turns with the machine.
const BY_TURNS: [&str; 8] = [
    "turns",
    "turns lead.1",
    "turns lead.137",
    "turns lead.20000",
    "turns back.7",
    "turns home.7",
    "turns random.7",
    "turns lead.90 random.8",
];
/// ... and here at a line's far end ([`lines`]).
const ON_A_LINE: [&str; 8] = [
    "line:16384 made after.0 tries.0",
    "line:16384 made after.0 tries.300",
    "line:16384 made pays lead.1",
    "line:7 made pays lead.137",
    "line:40 made pays back.3",
    "line:16384 made pays home.7",
    "line:300 made pays random.7",
    "line:16384 made pays lead.90 random.8",
];
/// ... and there on a processor core that isn't always free.
const NOW_AND_THEN: [&str; 5] = [
    "goes:30 made after.0 tries.0",
    "goes:2000 made after.0 tries.500",
    "goes:900 made pays lead.200",
    "goes:5000 made pays random.9",
    "shared:3 made after.0 tries.0",
];

/// A line as `way` has it: with room for so many items, to a processor core that goes after so many calls, or to one
/// that others take at every so many questions for it.
#[expect(clippy::disallowed_methods, reason = "the host's cores are the test's threads")]
fn lines(way: &str) -> Option<Lines> {
    let (kind, n) = way.split_once(':')?;
    let (kind, n) = (kind.to_string(), n.parse().unwrap());
    Some(Lines::new(move || {
        let core = Spawner::new(|job| {
            std::thread::spawn(job);
        });
        let serve = |l: &mut dyn FarLine| {
            let mut order = Vec::new();
            l.order(&mut order);
            ngfxe_node_omap1::serve(l, &order, None)
        };
        Some(match kind.as_str() {
            "line" => pipe::line_that_looks(&core, n, serve),
            "goes" => pipe::line_that_goes(&core, 1 << 14, n as u32, serve),
            _ => pipe::shared(pipe::line(&core, 1 << 14, serve), n as u32),
        })
    }))
}

/// The node `start` builds with its DSP on a second fabric that is told `words`.
fn ahead(start: impl Fn() -> Omap1Node, words: &str) -> Omap1Node {
    let line = words.split_whitespace().next().and_then(lines);
    let words = words.split_whitespace().skip(usize::from(line.is_some()));
    let mut n = start();
    n.lend_line(line);
    assert!(n.set_speed("app-two-cores", true));
    for word in words {
        assert!(n.set_speed(&format!("app-two-cores.{word}"), true), "{word}");
    }
    n
}

/// Where the node of `start` with its DSP on a second fabric, told each of `ways` ([`BY_TURNS`]), leaves another state than
/// one with it beside the machine, its code translated or not (`on`).
fn apart(start: impl Fn() -> Omap1Node, ways: &[&str], on: bool) -> Vec<String> {
    let times = [Time(ms(1).0 + 4_321), Time(ms(2).0 + 55), ms(4)];
    let (mut wrong, mut plain) = (Vec::new(), start());
    plain.set_dsp_xlat(on).unwrap();
    let whole = times.map(|t| {
        run(&mut plain, t);
        saved(&mut plain)
    });
    for words in ways {
        let mut n = ahead(&start, words);
        n.set_dsp_xlat(on).unwrap();
        for (t, whole) in times.iter().zip(&whole) {
            run(&mut n, *t);
            let both = whole.iter().zip(saved(&mut n));
            let names: Vec<_> = both.filter(|(a, b)| **a != *b).map(|(a, _)| &a.0).collect();
            // where it goes out only when that pays, a busy host may keep it at home
            let goes = words.contains("turns") || words.contains("pays");
            let never = goes && *t == ms(4) && n.two_cores_stats().unwrap().outs == 0;
            if never || !names.is_empty() {
                let lines = n.two_cores_lines();
                wrong.push(format!("\"{words}\", translated {on}, {}: {names:?} {lines:?}", t.0));
                break;
            }
        }
    }
    wrong
}

/// Every program with its DSP ahead of the machine on a second fabric, told each of `ways`, leaves what one with it
/// beside the machine does, for the interpreter and for the translated blocks.
fn nothing_changes(ways: &[&str]) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let one = || {
        let mut wrong = Vec::new();
        loop {
            let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some(start) = starts().nth(n / 2) else {
                break wrong;
            };
            let these = apart(start, ways, !n.is_multiple_of(2));
            wrong.extend(these.into_iter().map(|w| format!("program {}, {w}", n / 2)));
        }
    };
    let wrong: Vec<String> = std::thread::scope(|s| {
        let all = [s.spawn(one), s.spawn(one), s.spawn(one), s.spawn(one)];
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_dsp_on_a_second_fabric_by_turns_changes_nothing() {
    nothing_changes(&BY_TURNS);
}

#[test]
fn a_dsp_on_a_second_fabric_over_a_line_changes_nothing() {
    nothing_changes(&ON_A_LINE);
}

#[test]
fn a_dsp_on_a_second_fabric_now_and_then_changes_nothing() {
    nothing_changes(&NOW_AND_THEN);
}

/// The same for a DSP whose DMA feeds a serial port word after word, set back again and again: what the DMA moved since
/// is moved once and counted once.
fn set_back_beside_its_dma(mpu: Mpu) {
    const SET_BACK: [&str; 5] = [
        "turns back.11",
        "turns random.7",
        "line:16384 made pays home.7",
        "line:300 made pays random.7",
        "goes:5000 made pays lead.90 random.8",
    ];
    let port = |of: u32| mcbsp::DSP_BASES[0] + of;
    let start = || {
        let mut n = node_beside(mpu, &paced(), 9, true);
        // the channel is on before the port's first event
        run(&mut n, Time(ms(1).0 / 2));
        // the port's clock, `DSP_IDLECT2`'s `EN_XORPCK`
        poke(&mut n, 0xE100_8008, 1 << 1);
        settle(&mut n);
        for (of, v) in [
            (mcbsp::SRGR1, 1),
            (mcbsp::PCR, mcbsp::CLKXM | mcbsp::FSXM),
            (mcbsp::SPCR2, mcbsp::GRST),
            (mcbsp::SPCR2, mcbsp::GRST | mcbsp::RST | 3 << 4),
        ] {
            poke(&mut n, port(of), v);
        }
        n
    };
    let mut plain = start();
    run(&mut plain, ms(4));
    let moved = plain.fab().d.side.dma.n_elements;
    assert!(moved > 250, "{mpu:?}: {moved} words in 4 ms");
    let both = std::thread::scope(|s| {
        let all = [false, true].map(|on| s.spawn(move || apart(start, &SET_BACK, on)));
        all.map(|t| t.join().unwrap())
    });
    let wrong = both.concat();
    assert!(wrong.is_empty(), "{mpu:?}, {}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_second_fabric_set_back_beside_its_dma_changes_nothing_to_an_mpu_that_polls() {
    set_back_beside_its_dma(Mpu::Polls);
}

#[test]
fn a_second_fabric_set_back_beside_its_dma_changes_nothing_to_an_mpu_that_sleeps() {
    set_back_beside_its_dma(Mpu::Sleeps);
}

/// The frames of [`one_after_another`].
const FRAMES: u16 = 128;

/// A program that has its DMA move `count` elements a frame and frames from `from` in its RAM to the SDRAM's `0x2000`, by
/// `csdp` and `ccr`, and sleeps, woken at the end of each frame.
fn moves(csdp: u16, from: u32, count: (u16, u16), ccr: u16) -> Vec<u8> {
    let mut program = copies_from(csdp, from, 0x10_2000, count, ccr);
    // `DMA_CICR`: at a frame's end, not at the block's
    let on = [0xFB, 0x51, 0x00, 0x20, 0x0C, 0x22];
    let on = program.windows(6).position(|w| w == on).unwrap();
    program[on + 3] = 0x08;
    program
}

/// A node whose DSP starts at `at` and has its DMA fill the SDRAM from `0x2000` on, a frame of one element each three
/// quarters of a microsecond; it sleeps, and lays a register of a channel that is off at each frame's interrupt.
fn one_after_another(at: u64) -> Omap1Node {
    let mut program = moves(2 << 9 | 1, 0x1_2000, (1, FRAMES), 0x4080);
    program.truncate(program.len() - 3); // in place of the branch back to IDLE
    program.extend([
        0xFB, 0x51, 0x00, 0x05, 0x0C, 0x08, // MOV #5, port(#0C08h)
        0x06, 0xFF, 0xF3, // B to IDLE
    ]);
    let mut n = support::node_of(start_beside(Mpu::Sleeps, &program, 9));
    run(&mut n, Time(at + 1));
    let_go(n, true)
}

/// With the DSP of [`one_after_another`], from each of `starts`, on a second fabric that is told `words` and set back at
/// every so many of its groups (`backs`), each frame is there and the state is the one without it.
fn no_frame_is_lost(starts: &[u64], words: &str, backs: std::ops::RangeInclusive<u32>) {
    const END: Time = Time(400_000);
    let there = |n: &Omap1Node, k: u32| half(n, SDRAM_BASE + 0x2000 + 2 * k) != 0;
    let mut wrong = Vec::new();
    for &at in starts {
        let mut plain = one_after_another(at);
        run(&mut plain, END);
        let all = u32::from(FRAMES);
        assert!((0..all).all(|k| there(&plain, k)), "the frames without it");
        let whole = saved(&mut plain);
        for every in backs.clone() {
            let mut n = ahead(|| one_after_another(at), &format!("turns {words} back.{every}"));
            run(&mut n, END);
            assert!(n.two_cores_stats().unwrap().outs > 0, "it was out");
            let lost: Vec<u32> = (0..all).filter(|k| !there(&n, *k)).collect();
            if !lost.is_empty() || saved(&mut n) != whole {
                wrong.push(format!(
                    "from {at}, \"{words} back.{every}\": without the frames {lost:?}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_dma_beside_a_core_that_sleeps_loses_nothing_to_a_second_fabric_far_ahead() {
    no_frame_is_lost(&[4440, 4485, 4530], "", 1..=3);
}

#[test]
fn a_dma_beside_a_core_that_sleeps_loses_nothing_to_a_second_fabric_a_microsecond_ahead() {
    no_frame_is_lost(&[2535, 3705], "lead.1", 1..=4);
}

/// Here frames are due while the bundle runs that puts the core to sleep: they move when it ends.
#[test]
fn a_dma_beside_a_core_that_goes_to_sleep_loses_nothing_to_a_second_fabric() {
    no_frame_is_lost(&[2604, 4145], "lead.1", 1..=4);
    no_frame_is_lost(&[2604, 4145], "", 1..=4);
}

/// The core wakes for each frame, reaches the subsystem's RAM alone and goes to wait again, in one microsecond or over
/// the end of one. With one core the MPU finds what the DMA moves meanwhile at that microsecond's end, or at once where
/// the core waited before it: an MPU that reads the word again and again sees the same with two.
#[test]
fn a_word_of_the_dma_comes_with_a_second_fabric_when_it_comes_without() {
    const END: Time = Time(950_000);
    let mut wrong = Vec::new();
    for (count, at) in [(1, 500), (2, 250), (3, 166), (5, 100)]
        .into_iter()
        .flat_map(|count| [4_440, 5_233, 6_111].map(|at| (count, at)))
    {
        let start = || {
            // one word after another at one place
            let mut start = start_beside(Mpu::Looks, &moves(2 << 9 | 1, 0x1_2000, count, 0x1080), 9);
            let words = (1..=512u16).flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
            start.pieces.push((RAM + 0x1_2000, words.into()));
            let mut n = support::node_of(start);
            run(&mut n, Time(at));
            let_go(n, true)
        };
        for on in [false, true] {
            let mut plain = start();
            plain.set_dsp_xlat(on).unwrap();
            run(&mut plain, END);
            assert_ne!(half(&plain, SDRAM_BASE + 0x2000), 0, "{count:?}: the last word");
            let whole = saved(&mut plain);
            for words in [
                "turns",
                "turns lead.1",
                "turns lead.10 back.3",
                "turns lead.10 random.7",
                "line:16384 made after.0 tries.0",
            ] {
                let mut n = ahead(start, words);
                n.set_dsp_xlat(on).unwrap();
                run(&mut n, END);
                if saved(&mut n) != whole {
                    wrong.push(format!("{count:?} from {at}, \"{words}\", translated {on}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Two channels of the DMA lay one word of the SDRAM, channel 1 by itself and channel 3 at each event of a serial port,
/// also at one time: an MPU that reads the word again and again sees with two cores, told each of `ways`, the one that came
/// last with one. `asks`: it has the DSP brought to its time between two looks.
fn two_words_keep_their_order(asks: bool, cases: &[((u16, u16), u64)], ways: &[&str]) {
    const END: Time = Time(1_400_000);
    let port = |of: u32| mcbsp::DSP_BASES[0] + of;
    let mut wrong = Vec::new();
    for &(count, at) in cases {
        let start = || {
            // channel 2: a word for McBSP1 at each of its events, block after block
            let mut program = Vec::new();
            for (port, v) in [
                (0x0C40, 3 << 9 | 1),
                (0x0C42, 0),
                (0x0C44, 0x2000),
                (0x0C45, 1),
                (0x0C46, 0x1806),
                (0x0C47, 1),
                (0x0C48, 4),
                (0x0C49, 1),
                (0x0C41, 0x1388u16),
                (0x0C60, 2 << 9 | 1),
                (0x0C62, 0),
                (0x0C64, 0x2800),
                (0x0C65, 1),
                (0x0C66, 0x2000),
                (0x0C67, 0x0010),
                (0x0C68, 500),
                (0x0C69, 1),
                (0x0C61, 0x1388),
            ] {
                let ([vh, vl], [ph, pl]) = (v.to_be_bytes(), u16::to_be_bytes(port));
                program.extend([0xFB, 0x51, vh, vl, ph, pl]); // MOV #v, port(#port)
            }
            program.extend(moves(2 << 9 | 1, 0x1_2000, count, 0x1080));
            let mpu = if asks { Mpu::LooksAndAsks } else { Mpu::Looks };
            let mut start = start_beside(mpu, &program, 9);
            let words = (1..=2048u16).flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
            start.pieces.push((RAM + 0x1_2000, words.into()));
            let mut n = support::node_of(start);
            run(&mut n, Time(at));
            let mut n = let_go(n, true);
            // the channel is on before the port's first event
            run(&mut n, Time(60_000));
            poke(&mut n, 0xE100_8008, 1 << 1);
            settle(&mut n);
            for (of, v) in [
                (mcbsp::SRGR1, 1),
                (mcbsp::PCR, mcbsp::CLKXM | mcbsp::FSXM),
                (mcbsp::SPCR2, mcbsp::GRST),
                (mcbsp::SPCR2, mcbsp::GRST | mcbsp::RST | 3 << 4),
            ] {
                poke(&mut n, port(of), v);
            }
            n
        };
        for on in [false, true] {
            let mut plain = start();
            plain.set_dsp_xlat(on).unwrap();
            run(&mut plain, END);
            let moved = plain.fab().d.side.dma.n_elements;
            assert!(moved > 900, "{count:?}: {moved} words");
            let whole = saved(&mut plain);
            for words in ways {
                let mut n = ahead(start, words);
                n.set_dsp_xlat(on).unwrap();
                run(&mut n, END);
                let of = n.fab().d.side.dma.n_elements;
                if saved(&mut n) != whole {
                    wrong.push(format!(
                        "{count:?} from {at}, \"{words}\", translated {on}: {of} words for {moved}, {:?}",
                        n.two_cores_lines()
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn two_words_of_the_dma_at_one_time_keep_their_order_with_a_second_fabric() {
    two_words_keep_their_order(
        false,
        &[(1, 700), (2, 350)]
            .map(|count| [4_440, 5_233, 6_111, 6_667].map(|at| (count, at)))
            .concat(),
        &[
            "turns",
            "turns lead.1",
            "turns lead.10 back.3",
            "turns lead.10 random.7",
            "line:16384 made after.0 tries.0",
        ],
    );
}

/// The second fabric's notes go past the time the machine asks for, and the core goes to wait before it: what its DMA
/// does until the notes' end is in them.
#[test]
fn two_words_of_the_dma_keep_their_order_beside_an_mpu_that_brings_the_dsp_forward() {
    two_words_keep_their_order(
        true,
        &[4_440, 5_030, 6_210].map(|at| ((1, 700), at)),
        &[
            "turns lead.1",
            "turns lead.2 back.5",
            "line:16384 made after.0 tries.0 lead.1",
        ],
    );
}

/// A DSP that goes round and round through `turn`, its cache cleared at the top, beside [`Mpu::Counts`]. The function at
/// the SDRAM's `0x80` adds its number, on which the MPU counts, to the DSP's word `0x2800`.
fn calls_what_is_counted(turn: &[u8]) -> Omap1Node {
    let mut program = vec![0x46, 0x52]; // BCLR C54CM
    let top = program.len();
    program.extend([0x46, 0xD7]); // BSET CACLR
    program.extend(turn);
    let [h, l] = (top as i16 - program.len() as i16 - 3).to_be_bytes();
    program.extend([0x06, h, l]); // B to the BSET
    assert!(program.len() <= 0x400);
    let mut start = start_beside(Mpu::Counts, &program, 9);
    // ADD #0, *(#002800h) and RET: with no conversion an instruction's 32 bits have the MPU's value
    let function = bytes(&[0xF731_0000, 0x0028_0048, 0x0420_2020]);
    start.pieces.push((SDRAM_BASE + 0x80, function));
    let_go(support::node_of(start), true)
}

/// CALL #100080h.
const CALLS_FAR: [u8; 4] = [0x6C, 0x10, 0x00, 0x80];

/// Those of `ways` in which the node of `start` is another at `end` than with its DSP beside the machine.
fn others_at(end: Time, start: impl Fn() -> Omap1Node, ways: &[&str]) -> Vec<String> {
    let mut plain = start();
    run(&mut plain, end);
    assert!(half(&plain, RAM + 0x5000) != 0, "the numbers' sum");
    let whole = saved(&mut plain);
    let mut wrong = Vec::new();
    for words in ways {
        let mut n = ahead(&start, words);
        run(&mut n, end);
        if saved(&mut n) != whole {
            wrong.push(format!("\"{words}\": {:?}", n.two_cores_lines()));
        }
    }
    wrong
}

/// The DSP looks at a word of the SDRAM, calls a function there, and looks at that word for longer. The MPU changes the
/// word twice, which sends a DSP that is ahead back twice, and then the function's number. The DSP had called the function
/// on the way it left, with no clear since: it takes in the number that stands there at the call.
#[test]
fn code_taken_in_on_a_way_left_is_taken_in_again() {
    let looks = [
        0xA9, 0x31, 0x08, 0x08, 0x10, // MOV *(#080810h), AR1
        0x0C, 0x02, 0x57, // RPT #599
        0x20, // NOP
    ];
    let turn = [&looks.repeat(16)[..], &CALLS_FAR, &looks.repeat(32)].concat();
    let ways = [
        "line:16384 made after.0 tries.0 lead.100",
        "line:16384 made after.0 tries.0 lead.100 home.3",
        "line:16384 made after.0 tries.0 lead.100 random.7",
        "shared:3 made after.0 tries.0 lead.100",
        "turns lead.100",
    ];
    for on in [false, true] {
        let start = || {
            let mut n = calls_what_is_counted(&turn);
            n.set_dsp_xlat(on).unwrap();
            n
        };
        let wrong = others_at(Time(9_000_000), start, &ways);
        assert!(wrong.is_empty(), "blocks {on}, {}:\n{}", wrong.len(), wrong.join("\n"));
    }
}

/// The DSP waits for two milliseconds and calls the function forty times. The second fabric's translator makes the
/// function's block before the DSP comes, and nobody notes what it read: the DSP takes in the number that stands there at
/// the call.
#[test]
fn the_code_of_a_block_made_ahead_is_taken_in_again() {
    // RPT #4095, NOP
    let turn = [[0x0C, 0x0F, 0xFF, 0x20].repeat(64), CALLS_FAR.repeat(40)].concat();
    let start = || {
        let mut n = calls_what_is_counted(&turn);
        n.set_dsp_xlat(true).unwrap();
        n
    };
    let ways = [
        "line:16384 made after.9 tries.0 lead.100",
        "line:16384 made after.9 tries.0 lead.1000",
        "line:16384 made after.11 tries.0 lead.100",
    ];
    let wrong = others_at(ms(13), start, &ways);
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
    // the function's block was among them
    let mut n = ahead(start, ways[0]);
    run(&mut n, ms(13));
    let s = n.two_cores_stats().unwrap();
    assert!(s.told.2 != 0 && s.outs != 0, "{s:?}");
}

/// Work that has to last five milliseconds first stays on the machine's fabric for three and goes out within eight.
#[test]
fn a_second_fabric_is_for_work_that_lasts() {
    let start = || node_beside(Mpu::Polls, &paced(), 9, true);
    let mut n = ahead(start, "turns after.5");
    run(&mut n, ms(3));
    assert_eq!(n.two_cores_stats().unwrap().outs, 0, "{:?}", n.two_cores_lines());
    run(&mut n, ms(8));
    assert_ne!(n.two_cores_stats().unwrap().outs, 0, "{:?}", n.two_cores_lines());
    let mut n = ahead(start, "turns after.50");
    run(&mut n, ms(8));
    assert_eq!(n.two_cores_stats().unwrap().outs, 0, "{:?}", n.two_cores_lines());
}

/// Before the DSP goes out, the second fabric's translator makes all the blocks its work ran, here or on threads: those
/// in the DSP's own RAM and the function in the SDRAM, which that fabric has only the pages of that go along.
#[test]
fn a_second_fabric_has_the_blocks_of_the_work_before_the_dsp_comes() {
    for threads in [false, true] {
        let mut n = ahead(|| turns(threads), "line:16384 made after.2 tries.0");
        n.set_dsp_xlat(true).unwrap();
        run(&mut n, ms(1));
        assert_eq!(n.two_cores_stats().unwrap().told.0, 0, "{:?}", n.two_cores_lines());
        run(&mut n, ms(5));
        let s = n.two_cores_stats().unwrap();
        let (times, named, there) = s.told;
        assert!(times != 0 && s.outs != 0, "{s:?}");
        // on threads as many as the computer's load let them make by then
        let least = if threads { 1 } else { 5 };
        assert!(named >= least && there >= named, "{s:?}");
    }
}

/// The DSP goes out, and its blocks are asked for, only where the host says that its processors have time to spare: asked
/// once for each time, and not at all where what the DSP takes there is not looked at.
#[test]
#[expect(clippy::disallowed_methods, reason = "the host's cores are the test's threads")]
fn the_dsp_stays_on_a_computer_without_time_to_spare() {
    use std::sync::atomic::{AtomicU32, Ordering};
    for (room, words, stays, full) in [
        (Some(true), "after.1 tries.300", false, 0),
        (Some(false), "after.1 tries.300", true, 1),
        (None, "after.1 tries.300", true, 0),
        (Some(false), "after.1 tries.0", false, 0),
    ] {
        let asked = std::sync::Arc::new(AtomicU32::new(0));
        let count = std::sync::Arc::clone(&asked);
        let mut n = turns(false);
        n.lend_line(Some(Lines::new(move || {
            let count = std::sync::Arc::clone(&count);
            let start = |job| drop(std::thread::spawn(job));
            let core = Spawner::with_room(start, move || {
                count.fetch_add(1, Ordering::Relaxed);
                room
            });
            Some(pipe::line_that_looks(&core, 1 << 14, |l: &mut dyn FarLine| {
                let mut order = Vec::new();
                l.order(&mut order);
                ngfxe_node_omap1::serve(l, &order, None)
            }))
        })));
        for word in ["", ".made"]
            .map(String::from)
            .into_iter()
            .chain(words.split(' ').map(|w| format!(".{w}")))
        {
            assert!(n.set_speed(&format!("app-two-cores{word}"), true), "{word}");
        }
        n.set_dsp_xlat(true).unwrap();
        run(&mut n, ms(8));
        let s = n.two_cores_stats().unwrap();
        assert_eq!((s.outs == 0, s.full), (stays, full), "{room:?} {words}: {s:?}");
        assert_eq!(s.told.0 == 0, stays, "{room:?} {words}: {s:?}");
        let asked = asked.load(Ordering::Relaxed);
        assert!(
            if stays {
                asked == 1
            } else {
                (asked == 0) == words.ends_with(".0")
            },
            "{asked}: {s:?}"
        );
    }
}

/// How often `n`'s DSP came home for `cause`, as its lines tell it.
fn homes(n: &Omap1Node, cause: &str) -> u32 {
    let lines = n.two_cores_lines().join("\n");
    let homes = lines
        .split("home for ")
        .nth(1)
        .and_then(|l| l.split(';').next())
        .unwrap_or_default();
    let at = homes.split_whitespace().skip_while(|w| *w != cause).nth(1);
    at.map_or(0, |n| n.parse().unwrap())
}

/// The MPU's access brings the DSP to a time within a beat, and the DSP has gone to sleep by then. A block of its DMA's
/// that ends after that, seen by nobody but the DSP, is over in a save that comes later in the beat.
#[test]
fn a_save_has_what_the_dsp_s_own_blocks_ended_by_then() {
    let start = || node_beside(Mpu::Asks, &copies_again(1 << 9 | 1, 0x1000), 9, true);
    let own = |n: &mut Omap1Node| {
        let decls: Vec<_> = n.sections().iter().map(|s| s.name.to_string()).enumerate().collect();
        let of = |(i, name): (usize, String)| {
            let mut w = Saver::new("a node's section");
            n.visit_section(i, &mut w);
            (name, w.finish().unwrap())
        };
        decls
            .into_iter()
            .filter(|(_, name)| name.starts_with("dsp"))
            .map(of)
            .collect::<Vec<_>>()
    };
    for on in [false, true] {
        for words in ["turns", "line:16384 made pays"] {
            let (mut plain, mut n) = (start(), ahead(start, words));
            let mut t = plain.now().0;
            for n in [&mut plain, &mut n] {
                n.set_dsp_xlat(on).unwrap();
            }
            for k in 0..600 {
                t += 1 + (k * 7_919) % 5_003;
                run(&mut plain, Time(t));
                run(&mut n, Time(t));
                for ((name, a), (_, b)) in own(&mut plain).into_iter().zip(own(&mut n)) {
                    assert!(a == b, "\"{words}\", translated {on}: {name} differs at {t}, save {k}");
                }
            }
            assert!(homes(&n, "whole") > 100, "{:?}", n.two_cores_lines());
        }
    }
}

/// A frame of the voice bus that nothing told of finds the DSP past its time and brings it home: the first two of each
/// round of frames. Those after them come when they are awaited, and where they end the machine goes on after a few
/// looks.
#[test]
fn frames_of_the_voice_bus_begin_and_end() {
    const PORT: u32 = mcsi::BASES[1];
    /// The first frame of each round and the time between two, in microseconds.
    const ROUNDS: [(u64, u64); 2] = [(2_100, 125), (5_433, 126)];
    let start = || {
        let n = support::joined_node_of(start_beside(Mpu::Sleeps, &paced(), 9), false);
        let mut n = let_go(n, true);
        // the ports' clock, `DSP_IDLECT2`'s `EN_XORPCK`
        poke(&mut n, 0xE100_8008, 1 << 1);
        settle(&mut n);
        for (of, v) in [(mcsi::MAIN, 15), (mcsi::TX, 0x1234), (mcsi::CONTROL, mcsi::ENABLE)] {
            poke(&mut n, PORT + of, v);
        }
        n
    };
    let speaks = |n: &mut Omap1Node| {
        for (first, every) in ROUNDS {
            for i in 0..12 {
                run(n, Time((first + i * every) * (ms(1).0 / 1000)));
                n.deliver(port::VOICE, LinkItem::Word(0x0100 + i as u32));
            }
        }
        run(n, ms(8));
    };
    for on in [false, true] {
        let mut plain = start();
        plain.set_dsp_xlat(on).unwrap();
        speaks(&mut plain);
        assert_eq!(plain.fab().d.mcsis[1].n_frames, 24);
        for words in ["turns", "turns lead.137", "line:16384 made pays", "goes:5000 made pays"] {
            let mut n = ahead(start, words);
            n.set_dsp_xlat(on).unwrap();
            speaks(&mut n);
            same(&mut plain, &mut n);
            let (came, asks) = (homes(&n, "voice"), n.two_cores_stats().unwrap().asks);
            assert!((1..=6).contains(&came), "\"{words}\": {:?}", n.two_cores_lines());
            assert!(asks < 1_000, "\"{words}\": it asked {asks} times");
        }
    }
}

/// A program that switches the voice port off and on without end, off for so many cycles and on for so many (`waits`),
/// and has the DMA's channel 1 move each word the port has received, by event 3, to the subsystem's RAM.
fn takes_words(waits: [u16; 2]) -> Vec<u8> {
    let mut code = vec![0x46, 0x52]; // BCLR C54CM
    let mut lay = |port: u16, v: u16, then: &[u8]| {
        let ([vh, vl], [ph, pl]) = (v.to_be_bytes(), port.to_be_bytes());
        code.extend([0xFB, 0x51, vh, vl, ph, pl]); // MOV #v, port(#port)
        code.extend(then);
    };
    for (port, v) in [
        (0x9001, 0x800F), // the receiver's words by DMA
        (0x0C20, 1 << 9 | 3 << 2 | 1),
        (0x0C22, 0),
        (0x0C24, 0x2060), // `RX_REG0`, a byte's address
        (0x0C25, 1),
        (0x0C26, 0x1000),
        (0x0C27, 0),
        (0x0C28, 100),
        (0x0C29, 1),
        (0x0C21, 0x4383), // the destination post-incremented, block after block, by event 3
    ] {
        lay(port, v, &[]);
    }
    for (on, waits) in [0, 1].into_iter().zip(waits) {
        let [h, l] = waits.to_be_bytes();
        lay(0x9000, on, &[0x0C, h, l, 0x20]); // RPT #waits, NOP
    }
    code.extend([0x06, 0xFF, 0xE9]); // B to the first of the two
    code
}

/// The MPU's accesses bring the DSP to times within a beat, over what its program does to the voice port there. A frame
/// that begins later in that beat finds the port as it is by then, also where the second fabric goes back and comes to
/// the frame again: else the DMA has a word fewer, or one more, from there on.
#[test]
fn a_frame_of_the_voice_bus_finds_the_port_again_as_the_dsp_had_left_it() {
    /// The frames, and the time between two in microseconds.
    const FRAMES: (u64, u64) = (48, 125);
    let one = |waits: [u16; 2], on: bool| {
        let start = || {
            let mut start = start_beside(Mpu::Asks, &takes_words(waits), 9);
            // B to the LDRH: it asks as often as it can
            start.pieces.push((CODE + 8, bytes(&[0xEAFF_FFFD])));
            let mut n = let_go(support::joined_node_of(start, false), true);
            // the ports' clock, `DSP_IDLECT2`'s `EN_XORPCK`
            poke(&mut n, 0xE100_8008, 1 << 1);
            settle(&mut n);
            n
        };
        let speaks = |n: &mut Omap1Node| {
            for i in 0..FRAMES.0 {
                run(n, Time((500 + i * FRAMES.1) * (ms(1).0 / 1000) + 2_100));
                n.deliver(port::VOICE, LinkItem::Word(0x0100 + i as u32));
            }
            run(n, Time(ms(6).0 + 1_234_567));
        };
        let mut plain = start();
        plain.set_dsp_xlat(on).unwrap();
        speaks(&mut plain);
        let took = plain.fab().d.side.dma.n_elements;
        assert!(
            (8..FRAMES.0 - 8).contains(&took),
            "{waits:?}: the DMA moved {took} words"
        );
        let (whole, mut wrong) = (saved(&mut plain), Vec::new());
        for words in [
            "turns lead.10 back.3",
            "turns lead.10 back.4",
            "turns lead.10 back.5",
            "turns lead.10 random.7",
            "line:16384 made after.0 tries.0 back.3",
            "line:16384 made after.0 tries.0 home.7",
            "goes:150 made after.0 tries.0 back.4",
            "goes:700 made after.0 tries.0 back.5",
            "goes:1500 made after.0 tries.0 back.3",
            "goes:3000 made after.0 tries.0 random.9",
        ] {
            let mut n = ahead(start, words);
            n.set_dsp_xlat(on).unwrap();
            speaks(&mut n);
            assert!(
                n.two_cores_stats().unwrap().outs > 0,
                "{words}: {:?}",
                n.two_cores_lines()
            );
            let of = n.fab().d.side.dma.n_elements;
            if saved(&mut n) != whole {
                wrong.push(format!(
                    "{waits:?}, \"{words}\", translated {on}: {of} words for {took}"
                ));
            }
        }
        wrong
    };
    let wrong: Vec<String> = std::thread::scope(|s| {
        let all = [
            ([90, 330], false),
            ([90, 330], true),
            ([110, 401], false),
            ([110, 401], true),
        ];
        let all = all.map(|(waits, on)| s.spawn(move || one(waits, on)));
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// A DSP that never sleeps and that nothing brings home comes home by itself after a tenth of a second: a line that is
/// lost costs no more than that.
#[test]
fn a_dsp_that_never_sleeps_comes_home_now_and_then() {
    let start = || node_beside(Mpu::Polls, &paced(), 9, true);
    let (mut plain, mut n) = (start(), ahead(start, "line:16384 made pays"));
    for n in [&mut plain, &mut n] {
        n.set_dsp_xlat(true).unwrap();
        run(n, ms(230));
    }
    same(&mut plain, &mut n);
    assert_eq!(homes(&n, "long"), 2, "{:?}", n.two_cores_lines());
}

/// Cut anywhere it does not run otherwise, and its lines tell how often it was out.
#[test]
fn the_cuts_of_a_run_do_not_change_a_second_fabric() {
    for start in starts() {
        let (mut whole, mut cut) = (start(), ahead(&start, "turns lead.300"));
        run(&mut whole, ms(3));
        let mut t = cut.now().0;
        for step in (0u64..).map(|k| 1 + (k * 7_919) % 10_007) {
            t = (t + step).min(ms(3).0);
            run(&mut cut, Time(t));
            if t == ms(3).0 {
                break;
            }
        }
        same(&mut whole, &mut cut);
        assert!(cut.two_cores_lines()[0].starts_with("two-cores the DSP was out "));
    }
}
