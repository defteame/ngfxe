// SPDX-License-Identifier: MPL-2.0

//! Vectors of the special rows (`special`).

use super::V;
use crate::status::Mode as M;

/// The vectors.
pub(super) const V: &[V] = &[
    // ---- ROUND (p. 5-387) ----
    V {
        cite: "p. 5-387: ROUND, RDM = 0",
        row: "0101010E ddss101r",
        f: &[(b's', 1), (b'd', 0), (b'r', 1)],
        ac: &[(1, 0x00_1234_8000)],
        want_ac: &[(0, 0x00_1235_0000)],
        want: &[(M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-387: ROUND, RDM = 1: a tie to even",
        row: "0101010E ddss101r",
        f: &[(b's', 1), (b'd', 0), (b'r', 1)],
        modes: &[(M::Rdm, true)],
        ac: &[(1, 0x00_1234_8000)],
        want_ac: &[(0, 0x00_1234_0000)],
        ..V::E
    },
    V {
        cite: "p. 5-387 and p. 5-414: the rounding overflows bit 31, SATD saturates, then bits 15-0 cleared",
        row: "0101010E ddss101r",
        f: &[(b's', 1), (b'd', 0), (b'r', 1)],
        modes: &[(M::Satd, true)],
        ac: &[(1, 0x00_7FFF_8000)],
        want_ac: &[(0, 0x00_7FFF_0000)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-387 and Table 6-2 (p. 6-15, % 0: rounding is disabled): no rounding, nothing cleared, the overflow \
               still checked",
        row: "0101010E ddss101r",
        f: &[(b's', 1), (b'd', 0), (b'r', 0)],
        modes: &[(M::Satd, true)],
        ac: &[(1, 0x00_8000_8000)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-387: C54CM = 1 does not clear bits 15-0",
        row: "0101010E ddss101r",
        f: &[(b's', 1), (b'd', 0), (b'r', 1)],
        modes: &[(M::C54cm, true)],
        ac: &[(1, 0x00_1234_8001)],
        want_ac: &[(0, 0x00_1235_0001)],
        ..V::E
    },
    // ---- SAT (p. 5-413) ----
    V {
        cite: "p. 5-413: SAT saturates to 32 bits whatever SATD",
        row: "0101010E ddss110r",
        f: &[(b's', 1), (b'd', 0)],
        ac: &[(1, 0x01_0000_0000)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-413: SAT at bit 31 whatever M40",
        row: "0101010E ddss110r",
        f: &[(b's', 1), (b'd', 0)],
        modes: &[(M::M40, true)],
        ac: &[(1, 0x01_0000_0000)],
        want_ac: &[(0, 0x00_7FFF_FFFF)],
        want: &[(M::Acov0, true)],
        ..V::E
    },
    V {
        cite: "p. 5-413: SAT of a value in range",
        row: "0101010E ddss110r",
        f: &[(b's', 1), (b'd', 0)],
        modes: &[(M::Acov0, false)],
        ac: &[(1, 0xFF_8000_0000)],
        want_ac: &[(0, 0xFF_8000_0000)],
        want: &[(M::Acov0, false)],
        ..V::E
    },
    V {
        cite: "p. 5-413: SATR rounds",
        row: "0101010E ddss110r",
        f: &[(b's', 1), (b'd', 0), (b'r', 1)],
        ac: &[(1, 0x00_1234_8000)],
        want_ac: &[(0, 0x00_1235_0000)],
        ..V::E
    },
    // ---- EXP, MANT::NEXP (pp. 5-151, 5-193) ----
    V {
        cite: "p. 5-151: EXP of 1: 38 leading bits, 30",
        row: "0001000E xxss1000 xxTTxxxx",
        f: &[(b's', 0), (b'T', 1)],
        ac: &[(0, 1)],
        want_t: &[(1, 30)],
        ..V::E
    },
    V {
        cite: "p. 5-151: EXP of 0 is 0",
        row: "0001000E xxss1000 xxTTxxxx",
        f: &[(b's', 0), (b'T', 1)],
        t: &[(1, 0x5555)],
        ac: &[(0, 0)],
        want_t: &[(1, 0)],
        ..V::E
    },
    V {
        cite: "p. 5-151: EXP of a negative value",
        row: "0001000E xxss1000 xxTTxxxx",
        f: &[(b's', 0), (b'T', 1)],
        ac: &[(0, 0xFF_FFFF_FF00)],
        want_t: &[(1, 23)],
        ..V::E
    },
    V {
        cite: "p. 5-151: EXP of 7F FFFF FFFFh is -8",
        row: "0001000E xxss1000 xxTTxxxx",
        f: &[(b's', 0), (b'T', 1)],
        ac: &[(0, 0x7F_FFFF_FFFF)],
        want_t: &[(1, 0xFFF8)],
        ..V::E
    },
    V {
        cite: "p. 5-193: MANT::NEXP of 1: aligned on 32 bits, the exponent 8 - 38",
        row: "0001000E ddss1001 xxTTxxxx",
        f: &[(b's', 0), (b'd', 1), (b'T', 1)],
        ac: &[(0, 1)],
        want_ac: &[(1, 0x00_4000_0000)],
        want_t: &[(1, 0xFFE2)],
        ..V::E
    },
    V {
        cite: "p. 5-193: MANT::NEXP of 0: 8000h",
        row: "0001000E ddss1001 xxTTxxxx",
        f: &[(b's', 0), (b'd', 1), (b'T', 1)],
        ac: &[(0, 0), (1, 0x55)],
        want_ac: &[(1, 0)],
        want_t: &[(1, 0x8000)],
        ..V::E
    },
    V {
        cite: "p. 5-193: MANT::NEXP of 7F FFFF FFFFh: shifted right with bit 39 extended",
        row: "0001000E ddss1001 xxTTxxxx",
        f: &[(b's', 0), (b'd', 1), (b'T', 1)],
        ac: &[(0, 0x7F_FFFF_FFFF)],
        want_ac: &[(1, 0x00_7FFF_FFFF)],
        want_t: &[(1, 8)],
        ..V::E
    },
    // ---- BCNT, BFXTR, BFXPA (pp. 5-105 to 5-107) ----
    V {
        cite: "p. 5-105: BCNT: four ones, even: TCx cleared",
        row: "0001000E xxss1010 aaTTxxxq",
        f: &[(b's', 0), (b'a', 1), (b'T', 0), (b'q', 0)],
        modes: &[(M::Tc1, true)],
        ac: &[(0, 0xFF), (1, 0x0F0F)],
        want_t: &[(0, 4)],
        want: &[(M::Tc1, false)],
        ..V::E
    },
    V {
        cite: "p. 5-105: BCNT: three ones, odd: TCx set",
        row: "0001000E xxss1010 aaTTxxxq",
        f: &[(b's', 0), (b'a', 1), (b'T', 2), (b'q', 1)],
        modes: &[(M::Tc2, false)],
        ac: &[(0, 0xFF), (1, 7)],
        want_t: &[(2, 3)],
        want: &[(M::Tc2, true)],
        ..V::E
    },
    V {
        cite: "p. 5-105: BCNT counts the guard bits too",
        row: "0001000E xxss1010 aaTTxxxq",
        f: &[(b's', 0), (b'a', 1), (b'T', 0), (b'q', 0)],
        modes: &[(M::Tc1, false)],
        ac: &[(0, 0xFF_0000_0000), (1, 0x80_0000_0000)],
        want_t: &[(0, 1)],
        want: &[(M::Tc1, true)],
        ..V::E
    },
    V {
        cite: "p. 5-107: BFXTR: the selected bits packed toward bit 0",
        row: "01110110 kkkkkkkk kkkkkkkk DDDD00ss",
        f: &[(b'k', 0x8001), (b'D', 4), (b's', 0)],
        ac: &[(0, 0xABCD)],
        want_t: &[(0, 3)],
        ..V::E
    },
    V {
        cite: "p. 5-107: BFXTR of a nibble",
        row: "01110110 kkkkkkkk kkkkkkkk DDDD00ss",
        f: &[(b'k', 0x00F0), (b'D', 12), (b's', 1)],
        ac: &[(1, 0xABCD)],
        want_ar: &[(4, 0xC)],
        ..V::E
    },
    V {
        cite: "p. 5-106: BFXPA: the low bits placed at the mask's ones",
        row: "01110110 kkkkkkkk kkkkkkkk DDDD01ss",
        f: &[(b'k', 0x0F00), (b'D', 5), (b's', 0)],
        ac: &[(0, 5)],
        want_t: &[(1, 0x0500)],
        ..V::E
    },
    V {
        cite: "p. 5-106: BFXPA into an accumulator",
        row: "01110110 kkkkkkkk kkkkkkkk DDDD01ss",
        f: &[(b'k', 0x0F00), (b'D', 2), (b's', 0)],
        ac: &[(0, 5), (2, 0xFF_FFFF_FFFF)],
        want_ac: &[(2, 0x0500)],
        ..V::E
    },
    // ---- the extremum searches (pp. 5-223, 5-226, 5-232, 5-234): ACx s, ACy a, ACz d, ACw b ----
    V {
        cite: "p. 5-223: MAXDIFF: ACw = ACy - ACx per part, the maxima to ACz, decisions into TRN0/TRN1",
        row: "0001000E ddss1100 aabbxxxx", // not-a-model-name: an opcode bit pattern
        f: &[(b's', 0), (b'a', 1), (b'd', 2), (b'b', 3)],
        modes: &[(M::Carry, true)],
        ac: &[(0, 0x0005_0003), (1, 0x0002_0007)],
        trn: &[(0, 2), (1, 2)],
        want_ac: &[(2, 0x0005_0007), (3, 0xFF_FFFD_0004)],
        want_trn: &[(0, 0x0001), (1, 0x8001)],
        want: &[(M::Carry, false)],
        ..V::E
    },
    V {
        cite: "dp::two_results: MAXDIFF with ACz = ACw has no result the page gives: a stop",
        row: "0001000E ddss1100 aabbxxxx", // not-a-model-name: an opcode bit pattern
        f: &[(b's', 0), (b'a', 1), (b'd', 2), (b'b', 2)],
        stops: Some("two results"),
        ..V::E
    },
    V {
        cite: "p. 5-232: MINDIFF: the minima",
        row: "0001000E ddss1110 aabbxxxx", // not-a-model-name: an opcode bit pattern
        f: &[(b's', 0), (b'a', 1), (b'd', 2), (b'b', 3)],
        ac: &[(0, 0x0005_0003), (1, 0x0002_0007)],
        trn: &[(0, 2), (1, 2)],
        want_ac: &[(2, 0x0002_0003), (3, 0xFF_FFFD_0004)],
        want_trn: &[(0, 0x8001), (1, 0x0001)],
        ..V::E
    },
    V {
        cite: "p. 5-226: DMAXDIFF ..., TRN0",
        row: "0001000E ddss1101 aabbxxxj", // not-a-model-name: an opcode bit pattern
        f: &[(b's', 0), (b'a', 1), (b'd', 2), (b'b', 3), (b'j', 0)],
        modes: &[(M::Carry, false)],
        ac: &[(0, 0x10), (1, 0x20)],
        trn: &[(0, 2), (1, 2)],
        want_ac: &[(2, 0x20), (3, 0x10)],
        want_trn: &[(0, 0x8001), (1, 2)],
        want: &[(M::Carry, true)],
        ..V::E
    },
    V {
        cite: "p. 5-234: DMINDIFF ..., TRN1",
        row: "0001000E ddss1111 aabbxxxj",
        f: &[(b's', 0), (b'a', 1), (b'd', 2), (b'b', 3), (b'j', 1)],
        ac: &[(0, 0x10), (1, 0x20)],
        trn: &[(0, 2), (1, 2)],
        want_ac: &[(2, 0x10), (3, 0x10)],
        want_trn: &[(0, 2), (1, 0x0001)],
        ..V::E
    },
    V {
        cite: "p. 5-226: DMAXDIFF with M40 = 0 compares bits 31-0 signed",
        row: "0001000E ddss1101 aabbxxxj", // not-a-model-name: an opcode bit pattern
        f: &[(b's', 0), (b'a', 1), (b'd', 2), (b'b', 3), (b'j', 0)],
        ac: &[(0, 0x00_8000_0000), (1, 0)],
        want_ac: &[(2, 0)],
        ..V::E
    },
    V {
        cite: "p. 5-226: DMAXDIFF with M40 = 1 compares 40 bits",
        row: "0001000E ddss1101 aabbxxxj", // not-a-model-name: an opcode bit pattern
        f: &[(b's', 0), (b'a', 1), (b'd', 2), (b'b', 3), (b'j', 0)],
        modes: &[(M::M40, true)],
        ac: &[(0, 0x00_8000_0000), (1, 0)],
        want_ac: &[(2, 0x00_8000_0000)],
        ..V::E
    },
];
