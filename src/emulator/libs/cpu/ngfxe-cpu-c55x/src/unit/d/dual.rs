// SPDX-License-Identifier: MPL-2.0

//! The D unit's dual and coefficient memory operands (`Xmem`, `Ymem`, `Cmem`), which the address engine forms
//! ([`ea::dual`], [`ea::dual_cmem`]) by the row's bus usage ([`ea::dual_kind`]) and by [`ea`]'s addressing rules.
//!
//! The operands are SPRU374G Table 6-2's (p. 6-20: `XXX MMM`, `YYY MMM`, `mm`) and §3.4.2/§3.4.4's (Tables 3-7, 3-9)
//! \[C:doc\], all 16-bit words in the D unit's rows.

use crate::bus::C55xBus;
use crate::exec::{Ea, Exec};
use crate::predecode::Op;
use crate::stop::Stop;
use crate::unit::ea::{self, Size};

/// The operands a dual row reads or writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DualOperands {
    /// `Xmem`.
    pub(crate) x: Ea,
    /// `Ymem`.
    pub(crate) y: Ea,
    /// `Cmem`, when the row has one.
    pub(crate) c: Option<Ea>,
}

/// The dual operands of `op` (fields `m`, `n` and, when `with_c`, `c`), their pointers modified.
///
/// # Errors
/// The engine's ([`ea::dual`], [`ea::dual_cmem`]).
#[inline(always)]
pub(crate) fn operands<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    op: &Op<B>,
    with_c: bool,
) -> Result<DualOperands, Stop> {
    let kind = ea::dual_kind(op.row);
    if with_c {
        let (xe, ye, ce) = ea::dual_cmem(x, op, Size::Word, kind, Size::Word)?;
        Ok(DualOperands {
            x: xe,
            y: ye,
            c: Some(ce),
        })
    } else {
        let (xe, ye) = ea::dual(x, op, Size::Word, kind)?;
        Ok(DualOperands { x: xe, y: ye, c: None })
    }
}
