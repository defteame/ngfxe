// SPDX-License-Identifier: MPL-2.0

//! The fidelity ladder and a model's place on it: the debt register's row (`device`, `rung`, `target`), which every
//! device model declares, whether it sits on a bus or not (`docs/reference/known-limitations.md#the-table`).

/// The fidelity ladder, ordered from inert to cycle-accurate.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[repr(u8)]
pub enum Rung {
    /// Decodes, answers a constant, logs.
    L0 = 0,
    /// Transaction-correct.
    L1 = 1,
    /// Plus plausible timing.
    L2 = 2,
    /// Cycle-accurate.
    L3 = 3,
}

/// A model's declared fidelity: the rung it stands on and the rung it must reach.
///
/// Each model declares one as a literal constant,
/// `const FIDELITY: Fidelity = Fidelity { device: "cbus", rung: Rung::L1, target: Rung::L2 };`.
/// `cargo xtask check-debt` reads these literals in each crate's `src/`: a model below its target needs a row keyed
/// `<crate>::<device>` in the fidelity register (`docs/reference/known-limitations.md#the-table`) with the same rungs.
/// The checker accepts only the literal, so a declaration is never built by a function.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Fidelity {
    /// The device's name: the register row's key.
    pub device: &'static str,
    /// The rung the model stands on.
    pub rung: Rung,
    /// The rung it must reach.
    pub target: Rung,
}

impl Fidelity {
    /// Whether the model is below its target (fidelity debt, which needs its register row).
    #[must_use]
    pub const fn in_debt(&self) -> bool {
        (self.rung as u8) < (self.target as u8)
    }
}
