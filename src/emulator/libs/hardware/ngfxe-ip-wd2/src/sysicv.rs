// SPDX-License-Identifier: MPL-2.0

//! WD2's interrupt controllers in its system page: the IRQ controller at [`IRQ_BASE`] and the FIQ controller at
//! [`FIQ_BASE`] on the 7610's die, three banks of `0x40` each, 93 sources a side \[C:fw: the 7610's 4.0421.4, its
//! kernel's 186 interrupt names, `IrqTimer0` to `IrqRTCWBStatus` and `FiqTimer0` to `FiqRTCWBStatus`\]. One model serves
//! both ([`SysIcv`]). TIKU's die keeps banks of the same stride with more registers and another meaning at `+0x14`
//! ([`crate::icv`], which this module does not change).
//!
//! What the 7610's 4.0421.4 does with them \[C:fw\]:
//!
//! - Each bank has four words: `ENABLE` (`+0x08`), `DISABLE` (`+0x0C`), `ATTN` (`+0x10`) and `SOURCE` (`+0x14`). No code
//!   of the build reaches another word of a bank \[C:fw negative: the register census, computed offsets followed\]. The
//!   names of the first three are TIKU's register rows' at the same offsets, whose use agrees \[D\]; `SOURCE` is named
//!   here for its use \[D\].
//! - The kernel enables source `n` by writing bit `n mod 32` to bank `n / 32`'s `ENABLE` and disables it through
//!   `DISABLE` (its helpers at `0x5031C06C` and `0x5031C0C4`, the FIQ side's at `0x5031C190` and `0x5031C1E8`).
//! - Its IRQ dispatcher (`0x5031A194`) reads bank 0's `SOURCE`: a value `k` other than 0 is bank 0's source `k - 1`;
//!   with 0 it reads bank 1's and then bank 2's, adding 32 and 64. It serves that source's vector and reads again,
//!   until all three read 0. Its FIQ dispatcher (`0x5031A2B4`) does the same on the FIQ side. So `SOURCE` is the number,
//!   plus one, of a source of the bank that requests and is enabled, and 0 for none. It never names a disabled source
//!   \[D: the dispatcher would not end its loop, its path for a source with no handler disabling a source already
//!   disabled\]. Which source it names while several request is the lowest-numbered \[S: the hardware's order is not
//!   read\].
//! - Neither dispatcher, nor any handler read, writes the controller to acknowledge: a source's request falls at the
//!   source (the tick's handler writes its timer's `STATE`, the boot's handler disables the source). So every line is a
//!   level: a source requests while its line is high \[D\]. Reading `SOURCE` changes nothing \[D: the cellular software
//!   reads all six banks' `SOURCE` in its sleep path (`0x528A373C`-`0x528A3778`), where a read that took a request
//!   away would lose it\].
//! - `ATTN` is a bank's requests that are enabled \[D: the cellular software tests all three banks' `ATTN` for any
//!   interrupt before it sleeps (`0x52A5ECE0`), where a disabled source's request would keep it awake for good; TIKU's
//!   word at the offset is its requests and enables\].
//! - The controller's line towards the core is high while a bank's `ATTN` is non-zero. Its reset disables every source
//!   \[S: the reset values are not read\]; the lines' levels are the sources'.
//!
//! The node's wiring says which source drives which (bank, bit): the source numbers are the kernel's name order, the
//! same on both sides, so a source's line enters both controllers at the same bit and each side's enables decide.

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};
use ngfxe_emu_state::Visit;

pub use crate::icv::NoSuchLine;

/// The IRQ controller's base on the 7610's die: its system page's `+0x100` \[C:fw\].
pub const IRQ_BASE: u32 = 0x0C12_0100;
/// The FIQ controller's base: the system page's `+0x1C0` \[C:fw\].
pub const FIQ_BASE: u32 = 0x0C12_01C0;
/// A controller's banks \[C:fw: the dispatchers read three\].
pub const BANKS: usize = 3;
/// A bank's stride \[C:fw\].
pub const BANK: u32 = 0x40;
/// A controller's window: its three banks \[C:fw\].
pub const SIZE: u32 = BANK * BANKS as u32;
/// The sources a side: the kernel's names \[C:fw\].
pub const SOURCES: u32 = 93;

/// The words' offsets within a bank.
pub mod reg {
    /// `ENABLE`: a write sets its bits among the bank's enables.
    pub const ENABLE: u32 = 0x08;
    /// `DISABLE`: a write clears its bits among the enables.
    pub const DISABLE: u32 = 0x0C;
    /// `ATTN`: the bank's requests that are enabled.
    pub const ATTN: u32 = 0x10;
    /// `SOURCE`: the number of the lowest such request, plus one; 0 for none.
    pub const SOURCE: u32 = 0x14;
}

/// One controller. Its fields are its section's, in order.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
#[schema(prefix = "i->")]
pub struct SysIcv {
    /// Each bank's enables: 1 = enabled.
    #[state]
    pub enable: [u32; BANKS],
    /// Each bank's lines: 1 = high, the source requesting.
    #[state]
    pub input: [u32; BANKS],
    /// Raises of a line that was low.
    #[state]
    pub n_raises: u64,
    /// Reads of `SOURCE` that named a source.
    #[state]
    pub n_served: u64,
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf, one copy per instance (`wd2.sysicv.irq`, `wd2.sysicv.fiq` on WD2's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("sysicv", STATE_VERSION);

impl Default for SysIcv {
    fn default() -> Self {
        SysIcv::new()
    }
}

impl SysIcv {
    /// A controller at its reset, every line low.
    #[must_use]
    pub const fn new() -> SysIcv {
        SysIcv {
            enable: [0; BANKS],
            input: [0; BANKS],
            n_raises: 0,
            n_served: 0,
        }
    }

    /// The reset: every source disabled; the lines' levels and the counts kept.
    pub fn reset_state(&mut self) {
        self.enable = [0; BANKS];
    }

    /// A bank's `ATTN`: its requests that are enabled; 0 past the last bank.
    #[must_use]
    pub const fn attn(&self, bank: usize) -> u32 {
        if bank < BANKS {
            self.input[bank] & self.enable[bank]
        } else {
            0
        }
    }

    /// A bank's `SOURCE`: the number of its lowest request that is enabled, plus one; 0 for none.
    #[must_use]
    pub const fn source(&self, bank: usize) -> u32 {
        let a = self.attn(bank);
        if a == 0 { 0 } else { a.trailing_zeros() + 1 }
    }

    /// The controller's line towards the core: a bank's `ATTN` non-zero.
    #[must_use]
    pub fn line(&self) -> bool {
        (0..BANKS).any(|b| self.attn(b) != 0)
    }

    fn check(bank: u32, bit: u32) -> Result<usize, NoSuchLine> {
        if (bank as usize) < BANKS && bit < 32 && bank * 32 + bit < SOURCES {
            Ok(bank as usize)
        } else {
            Err(NoSuchLine { bank, bit })
        }
    }

    /// A source's line goes high: it requests while it stays high.
    ///
    /// # Errors
    ///
    /// [`NoSuchLine`] for a source the controller lacks (a bank past the third, a bit past the 93rd source): nothing
    /// changes.
    pub fn raise(&mut self, bank: u32, bit: u32) -> Result<(), NoSuchLine> {
        let b = Self::check(bank, bit)?;
        let m = 1u32 << bit;
        if self.input[b] & m == 0 {
            self.input[b] |= m;
            self.n_raises = self.n_raises.wrapping_add(1);
        }
        Ok(())
    }

    /// A source's line goes low: its request with it. A source the controller lacks is ignored.
    pub fn lower(&mut self, bank: u32, bit: u32) {
        if let Ok(b) = Self::check(bank, bit) {
            self.input[b] &= !(1u32 << bit);
        }
    }

    fn bank_of(off: u32) -> usize {
        (off / BANK) as usize % BANKS
    }

    fn enable_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.enable[Self::bank_of(a.off)] |= v;
    }

    fn disable_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.enable[Self::bank_of(a.off)] &= !v;
    }

    fn attn_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.attn(Self::bank_of(a.off))
    }

    fn source_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        let s = self.source(Self::bank_of(a.off));
        if s != 0 {
            self.n_served = self.n_served.wrapping_add(1);
        }
        s
    }
}

regs! {
    /// A controller's words, TIKU's register rows' names by offset but `SOURCE`, named for its use; the instance
    /// supplies the controller's (`ICV`, `FICV`). Any other word of a bank is the discovery hook's.
    pub const REGS: RegTable<SysIcv> = "ICV" {
        0x0008 "[0].ENABLE"   L2 off w(SysIcv::enable_wr);
        0x000C "[0].DISABLE"  L2 off w(SysIcv::disable_wr);
        0x0010 "[0].ATTN"     L1 off r(SysIcv::attn_rd);
        0x0014 "[0].SOURCE"   L1 off r(SysIcv::source_rd);
        0x0048 "[1].ENABLE"   L2 off w(SysIcv::enable_wr);
        0x004C "[1].DISABLE"  L2 off w(SysIcv::disable_wr);
        0x0050 "[1].ATTN"     L1 off r(SysIcv::attn_rd);
        0x0054 "[1].SOURCE"   L1 off r(SysIcv::source_rd);
        0x0088 "[2].ENABLE"   L2 off w(SysIcv::enable_wr);
        0x008C "[2].DISABLE"  L2 off w(SysIcv::disable_wr);
        0x0090 "[2].ATTN"     L1 off r(SysIcv::attn_rd);
        0x0094 "[2].SOURCE"   L1 off r(SysIcv::source_rd);
    }
}

impl Device for SysIcv {
    // Its known-limitations row is `ngfxe-ip-wd2::sysicv`.
    const FIDELITY: Fidelity = Fidelity {
        device: "sysicv",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    /// Side-effect free: `ATTN` and `SOURCE`; 0 for the write-only words and anything else.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        if off >= SIZE {
            return Some(0);
        }
        let b = Self::bank_of(off);
        Some(match off % BANK {
            reg::ATTN => self.attn(b),
            reg::SOURCE => self.source(b),
            _ => 0,
        })
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}
