// SPDX-License-Identifier: MPL-2.0

//! **The DCT-4 die's DSP side on the Lead3 core's bare harness** — the layout and the polled ports the core crate's
//! bare bus (`ngfxe_cpu_c55x::BareBus`, flat stores and log-and-latch I/O, the port-rule mechanism) takes as data: one
//! SoC line's die is test support, not the core's. The bare boot, the ISR and kernel runs, the core's firmware trials
//! and the lab's DSP speed run build their bus here.
//!
//! **The die layout** ([`die`]) maps a DCT-4 die's NOR the way the DSP's reset handler expects it: the flash executed
//! in place at program byte `0x800000` (MCU `0x01000000`, the copy table's own sources) \[C\], the internal RAM, PDRAM
//! banks 3–6 and banks 7, 8 and 2, and the 256-byte boot window at program byte `0xFFFF00` holding the vector table as
//! the MCU's start path copies it — where the reset vector is fetched after a hardware reset if the window is aliased
//! there \[S\]. The internal RAM's size is \[U\] (`DspFacts`); 64 K words is the image's own use \[D\].
//!
//! **The kernel call** ([`call`]): an entry point run from a trampoline the layout's hole holds, through the core's own
//! `CALL` and `RET`, to its return — the kernel runs, the soft-dual trials and the lab's DSP speed run.
//!
//! **The polled ports** ([`BARE_PERIPHERALS`]): the **least model** of each I/O port the reset handler, `main` and the
//! idle loop **poll** — a loop that only a device can end — each a named, tagged rule with its evidence. Every other
//! port stays log-and-latch (the policy: a write stores, a read returns the latch). These are not the machine's models
//! — the machine builds those, in time, on the RHEA dual view — they are what the bare harness needs to run the
//! firmware to its first idle, and each row says what the machine must provide in its place.
//!
//! **Naming** is a join of the two sides: DSP I/O word `p` is MCU byte `0x06000000 + 2p` (`o = 2p` \[D, strong\],
//! [`mcu_address`]); the block is the MCU's access-control table's (`ngfxe-regs`' `upp8m::BLOCKS`, the single copy the
//! UPP node decodes and the tools' census joins to), the register Nokia's ESIM name at that offset. A test in
//! `ngfxe-tests` (`dsp_bare_boot.rs`) holds every row's block and offset to the join.
//!
//! **How each rule was found** (the six dies): the bare boot run with log-and-latch I/O ends, on every build, in a loop
//! that reads one port and tests one bit; the rule answering that bit is added, and the run goes on to the next such
//! loop — three rules, and every build reaches its first idle. No rule answers a port the run does not poll; the
//! bounded polls (a loop that gives up after a count, like the CTSI's interrupt-identification reads in some handlers)
//! stay log-and-latch.

use ngfxe_c55x_deltas::Tag;
use ngfxe_cpu_c55x::BareBus;
use ngfxe_cpu_c55x::harness::periph::{Answer, PortRule};

pub mod call;

/// Where a die's DSP program view starts: the flash's first byte at program byte `0x800000` (MCU `0x01000000`) \[C\].
pub const FLASH_PROGRAM: u32 = 0x0080_0000;
/// The boot window, program bytes `0xFFFF00`–`0xFFFFFF`.
pub const BOOT_WINDOW: u32 = 0x00FF_FF00;
/// The vector table in the die's flash: MCU `0x01000106`, 254 bytes \[C\].
pub const VECTOR_TABLE: (u32, usize) = (0x106, 254);
/// The MCU's byte address of DSP I/O word 0 on the RHEA bus.
pub const RHEA_MCU_BASE: u32 = 0x0600_0000;

/// The layout of a DCT-4 die's DSP side, `nor` the die's NOR image from MCU `0x01000000`: the boot
/// window (the vector table's 254 bytes), the internal RAM (program bytes `0x000000`–`0x01FFFF`, 64 K words \[D\]),
/// PDRAM banks 3–6 (`0x040000`–`0x047FFF`) and banks 8, 7, 2 (`0x400000`–`0x43FFFF`) \[C\], and the flash from
/// `0x800000` up to the boot window.
#[must_use]
pub fn die(nor: &[u8]) -> BareBus {
    let mut b = BareBus::new();
    let (vt, n) = VECTOR_TABLE;
    let mut window = vec![0u8; 256];
    if let Some(src) = nor.get(vt as usize..vt as usize + n) {
        window[..n].copy_from_slice(src);
    }
    b.map_rom("boot window", BOOT_WINDOW, window);
    b.map_ram("internal RAM", 0x00_0000, 0x2_0000);
    b.map_ram("PDRAM banks 3-6", 0x04_0000, 0x8000);
    b.map_ram("PDRAM banks 8, 7, 2", 0x40_0000, 0x4_0000);
    let flash_len = nor.len().min((BOOT_WINDOW - FLASH_PROGRAM) as usize);
    b.map_rom("flash", FLASH_PROGRAM, nor[..flash_len].to_vec());
    b
}

/// The MCU byte address of a rule's register (`o = 2p` over the RHEA bus's base, module docs).
#[must_use]
pub const fn mcu_address(r: &PortRule) -> u32 {
    RHEA_MCU_BASE + 2 * r.port as u32
}

/// The ports the bare boot and the idle loop poll, and their least model (the six dies).
pub const BARE_PERIPHERALS: [PortRule; 3] = [
    PortRule {
        port: 0x4000,
        block: "DSPPLL",
        offset: 0x000,
        register: "PLLCR",
        answer: Answer::Lock { bit: 0, settle: 1 },
        tag: Tag::S,
        evidence: "`init` writes PLLCR once, then polls bit 0 until it reads 0 and again until it reads 1 (A 04.08 \
                   0x01E90D-0x01E928, every build) [C]; the idle routine polls bit 0 until 1 after its IDLE (A 04.08 \
                   0x01F565) [C]; the MCU side's model reads bit 0 as LOCK, deasserted by a write and back after a \
                   settle, the written bits otherwise returned (ngfxe-ip-upp::pll) [C/D]; \
                   the bit read as the DSPPLL's lock [D]; one read of settle stands for the time \
                   the bare harness does not keep [S]",
        machine: "the machine's DSPPLL model, one device for both masters: LOCK deasserted by either master's PLLCR \
                  write and back after the settle in time, the DSP's clock rate from the programmed fields at lock",
    },
    PortRule {
        port: 0x8490,
        block: "MFI",
        offset: 0x020,
        register: "MFISIOAAR",
        answer: Answer::Ready { bit: 12 },
        tag: Tag::S,
        evidence: "the SIO-A transfer routines (A 04.08 0x01F3D9 writes, 0x01F418 reads) poll bit 12 until it reads 1 \
                   before each transfer and, in the read, again after writing the address and before reading \
                   MFISIOALDR [C]; the loops leave on 1, so 1 is ready or done [D]; every transfer done at once [S]",
        machine: "the MFI's SIO-A (the DSP-UEM control bus): bit 12 clear while a transfer \
                  runs, set when done, a transfer's length in time at the bus's clock; the UEM's answer in \
                  MFISIOALDR",
    },
    PortRule {
        port: 0x8381,
        block: "RxM",
        offset: 0x002,
        register: "RXMODEMDBR (SCUAR if the blocks at 0x06010600 and 0x06010700 are the other way round)",
        answer: Answer::Ready { bit: 12 },
        tag: Tag::S,
        evidence: "main's RF initialisation (A 04.08 0x84BEB4) polls bit 12 until 1, writes +0x008 and an address \
                   word to +0x002, polls bit 12 until 1 again and reads a word from +0x004 [C] -- the shape of the \
                   SCU's address/data protocol (SCUAR, SCULDR) more than an RX modem's [S: an open question]; the \
                   loops leave on 1, so 1 is ready or done [D]; every transfer done at once [S]",
        machine: "the machine's model of the block at 0x06010700 (the RF-bus serial master, SCU): \
                  bit 12 clear while a transfer runs, set when done, the RF die's answer at +0x004",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_one_rule_a_port_on_the_rhea_bus() {
        for (i, r) in BARE_PERIPHERALS.iter().enumerate() {
            assert!(
                BARE_PERIPHERALS[..i].iter().all(|o| o.port != r.port),
                "port {:04X} twice",
                r.port
            );
            assert!(
                (0x0600_0000..0x0602_0000).contains(&mcu_address(r)),
                "{} off the RHEA bus",
                r.block
            );
            assert!(!r.evidence.is_empty() && !r.machine.is_empty());
        }
        assert_eq!(mcu_address(&BARE_PERIPHERALS[0]), 0x0600_8000);
        assert_eq!(mcu_address(&BARE_PERIPHERALS[1]), 0x0601_0920);
        assert_eq!(mcu_address(&BARE_PERIPHERALS[2]), 0x0601_0702);
    }

    /// The die layout: the boot window holds the vector table's bytes, the flash starts at its program byte, and the
    /// RAMs are where the reset handler writes them.
    #[test]
    fn the_die_layout_maps_the_window_the_rams_and_the_flash() {
        let mut nor = vec![0u8; 0x1000];
        for (i, b) in nor.iter_mut().enumerate() {
            *b = (i & 0xFF) as u8;
        }
        let bus = die(&nor);
        let (vt, _) = VECTOR_TABLE;
        assert_eq!(bus.byte(BOOT_WINDOW), Some(nor[vt as usize]));
        assert_eq!(bus.byte(FLASH_PROGRAM + 0x123), Some(0x23));
        assert_eq!(bus.byte(0x01_FFFF), Some(0));
        assert_eq!(bus.byte(0x04_7FFF), Some(0));
        assert_eq!(bus.byte(0x43_FFFF), Some(0));
        assert_eq!(bus.byte(0x02_0000), None, "a hole between the internal RAM and bank 3");
    }
}
