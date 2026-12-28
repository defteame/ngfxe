// SPDX-License-Identifier: MPL-2.0

//! TI's hardware extensions' instructions, `copr()`: how the A-DSP's code writes them, and how a bundle's instructions
//! make one operation of the extensions (the delta register's `L3-COPR-QUAL`, `L3-COPR-K6`, `L3-COPR-STORE`). The code
//! of a revision-2 core, the OMAP1510's, writes them the same (`R2-COPR`).
//!
//! The C55x hands an extension instruction to a coprocessor beside its D unit: the core forms the instruction's
//! addresses and reads its operands as the instruction it qualifies would, the coprocessor computes, and its results come
//! back to the accumulators (SPRU098 §1) \[C\]. SPRU098 gives the extensions' algebraic syntax and their 8-bit codes
//! (`k8`: three bits choose the extension, five say what it does this cycle), never an opcode. EP 0 992 895 A1 gives
//! three encodings \[R\]: an 8-bit qualifier `copr()`, a 16-bit `copr(k6)` and a 24-bit `Lmem = ACx, copr()`, the code
//! formed from fields of the instruction qualified. The A-DSP's code uses all three; read so, each site's code is the
//! one SPRU098's macros give at the same place (`HWE_DCT_8x8` at 0x823175, `HWE_IDCT_8x8` at 0x817DC5, the motion
//! estimation's `HWE_ME_half_1` at 0x818924, the pixel interpolation's first routine at 0x818525) \[D\]. Which bit of
//! the instruction carries which bit of the code is inferred from those sites \[S\]:
//!
//! | The bytes | SPRU098's operation | Its code |
//! |---|---|---|
//! | `MACM[R][40] … >> #16` (the `010` row) and `9B` | `ACy = copr(k8, ACx, Xmem, Ymem)` | `001`, then the row's `g u w U r` |
//! | the dual MAC `MAS::MAC … >> #16` (head `84`, `00`) or `MAS::MAS` (head `85`, `01`) and `9B` | `ACx, ACy = copr(k8, ACx, ACy, Xmem, Ymem, Cmem)` | `01`, the head's bit 0, the row's `u w g r` |
//! | the `EB` store with `k` bits, then a `0x54`-family row with its E bit | `ACy = copr(k8, ACx, ACy), dbl(Lmem) = ACz` | the row's `OOO r`, then the store's `k` |
//! | a soft-dual packet: `ADD dbl(Xmem), ACx, ACy`, then the `EB` store | `ACy = copr(k8, ACx, dbl(Xmem)), dbl(Ymem) = ACz` | the `ADD`'s `000 x`, then the store's `k` |
//! | `ADD dbl(Lmem), ACx, ACy` or a `0x54`-family row, then `5E`/`5F` `01kk kkkk` | `ACy = copr(k6, ACx, dbl(Lmem))`, `ACy = copr(k6, ACx, ACy)` | `k6` |
//!
//! The qualified instruction's own operation does not run: its fields name the operation's accumulators and memory
//! operands (`ss` ACx and `dd` ACy; a dual MAC's `dd` ACx and `bb` ACy), its option bits are the code's. A bundle that
//! holds one of the three encodings in any other arrangement is no data flow of the extensions: EP 0 992 895 A1 has
//! such a pair execute as a no-operation \[R\] ([`Copr::shape`] `None`).

use crate::decode::{Insn, RowId};
use crate::table::{Qual, ROWS};

/// What a `copr()` operation reads and writes: SPRU098's data flows (§2.3, §3.3, §4.3) \[C\].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    /// `ACy = copr(k8, ACx, Xmem, Ymem)`: two words read (the DCT/IDCT's loads).
    Xy,
    /// `ACx, ACy = copr(k8, ACx, ACy, Xmem, Ymem, Cmem)`: three words read, both accumulators written (the motion
    /// estimation's).
    Dual,
    /// `ACy = copr(k8, ACx, ACy)`: nothing read from memory.
    Acc,
    /// `ACy = copr(k8, ACx, dbl(Lmem))`: a long word read (the pixel interpolation's four pixels).
    Long,
}

/// A bundle's `copr()` operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Copr {
    /// The 8-bit code `k8`: bits 7-5 choose the extension (`000` the pixel interpolation, `001` the DCT/IDCT, `010` the
    /// motion estimation: SPRU098 Figures 2-2, 3-4, 4-8) \[C\], bits 4-0 say what it does.
    pub code: u8,
    /// Its data flow; `None` for an arrangement outside the data flows, which executes as a no-operation.
    pub shape: Option<Shape>,
    /// The member whose fields name the operation's accumulators and memory operands: 0 the bundle's first, 1 its
    /// second.
    pub computes: u8,
    /// The member that stores `dbl(Lmem) = ACz` beside the operation (the 24-bit form), if any.
    pub stores: Option<u8>,
}

impl Copr {
    /// The no-operation an arrangement outside the data flows executes.
    const NOP: Copr = Copr {
        code: 0,
        shape: None,
        computes: 0,
        stores: None,
    };
}

/// The row whose pattern is `bits` (at compile time; a missing pattern fails the build).
const fn row(bits: &str) -> RowId {
    let mut i = 0;
    while i < ROWS.len() {
        if same(ROWS[i].bits, bits) {
            return i as RowId;
        }
        i += 1;
    }
    panic!("no row has the pattern")
}

/// Whether two strings are equal (`==` on `str` is not `const`).
const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// `MACM[R][40] [T3 = ]Xmem, Ymem, ACx >> #16, ACy`: with `copr()`, `ACy = copr(k8, ACx, Xmem, Ymem)`.
pub const MACM_SHR: RowId = row("10000110 mmmmmmnn nnnnssdd 010guwUr");
/// The dual MAC `MAS[R][40] Xmem, Cmem, ACx :: MAC[R][40] Ymem, Cmem, ACy >> #16`: with `copr()`, the motion
/// estimation's `ACx, ACy = copr(k8, ACx, ACy, Xmem, Ymem, Cmem)`.
pub const DUAL_84: RowId = row("10000100 mmmmmmnn nnnn00cc uwddbbgr");
/// The dual MAC `MAS[R][40] Xmem, Cmem, ACx :: MAS[R][40] Ymem, Cmem, ACy`: the same with the code's bit 4 set.
pub const DUAL_85: RowId = row("10000101 mmmmmmnn nnnn01cc uwddbbgr");
/// `ADD dbl(Lmem), ACx, ACy`: with `copr(k6)` or the 24-bit store, `ACy = copr(k8, ACx, dbl(Lmem))`.
pub const ADD_DBL: RowId = row("11101101 MMMMMMMM ssdd000x");
/// The 24-bit form, `dbl(Lmem) = ACx, copr()` (`L3-COPR-STORE`).
pub const STORE: RowId = row("11101011 MMMMMMMM kkss00kk");
/// The 16-bit form, `copr(k6)` (`L3-COPR-K6`).
pub const K6: RowId = row("0101111E 01kkkkkk");
/// The `0x54` family (`ADD[R]V`, `SQA[R]`, `SQS[R]`, `MPY[R]`, `SQR[R]`, `ROUND`, `SAT[R]` `ACx, ACy`): with a `copr()`
/// partner, `ACy = copr(k8, ACx, ACy)`.
pub const ACC_ROWS: [RowId; 7] = [
    row("0101010E ddss000r"),
    row("0101010E ddss001r"),
    row("0101010E ddss010r"),
    row("0101010E ddss011r"),
    row("0101010E ddss100r"),
    row("0101010E ddss101r"),
    row("0101010E ddss110r"),
];

/// Byte `i` of an instruction's opcode.
const fn byte(insn: &Insn, i: u32) -> u8 {
    (insn.word >> (56 - 8 * i)) as u8
}

/// The row of a decoded instruction (none for an unknown).
fn row_of(insn: &Insn) -> Option<RowId> {
    insn.known().map(|k| k.row)
}

/// Whether `insn` carries one of the extensions' encodings: the qualifier, or one of the two rows.
#[must_use]
pub fn holds(insn: &Insn) -> bool {
    insn.quals().has(Qual::Copr) || matches!(row_of(insn), Some(STORE | K6))
}

/// The code a `copr()`-qualified instruction carries, if its row is one of the two the A-DSP's code qualifies: `001`
/// and `g u w U r` for `MACM … >> #16`; `01`, the head's bit 0 and `u w g r` for the two dual MACs \[S\].
#[must_use]
pub fn qualified_code(insn: &Insn) -> Option<u8> {
    match row_of(insn)? {
        MACM_SHR => Some(0x20 | (byte(insn, 3) & 0x1F)),
        DUAL_84 | DUAL_85 => {
            let last = byte(insn, 3);
            Some(0x40 | (byte(insn, 0) & 1) << 4 | (last >> 6) << 2 | (last & 3))
        }
        _ => None,
    }
}

/// The 24-bit store's four `k` bits (`kk.. ..kk` of its third byte): the code's low four.
const fn store_k(store: &Insn) -> u8 {
    let b = byte(store, 2);
    (b >> 6) << 2 | (b & 3)
}

/// The bundle of `a` and `b` (a parallel pair's second, a soft-dual packet's when `soft`) as one `copr()` operation;
/// `None` when neither holds one of the extensions' encodings.
#[must_use]
pub fn of(a: &Insn, b: Option<&Insn>, soft: bool) -> Option<Copr> {
    if !holds(a) && !b.is_some_and(holds) {
        return None;
    }
    let qualified = |i: &Insn| i.quals().has(Qual::Copr);
    let Some(b) = b else {
        // the qualifier, on a lone instruction of the three rows
        let shape = match row_of(a) {
            Some(MACM_SHR) if qualified(a) => Shape::Xy,
            Some(DUAL_84 | DUAL_85) if qualified(a) => Shape::Dual,
            _ => return Some(Copr::NOP),
        };
        return Some(Copr {
            code: qualified_code(a).unwrap_or(0),
            shape: Some(shape),
            computes: 0,
            stores: None,
        });
    };
    if qualified(a) || qualified(b) {
        return Some(Copr::NOP);
    }
    let (ra, rb) = (row_of(a), row_of(b));
    let acc = |r: Option<RowId>| r.is_some_and(|r| ACC_ROWS.contains(&r));
    let op = |code, shape, computes, stores| Copr {
        code,
        shape: Some(shape),
        computes,
        stores,
    };
    Some(match (ra, rb, soft) {
        // the 24-bit store, then a 0x54-family row with its E bit
        (Some(STORE), _, false) if acc(rb) => op((byte(b, 1) & 0x0F) << 4 | store_k(a), Shape::Acc, 1, Some(0)),
        // a soft-dual packet: ADD dbl(Xmem), then the 24-bit store on the Ymem
        (Some(ADD_DBL), Some(STORE), true) => op((byte(a, 2) & 0x0F) << 4 | store_k(b), Shape::Long, 0, Some(1)),
        // copr(k6) after ADD dbl(Lmem) or a 0x54-family row
        (Some(ADD_DBL), Some(K6), false) => op(byte(b, 1) & 0x3F, Shape::Long, 0, None),
        (_, Some(K6), false) if acc(ra) => op(byte(b, 1) & 0x3F, Shape::Acc, 0, None),
        _ => Copr::NOP,
    })
}
