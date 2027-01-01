// SPDX-License-Identifier: MPL-2.0

//! Core variants: what the type fixes (endianness, MMU, system control coprocessor, regime lag).

use crate::cache::{Caches, NoCaches, Ti925tCaches};
use crate::cp::{Coprocessor, NoCoprocessor, Ti915tIds, Ti925tCp15};
use crate::mmu::{Mmu, NoMmu, PageMmu, SectionMmu};

/// The most instructions a variant's regime lag ([`CoreVariant::REGIME_LAG`]) may hold: the ARM9TDMI's two.
pub const REGIME_LAG_MAX: u8 = 2;

/// The byte order the core assembles fetched instruction words in.
///
/// Only the fetch path depends on it: data accesses pass values through [`crate::ArmBus`], whose implementation owns
/// the byte lanes (BE-32 on DCT-4). The fetch reads the region's backing directly, as mGBA's `LOAD_32`/`LOAD_16` macros
/// do (little-endian only in mGBA, the GBA's order).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Endian {
    /// BE-32 (word-invariant big-endian, the ARM7TDMI with BIGEND high): byte 0 is the most significant.
    Big,
    /// Little-endian.
    Little,
}

impl Endian {
    /// A word from four bytes in memory order.
    #[must_use]
    #[inline(always)]
    pub const fn word(self, b: [u8; 4]) -> u32 {
        match self {
            Self::Big => u32::from_be_bytes(b),
            Self::Little => u32::from_le_bytes(b),
        }
    }

    /// A halfword from two bytes in memory order.
    #[must_use]
    #[inline(always)]
    pub const fn half(self, b: [u8; 2]) -> u16 {
        match self {
            Self::Big => u16::from_be_bytes(b),
            Self::Little => u16::from_le_bytes(b),
        }
    }
}

/// A core variant: fixed in the type, so the hot path has no per-access branch on any of it.
pub trait CoreVariant: 'static {
    /// The fetch byte order.
    const ENDIAN: Endian;
    /// The regime lag: how many instructions after a control-register write that moves the fetch's translation run as a
    /// pipeline fetched them before it, under the old translation (the architecture core's rule:
    /// [`arch`](crate::arch)). 0, the default and every variant here but [`Ti915tLe`] and [`Ti925tPagesLe`], fetches
    /// each instruction as it executes; an ARM9TDMI's pipeline holds 2 \[D\]; at most [`REGIME_LAG_MAX`]. The mGBA core
    /// runs no variant with one.
    const REGIME_LAG: u8 = 0;
    /// The program status registers' bits an `MSR` writes, of the fields it names (the architecture core's rule:
    /// [`arch`](crate::arch)). Every bit, the default and every variant here but [`Ti915tLe`] and [`Ti925tPagesLe`],
    /// whose ARMv4T keeps only the bits the architecture defines for it, the flags N, Z, C and V, the masks I and F, T
    /// and the mode ([`PSR_ARMV4T`]). The mGBA core keeps its own masks.
    const PSR_BITS: u32 = u32::MAX;
    /// Whether a store multiple that writes its base back stores the base as it stood where it is in the list and not
    /// its lowest register, a value the manual leaves open (the architecture core's rule: [`arch`](crate::arch)).
    /// Every variant here but [`Ti925tPagesLe`] stores it as moved, the result SingleStepTests has for an ARM7TDMI. A
    /// translator's front end states the same for its guest. The mGBA core stores it as moved.
    const STORES_OLD_BASE: bool = false;
    /// The MMU.
    type Mmu: Mmu;
    /// The system control coprocessor (CP15), over the MMU it configures.
    type Cp15: Coprocessor<Self::Mmu>;
    /// The caches and the write buffer, for the time they cost ([`cache`](crate::cache)). Every variant here but
    /// [`Ti925tPagesLe`] has [`NoCaches`]: the fold of the memory a node states spreads their cost instead.
    type Caches: Caches;
}

/// The ARM7TDMI as DCT-4's UPP runs it (and MAD2's).
#[derive(Copy, Clone, Debug, Default)]
pub struct Arm7tdmiBe32;

impl CoreVariant for Arm7tdmiBe32 {
    const ENDIAN: Endian = Endian::Big;
    type Mmu = NoMmu;
    type Cp15 = NoCoprocessor;
    type Caches = NoCaches;
}

/// The ARM7TDMI with BIGEND low: the build SingleStepTests can judge.
#[derive(Copy, Clone, Debug, Default)]
pub struct Arm7tdmiLe;

impl CoreVariant for Arm7tdmiLe {
    const ENDIAN: Endian = Endian::Little;
    type Mmu = NoMmu;
    type Cp15 = NoCoprocessor;
    type Caches = NoCaches;
}

/// The TI925T ("ARM925T") as TIKU runs it (the 6230's main processor), on the architecture core
/// ([`Arm`](crate::Arm)). Its regime lag is 0, the machine as recorded: the 6230's software maps every megabyte onto
/// itself, so its MMU's switch fetches the same words either way \[D\].
#[derive(Copy, Clone, Debug, Default)]
pub struct Ti925tLe;

impl CoreVariant for Ti925tLe {
    const ENDIAN: Endian = Endian::Little;
    type Mmu = SectionMmu;
    type Cp15 = Ti925tCp15;
    type Caches = NoCaches;
}

/// The program status registers' bits ARMv4T defines: N, Z, C and V (31:28), I, F, T and the mode (7:0). The rest are
/// reserved; ARMv5TE adds Q at bit 27 \[D: the architecture manual's PSR layout\].
pub const PSR_ARMV4T: u32 = 0xF000_00FF;

/// TI's TI915T as the 7610 (RH-51, UPP_WD2 v3.2E) runs it, on the architecture core ([`Arm`](crate::Arm)): the
/// TI925T's CP15 with the die's own configuration ([`Ti915tIds`]: its identity, read on a retail unit \[C:hw\], and its
/// TLB lockdown kept), little-endian, and the regime lag of its ARM9TDMI pipeline, 2 \[D\]. Its program status
/// registers keep ARMv4T's bits alone ([`PSR_ARMV4T`]): the unit's core is ARMv4T without ARMv5 or its DSP extension
/// (CLZ and QADD are undefined on it \[C:hw: runs E0010, E0001\]), and a user-mode `MSR` that sets any of the flags
/// byte's reserved bits, 27 (ARMv5TE's Q), 26, 25 or 24, reads back with that bit clear \[C:hw: run E0001, 13 December
/// 2026\]. The regime lag stays 2: no recorded machine holds
/// it to 0, and phone software is known to rely on it (qembian, QEMU boards for Nokia's Symbian phones, found the
/// 6630's secure driver doing so \[R\]); whether the 7610's does is unknown \[U\]. TI names the same two instructions
/// for every ARM925T: they are in the pipeline already when an `MCR` changes the configuration (the OMAP5910's
/// erratum MPU_INST_1, SPRZ016F p. 37) \[C:doc\]. Its MMU is the page MMU: the 7610's
/// software builds coarse tables of small pages beside its sections \[C:fw\].
#[derive(Copy, Clone, Debug, Default)]
pub struct Ti915tLe;

impl CoreVariant for Ti915tLe {
    const ENDIAN: Endian = Endian::Little;
    const REGIME_LAG: u8 = 2;
    const PSR_BITS: u32 = PSR_ARMV4T;
    type Mmu = PageMmu;
    type Cp15 = Ti925tCp15<Ti915tIds>;
    type Caches = NoCaches;
}

/// The TI925T of the OMAP1510, the application engine of the two-node DCT-4 phones, on the architecture core
/// ([`Arm`](crate::Arm)): [`Ti925tLe`]'s core and CP15 with the page MMU, as Symbian OS maps its memory in coarse
/// tables of small pages beside sections \[C:fw\], and with [`Ti915tLe`]'s two statements of the same pipeline and
/// architecture version: the regime lag 2, and program status registers that keep ARMv4T's bits alone \[D\]. No
/// recorded machine holds it to [`Ti925tLe`]'s zero lag. Its caches and write buffer are modelled one line at a time
/// ([`Ti925tCaches`]), not as a fold. A store multiple stores its base as it stood: `STMIA r2!, {r1, r2}` in ARM state
/// on a retail RA-2, alike in three runs \[C:hw\]; Thumb state, not measured, is taken as the same \[S\].
#[derive(Copy, Clone, Debug, Default)]
pub struct Ti925tPagesLe;

impl CoreVariant for Ti925tPagesLe {
    const ENDIAN: Endian = Endian::Little;
    const REGIME_LAG: u8 = 2;
    const PSR_BITS: u32 = PSR_ARMV4T;
    const STORES_OLD_BASE: bool = true;
    type Mmu = PageMmu;
    type Cp15 = Ti925tCp15;
    type Caches = Ti925tCaches;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_variants_with_a_regime_lag_are_the_two_with_no_recorded_machine() {
        // a regime lag is a die's statement: the TI915T and the OMAP1510's TI925T state their pipeline's two, with no
        // recorded machine to keep; every other variant here fetches as it executes
        const {
            assert!(Arm7tdmiBe32::REGIME_LAG == 0);
            assert!(Arm7tdmiLe::REGIME_LAG == 0);
            assert!(Ti925tLe::REGIME_LAG == 0);
            assert!(Ti915tLe::REGIME_LAG == REGIME_LAG_MAX);
            assert!(Ti925tPagesLe::REGIME_LAG == REGIME_LAG_MAX);
        };
    }

    #[test]
    fn the_omap1510_s_core_alone_stores_an_old_base() {
        // the one measured; the others keep the result their recorded machines ran with
        const {
            assert!(!Arm7tdmiBe32::STORES_OLD_BASE);
            assert!(!Arm7tdmiLe::STORES_OLD_BASE);
            assert!(!Ti925tLe::STORES_OLD_BASE);
            assert!(!Ti915tLe::STORES_OLD_BASE);
            assert!(Ti925tPagesLe::STORES_OLD_BASE);
        };
    }
}
