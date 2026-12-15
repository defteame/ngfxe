// SPDX-License-Identifier: MPL-2.0

//! Audio parts (L6) beside the power companion's codec: loudspeaker amplifiers, and buzzers on its buzzer output.

use ngfxe_desc::{AmplifierPart, BuzzerPart, BuzzerPoint, Fact};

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
};

const fn down(hz: u16, down_db: u8) -> BuzzerPoint {
    BuzzerPoint { hz, down_db }
}

/// The two buzzers' data sheets [`BUZZER_5140211`]'s responses start from.
const BUZZER_SHEETS: &str = "doc:Same Sky CMT-8530S-SMT-TR data sheet p.2; doc:TDK SDR08540M3-01 data sheet p.3; \
                             their peaks at 3 kHz";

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
    soft: Fact::s(
        &[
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
        ],
        BUZZER_SHEETS,
    ),
    bright: Fact::d(
        &[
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
        ],
        BUZZER_SHEETS,
    ),
    level: Fact::s(
        0x1800,
        "doc:L3 L4 Issue 2 2002-03, system module p.26 (a loud one, no more: the number is chosen)",
    ),
};
