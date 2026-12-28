// SPDX-License-Identifier: MPL-2.0

//! TI's hardware extensions (`copr()`, SPRU098): the core's side of a coprocessor beside the D unit. A bundle that
//! holds one of the extensions' encodings is one operation (`ngfxe_isa_c55x::copr`): the core forms the qualified
//! instruction's addresses and reads its operands as that instruction would, hands them to the bus's coprocessor
//! ([`C55xBus::copr`]) with the code, and writes back what it returns; the 24-bit form's store runs beside it as a
//! parallel pair's member (`dbl(Lmem) = ACz`, ACz as the pair began) \[C: SPRU098 §1; R: EP 0 992 895 A1\].
//!
//! The qualified instruction's own operation does not run, and nothing else of the extensions is the core's: which
//! accumulator bits a result fills, and whether a code does anything, are the coprocessor's. No status bit changes
//! \[S: SPRU098 has the results "transferred to accumulators", no flag named\]. An arrangement outside the data flows
//! executes as a no-operation (EP 0 992 895 A1 \[R\]): no address formed, no access, no write.
//!
//! A bus with no coprocessor (the default, every die but the TIKU's A-DSP and the OMAP1510's DSP) answers `None`, and
//! the core stops ([`Stop::Copr`]) at any of the three encodings: an emulated core never runs a coprocessor it does not
//! have. Both of the core's models run them the same (the delta register's `R2-COPR`).
//!
//! The data flows, with the fields that name their operands (`ngfxe_isa_c55x::copr::Shape`):
//!
//! | Flow | ACx, ACy | Memory read |
//! |---|---|---|
//! | `Xy` (`MACM … >> #16`) | `ss`, `dd` | `Xmem`, `Ymem` |
//! | `Dual` (the two dual MACs) | `dd`, `bb` (both written) | `Xmem`, `Ymem`, `Cmem` |
//! | `Acc` (a `0x54`-family row) | `ss`, `dd` | none |
//! | `Long` (`ADD dbl(Lmem), ACx, ACy`) | `ss`, `dd` | `dbl(Lmem)`, its most significant word first |

pub use ngfxe_isa_c55x::copr::{Copr, Shape};

use crate::bus::C55xBus;
use crate::exec::Exec;
use crate::predecode::Op;
use crate::stop::Stop;
use crate::unit::ea::{self, Size};

/// A `copr()` operation as the core hands it to the coprocessor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CoprOp {
    /// The 8-bit code: bits 7-5 the extension, bits 4-0 its work this cycle.
    pub code: u8,
    /// Its data flow; `None` for an arrangement outside the data flows, which executes as a no-operation.
    pub shape: Option<Shape>,
    /// ACx as the instruction began (40 bits).
    pub acx: u64,
    /// ACy as the instruction began (40 bits).
    pub acy: u64,
    /// The words read: `Xmem`, `Ymem` and `Cmem` (`Xy` the first two, `Dual` all three), or the long word's most and
    /// least significant (`Long`); zero where the flow reads none.
    pub mem: [u16; 3],
}

/// What the coprocessor gives back: the accumulators it writes, 40 bits each (ACx only in the `Dual` flow). Neither
/// for a code it does not take, which executes as a no-operation \[R: EP 0 992 895 A1\].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CoprResult {
    /// ACx's new value, if written.
    pub acx: Option<u64>,
    /// ACy's new value, if written.
    pub acy: Option<u64>,
}

/// Why the core stops at an extension instruction on a bus with no coprocessor.
pub const NO_COPROCESSOR: &str = "no hardware extensions on this core's bus (SPRU098)";

/// Member `i` (0 the bundle's first, 1 its second) of the bundle whose `copr()` operation is `c`: the operation where
/// `i` computes it, the long store where `i` stores, nothing for `copr(k6)`'s own instruction.
///
/// # Errors
/// [`Stop::Copr`] with no coprocessor on the bus; the address engine's and the bus's stops.
pub(crate) fn member<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    o: &Op<B>,
    i: usize,
    c: &Copr,
) -> Result<(), Stop> {
    match c.shape {
        // a no-operation, asked of the coprocessor once (by the first member)
        None if i == 0 => nop(x, c.code),
        None => Ok(()),
        Some(shape) if usize::from(c.computes) == i => operation(x, o, c.code, shape),
        Some(_) if c.stores.is_some_and(|s| usize::from(s) == i) => store(x, o),
        Some(_) => Ok(()),
    }
}

/// A lone bundle's `copr()` operation: the qualifier on its instruction, or one of the two forms alone (no data flow).
/// The pre-decode installs it as the instruction's semantics in a lone bundle's context.
///
/// # Errors
/// As [`member`].
pub(crate) fn lone<B: C55xBus>(x: &mut Exec<'_, B, false>, o: &Op<B>) -> Result<(), Stop> {
    match ngfxe_isa_c55x::copr::of(&o.insn, None, false) {
        Some(c) => member(x, o, 0, &c),
        None => Err(Stop::Copr("no hardware-extension encoding in the bundle")),
    }
}

/// The arrangement outside the data flows: nothing, on a bus with a coprocessor.
fn nop<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, code: u8) -> Result<(), Stop> {
    let op = CoprOp {
        code,
        shape: None,
        acx: 0,
        acy: 0,
        mem: [0; 3],
    };
    x.copr(&op).map(|_| ()).ok_or(Stop::Copr(NO_COPROCESSOR))
}

/// The operation `shape` with `code`, its operands named by `o`'s fields.
fn operation<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, code: u8, shape: Shape) -> Result<(), Stop> {
    let (nx, ny) = match shape {
        Shape::Dual => (o.f(b'd') as u8, o.f(b'b') as u8),
        Shape::Xy | Shape::Acc | Shape::Long => (o.f(b's') as u8, o.f(b'd') as u8),
    };
    let mem = match shape {
        Shape::Xy => {
            let (ex, ey) = ea::dual(x, o, Size::Word, ea::dual_kind(o.row))?;
            [x.read16(ex)?, x.read16(ey)?, 0]
        }
        Shape::Dual => {
            let (ex, ey, ec) = ea::dual_cmem(x, o, Size::Word, ea::dual_kind(o.row), Size::Word)?;
            [x.read16(ex)?, x.read16(ey)?, x.read16(ec)?]
        }
        Shape::Long => {
            let e = ea::lmem(x, o)?;
            let v = x.read32(e)?;
            [(v >> 16) as u16, v as u16, 0]
        }
        Shape::Acc => [0; 3],
    };
    let op = CoprOp {
        code,
        shape: Some(shape),
        acx: x.r().ac(nx),
        acy: x.r().ac(ny),
        mem,
    };
    let out = x.copr(&op).ok_or(Stop::Copr(NO_COPROCESSOR))?;
    if let Some(v) = out.acx {
        crate::unit::d::acc_set(x, nx, v);
    }
    if let Some(v) = out.acy {
        crate::unit::d::acc_set(x, ny, v);
    }
    Ok(())
}

/// The 24-bit form's store, `dbl(Lmem) = ACz`: ACz's bits 31-0 (`MOV ACx, dbl(Lmem)`'s path, SPRU374G p. 5-303).
fn store<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let v = x.r().ac(o.f(b's') as u8) as u32;
    let e = ea::lmem(x, o)?;
    x.write32(e, v)
}
