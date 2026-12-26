// SPDX-License-Identifier: MPL-2.0

//! Stand-ins for the on-chip boot ROM. No dump of it exists, so each entry a run has reached returns at once, as the
//! UPP's ROM services do in Nokia's x86 builds, with a known-limitations row (`ngfxe-node-tiku::rom.*`). Any other ROM
//! address stops the run ([`crate::fabric::Fab`]). The bodies are Thumb written here, laid in the ROM's store; the
//! rest of the store reads as zeros.
//!
//! What the firmware asks of them \[C:fw: 05.50's boot block, first hardware set-up phase\]:
//!
//! - A cipher in 8-byte blocks ([`CIPHER_INIT`], [`DECRYPT`]). The boot block's reader of the block at image `+0x13A`
//!   deciphers its 0x28 bytes, checks a 16-bit sum over the first 0x26 against the last two, fills its buffer with
//!   `0xFF` on a mismatch, and ignores the return value. The stand-ins leave the buffer unchanged, which matches the
//!   part only because the block is blank on every die laid here and fails the sum either way; a filled block from a
//!   real phone would fail the sum here.
//! - The cipher's other block operation ([`ENCRYPT`]), which the boot-block routine at `0x3A66` runs through the same
//!   context once the idle screen is up, on a 56-byte block that is then kept \[C:run: 05.50 at step 281.3 M, with a
//!   SIM in the holder; C:fw: the caller ignores its result\]. Its stand-in also leaves the buffer unchanged. Which
//!   operation enciphers is \[U\]; the names are ours \[D: the boot's block reader calls the first, a writer the
//!   second\].
//! - A status word ([`STATUS`]) read by one boot-block routine ([`STATUS_VALUE`]). Bit 7 set takes the check of a
//!   saved block, and bit 8 clear makes the security data read as `0xFF`, the only path a boot reaches.
//! - An entry whose purpose is unread ([`F9A`]), called when the phone opens a protected file (OMA DRM) a page sent it
//!   \[C:run\]. It returns at once with nothing computed, and what the phone then does with the file is its own.
//! - A number ([`NUMBER`]) the phone puts into its answer to a PC that asks for the SIM lock's state, as Gammu's identify
//!   does; it answers "none" where the number is 0 \[C:fw: 05.50's routine at `0x4CB8`\]. No start of the phone asks.

use ngfxe_emu_bus::{Fidelity, Rung};

/// The stand-ins' known-limitations rows.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    Fidelity {
        device: "rom.decrypt",
        rung: Rung::L0,
        target: Rung::L1,
    },
    Fidelity {
        device: "rom.cipher-init",
        rung: Rung::L0,
        target: Rung::L1,
    },
    Fidelity {
        device: "rom.encrypt",
        rung: Rung::L0,
        target: Rung::L1,
    },
    Fidelity {
        device: "rom.f9a",
        rung: Rung::L0,
        target: Rung::L1,
    },
    Fidelity {
        device: "rom.status",
        rung: Rung::L0,
        target: Rung::L1,
    },
    Fidelity {
        device: "rom.number",
        rung: Rung::L0,
        target: Rung::L1,
    },
];

/// One declared entry.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Entry {
    /// Its offset in the ROM, even.
    pub off: u16,
    /// Its name (ours; the firmware carries none).
    pub name: &'static str,
    /// Its body, Thumb halfwords; it lies inside its aligned word.
    pub body: &'static [u16],
}

/// Thumb `BX LR`.
const BX_LR: u16 = 0x4770;
/// Thumb `MOVS r0, #<imm8>`.
const fn movs_r0(imm: u8) -> u16 {
    0x2000 | imm as u16
}

/// What the status entry returns \[C: the constant Nokia's x86 build of the 6230i stores in this call's place, the same
/// routine by its three-way switch; the part's ROM value is unread\].
pub const STATUS_VALUE: u8 = 0x90;

/// The cipher's block operation: returns at once, the buffer unchanged.
pub const DECRYPT: Entry = Entry {
    off: 0x0F8E,
    name: "rom_decrypt",
    body: &[BX_LR],
};

/// The cipher's other block operation: returns at once, the buffer unchanged.
pub const ENCRYPT: Entry = Entry {
    off: 0x0F90,
    name: "rom_encrypt",
    body: &[BX_LR],
};

/// The entry a protected file's opening calls, named by its offset, its purpose unread: returns at once.
pub const F9A: Entry = Entry {
    off: 0x0F9A,
    name: "rom_f9a",
    body: &[BX_LR],
};

/// The status word.
pub const STATUS: Entry = Entry {
    off: 0x0F9C,
    name: "rom_status",
    body: &[movs_r0(STATUS_VALUE), BX_LR],
};

/// The number in the SIM lock's state: 0, for which the phone says it has none, as it has no SIM lock here \[S: the part's
/// is unread\].
pub const NUMBER: Entry = Entry {
    off: 0x0FA4,
    name: "rom_number",
    body: &[movs_r0(0), BX_LR],
};

/// The cipher's set-up: returns at once, with no context made.
pub const CIPHER_INIT: Entry = Entry {
    off: 0x0FA8,
    name: "rom_cipher_init",
    body: &[BX_LR],
};

/// The entries a run has reached.
pub const ENTRIES: [Entry; 6] = [DECRYPT, ENCRYPT, F9A, STATUS, NUMBER, CIPHER_INIT];

/// The index of the entry whose body holds the word at `off`.
#[must_use]
pub fn entry_at(off: u32) -> Option<usize> {
    ENTRIES
        .iter()
        .position(|e| u32::from(e.off) & !3 == off & !3 && off >= u32::from(e.off))
}

/// Lays the bodies in the ROM's store.
pub fn lay(rom: &mut [u8]) {
    for e in ENTRIES {
        for (k, h) in e.body.iter().enumerate() {
            let at = usize::from(e.off) + 2 * k;
            if let Some(b) = rom.get_mut(at..at + 2) {
                b.copy_from_slice(&h.to_le_bytes());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body lies inside its aligned word: the fetch window is that word.
    #[test]
    fn each_body_fits_its_word() {
        for e in ENTRIES {
            let end = usize::from(e.off) + 2 * e.body.len();
            assert!(end <= (usize::from(e.off) & !3) + 4, "{}", e.name);
        }
    }

    #[test]
    fn every_reached_fetch_word_is_inside_the_rom_window() {
        for e in ENTRIES {
            let first = u32::from(e.off) & !3;
            assert!(first + 4 <= crate::build::ROM_BYTES, "{}", e.name);
        }
    }

    /// An address no entry declares has no body: the node stops there.
    #[test]
    fn only_a_declared_entry_answers() {
        assert_eq!(entry_at(0xF9A), Some(2));
        assert_eq!(entry_at(0xF98), None, "the word's other half");
        assert_eq!(entry_at(0xF9C), Some(3));
        assert_eq!(entry_at(0xF9E), Some(3));
        assert_eq!(entry_at(0xF90), Some(1));
        assert_eq!(entry_at(0xF8C), None, "the word's other half");
        assert_eq!(entry_at(0xFA6), Some(4));
        assert_eq!(entry_at(0xFA0), None);
        assert_eq!(entry_at(0x000), None);
    }

    #[test]
    fn the_bodies_are_laid_little_endian() {
        let mut rom = [0u8; crate::build::ROM_BYTES as usize];
        lay(&mut rom);
        assert_eq!(rom[0xF9C..0xFA0], [0x90, 0x20, 0x70, 0x47]);
        assert_eq!(rom[0xFA8..0xFAA], [0x70, 0x47]);
    }
}
