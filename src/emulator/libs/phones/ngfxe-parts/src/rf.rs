// SPDX-License-Identifier: MPL-2.0

//! RF transceiver dies (L6) on the UPP's RF control bus: the Helgo family, all answered by one model
//! (`ngfxe-part-rf`'s `helgo`), and the MJOELNER, the HAGAR 5 and the HUGIN +, each answered by its own (`mjoelner`,
//! `hagar`, `hugin`).
//!
//! The HELGO73A drops in for the HLGA618A on one board with two passive changes (the NHL-4JX's SB-014: "Helga618A can
//! be used with HWID1455"). Both DSP code families drive the two through one register map and read the die's version
//! to choose their only difference: register 22's width and bits 8–7 of the gain words.
//!
//! The HELGO85 (the 3220's board `rh37-6253`) is a row of the same model: the later DSP generation's programs drive the
//! same register map plus register 2's transmit word. Its chain's transmit lead is 109 quarter bits, 9 fewer than the
//! first chain's 118 \[S, fitted\]: the later programs send a burst 9 quarter bits later against the air they hear. The
//! other rows name no lead and take the MFI's 118. Its second row, [`HELGO85_V4_4371005`], answers the version a
//! unit holds.
//!
//! The MJOELNER is another family, with its own register map and model, and its own chain's transmit lead, 29 quarter
//! bits \[S, fitted\], and receive delay, 104 quarter bits \[S, fitted\].
//!
//! The HAGAR 5 (the 8310's) has its own model, `ngfxe-part-rf`'s `hagar`, a transmit lead of 62 quarter bits \[S\] and
//! a receive delay of 92 \[S, fitted to the centre of its build's SCH search, as the MJOELNER's\].
//!
//! The HUGIN + is another again: whole words in place of an address field, and no reset line on its boards.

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
    rx_delay: Some(Fact::s(
        92,
        "fitted to the centre: it centres the coarse FCCH alignment's measured range in the SCH search window. The DSP \
         loads CTSIFTC with 0x238 + 8 x the FCCH peak's age when the samples reach it (0x835626, C:fw), so a chain \
         that delivers later puts that frame later (D). Its SCH code correlates the training sequence at 29 positions \
         and expects position 14 (0x837240, 0x82F5C4, C:fw), which falls at the frame the bursts settle it at, 94.5 \
         to 99.0 quarter bits after the cell's (C:run). The coarse alignment less the delay spans -46 to +54 quarter \
         bits over 227 finds (-50 to -100 dBm, ARFCN 62 and 700, delays 0, 76, 92 and 104, C:run); 92 puts that \
         range at positions 1.8 to 26.9, and every search then decodes the SCH at its first find, at every level in \
         both bands (C:run). Its program opens the SCH window at CTSIRTR 4591, in the MJOELNER program's 4575 to \
         4599 (C:run). The System Module gives the chain but no latency \
         (ngfxe:docs/architecture/families/upp.md#the-rf-ic)",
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
    rx_delay: None,
};

/// [`HELGO73A_4370949`] on the 6230's board, whose build expects its chain to deliver its samples later: the same part
/// under the same code, its receive delay fitted to that build. The UPP boards that fit the part keep the row without
/// one; whether the die, the companion's converters or the baseband's receiver hold the difference is not known
/// \[U\].
pub static HELGO73A_UEME_4370949: RfPart = RfPart {
    rx_delay: Some(Fact::s(
        66,
        "fitted to the centre of the phone's own corrections: after the first SCH it reads, the DSP moves its frame \
         once by what the burst's place in the window tells it (CTSIFTCLR, C:run), by no more than 56 quarter bits \
         either way, and past that it does not read the burst. Up to then its frame comes from the FCCH, by when the \
         samples reach it (CTSIFTC loaded with 0x248 at each block, C:run), so a chain that delivers later takes its \
         delay off that correction (D; one start corrects by +56 with none, +8 with 48 and -40 with 96, C:run). Delay \
         and correction together are 22 to 106 over 360 starts from -50 to -100 dBm on three GSM 900 channels, in \
         steps of 4; 66 is their middle within a step: every correction lies within 44 either way and every first SCH \
         is read (C:run). No document gives the chain's latency \
         (ngfxe:docs/architecture/families/tiku.md#the-radio)",
    )),
    ..HELGO73A_4370949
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
        "the family's 10, on which the later programs were measured (the HELGO73A's row, on the board they ran on): a \
         placeholder, as a unit's die holds 4 (the row below), until the boards measured on it are measured on the 4 \
         (survey:dossiers)",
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

/// The HELGO85 with its version register as a unit holds it: 4, where [`HELGO85_4371005`] answers the family's 10. One
/// part under one order code, in two rows until the boards measured on the 10 are measured on the 4: the later DSP
/// generation's programs treat 0 and 10 alike, and for any other value they set bits 8–7 in every gain word and write
/// register 22 as 16 bits \[C:fw\].
pub static HELGO85_V4_4371005: RfPart = RfPart {
    version: Fact::d(
        4,
        wd2_unit!(
            "(the unit's cellular software keeps the RF chip's version as \"0204\", two bytes in hex) [C:hw]; the ",
            "DSP's program gives those bytes as a constant 2, then register 14's bits 15-12 (",
            wd2_builds!("the DSP's version answer at 0x83378C) [C:fw]")
        ),
    ),
    ..HELGO85_4371005
};

/// HELGO86G (TFBGA88): a later member of the family in the HELGO85's package. No run has tuned on it: its model, its
/// version and its chain's transmit lead are the family's, taken for it \[S\].
pub static HELGO86G_4380053: RfPart = RfPart {
    name: "HELGO86G",
    nokia_code: Fact::c(
        4_380_053,
        ape_cmt_manual!("02", "parts p. 28 and p. 32 (HELGO86G TFBGA88)"),
    ),
    model: Fact::s(
        ModelKey("helgo"),
        "survey:dsp (one register map for the family's other members); no program that fits this one has run on it",
    ),
    version: Fact::s(0x0A, "survey:dsp (the family's 10, taken for it)"),
    tx_lead: None,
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
/// a software condition (bulletin SB-018), which names no type for the F7. The 1100's and the 2300's bulletins give
/// 4380061 as a PMB3347 in LFLGA80 (RH-18 SB-032, RM-4 SB-017), so whether the 3100's F7 is a PMB3347, or one code
/// served both types, is not known \[U\]. Its model is `ngfxe-part-rf`'s `mjoelner`; no register of it reads a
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

/// HUGIN + (PMB3258 V1.1, N7600): a direct-conversion transceiver with the modulator and the synthesiser inside, its
/// 26 MHz reference from a VCXO the companion's AFC steers. It hangs on the RF bus alone, with no reset line
/// (`UppPoint::RfBusNoReset`). Its model is `ngfxe-part-rf`'s `hugin`, its register map as the Nokia 1600's 7.02
/// programs it; nothing of it is ever read back.
pub static HUGIN_PLUS_PMB3258: RfPart = RfPart {
    name: "HUGIN +",
    nokia_code: Fact::Unknown("the parts list prints no code for N7600"), // not-a-model-name: its place on the board
    model: Fact::d(
        ModelKey("hugin"),
        "its register map as 7.02's DSP code programs it: whole 24-bit words, the register in the low three \
         bits, the synthesiser's divider exact for every channel of four bands (survey:firmware; ngfxe-part-rf's \
         hugin)",
    ),
    version: Fact::u(
        0,
        "the DSP's code reads nothing back from the part, and the model reads no version (survey:firmware (7.02); \
         ngfxe-part-rf's hugin)",
    ),
    tx_lead: Some(Fact::s(
        76,
        "fitted to the middle of what the network takes (survey:firmware (7.02)): from 44 to 108 every burst of a \
         registration and of a call's set-up is heard, timing -32 to +32 quarter bits, so it may move 32 to either \
         side; at 40 and at 112 forty of forty-one are lost and the phone does not get in (C:run). At 76 they arrive \
         at timing 0. No document gives the chain's latency",
    )),
    rx_delay: Some(Fact::s(
        88,
        "fitted to the centre (survey:firmware (7.02)): the DSP's search takes the SCH's burst only 12 to 44 symbols \
         into its window (C:run). With no delay the burst stands 40 to 56 symbols in, and of twelve starts at \
         different moments of the cell's multiframe one finds it in the first window; with 88 (22 symbols) it stands \
         21 to 33 in, and all twelve do (C:run). No document gives the chain's latency",
    )),
};

/// MJOELNER (PMB3347; LFBGA80, N600): the dual-band board's version of the PMB3346, with that one's model and its
/// chain's lead and delay. A build of the board finds the cell, registers and takes a call on them \[C:run\].
pub static MJOELNER_4370999: RfPart = RfPart {
    name: "MJOELNER",
    nokia_code: Fact::c(4_370_999, "doc:L3 L4 Issue 1 2004-02, parts list p.14 (N600)"),
    model: Fact::d(
        ModelKey("mjoelner"),
        "doc:L3 L4 Issue 1 2004-02, engine chapter p.8 (a Mjoelner too); survey:runs (the build measured tunes both its \
         directions, sets its gain, camps, registers and takes a call on the PMB3346's register map (C:run))",
    ),
    version: Fact::u(
        0,
        "survey:runs (no register of the part reads a version back in the measured runs, and the model reads none)",
    ),
    tx_lead: Some(Fact::s(
        29,
        "survey:runs (the PMB3346's, fitted on another board; the bursts of the build measured arrive at timing 0 with \
         it (C:run))",
    )),
    rx_delay: Some(Fact::s(
        104,
        "survey:runs (the PMB3346's, fitted on another board; the build measured takes its synchronisation and its \
         blocks with it (C:run), and where they lie in its window is not measured)",
    )),
};

/// MJOELNER (PMB3347; LFBGA80, N600) under the code the 1100's later parts list gives it: [`MJOELNER_4370999`]'s part,
/// the same name and package, so its model and its chain's lead and delay \[D\]. Its source: the parts list
/// (`doc:rh18/L3 L4 Issue 2 2004-07 RH-18 RH-36 RH-38/02-rh18-parts` p.15).
pub static MJOELNER_4380015: RfPart = RfPart {
    name: "MJOELNER",
    nokia_code: Fact::c(
        4_380_015,
        "doc:L3 L4 Issue 2 2004-07, parts list p.15 (N600, PMB3347 LFBGA80; Issue 1 gives 4370999)",
    ),
    ..MJOELNER_4370999
};

/// The RoHS N601. Its PMB3347 shares a register model with [`MJOELNER_4370999`]. Its chain's lead and delay were fitted on
/// a board with the PMB3346 and carried to the PMB3347 parts \[S\]; the board's build finds the cell and registers with
/// them \[C:run\], and no phone of this board has been measured.
pub static MJOELNER_4380013: RfPart = RfPart {
    name: "MJOELNER",
    nokia_code: Fact::c(4_380_013, wd2_rohs!("N601")),
    model: Fact::d(
        ModelKey("mjoelner"),
        wd2_rohs!("N601 is a PMB3347, as is the modelled part 4370999"),
    ),
    version: Fact::u(0, "ngfxe:ngfxe-part-rf reads no version field on this model"),
    tx_lead: Some(Fact::s(
        29,
        "survey:runs (the PMB3346's, fitted on another board, as part 4370999 has it; the build measured registers with \
         it (C:run), and no phone of this board is measured)",
    )),
    rx_delay: Some(Fact::s(
        104,
        "survey:runs (the PMB3346's, fitted on another board, as part 4370999 has it; the build measured takes its \
         synchronisation and its blocks with it (C:run), and no phone of this board is measured)",
    )),
};
