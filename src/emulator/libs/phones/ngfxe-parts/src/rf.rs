// SPDX-License-Identifier: MPL-2.0

//! RF transceiver dies (L6) on the UPP's RF control bus: the Helgo family, all answered by one model
//! (`ngfxe-part-rf`'s `helgo`), and the MJOELNER, answered by its own (`mjoelner`).
//!
//! The HELGO73A drops in for the HLGA618A on one board with two passive changes (the NHL-4JX's SB-014: "Helga618A can
//! be used with HWID1455"). Both DSP code families drive the two through one register map and read the die's version
//! to choose their only difference: register 22's width and bits 8–7 of the gain words.
//!
//! The HELGO85 (the 3220's board `rh37-6253`) is a row of the same model: the later DSP generation's programs drive the
//! same register map plus register 2's transmit word. Its chain's transmit lead is 109 quarter bits, 9 fewer than the
//! first chain's 118 \[S, fitted\]: the later programs send a burst 9 quarter bits later against the air they hear. The
//! other rows name no lead and take the MFI's 118.
//!
//! The MJOELNER is another family, with its own register map and model, and its own chain's transmit lead, 29 quarter
//! bits \[S, fitted\], and receive delay, 104 quarter bits \[S, fitted\].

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
    rx_delay: None,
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
    rx_delay: None,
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
    rx_delay: None,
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
    rx_delay: None,
};

/// MJOELNER (PMB3346, F3; LFBGA80, N601): a direct-conversion triple-band transceiver whose own VCXO, on a 26 MHz
/// crystal, clocks the baseband, its AFC set over the serial bus. Its F7 (4380065, later 4380061) replaced it without
/// a software condition (bulletin SB-018). Its model is `ngfxe-part-rf`'s `mjoelner`; no register of it reads a
/// version back, so the F3 and the F7 are one part to the code as far as it reaches. Its chain hands the DSP its
/// samples later than the first chain does: its receive delay is fitted, as its transmit lead is; the service manual's
/// RF chapter gives the chain but no latency.
///
/// With the lead fitted at 29, 89 quarter bits below the first chain's 118, a transmit window takes 89 samples more
/// than a first-chain window of the same length \[D\]. Its build's windows are as long as the first generation's to
/// 2 quarter bits (`CTSITTR` to `CTSITSTR` 777 quarter bits for a normal burst and 536 for an access burst, against
/// 775 and 535), and its program writes the same words, 704 for a normal burst and 448 for an access burst
/// \[C:run\]. So a window takes 749 samples for 704 words (508 for 448), and its last 45 samples (60 for an access
/// burst) come from an empty FIFO, after the burst's last word \[D\]. The model sends 0 for them \[S\]; what a real
/// MFI sends there, and how the 89 quarter bits split between the chain's transmit and receive latency, is not known.
pub static MJOELNER_F3_4370867: RfPart = RfPart {
    name: "MJOELNER",
    nokia_code: Fact::c(
        4_370_867,
        "survey:boards (N601 4370867 MJOELNER RF ASIC, LFBGA80: the parts list p.17, p.20)",
    ),
    model: Fact::d(
        ModelKey("mjoelner"),
        "its own register map as the DSP code of the builds that fit it programs it, the same length table, routines \
         and constants in two product types' programs: Helgo's frame, its own divider packing, band and gain words, \
         AFC and measurement; the build measured camps, registers, calls, texts and attaches to GPRS on it (survey:dsp; \
         survey:boards; ngfxe-part-rf's mjoelner)",
    ),
    version: Fact::u(
        0,
        "no register of the part reads a version back in any measured run, and the model reads none (survey:boards; \
         ngfxe-part-rf's mjoelner)",
    ),
    tx_lead: Some(Fact::s(
        29,
        "fitted, as the first chain's 118 was (survey:dsp): at 118 every access and dedicated burst of the build \
         measured arrives 89 quarter bits late on the emulated air, and at 29 at timing 0 (C:run); whether this die or \
         the companion's converters hold the difference is unknown (survey:boards)",
    )),
    rx_delay: Some(Fact::s(
        104,
        "fitted to the centre (survey:dsp): the build's SCH decoder takes the burst only 48 to 84 symbols into its \
         232-symbol window (successes at 49 to 54 and 77 to 83 symbols, failures at 19 to 47 and 89 to 106, C:run); 104 \
         (26 symbols) puts every die's burst 61 to 73 symbols in, where the Helgo builds' bursts land with none (69 to \
         78, C:run). Its program opens that window about 33 to 36 symbols earlier in its frame than the Helgo programs \
         (CTSIRTR 4575 to 4599 against 4671 to 4775, C:run) with the same FCCH alignment (CTSIFTC loaded with 0x238 + 8 \
         x the peak's distance, C:fw), so it expects its chain to deliver its samples later (D). The RF chapter gives \
         the chain (base band amplifiers, two low-pass filters, DC compensation and the AGC's steps, then the \
         companion's converters) but no latency (survey:boards)",
    )),
};
