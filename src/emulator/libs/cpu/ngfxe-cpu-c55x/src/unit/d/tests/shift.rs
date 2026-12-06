// SPDX-License-Identifier: MPL-2.0

//! Vectors of the shifter rows (`shift`). `SHIFTW` is a six-bit field: −1 is `3Fh`, −4 `3Ch`, −16 `30h`.

use super::V;
use crate::status::Mode as M;

/// The vectors.
pub(super) const V: &[V] = &[
    // ---- SFTS ACx, #SHIFTW, ACy (p. 5-428) ----
    V {
        cite: "p. 5-428: 4000 0000h << 1 overflows bit 31 into ACOVy, no saturation",
        row: "0001000E ddss0101 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 1)],
        modes: &[(M::Acov1, false)],
        ac: &[(0, 0x00_4000_0000)],
        want_ac: &[(1, 0x00_8000_0000)],
        want: &[(M::Acov1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-428: the same with SATD = 1",
        row: "0001000E ddss0101 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 1)],
        modes: &[(M::Satd, true)],
        ac: &[(0, 0x00_4000_0000)],
        want_ac: &[(1, 0x00_7FFF_FFFF)],
        want: &[(M::Acov1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-428: to the right, bit 39 extended by SXMD = 1",
        row: "0001000E ddss0101 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 0x3C)],
        ac: &[(0, 0xFF_8000_0010)],
        want_ac: &[(1, 0xFF_F800_0001)],
        want: &[(M::Acov1, false)],
        ..V::E
    },
    V {
        cite: "p. 5-428: M40 = 0 and SXMD = 0: 0 for the guard bits, shifted in with 0",
        row: "0001000E ddss0101 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 0x3C)],
        modes: &[(M::Sxmd, false)],
        ac: &[(0, 0xFF_8000_0010)],
        want_ac: &[(1, 0x00_0800_0001)],
        ..V::E
    },
    V {
        cite: "p. 5-428: M40 = 0 and SXMD = 1: bit 31 for the guard bits",
        row: "0001000E ddss0101 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 1)],
        ac: &[(0, 0x7F_0000_0001)],
        want_ac: &[(1, 2)],
        want: &[(M::Acov1, false)],
        ..V::E
    },
    V {
        cite: "p. 5-428: M40 = 1: the guard bits shift, overflow at bit 39",
        row: "0001000E ddss0101 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 1)],
        modes: &[(M::M40, true)],
        ac: &[(0, 0x7F_0000_0001)],
        want_ac: &[(1, 0xFE_0000_0002)],
        want: &[(M::Acov1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-430: SFTSC: the bit out, at bit 0 to the right, into CARRY",
        row: "0001000E ddss0110 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 0x3F)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 3)],
        want_ac: &[(1, 1)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-430: SFTSC by 0 clears CARRY",
        row: "0001000E ddss0110 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 0)],
        modes: &[(M::Carry, true)],
        ac: &[(0, 0x12_3456_789A)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-430: SFTSC to the left, the bit out at bit 31 with M40 = 0",
        row: "0001000E ddss0110 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 1)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 0x00_C000_0000)],
        want_ac: &[(1, 0xFF_8000_0000)],
        want: &[(M::Carry, true), (M::Acov1, false)],
        ..V::E
    },
    // ---- SFTL ACx, #SHIFTW, ACy (p. 5-419) ----
    V {
        cite: "p. 5-419: M40 = 0: on bits 31-0, the bit out of bit 31 into CARRY, the guard bits cleared",
        row: "0001000E ddss0111 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 1)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 0x8F_8000_0001)],
        want_ac: &[(1, 2)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-419: M40 = 0 to the right: 0 in at bit 31",
        row: "0001000E ddss0111 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 0x3F)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 0xFF_8000_0003)],
        want_ac: &[(1, 0x00_4000_0001)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-419: M40 = 1 to the right: 0 in at bit 39",
        row: "0001000E ddss0111 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 0x3F)],
        modes: &[(M::M40, true), (M::Carry, false)],
        ac: &[(0, 0xFF_8000_0003)],
        want_ac: &[(1, 0x7F_C000_0001)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-419: SFTL by 0 clears CARRY",
        row: "0001000E ddss0111 xxhhhhhh",
        f: &[(b's', 0), (b'd', 1), (b'h', 0)],
        modes: &[(M::Carry, true)],
        ac: &[(0, 0x00_1234_5678)],
        want_ac: &[(1, 0x00_1234_5678)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    // ---- by a temporary register (pp. 5-424 to 5-427, 5-418) ----
    V {
        cite: "p. 5-424: SFTS ACx, Tx, ACy: a negative count shifts right",
        row: "0101110E ddsstt01",
        f: &[(b'd', 1), (b's', 0), (b't', 1)],
        t: &[(1, 0xFFFE)],
        ac: &[(0, 8)],
        want_ac: &[(1, 2)],
        ..V::E
    },
    V {
        cite: "p. 5-424: a count above +31 saturates to 31 and reports an overflow",
        row: "0101110E ddsstt01",
        f: &[(b'd', 1), (b's', 0), (b't', 1)],
        modes: &[(M::Acov1, false)],
        t: &[(1, 0x0028)],
        ac: &[(0, 0)],
        want_ac: &[(1, 0)],
        want: &[(M::Acov1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-424: a count below -32 saturates to -32 and reports an overflow",
        row: "0101110E ddsstt01",
        f: &[(b'd', 1), (b's', 0), (b't', 1)],
        modes: &[(M::Acov1, false)],
        t: &[(1, 0xFFD0)],
        ac: &[(0, 0xFF_FFFF_FFFF)],
        want_ac: &[(1, 0xFF_FFFF_FFFF)],
        want: &[(M::Acov1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-425: C54CM = 1: the six low bits, -32..-17 taken modulo 16, nothing reported",
        row: "0101110E ddsstt01",
        f: &[(b'd', 1), (b's', 0), (b't', 1)],
        modes: &[(M::C54cm, true), (M::Acov1, false)],
        t: &[(1, 0x0028)],
        ac: &[(0, 0x1000)],
        want_ac: &[(1, 0x10)],
        want: &[(M::Acov1, false)],
        ..V::E
    },
    V {
        cite: "p. 5-426: SFTSC ACx, Tx, ACy: the bit out of bit 31 into CARRY",
        row: "0101110E ddsstt10",
        f: &[(b'd', 1), (b's', 0), (b't', 1)],
        modes: &[(M::Carry, true)],
        t: &[(1, 1)],
        ac: &[(0, 0x00_2000_0001)],
        want_ac: &[(1, 0x00_4000_0002)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-418: SFTL ACx, Tx, ACy",
        row: "0101110E ddsstt00",
        f: &[(b'd', 1), (b's', 0), (b't', 1)],
        modes: &[(M::Carry, true)],
        t: &[(1, 0xFFF0)],
        ac: &[(0, 0x12_ABCD_1234)],
        want_ac: &[(1, 0xABCD)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-418: SFTL: a count above +31 saturates silently",
        row: "0101110E ddsstt00",
        f: &[(b'd', 1), (b's', 0), (b't', 1)],
        modes: &[(M::Acov1, false)],
        t: &[(1, 0x0040)],
        ac: &[(0, 1)],
        want_ac: &[(1, 0x00_8000_0000)],
        want: &[(M::Acov1, false), (M::Carry, false)],
        ..V::E
    },
    // ---- SFTS dst, #1 / #-1 (pp. 5-433, 5-435) ----
    V {
        cite: "p. 5-435: SFTS ACx, #1",
        row: "0100010E 01x1DDDD",
        f: &[(b'D', 2)],
        ac: &[(2, 1)],
        want_ac: &[(2, 2)],
        ..V::E
    },
    V {
        cite: "p. 5-435: SFTS ACx, #1 overflowing with SATD = 1",
        row: "0100010E 01x1DDDD",
        f: &[(b'D', 2)],
        modes: &[(M::Satd, true)],
        ac: &[(2, 0x00_4000_0000)],
        want_ac: &[(2, 0x00_7FFF_FFFF)],
        want: &[(M::Acov2, true)],
        ..V::E
    },
    V {
        cite: "p. 5-436: SFTS Tx, #1: overflow at bit 15, SATA",
        row: "0100010E 01x1DDDD",
        f: &[(b'D', 4)],
        modes: &[(M::Sata, true)],
        t: &[(0, 0x4000)],
        want_t: &[(0, 0x7FFF)],
        ..V::E
    },
    V {
        cite: "p. 5-436: SFTS Tx, #1 wraps with SATA = 0",
        row: "0100010E 01x1DDDD",
        f: &[(b'D', 4)],
        t: &[(0, 0x4000)],
        want_t: &[(0, 0x8000)],
        ..V::E
    },
    V {
        cite: "p. 5-434: SFTS Tx, #-1: bit 15 extended",
        row: "0100010E 01x0DDDD",
        f: &[(b'D', 4)],
        t: &[(0, 0x8001)],
        want_t: &[(0, 0xC000)],
        ..V::E
    },
    V {
        cite: "p. 5-433: SFTS ACx, #-1",
        row: "0100010E 01x0DDDD",
        f: &[(b'D', 2)],
        ac: &[(2, 0xFF_8000_0001)],
        want_ac: &[(2, 0xFF_C000_0000)],
        ..V::E
    },
    // ---- SFTL dst, #1 / #-1 (pp. 5-421, 5-422) ----
    V {
        cite: "p. 5-421: SFTL ARx, #1: the bit out of bit 15 into CARRY",
        row: "0101000E DDDDx000",
        f: &[(b'D', 9)],
        modes: &[(M::Carry, false)],
        ar: &[(1, 0x8001)],
        want_ar: &[(1, 2)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-422: SFTL ARx, #-1: 0 in at bit 15",
        row: "0101000E DDDDx001",
        f: &[(b'D', 9)],
        modes: &[(M::Carry, false)],
        ar: &[(1, 0x8001)],
        want_ar: &[(1, 0x4000)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-421: SFTL ACx, #1 with M40 = 0: the guard bits cleared",
        row: "0101000E DDDDx000",
        f: &[(b'D', 3)],
        modes: &[(M::Carry, false)],
        ac: &[(3, 0x7F_8000_0001)],
        want_ac: &[(3, 2)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-422: SFTL ACx, #-1 with M40 = 0",
        row: "0101000E DDDDx001",
        f: &[(b'D', 3)],
        modes: &[(M::Carry, true)],
        ac: &[(3, 0x7F_0000_0002)],
        want_ac: &[(3, 1)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    // ---- SFTCC (p. 5-415) ----
    V {
        cite: "p. 5-415: two sign bits: shifted left, TCx cleared",
        row: "0101101E ddxxxx1q",
        f: &[(b'd', 0), (b'q', 0)],
        modes: &[(M::Tc1, true)],
        ac: &[(0, 0x00_1000_0000)],
        want_ac: &[(0, 0x00_2000_0000)],
        want: &[(M::Tc1, false)],
        ..V::E
    },
    V {
        cite: "p. 5-415: bits 31 and 30 differ: TCx set, no shift",
        row: "0101101E ddxxxx1q",
        f: &[(b'd', 0), (b'q', 1)],
        modes: &[(M::Tc2, false)],
        ac: &[(0, 0x00_4000_0000)],
        want_ac: &[(0, 0x00_4000_0000)],
        want: &[(M::Tc2, true)],
        ..V::E
    },
    V {
        cite: "p. 5-415: zero: TCx set",
        row: "0101101E ddxxxx1q",
        f: &[(b'd', 0), (b'q', 0)],
        modes: &[(M::Tc1, false)],
        ac: &[(0, 0)],
        want_ac: &[(0, 0)],
        want: &[(M::Tc1, true)],
        ..V::E
    },
    // ---- ROL, ROR (pp. 5-383, 5-385): selector 0 CARRY, 1 TC2 ----
    V {
        cite: "p. 5-383: ROL CARRY, ACx, TC2, ACy with M40 = 0",
        row: "0001001E SSSSxx11 DDDD0xio",
        f: &[(b'S', 1), (b'D', 0), (b'o', 0), (b'i', 1)],
        modes: &[(M::Tc2, true), (M::Carry, false)],
        ac: &[(1, 0x0F_8000_0001)],
        want_ac: &[(0, 3)],
        want: &[(M::Carry, true), (M::Tc2, true)],
        ..V::E
    },
    V {
        cite: "p. 5-385: ROR CARRY, ACx, TC2, ACy: CARRY in at bit 31, bit 0 out to TC2",
        row: "0001001E SSSSxx11 DDDD1xio",
        f: &[(b'S', 1), (b'D', 0), (b'i', 0), (b'o', 1)],
        modes: &[(M::Carry, true), (M::Tc2, true)],
        ac: &[(1, 0x0F_0000_0002)],
        want_ac: &[(0, 0x00_8000_0001)],
        want: &[(M::Tc2, false)],
        ..V::E
    },
    V {
        cite: "p. 5-383: ROL with M40 = 1: the bit out at bit 39",
        row: "0001001E SSSSxx11 DDDD0xio",
        f: &[(b'S', 1), (b'D', 0), (b'o', 0), (b'i', 0)],
        modes: &[(M::M40, true), (M::Carry, false)],
        ac: &[(1, 0x80_0000_0000)],
        want_ac: &[(0, 0)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-383: ROL into an AR register, 16 bits",
        row: "0001001E SSSSxx11 DDDD0xio",
        f: &[(b'S', 10), (b'D', 11), (b'o', 1), (b'i', 1)],
        modes: &[(M::Tc2, false)],
        ar: &[(2, 0x8000)],
        want_ar: &[(3, 0)],
        want: &[(M::Tc2, true)],
        ..V::E
    },
    V {
        cite: "p. 5-385: ROR CARRY, T0, CARRY, T1: one flag in and out",
        row: "0001001E SSSSxx11 DDDD1xio",
        f: &[(b'S', 4), (b'D', 5), (b'i', 0), (b'o', 0)],
        modes: &[(M::Carry, true)],
        t: &[(0, 1)],
        want_t: &[(1, 0x8000)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    // ---- AND, OR, XOR ACx << #SHIFTW, ACy (p. 5-77 and OR's, XOR's) ----
    V {
        cite: "p. 5-77: AND with the logical shift of bits 31-0, M40 = 0",
        row: "0001000E ddss0000 xxhhhhhh",
        f: &[(b's', 1), (b'd', 0), (b'h', 4)],
        modes: &[(M::Carry, true)],
        ac: &[(0, 0xFF_FFFF_FFFF), (1, 0x0F_0000_000F)],
        want_ac: &[(0, 0xF0)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-348: OR with a logical right shift",
        row: "0001000E ddss0001 xxhhhhhh",
        f: &[(b's', 1), (b'd', 0), (b'h', 0x3C)],
        ac: &[(0, 0x100), (1, 0xFF_0000_00F0)],
        want_ac: &[(0, 0x10F)],
        ..V::E
    },
    V {
        cite: "p. 5-516: XOR: C54CM = 1 shifts as if M40 = 1, the upper bits kept",
        row: "0001000E ddss0010 xxhhhhhh",
        f: &[(b's', 1), (b'd', 0), (b'h', 8)],
        modes: &[(M::C54cm, true)],
        ac: &[(0, 0), (1, 0x00_FF00_0000)],
        want_ac: &[(0, 0xFF_0000_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-516: XOR: C54CM = 0, M40 = 0 clears the upper bits",
        row: "0001000E ddss0010 xxhhhhhh",
        f: &[(b's', 1), (b'd', 0), (b'h', 8)],
        ac: &[(0, 0), (1, 0x00_FF00_0000)],
        want_ac: &[(0, 0)],
        ..V::E
    },
    // ---- ADD, SUB ACx << #SHIFTW, ACy (pp. 5-21, 5-470) ----
    V {
        cite: "p. 5-21: ADD ACx << #16, ACy",
        row: "0001000E ddss0011 xxhhhhhh",
        f: &[(b's', 1), (b'd', 0), (b'h', 16)],
        modes: &[(M::Carry, true)],
        ac: &[(0, 5), (1, 1)],
        want_ac: &[(0, 0x0001_0005)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-21 and SPRU371F §1.5.1: the shift's overflow detected and saturated before the addition",
        row: "0001000E ddss0011 xxhhhhhh",
        f: &[(b's', 1), (b'd', 0), (b'h', 1)],
        modes: &[(M::Satd, true), (M::Carry, false)],
        ac: &[(0, 0xFF_FFFF_FFFF), (1, 0x00_4000_0000)],
        want_ac: &[(0, 0x00_7FFF_FFFE)],
        want: &[(M::Acov0, true), (M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-21: the same without SATD: the wrapped shift added",
        row: "0001000E ddss0011 xxhhhhhh",
        f: &[(b's', 1), (b'd', 0), (b'h', 1)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 0xFF_FFFF_FFFF), (1, 0x00_4000_0000)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, true), (M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-21: C54CM = 1: the shift as if M40 = 1, not detected",
        row: "0001000E ddss0011 xxhhhhhh",
        f: &[(b's', 1), (b'd', 0), (b'h', 1)],
        modes: &[(M::C54cm, true), (M::Carry, false)],
        ac: &[(0, 0xFF_FFFF_FFFF), (1, 0x00_4000_0000)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, false), (M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-470: SUB ACx << #-1, ACy",
        row: "0001000E ddss0100 xxhhhhhh",
        f: &[(b's', 1), (b'd', 0), (b'h', 0x3F)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 5), (1, 4)],
        want_ac: &[(0, 3)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    // ---- ADD, SUB ACx << Tx, ACy (pp. 5-20, 5-468) ----
    V {
        cite: "p. 5-20: ADD ACx << Tx, ACy",
        row: "0101101E ddsstt00",
        f: &[(b'd', 0), (b's', 1), (b't', 0)],
        t: &[(0, 4)],
        ac: &[(0, 0x100), (1, 1)],
        want_ac: &[(0, 0x110)],
        ..V::E
    },
    V {
        cite: "p. 5-468: SUB ACx << Tx, ACy, a negative count",
        row: "0101101E ddsstt01",
        f: &[(b'd', 0), (b's', 1), (b't', 0)],
        t: &[(0, 0xFFFC)],
        ac: &[(0, 0x20), (1, 0x100)],
        want_ac: &[(0, 0x10)],
        ..V::E
    },
    // ---- a constant shifted (pp. 5-22, 5-23, 5-78, 5-79, 5-252, 5-253, 5-471, 5-472) ----
    V {
        cite: "p. 5-23: ADD K16 << #f",
        row: "01110000 KKKKKKKK KKKKKKKK ssddffff",
        f: &[(b'K', 1), (b's', 0), (b'd', 1), (b'f', 15)],
        ac: &[(0, 0)],
        want_ac: &[(1, 0x8000)],
        ..V::E
    },
    V {
        cite: "p. 5-23: K16 extended by SXMD = 1 before the shift",
        row: "01110000 KKKKKKKK KKKKKKKK ssddffff",
        f: &[(b'K', 0xFFFF), (b's', 0), (b'd', 1), (b'f', 15)],
        ac: &[(0, 0)],
        want_ac: &[(1, 0xFF_FFFF_8000)],
        ..V::E
    },
    V {
        cite: "p. 5-472: SUB K16 << #f",
        row: "01110001 KKKKKKKK KKKKKKKK ssddffff",
        f: &[(b'K', 1), (b's', 0), (b'd', 1), (b'f', 4)],
        ac: &[(0, 0x20)],
        want_ac: &[(1, 0x10)],
        ..V::E
    },
    V {
        cite: "p. 5-79: AND k16 << #f, zero-extended",
        row: "01110010 kkkkkkkk kkkkkkkk ssddffff",
        f: &[(b'k', 0xFFFF), (b's', 0), (b'd', 1), (b'f', 4)],
        ac: &[(0, 0xFF_FFFF_FFFF)],
        want_ac: &[(1, 0x000F_FFF0)],
        ..V::E
    },
    V {
        cite: "p. 5-351: OR k16 << #f",
        row: "01110011 kkkkkkkk kkkkkkkk ssddffff",
        f: &[(b'k', 1), (b's', 0), (b'd', 1), (b'f', 15)],
        ac: &[(0, 0xFF_0000_0000)],
        want_ac: &[(1, 0xFF_0000_8000)],
        ..V::E
    },
    V {
        cite: "p. 5-519: XOR k16 << #f",
        row: "01110100 kkkkkkkk kkkkkkkk ssddffff",
        f: &[(b'k', 0xFFFF), (b's', 0), (b'd', 1), (b'f', 0)],
        ac: &[(0, 0xFFFF)],
        want_ac: &[(1, 0)],
        ..V::E
    },
    V {
        cite: "p. 5-253: MOV K16 << #f, ACx, extended by SXMD = 1",
        row: "01110101 KKKKKKKK KKKKKKKK xxddffff",
        f: &[(b'K', 0xFFFE), (b'd', 2), (b'f', 3)],
        want_ac: &[(2, 0xFF_FFFF_FFF0)],
        ..V::E
    },
    V {
        cite: "p. 5-253: MOV K16 << #f, ACx, zero-extended by SXMD = 0",
        row: "01110101 KKKKKKKK KKKKKKKK xxddffff",
        f: &[(b'K', 0xFFFE), (b'd', 2), (b'f', 3)],
        modes: &[(M::Sxmd, false)],
        want_ac: &[(2, 0x0007_FFF0)],
        ..V::E
    },
    V {
        cite: "p. 5-22: ADD K16 << #16 overflowing bit 31",
        row: "01111010 KKKKKKKK KKKKKKKK ssdd000x",
        f: &[(b'K', 1), (b's', 0), (b'd', 1)],
        modes: &[(M::Acov1, false)],
        ac: &[(0, 0x00_7FFF_0000)],
        want_ac: &[(1, 0x00_8000_0000)],
        want: &[(M::Acov1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-471: SUB K16 << #16 borrowing",
        row: "01111010 KKKKKKKK KKKKKKKK ssdd001x",
        f: &[(b'K', 1), (b's', 0), (b'd', 1)],
        modes: &[(M::Carry, true)],
        ac: &[(0, 0)],
        want_ac: &[(1, 0xFF_FFFF_0000)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-78: AND k16 << #16",
        row: "01111010 kkkkkkkk kkkkkkkk ssdd010x",
        f: &[(b'k', 0xFFFF), (b's', 0), (b'd', 1)],
        ac: &[(0, 0xFF_FFFF_FFFF)],
        want_ac: &[(1, 0x00_FFFF_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-350: OR k16 << #16",
        row: "01111010 kkkkkkkk kkkkkkkk ssdd011x",
        f: &[(b'k', 0x1234), (b's', 0), (b'd', 1)],
        ac: &[(0, 0x5678)],
        want_ac: &[(1, 0x1234_5678)],
        ..V::E
    },
    V {
        cite: "p. 5-518: XOR k16 << #16",
        row: "01111010 kkkkkkkk kkkkkkkk ssdd100x",
        f: &[(b'k', 0xFFFF), (b's', 0), (b'd', 1)],
        ac: &[(0, 0x00_FFFF_1234)],
        want_ac: &[(1, 0x1234)],
        ..V::E
    },
    V {
        cite: "p. 5-252: MOV K16 << #16, ACx",
        row: "01111010 KKKKKKKK KKKKKKKK xxdd101x",
        f: &[(b'K', 0xFFFE), (b'd', 3)],
        want_ac: &[(3, 0xFF_FFFE_0000)],
        want: &[(M::Acov3, false)],
        ..V::E
    },
    V {
        cite: "p. 5-252: MOV K16 << #16 zero-extended by SXMD = 0 overflows bit 31; SATD saturates",
        row: "01111010 KKKKKKKK KKKKKKKK xxdd101x",
        f: &[(b'K', 0xFFFE), (b'd', 3)],
        modes: &[(M::Sxmd, false), (M::Satd, true)],
        want_ac: &[(3, 0x00_7FFF_FFFF)],
        want: &[(M::Acov3, true)],
        ..V::E
    },
];
