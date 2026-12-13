// SPDX-License-Identifier: MPL-2.0

//! RF transceiver dies (L6): the Helgo family on the UPP's RF control bus, all answered by one model
//! (`ngfxe-part-rf`'s `helgo`).
//!
//! The HELGO73A drops in for the HLGA618A on one board with two passive changes (the NHL-4JX's SB-014: "Helga618A can
//! be used with HWID1455"). Both DSP code families drive the two through one register map and read the die's version
//! to choose their only difference: register 22's width and bits 8–7 of the gain words.
//!
//! The HELGO85 (the 3220's board `rh37-6253`) is a row of the same model: the later DSP generation's programs drive the
//! same register map plus register 2's transmit word. Its chain's transmit lead is 109 quarter bits, 9 fewer than the
//! first chain's 118 \[S, fitted\]: the later programs send a burst 9 quarter bits later against the air they hear. The
//! other rows name no lead and take the MFI's 118.

use ngfxe_desc::{Fact, ModelKey, RfPart};

/// HAGAR 5 (N600) on the NHM-7 board.
pub static HAGAR5_4370781: RfPart = RfPart {
    name: "HAGAR 5",
    nokia_code: Fact::c(4_370_781, "doc:LA5 parts list, EDMS issue 13.2"),
    model: Fact::s(
        ModelKey("hagar5"),
        "ngfxe:docs/architecture/families/upp.md#early-upp-bring-up",
    ),
    version: Fact::s(0, "ngfxe:docs/architecture/families/upp.md#early-upp-bring-up"),
    tx_lead: Some(Fact::s(
        62,
        "ngfxe:docs/architecture/families/upp.md#early-upp-bring-up",
    )),
};

/// The family's model (`ngfxe-part-rf`'s `helgo`).
const MODEL: Fact<ModelKey> = Fact::s(
    ModelKey("helgo"),
    "one register map for the family: the six builds' DSP code programs both parts through the same routines, frames \
     and registers (survey:dsp; ngfxe-part-rf's helgo)",
);

/// The version field register 14 reads back in bits 15–12 \[S\]: no source gives it. Every branch on it treats 0 and
/// 10 alike and any other value otherwise (A 04.08 `0x84BEB4`, `0x42A6F3`, `0x01D23B`, `0x840D74`) \[C\]; 10 because
/// both parts' markings end in revision A and the code's reference value is 10. 0 would change the DSP's timing: 10
/// reaches the shared path through a compare that 0 branches past (4 instructions each time family B's code sets up a
/// window) \[C\].
const VERSION: Fact<u8> = Fact::s(
    0x0A,
    "no source gives the version register's value; the code treats 0 and 10 alike in every branch (A 04.08 0x84BEB4, \
     0x42A6F3, 0x01D23B, 0x840D74) and both markings end in revision A (survey:dsp)",
);

/// HELGO73A (TFBGA108, N500).
pub static HELGO73A_4370949: RfPart = RfPart {
    name: "HELGO73A",
    nokia_code: Fact::c(
        4_370_949,
        "survey:dsp (N500 4370949 HELGO73A TFBGA108, the service manual's parts list); \
         survey:boards",
    ),
    model: MODEL,
    version: VERSION,
    tx_lead: None,
};

/// HELGO85 (lead-free TFBGA88, N7500).
pub static HELGO85_4371005: RfPart = RfPart {
    name: "HELGO85",
    nokia_code: Fact::c(
        4_371_005,
        "survey:dossiers (the catalog's silicon.rf cells: HELGO85 PBFREE TFBGA88, 4371005)",
    ),
    model: Fact::d(
        ModelKey("helgo"),
        "the later DSP generation's programs drive the family's register map, frames and registers, with register 2's \
         transmit word their own: three builds of that generation tune, receive and register on the model \
         (survey:dossiers, ngfxe-part-rf's helgo)",
    ),
    version: Fact::u(
        0x0A,
        "no source gives the HELGO85's version register; the later programs were measured on the family's 10 (the \
         HELGO73A's row, on the board they ran on); a placeholder until a board fits the part or a bench read decides \
         it (survey:dossiers)",
    ),
    tx_lead: Some(Fact::s(
        109,
        "fitted, as the first chain's 118 was (survey:dsp): with it the later DSP generation's bursts land at their \
         nominal instant on this chain -- its programs' own constants open the transmit window 3 quarter bits later \
         in their frame (1,684 against 1,681) and write 32 words of ramp lead ahead of a burst's bits against 20 (C:fw, \
         the DSP's initialised data), and their receive alignment places their frame 6 quarter bits earlier on the \
         same receive path (D, by difference from the bursts' measured +9, C:run on 06.22): a chain 9 quarter bits \
         faster than the first; whether this die or the companion's converters hold the 9 is unknown (design:architecture; \
         survey:dossiers)",
    )),
};

/// HLGA618A (TFA3F TFBGA108, N500).
pub static HLGA618A_4370895: RfPart = RfPart {
    name: "HLGA618A",
    nokia_code: Fact::c(
        4_370_895,
        "survey:boards (N500 4370895 HLGA618A TFA3F TFBGA108, an L3/L4 parts list, p.9)",
    ),
    model: MODEL,
    version: VERSION,
    tx_lead: None,
};
