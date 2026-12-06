// SPDX-License-Identifier: MPL-2.0

//! Vectors of the MAC rows (`mac`). An accumulator's multiplier input is its bits 32–16: `00 0003 0000h` is 3,
//! `FF FFFD 0000h` is −3. The dual operands: `*AR2` is `10h`, `*AR3` `18h`, `*AR2+` `11h`; `Cmem` 0 is `*CDP`,
//! 1 `*CDP+`, 2 `*CDP-`.

use super::V;
use crate::status::Mode as M;

/// `*abs16(#k16)`.
const ABS: u32 = 0x11;

/// The dual operands' addresses and words: AR2 → X, AR3 → Y, CDP → C.
const AR: &[(u8, u16)] = &[(2, 0x230), (3, 0x231)];

/// The vectors.
pub(super) const V: &[V] = &[
    // ---- MPY[R] [ACx,] ACy (p. 5-325) ----
    V {
        cite: "p. 5-325: ACy = ACy(32-16) * ACx(32-16)",
        row: "0101010E ddss011r",
        f: &[(b's', 1), (b'd', 0)],
        ac: &[(0, 0x00_0003_0000), (1, 0x00_0005_0000)],
        want_ac: &[(0, 15)],
        ..V::E
    },
    V {
        cite: "p. 5-325: FRCT = 1 doubles the product",
        row: "0101010E ddss011r",
        f: &[(b's', 1), (b'd', 0)],
        modes: &[(M::Frct, true)],
        ac: &[(0, 0x00_0003_0000), (1, 0x00_0005_0000)],
        want_ac: &[(0, 30)],
        ..V::E
    },
    V {
        cite: "p. 5-325: bit 32 is the input's sign: 01 0000 0000h is -65536",
        row: "0101010E ddss011r",
        f: &[(b's', 1), (b'd', 0)],
        ac: &[(0, 0x00_0001_0000), (1, 0x01_0000_0000)],
        want_ac: &[(0, 0xFF_FFFF_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-325: MPYR, RDM = 0: 8000h rounds up",
        row: "0101010E ddss011r",
        f: &[(b's', 1), (b'd', 0), (b'r', 1)],
        ac: &[(0, 0x00_8000_0000), (1, 0x00_0001_0000)],
        want_ac: &[(0, 0x0001_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-325 and §1.3.7: MPYR, RDM = 1: a tie with bit 16 clear rounds to even",
        row: "0101010E ddss011r",
        f: &[(b's', 1), (b'd', 0), (b'r', 1)],
        modes: &[(M::Rdm, true)],
        ac: &[(0, 0x00_8000_0000), (1, 0x00_0001_0000)],
        want_ac: &[(0, 0)],
        ..V::E
    },
    V {
        cite: "p. 5-325 and §1.3.7: MPYR, RDM = 1: a tie with bit 16 set rounds up",
        row: "0101010E ddss011r",
        f: &[(b's', 1), (b'd', 0), (b'r', 1)],
        modes: &[(M::Rdm, true)],
        ac: &[(0, 0x00_8000_0000), (1, 0x00_0003_0000)],
        want_ac: &[(0, 0x0002_0000)],
        ..V::E
    },
    V {
        cite: "§1.3.10: SMUL, FRCT, SATD: 18000h * 18000h saturates to 7FFF FFFFh before the accumulation, no overflow",
        row: "0101010E ddss011r",
        f: &[(b's', 1), (b'd', 0)],
        modes: &[(M::Smul, true), (M::Frct, true), (M::Satd, true), (M::Acov0, false)],
        ac: &[(0, 0xFF_8000_0000), (1, 0xFF_8000_0000)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "§1.3.10: SMUL = 0: 2^31 overflows the accumulator, SATD saturates it",
        row: "0101010E ddss011r",
        f: &[(b's', 1), (b'd', 0)],
        modes: &[(M::Frct, true), (M::Satd, true), (M::Acov0, false)],
        ac: &[(0, 0xFF_8000_0000), (1, 0xFF_8000_0000)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    // ---- MAC, MAS, MPY with Tx (pp. 5-164, 5-165, 5-196, 5-326) ----
    V {
        cite: "p. 5-164: MAC ACx, Tx, ACy: ACy + ACx(32-16) * Tx",
        row: "0101011E ddsstt0r",
        f: &[(b's', 1), (b'd', 0), (b't', 0)],
        t: &[(0, 0xFFFD)],
        ac: &[(0, 0x10), (1, 0x00_0002_0000)],
        want_ac: &[(0, 10)],
        ..V::E
    },
    V {
        cite: "p. 5-164: the accumulation overflows bit 31; SATD saturates",
        row: "0101011E ddsstt0r",
        f: &[(b's', 1), (b'd', 0), (b't', 0)],
        modes: &[(M::Satd, true)],
        t: &[(0, 1)],
        ac: &[(0, 0x00_7FFF_FFFF), (1, 0x00_0001_0000)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-164: MACR rounds, then clears bits 15-0",
        row: "0101011E ddsstt0r",
        f: &[(b's', 1), (b'd', 0), (b't', 0), (b'r', 1)],
        t: &[(0, 0x4000)],
        ac: &[(0, 0), (1, 0x00_0002_0000)],
        want_ac: &[(0, 0x0001_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-196: MAS Tx, ACx, ACy: ACy - ACx(32-16) * Tx",
        row: "0101011E ddsstt1r",
        f: &[(b's', 1), (b'd', 0), (b't', 0)],
        t: &[(0, 3)],
        ac: &[(0, 0x10), (1, 0x00_0002_0000)],
        want_ac: &[(0, 10)],
        ..V::E
    },
    V {
        cite: "p. 5-326: MPY Tx, ACx, ACy",
        row: "0101100E ddsstt0r",
        f: &[(b's', 2), (b'd', 3), (b't', 1)],
        t: &[(1, 0x0100)],
        ac: &[(2, 0x00_0010_0000)],
        want_ac: &[(3, 0x1000)],
        ..V::E
    },
    V {
        cite: "p. 5-165: MAC ACy, Tx, ACx, ACy: ACy(32-16) * Tx + ACx",
        row: "0101100E ddsstt1r",
        f: &[(b's', 1), (b'd', 0), (b't', 0)],
        t: &[(0, 4)],
        ac: &[(0, 0x00_0003_0000), (1, 0x100)],
        want_ac: &[(0, 0x10C)],
        ..V::E
    },
    // ---- constants (pp. 5-166, 5-167, 5-327, 5-328) ----
    V {
        cite: "p. 5-327: MPYK K8",
        row: "0001111E KKKKKKKK ssddxx0r",
        f: &[(b'K', 0xFE), (b's', 1), (b'd', 0)],
        ac: &[(1, 0x00_0005_0000)],
        want_ac: &[(0, 0xFF_FFFF_FFF6)],
        ..V::E
    },
    V {
        cite: "p. 5-166: MACK Tx, K8, ACx, ACy: ACx + Tx * K8",
        row: "0001111E KKKKKKKK ssddtt1r",
        f: &[(b'K', 3), (b's', 1), (b'd', 0), (b't', 0)],
        t: &[(0, 7)],
        ac: &[(1, 100)],
        want_ac: &[(0, 121)],
        ..V::E
    },
    V {
        cite: "p. 5-328: MPYK K16",
        row: "01111001 KKKKKKKK KKKKKKKK ssddxx0r",
        f: &[(b'K', 0xFFC0), (b's', 1), (b'd', 0)],
        ac: &[(1, 0x00_0002_0000)],
        want_ac: &[(0, 0xFF_FFFF_FF80)],
        ..V::E
    },
    V {
        cite: "p. 5-167: MACK Tx, K16",
        row: "01111001 KKKKKKKK KKKKKKKK ssddtt1r",
        f: &[(b'K', 0x1000), (b's', 0), (b'd', 2), (b't', 1)],
        t: &[(1, 2)],
        ac: &[(0, 1)],
        want_ac: &[(2, 0x2001)],
        ..V::E
    },
    // ---- ADDV, SQA, SQS, SQR (pp. 5-52, 5-438, 5-446, 5-443) ----
    V {
        cite: "p. 5-52: ADDV: ACy + |ACx(32-16)|",
        row: "0101010E ddss000r",
        f: &[(b's', 1), (b'd', 0)],
        ac: &[(0, 0x10), (1, 0xFF_FFFD_0000)],
        want_ac: &[(0, 0x13)],
        ..V::E
    },
    V {
        cite: "p. 5-52: ADDV with FRCT = 1: the absolute value doubled",
        row: "0101010E ddss000r",
        f: &[(b's', 1), (b'd', 0)],
        modes: &[(M::Frct, true)],
        ac: &[(0, 0x10), (1, 0xFF_FFFD_0000)],
        want_ac: &[(0, 0x16)],
        ..V::E
    },
    V {
        cite: "p. 5-438: SQA",
        row: "0101010E ddss001r",
        f: &[(b's', 1), (b'd', 0)],
        ac: &[(0, 1), (1, 0x00_0003_0000)],
        want_ac: &[(0, 10)],
        ..V::E
    },
    V {
        cite: "p. 5-446: SQS",
        row: "0101010E ddss010r",
        f: &[(b's', 1), (b'd', 0)],
        ac: &[(0, 1), (1, 0x00_0003_0000)],
        want_ac: &[(0, 0xFF_FFFF_FFF8)],
        ..V::E
    },
    V {
        cite: "p. 5-443: SQR of a negative input",
        row: "0101010E ddss100r",
        f: &[(b's', 1), (b'd', 0)],
        ac: &[(0, 0x55), (1, 0xFF_FFFD_0000)],
        want_ac: &[(0, 9)],
        ..V::E
    },
    // ---- Smem and Cmem (pp. 5-168 to 5-178, 5-197 to 5-203, 5-329 to 5-335, 5-439, 5-444, 5-447) ----
    V {
        cite: "p. 5-329: MPYM T3 = Smem, Cmem, ACx",
        row: "11010001 MMMMMMMM Urdd00cc",
        f: &[(b'M', ABS), (b'd', 1), (b'c', 0), (b'U', 1)],
        ext: Some(0x210),
        cdp: Some(0x211),
        mem: &[(0x210, 3), (0x211, 4)],
        want_ac: &[(1, 12)],
        want_t: &[(3, 3)],
        ..V::E
    },
    V {
        cite: "p. 5-168: MACM Smem, *CDP+, ACx: CDP incremented",
        row: "11010001 MMMMMMMM Urdd01cc",
        f: &[(b'M', ABS), (b'd', 1), (b'c', 1)],
        ext: Some(0x210),
        cdp: Some(0x211),
        t: &[(3, 0x5555)],
        ac: &[(1, 0x100)],
        mem: &[(0x210, 3), (0x211, 4)],
        want_ac: &[(1, 0x10C)],
        want_t: &[(3, 0x5555)],
        ..V::E
    },
    V {
        cite: "p. 5-198: MASM Smem, *CDP-, ACx",
        row: "11010001 MMMMMMMM Urdd10cc",
        f: &[(b'M', ABS), (b'd', 1), (b'c', 2)],
        ext: Some(0x210),
        cdp: Some(0x211),
        ac: &[(1, 0x100)],
        mem: &[(0x210, 3), (0x211, 4)],
        want_ac: &[(1, 0xF4)],
        ..V::E
    },
    V {
        cite: "p. 5-177: MACMZ: Smem copied to the next word",
        row: "11010000 MMMMMMMM Urddxxcc",
        f: &[(b'M', ABS), (b'd', 0), (b'c', 0)],
        ext: Some(0x210),
        cdp: Some(0x220),
        ac: &[(0, 0x10)],
        mem: &[(0x210, 3), (0x211, 0x7777), (0x220, 4)],
        want_ac: &[(0, 0x1C)],
        want_mem: &[(0x210, 3), (0x211, 3)],
        ..V::E
    },
    V {
        cite: "ea::smem_cmem: MACMZ *CDP+, *CDP, ACx: the coefficient at CDP's old value, as the Smem operand",
        row: "11010000 MMMMMMMM Urddxxcc",
        f: &[(b'M', 0x91), (b'd', 0), (b'c', 0)],
        cdp: Some(0x220),
        ac: &[(0, 0x10)],
        mem: &[(0x220, 3), (0x221, 5)],
        want_ac: &[(0, 0x19)],
        want_mem: &[(0x221, 3)],
        ..V::E
    },
    V {
        cite: "ea::smem_cmem: MACM *CDP+, *CDP+, ACx: CDP modified twice by one instruction stops",
        row: "11010001 MMMMMMMM Urdd01cc",
        f: &[(b'M', 0x91), (b'd', 1), (b'c', 1)],
        cdp: Some(0x220),
        mem: &[(0x220, 3), (0x221, 4)],
        stops: Some("one pointer modified twice"),
        ..V::E
    },
    V {
        cite: "p. 5-170: MACM Smem, ACx, ACy: ACy + Smem * ACx(32-16)",
        row: "11010010 MMMMMMMM Urdd00ss",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x212),
        ac: &[(0, 1), (1, 0x00_0002_0000)],
        mem: &[(0x212, 5)],
        want_ac: &[(0, 11)],
        ..V::E
    },
    V {
        cite: "p. 5-199: MASM Smem, ACx, ACy",
        row: "11010010 MMMMMMMM Urdd01ss",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x212),
        ac: &[(0, 20), (1, 0x00_0002_0000)],
        mem: &[(0x212, 5)],
        want_ac: &[(0, 10)],
        ..V::E
    },
    V {
        cite: "p. 5-439: SQAM Smem, ACx, ACy: ACx + Smem^2",
        row: "11010010 MMMMMMMM Urdd10ss",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x212),
        ac: &[(0, 0x55), (1, 7)],
        mem: &[(0x212, 3)],
        want_ac: &[(0, 16)],
        ..V::E
    },
    V {
        cite: "p. 5-447: SQSM Smem, ACx, ACy: ACx - Smem^2",
        row: "11010010 MMMMMMMM Urdd11ss",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x212),
        ac: &[(0, 0x55), (1, 7)],
        mem: &[(0x212, 3)],
        want_ac: &[(0, 0xFF_FFFF_FFFE)],
        ..V::E
    },
    V {
        cite: "p. 5-331: MPYM Smem, ACx, ACy: Smem sign-extended to 17 bits",
        row: "11010011 MMMMMMMM Urdd00ss",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0)],
        ext: Some(0x212),
        ac: &[(1, 0x00_0007_0000)],
        mem: &[(0x212, 0xFFFF)],
        want_ac: &[(0, 0xFF_FFFF_FFF9)],
        ..V::E
    },
    V {
        cite: "p. 5-444: SQRM Smem, ACx",
        row: "11010011 MMMMMMMM Urdd10xx",
        f: &[(b'M', ABS), (b'd', 2)],
        ext: Some(0x212),
        mem: &[(0x212, 0x0100)],
        want_ac: &[(2, 0x0001_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-335: MPYM Smem, Tx, ACx: the product sign-extended",
        row: "11010011 MMMMMMMM Urddu1tt",
        f: &[(b'M', ABS), (b'd', 0), (b't', 0)],
        ext: Some(0x212),
        t: &[(0, 0xFFFF)],
        mem: &[(0x212, 1)],
        want_ac: &[(0, 0xFF_FFFF_FFFF)],
        ..V::E
    },
    V {
        cite: "p. 5-335, L3-MPYMU: MPYMU: the whole multiplication unsigned -- FFFFh x 1 is FFFFh, the \
               32-bit product zero-extended",
        row: "11010011 MMMMMMMM Urddu1tt",
        f: &[(b'M', ABS), (b'd', 0), (b't', 0), (b'u', 1)],
        ext: Some(0x212),
        t: &[(0, 0xFFFF)],
        mem: &[(0x212, 1)],
        want_ac: &[(0, 0x00_0000_FFFF)],
        ..V::E
    },
    V {
        cite: "L3-MPYMU: the C runtime's 32-bit multiply's low words, MPYMU @0, T0, AC0 (A 04.08 \
               0x867385): 83D4h x 1 is 83D4h",
        row: "11010011 MMMMMMMM Urddu1tt",
        f: &[(b'M', ABS), (b'd', 0), (b't', 0), (b'u', 1)],
        ext: Some(0x212),
        t: &[(0, 0x0001)],
        mem: &[(0x212, 0x83D4)],
        want_ac: &[(0, 0x00_0000_83D4)],
        ..V::E
    },
    V {
        cite: "L3-MPYMU: both inputs unsigned: FFFFh x FFFFh is FFFE0001h, zero-extended",
        row: "11010011 MMMMMMMM Urddu1tt",
        f: &[(b'M', ABS), (b'd', 1), (b't', 1), (b'u', 1)],
        ext: Some(0x212),
        t: &[(1, 0xFFFF)],
        mem: &[(0x212, 0xFFFF)],
        want_ac: &[(1, 0x00_FFFE_0001)],
        ..V::E
    },
    V {
        cite: "p. 5-171: MACM Smem, Tx, ACx, ACy: ACx + Tx * Smem",
        row: "11010100 MMMMMMMM Urddttss",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0), (b't', 0)],
        ext: Some(0x212),
        t: &[(0, 3)],
        ac: &[(1, 1)],
        mem: &[(0x212, 5)],
        want_ac: &[(0, 16)],
        ..V::E
    },
    V {
        cite: "p. 5-200: MASM Smem, Tx, ACx, ACy",
        row: "11010101 MMMMMMMM Urddttss",
        f: &[(b'M', ABS), (b's', 1), (b'd', 0), (b't', 0)],
        ext: Some(0x212),
        t: &[(0, 3)],
        ac: &[(1, 1)],
        mem: &[(0x212, 5)],
        want_ac: &[(0, 0xFF_FFFF_FFF2)],
        ..V::E
    },
    V {
        cite: "p. 5-332: MPYMK Smem, K8, ACx",
        row: "11111000 MMMMMMMM KKKKKKKK xxddx0Ur",
        f: &[(b'M', ABS), (b'K', 0xFE), (b'd', 0)],
        ext: Some(0x212),
        mem: &[(0x212, 0x10)],
        want_ac: &[(0, 0xFF_FFFF_FFE0)],
        ..V::E
    },
    V {
        cite: "p. 5-172: MACMK Smem, K8, ACx, ACy",
        row: "11111000 MMMMMMMM KKKKKKKK ssddx1Ur",
        f: &[(b'M', ABS), (b'K', 2), (b's', 1), (b'd', 0)],
        ext: Some(0x212),
        ac: &[(1, 0x40)],
        mem: &[(0x212, 0x10)],
        want_ac: &[(0, 0x60)],
        ..V::E
    },
    // ---- Xmem, Ymem (pp. 5-173 to 5-176, 5-202, 5-333) ----
    V {
        cite: "p. 5-333: MPYM T3 = Xmem, Ymem, ACx",
        row: "10000110 mmmmmmnn nnnnxxdd 000guwUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0), (b'U', 1)],
        ar: AR,
        mem: &[(0x230, 0xFFFE), (0x231, 3)],
        want_ac: &[(0, 0xFF_FFFF_FFFA)],
        want_t: &[(3, 0xFFFE)],
        ..V::E
    },
    V {
        cite: "p. 5-333: uns(Xmem) zero-extended",
        row: "10000110 mmmmmmnn nnnnxxdd 000guwUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0), (b'u', 1)],
        ar: AR,
        mem: &[(0x230, 0xFFFE), (0x231, 3)],
        want_ac: &[(0, 0x0002_FFFA)],
        ..V::E
    },
    V {
        cite: "p. 5-333 against SPRU371F §2.10.2.11: a signed operand with bit 15 set under SXMD = 0 stops",
        row: "10000110 mmmmmmnn nnnnxxdd 000guwUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0)],
        modes: &[(M::Sxmd, false)],
        ar: AR,
        mem: &[(0x230, 0xFFFE), (0x231, 3)],
        stops: Some("SXMD = 0"),
        ..V::E
    },
    V {
        cite: "p. 5-333: without uns under SXMD = 0, bit 15 clear: both readings agree",
        row: "10000110 mmmmmmnn nnnnxxdd 000guwUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0)],
        modes: &[(M::Sxmd, false)],
        ar: AR,
        mem: &[(0x230, 0x7FFE), (0x231, 3)],
        want_ac: &[(0, 0x0001_7FFA)],
        ..V::E
    },
    V {
        cite: "p. 5-173: MACM Xmem, Ymem, ACx, ACy: ACx + X * Y; the pointers post-modified",
        row: "10000110 mmmmmmnn nnnnssdd 001guwUr",
        f: &[(b'm', 0x11), (b'n', 0x19), (b's', 1), (b'd', 0)],
        ar: AR,
        ac: &[(1, 0x100)],
        mem: &[(0x230, 0xFFFE), (0x231, 3)],
        want_ac: &[(0, 0xFA)],
        want_ar: &[(2, 0x231), (3, 0x232)],
        ..V::E
    },
    V {
        cite: "p. 5-175: MACM ... ACx >> #16, ACy: the shift sign-extends bit 39",
        row: "10000110 mmmmmmnn nnnnssdd 010guwUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 1), (b'd', 0)],
        ar: AR,
        ac: &[(1, 0xFF_0000_0000)],
        mem: &[(0x230, 0xFFFE), (0x231, 3)],
        want_ac: &[(0, 0xFF_FFFE_FFFA)],
        ..V::E
    },
    V {
        cite: "p. 5-202: MASM Xmem, Ymem, ACx, ACy",
        row: "10000110 mmmmmmnn nnnnssdd 011guwUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 1), (b'd', 0)],
        ar: AR,
        ac: &[(1, 0x100)],
        mem: &[(0x230, 0xFFFE), (0x231, 3)],
        want_ac: &[(0, 0x106)],
        ..V::E
    },
    V {
        cite: "p. 5-173: MACM40: M40 set locally, no overflow at bit 31",
        row: "10000110 mmmmmmnn nnnnssdd 001guwUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 1), (b'd', 0), (b'g', 1)],
        modes: &[(M::Acov0, false)],
        ar: AR,
        ac: &[(1, 0x00_7FFF_FFFF)],
        mem: &[(0x230, 1), (0x231, 1)],
        want_ac: &[(0, 0x00_8000_0000)],
        want: &[(M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-173: MACM without 40 overflows at bit 31",
        row: "10000110 mmmmmmnn nnnnssdd 001guwUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 1), (b'd', 0)],
        modes: &[(M::Acov0, false)],
        ar: AR,
        ac: &[(1, 0x00_7FFF_FFFF)],
        mem: &[(0x230, 1), (0x231, 1)],
        want_ac: &[(0, 0x00_8000_0000)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    // ---- with a parallel load or store (pp. 5-189, 5-191, 5-215, 5-217, 5-340) ----
    V {
        cite: "p. 5-189: MACM Xmem, Tx, ACx :: MOV Ymem << #16, ACy",
        row: "10000110 mmmmmmnn nnnnddbb 101xttUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0), (b'b', 1), (b't', 0)],
        ar: AR,
        t: &[(0, 2)],
        ac: &[(0, 0x10)],
        mem: &[(0x230, 3), (0x231, 0x8000)],
        want_ac: &[(0, 0x16), (1, 0xFF_8000_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-215: MASM Xmem, Tx, ACx :: MOV Ymem << #16, ACy",
        row: "10000110 mmmmmmnn nnnnddbb 100xttUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0), (b'b', 1), (b't', 0)],
        ar: AR,
        t: &[(0, 2)],
        ac: &[(0, 0x10)],
        mem: &[(0x230, 3), (0x231, 0x1234)],
        want_ac: &[(0, 0xA), (1, 0x1234_0000)],
        ..V::E
    },
    V {
        cite: "SPRU371F §2.10.4.10: the parallel HI(ACx << T2) store is a shifter store: SST under C54CM stops",
        row: "10000111 mmmmmmnn nnnnssdd 000xttUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 1), (b'd', 0), (b't', 0)],
        ar: AR,
        modes: &[(M::C54cm, true), (M::Sst, true)],
        stops: Some("SST"),
        ..V::E
    },
    V {
        cite: "p. 5-340: MPYM Xmem, Tx, ACy :: MOV HI(ACx << T2), Ymem",
        row: "10000111 mmmmmmnn nnnnssdd 000xttUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 1), (b'd', 0), (b't', 0)],
        ar: AR,
        t: &[(0, 2), (2, 4)],
        ac: &[(1, 0x00_1234_5678)],
        mem: &[(0x230, 3), (0x231, 0)],
        want_ac: &[(0, 6)],
        want_mem: &[(0x231, 0x2345)],
        ..V::E
    },
    V {
        cite: "p. 5-191: MACM Xmem, Tx, ACy :: MOV HI(ACx << T2), Ymem, T2 negative",
        row: "10000111 mmmmmmnn nnnnssdd 001xttUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 1), (b'd', 0), (b't', 0)],
        ar: AR,
        t: &[(0, 2), (2, 0xFFF8)],
        ac: &[(0, 0x100), (1, 0xFF_8000_0000)],
        mem: &[(0x230, 3), (0x231, 0)],
        want_ac: &[(0, 0x106)],
        want_mem: &[(0x231, 0xFF80)],
        ..V::E
    },
    V {
        cite: "p. 5-217: MASM Xmem, Tx, ACy :: MOV HI(ACx << T2), Ymem",
        row: "10000111 mmmmmmnn nnnnssdd 010xttUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 1), (b'd', 0), (b't', 0)],
        ar: AR,
        t: &[(0, 2), (2, 0)],
        ac: &[(0, 0x100), (1, 0x00_ABCD_0000)],
        mem: &[(0x230, 3), (0x231, 0)],
        want_ac: &[(0, 0xFA)],
        want_mem: &[(0x231, 0xABCD)],
        ..V::E
    },
    // ---- the dual MACs (pp. 5-58 to 5-66, 5-179 to 5-188, 5-204 to 5-214, 5-336 to 5-339): X = 2, Y = 3, C = 5 ----
    V {
        cite: "p. 5-338: MPY::MPY",
        row: "10000010 mmmmmmnn nnnn00cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1)],
        ar: AR,
        cdp: Some(0x232),
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 10), (1, 15)],
        ..V::E
    },
    V {
        cite: "p. 5-338: MPY::MPY, uns(Cmem): Cmem zero-extended, Xmem and Ymem signed",
        row: "10000010 mmmmmmnn nnnn00cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1), (b'w', 1)],
        ar: AR,
        cdp: Some(0x232),
        mem: &[(0x230, 2), (0x231, 0xFFFF), (0x232, 0xFFFF)],
        want_ac: &[(0, 0x0001_FFFE), (1, 0xFF_FFFF_0001)],
        ..V::E
    },
    V {
        cite: "p. 5-186: MAC::MPY",
        row: "10000010 mmmmmmnn nnnn01cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x100), (1, 0x200)],
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 0x10A), (1, 15)],
        ..V::E
    },
    V {
        cite: "p. 5-212: MAS::MPY",
        row: "10000010 mmmmmmnn nnnn10cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x100), (1, 0x200)],
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 0xF6), (1, 15)],
        ..V::E
    },
    V {
        cite: "p. 5-65: AMAR Xmem :: MPY: the X pointer modified, nothing read",
        row: "10000010 mmmmmmnn nnnn11cc uwxxddgr",
        f: &[(b'm', 0x11), (b'n', 0x18), (b'c', 0), (b'd', 0)],
        ar: AR,
        cdp: Some(0x232),
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 15)],
        want_ar: &[(2, 0x231), (3, 0x231)],
        ..V::E
    },
    V {
        cite: "p. 5-180: MAC::MAC",
        row: "10000011 mmmmmmnn nnnn00cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x100), (1, 0x200)],
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 0x10A), (1, 0x20F)],
        ..V::E
    },
    V {
        cite: "dp::two_results: MAC::MAC into one accumulator has no result the page gives: a stop",
        row: "10000011 mmmmmmnn nnnn00cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 1), (b'b', 1)],
        ar: AR,
        cdp: Some(0x232),
        stops: Some("two results"),
        ..V::E
    },
    V {
        cite: "p. 5-180: MACR::MACR, RDM = 0",
        row: "10000011 mmmmmmnn nnnn00cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1), (b'r', 1)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0), (1, 0)],
        mem: &[(0x230, 0x4000), (0x231, 1), (0x232, 2)],
        want_ac: &[(0, 0x0001_0000), (1, 0)],
        ..V::E
    },
    V {
        cite: "p. 5-205: MAS::MAC",
        row: "10000011 mmmmmmnn nnnn01cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x100), (1, 0x200)],
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 0xF6), (1, 0x20F)],
        ..V::E
    },
    V {
        cite: "p. 5-182: MAC ... ACx >> #16 :: MAC",
        row: "10000011 mmmmmmnn nnnn10cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x00_0003_0000), (1, 0x200)],
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 13), (1, 0x20F)],
        ..V::E
    },
    V {
        cite: "p. 5-59: AMAR Xmem :: MAC",
        row: "10000011 mmmmmmnn nnnn11cc uwxxddgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x100)],
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 0x10F)],
        ..V::E
    },
    V {
        cite: "p. 5-207: MAS :: MAC ... ACy >> #16",
        row: "10000100 mmmmmmnn nnnn00cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x100), (1, 0x00_0002_0000)],
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 0xF6), (1, 17)],
        ..V::E
    },
    V {
        cite: "p. 5-61: AMAR Xmem :: MAC ... ACx >> #16",
        row: "10000100 mmmmmmnn nnnn01cc uwxxddgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x00_0003_0000)],
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 18)],
        ..V::E
    },
    V {
        cite: "p. 5-336: MPY :: MAC ... ACy >> #16",
        row: "10000100 mmmmmmnn nnnn10cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x55), (1, 0x00_0002_0000)],
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 10), (1, 17)],
        ..V::E
    },
    V {
        cite: "p. 5-184: MAC ... >> #16 :: MAC ... >> #16",
        row: "10000100 mmmmmmnn nnnn11cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x00_0003_0000), (1, 0x00_0002_0000)],
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 13), (1, 17)],
        ..V::E
    },
    V {
        cite: "p. 5-63: AMAR Xmem :: MAS",
        row: "10000101 mmmmmmnn nnnn00cc uwxxddgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x100)],
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 0xF1)],
        ..V::E
    },
    V {
        cite: "p. 5-210: MAS::MAS",
        row: "10000101 mmmmmmnn nnnn01cc uwddbbgr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x100), (1, 0x200)],
        mem: &[(0x230, 2), (0x231, 3), (0x232, 5)],
        want_ac: &[(0, 0xF6), (1, 0x1F1)],
        ..V::E
    },
    // ---- the GSM rows with a MAC half (pp. 5-7, 5-152, 5-154, 5-159, 5-440) ----
    V {
        cite: "p. 5-152: FIRSADD: ACy + ACx(32-16) * Cmem, ACx = (X << 16) + (Y << 16)",
        row: "10000101 mmmmmmnn nnnn11cc ddx0bbUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1)],
        modes: &[(M::Carry, true)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x00_0002_0000), (1, 0x100)],
        mem: &[(0x230, 1), (0x231, 2), (0x232, 3)],
        want_ac: &[(0, 0x0003_0000), (1, 0x106)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-154: FIRSSUB: ACx = (X << 16) - (Y << 16), a borrow",
        row: "10000101 mmmmmmnn nnnn11cc ddx1bbUr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'c', 0), (b'd', 0), (b'b', 1)],
        modes: &[(M::Carry, true)],
        ar: AR,
        cdp: Some(0x232),
        ac: &[(0, 0x00_0002_0000), (1, 0x100)],
        mem: &[(0x230, 1), (0x231, 2), (0x232, 3)],
        want_ac: &[(0, 0xFF_FFFF_0000), (1, 0x106)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-159: LMS: ACy + X * Y, ACx = rnd(ACx + (X << 16)), % set as the assembler writes it",
        row: "10000110 mmmmmmnn nnnnddbb 110xxxxr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0), (b'b', 1), (b'r', 1)],
        modes: &[(M::Carry, true)],
        ar: AR,
        ac: &[(0, 0x8000), (1, 0x10)],
        mem: &[(0x230, 2), (0x231, 3)],
        want_ac: &[(0, 0x0003_0000), (1, 0x16)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "SPRU374G Table 6-2: LMS with % clear does not round",
        row: "10000110 mmmmmmnn nnnnddbb 110xxxxr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0), (b'b', 1)],
        ar: AR,
        ac: &[(0, 0x8000), (1, 0x10)],
        mem: &[(0x230, 2), (0x231, 3)],
        want_ac: &[(0, 0x0002_8000), (1, 0x16)],
        ..V::E
    },
    V {
        cite: "p. 5-440: SQDST: ACy + ACx(32-16)^2, ACx = (X << 16) - (Y << 16)",
        row: "10000110 mmmmmmnn nnnnddbb 1110xxxr", // not-a-model-name: an opcode bit pattern
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0), (b'b', 1)],
        modes: &[(M::Carry, false)],
        ar: AR,
        ac: &[(0, 0x00_0003_0000), (1, 0x10)],
        mem: &[(0x230, 5), (0x231, 2)],
        want_ac: &[(0, 0x0003_0000), (1, 0x19)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-7: ABDST: ACy + |ACx(32-16)|, ACx = (X << 16) - (Y << 16)",
        row: "10000110 mmmmmmnn nnnnddbb 1111xxxr",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0), (b'b', 1)],
        modes: &[(M::Carry, true)],
        ar: AR,
        ac: &[(0, 0xFF_FFFD_0000), (1, 0x10)],
        mem: &[(0x230, 2), (0x231, 5)],
        want_ac: &[(0, 0xFF_FFFD_0000), (1, 0x13)],
        want: &[(M::Carry, false)],
        ..V::E
    },
];
