// SPDX-License-Identifier: MPL-2.0

//! Audio parts (L6) beside the power companion's codec: loudspeaker amplifiers, buzzers on its buzzer output, and an
//! application engine's own codec.

use ngfxe_desc::{AmplifierPart, BuzzerPart, BuzzerPoint, CodecPart, Fact, ModelKey};

/// National's LM4890, the TIKU EDGE boards' loudspeaker amplifier (N150), fed by the power companion's amplifier
/// outputs; a die pin drives its shutdown.
pub static LM4890: AmplifierPart = AmplifierPart {
    name: "LM4890",
    nokia_code: Fact::c(
        4_341_429,
        "survey:boards (the TIKU EDGE boards' level 3/4 parts list, Issue 1 p.19: N150 4341429, 'AF AMP \
         0.4W/2.6V(LM4890ITLX)USMD9')",
    ),
    model: Fact::Unknown("its shutdown is the board's pin: no model of its own is designed yet"),
    gain_q16: Fact::Unknown("the board's gain resistors are not read"),
    level_q16: Fact::Unknown("no model plays through it yet"),
};

/// National's LM4890 as the Nokia 6600's board has it (N330): between the power chip's HF output and the loudspeaker, on
/// while its shutdown input is high. Its sources: the parts list (`doc:nhl10/Iss2/02-nhl10-partslist`) and the
/// schematics (`doc:nhl10/Schematics_4.0` p. 2).
pub static LM4890_HF: AmplifierPart = AmplifierPart {
    name: "LM4890",
    nokia_code: Fact::c(
        4_341_221,
        "survey:boards (the board's parts list, Issue 2: N330 4341221, 'AF AMP 0.4W/2.6V LM4890 USMD9')",
    ),
    model: Fact::d(
        ModelKey("amplifier"),
        "doc:TI LM4890 data sheet (SNAS138L) p.1 (the shutdown pin, active low); survey:boards (the board's schematics \
         4.0 p. 2: J330 from GenIO 8 to its shutdown)",
    ),
    gain_q16: Fact::Unknown("the board's gain resistors are not read"),
    level_q16: Fact::Unknown("its sounds play by the board's own volume references"),
};

/// National's LM4890 as the Nokia 2300's board sets it (N180, the same part as [`LM4890`]): bridged between the power
/// chip's HF and HFCM outputs and the loudspeaker, on while its shutdown input is high.
///
/// - **Its gain** \[C\]: the bridged gain is 2 x Rf / Ri; the 2300's drawing has 12 kOhm in (R181, R159) and 22 kOhm in the
///   feedback (R180, R158), so 3.67 V/V, 11.3 dB.
/// - **Its level in the mix** \[D\]: the model plays the released phones' words without their own output stages, so the
///   2300's loudspeaker path is played 6.6 dB up, at which its ringing tone is as loud as the 6610i's, each at its own
///   default volume (both measured). 6.6 dB is within the 11.3 dB, and the ringing tone's peaks stay far from clipping.
///
/// Its sources: the RM-4/RM-5 service manual (level 3/4, Issue 1 2004-02; `doc:rh18/L3 L4 Issue 1 2004-02 RM-4 RM-5/`):
/// its parts list p.14 (N180), its engine chapter p.17, table 12 (GENIO\[14\] on the amplifier's shutdown) and its
/// schematics p.14 (the gain resistors); the loudness runs on the 2300's 8.11 and the 6610i's 4.20.
pub static LM4890_RM4: AmplifierPart = AmplifierPart {
    name: "LM4890",
    nokia_code: Fact::c(
        4_341_429,
        "survey:boards (the board's level 3/4 parts list, Issue 1 2004-02 p.14: N180 4341429, 'AF AMP \
         0.4W/2.6V(LM4890ITLX)USMD9')",
    ),
    model: Fact::d(
        ModelKey("amplifier"),
        "doc:TI LM4890 data sheet (SNAS138L) p.1 (the shutdown pin, active low); survey:boards (the board's engine \
         chapter p.17, table 12: GENIO[14] on the Boomer's shutdown)",
    ),
    gain_q16: Fact::c(
        240_299,
        "doc:TI LM4890 data sheet (SNAS138L) p.19 (AVD = 2 x Rf / Ri); survey:boards (the board's schematics p.14: \
         R181, R159 12 kOhm; R180, R158 22 kOhm): 3.67 V/V",
    ),
    level_q16: Fact::d(
        140_113,
        "survey:runs (6.6 dB: a released phone's ringing tone at its default against this board's at its own, rms \
         over their sounding parts 1,443 against 678 (C:run)); within the part's 11.3 dB",
    ),
};

/// TI's TPA2010D1, the Nokia 1600's loudspeaker amplifier (N2150): a filter-free class D amplifier between the power
/// chip's earpiece output and the loudspeaker, on while its shutdown input is high.
///
/// - **Its gain** \[C\]: TI sets it as 2 x 150 kOhm / RI, with RI at least 15 kOhm (20 V/V); the 1600's drawing has 18 kOhm
///   in both inputs (R2158, R2159), so 16.7 V/V, 24.4 dB.
/// - **Its level in the mix** \[D\]: the model plays the released phones' words without their own output stages, so the
///   1600's loudspeaker path is played 12 dB up, at which its ringing tone is as loud as the 6610i's at the same volume
///   bits (both measured). The 6610i's own stage, an LM4855 the firmware programs, is not computed. 12 dB is within the
///   24.4 dB, and the ringing tone's peaks stay far from clipping.
///
/// Its sources: the RH-64/RH-70 schematics 1.0, 2005-07-12 (`doc:rh64/Schematics 1.0 2005-07-12 RH-64 RH-70`)
/// p.3 (its shutdown on GenIO 14, the gain resistors R2158 and R2159); the loudness runs on the 1600's 7.02 and
/// the 6610i.
pub static TPA2010D1: AmplifierPart = AmplifierPart {
    name: "TPA2010D1",
    nokia_code: Fact::Unknown("the parts list prints no code for N2150"),
    model: Fact::d(
        ModelKey("amplifier"),
        "doc:TI TPA2010D1 data sheet (SLOS417D) p.3 (SHUTDOWN: active low); survey:boards (the board's schematics \
         1.0, 2005-07-12, p.3: its shutdown on GenIO 14)",
    ),
    gain_q16: Fact::c(
        1_092_267,
        "doc:TI TPA2010D1 data sheet (SLOS417D) p.4 (RI at least 15 kOhm), p.11 (Gain = 2 x 150 kOhm / RI); \
         survey:boards (the board's schematics 1.0, 2005-07-12, p.3: R2158, R2159 18 kOhm): 16.7 V/V",
    ),
    level_q16: Fact::d(
        260_904,
        "survey:runs (12 dB: a released phone's ringing tone at its default against this board's, the first two \
         stretches' rms 1,382 and 1,621 against 316 and 433 (C:run)); within the part's 24.4 dB",
    ),
};

/// National's LM4855, the loudspeaker's and the stereo headset's amplifier (N150 on three boards): its paths and its
/// volume are set over three GenIO lines (`ngfxe_part_audio::lm4855`). The FM receiver's left and right go straight
/// into it.
pub static LM4855: AmplifierPart = AmplifierPart {
    name: "LM4855",
    nokia_code: Fact::c(
        4_341_417,
        "survey:boards (a board's level 3/4 parts list: N150 4341417, 'AF AMP 85MW 5V LM4855ITLX USMD18')",
    ),
    model: Fact::d(
        ModelKey("lm4855"),
        "doc:TI LM4855 data sheet (SNAS164C), tables 2 to 4 and \"SPI operational description\"",
    ),
    gain_q16: Fact::c(
        260_904,
        "doc:TI LM4855 data sheet (SNAS164C), table 4: the loudspeaker's gain is fixed at 12 dB",
    ),
    level_q16: Fact::Unknown("the other phones' loudspeakers are set to be as loud as these phones' (LM4890_RM4)"),
};

/// TI's TLV320AIC23B, the Communicators' stereo codec (N4100), on their application engine
/// (`ngfxe_part_audio::aic23b`).
pub static TLV320AIC23B: CodecPart = CodecPart {
    name: "TLV320AIC23B",
    nokia_code: Fact::Unknown("the parts list's code, '434B271', is no number"),
    model: Fact::c(ModelKey("aic23b"), "doc:TI TLV320AIC23B data manual (SLWS106H) §3.1"),
};

const fn down(hz: u16, down_db: u8) -> BuzzerPoint {
    BuzzerPoint { hz, down_db }
}

/// The two buzzers' data sheets [`BUZZER_5140211`]'s responses start from.
const BUZZER_SHEETS: &str = "doc:Same Sky CMT-8530S-SMT-TR data sheet p.2; doc:TDK SDR08540M3-01 data sheet p.3; \
                             their peaks at 3 kHz";

/// [`BUZZER_5140211`]'s response behind the case ([`BuzzerPart::soft`]).
const SOFT_3KHZ: &[BuzzerPoint] = &[
    down(250, 16),
    down(500, 12),
    down(1_000, 10),
    down(1_500, 9),
    down(2_000, 7),
    down(2_500, 3),
    down(3_000, 0),
    down(3_500, 4),
    down(4_000, 8),
    down(5_000, 12),
    down(6_000, 16),
    down(7_000, 20),
    down(8_000, 26),
];

/// [`BUZZER_5140211`]'s response on its own ([`BuzzerPart::bright`]).
const BRIGHT_3KHZ: &[BuzzerPoint] = &[
    down(250, 30),
    down(500, 23),
    down(1_000, 16),
    down(1_500, 15),
    down(2_000, 12),
    down(2_500, 5),
    down(3_000, 0),
    down(3_500, 4),
    down(4_000, 8),
    down(5_000, 12),
    down(6_000, 16),
    down(7_000, 20),
    down(8_000, 26),
];

/// Nokia's 10.4 x 8.7 x 3.1 mm buzzer (the 8310's B301). Nokia's documents say two things of its sound \[C\]: the parts
/// list "85db3khz 3.0v", and the system module's chapter "Target SPL is 100dB (A) at 5cm"
/// (`doc:nhm7/L3 L4 Issue 2 2002-03/3-NHM7SYS p.26`). No data sheet and no recording of it was found, so both its
/// responses are other makers' curves moved to its 3 kHz:
///
/// - **What the sheets say** \[W\]: Same Sky's CMT-8530S-SMT-TR (8.5 x 8.5 x 3 mm, 2,730 Hz) and TDK's SDR08540M3-01
///   (8.5 x 8.5 x 4 mm, 2,670 Hz) draw their sound pressure for a half-duty square wave: 10 to 11 dB below the peak at
///   1 kHz and 14 to 18 dB at 500 Hz, 9 dB at 4 kHz, and a second peak 3 to 6 dB below the first at 5 to 7 kHz.
/// - **What that says of the part** \[D\]: at 1 kHz and below, the overtones of that square wave that fall on the peak
///   make about all the sound the sheets draw, so the part gives the note itself less than they show.
///   [`BuzzerPart::bright`] has 16 dB less at 1 kHz and 23 dB less at 500 Hz. Driven as the makers drove theirs, it is
///   4 dB (rms) off each sheet up to 4 kHz.
/// - **Chosen** \[S\]: the sheets' second peak is left out, as the phone's case and sound holes take the highs; and for
///   [`BuzzerPart::soft`] the fall below the peak is gentler, 9 to 12 dB from 1.5 kHz down to 500 Hz, as a case
///   broadens a peak. That is 6 to 7 dB (rms) off the sheets, and the notes themselves are clearly heard.
/// - **Its level** \[S\]: at the loudest of the 8310's five ringing volumes a tune is 6 dB(A) louder than the 6220's at
///   its loudest, and 6 dB(A) quieter than the 8310's own start-up tune \[C:run\]. The fourth, which the phone comes
///   with, is then about as loud as the 6220's.
pub static BUZZER_5140211: BuzzerPart = BuzzerPart {
    name: "Buzzer 85db3khz 3.0v 10.4x8.7x3.1",
    nokia_code: Fact::c(5_140_211, "doc:L3 L4 Issue 2 2002-03, parts list p.25 (B301)"),
    soft: Fact::s(SOFT_3KHZ, BUZZER_SHEETS),
    bright: Fact::d(BRIGHT_3KHZ, BUZZER_SHEETS),
    level: Fact::s(
        0x1800,
        "doc:L3 L4 Issue 2 2002-03, system module p.26 (a loud one, no more: the number is chosen)",
    ),
};

/// Where the 1100's buzzer's sound comes from: the 8310's.
const AS_BUZZER_5140211: &str = "survey:boards (BUZZER_5140211's: nothing of this one's sound is known)";

/// The 1100's buzzer, between the battery's line and the power chip's buzzer driver. Nokia's documents give its code
/// and name and nothing of its sound, and no data sheet or recording of it was found: its responses and its level are
/// [`BUZZER_5140211`]'s, the 8310's buzzer, until one is. Its sources: the parts list
/// (`doc:rh18/L3 L4 Issue 2 2004-07 RH-18 RH-36 RH-38/02-rh18-parts` p.8) and the service bulletin
/// (`doc:rh18/Service Bulletins/rh18-004_v7` p.7).
pub static BUZZER_5140287: BuzzerPart = BuzzerPart {
    name: "BUZZER ASSY DNS07652",
    nokia_code: Fact::c(
        5_140_287,
        "doc:L3 L4 Issue 2 2004-07, parts list p.8 (I013, Buzzer assembly); doc:Service Bulletin 004 version 7 p.7 \
         (5140287 BUZZER ASSY DNS07652)",
    ),
    soft: Fact::s(SOFT_3KHZ, AS_BUZZER_5140211),
    bright: Fact::s(BRIGHT_3KHZ, AS_BUZZER_5140211),
    level: Fact::s(0x1800, AS_BUZZER_5140211),
};
