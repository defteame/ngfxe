// SPDX-License-Identifier: MPL-2.0

//! Nets: interrupt, reset, power and GPIO lines.
//!
//! Controllers are devices with input nets and output nets; a processor's interrupt inputs are nets delivered through
//! [`Processor::set_irq_inputs`](crate::Processor::set_irq_inputs) as an [`IrqInputs`] mask. Net ids are the node's:
//! on UPP8M the CTSI's input net ids **are** its interrupt source ids (`0x000`–`0x017` FIQ, `0x400`–`0x443` IRQ).
//!
//! **An interrupt controller's inputs are command latches, not levels** (`docs/architecture/machine.md#effects`): a
//! device raises and lowers with commands ([`Effects::raise`](crate::Effects::raise),
//! [`Effects::lower`](crate::Effects::lower)), each applied as given.

use core::fmt;

/// A net of one node (a line: interrupt source, reset, power, GPIO).
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct NetId(pub u16);

impl fmt::Debug for NetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NetId({:#05x})", self.0)
    }
}

/// A processor's asserted interrupt inputs, one bit per input line (the ARM's nIRQ and nFIQ, a C55x's
/// `INTn`/`NMI`/`BERR`). The ISA crate assigns the bits: this shared type names no family's lines (the chip-names
/// rule).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Default)]
pub struct IrqInputs(pub u64);

impl IrqInputs {
    /// Nothing asserted.
    pub const NONE: IrqInputs = IrqInputs(0);

    /// Input line `n` (0..64) alone; `None` past 63.
    #[must_use]
    pub const fn line(n: u8) -> Option<IrqInputs> {
        if n < 64 { Some(IrqInputs(1 << n)) } else { None }
    }

    /// Whether any line of `lines` is asserted.
    #[must_use]
    pub const fn any(self, lines: IrqInputs) -> bool {
        self.0 & lines.0 != 0
    }

    /// Asserts or deasserts `lines`.
    pub fn set(&mut self, lines: IrqInputs, asserted: bool) {
        if asserted {
            self.0 |= lines.0;
        } else {
            self.0 &= !lines.0;
        }
    }
}

impl fmt::Debug for IrqInputs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "IrqInputs({:#b})", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn irq_inputs_are_a_mask() {
        let irq = IrqInputs::line(0).unwrap();
        let fiq = IrqInputs::line(1).unwrap();
        let mut m = IrqInputs::NONE;
        m.set(fiq, true);
        assert!(m.any(fiq) && !m.any(irq));
        m.set(irq, true);
        m.set(fiq, false);
        assert_eq!(m, irq);
        assert!(IrqInputs::line(64).is_none());
    }
}
