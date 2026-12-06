// SPDX-License-Identifier: MPL-2.0

//! Core variants: what the type fixes (endianness, MMU, system control coprocessor).

use crate::cp::{Coprocessor, NoCoprocessor, Ti925tCp15};
use crate::mmu::{Mmu, NoMmu, SectionMmu};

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
    /// The MMU.
    type Mmu: Mmu;
    /// The system control coprocessor (CP15), over the MMU it configures.
    type Cp15: Coprocessor<Self::Mmu>;
}

/// The ARM7TDMI as DCT-4's UPP runs it (and MAD2's).
#[derive(Copy, Clone, Debug, Default)]
pub struct Arm7tdmiBe32;

impl CoreVariant for Arm7tdmiBe32 {
    const ENDIAN: Endian = Endian::Big;
    type Mmu = NoMmu;
    type Cp15 = NoCoprocessor;
}

/// The ARM7TDMI with BIGEND low: the build SingleStepTests can judge.
#[derive(Copy, Clone, Debug, Default)]
pub struct Arm7tdmiLe;

impl CoreVariant for Arm7tdmiLe {
    const ENDIAN: Endian = Endian::Little;
    type Mmu = NoMmu;
    type Cp15 = NoCoprocessor;
}

/// The TI925T ("ARM925T") as TIKU runs it (the 6230's main processor), on the architecture core
/// ([`Arm`](crate::Arm)).
#[derive(Copy, Clone, Debug, Default)]
pub struct Ti925tLe;

impl CoreVariant for Ti925tLe {
    const ENDIAN: Endian = Endian::Little;
    type Mmu = SectionMmu;
    type Cp15 = Ti925tCp15;
}
