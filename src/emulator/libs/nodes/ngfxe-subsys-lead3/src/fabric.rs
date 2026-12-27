// SPDX-License-Identifier: MPL-2.0

//! The Lead3 fabric: the stores a node's masters share with its DSPs, laid out before any store exists ([`Plan`]) from
//! facts as plain numbers ([`Lead3Map`], [`MemWin`]), and the MCU's windows onto the shared banks with its half of the
//! ownership monitor ([`banks`]).

pub mod banks;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Foreign bank accesses a side announces on stderr before it only counts them, and the DSP's bus errors at a place.
pub const ANNOUNCE: u32 = 8;

/// Why the fabric could not be laid out.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Refused(pub String);

/// A fabric refusal giving `why`.
pub fn refuse(why: impl Into<String>) -> Refused {
    Refused(format!("the one fabric: {}", why.into()))
}

/// A memory window: `bytes` from `base`.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct MemWin {
    /// The first address.
    pub base: u32,
    /// Its size in bytes.
    pub bytes: u32,
}

/// A window of the DSP's space onto memory the MCU sees too, in program bytes (data word `w` at byte `2w`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DspWin {
    /// Its first DSP program byte, if known.
    pub dsp: Option<u32>,
    /// Its first MCU byte.
    pub mcu: u32,
    /// Its size in bytes.
    pub bytes: u32,
}

/// A bank the MCU and the DSP share.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DspBankFacts {
    /// Its number and ownership bit (on the UPP, its `DSP_DMIfCtrlR2` bit).
    pub number: u8,
    /// The DSP's side of its window in the bank table.
    pub dsp: u32,
    /// The MCU's side.
    pub mcu: u32,
    /// Its size in bytes.
    pub bytes: u32,
}

/// A bank the MCU's bank decode shows at another bank's window while the DSP holds given banks.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DspBankMove {
    /// The bank whose bytes the window shows.
    pub bank: u8,
    /// The bank whose MCU window shows them.
    pub to: u8,
    /// The banks the DSP must all hold.
    pub while_dsp_holds: Vec<u8>,
}

/// The RHEA bus as a DSP reaches it: port `p` is MCU byte `mcu_base + scale × p`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RheaFacts {
    /// The MCU byte of port 0.
    pub mcu_base: u32,
    /// MCU bytes per port.
    pub scale: u8,
    /// The number of ports.
    pub ports: u32,
}

/// A DSP's side of the die as plain numbers.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Lead3Map {
    /// Its internal RAM, in words from data word 0.
    pub iram_words: u32,
    /// The banks it shares with the MCU, in the table's order.
    pub banks: Vec<DspBankFacts>,
    /// The bank moves.
    pub bank_moves: Vec<DspBankMove>,
    /// The API RAM's windows as the MCU maps them.
    pub api_ram: Vec<DspWin>,
    /// The RHEA bus, under the dual I/O view a node builds.
    pub rhea: RheaFacts,
    /// The NOR as the DSP executes it in place.
    pub flash: DspWin,
}

/// A bank taken to its whole extent.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BankExt {
    /// Its number and ownership bit.
    pub number: u8,
    /// Its first MCU byte.
    pub mcu: u32,
    /// Its first DSP program byte.
    pub dsp: u32,
    /// Its size in bytes.
    pub bytes: u32,
}

/// The layout the facts give: the big banks in one run inside the MCU's PDRAM, the small banks in another holding the
/// boot window, and the MCU's own RAM around the big ones.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Plan {
    /// The DSP's facts.
    pub map: Lead3Map,
    /// The MCU's PDRAM.
    pub pdram: MemWin,
    /// The boot window the MCU copies the vector table into (the die's DSP window).
    pub boot: MemWin,
    /// The banks inside the PDRAM, by MCU address.
    pub big: Vec<BankExt>,
    /// The MCU bytes they fill, `[lo, hi)`.
    pub big_mcu: (u32, u32),
    /// The banks outside it, by MCU address.
    pub small: Vec<BankExt>,
    /// The MCU bytes they fill.
    pub small_mcu: (u32, u32),
}

/// A bank's window from `hw_mdi`'s bank table, taken to its whole bank: the size rounded up to a power of two, the
/// start aligned down by the same amount on both sides, the window ending at the bank's end. The table points 256
/// bytes into banks 3 and 8 \[D: the small banks are 8 KiB each, bank 3 from `+0x100`\].
fn extent(b: &DspBankFacts) -> Result<BankExt, Refused> {
    let size = b.bytes.checked_next_power_of_two().filter(|&s| s != 0).ok_or_else(|| {
        refuse(format!(
            "bank {} is {} bytes: no power of two holds it",
            b.number, b.bytes
        ))
    })?;
    let into = b.dsp & (size - 1);
    let ok = b.mcu & (size - 1) == into && u64::from(into) + u64::from(b.bytes) == u64::from(size);
    if !ok {
        return Err(refuse(format!(
            "bank {}'s window (DSP 0x{:06X}, MCU 0x{:08X}, {} bytes) is not the top of one aligned bank on both sides",
            b.number, b.dsp, b.mcu, b.bytes
        )));
    }
    Ok(BankExt {
        number: b.number,
        mcu: b.mcu - into,
        dsp: b.dsp - into,
        bytes: size,
    })
}

/// The MCU bytes `exts` fill, when they are one run in MCU order.
fn run(exts: &[BankExt], what: &str) -> Result<(u32, u32), Refused> {
    let (Some(first), Some(last)) = (exts.first(), exts.last()) else {
        return Err(refuse(format!("no {what} bank")));
    };
    for w in exts.windows(2) {
        if w[0].mcu + w[0].bytes != w[1].mcu {
            return Err(refuse(format!(
                "the {what} banks are not one run on the MCU's side (bank {} ends at 0x{:08X}, bank {} starts at 0x{:08X})",
                w[0].number,
                w[0].mcu + w[0].bytes,
                w[1].number,
                w[1].mcu
            )));
        }
    }
    Ok((first.mcu, last.mcu + last.bytes))
}

impl Plan {
    /// Lays out `map` beside the MCU's PDRAM `pdram` and boot window `boot`. The RHEA facts are checked where the dual
    /// view is built.
    ///
    /// # Errors
    ///
    /// A bank window that is not the top of an aligned bank, banks inside or outside the PDRAM that are not one run
    /// each, a boot window outside the small banks, or a flash window with no DSP address.
    pub fn new(map: Lead3Map, pdram: MemWin, boot: MemWin) -> Result<Plan, Refused> {
        let (pd0, pd1) = (u64::from(pdram.base), u64::from(pdram.base) + u64::from(pdram.bytes));
        let mut big = Vec::new();
        let mut small = Vec::new();
        for b in &map.banks {
            let e = extent(b)?;
            if u64::from(e.mcu) >= pd0 && u64::from(e.mcu) + u64::from(e.bytes) <= pd1 {
                big.push(e);
            } else {
                small.push(e);
            }
        }
        big.sort_by_key(|e| e.mcu);
        small.sort_by_key(|e| e.mcu);
        let big_mcu = run(&big, "big")?;
        let small_mcu = run(&small, "small")?;
        if boot.base < small_mcu.0 || u64::from(boot.base) + u64::from(boot.bytes) > u64::from(small_mcu.1) {
            return Err(refuse(format!(
                "the boot window 0x{:08X} is not in the small banks (0x{:08X}..0x{:08X})",
                boot.base, small_mcu.0, small_mcu.1
            )));
        }
        if map.flash.dsp.is_none() {
            return Err(refuse("the flash window's DSP address is not known"));
        }
        Ok(Plan {
            map,
            pdram,
            boot,
            big,
            big_mcu,
            small,
            small_mcu,
        })
    }

    /// The plan with the API RAM's DSP-addressed window `bytes` long, as the DSP program's mailbox layout sizes it (the
    /// die's fact is the first layout's size).
    #[must_use]
    pub fn with_api_bytes(mut self, bytes: u32) -> Plan {
        if let Some(w) = self.map.api_ram.iter_mut().find(|w| w.dsp.is_some()) {
            w.bytes = bytes;
        }
        self
    }

    /// The size of the small banks' store.
    #[must_use]
    pub const fn small_bytes(&self) -> u32 {
        self.small_mcu.1 - self.small_mcu.0
    }

    /// The MCU's own part of its PDRAM as `(base, size)` regions, ascending, each power-of-two sized and aligned for
    /// the ARM's fetch window.
    #[must_use]
    pub fn pdram_pieces(&self) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        let end = u64::from(self.pdram.base) + u64::from(self.pdram.bytes);
        for (lo, hi) in [
            (u64::from(self.pdram.base), u64::from(self.big_mcu.0)),
            (u64::from(self.big_mcu.1), end),
        ] {
            let mut a = lo;
            while a < hi {
                // the largest power of two that `a` is aligned to and that fits
                let align = if a == 0 { 1u64 << 63 } else { 1u64 << a.trailing_zeros() };
                let mut size = align.min(1u64 << (63 - (hi - a).leading_zeros()));
                while size > hi - a {
                    size >>= 1;
                }
                out.push((a as u32, size as u32));
                a += size;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    //! The layout's rules on synthetic windows; each node tests its registered boards.

    use alloc::vec;

    use super::*;

    fn bank(number: u8, dsp: u32, mcu: u32, bytes: u32) -> DspBankFacts {
        DspBankFacts {
            number,
            dsp,
            mcu,
            bytes,
        }
    }

    #[test]
    fn a_table_window_is_taken_to_its_whole_bank() {
        // the table points 256 bytes into a bank of 8 KiB and one of 64 KiB (banks 3 and 8)
        let e = extent(&bank(3, 0x04_0100, 0x007F_8100, 0x1F00)).unwrap();
        assert_eq!((e.dsp, e.mcu, e.bytes), (0x04_0000, 0x007F_8000, 0x2000));
        let e = extent(&bank(8, 0x40_0100, 0x000F_0100, 0xFF00)).unwrap();
        assert_eq!((e.dsp, e.mcu, e.bytes), (0x40_0000, 0x000F_0000, 0x1_0000));
        let e = extent(&bank(2, 0x42_0000, 0x000C_0000, 0x2_0000)).unwrap();
        assert_eq!((e.dsp, e.mcu, e.bytes), (0x42_0000, 0x000C_0000, 0x2_0000));
        // refused: the two sides disagree on where the window starts in its bank; a window short of the bank's end
        assert!(extent(&bank(3, 0x04_0100, 0x007F_8200, 0x1F00)).is_err());
        assert!(extent(&bank(3, 0x04_0100, 0x007F_8100, 0x1E00)).is_err());
        assert!(extent(&bank(3, 0x04_0000, 0x007F_8000, 0)).is_err());
    }

    #[test]
    fn banks_must_be_one_run_on_the_mcu_s_side() {
        let a = extent(&bank(4, 0x04_2000, 0x007F_A000, 0x2000)).unwrap();
        let b = extent(&bank(5, 0x04_4000, 0x007F_C000, 0x2000)).unwrap();
        let c = extent(&bank(6, 0x04_6000, 0x007F_E000, 0x2000)).unwrap();
        assert_eq!(run(&[a, b, c], "small").unwrap(), (0x007F_A000, 0x0080_0000));
        assert!(run(&[a, c], "small").is_err(), "a gap");
        assert!(run(&[], "small").is_err(), "none");
    }

    #[test]
    fn the_mcu_s_own_pdram_falls_in_aligned_power_of_two_pieces() {
        let plan = |lo: u32, hi: u32| Plan {
            map: Lead3Map {
                iram_words: 0x1_0000,
                banks: vec![],
                bank_moves: vec![],
                api_ram: vec![],
                rhea: RheaFacts {
                    mcu_base: 0x0600_0000,
                    scale: 2,
                    ports: 0x1_0000,
                },
                flash: DspWin {
                    dsp: Some(0x80_0000),
                    mcu: 0x0100_0000,
                    bytes: 0x80_0000,
                },
            },
            pdram: MemWin {
                base: 0,
                bytes: 0x10_0000,
            },
            boot: MemWin {
                base: 0x007F_FF00,
                bytes: 0x100,
            },
            big: vec![],
            big_mcu: (lo, hi),
            small: vec![],
            small_mcu: (0x007F_8000, 0x0080_0000),
        };
        // the big banks at the top 256 KiB
        assert_eq!(
            plan(0xC_0000, 0x10_0000).pdram_pieces(),
            [(0, 0x8_0000), (0x8_0000, 0x4_0000)]
        );
        // a run in the middle leaves two parts, each in pieces
        assert_eq!(
            plan(0x4_0000, 0x6_0000).pdram_pieces(),
            [(0, 0x4_0000), (0x6_0000, 0x2_0000), (0x8_0000, 0x8_0000)]
        );
        assert_eq!(plan(0xC_0000, 0x10_0000).small_bytes(), 0x8000);
    }
}
