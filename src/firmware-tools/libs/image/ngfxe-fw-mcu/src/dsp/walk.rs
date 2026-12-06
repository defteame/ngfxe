// SPDX-License-Identifier: MPL-2.0

//! What the two C55x walkers share, the UPP's reset handler's ([`super::boot`]) and TIKU's loaders'
//! ([`crate::tiku::dsp::load`]): a value known or not, the register field, a register read as a signed number, the
//! shift, and the registers both track ([`Regs`]) with their pages, their MMRs and the condition field. Each walker
//! keeps its own memory, flow, operand addressing, MMR writes and instruction forms, and the registers only it tracks:
//! they differ in what they accept (the AR modes, an absolute operand under a port qualifier, a negative value refused
//! or sign-extended).

/// A value, known or not.
pub(crate) type V = Option<u64>;

/// The 40-bit accumulator mask.
pub(crate) const AC_MASK: u64 = 0xFF_FFFF_FFFF;

/// A 4-bit register field (`FSSS`/`FDDD`): AC0–3, T0–3, AR0–7.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Reg {
    Ac(usize),
    T(usize),
    Ar(usize),
}

/// The register a 4-bit field names.
pub(crate) fn reg(v: u32) -> Reg {
    match v & 15 {
        n @ 0..=3 => Reg::Ac(n as usize),
        n @ 4..=7 => Reg::T((n & 3) as usize),
        n => Reg::Ar((n & 7) as usize),
    }
}

/// A register's value as a signed number, for a condition: an accumulator's 40 bits, any other register's 16.
pub(crate) fn signed(r: Reg, v: u64) -> i64 {
    match r {
        Reg::Ac(_) => {
            let x = v & AC_MASK;
            if (x >> 39) & 1 == 1 {
                (x | !AC_MASK) as i64
            } else {
                x as i64
            }
        }
        _ => i64::from(v as u16 as i16),
    }
}

/// A shift of `v` by `n` places (left when positive), logical within `bits` bits, or arithmetic.
pub(crate) fn shift(v: u64, n: i32, bits: u32, arith: bool) -> u64 {
    let mask = if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits).wrapping_sub(1)
    };
    let v = v & mask;
    if n >= 0 {
        v.checked_shl(n as u32).unwrap_or(0) & mask
    } else {
        let k = n.unsigned_abs();
        if arith {
            let s = 64u32.saturating_sub(bits);
            let signed = ((v << s) as i64) >> s;
            (signed.checked_shr(k).unwrap_or(if signed < 0 { -1 } else { 0 }) as u64) & mask
        } else {
            v.checked_shr(k).unwrap_or(0)
        }
    }
}

/// The registers both walkers track.
#[derive(Clone, Debug, Default)]
pub(crate) struct Regs {
    pub(crate) ar: [V; 8],
    pub(crate) t: [V; 4],
    pub(crate) ac: [V; 4],
    pub(crate) csr: V,
    pub(crate) dph: V,
    pub(crate) mdp05: V,
    pub(crate) mdp67: V,
    pub(crate) tc: [Option<bool>; 2],
}

impl Regs {
    /// The page of an AR-indirect data address through ARn: `MDP05` for AR0–AR5, `MDP67` for AR6–AR7.
    pub(crate) fn page(&self, n: usize) -> V {
        if n < 6 { self.mdp05 } else { self.mdp67 }
    }

    pub(crate) fn get(&self, r: Reg) -> V {
        match r {
            Reg::Ac(n) => self.ac.get(n).copied().flatten(),
            Reg::T(n) => self.t.get(n).copied().flatten(),
            Reg::Ar(n) => self.ar.get(n).copied().flatten(),
        }
    }

    /// Writes a register: 40 bits into an accumulator, 16 into any other.
    pub(crate) fn set(&mut self, r: Reg, v: V) {
        match r {
            Reg::Ac(n) => {
                if let Some(x) = self.ac.get_mut(n) {
                    *x = v.map(|y| y & AC_MASK);
                }
            }
            Reg::T(n) => {
                if let Some(x) = self.t.get_mut(n) {
                    *x = v.map(|y| y & 0xFFFF);
                }
            }
            Reg::Ar(n) => {
                if let Some(x) = self.ar.get_mut(n) {
                    *x = v.map(|y| y & 0xFFFF);
                }
            }
        }
    }

    /// An MMR's value, for the registers held here (an accumulator by its three parts).
    pub(crate) fn mmr_read(&self, a: u8) -> V {
        let ac = |n: usize, shift: u32| self.ac.get(n).copied().flatten().map(|v| (v >> shift) & 0xFFFF);
        match a {
            0x08 => ac(0, 0),
            0x09 => ac(0, 16),
            0x0A => ac(0, 32),
            0x0B => ac(1, 0),
            0x0C => ac(1, 16),
            0x0D => ac(1, 32),
            0x0E => self.t.get(3).copied().flatten(),
            0x10..=0x17 => self.ar.get(usize::from(a & 7)).copied().flatten(),
            0x20..=0x23 => self.t.get(usize::from(a & 3)).copied().flatten(),
            0x24 => ac(2, 0),
            0x25 => ac(2, 16),
            0x26 => ac(2, 32),
            0x28 => ac(3, 0),
            0x29 => ac(3, 16),
            0x2A => ac(3, 32),
            0x2B => self.dph,
            0x2C => self.mdp05,
            0x2D => self.mdp67,
            0x3B => self.csr,
            _ => None,
        }
    }

    /// A condition's truth, if the walk knows it (SPRU374G's condition field: `ACx`, `Tx`, `ARx` against zero, the
    /// test bits and their combinations; overflow and carry unknown).
    pub(crate) fn cond(&self, c: u32) -> Option<bool> {
        let c = c & 0x7F;
        let low = c & 15;
        let tc1 = self.tc.first().copied().flatten();
        let tc2 = self.tc.get(1).copied().flatten();
        match c >> 4 {
            g @ 0..=5 => {
                let r = reg(low);
                let v = signed(r, self.get(r)?);
                Some(match g {
                    0 => v == 0,
                    1 => v != 0,
                    2 => v < 0,
                    3 => v <= 0,
                    4 => v > 0,
                    _ => v >= 0,
                })
            }
            6 => match low {
                4 => tc1,
                5 => tc2,
                8 => Some(tc1? && tc2?),
                9 => Some(tc1? && !tc2?),
                10 => Some(!tc1? && tc2?),
                11 => Some(!tc1? && !tc2?),
                _ => None,
            },
            _ => match low {
                4 => tc1.map(|b| !b),
                5 => tc2.map(|b| !b),
                8 => Some(tc1? || tc2?),
                9 => Some(tc1? || !tc2?),
                10 => Some(!tc1? || tc2?),
                11 => Some(!tc1? || !tc2?),
                12 => Some(tc1? ^ tc2?),
                13 => Some(tc1? ^ !tc2?),
                14 => Some(!tc1? ^ tc2?),
                15 => Some(!tc1? ^ !tc2?),
                _ => None,
            },
        }
    }
}
