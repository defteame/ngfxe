// SPDX-License-Identifier: MPL-2.0

//! Vectors of the ALU rows (`alu`).

use super::V;
use crate::status::Mode as M;

/// `*abs16(#k16)`: the operand byte (the extension is the address).
const ABS: u32 = 0x11;

/// The vectors.
pub(super) const V: &[V] = &[
    // ---- ADD [src,] dst (p. 5-14) ----
    V {
        cite: "p. 5-14: 7FFF FFFFh + 1 overflows bit 31, no carry out of bit 31, no saturation",
        row: "0010010E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, true), (M::Acov0, false)],
        ac: &[(0, 0x00_7FFF_FFFF), (1, 1)],
        want_ac: &[(0, 0x00_8000_0000)],
        want: &[(M::Acov0, true), (M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-14: the same with SATD = 1 saturates to 00 7FFF FFFFh",
        row: "0010010E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Satd, true)],
        ac: &[(0, 0x00_7FFF_FFFF), (1, 1)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, true), (M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-14: with M40 = 1 no overflow below bit 39",
        row: "0010010E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::M40, true), (M::Satd, true)],
        ac: &[(0, 0x00_7FFF_FFFF), (1, 1)],
        want_ac: &[(0, 0x00_8000_0000)],
        want: &[(M::Acov0, false), (M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-14: -1 + 1 carries out of bit 31",
        row: "0010010E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 0xFF_FFFF_FFFF), (1, 1)],
        want_ac: &[(0, 0)],
        want: &[(M::Acov0, false), (M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-14: a T source extended by SXMD = 1",
        row: "0010010E SSSSDDDD",
        f: &[(b'S', 4), (b'D', 0)],
        modes: &[(M::Carry, true)],
        t: &[(0, 0x8000)],
        want_ac: &[(0, 0xFF_FFFF_8000)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-14: a T source zero-extended by SXMD = 0",
        row: "0010010E SSSSDDDD",
        f: &[(b'S', 4), (b'D', 0)],
        modes: &[(M::Sxmd, false)],
        t: &[(0, 0x8000)],
        want_ac: &[(0, 0x00_0000_8000)],
        ..V::E
    },
    V {
        cite: "p. 5-14: into a T register in the A unit, 16 bits, overflow wraps with SATA = 0, CARRY left",
        row: "0010010E SSSSDDDD",
        f: &[(b'S', 9), (b'D', 4)],
        modes: &[(M::Carry, true)],
        t: &[(0, 0x7FFF)],
        ar: &[(1, 1)],
        want_t: &[(0, 0x8000)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-14: into a T register, SATA = 1 saturates to 7FFFh",
        row: "0010010E SSSSDDDD",
        f: &[(b'S', 9), (b'D', 4)],
        modes: &[(M::Sata, true)],
        t: &[(0, 0x7FFF)],
        ar: &[(1, 1)],
        want_t: &[(0, 0x7FFF)],
        ..V::E
    },
    V {
        cite: "p. 5-14: an accumulator source into a T register: its bits 15-0",
        row: "0010010E SSSSDDDD",
        f: &[(b'S', 0), (b'D', 5)],
        ac: &[(0, 0x12_3456_789A)],
        t: &[(1, 1)],
        want_t: &[(1, 0x789B)],
        ..V::E
    },
    // ---- ADD k4, dst (p. 5-15) ----
    V {
        cite: "p. 5-15: k4 into an accumulator",
        row: "0100000E kkkkDDDD",
        f: &[(b'k', 15), (b'D', 2)],
        ac: &[(2, 1)],
        want_ac: &[(2, 0x10)],
        want: &[(M::Acov2, false), (M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-15: k4 into an AR register, 16 bits",
        row: "0100000E kkkkDDDD",
        f: &[(b'k', 1), (b'D', 11)],
        ar: &[(3, 0xFFFF)],
        want_ar: &[(3, 0)],
        ..V::E
    },
    // ---- ADD K16, [src,] dst (p. 5-16) ----
    V {
        cite: "p. 5-16: K16 extended by SXMD = 1",
        row: "01111011 KKKKKKKK KKKKKKKK DDDDSSSS",
        f: &[(b'K', 0xFFFE), (b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, true)],
        ac: &[(1, 1)],
        want_ac: &[(0, 0xFF_FFFF_FFFF)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-16: K16 zero-extended by SXMD = 0",
        row: "01111011 KKKKKKKK KKKKKKKK DDDDSSSS",
        f: &[(b'K', 0xFFFE), (b'S', 1), (b'D', 0)],
        modes: &[(M::Sxmd, false)],
        ac: &[(1, 1)],
        want_ac: &[(0, 0x00_0000_FFFF)],
        ..V::E
    },
    V {
        cite: "p. 5-16: into an AR register, 16 bits",
        row: "01111011 KKKKKKKK KKKKKKKK DDDDSSSS",
        f: &[(b'K', 0x1000), (b'S', 10), (b'D', 11)],
        ar: &[(2, 0x7000)],
        want_ar: &[(3, 0x8000)],
        ..V::E
    },
    // ---- ADD Smem, [src,] dst (p. 5-18) ----
    V {
        cite: "p. 5-18: the word extended by SXMD; 8000h + FFFF 8000h carries out of bit 31",
        row: "11010110 MMMMMMMM DDDDSSSS",
        f: &[(b'M', ABS), (b'S', 1), (b'D', 2)],
        ext: Some(0x200),
        modes: &[(M::Carry, false)],
        ac: &[(1, 0x8000), (2, 0x55)],
        mem: &[(0x200, 0x8000)],
        want_ac: &[(2, 0)],
        want: &[(M::Carry, true), (M::Acov2, false)],
        ..V::E
    },
    // ---- SUB (pp. 5-459 to 5-466) ----
    V {
        cite: "p. 5-459: FF 8000 0000h - 1 overflows, SATD saturates to FF 8000 0000h, no borrow",
        row: "0010011E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Satd, true), (M::Carry, false)],
        ac: &[(0, 0xFF_8000_0000), (1, 1)],
        want_ac: &[(0, 0xFF_8000_0000)],
        want: &[(M::Acov0, true), (M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-459: the same without SATD keeps the 40-bit result",
        row: "0010011E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        ac: &[(0, 0xFF_8000_0000), (1, 1)],
        want_ac: &[(0, 0xFF_7FFF_FFFF)],
        want: &[(M::Acov0, true), (M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-459: 0 - 1 borrows: CARRY cleared",
        row: "0010011E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, true)],
        ac: &[(0, 0), (1, 1)],
        want_ac: &[(0, 0xFF_FFFF_FFFF)],
        want: &[(M::Acov0, false), (M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-461: k4 from a T register, SATA = 1 saturates to 8000h",
        row: "0100001E kkkkDDDD",
        f: &[(b'k', 1), (b'D', 6)],
        modes: &[(M::Sata, true)],
        t: &[(2, 0x8000)],
        want_t: &[(2, 0x8000)],
        ..V::E
    },
    V {
        cite: "p. 5-461: k4 from a T register, SATA = 0 wraps",
        row: "0100001E kkkkDDDD",
        f: &[(b'k', 1), (b'D', 6)],
        t: &[(2, 0x8000)],
        want_t: &[(2, 0x7FFF)],
        ..V::E
    },
    V {
        cite: "p. 5-463: dst = src - K16",
        row: "01111100 KKKKKKKK KKKKKKKK DDDDSSSS",
        f: &[(b'K', 1), (b'S', 0), (b'D', 1)],
        modes: &[(M::Carry, true)],
        ac: &[(0, 0)],
        want_ac: &[(1, 0xFF_FFFF_FFFF)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-465: dst = src - Smem",
        row: "11010111 MMMMMMMM DDDDSSSS",
        f: &[(b'M', ABS), (b'S', 3), (b'D', 3)],
        ext: Some(0x201),
        modes: &[(M::Carry, false)],
        ac: &[(3, 5)],
        mem: &[(0x201, 1)],
        want_ac: &[(3, 4)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-467: dst = Smem - src",
        row: "11011000 MMMMMMMM DDDDSSSS",
        f: &[(b'M', ABS), (b'S', 4), (b'D', 0)],
        ext: Some(0x202),
        modes: &[(M::Carry, true)],
        t: &[(0, 7)],
        mem: &[(0x202, 5)],
        want_ac: &[(0, 0xFF_FFFF_FFFE)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-467: dst = Smem - src into a T register",
        row: "11011000 MMMMMMMM DDDDSSSS",
        f: &[(b'M', ABS), (b'S', 4), (b'D', 5)],
        ext: Some(0x202),
        t: &[(0, 7)],
        mem: &[(0x202, 5)],
        want_t: &[(1, 0xFFFE)],
        ..V::E
    },
    // ---- AND, OR, XOR (pp. 5-73 to 5-80, 5-347 to 5-354, 5-515 to 5-522) ----
    V {
        cite: "p. 5-73: AND of two accumulators on 40 bits",
        row: "0010100E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        ac: &[(0, 0xFF_FFFF_00FF), (1, 0x0F_0F0F_0F0F)],
        want_ac: &[(0, 0x0F_0F0F_000F)],
        ..V::E
    },
    V {
        cite: "p. 5-73: an AR source zero-extended",
        row: "0010100E SSSSDDDD",
        f: &[(b'S', 9), (b'D', 0)],
        ac: &[(0, 0xFF_FFFF_FFFF)],
        ar: &[(1, 0x8001)],
        want_ac: &[(0, 0x00_0000_8001)],
        ..V::E
    },
    V {
        cite: "p. 5-347: OR into an AR register, 16 bits",
        row: "0010101E SSSSDDDD",
        f: &[(b'S', 4), (b'D', 10)],
        t: &[(0, 0x00F0)],
        ar: &[(2, 0x0F00)],
        want_ar: &[(2, 0x0FF0)],
        ..V::E
    },
    V {
        cite: "p. 5-515: XOR of an accumulator's bits 15-0 into a T register",
        row: "0010110E SSSSDDDD",
        f: &[(b'S', 0), (b'D', 7)],
        ac: &[(0, 0x12_3456_FFFF)],
        t: &[(3, 0x0F0F)],
        want_t: &[(3, 0xF0F0)],
        ..V::E
    },
    V {
        cite: "p. 5-74: AND k8, src, dst zero-extended",
        row: "0001100E kkkkkkkk DDDDSSSS",
        f: &[(b'k', 0x0F), (b'S', 1), (b'D', 0)],
        ac: &[(0, 0x33), (1, 0xFF_FFFF_FFFF)],
        want_ac: &[(0, 0x0F)],
        ..V::E
    },
    V {
        cite: "p. 5-348: OR k8, src, dst in the A unit",
        row: "0001101E kkkkkkkk DDDDSSSS",
        f: &[(b'k', 0x80), (b'S', 8), (b'D', 9)],
        ar: &[(0, 1), (1, 0xFFFF)],
        want_ar: &[(1, 0x0081)],
        ..V::E
    },
    V {
        cite: "p. 5-516: XOR k8, src, dst",
        row: "0001110E kkkkkkkk DDDDSSSS",
        f: &[(b'k', 0xFF), (b'S', 4), (b'D', 4)],
        t: &[(0, 0x00F0)],
        want_t: &[(0, 0x000F)],
        ..V::E
    },
    V {
        cite: "p. 5-75: AND k16, ACx, ARx: the accumulator's bits 15-0 in the A unit (the reset handler's row)",
        row: "01111101 kkkkkkkk kkkkkkkk DDDDSSSS",
        f: &[(b'k', 0xFFFF), (b'S', 0), (b'D', 14)],
        ac: &[(0, 0x12_3456_ABCD)],
        ar: &[(6, 0x1111)],
        want_ar: &[(6, 0xABCD)],
        ..V::E
    },
    V {
        cite: "p. 5-75: AND k16 into an accumulator zero-extended",
        row: "01111101 kkkkkkkk kkkkkkkk DDDDSSSS",
        f: &[(b'k', 0x0F0F), (b'S', 1), (b'D', 2)],
        ac: &[(1, 0xFF_FFFF_FFFF)],
        want_ac: &[(2, 0x0F0F)],
        ..V::E
    },
    V {
        cite: "p. 5-349: OR k16 keeps the guard bits",
        row: "01111110 kkkkkkkk kkkkkkkk DDDDSSSS",
        f: &[(b'k', 0x8000), (b'S', 0), (b'D', 0)],
        ac: &[(0, 0xFF_0000_0000)],
        want_ac: &[(0, 0xFF_0000_8000)],
        ..V::E
    },
    V {
        cite: "p. 5-517: XOR k16 with an AR source zero-extended",
        row: "01111111 kkkkkkkk kkkkkkkk DDDDSSSS",
        f: &[(b'k', 0xFFFF), (b'S', 9), (b'D', 1)],
        ar: &[(1, 0x1234)],
        want_ac: &[(1, 0xEDCB)],
        ..V::E
    },
    V {
        cite: "p. 5-76: AND Smem, src, dst, the word zero-extended",
        row: "11011001 MMMMMMMM DDDDSSSS",
        f: &[(b'M', ABS), (b'S', 1), (b'D', 1)],
        ext: Some(0x203),
        ac: &[(1, 0xFF_FFFF_FFFF)],
        mem: &[(0x203, 0xFF00)],
        want_ac: &[(1, 0xFF00)],
        ..V::E
    },
    V {
        cite: "p. 5-350: OR Smem, src, dst in the A unit",
        row: "11011010 MMMMMMMM DDDDSSSS",
        f: &[(b'M', ABS), (b'S', 4), (b'D', 5)],
        ext: Some(0x204),
        t: &[(0, 0xF000)],
        mem: &[(0x204, 0x00FF)],
        want_t: &[(1, 0xF0FF)],
        ..V::E
    },
    V {
        cite: "p. 5-518: XOR Smem, src, dst",
        row: "11011011 MMMMMMMM DDDDSSSS",
        f: &[(b'M', ABS), (b'S', 0), (b'D', 0)],
        ext: Some(0x205),
        ac: &[(0, 0x80_0000_FFFF)],
        mem: &[(0x205, 0xFFFF)],
        want_ac: &[(0, 0x80_0000_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-80: AND k16, Smem in the A unit",
        row: "11110100 MMMMMMMM kkkkkkkk kkkkkkkk",
        f: &[(b'M', ABS), (b'k', 0x00FF)],
        ext: Some(0x206),
        mem: &[(0x206, 0x1234)],
        want_mem: &[(0x206, 0x0034)],
        ..V::E
    },
    V {
        cite: "p. 5-354: OR k16, Smem",
        row: "11110101 MMMMMMMM kkkkkkkk kkkkkkkk",
        f: &[(b'M', ABS), (b'k', 0x0034)],
        ext: Some(0x206),
        mem: &[(0x206, 0x1200)],
        want_mem: &[(0x206, 0x1234)],
        ..V::E
    },
    V {
        cite: "p. 5-522: XOR k16, Smem",
        row: "11110110 MMMMMMMM kkkkkkkk kkkkkkkk",
        f: &[(b'M', ABS), (b'k', 0x00FF)],
        ext: Some(0x206),
        mem: &[(0x206, 0xFFFF)],
        want_mem: &[(0x206, 0xFF00)],
        ..V::E
    },
    // ---- NOT (p. 5-345) ----
    V {
        cite: "p. 5-345: NOT on 40 bits",
        row: "0011011E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 2)],
        ac: &[(1, 0)],
        want_ac: &[(2, 0xFF_FFFF_FFFF)],
        ..V::E
    },
    V {
        cite: "p. 5-345: an AR source zero-extended before the complement",
        row: "0011011E SSSSDDDD",
        f: &[(b'S', 8), (b'D', 0)],
        ar: &[(0, 0x00FF)],
        want_ac: &[(0, 0xFF_FFFF_FF00)],
        ..V::E
    },
    V {
        cite: "p. 5-345: into a T register, the accumulator's bits 15-0",
        row: "0011011E SSSSDDDD",
        f: &[(b'S', 0), (b'D', 4)],
        ac: &[(0, 0x12_3456_00FF)],
        want_t: &[(0, 0xFF00)],
        ..V::E
    },
    // ---- ADD K16, Smem (p. 5-32) ----
    V {
        cite: "p. 5-32: 7FFFh + 1 overflows bit 31: ACOV0, the word wraps with SATD = 0",
        row: "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
        f: &[(b'M', ABS), (b'K', 1)],
        ext: Some(0x207),
        modes: &[(M::Carry, true), (M::Acov0, false)],
        mem: &[(0x207, 0x7FFF)],
        want_mem: &[(0x207, 0x8000)],
        want: &[(M::Acov0, true), (M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-32: with SATD = 1 the stored word saturates to 7FFFh",
        row: "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
        f: &[(b'M', ABS), (b'K', 1)],
        ext: Some(0x207),
        modes: &[(M::Satd, true)],
        mem: &[(0x207, 0x7FFF)],
        want_mem: &[(0x207, 0x7FFF)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-32: FFFFh + 1 carries out of bit 31",
        row: "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
        f: &[(b'M', ABS), (b'K', 1)],
        ext: Some(0x207),
        modes: &[(M::Carry, false)],
        mem: &[(0x207, 0xFFFF)],
        want_mem: &[(0x207, 0)],
        want: &[(M::Acov0, false), (M::Carry, true)],
        ..V::E
    },
    // ---- CMP, CMPAND, CMPOR (pp. 5-137 to 5-148); RELOP 0 ==, 1 <, 2 >=, 3 != ----
    V {
        cite: "p. 5-137: two accumulators compared on bits 31-0 with M40 = 0",
        row: "0001001E SSSSRR00 DDDDxuxq",
        f: &[(b'S', 0), (b'R', 0), (b'D', 1), (b'q', 0)],
        modes: &[(M::Tc1, false)],
        ac: &[(0, 0x01_0000_0005), (1, 5)],
        want: &[(M::Tc1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-137: on 40 bits with M40 = 1",
        row: "0001001E SSSSRR00 DDDDxuxq",
        f: &[(b'S', 0), (b'R', 0), (b'D', 1), (b'q', 0)],
        modes: &[(M::M40, true), (M::Tc1, true)],
        ac: &[(0, 0x01_0000_0005), (1, 5)],
        want: &[(M::Tc1, false)],
        ..V::E
    },
    V {
        cite: "p. 5-137: on 40 bits with C54CM = 1",
        row: "0001001E SSSSRR00 DDDDxuxq",
        f: &[(b'S', 0), (b'R', 0), (b'D', 1), (b'q', 0)],
        modes: &[(M::C54cm, true), (M::Tc1, true)],
        ac: &[(0, 0x01_0000_0005), (1, 5)],
        want: &[(M::Tc1, false)],
        ..V::E
    },
    V {
        cite: "p. 5-137: signed 32-bit: 8000 0000h < 0",
        row: "0001001E SSSSRR00 DDDDxuxq",
        f: &[(b'S', 0), (b'R', 1), (b'D', 1), (b'q', 1)],
        modes: &[(M::Tc2, false)],
        ac: &[(0, 0x00_8000_0000), (1, 0)],
        want: &[(M::Tc2, true)],
        ..V::E
    },
    V {
        cite: "p. 5-137: CMPU, unsigned 32-bit: 8000 0000h is not < 0",
        row: "0001001E SSSSRR00 DDDDxuxq",
        f: &[(b'S', 0), (b'R', 1), (b'D', 1), (b'q', 1), (b'u', 1)],
        modes: &[(M::Tc2, true)],
        ac: &[(0, 0x00_8000_0000), (1, 0)],
        want: &[(M::Tc2, false)],
        ..V::E
    },
    V {
        cite: "p. 5-137: T and AR registers, signed 16-bit",
        row: "0001001E SSSSRR00 DDDDxuxq",
        f: &[(b'S', 4), (b'R', 2), (b'D', 9), (b'q', 0)],
        modes: &[(M::Tc1, true)],
        t: &[(0, 0x8000)],
        ar: &[(1, 1)],
        want: &[(M::Tc1, false)],
        ..V::E
    },
    V {
        cite: "p. 5-137: CMPU, T and AR registers, unsigned 16-bit",
        row: "0001001E SSSSRR00 DDDDxuxq",
        f: &[(b'S', 4), (b'R', 2), (b'D', 9), (b'q', 0), (b'u', 1)],
        modes: &[(M::Tc1, false)],
        t: &[(0, 0x8000)],
        ar: &[(1, 1)],
        want: &[(M::Tc1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-137: an accumulator against a T register: its bits 15-0",
        row: "0001001E SSSSRR00 DDDDxuxq",
        f: &[(b'S', 2), (b'R', 3), (b'D', 7), (b'q', 0)],
        modes: &[(M::Tc1, true)],
        ac: &[(2, 0xFF_FFFF_1234)],
        t: &[(3, 0x1234)],
        want: &[(M::Tc1, false)],
        ..V::E
    },
    V {
        cite: "p. 5-140: CMPAND ..., TC2, TC1: TC1 = true & TC2 (0)",
        row: "0001001E SSSSRR01 DDDD0upq",
        f: &[(b'S', 0), (b'R', 0), (b'D', 1), (b'p', 1), (b'q', 0)],
        modes: &[(M::Tc1, true), (M::Tc2, false)],
        ac: &[(0, 5), (1, 5)],
        want: &[(M::Tc1, false), (M::Tc2, false)],
        ..V::E
    },
    V {
        cite: "p. 5-140: CMPAND ..., TC2, TC1: TC1 = true & TC2 (1)",
        row: "0001001E SSSSRR01 DDDD0upq",
        f: &[(b'S', 0), (b'R', 0), (b'D', 1), (b'p', 1), (b'q', 0)],
        modes: &[(M::Tc1, false), (M::Tc2, true)],
        ac: &[(0, 5), (1, 5)],
        want: &[(M::Tc1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-142: CMPAND ..., !TC2, TC1: TC1 = true & !TC2",
        row: "0001001E SSSSRR01 DDDD1upq",
        f: &[(b'S', 0), (b'R', 0), (b'D', 1), (b'p', 1), (b'q', 0)],
        modes: &[(M::Tc1, false), (M::Tc2, false)],
        ac: &[(0, 5), (1, 5)],
        want: &[(M::Tc1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-145: CMPOR ..., TC1, TC2: TC2 = false | TC1",
        row: "0001001E SSSSRR10 DDDD0upq",
        f: &[(b'S', 0), (b'R', 3), (b'D', 1), (b'p', 0), (b'q', 1)],
        modes: &[(M::Tc1, true), (M::Tc2, false)],
        ac: &[(0, 5), (1, 5)],
        want: &[(M::Tc2, true)],
        ..V::E
    },
    V {
        cite: "p. 5-147: CMPOR ..., !TC1, TC2: TC2 = false | !TC1",
        row: "0001001E SSSSRR10 DDDD1upq",
        f: &[(b'S', 0), (b'R', 3), (b'D', 1), (b'p', 0), (b'q', 1)],
        modes: &[(M::Tc1, true), (M::Tc2, true)],
        ac: &[(0, 5), (1, 5)],
        want: &[(M::Tc2, false)],
        ..V::E
    },
    V {
        cite: "p. 5-135: CMP Smem == K16, TC1: equal",
        row: "11110000 MMMMMMMM KKKKKKKK KKKKKKKK",
        f: &[(b'M', ABS), (b'K', 0x1234)],
        ext: Some(0x208),
        modes: &[(M::Tc1, false)],
        mem: &[(0x208, 0x1234)],
        want: &[(M::Tc1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-135: CMP Smem == K16, TC1: not equal",
        row: "11110000 MMMMMMMM KKKKKKKK KKKKKKKK",
        f: &[(b'M', ABS), (b'K', 2)],
        ext: Some(0x208),
        modes: &[(M::Tc1, true)],
        mem: &[(0x208, 1)],
        want: &[(M::Tc1, false)],
        ..V::E
    },
    V {
        cite: "p. 5-135: CMP Smem == K16, TC2",
        row: "11110001 MMMMMMMM KKKKKKKK KKKKKKKK",
        f: &[(b'M', ABS), (b'K', 0xFFFF)],
        ext: Some(0x208),
        modes: &[(M::Tc2, false), (M::Tc1, false)],
        mem: &[(0x208, 0xFFFF)],
        want: &[(M::Tc2, true), (M::Tc1, false)],
        ..V::E
    },
    // ---- MAX, MIN (pp. 5-219, 5-228) ----
    V {
        cite: "p. 5-219: the source greater: taken, CARRY = 0",
        row: "0010111E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, true)],
        ac: &[(0, 3), (1, 5)],
        want_ac: &[(0, 5)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-219: M40 = 0 compares bits 31-0 signed: 00 8000 0000h is less than 1",
        row: "0010111E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 1), (1, 0x00_8000_0000)],
        want_ac: &[(0, 1)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-219: M40 = 1 compares 40 bits",
        row: "0010111E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::M40, true), (M::Carry, true)],
        ac: &[(0, 1), (1, 0x00_8000_0000)],
        want_ac: &[(0, 0x00_8000_0000)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-219: a T source extended by SXMD = 1: -1 > -2",
        row: "0010111E SSSSDDDD",
        f: &[(b'S', 4), (b'D', 2)],
        t: &[(0, 0xFFFF)],
        ac: &[(2, 0xFF_FFFF_FFFE)],
        want_ac: &[(2, 0xFF_FFFF_FFFF)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-219: a T source zero-extended by SXMD = 0",
        row: "0010111E SSSSDDDD",
        f: &[(b'S', 4), (b'D', 2)],
        modes: &[(M::Sxmd, false)],
        t: &[(0, 0xFFFF)],
        ac: &[(2, 0xFF_FFFF_FFFE)],
        want_ac: &[(2, 0xFFFF)],
        ..V::E
    },
    V {
        cite: "p. 5-220: into a T register, 16-bit signed, CARRY left",
        row: "0010111E SSSSDDDD",
        f: &[(b'S', 0), (b'D', 5)],
        modes: &[(M::Carry, true)],
        ac: &[(0, 0x77_0000_0005)],
        t: &[(1, 0xFFFF)],
        want_t: &[(1, 5)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-220: C54CM = 1 compares the source with AC1, the destination taking AC1",
        row: "0010111E SSSSDDDD",
        f: &[(b'S', 9), (b'D', 0)],
        modes: &[(M::C54cm, true), (M::Carry, false)],
        ar: &[(1, 2)],
        ac: &[(0, 0x99), (1, 7)],
        want_ac: &[(0, 7)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-219: MAX, a tie on bits 31-0 (M40 = 0): the source not taken, CARRY = 1, the destination's guard \
               bits kept",
        row: "0010111E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 0xFF_0000_0005), (1, 5)],
        want_ac: &[(0, 0xFF_0000_0005)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-228: MIN, a tie on bits 31-0: the source not taken, CARRY = 1, the destination kept",
        row: "0011000E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 0xFF_0000_0005), (1, 5)],
        want_ac: &[(0, 0xFF_0000_0005)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-228: MIN, the source smaller",
        row: "0011000E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, true)],
        ac: &[(0, 0), (1, 0xFF_FFFF_FFFF)],
        want_ac: &[(0, 0xFF_FFFF_FFFF)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-229: MIN into an AR register",
        row: "0011000E SSSSDDDD",
        f: &[(b'S', 5), (b'D', 8)],
        t: &[(1, 0x8000)],
        ar: &[(0, 1)],
        want_ar: &[(0, 0x8000)],
        ..V::E
    },
    // ---- ABS (p. 5-9) ----
    V {
        cite: "p. 5-9: bit 31 set with M40 = 0: negated; CARRY = 0 for a non-zero result",
        row: "0011001E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, true)],
        ac: &[(1, 0xFF_FFFF_FFFB)],
        want_ac: &[(0, 5)],
        want: &[(M::Carry, false), (M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-9: 00 8000 0000h has bit 31 set with M40 = 0: the 40-bit content negated",
        row: "0011001E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        ac: &[(1, 0x00_8000_0000)],
        want_ac: &[(0, 0xFF_8000_0000)],
        want: &[(M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-9: FF 8000 0000h negated overflows; SATD saturates",
        row: "0011001E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Satd, true)],
        ac: &[(1, 0xFF_8000_0000)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, true), (M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-9: a zero result sets CARRY",
        row: "0011001E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 0x55), (1, 0)],
        want_ac: &[(0, 0)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-9: M40 = 1 takes the sign at bit 39",
        row: "0011001E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::M40, true)],
        ac: &[(1, 0x00_8000_0000)],
        want_ac: &[(0, 0x00_8000_0000)],
        want: &[(M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-9: into a T register: 8000h overflows at bit 15, SATA saturates",
        row: "0011001E SSSSDDDD",
        f: &[(b'S', 4), (b'D', 10)],
        modes: &[(M::Sata, true)],
        t: &[(0, 0x8000)],
        want_ar: &[(2, 0x7FFF)],
        ..V::E
    },
    V {
        cite: "p. 5-9: an AR source extended by SXMD",
        row: "0011001E SSSSDDDD",
        f: &[(b'S', 9), (b'D', 0)],
        ar: &[(1, 0xFFFF)],
        want_ac: &[(0, 1)],
        ..V::E
    },
    // ---- NEG (p. 5-342) ----
    V {
        cite: "p. 5-342: a non-zero source clears CARRY",
        row: "0011010E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, true)],
        ac: &[(1, 1)],
        want_ac: &[(0, 0xFF_FFFF_FFFF)],
        want: &[(M::Carry, false), (M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-342: a zero source sets CARRY",
        row: "0011010E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 0x55), (1, 0)],
        want_ac: &[(0, 0)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-342: -(FF 8000 0000h) overflows with M40 = 0",
        row: "0011010E SSSSDDDD",
        f: &[(b'S', 1), (b'D', 0)],
        ac: &[(1, 0xFF_8000_0000)],
        want_ac: &[(0, 0x00_8000_0000)],
        want: &[(M::Acov0, true), (M::Carry, false)],
        ..V::E
    },
    V {
        cite: "p. 5-343: into a T register in the A unit, CARRY left",
        row: "0011010E SSSSDDDD",
        f: &[(b'S', 4), (b'D', 5)],
        modes: &[(M::Carry, true)],
        t: &[(0, 2)],
        want_t: &[(1, 0xFFFE)],
        want: &[(M::Carry, true)],
        ..V::E
    },
];
