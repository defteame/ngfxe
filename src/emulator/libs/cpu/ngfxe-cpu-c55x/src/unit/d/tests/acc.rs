// SPDX-License-Identifier: MPL-2.0

//! Vectors of the load, store and move rows (`acc`).

use super::V;
use crate::status::Mode as M;

/// `*abs16(#k16)`.
const ABS: u32 = 0x11;

/// The dual operands: AR2 → X, AR3 → Y.
const AR: &[(u8, u16)] = &[(2, 0x230), (3, 0x231)];

/// The vectors.
pub(super) const V: &[V] = &[
    // ---- loads (pp. 5-240 to 5-249) ----
    V {
        cite: "p. 5-243: MOV Smem << #16, ACx, extended by SXMD = 1",
        row: "101100dd MMMMMMMM",
        f: &[(b'd', 1), (b'M', ABS)],
        ext: Some(0x250),
        mem: &[(0x250, 0x8000)],
        want_ac: &[(1, 0xFF_8000_0000)],
        want: &[(M::Acov1, false)],
        ..V::E
    },
    V {
        cite: "p. 5-243: SXMD = 0: 00 8000 0000h overflows bit 31",
        row: "101100dd MMMMMMMM",
        f: &[(b'd', 1), (b'M', ABS)],
        ext: Some(0x250),
        modes: &[(M::Sxmd, false)],
        mem: &[(0x250, 0x8000)],
        want_ac: &[(1, 0x00_8000_0000)],
        want: &[(M::Acov1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-244: MOV Smem, ACx: extended by SXMD",
        row: "11011111 MMMMMMMM xxdd010u",
        f: &[(b'M', ABS), (b'd', 2)],
        ext: Some(0x250),
        mem: &[(0x250, 0x8000)],
        want_ac: &[(2, 0xFF_FFFF_8000)],
        ..V::E
    },
    V {
        cite: "p. 5-244: MOV uns(Smem), ACx: zero-extended",
        row: "11011111 MMMMMMMM xxdd010u",
        f: &[(b'M', ABS), (b'd', 2), (b'u', 1)],
        ext: Some(0x250),
        mem: &[(0x250, 0x8000)],
        want_ac: &[(2, 0x8000)],
        ..V::E
    },
    V {
        cite: "p. 5-240: MOV Smem << Tx, ACx",
        row: "11011101 MMMMMMMM xrddtt11",
        f: &[(b'M', ABS), (b'd', 0), (b't', 0)],
        ext: Some(0x250),
        t: &[(0, 8)],
        mem: &[(0x250, 0x1234)],
        want_ac: &[(0, 0x0012_3400)],
        ..V::E
    },
    V {
        cite: "p. 5-240: MOV rnd(Smem << Tx), ACx",
        row: "11011101 MMMMMMMM xrddtt11",
        f: &[(b'M', ABS), (b'd', 0), (b't', 0), (b'r', 1)],
        ext: Some(0x250),
        t: &[(0, 8)],
        mem: &[(0x250, 0x1234)],
        want_ac: &[(0, 0x0012_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-241: MOV low_byte(Smem) << #SHIFTW, ACx: the byte extended by SXMD",
        row: "11100001 MMMMMMMM ddhhhhhh",
        f: &[(b'M', ABS), (b'd', 0), (b'h', 4)],
        ext: Some(0x250),
        mem: &[(0x250, 0x12F0)],
        want_ac: &[(0, 0xFF_FFFF_FF00)],
        ..V::E
    },
    V {
        cite: "p. 5-242: MOV high_byte(Smem) << #SHIFTW, ACx",
        row: "11100010 MMMMMMMM ddhhhhhh",
        f: &[(b'M', ABS), (b'd', 0), (b'h', 8)],
        ext: Some(0x250),
        mem: &[(0x250, 0x7F00)],
        want_ac: &[(0, 0x7F00)],
        ..V::E
    },
    V {
        cite: "p. 5-241 and §1.4.2.6: a byte of an MMR is refused",
        row: "11100001 MMMMMMMM ddhhhhhh",
        f: &[(b'M', ABS), (b'd', 0), (b'h', 0)],
        ext: Some(0x0010),
        stops: Some("a byte of an MMR"),
        ..V::E
    },
    V {
        cite: "p. 5-245: MOV Smem << #SHIFTW, ACx",
        row: "11111001 MMMMMMMM uxhhhhhh xxdd10xx",
        f: &[(b'M', ABS), (b'h', 1), (b'd', 0)],
        ext: Some(0x250),
        mem: &[(0x250, 0x8000)],
        want_ac: &[(0, 0xFF_FFFF_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-245: MOV uns(Smem) << #SHIFTW, ACx",
        row: "11111001 MMMMMMMM uxhhhhhh xxdd10xx",
        f: &[(b'M', ABS), (b'h', 1), (b'd', 0), (b'u', 1)],
        ext: Some(0x250),
        mem: &[(0x250, 0x8000)],
        want_ac: &[(0, 0x0001_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-248: MOV dbl(Lmem), pair(HI(ACx))",
        row: "11101101 MMMMMMMM xxdd101x",
        f: &[(b'M', ABS), (b'd', 0)],
        ext: Some(0x252),
        mem: &[(0x252, 0x1234), (0x253, 0x5678)],
        ac: &[(0, 0xFFFF), (1, 0xFFFF)],
        want_ac: &[(0, 0x1234_0000), (1, 0x5678_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-248: the dedicated path detects no overflow unless C54CM = 1: 8000h under SXMD = 0",
        row: "11101101 MMMMMMMM xxdd101x",
        f: &[(b'M', ABS), (b'd', 0)],
        ext: Some(0x252),
        modes: &[(M::Sxmd, false), (M::Satd, true)],
        mem: &[(0x252, 0x8000), (0x253, 0x0001)],
        want_ac: &[(0, 0x00_8000_0000), (1, 0x0001_0000)],
        want: &[(M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-248: pair() of AC1 is not a valid pair",
        row: "11101101 MMMMMMMM xxdd101x",
        f: &[(b'M', ABS), (b'd', 1)],
        ext: Some(0x252),
        stops: Some("pair()"),
        ..V::E
    },
    V {
        cite: "p. 5-249: MOV dbl(Lmem), pair(LO(ACx))",
        row: "11101101 MMMMMMMM xxdd110x",
        f: &[(b'M', ABS), (b'd', 2)],
        ext: Some(0x252),
        mem: &[(0x252, 0x8000), (0x253, 1)],
        want_ac: &[(2, 0xFF_FFFF_8000), (3, 1)],
        ..V::E
    },
    V {
        cite: "p. 5-247: MOV Xmem, Ymem, ACx: Ymem to bits 39-16 extended by SXMD",
        row: "10000001 mmmmmmnn nnnn10dd",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0)],
        ar: AR,
        mem: &[(0x230, 0x1234), (0x231, 0xFFFE)],
        want_ac: &[(0, 0xFF_FFFE_1234)],
        ..V::E
    },
    V {
        cite: "p. 5-247: SXMD = 0: the high part overflows bit 31; SATD saturates it to 00 7FFFh",
        row: "10000001 mmmmmmnn nnnn10dd",
        f: &[(b'm', 0x10), (b'n', 0x18), (b'd', 0)],
        modes: &[(M::Sxmd, false), (M::Satd, true)],
        ar: AR,
        mem: &[(0x230, 1), (0x231, 0x8000)],
        want_ac: &[(0, 0x00_7FFF_0001)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-246: MOV dbl(Lmem), ACx extended by SXMD = 1",
        row: "11101101 MMMMMMMM xxdd100g",
        f: &[(b'M', ABS), (b'd', 0)],
        ext: Some(0x252),
        mem: &[(0x252, 0x8000), (0x253, 0)],
        want_ac: &[(0, 0xFF_8000_0000)],
        want: &[(M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-246: SXMD = 0 overflows bit 31; SATD saturates",
        row: "11101101 MMMMMMMM xxdd100g",
        f: &[(b'M', ABS), (b'd', 0)],
        ext: Some(0x252),
        modes: &[(M::Sxmd, false), (M::Satd, true)],
        mem: &[(0x252, 0x8000), (0x253, 0)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-246: MOV40: M40 set locally, no overflow",
        row: "11101101 MMMMMMMM xxdd100g",
        f: &[(b'M', ABS), (b'd', 0), (b'g', 1)],
        ext: Some(0x252),
        modes: &[(M::Sxmd, false), (M::Satd, true)],
        mem: &[(0x252, 0x8000), (0x253, 0)],
        want_ac: &[(0, 0x00_8000_0000)],
        want: &[(M::Acov0, false)],
        ..V::E
    },
    // ---- the high part to and from a register (pp. 5-272, 5-275) ----
    V {
        cite: "p. 5-272: MOV HI(ACx), TAx",
        row: "0100010E 00ssDDDD",
        f: &[(b's', 1), (b'D', 11)],
        ac: &[(1, 0x12_3456_789A)],
        want_ar: &[(3, 0x3456)],
        ..V::E
    },
    V {
        cite: "p. 5-272: MOV HI(ACx), TAx with an accumulator code: no TAx, a stop",
        row: "0100010E 00ssDDDD",
        f: &[(b's', 1), (b'D', 2)],
        stops: Some("auxiliary or temporary"),
        ..V::E
    },
    V {
        cite: "p. 5-275: MOV TAx, HI(ACx) with an accumulator code: no TAx, a stop",
        row: "0101001E SSSS00dd",
        f: &[(b'S', 3), (b'd', 2)],
        stops: Some("auxiliary or temporary"),
        ..V::E
    },
    V {
        cite: "p. 5-275, L3-MOV-HI-TA: MOV TAx, HI(ACx): extended by SXMD into bits 39-16, bits 15-0 \
               cleared (the accumulator's old low word 1234h gone)",
        row: "0101001E SSSS00dd",
        f: &[(b'S', 4), (b'd', 2)],
        t: &[(0, 0x8001)],
        ac: &[(2, 0x1234)],
        want_ac: &[(2, 0xFF_8001_0000)],
        want: &[(M::Acov2, false)],
        ..V::E
    },
    V {
        cite: "L3-MOV-HI-TA: the compiler's 32-bit value from its halves, MOV ARx, HI(AC0) then ADD \
               uns(lo): AC0's stale low word must not survive the move (A 06.34 0x862A69: 004Ch there)",
        row: "0101001E SSSS00dd",
        f: &[(b'S', 8), (b'd', 0)],
        ar: &[(0, 0x0020)],
        ac: &[(0, 0x00_0000_004C)],
        want_ac: &[(0, 0x00_0020_0000)],
        want: &[(M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-275: SXMD = 0 overflows bit 31; SATD saturates",
        row: "0101001E SSSS00dd",
        f: &[(b'S', 4), (b'd', 2)],
        modes: &[(M::Sxmd, false), (M::Satd, true)],
        t: &[(0, 0x8001)],
        ac: &[(2, 0x1234)],
        want_ac: &[(2, 0x00_7FFF_FFFF)],
        want: &[(M::Acov2, true)],
        ..V::E
    },
    // ---- stores (pp. 5-290 to 5-310) ----
    V {
        cite: "p. 5-290: MOV HI(ACx), Smem",
        row: "101111ss MMMMMMMM",
        f: &[(b's', 0), (b'M', ABS)],
        ext: Some(0x254),
        ac: &[(0, 0xFF_8765_4321)],
        want_mem: &[(0x254, 0x8765)],
        ..V::E
    },
    V {
        cite: "p. 5-291: MOV rnd(HI(ACx)), Smem, RDM = 0",
        row: "11101000 MMMMMMMM ssxxx0xr",
        f: &[(b'M', ABS), (b's', 0), (b'r', 1)],
        ext: Some(0x254),
        ac: &[(0, 0x00_1234_8000)],
        want_mem: &[(0x254, 0x1235)],
        ..V::E
    },
    V {
        cite: "p. 5-291: MOV rnd(HI(ACx)), Smem, RDM = 1: a tie to even",
        row: "11101000 MMMMMMMM ssxxx0xr",
        f: &[(b'M', ABS), (b's', 0), (b'r', 1)],
        ext: Some(0x254),
        modes: &[(M::Rdm, true)],
        ac: &[(0, 0x00_1234_8000)],
        want_mem: &[(0x254, 0x1234)],
        ..V::E
    },
    V {
        cite: "p. 5-291: without rnd",
        row: "11101000 MMMMMMMM ssxxx0xr",
        f: &[(b'M', ABS), (b's', 0)],
        ext: Some(0x254),
        ac: &[(0, 0x00_1234_8000)],
        want_mem: &[(0x254, 0x1234)],
        ..V::E
    },
    V {
        cite: "p. 5-292: MOV ACx << Tx, Smem: bits 15-0",
        row: "11100111 MMMMMMMM sstt00xx",
        f: &[(b'M', ABS), (b's', 0), (b't', 0)],
        ext: Some(0x254),
        t: &[(0, 4)],
        ac: &[(0, 0x1234)],
        want_mem: &[(0x254, 0x2340)],
        ..V::E
    },
    V {
        cite: "p. 5-293: MOV rnd(HI(ACx << Tx)), Smem",
        row: "11100111 MMMMMMMM sstt10xr",
        f: &[(b'M', ABS), (b's', 0), (b't', 0), (b'r', 1)],
        ext: Some(0x254),
        t: &[(0, 8)],
        ac: &[(0, 0x0012_3456)],
        want_mem: &[(0x254, 0x1234)],
        ..V::E
    },
    V {
        cite: "p. 5-299: MOV HI(saturate(ACx << Tx)), Smem: 8000 0000h saturates to 7FFF FFFFh",
        row: "11100111 MMMMMMMM sstt11ur",
        f: &[(b'M', ABS), (b's', 0), (b't', 0)],
        ext: Some(0x254),
        t: &[(0, 1)],
        ac: &[(0, 0x00_4000_0000)],
        want_mem: &[(0x254, 0x7FFF)],
        ..V::E
    },
    V {
        cite: "p. 5-299: uns: 8000 0000h is within 32 unsigned bits",
        row: "11100111 MMMMMMMM sstt11ur",
        f: &[(b'M', ABS), (b's', 0), (b't', 0), (b'u', 1)],
        ext: Some(0x254),
        t: &[(0, 1)],
        ac: &[(0, 0x00_4000_0000)],
        want_mem: &[(0x254, 0x8000)],
        ..V::E
    },
    V {
        cite: "p. 5-294: MOV ACx << #SHIFTW, Smem",
        row: "11101001 MMMMMMMM sshhhhhh",
        f: &[(b'M', ABS), (b's', 0), (b'h', 8)],
        ext: Some(0x254),
        ac: &[(0, 0xFF)],
        want_mem: &[(0x254, 0xFF00)],
        ..V::E
    },
    V {
        cite: "p. 5-295: MOV HI(ACx << #SHIFTW), Smem",
        row: "11101010 MMMMMMMM sshhhhhh",
        f: &[(b'M', ABS), (b's', 0), (b'h', 16)],
        ext: Some(0x254),
        ac: &[(0, 0x1234)],
        want_mem: &[(0x254, 0x1234)],
        ..V::E
    },
    V {
        cite: "p. 5-296: MOV rnd(HI(ACx << #SHIFTW)), Smem",
        row: "11111010 MMMMMMMM xxhhhhhh ssxxx0xr",
        f: &[(b'M', ABS), (b'h', 15), (b's', 0), (b'r', 1)],
        ext: Some(0x254),
        ac: &[(0, 0x1235)],
        want_mem: &[(0x254, 0x091B)],
        ..V::E
    },
    V {
        cite: "p. 5-300: MOV HI(saturate(ACx << #SHIFTW)), Smem: a negative overflow",
        row: "11111010 MMMMMMMM uxhhhhhh ssxxx1xr",
        f: &[(b'M', ABS), (b'h', 1), (b's', 0)],
        ext: Some(0x254),
        ac: &[(0, 0xFF_8000_0000)],
        want_mem: &[(0x254, 0x8000)],
        ..V::E
    },
    V {
        cite: "p. 5-300: uns: the input unsigned, saturated to 00 FFFF FFFFh",
        row: "11111010 MMMMMMMM uxhhhhhh ssxxx1xr",
        f: &[(b'M', ABS), (b'u', 1), (b'h', 1), (b's', 0)],
        ext: Some(0x254),
        ac: &[(0, 0xFF_8000_0000)],
        want_mem: &[(0x254, 0xFFFF)],
        ..V::E
    },
    V {
        cite: "p. 5-297: MOV HI(saturate(ACx)), Smem: the sign bit 39 with SXMD = 1",
        row: "11101000 MMMMMMMM ssxxx1ur",
        f: &[(b'M', ABS), (b's', 0)],
        ext: Some(0x254),
        ac: &[(0, 0xFF_0000_0000)],
        want_mem: &[(0x254, 0x8000)],
        ..V::E
    },
    V {
        cite: "p. 5-297: SXMD = 0: the input taken positive",
        row: "11101000 MMMMMMMM ssxxx1ur",
        f: &[(b'M', ABS), (b's', 0)],
        ext: Some(0x254),
        modes: &[(M::Sxmd, false)],
        ac: &[(0, 0xFF_0000_0000)],
        want_mem: &[(0x254, 0x7FFF)],
        ..V::E
    },
    V {
        cite: "p. 5-297 with C54CM = 1: bits 39-31 against the input's sign bit 39 (0 here): a positive overflow                saturates to 00 7FFF FFFFh",
        row: "11101000 MMMMMMMM ssxxx1ur",
        f: &[(b'M', ABS), (b's', 0)],
        ext: Some(0x254),
        modes: &[(M::C54cm, true)],
        ac: &[(0, 0x7F_0000_0000)],
        want_mem: &[(0x254, 0x7FFF)],
        ..V::E
    },
    V {
        cite: "p. 5-297 with C54CM = 1: bit 39 set and bits 39-31 not all 1: a negative overflow saturates to FF                8000 0000h",
        row: "11101000 MMMMMMMM ssxxx1ur",
        f: &[(b'M', ABS), (b's', 0)],
        ext: Some(0x254),
        modes: &[(M::C54cm, true)],
        ac: &[(0, 0x80_0000_0000)],
        want_mem: &[(0x254, 0x8000)],
        ..V::E
    },
    V {
        cite: "SPRU371F §2.10.4.10: SST = 1 under C54CM = 1 is unknown for the shifter's stores: a stop",
        row: "11101000 MMMMMMMM ssxxx0xr",
        f: &[(b'M', ABS), (b's', 0)],
        ext: Some(0x254),
        modes: &[(M::C54cm, true), (M::Sst, true)],
        stops: Some("SST"),
        ..V::E
    },
    V {
        cite: "p. 5-303: MOV ACx, dbl(Lmem): bits 31-0, the high word first",
        row: "11101011 MMMMMMMM xxss10x0",
        f: &[(b'M', ABS), (b's', 1)],
        ext: Some(0x256),
        ac: &[(1, 0x12_3456_789A)],
        want_mem: &[(0x256, 0x3456), (0x257, 0x789A)],
        ..V::E
    },
    V {
        cite: "p. 5-303 and SPRU371F §3.3.2: an odd address takes the low word at the address below",
        row: "11101011 MMMMMMMM xxss10x0",
        f: &[(b'M', ABS), (b's', 1)],
        ext: Some(0x257),
        ac: &[(1, 0x12_3456_789A)],
        want_mem: &[(0x257, 0x3456), (0x256, 0x789A)],
        ..V::E
    },
    V {
        cite: "p. 5-304: MOV saturate(ACx), dbl(Lmem)",
        row: "11101011 MMMMMMMM xxss10u1",
        f: &[(b'M', ABS), (b's', 1)],
        ext: Some(0x256),
        ac: &[(1, 0x7F_0000_0000)],
        want_mem: &[(0x256, 0x7FFF), (0x257, 0xFFFF)],
        ..V::E
    },
    V {
        cite: "p. 5-304: MOV uns(saturate(ACx)), dbl(Lmem)",
        row: "11101011 MMMMMMMM xxss10u1",
        f: &[(b'M', ABS), (b's', 1), (b'u', 1)],
        ext: Some(0x256),
        ac: &[(1, 0x7F_0000_0000)],
        want_mem: &[(0x256, 0xFFFF), (0x257, 0xFFFF)],
        ..V::E
    },
    V {
        cite: "p. 5-306: MOV ACx >> #1, dual(Lmem): each half, bit 15 extended by SXMD = 1",
        row: "11101011 MMMMMMMM xxss1101", // not-a-model-name: an opcode bit pattern
        f: &[(b'M', ABS), (b's', 1)],
        ext: Some(0x256),
        ac: &[(1, 0x8002_0004)],
        want_mem: &[(0x256, 0xC001), (0x257, 0x0002)],
        ..V::E
    },
    V {
        cite: "p. 5-306: SXMD = 0: 0 in at bit 15",
        row: "11101011 MMMMMMMM xxss1101", // not-a-model-name: an opcode bit pattern
        f: &[(b'M', ABS), (b's', 1)],
        ext: Some(0x256),
        modes: &[(M::Sxmd, false)],
        ac: &[(1, 0x8002_0004)],
        want_mem: &[(0x256, 0x4001), (0x257, 0x0002)],
        ..V::E
    },
    V {
        cite: "p. 5-308: MOV pair(HI(ACx)), dbl(Lmem)",
        row: "11101011 MMMMMMMM xxss1110", // not-a-model-name: an opcode bit pattern
        f: &[(b'M', ABS), (b's', 2)],
        ext: Some(0x256),
        ac: &[(2, 0x1111_0000), (3, 0x2222_0000)],
        want_mem: &[(0x256, 0x1111), (0x257, 0x2222)],
        ..V::E
    },
    V {
        cite: "p. 5-308: pair() of AC3 is not a valid pair",
        row: "11101011 MMMMMMMM xxss1110", // not-a-model-name: an opcode bit pattern
        f: &[(b'M', ABS), (b's', 3)],
        ext: Some(0x256),
        stops: Some("pair()"),
        ..V::E
    },
    V {
        cite: "p. 5-309: MOV pair(LO(ACx)), dbl(Lmem)",
        row: "11101011 MMMMMMMM xxss1111",
        f: &[(b'M', ABS), (b's', 0)],
        ext: Some(0x256),
        ac: &[(0, 0x3333), (1, 0x4444)],
        want_mem: &[(0x256, 0x3333), (0x257, 0x4444)],
        ..V::E
    },
    V {
        cite: "p. 5-307: MOV ACx, Xmem, Ymem: LO to Xmem, HI to Ymem",
        row: "10000000 mmmmmmnn nnnn10ss",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 0)],
        ar: AR,
        ac: &[(0, 0x1234_5678)],
        want_mem: &[(0x230, 0x5678), (0x231, 0x1234)],
        ..V::E
    },
    // ---- an ALU operation with a store (pp. 5-38, 5-321, 5-483) ----
    V {
        cite: "p. 5-38: ADD Xmem << #16, ACx, ACy :: MOV HI(ACy << T2), Ymem: the store takes ACy before",
        row: "10000111 mmmmmmnn nnnnssdd 100xxxxx",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 1), (b'd', 0)],
        ar: AR,
        t: &[(2, 0)],
        ac: &[(0, 0x00_ABCD_0000), (1, 5)],
        mem: &[(0x230, 1), (0x231, 0)],
        want_ac: &[(0, 0x0001_0005)],
        want_mem: &[(0x231, 0xABCD)],
        ..V::E
    },
    V {
        cite: "p. 5-483: SUB Xmem << #16, ACx, ACy :: MOV: ACy = (Xmem << #16) - ACx",
        row: "10000111 mmmmmmnn nnnnssdd 101xxxxx",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 1), (b'd', 0)],
        ar: AR,
        t: &[(2, 0)],
        ac: &[(0, 0x00_ABCD_0000), (1, 5)],
        mem: &[(0x230, 1), (0x231, 0)],
        want_ac: &[(0, 0xFFFB)],
        want_mem: &[(0x231, 0xABCD)],
        ..V::E
    },
    V {
        cite: "p. 5-483: SXMD = 0: Xmem << #16 = 00 8000 0000h overflows bit 31 (M40 = 0), reported in ACOVy before                the subtraction, which does not overflow",
        row: "10000111 mmmmmmnn nnnnssdd 101xxxxx",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 1), (b'd', 0)],
        ar: AR,
        modes: &[(M::Sxmd, false)],
        t: &[(2, 0)],
        ac: &[(0, 0), (1, 1)],
        mem: &[(0x230, 0x8000), (0x231, 0)],
        want_ac: &[(0, 0x7FFF_FFFF)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-321: MOV Xmem << #16, ACy :: MOV HI(ACx << T2), Ymem",
        row: "10000111 mmmmmmnn nnnnssdd 110xxxxx",
        f: &[(b'm', 0x10), (b'n', 0x18), (b's', 1), (b'd', 0)],
        ar: AR,
        t: &[(2, 8)],
        ac: &[(1, 0x1234_5678)],
        mem: &[(0x230, 0x8000), (0x231, 0)],
        want_ac: &[(0, 0xFF_8000_0000)],
        want_mem: &[(0x231, 0x3456)],
        ..V::E
    },
];
