// SPDX-License-Identifier: MPL-2.0

//! The AMR full-rate speech channel, TCH/AFS (§3.9): speech frames in the eight codec modes (§3.9.4).
//!
//! **Speech** (§3.9.4). The codec's Kd bits s(1..Kd) (26.090's order) are sorted into d(0..Kd) by the mode's table
//! ([`sorting`]). Class 1a's Kd1a bits take a 6-bit CRC, placed between class 1a and class 1b. The Kd + 6 bits go
//! through the mode's terminated recursive systematic code and its puncturing ([`puncturing`]) to 448 bits,
//! c(8..455), after the eight coded in-band bits c(0..7). The block is interleaved and mapped as TCH/FS's (§3.1.3,
//! §3.1.4; [`DiagonalTx`]). No bits are unprotected.
//!
//! **In-band data.** Every speech frame carries two bits id(1), id(0): the mode indication, command or request,
//! depending on the frame (§3.9.4; identifiers from 45.009), coded to 8 bits by §3.9's table. Here they are a number
//! 0..3, 2·id(1) + id(0): CODEC_MODE_1 to CODEC_MODE_4. Receivers take the nearest codeword **\[S\]**; the code's
//! minimum distance is 5, so two errors are corrected \[D: from the table; a test holds it\].
//!
//! **Speech frames only.** The virtual network's cell options turn DTX off (`ngfxe-vnet`'s system information) and
//! the network sends no RATSCCH, so no SID_UPDATE, SID_FIRST, ONSET or RATSCCH frame (§3.9.1–§3.9.3, §3.9.5) is on
//! the air.
//!
//! [`DiagonalTx`]: super::interleave::DiagonalTx

pub mod puncturing;
pub mod sorting;

use super::conv::{self, Conv, depuncture, puncture};
use super::cyclic::AMR;
use super::interleave::CODED;
use super::{Decoded, Failed, Soft, mismatches};

/// A codec mode of TCH/AFS (§3.9.4).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Mode {
    /// TCH/AFS12.2.
    Afs12_2,
    /// TCH/AFS10.2.
    Afs10_2,
    /// TCH/AFS7.95.
    Afs7_95,
    /// TCH/AFS7.4.
    Afs7_4,
    /// TCH/AFS6.7.
    Afs6_7,
    /// TCH/AFS5.9.
    Afs5_9,
    /// TCH/AFS5.15.
    Afs5_15,
    /// TCH/AFS4.75.
    Afs4_75,
}

/// The most speech bits of a frame (TCH/AFS12.2's Kd).
pub const MAX_BITS: usize = 244;

impl Mode {
    /// The eight modes, highest bit rate first.
    pub const ALL: [Mode; 8] = [
        Mode::Afs12_2,
        Mode::Afs10_2,
        Mode::Afs7_95,
        Mode::Afs7_4,
        Mode::Afs6_7,
        Mode::Afs5_9,
        Mode::Afs5_15,
        Mode::Afs4_75,
    ];

    /// Kd: the speech bits of a frame (§3.9.4.2).
    #[must_use]
    pub const fn bits(self) -> usize {
        match self {
            Mode::Afs12_2 => 244,
            Mode::Afs10_2 => 204,
            Mode::Afs7_95 => 159,
            Mode::Afs7_4 => 148,
            Mode::Afs6_7 => 134,
            Mode::Afs5_9 => 118,
            Mode::Afs5_15 => 103,
            Mode::Afs4_75 => 95,
        }
    }

    /// Kd1a: the class 1a bits, which the CRC covers (§3.9.4.2, §3.9.4.3).
    #[must_use]
    pub const fn class_1a(self) -> usize {
        match self {
            Mode::Afs12_2 => 81,
            Mode::Afs10_2 => 65,
            Mode::Afs7_95 => 75,
            Mode::Afs7_4 => 61,
            Mode::Afs6_7 | Mode::Afs5_9 => 55,
            Mode::Afs5_15 => 49,
            Mode::Afs4_75 => 39,
        }
    }

    /// The mode's convolutional code (§3.9.4.4).
    #[must_use]
    pub const fn code(self) -> Conv {
        match self {
            Mode::Afs12_2 => conv::AFS12_2,
            Mode::Afs10_2 => conv::AFS10_2,
            Mode::Afs7_95 => conv::AFS7_95,
            Mode::Afs7_4 => conv::AFS7_4,
            Mode::Afs6_7 => conv::AFS6_7,
            Mode::Afs5_9 => conv::AFS5_9,
            Mode::Afs5_15 => conv::AFS5_15,
            Mode::Afs4_75 => conv::AFS4_75,
        }
    }

    /// The coded bits the mode does not transmit (§3.9.4.4).
    #[must_use]
    pub const fn punctured(self) -> &'static [u16] {
        match self {
            Mode::Afs12_2 => &puncturing::PUNCT_12_2,
            Mode::Afs10_2 => &puncturing::PUNCT_10_2,
            Mode::Afs7_95 => &puncturing::PUNCT_7_95,
            Mode::Afs7_4 => &puncturing::PUNCT_7_4,
            Mode::Afs6_7 => &puncturing::PUNCT_6_7,
            Mode::Afs5_9 => &puncturing::PUNCT_5_9,
            Mode::Afs5_15 => &puncturing::PUNCT_5_15,
            Mode::Afs4_75 => &puncturing::PUNCT_4_75,
        }
    }

    /// The mode's sorting table: d(j) = s(table(j) + 1) (§3.9.4.2, Tables 7–14).
    #[must_use]
    pub const fn sorting(self) -> &'static [u8] {
        match self {
            Mode::Afs12_2 => &sorting::SORT_12_2,
            Mode::Afs10_2 => &sorting::SORT_10_2,
            Mode::Afs7_95 => &sorting::SORT_7_95,
            Mode::Afs7_4 => &sorting::SORT_7_4,
            Mode::Afs6_7 => &sorting::SORT_6_7,
            Mode::Afs5_9 => &sorting::SORT_5_9,
            Mode::Afs5_15 => &sorting::SORT_5_15,
            Mode::Afs4_75 => &sorting::SORT_4_75,
        }
    }

    /// Ku = Kd + 6: the bits after the CRC (§3.9.4.3).
    const fn u_bits(self) -> usize {
        self.bits() + 6
    }
}

/// The in-band data's codewords in a speech frame, CODEC_MODE_1..4: bit j is ic(j) (§3.9's table prints
/// ic(7)..ic(0)).
pub const INBAND_SPEECH: [u8; 4] = [0b0000_0000, 0b1011_1010, 0b0101_1101, 0b1110_0111];

/// The 8 coded bits ic(0..7) of in-band data `id` (0..3) in a speech frame.
#[must_use]
pub fn inband_speech(id: u8) -> [u8; 8] {
    core::array::from_fn(|j| (INBAND_SPEECH[usize::from(id & 3)] >> j) & 1)
}

/// The in-band data of a speech frame's received ic(0..7): the nearest codeword and its Hamming distance; a tie goes
/// to the lower id.
#[must_use]
fn inband_speech_rx(ic: &[Soft; 8]) -> (u8, u8) {
    let mut best = (0u8, u8::MAX);
    for id in 0..4u8 {
        let dist = mismatches(ic, inband_speech(id)) as u8;
        if dist < best.1 {
            best = (id, dist);
        }
    }
    best
}

/// d(0..Kd) from the codec's bits s(1..Kd) (`s[j]` is s(j + 1)): d(j) = s(table(j) + 1) (§3.9.4.2).
///
/// # Panics
///
/// If `s` or `d` is not Kd bits long.
pub fn d_of_s(mode: Mode, s: &[u8], d: &mut [u8]) {
    assert!(
        s.len() == mode.bits() && d.len() == mode.bits(),
        "{mode:?} frames are {} bits",
        mode.bits()
    );
    for (d, &t) in d.iter_mut().zip(mode.sorting()) {
        *d = s[usize::from(t)];
    }
}

/// The codec's bits s(1..Kd) from d(0..Kd), the inverse of [`d_of_s`].
///
/// # Panics
///
/// If `s` or `d` is not Kd bits long.
pub fn s_of_d(mode: Mode, d: &[u8], s: &mut [u8]) {
    assert!(
        s.len() == mode.bits() && d.len() == mode.bits(),
        "{mode:?} frames are {} bits",
        mode.bits()
    );
    for (&b, &t) in d.iter().zip(mode.sorting()) {
        s[usize::from(t)] = b;
    }
}

/// A speech frame's 456 coded bits from its codec mode, the codec's bits s(1..Kd) (`s[j]` is s(j + 1)) and the
/// in-band data `id` (0..3) (§3.9.4).
///
/// # Panics
///
/// If `s` is not the mode's Kd bits long.
#[must_use]
pub fn encode_speech(mode: Mode, s: &[u8], id: u8) -> [u8; CODED] {
    let kd = mode.bits();
    let k1a = mode.class_1a();
    let mut d = [0u8; MAX_BITS];
    d_of_s(mode, s, &mut d[..kd]);
    // u: class 1a, the parity, class 1b (§3.9.4.3)
    let mut u = [0u8; MAX_BITS + 6];
    u[..k1a].copy_from_slice(&d[..k1a]);
    AMR.parity(&d[..k1a], &mut u[k1a..k1a + 6]);
    u[k1a + 6..mode.u_bits()].copy_from_slice(&d[k1a..kd]);
    let code = mode.code();
    let mut full = [0u8; 700];
    let n = code.coded_len(mode.u_bits());
    code.encode(&u[..mode.u_bits()], &mut full[..n]);
    let mut c = [0u8; CODED];
    c[..8].copy_from_slice(&inband_speech(id));
    puncture(&full[..n], mode.punctured(), &mut c[8..]);
    c
}

/// A decoded speech frame.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Speech {
    /// The codec mode it was decoded in.
    pub mode: Mode,
    /// The codec's bits s(1..Kd) in `s[..Kd]`; the rest 0.
    pub s: [u8; MAX_BITS],
    /// The in-band data (0..3).
    pub id: u8,
    /// The Hamming distance of the in-band bits from the codeword of `id`.
    pub id_distance: u8,
}

impl Speech {
    /// The codec's bits s(1..Kd).
    #[must_use]
    pub fn bits(&self) -> &[u8] {
        &self.s[..self.mode.bits()]
    }
}

/// A speech frame from its 456 received coded bits in codec mode `mode`, which the receiver knows from earlier
/// frames' in-band data (§3.9.4). The speech bits are corrected and class 1a checked by the CRC ([`Failed::AmrCrc`]:
/// a bad frame); the in-band data is the nearest codeword.
pub fn decode_speech(mode: Mode, c: &[Soft; CODED]) -> Decoded<Speech> {
    let kd = mode.bits();
    let k1a = mode.class_1a();
    let code = mode.code();
    let n = code.coded_len(mode.u_bits());
    let mut full = [Soft::ERASED; 700];
    depuncture(&c[8..], mode.punctured(), &mut full[..n]);
    let mut u = [0u8; MAX_BITS + 6];
    let distance = code.decode(&full[..n], &mut u[..mode.u_bits()]);
    let mut d = [0u8; MAX_BITS];
    d[..k1a].copy_from_slice(&u[..k1a]);
    d[k1a..kd].copy_from_slice(&u[k1a + 6..mode.u_bits()]);
    let mut s = [0u8; MAX_BITS];
    s_of_d(mode, &d[..kd], &mut s[..kd]);
    let mut ic = [Soft::ERASED; 8];
    ic.copy_from_slice(&c[..8]);
    let (id, id_distance) = inband_speech_rx(&ic);
    let check = if AMR.check(&d[..k1a], &u[k1a..k1a + 6]) {
        Ok(())
    } else {
        Err(Failed::AmrCrc)
    };
    Decoded::new(
        Speech {
            mode,
            s,
            id,
            id_distance,
        },
        distance,
        check,
    )
}
