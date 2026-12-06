// SPDX-License-Identifier: MPL-2.0

//! Vectors of the memory-arithmetic rows (`mem`). A long word at an even address: its most significant half there,
//! its least at the next.

use super::V;
use crate::status::Mode as M;

/// `*abs16(#k16)`.
const ABS: u32 = 0x11;

/// The dual operands: AR2 → X, AR3 → Y.
const AR: &[(u8, u16)] = &[(2, 0x230), (3, 0x231)];

/// The vectors.
pub(super) const V: &[V] = &[
    // ---- Smem shifted (pp. 5-24, 5-26, 5-29, 5-472 to 5-474, 5-478) ----
    V {
        cite: "p. 5-24: ADD Smem << Tx, ACx, ACy",
        row: "11011101 MMMMMMMM ssddtt00",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0), (b't', 0)],
        ext: Some(0x240),
        t: &[(0, 16)],
        ac: &[(1, 5)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0x0001_0005)],
        ..V::E
    },
    V {
        cite: "p. 5-472: SUB Smem << Tx, ACx, ACy",
        row: "11011101 MMMMMMMM ssddtt01",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0), (b't', 0)],
        ext: Some(0x240),
        t: &[(0, 4)],
        ac: &[(1, 0x20)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0x10)],
        ..V::E
    },
    V {
        cite: "p. 5-26: ADD Smem << #16: a carry sets CARRY",
        row: "11011110 MMMMMMMM ssdd0100",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, false)],
        ac: &[(1, 0x0001_0000)],
        mem: &[(0x240, 0xFFFF)],
        want_ac: &[(0, 0)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-26: ADD Smem << #16: no carry leaves CARRY",
        row: "11011110 MMMMMMMM ssdd0100",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, true)],
        ac: &[(1, 0)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0x0001_0000)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-473: SUB Smem << #16: a borrow clears CARRY",
        row: "11011110 MMMMMMMM ssdd0101",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, true)],
        ac: &[(1, 0)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0xFF_FFFF_0000)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-473: SUB Smem << #16: no borrow leaves CARRY",
        row: "11011110 MMMMMMMM ssdd0101",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, false)],
        ac: &[(1, 0x0002_0000)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0x0001_0000)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-474: SUB ACx, Smem << #16, ACy: (Smem << 16) - ACx",
        row: "11011110 MMMMMMMM ssdd0110",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, false)],
        ac: &[(1, 0x0001_0000)],
        mem: &[(0x240, 2)],
        want_ac: &[(0, 0x0001_0000)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-474: SXMD = 0: Smem << #16 = 00 8000 0000h overflows bit 31 (M40 = 0), reported in ACOVy before the                subtraction, which does not overflow",
        row: "11011110 MMMMMMMM ssdd0110",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Sxmd, false)],
        ac: &[(0, 0), (1, 1)],
        mem: &[(0x240, 0x8000)],
        want_ac: &[(0, 0x7FFF_FFFF)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-29: ADD uns(Smem) << #SHIFTW: zero-extended",
        row: "11111001 MMMMMMMM uxhhhhhh ssdd00xx",
        f: &[(b'M', ABS), (b'u', 1), (b'h', 4), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        ac: &[(1, 0)],
        mem: &[(0x240, 0xFFFF)],
        want_ac: &[(0, 0x000F_FFF0)],
        ..V::E
    },
    V {
        cite: "p. 5-29: ADD Smem << #SHIFTW: sign-extended by SXMD = 1",
        row: "11111001 MMMMMMMM uxhhhhhh ssdd00xx",
        f: &[(b'M', ABS), (b'h', 4), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        ac: &[(1, 0x100)],
        mem: &[(0x240, 0xFFFF)],
        want_ac: &[(0, 0xF0)],
        ..V::E
    },
    V {
        cite: "p. 5-478: SUB Smem << #SHIFTW",
        row: "11111001 MMMMMMMM uxhhhhhh ssdd01xx",
        f: &[(b'M', ABS), (b'h', 1), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        ac: &[(1, 0x10)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0xE)],
        ..V::E
    },
    // ---- with CARRY/BORROW, and uns (pp. 5-27, 5-28, 5-476, 5-477) ----
    V {
        cite: "p. 5-27: ADD uns(Smem), CARRY, ACx, ACy",
        row: "11011111 MMMMMMMM ssdd100u",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0), (b'u', 1)],
        ext: Some(0x240),
        modes: &[(M::Carry, true)],
        ac: &[(1, 0)],
        mem: &[(0x240, 0xFFFF)],
        want_ac: &[(0, 0x0001_0000)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-27: ADD Smem, CARRY, ACx, ACy: -1 + 1 carries",
        row: "11011111 MMMMMMMM ssdd100u",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, true)],
        ac: &[(1, 0)],
        mem: &[(0x240, 0xFFFF)],
        want_ac: &[(0, 0)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-476: SUB Smem, BORROW (CARRY = 0), ACx, ACy",
        row: "11011111 MMMMMMMM ssdd101u",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, false)],
        ac: &[(1, 5)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 3)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-476: SUB Smem, BORROW (CARRY = 1)",
        row: "11011111 MMMMMMMM ssdd101u",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, true)],
        ac: &[(1, 5)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 4)],
        ..V::E
    },
    V {
        cite: "p. 5-28: ADD uns(Smem), ACx, ACy",
        row: "11011111 MMMMMMMM ssdd110u",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0), (b'u', 1)],
        ext: Some(0x240),
        ac: &[(1, 0)],
        mem: &[(0x240, 0x8000)],
        want_ac: &[(0, 0x8000)],
        ..V::E
    },
    V {
        cite: "p. 5-477: SUB Smem, ACx, ACy: 0 - (-8000h)",
        row: "11011111 MMMMMMMM ssdd111u",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, true)],
        ac: &[(1, 0)],
        mem: &[(0x240, 0x8000)],
        want_ac: &[(0, 0x8000)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    // ---- dbl(Lmem) (pp. 5-30, 5-480, 5-481) ----
    V {
        cite: "p. 5-30: ADD dbl(Lmem), ACx, ACy",
        row: "11101101 MMMMMMMM ssdd000x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        ac: &[(1, 1)],
        mem: &[(0x240, 1), (0x241, 2)],
        want_ac: &[(0, 0x0001_0003)],
        ..V::E
    },
    V {
        cite: "p. 5-30: a negative long word extended by SXMD = 1",
        row: "11101101 MMMMMMMM ssdd000x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, true)],
        ac: &[(1, 1)],
        mem: &[(0x240, 0xFFFF), (0x241, 0xFFFE)],
        want_ac: &[(0, 0xFF_FFFF_FFFF)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "SPRU371F §2.10.2.3: C16 = 1 under C54CM = 1 is unknown for dbl(Lmem) arithmetic: a stop",
        row: "11101101 MMMMMMMM ssdd000x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::C54cm, true), (M::C16, true)],
        stops: Some("C16"),
        ..V::E
    },
    V {
        cite: "p. 5-480: SUB dbl(Lmem), ACx, ACy",
        row: "11101101 MMMMMMMM ssdd001x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        ac: &[(1, 0x0001_0003)],
        mem: &[(0x240, 1), (0x241, 2)],
        want_ac: &[(0, 1)],
        ..V::E
    },
    V {
        cite: "p. 5-481: SUB ACx, dbl(Lmem), ACy",
        row: "11101101 MMMMMMMM ssdd010x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        ac: &[(1, 3)],
        mem: &[(0x240, 1), (0x241, 2)],
        want_ac: &[(0, 0xFFFF)],
        ..V::E
    },
    // ---- Xmem, Ymem (pp. 5-31, 5-482) ----
    V {
        cite: "p. 5-31: ADD Xmem, Ymem, ACx",
        row: "10000001 mmmmmmnn nnnn00dd",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0)],
        ar: AR,
        mem: &[(0x230, 1), (0x231, 2)],
        want_ac: &[(0, 0x0003_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-31: the addition overflows bit 31; SATD saturates",
        row: "10000001 mmmmmmnn nnnn00dd",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0)],
        modes: &[(M::Satd, true)],
        ar: AR,
        mem: &[(0x230, 0x7FFF), (0x231, 1)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-482: SUB Xmem, Ymem, ACx",
        row: "10000001 mmmmmmnn nnnn01dd",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0)],
        modes: &[(M::Carry, true)],
        ar: AR,
        mem: &[(0x230, 1), (0x231, 2)],
        want_ac: &[(0, 0xFF_FFFF_0000)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    // ---- dual 16-bit (pp. 5-34 to 5-37, 5-41 to 5-44, 5-449 to 5-456, 5-486 to 5-489) ----
    V {
        cite: "p. 5-34: ADD dual(Lmem), ACx, ACy: part by part",
        row: "11101110 MMMMMMMM ssdd000x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, true)],
        ac: &[(1, 0x0010_0020)],
        mem: &[(0x240, 1), (0x241, 2)],
        want_ac: &[(0, 0x0011_0022)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-34: the low part overflows bit 15: ACOVy, SATD saturates it to 7FFFh",
        row: "11101110 MMMMMMMM ssdd000x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Satd, true)],
        ac: &[(1, 1)],
        mem: &[(0x240, 0), (0x241, 0x7FFF)],
        want_ac: &[(0, 0x7FFF)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-34: the high part overflows bit 31: ACOVy, no saturation with SATD = 0",
        row: "11101110 MMMMMMMM ssdd000x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        ac: &[(1, 0x0001_0000)],
        mem: &[(0x240, 0x7FFF), (0x241, 0)],
        want_ac: &[(0, 0x00_8000_0000)],
        want: &[(M::Acov0, true), (M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-34: CARRY is the high part's carry at bit 31",
        row: "11101110 MMMMMMMM ssdd000x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, false)],
        ac: &[(1, 0x0001_0000)],
        mem: &[(0x240, 0xFFFF), (0x241, 0)],
        want_ac: &[(0, 0)],
        want: &[(M::Carry, true), (M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-34: the high parts summing to FFFFh carry nothing out of bit 31 (8000h + 7FFFh: -1, CARRY = 0)",
        row: "11101110 MMMMMMMM ssdd000x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, true)],
        ac: &[(1, 0xFF_8000_0000)],
        mem: &[(0x240, 0x7FFF), (0x241, 0)],
        want_ac: &[(0, 0xFF_FFFF_0000)],
        want: &[(M::Carry, false), (M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-35: C54CM = 1: SATD taken as 0, the low part's overflow not reported",
        row: "11101110 MMMMMMMM ssdd000x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::C54cm, true), (M::Satd, true), (M::Acov0, false)],
        ac: &[(1, 1)],
        mem: &[(0x240, 0), (0x241, 0x7FFF)],
        want_ac: &[(0, 0x8000)],
        want: &[(M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-449: SUB dual(Lmem), ACx, ACy: HI(ACx) - HI(Lmem), LO(ACx) - LO(Lmem)",
        row: "11101110 MMMMMMMM ssdd001x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, false)],
        ac: &[(1, 0x0010_0020)],
        mem: &[(0x240, 1), (0x241, 2)],
        want_ac: &[(0, 0x000F_001E)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-451: SUB ACx, dual(Lmem), ACy: HI(Lmem) - HI(ACx), LO(Lmem) - LO(ACx)",
        row: "11101110 MMMMMMMM ssdd010x",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        ac: &[(1, 0x0001_0002)],
        mem: &[(0x240, 0x10), (0x241, 0x20)],
        want_ac: &[(0, 0x000F_001E)],
        ..V::E
    },
    V {
        cite: "p. 5-453: SUB dual(Lmem), Tx, ACx: Tx - HI(Lmem), Tx - LO(Lmem)",
        row: "11101110 MMMMMMMM ttdd011x",
        f: &[(b'M', ABS), (b't', 0), (b'd', 0)],
        ext: Some(0x240),
        t: &[(0, 0x10)],
        mem: &[(0x240, 1), (0x241, 2)],
        want_ac: &[(0, 0x000F_000E)],
        ..V::E
    },
    V {
        cite: "p. 5-36: ADD dual(Lmem), Tx, ACx",
        row: "11101110 MMMMMMMM ttdd100x",
        f: &[(b'M', ABS), (b't', 0), (b'd', 0)],
        ext: Some(0x240),
        t: &[(0, 0x10)],
        mem: &[(0x240, 1), (0x241, 2)],
        want_ac: &[(0, 0x0011_0012)],
        ..V::E
    },
    V {
        cite: "p. 5-455: SUB Tx, dual(Lmem), ACx: HI(Lmem) - Tx, LO(Lmem) - Tx",
        row: "11101110 MMMMMMMM ttdd101x",
        f: &[(b'M', ABS), (b't', 0), (b'd', 0)],
        ext: Some(0x240),
        t: &[(0, 1)],
        mem: &[(0x240, 0x10), (0x241, 0x20)],
        want_ac: &[(0, 0x000F_001F)],
        ..V::E
    },
    V {
        cite: "p. 5-43: ADDSUB Tx, dual(Lmem), ACx",
        row: "11101110 MMMMMMMM ttdd110x",
        f: &[(b'M', ABS), (b't', 0), (b'd', 0)],
        ext: Some(0x240),
        t: &[(0, 1)],
        mem: &[(0x240, 0x10), (0x241, 0x20)],
        want_ac: &[(0, 0x0011_001F)],
        ..V::E
    },
    V {
        cite: "p. 5-488: SUBADD Tx, dual(Lmem), ACx",
        row: "11101110 MMMMMMMM ttdd111x",
        f: &[(b'M', ABS), (b't', 0), (b'd', 0)],
        ext: Some(0x240),
        t: &[(0, 1)],
        mem: &[(0x240, 0x10), (0x241, 0x20)],
        want_ac: &[(0, 0x000F_0021)],
        ..V::E
    },
    V {
        cite: "p. 5-41: ADDSUB Tx, Smem, ACx: the high part sign-extended to 24 bits",
        row: "11011110 MMMMMMMM ttdd1000",
        f: &[(b'M', ABS), (b't', 0), (b'd', 0)],
        ext: Some(0x240),
        t: &[(0, 1)],
        mem: &[(0x240, 0xFFF0)],
        want_ac: &[(0, 0xFF_FFF1_FFEF)],
        ..V::E
    },
    V {
        cite: "p. 5-486: SUBADD Tx, Smem, ACx",
        row: "11011110 MMMMMMMM ttdd1001",
        f: &[(b'M', ABS), (b't', 0), (b'd', 0)],
        ext: Some(0x240),
        t: &[(0, 1)],
        mem: &[(0x240, 0x10)],
        want_ac: &[(0, 0x000F_0011)],
        ..V::E
    },
    // ---- the conditional rows (pp. 5-45 to 5-51, 5-490) ----
    V {
        cite: "p. 5-45: ADDSUBCC Smem, ACx, TC1, ACy: TC1 = 1 adds",
        row: "11011110 MMMMMMMM ssdd0000",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Tc1, true)],
        ac: &[(1, 5)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0x0001_0005)],
        ..V::E
    },
    V {
        cite: "p. 5-45: TC1 = 0 subtracts",
        row: "11011110 MMMMMMMM ssdd0000",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Tc1, false)],
        ac: &[(1, 5)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0xFF_FFFF_0005)],
        ..V::E
    },
    V {
        cite: "p. 5-45: ADDSUBCC ..., TC2, ACy",
        row: "11011110 MMMMMMMM ssdd0001",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Tc1, false), (M::Tc2, true)],
        ac: &[(1, 5)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0x0001_0005)],
        ..V::E
    },
    V {
        cite: "p. 5-47: ADDSUBCC ..., TC1, TC2, ACy: TC2 = 1 moves",
        row: "11011110 MMMMMMMM ssdd0010",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Tc1, true), (M::Tc2, true)],
        ac: &[(1, 5)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 5)],
        ..V::E
    },
    V {
        cite: "p. 5-47: the move overflows at bit 31; SATD saturates",
        row: "11011110 MMMMMMMM ssdd0010",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Tc2, true), (M::Satd, true)],
        ac: &[(1, 0x01_0000_0000)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-47: TC1 = 0, TC2 = 0 subtracts",
        row: "11011110 MMMMMMMM ssdd0010",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Tc1, false), (M::Tc2, false)],
        ac: &[(1, 5)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0xFF_FFFF_0005)],
        ..V::E
    },
    V {
        cite: "p. 5-49: ADDSUB2CC: TC1 = 1, TC2 = 1: ACx + (Smem << #16)",
        row: "11011101 MMMMMMMM ssddtt10",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0), (b't', 0)],
        ext: Some(0x240),
        modes: &[(M::Tc1, true), (M::Tc2, true)],
        t: &[(0, 4)],
        ac: &[(1, 5)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0x0001_0005)],
        ..V::E
    },
    V {
        cite: "p. 5-49: TC1 = 1, TC2 = 0: ACx + (Smem << Tx)",
        row: "11011101 MMMMMMMM ssddtt10",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0), (b't', 0)],
        ext: Some(0x240),
        modes: &[(M::Tc1, true), (M::Tc2, false)],
        t: &[(0, 4)],
        ac: &[(1, 5)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0x15)],
        ..V::E
    },
    V {
        cite: "p. 5-49: TC1 = 0, TC2 = 0: ACx - (Smem << Tx)",
        row: "11011101 MMMMMMMM ssddtt10",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0), (b't', 0)],
        ext: Some(0x240),
        modes: &[(M::Tc1, false), (M::Tc2, false)],
        t: &[(0, 4)],
        ac: &[(1, 5)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0xFF_FFFF_FFF5)],
        ..V::E
    },
    V {
        cite: "p. 5-49: TC1 = 0, TC2 = 1: ACx - (Smem << #16)",
        row: "11011101 MMMMMMMM ssddtt10",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0), (b't', 0)],
        ext: Some(0x240),
        modes: &[(M::Tc1, false), (M::Tc2, true)],
        t: &[(0, 4)],
        ac: &[(1, 5)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0xFF_FFFF_0005)],
        ..V::E
    },
    V {
        cite: "p. 5-490: SUBC: a non-negative difference shifted left, plus 1",
        row: "11011110 MMMMMMMM ssdd0011",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, false)],
        ac: &[(1, 0x0004_0000)],
        mem: &[(0x240, 2)],
        want_ac: &[(0, 0x0006_0001)],
        want: &[(M::Carry, true), (M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-490: SUBC: a negative difference: ACx shifted left",
        row: "11011110 MMMMMMMM ssdd0011",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Carry, true)],
        ac: &[(1, 0x1000)],
        mem: &[(0x240, 2)],
        want_ac: &[(0, 0x2000)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-490: SUBC: an overflow at bit 31 sets ACOVy and is not saturated",
        row: "11011110 MMMMMMMM ssdd0011",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x240),
        modes: &[(M::Satd, true), (M::Carry, false)],
        ac: &[(1, 0x00_FFFF_0000)],
        mem: &[(0x240, 1)],
        want_ac: &[(0, 0x01_FFFD_0001)],
        want: &[(M::Acov0, true), (M::Carry, true)],
        ..V::E
    },
];
