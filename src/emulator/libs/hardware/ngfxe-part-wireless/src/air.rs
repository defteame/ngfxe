// SPDX-License-Identifier: MPL-2.0

//! The air the FM receiver hears: the emulator's five stations, the same on every phone. Three play Kevin MacLeod's
//! music and two the project's test patterns (`docs/decisions.md#music-set`), as a function of guest time alone
//! ([`programme_at`]); the node plays the samples the host gave it (its sound store,
//! `ngfxe_emu_core::surface::SoundStore`, not state). The read frame gives the tuned station, its level, the IF counter
//! and the stereo flag; a search runs at once to the next station at or above the stop level, or to the band's end.
//! Nothing here is state: the frame follows from the tuner's five write registers, and off-station it reads the
//! board's two status bytes.
//!
//! The node lends [`read_frame`] to its tuner ([`crate::tea5767::Air`]; on three GenIO pins on the UPP boards, on the
//! PDA GPIO on the TIKU boards) and plays the programmes on its mixer.
//!
//! What the firmware does \[C:fw, C:run\]: every TEA5767 build drives the chip alike (6220 04.08 and 06.34, 6610i
//! 03.10, 7250i 05.41 in `hw_radio.c`, 5140 3.17 in `chw_radio.c`). A presence test writes `3A AA 60 10 00` and wants
//! the PLL word back. A search uses the chip's search mode, MUTE and SM set in the first byte (04.08 `0x01385AD2`,
//! 06.34 `0x0110D564`, 3.17 `0x0113D440`), polls RF, reads back the PLL the chip stopped on and clears MUTE (3.17
//! `0x0113D8BA`); the level is the fourth byte's high nibble (3.17 `0x0113D908`). The phones run the chip high-side on
//! its 32.768 kHz crystal in the Europe/US band (`29 C8 39 90 00` on 3.17) \[C:run\]. The frame's layout is the data
//! sheet's \[W\]: write bytes MUTE/SM/PLL, PLL, SUD/SSL/HLSI/MS/MR/ML/SWP1, SWP2/STBY/BL/XTAL/SMUTE/HCC/SNC/SI,
//! PLLREF/DTC; read bytes RF/BLF/PLL, PLL, STEREO/IF, LEV/CI, 0.
//!
//! Chosen \[S\]: the stations' frequencies, levels and stereo flags. The first is at 87.5 MHz, where every phone's
//! Radio opens; none is near the presence test's PLL (122.8 MHz, outside the band).

/// One station on the air.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Station {
    /// Its frequency, kHz.
    pub khz: u32,
    /// The level the receiver's ADC reads on it, 0..=15.
    pub level: u8,
    /// Broadcast in stereo.
    pub stereo: bool,
    /// Its programme: the built-in sounds it plays in turn (`ngfxe_sounds`' items, each at [`RATE`]).
    pub pieces: &'static [&'static Item],
}

/// The rate a station's programme is played at: the mixer's, 16 kHz. In two channels only on a phone whose power chip
/// has two outputs for it (`docs/reference/known-limitations.md`, FM radio).
pub const RATE: u32 = 16_000;

/// The stations, low to high \[S\]: "Monkeys Spinning Monkeys", "Sneaky Snitch", "Scheming Weasel (faster version)",
/// then the test tones and the slow sweep.
const STATIONS: [Station; 5] = [
    Station {
        khz: 87_500,
        level: 12,
        stereo: true,
        pieces: &[&ngfxe_sounds::RADIO_MONKEYS_SPINNING_MONKEYS],
    },
    Station {
        khz: 91_500,
        level: 10,
        stereo: false,
        pieces: &[&ngfxe_sounds::RADIO_SNEAKY_SNITCH],
    },
    Station {
        khz: 95_800,
        level: 13,
        stereo: true,
        pieces: &[&ngfxe_sounds::RADIO_SCHEMING_WEASEL_FASTER],
    },
    Station {
        khz: 100_100,
        level: 9,
        stereo: true,
        pieces: &[&ngfxe_sounds::RADIO_TEST_TONES],
    },
    Station {
        khz: 103_700,
        level: 11,
        stereo: false,
        pieces: &[&ngfxe_sounds::RADIO_SLOW_SWEEP],
    },
];

/// The intermediate frequency, Hz (the part's; 3.17's driver holds 225000 \[C:fw\]).
const IF_HZ: i64 = 225_000;
/// The IF counter on a station: 225 kHz in its 4.096 kHz counts, inside the part's 0x31..=0x3E window \[S\].
const IF_COUNT: u8 = 0x37;
/// How far from a station it is still heard, kHz \[S\].
const HEARD_KHZ: i64 = 25;
/// The search's step, kHz (the part's).
const STEP_KHZ: i64 = 100;

/// The first write byte's MUTE bit.
pub const MUTE: u8 = 0x80;
/// The first write byte's SM bit: search mode.
pub const SM: u8 = 0x40;
/// The third write byte's SUD bit: search up.
const SUD: u8 = 0x80;
/// The third write byte's HLSI bit: high-side injection.
const HLSI: u8 = 0x10;
/// The third write byte's MS bit: forced mono.
const MS: u8 = 0x08;
/// The fourth write byte's STBY bit: standby.
pub const STBY: u8 = 0x40;
/// The fourth write byte's BL bit: the Japanese band.
const BL: u8 = 0x20;
/// The fourth write byte's XTAL bit: the 32.768 kHz crystal.
const XTAL: u8 = 0x10;

use ngfxe_sounds::{Form, Item};

/// The PLL word of the five write registers.
#[must_use]
pub const fn pll(reg: &[u8; 5]) -> u16 {
    (((reg[0] & 0x3F) as u16) << 8) | reg[1] as u16
}

/// The PLL's reference, Hz: the 32.768 kHz crystal, else the 50 kHz the part makes of its 13 MHz or 6.5 MHz clock
/// \[W\].
const fn ref_hz(reg: &[u8; 5]) -> i64 {
    if reg[3] & XTAL != 0 { 32_768 } else { 50_000 }
}

/// The frequency the PLL word tunes, Hz, by the injection side the registers name.
#[must_use]
const fn tuned_hz(reg: &[u8; 5], pll_word: u16) -> i64 {
    let lo = pll_word as i64 * ref_hz(reg) / 4;
    if reg[2] & HLSI != 0 { lo - IF_HZ } else { lo + IF_HZ }
}

/// The PLL word that tunes `hz`, rounded to the nearest.
#[must_use]
pub const fn pll_for(reg: &[u8; 5], hz: i64) -> u16 {
    let lo = if reg[2] & HLSI != 0 { hz + IF_HZ } else { hz - IF_HZ };
    let r = ref_hz(reg);
    let w = (lo * 4 + r / 2) / r;
    if w < 0 {
        0
    } else if w > 0x3FFF {
        0x3FFF
    } else {
        w as u16
    }
}

/// The band the registers select, kHz: Europe/US 87.5–108 MHz, or Japan 76–91 MHz.
#[must_use]
const fn band_khz(reg: &[u8; 5]) -> (i64, i64) {
    if reg[3] & BL != 0 {
        (76_000, 91_000)
    } else {
        (87_500, 108_000)
    }
}

/// The level a search stops at (SSL: 1 low, 2 middle, 3 high; the part allows no 0 in a search, read as low \[S\]).
#[must_use]
const fn stop_level(reg: &[u8; 5]) -> u8 {
    match (reg[2] >> 5) & 3 {
        2 => 7,
        3 => 10,
        _ => 5,
    }
}

/// The station the PLL word tunes, if any.
#[must_use]
pub fn station_at(reg: &[u8; 5], pll_word: u16) -> Option<&'static Station> {
    let khz = tuned_hz(reg, pll_word) / 1000;
    at_frequency(khz).map(|(_, station)| station)
}

/// The station the receiver plays now: tuned to one, not searching, not muted, not in standby.
#[must_use]
pub fn playing(reg: &[u8; 5]) -> Option<&'static Station> {
    if reg[0] & (MUTE | SM) != 0 || reg[3] & STBY != 0 {
        return None;
    }
    station_at(reg, pll(reg))
}

/// The chip's search from the PLL written: the next station up or down, inside the band, whose level reaches the stop
/// level. Returns its PLL word and the station, or the band end's word and `None` (the band-limit flag).
#[must_use]
fn search(reg: &[u8; 5]) -> (u16, Option<&'static Station>) {
    let from = tuned_hz(reg, pll(reg)) / 1000;
    let (lo, hi) = band_khz(reg);
    let up = reg[2] & SUD != 0;
    let stop = stop_level(reg);
    let ahead = |s: &&Station| {
        let k = i64::from(s.khz);
        s.level >= stop && k >= lo && k <= hi && if up { k >= from + STEP_KHZ } else { k <= from - STEP_KHZ }
    };
    let found = if up {
        STATIONS.iter().find(ahead)
    } else {
        STATIONS.iter().rev().find(ahead)
    };
    match found {
        Some(s) => (pll_for(reg, i64::from(s.khz) * 1000), Some(s)),
        None => (pll_for(reg, if up { hi } else { lo } * 1000), None),
    }
}

/// The read frame for the five write registers: the RF flag always (the chip is ready at once), the band-limit flag
/// where a search found nothing, the PLL word (the one written, or the one a search stopped on), then on a station its
/// stereo flag and IF counter and its level, elsewhere the board's two status bytes `off_air`.
#[must_use]
pub fn read_frame(reg: &[u8; 5], off_air: [u8; 2]) -> [u8; 5] {
    let (word, on, blf) = if reg[0] & SM != 0 {
        let (w, s) = search(reg);
        (w, s, s.is_none())
    } else {
        let w = pll(reg);
        (w, station_at(reg, w), false)
    };
    let status = match on {
        Some(s) => [
            (if s.stereo && reg[2] & MS == 0 { 0x80 } else { 0 }) | IF_COUNT,
            s.level << 4,
        ],
        None => off_air,
    };
    [
        0x80 | if blf { 0x40 } else { 0 } | ((word >> 8) as u8 & 0x3F),
        word as u8,
        status[0],
        status[1],
        0,
    ]
}

// --- the programmes ------------------------------------------------------------------------------------------------

/// A piece's decoding the station plays: [`RATE`], mono.
#[must_use]
pub fn piece_form(piece: &Item) -> Option<&'static Form> {
    piece.form(RATE, 1)
}

/// The decoding of it a receiver with two channels plays: [`RATE`], the left first; none for a piece in mono, which
/// plays as [`piece_form`]. As long as that one, sample for sample.
#[must_use]
pub fn piece_form_stereo(piece: &Item) -> Option<&'static Form> {
    piece.form(RATE, 2)
}

/// Whether the receiver has station `i` in both channels: it is broadcast so, and the phone has not forced mono (MS).
#[must_use]
pub fn in_stereo(reg: &[u8; 5], i: usize) -> bool {
    reg[2] & MS == 0 && STATIONS.get(i).is_some_and(|s| s.stereo)
}

/// A station's loop: its pieces' lengths in samples at [`RATE`], end to end.
#[must_use]
fn loop_samples(st: &Station) -> u64 {
    st.pieces
        .iter()
        .filter_map(|p| piece_form(p))
        .map(|f| u64::from(f.samples))
        .sum()
}

/// What station `i` (counted low to high) broadcasts at sample `s` of the air's time (at [`RATE`], from the machine's
/// start): the piece and the sample in it; `None` past the last station. A function of the time alone, the same for
/// every listener.
#[must_use]
pub fn programme_at(i: usize, s: u64) -> Option<(&'static Item, u64)> {
    let st = STATIONS.get(i)?;
    let n = loop_samples(st);
    if n == 0 {
        return None;
    }
    let mut at = s % n;
    for p in st.pieces {
        let len = piece_form(p).map_or(0, |f| u64::from(f.samples));
        if at < len {
            return Some((p, at));
        }
        at -= len;
    }
    None
}

/// The place (counted low to high) of the station the receiver plays now ([`playing`]).
#[must_use]
pub fn playing_at(reg: &[u8; 5]) -> Option<usize> {
    let s = playing(reg)?;
    STATIONS.iter().position(|x| x == s)
}

/// A station near the tuned frequency, and its programme index.
pub(crate) fn at_frequency(khz: i64) -> Option<(usize, &'static Station)> {
    STATIONS
        .iter()
        .enumerate()
        .find(|(_, s)| (i64::from(s.khz) - khz).abs() <= HEARD_KHZ)
}

/// The first station past the current FM channel with sufficient signal strength.
pub(crate) fn next_frequency(khz: i64, up: bool, min_level: u8) -> Option<u32> {
    let mut candidates = STATIONS.iter().filter(|s| {
        let freq = i64::from(s.khz);
        s.level >= min_level
            && if up {
                freq >= khz + STEP_KHZ
            } else {
                freq <= khz - STEP_KHZ
            }
    });
    let station = if up { candidates.next() } else { candidates.next_back() };
    station.map(|s| s.khz)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phones' setting (3.17's, `29 C8 39 90 00`): high side, the crystal, forced mono, search up, stop level low.
    fn regs(word: u16, third: u8) -> [u8; 5] {
        [(word >> 8) as u8 & 0x3F, word as u8, third, 0x10, 0x00]
    }

    #[test]
    fn the_pll_tunes_as_the_part_counts() {
        let r = regs(0x29C8, 0x39);
        assert_eq!(tuned_hz(&r, 0x29C8), 10_696 * 8192 - 225_000);
        // every station's word tunes it back within half a step (4.096 kHz)
        for s in STATIONS {
            let w = pll_for(&r, i64::from(s.khz) * 1000);
            assert!((tuned_hz(&r, w) - i64::from(s.khz) * 1000).abs() <= 4096, "{}", s.khz);
            assert_eq!(station_at(&r, w), Some(&s));
        }
        // low side the other way round
        let l = regs(0, 0x29);
        let w = pll_for(&l, 95_800_000);
        assert!((tuned_hz(&l, w) - 95_800_000).abs() <= 4096);
    }

    #[test]
    fn off_the_air_the_frame_is_as_before() {
        // the presence test's frame, and 90.0 MHz between stations: the PLL echoed, the board's bytes
        for reg in [[0x3A, 0xAA, 0x60, 0x10, 0x00], {
            let r = regs(0, 0x39);
            regs(pll_for(&r, 90_000_000), 0x39)
        }] {
            let f = read_frame(&reg, [0x00, 0x00]);
            assert_eq!(f, [0x80 | (reg[0] & 0x3F), reg[1], 0, 0, 0]);
            assert_eq!(read_frame(&reg, [0x12, 0x34])[2..4], [0x12, 0x34]);
        }
    }

    #[test]
    fn on_a_station_its_level_its_if_and_its_stereo() {
        let r = regs(0, 0x39);
        // 87.5 MHz, where every phone's Radio opens: the first station
        let w = pll_for(&r, 87_500_000);
        // forced mono (MS): no stereo flag
        let f = read_frame(&regs(w, 0x39), [0, 0]);
        assert_eq!(f[2..4], [IF_COUNT, 12 << 4]);
        assert!(!in_stereo(&regs(w, 0x39), 0));
        // stereo allowed: the flag
        let f = read_frame(&regs(w, 0x31), [0, 0]);
        assert_eq!(f[2..4], [0x80 | IF_COUNT, 12 << 4]);
        assert_eq!([0, 1, 5].map(|i| in_stereo(&regs(w, 0x31), i)), [true, false, false]);
        // 30 kHz off: not heard
        let off = pll_for(&r, 87_530_000);
        assert_eq!(read_frame(&regs(off, 0x39), [0, 0])[2..4], [0, 0]);
        // playing: unmuted, out of standby, not searching
        assert_eq!(playing(&regs(w, 0x39)).map(|s| s.khz), Some(87_500));
        let mut m = regs(w, 0x39);
        m[0] |= MUTE;
        assert_eq!(playing(&m), None);
        let mut s = regs(w, 0x39);
        s[3] |= STBY;
        assert_eq!(playing(&s), None);
    }

    #[test]
    fn a_programme_is_a_function_of_the_time() {
        // the first station: its piece, then round again
        let (p, at) = programme_at(0, 0).unwrap();
        assert_eq!((p.id, at), ("radio/monkeys-spinning-monkeys", 0));
        let first = u64::from(
            piece_form(&ngfxe_sounds::RADIO_MONKEYS_SPINNING_MONKEYS)
                .unwrap()
                .samples,
        );
        assert_eq!(loop_samples(&STATIONS[0]), first);
        let (p, at) = programme_at(0, first + 5).unwrap();
        assert_eq!((p.id, at), ("radio/monkeys-spinning-monkeys", 5));
        let n = loop_samples(&STATIONS[0]);
        assert_eq!(programme_at(0, n + 7), programme_at(0, 7));
        // the five, in order: the three pieces, then the project's two patterns
        let ids: [Option<&str>; 5] = core::array::from_fn(|i| programme_at(i, 3).map(|(p, _)| p.id));
        assert_eq!(
            ids,
            [
                "radio/monkeys-spinning-monkeys",
                "radio/sneaky-snitch",
                "radio/scheming-weasel-faster",
                "radio/test-tones",
                "radio/slow-sweep"
            ]
            .map(Some)
        );
        assert_eq!(programme_at(5, 0), None);
        // every piece of every station is in the set, at the rate the mixer plays
        for st in STATIONS {
            for p in st.pieces {
                let mono = piece_form(p).expect("its decoding");
                // the two decodings of a piece keep the same time
                if let Some(two) = piece_form_stereo(p) {
                    assert_eq!(two.samples, mono.samples, "{}", p.id);
                }
            }
        }
        // the station playing, by its place
        let r = regs(0, 0x39);
        assert_eq!(playing_at(&regs(pll_for(&r, 95_800_000), 0x39)), Some(2));
    }

    #[test]
    fn a_search_stops_at_the_next_station_or_the_band_s_end() {
        let base = regs(0, 0x39);
        let at = |khz: i64| pll_for(&base, khz * 1000);
        let search_from = |khz: i64, third: u8| {
            let mut r = regs(at(khz), third);
            r[0] |= MUTE | SM;
            read_frame(&r, [0, 0])
        };
        // up from 87.5 MHz, where Radio opens on the first station (SUD, stop level low): the next, 91.5 MHz, ready, no
        // band limit
        let f = search_from(87_500, 0x80 | 0x39);
        assert_eq!(pll(&[f[0], f[1], 0, 0, 0]), at(91_500));
        assert_eq!(f[0] & 0xC0, 0x80);
        assert_eq!(f[3], 10 << 4);
        // down from 91.0 MHz: the first, 87.5 MHz, the band's start itself
        let f = search_from(91_000, 0x39);
        assert_eq!(pll(&[f[0], f[1], 0, 0, 0]), at(87_500));
        assert_eq!(f[0] & 0xC0, 0x80);
        assert_eq!(f[3], 12 << 4);
        // down from 100.0 MHz: 95.8 MHz
        let f = search_from(100_000, 0x39);
        assert_eq!(pll(&[f[0], f[1], 0, 0, 0]), at(95_800));
        // the stop level high (10): 100.1 MHz (9) and 103.7 MHz (11): up from 96 MHz stops at 103.7
        let f = search_from(96_000, 0x80 | 0x60 | 0x19);
        assert_eq!(pll(&[f[0], f[1], 0, 0, 0]), at(103_700));
        // past the last station, 103.7 MHz: the band's end and its flag, off the air
        let f = search_from(103_800, 0x80 | 0x39);
        assert_eq!(f[0] & 0xC0, 0xC0);
        assert_eq!(pll(&[f[0], f[1], 0, 0, 0]), at(108_000));
        assert_eq!(f[2..4], [0, 0]);
        // down from the band's start: its start
        let f = search_from(87_500, 0x39);
        assert_eq!(f[0] & 0xC0, 0xC0);
        assert_eq!(pll(&[f[0], f[1], 0, 0, 0]), at(87_500));
    }
}
