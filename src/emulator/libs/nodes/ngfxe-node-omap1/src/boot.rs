// SPDX-License-Identifier: MPL-2.0

//! The boot device's first code, where it is not at hand: a start ([`start`]) that does what the loader after it
//! needs, by a small program of ngfxe's own.
//!
//! The communicators' application engine starts from its DiskOnChip's boot block. That code is written in the factory
//! and is in no package. What it must have done is known from the two sides it stands between:
//!
//! - The loader it enters, image 1 of the packages \[C:fw: 17.0.0, its accesses in full\]: it runs from the SDRAM,
//!   takes the clocks as they stand and gives UART2 the 48 MHz clock. The clocks, the SDRAM's set-up and the chip
//!   select's are here those the operating system's own start writes a moment later \[C:fw: its cold set-up run in an
//!   interpreter, `0x50000348`-`0x500005D0`\]. The 7710's loader prints on UART3 before it sets any clock, so it finds
//!   the peripherals' 12 MHz on: neither it nor the system's own start ever turns that on \[C:fw: 4.10.0, all their
//!   accesses to `ARM_IDLECT2`\].
//! - The modem \[C:fw: its driver of the inter-processor UART\]: a status of 1 starts its boot-message timer, at whose
//!   end it sends the boot command, a frame of type `0xF0` whose second byte is 2 and whose third is the mode. It waits
//!   for no answer to it.
//!
//! - The same loader, once it runs \[C:fw: 17.0.0, `0x13B045F0`-`0x13B04998`\]: it tells the modem the versions of the
//!   phone's software, which it takes from a table at [`VERSIONS`] and nobody but the code before it can have laid
//!   there. The images' texts are in their headers ([`crate::images::versions`]). The 7710's loader sends no such list
//!   and reads nothing there.
//!
//! - The MPU's watchdog \[C:doc: SPRU682A §2.1, §2.2\]: it runs from every reset, and whoever comes first has 19.57 s to
//!   stop it or to load it anew. The 9500's loader and the 7710's do neither: they hold neither its address nor its
//!   keys \[C:fw\]. The operating system's start stops it \[C:fw: `0x50000358`\]. The 7710's loader needs longer than
//!   those 19.57 s to check its 14 MB image, to unpack it and to copy it \[C:run\]. So the code before it must have
//!   dealt with the watchdog \[S\]. The program stops it, as the system does.
//!
//! The program writes those registers, waits for the DPLL's lock and 2 ms more, sends the status, takes frames until the
//! boot command comes and enters the loader. Without the command for 200 ms it sends the status again, four times in
//! all, as the loader does with its own frames \[S\], and then enters the loader all the same.
//!
//! **When it says that it is ready to receive.** The line that says so (`UART2.RTS`) also wakes the modem's own driver:
//! modem software 2.35.0, which the 9500's 4.43 and 4.44 come with, keeps the interrupt of the pulse that wakes it
//! masked until that line has gone up once; from 3.39.0 on it lets that interrupt in by itself \[C:fw, C:run\]. The pin
//! is held low from the chip's reset until software gives it to UART2 \[C:doc: SPRS197D table 2-3\], so the code in the
//! boot block must have raised it before the system's driver sends its first pulse. At a cold start the modem answers no
//! status, whatever its version, the program goes on without it \[C:run\], and a modem of 2.35.0 would sleep for good.
//! So the program raises the line as soon as it has set UART2 up, where the node is told so
//! ([`crate::config::Omap1Options::ready`]): for a version that no build registers. The registered builds' images were
//! made by a start that raised it only after the first status, which their later software doesn't mind, and they keep it
//! until they are made anew.
//!
//! The 2 ms stand for what the real code does before it can speak: the chip reads the boot block out of its array, the
//! code sets the SDRAM up and fetches the rest of itself \[D: the least of it\]. They matter to the modem. A reset lets
//! the line to it go that asks it to wake; it then sets its receive channel up anew, within 0.1 ms \[C:fw: the same
//! driver, run\]. Characters that come in between are split over two transfers, and it finds no frame's start again.
//!
//! **What is not known.** The real code's other statuses (its memory and flash checks), what it does in the modes other
//! than the normal start, of which one starts the maker's test image, the value it leaves in `r0`, which the loader
//! does not use, the pins it gives UART2, which no model here asks, and its own version, the first line of the loader's
//! list: 00.00 here. That the table has a row for each image of the directory is inferred: the loader asks for each by
//! its id and leaves the line of one it doesn't find empty. The loader comes from the images in the
//! DiskOnChip ([`crate::images`]), at power-on and again at each reset of the chip, and its way into the SDRAM takes no
//! time.
//!
//! **A DiskOnChip that holds no loader** starts nothing: a chip as the factory gets it has no boot code either. The MPU
//! then waits for ever.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_ip_omap::omap1::clocks::{CKCTL, CLKM_BASE, DPLL1_BASE, IDLECT2, PER_EN, RSTCT2, SYSST, enable, status};
use ngfxe_ip_omap::omap1::latches::{self, COMP_MODE_CTRL_0, MOD_CONF_CTRL_0, NATIVE};
use ngfxe_ip_omap::omap1::uart::{BASES, IER, IIR, LCR, MCR, MDR1, OSC_12M_SEL, RHR};
use ngfxe_ip_omap::omap1::watchdog;

use crate::config::Start;
use crate::images::{Image, Version};

/// The stand-in's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // a program of ngfxe's own in place of the boot block's: one status, the normal loader whatever the mode
    Fidelity {
        device: "boot-block",
        rung: Rung::L0,
        target: Rung::L2,
    },
];

/// Where the program lies: the internal SRAM's last 4 KiB, which the loader's page tables leave.
pub const AT: u32 = 0x2002_F000;

/// Where the loader takes the versions from: a word of the boot code's own, the number of rows, and the rows.
pub const VERSIONS: u32 = 0x1380_0000;
/// The bytes of a row there: an image's id and its version's text, zeros behind it.
pub const VERSION_ROW: usize = 32;

/// Writes a table's registers and goes on after itself: the table's distance is in its first word.
const STORES: [u32; 12] = [
    0xE28F_0F00, // add r0, pc, the table's distance, set by `program`
    0xE490_1004, // store: ldr r1, [r0], #4 ; an address, its low two bits the width: a word, 1 a halfword, 2 a byte
    0xE351_0000, // cmp r1, #0
    0x0A00_0007, // beq the program after the table's reader
    0xE490_2004, // ldr r2, [r0], #4 ; the value
    0xE211_3003, // ands r3, r1, #3
    0x0581_2000, // streq r2, [r1]
    0x0AFF_FFF8, // beq store
    0xE353_0001, // cmp r3, #1
    0x0141_20B1, // strheq r2, [r1, #-1]
    0x1541_2002, // strbne r2, [r1, #-2]
    0xEAFF_FFF4, // b store
];

/// The word of [`HANDSHAKE`] the loader's entry goes to.
const ENTRY_WORD: usize = 64;

/// The rest of the start: DPLL1's lock, a pause, the status, the boot command, the loader; its literals and the status
/// frame after it. `r4` is UART2, `r5` the 32 kHz timer, `r8` the sendings left.
const HANDSHAKE: [u32; 67] = [
    0xE59F_10E8, // ldr r1, =0xFFFECF00
    0xE1D1_20B0, // locks: ldrh r2, [r1] ; DPLL1's LOCK
    0xE312_0001, // tst r2, #1
    0x0AFF_FFFC, // beq locks
    0xE59F_40DC, // ldr r4, =0xFFFB0800 ; UART2
    0xE59F_50DC, // ldr r5, =0xFFFB9000 ; the 32 kHz timer
    0xE3A0_8004, // mov r8, #4 ; sendings left
    0xE3A0_0046, // mov r0, #70 ; 2 ms and a little
    0xEB00_002B, // bl load
    0xE595_0004, // rest: ldr r0, [r5, #4]
    0xE350_0000, // cmp r0, #0
    0x1AFF_FFFC, // bne rest
    0xE28F_60D0, // send: adr r6, status
    0xE3A0_7004, // mov r7, #4
    0xEB00_0024, // bl timer
    0xE595_0004, // clear: ldr r0, [r5, #4]
    0xE350_0000, // cmp r0, #0
    0x0A00_001C, // beq again
    0xE5D4_0018, // ldrb r0, [r4, #0x18] ; MSR: clear to send
    0xE310_0010, // tst r0, #0x10
    0x0AFF_FFF9, // beq clear
    0xE5D4_0014, // ldrb r0, [r4, #0x14] ; LSR: the transmitter empty
    0xE310_0040, // tst r0, #0x40
    0x0AFF_FFF6, // beq clear
    0xE4D6_0001, // ldrb r0, [r6], #1
    0xE5C4_0000, // strb r0, [r4]
    0xE257_7001, // subs r7, r7, #1
    0x1AFF_FFF2, // bne clear
    0xE3A0_0002, // mov r0, #2 ; MCR: ready to receive
    0xE5C4_0010, // strb r0, [r4, #0x10]
    0xEB00_0014, // bl timer
    0xE3A0_7004, // frame: mov r7, #4
    0xE595_0004, // byte: ldr r0, [r5, #4]
    0xE350_0000, // cmp r0, #0
    0x0A00_000B, // beq again
    0xE5D4_0014, // ldrb r0, [r4, #0x14] ; LSR: a character
    0xE310_0001, // tst r0, #1
    0x0AFF_FFF9, // beq byte
    0xE5D4_0000, // ldrb r0, [r4]
    0xE180_9409, // orr r9, r0, r9, lsl #8
    0xE257_7001, // subs r7, r7, #1
    0x1AFF_FFF5, // bne byte
    0xE1A0_0829, // mov r0, r9, lsr #16
    0xE59F_1048, // ldr r1, =0xF002 ; the boot command
    0xE150_0001, // cmp r0, r1
    0x1AFF_FFF0, // bne frame
    0xEA00_0001, // b go
    0xE258_8001, // again: subs r8, r8, #1
    0x1AFF_FFDA, // bne send
    0xE3A0_0000, // go: mov r0, #0
    0xE5C4_0010, // strb r0, [r4, #0x10]
    0xE59F_F02C, // ldr pc, =ENTRY
    0xE59F_002C, // timer: ldr r0, =6552 ; 200 ms
    0xE585_0000, // load: str r0, [r5]
    0xE3A0_0003, // mov r0, #3 ; CR: load and run, once
    0xE585_0008, // str r0, [r5, #8]
    0xE595_0008, // loads: ldr r0, [r5, #8]
    0xE310_0002, // tst r0, #2
    0x1AFF_FFFC, // bne loads
    0xE1A0_F00E, // mov pc, lr
    0xFFFE_CF00, // ARM_CLKM: DPLL1
    0xFFFB_0800, // UART2
    0xFFFB_9000, // the 32 kHz timer
    0x0000_F002, // the boot command
    0x0000_0000, // the loader's entry, set by `start`
    0x0000_1998, // 200 ms of 32,768 Hz
    0x6B01_00F0, // the status frame: type 0xF0, status 1, its CRC
];

/// A register to write: its address, its width in bytes, its value.
pub(crate) type Put = (u32, u8, u32);

/// The clocks and the memories' waits every program from the boot device needs \[C:fw: as the operating system's own
/// start sets them\].
pub(crate) static CLOCKS: [Put; 5] = [
    // EMIFS_CS0_CONFIG, the DiskOnChip's waits, and EMIFF_SDRAM_CONFIG
    (latches::TRAFFIC.base + 0x10, 4, 0x0000_1021),
    (latches::TRAFFIC.base + 0x20, 4, 0x0002_49DE),
    // the clocks synchronous and scalable, the cause of the start kept for the loader, which reads it; the dividers;
    // 12 MHz x 25 / 2
    (CLKM_BASE + SYSST, 2, 0x1000 | status::CAUSES as u32),
    (CLKM_BASE + CKCTL, 2, 0x0506),
    (DPLL1_BASE, 2, 0x2CB0),
];

/// The watchdog's two keys, which stop it: it runs from a reset, and bites after some 20 s.
pub(crate) static NO_WATCHDOG: [Put; 2] = [
    (watchdog::BASE + watchdog::MODE, 2, 0xF5),
    (watchdog::BASE + watchdog::MODE, 2, 0xA0),
];

/// Waits for an interrupt, again and again; none is on out of reset.
const WAITS: [u32; 3] = [
    0xE3A0_0000, // mov r0, #0
    0xEE07_0F90, // waits: mcr p15, 0, r0, c7, c0, 4
    0xEAFF_FFFD, // b waits
];

/// UART2.
const UART2: u32 = BASES[1];

/// What the loader needs beside [`CLOCKS`].
static UART: [Put; 15] = [
    // the peripherals out of reset and their 12 MHz on beside what a reset leaves on, the registers of the OMAP1510's own
    // mode, UART2 on the 48 MHz clock
    (CLKM_BASE + RSTCT2, 2, PER_EN as u32),
    (CLKM_BASE + IDLECT2, 2, 0x0100 | enable::XORPCK as u32),
    (latches::CONFIG.base + COMP_MODE_CTRL_0, 4, NATIVE),
    (latches::CONFIG.base + MOD_CONF_CTRL_0, 4, 1 << 30),
    // UART2 as the loader sets it: 1 Mbit/s, eight bits, no parity, one stop bit
    (UART2 + MDR1, 1, 7),
    (UART2 + LCR, 1, 0x03),
    (UART2 + IER, 1, 0),
    (UART2 + MCR, 1, 0),
    (UART2 + IIR, 1, 0xF7),
    (UART2 + LCR, 1, 0x83),
    (UART2 + RHR, 1, 3),
    (UART2 + IER, 1, 0),
    (UART2 + LCR, 1, 0x03),
    (UART2 + OSC_12M_SEL, 1, 0),
    (UART2 + MDR1, 1, 0),
];

/// The line to the modem as UART2 stands then: ready to receive.
static READY: Put = (UART2 + MCR, 1, 2);

/// The bytes of a program that writes the registers of `puts` in their order and goes on with `then`.
pub(crate) fn program<'a>(then: &[u32], puts: impl Iterator<Item = &'a Put>) -> Box<[u8]> {
    let mut words = STORES;
    // the table lies after `then`; the word reads the pc two words on, its field counts words
    words[0] |= (words.len() + then.len() - 2) as u32;
    // a register's width is in its address's low two bits: 0 a word, 1 a halfword, 2 a byte
    let table = puts.flat_map(|&(at, width, v)| {
        let low = match width {
            1 => 2,
            2 => 1,
            _ => 0,
        };
        [at | low, v]
    });
    words
        .into_iter()
        .chain(then.iter().copied())
        .chain(table)
        .chain([0])
        .flat_map(u32::to_le_bytes)
        .collect()
}

/// What a reset of the chip starts it with.
#[derive(Clone, Debug)]
pub(crate) enum Boot {
    /// Something ran before the start that is not at hand, so a reset stops the run in words.
    Unknown,
    /// The same start each time.
    Known(Start),
    /// The loader in the DiskOnChip, as the chip then holds it, or the wait where it holds none.
    Chip {
        /// Ready to receive from its start ([`crate::config::Omap1Options::ready`]).
        ready: bool,
    },
}

/// The table at [`VERSIONS`] of the images' `versions`.
fn table(versions: &[Version]) -> Box<[u8]> {
    // the boot code's own word: its version in the second byte and the third, not known
    let mut out = alloc::vec![0; 4];
    out.extend((versions.len() as u32).to_le_bytes());
    for (id, text) in versions {
        let end = out.len() + VERSION_ROW;
        out.extend(id.to_le_bytes());
        out.extend(text);
        out.resize(end, 0);
    }
    out.into()
}

/// The start with the loader `found` in the DiskOnChip and the images' `versions`, or with none; `ready` as [`start`]
/// takes it.
pub(crate) fn from_chip(found: Option<Image>, versions: &[Version], ready: bool) -> Start {
    match found {
        Some(i) => {
            let mut start = start(i.bytes, i.load, i.entry, ready);
            start.pieces.push((VERSIONS, table(versions)));
            start
        }
        None => Start {
            pieces: alloc::vec![(AT, program(&WAITS, NO_WATCHDOG.iter()))],
            entry: AT,
            regs: Vec::new(),
            at_reset: true,
        },
    }
}

/// The chip's start with the loader's `image` at `load`, to be entered at `entry`: at the program, which enters it. It
/// is made again at each reset of the chip. `ready`: it says that it is ready to receive from its start, not only once
/// its first status is out.
#[must_use]
pub fn start(image: Box<[u8]>, load: u32, entry: u32, ready: bool) -> Start {
    let mut then = HANDSHAKE;
    then[ENTRY_WORD] = entry;
    let puts = NO_WATCHDOG.iter().chain(&CLOCKS).chain(&UART);
    let puts = puts.chain(ready.then_some(&READY));
    Start {
        pieces: alloc::vec![(load, image), (AT, program(&then, puts))],
        entry: AT,
        regs: Vec::new(),
        at_reset: true,
    }
}
