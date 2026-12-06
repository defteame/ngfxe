// SPDX-License-Identifier: MPL-2.0

//! The loop context's layout ([`super::Regs::loop_ctx`], CFCT's form: SPRU371F Table 2-11) \[C:doc\]: bit 7 a single
//! repeat active, bit 6 a conditional one, bits 5–4 reserved, bits 3–0 the block-repeat code ([`Levels`]). The core's
//! repeats and the translator (`ngfxe-xlat-c55x`) use this module, the only copy of Table 2-11.

use crate::stop::Stop;

/// Bit 7: a single repeat is active.
pub const SINGLE: u8 = 0x80;
/// Bit 6: the single repeat is conditional (`RPTCC`).
pub const COND: u8 = 0x40;
/// Bits 3–0: the block-repeat code.
pub const BLOCK: u8 = 0x0F;

/// How a block-repeat level runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `RPTB`: fetched through the queue on every iteration.
    External,
    /// `RPTBLOCAL`: run from the queue.
    Local,
}

/// The two block-repeat levels, from and to the context's block-repeat code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Levels {
    /// Level 0, the outer loop.
    pub l0: Option<Kind>,
    /// Level 1, the loop inside level 0's.
    pub l1: Option<Kind>,
}

impl Levels {
    /// The levels of loop context `ctx` (its [`BLOCK`] bits).
    ///
    /// # Errors
    /// [`Stop::Invalid`] for a code Table 2-11 reserves.
    pub const fn of(ctx: u8) -> Result<Levels, Stop> {
        use Kind::{External as E, Local as L};
        let (l0, l1) = match ctx & BLOCK {
            0 => (None, None),
            2 => (Some(E), None),
            3 => (Some(L), None),
            7 => (Some(E), Some(E)),
            8 => (Some(E), Some(L)),
            9 => (Some(L), Some(L)),
            _ => {
                return Err(Stop::Invalid(
                    "a block-repeat code SPRU371F Table 2-11 reserves in the loop context",
                ));
            }
        };
        Ok(Levels { l0, l1 })
    }

    /// The block-repeat code of the levels.
    ///
    /// # Errors
    /// [`Stop::Invalid`] for levels Table 2-11 has no code for: an external loop inside a local one, level 1 without
    /// level 0.
    pub const fn code(self) -> Result<u8, Stop> {
        use Kind::{External as E, Local as L};
        Ok(match (self.l0, self.l1) {
            (None, None) => 0,
            (Some(E), None) => 2,
            (Some(L), None) => 3,
            (Some(E), Some(E)) => 7,
            (Some(E), Some(L)) => 8,
            (Some(L), Some(L)) => 9,
            (Some(L), Some(E)) => {
                return Err(Stop::Invalid(
                    "an RPTB inside an RPTBLOCAL: Table 2-11 has no loop-context code for it",
                ));
            }
            (None, Some(_)) => return Err(Stop::Invalid("a level-1 block repeat without level 0")),
        })
    }

    /// The innermost active level and how it runs.
    #[must_use]
    pub const fn innermost(self) -> Option<(usize, Kind)> {
        match (self.l0, self.l1) {
            (_, Some(k)) => Some((1, k)),
            (Some(k), None) => Some((0, k)),
            (None, None) => None,
        }
    }

    /// The levels once the innermost active one has ended.
    #[must_use]
    pub const fn end_innermost(self) -> Levels {
        match self.l1 {
            Some(_) => Levels { l0: self.l0, l1: None },
            None => Levels { l0: None, l1: None },
        }
    }

    /// Sets up a block repeat of `kind` (`RPTB`, `RPTBLOCAL` with C54CM = 0) at the first free level; returns that
    /// level and the new levels.
    ///
    /// # Errors
    /// [`Stop::Invalid`] for a third level (two nest at most, SPRU371F §2.9.2).
    pub const fn push(self, kind: Kind) -> Result<(u8, Levels), Stop> {
        match (self.l0, self.l1) {
            (None, _) => Ok((0, Levels { l0: Some(kind), ..self })),
            (Some(_), None) => Ok((1, Levels { l1: Some(kind), ..self })),
            _ => Err(Stop::Invalid(
                "a third block-repeat level (two nest at most, SPRU371F §2.9.2)",
            )),
        }
    }

    /// The level whose loop the instruction buffer queue holds: the outermost local one (`RPTBLOCAL`'s), if any.
    #[must_use]
    pub const fn local(self) -> Option<usize> {
        match (self.l0, self.l1) {
            (Some(Kind::Local), _) => Some(0),
            (_, Some(Kind::Local)) => Some(1),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BLOCK, Kind, Levels};

    /// Every code Table 2-11 assigns reads back as itself, and every other is refused.
    #[test]
    fn the_codes_read_back() {
        for ctx in 0..=u8::MAX {
            match Levels::of(ctx) {
                Ok(lv) => {
                    assert!(matches!(ctx & BLOCK, 0 | 2 | 3 | 7 | 8 | 9), "{ctx:#x}");
                    assert_eq!(lv.code(), Ok(ctx & BLOCK));
                }
                Err(_) => assert!(!matches!(ctx & BLOCK, 0 | 2 | 3 | 7 | 8 | 9), "{ctx:#x}"),
            }
        }
    }

    /// A level pushed and then ended leaves the levels as they were; a third is refused.
    #[test]
    fn a_pushed_level_ends_innermost() {
        for code in [0, 2, 3] {
            let lv = Levels::of(code).unwrap();
            for kind in [Kind::External, Kind::Local] {
                let (level, with) = lv.push(kind).unwrap();
                assert_eq!(with.innermost(), Some((usize::from(level), kind)));
                assert_eq!(with.end_innermost(), lv, "code {code}, {kind:?}");
            }
        }
        for code in [7, 8, 9] {
            assert!(Levels::of(code).unwrap().push(Kind::Local).is_err());
        }
    }
}
