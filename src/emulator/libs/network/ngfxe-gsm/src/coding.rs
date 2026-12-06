// SPDX-License-Identifier: MPL-2.0

//! GSM channel coding (3GPP TS 45.003) for the channels a DCT-4 handset's layer 1 codes: encoders, and hard-decision
//! decoders for the network side and for checking the handset's bursts.
//!
//! | channel | module | 45.003 |
//! |---|---|---|
//! | BCCH, PCH, AGCH, SDCCH, SACCH, CBCH; PDTCH CS-1, PACCH | [`xcch`] | §4.1, §4.4, §4.5; §5.1.1, §5.2 |
//! | FACCH/F | [`facch`] | §4.2 |
//! | SCH | [`sch`] | §4.7 (the information element: 44.018 §9.1.30a) |
//! | RACH, PRACH (8 and 11 bits) | [`rach`] | §4.6.1, §5.3 |
//! | TCH/FS, TCH/EFS | [`tch_fs`] | §3.1 |
//! | TCH/AFS | [`tch_afs`] | §3.9.4 |
//! | PDTCH CS-1…CS-4 | [`pdtch`] | §5.1.1–§5.1.4 |
//!
//! The building blocks ([`cyclic`], [`conv`], [`interleave`]) are public too. `ngfxe-bts`, the burst front end, holds
//! the TCH/F's diagonal interleavers. The bursts are [`crate::burst`]'s (45.002 §5.2).
//!
//! **LLE mode only.** HLE mode exchanges layer-2 blocks (`ngfxe-um`'s `AirL2`) and never reaches this module; LLE
//! mode's burst-level network and the LLE's radio checks use it. Written from the specifications.
//!
//! **Bits** are unpacked, one per `u8` (0 or 1), named as in 45.003 §2.2: d(k) the data into the coder, u(k) after the
//! block code, c(k) after the convolutional code (C(k) before puncturing), i(B,j) interleaved, e(B,k) a burst's 116
//! coded bits. Octets map onto d(k) least significant bit first (44.004 §7.10, [`bits_of_octets`]).
//!
//! **Decoding** is left open by 45.003 (§1: "It does not specify the channel decoding method"). The decoders are
//! maximum-likelihood on hard decisions of [`Soft`] bits (Viterbi over the terminated trellis, nearest codeword for
//! the short block codes) **\[S\]**, with erasures and punctured bits as no information. Each returns a [`Decoded`]
//! carrying the verdict of the block's check (fire code, CRC, RACH colour).
//!
//! `no_std`, no global state, no allocation on a coding path. Ciphering (43.020 A5) is outside: these bits are before
//! encryption.

pub mod conv;
pub mod cyclic;
pub mod facch;
pub mod interleave;
pub mod pdtch;
pub mod rach;
pub mod sch;
pub mod tch_afs;
pub mod tch_fs;
pub mod xcch;

/// A received code bit as a log-likelihood ratio, `log P(0)/P(1)` **\[S\]**: the sign is the decision (positive 0,
/// negative 1), the magnitude its reliability, and 0 an erasure (a punctured bit, or no opinion).
///
/// The decoders here use the sign only; the magnitude is carried for soft-decision decoding.
#[derive(Copy, Clone, Default, PartialEq, Eq, Hash, Debug)]
pub struct Soft(pub i8);

impl Soft {
    /// An erasure.
    pub const ERASED: Soft = Soft(0);
    /// A certain 0.
    pub const ZERO: Soft = Soft(i8::MAX);
    /// A certain 1.
    pub const ONE: Soft = Soft(-i8::MAX);

    /// Hard bit `b` as a certain soft bit (only its least significant bit counts).
    #[must_use]
    pub const fn from_bit(b: u8) -> Soft {
        if b & 1 == 0 { Soft::ZERO } else { Soft::ONE }
    }

    /// The hard decision: `Some(0)`, `Some(1)`, or `None` for an erasure.
    #[must_use]
    pub const fn hard(self) -> Option<u8> {
        if self.0 > 0 {
            Some(0)
        } else if self.0 < 0 {
            Some(1)
        } else {
            None
        }
    }

    /// The hard decision with an erasure read as 0.
    #[must_use]
    pub const fn bit(self) -> u8 {
        (self.0 < 0) as u8
    }
}

/// `bits` as certain soft bits, as an ideal channel delivers them.
#[must_use]
pub fn soft<const N: usize>(bits: &[u8; N]) -> [Soft; N] {
    let mut s = [Soft::ERASED; N];
    for (s, &b) in s.iter_mut().zip(bits) {
        *s = Soft::from_bit(b);
    }
    s
}

/// The hard decisions of `rx`, an erasure read as 0.
#[must_use]
pub fn hard<const N: usize>(rx: &[Soft; N]) -> [u8; N] {
    let mut b = [0u8; N];
    for (b, s) in b.iter_mut().zip(rx) {
        *b = s.bit();
    }
    b
}

/// The Hamming distance between `rx`'s hard decisions and `bits`, pair by pair up to the shorter length. An erasure
/// matches anything.
fn mismatches(rx: &[Soft], bits: impl IntoIterator<Item = u8>) -> usize {
    rx.iter()
        .zip(bits)
        .filter(|&(s, b)| s.hard().is_some_and(|h| h != b))
        .count()
}

/// The bits d(0..d.len()) of a block of octets by 44.004 §7.10: bit m (1..8, 1 the least significant) of octet n
/// (1..) is d(8(n−1)+m−1). A block whose bit count is not a multiple of 8 takes bits 1..n of its last octet (44.060
/// §10.0b.1).
///
/// # Panics
///
/// If `octets` is shorter than `d.len()` bits.
pub fn bits_of_octets(octets: &[u8], d: &mut [u8]) {
    assert!(
        octets.len() * 8 >= d.len(),
        "a block of {} bits needs {} octets",
        d.len(),
        d.len().div_ceil(8)
    );
    for (k, bit) in d.iter_mut().enumerate() {
        *bit = (octets[k / 8] >> (k % 8)) & 1;
    }
}

/// The octets of the bits d(0..d.len()), the inverse of [`bits_of_octets`]. The last octet's bits past the block are
/// 0; octets after it are not written.
///
/// # Panics
///
/// If `octets` is shorter than `d.len()` bits.
pub fn octets_of_bits(d: &[u8], octets: &mut [u8]) {
    assert!(
        octets.len() * 8 >= d.len(),
        "a block of {} bits needs {} octets",
        d.len(),
        d.len().div_ceil(8)
    );
    let used = d.len().div_ceil(8);
    octets[..used].fill(0);
    for (k, &bit) in d.iter().enumerate() {
        octets[k / 8] |= (bit & 1) << (k % 8);
    }
}

/// The check a decoded block failed ([`Decoded::check`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Failed {
    /// The fire code of the xCCH, FACCH and CS-1 blocks (§4.1.2).
    Fire,
    /// The 3-bit CRC over class 1a of TCH/FS and TCH/EFS (§3.1.2.1).
    ClassOneA,
    /// EFR's 8-bit CRC of the preliminary channel coding (§3.1.1.1).
    EfrCrc,
    /// The 6-bit CRC over class 1a of an AMR speech frame (§3.9.4.3).
    AmrCrc,
    /// The SCH's 10 parity bits (§4.7).
    SchParity,
    /// A random-access burst's colour bits (§4.6.1, §5.3.2.3) name another BSIC than the receiver's: another cell's
    /// burst, or noise.
    Colour {
        /// The BSIC the colour bits name.
        bsic: u8,
    },
    /// The 16-bit block check sequence of PDTCH CS-2…CS-4 (§5.1.2.2).
    Bcs,
}

/// A decoded block: the data, the distance from the received bits to the chosen codeword, and the verdict of the
/// block's checks.
///
/// The data are kept whatever the verdict (speech concealment uses a bad frame's bits); [`Decoded::good`] returns them
/// only when every check passed.
#[must_use]
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Decoded<T> {
    data: T,
    distance: u16,
    check: Result<(), Failed>,
}

impl<T> Decoded<T> {
    /// A decoder's result.
    pub(crate) const fn new(data: T, distance: u16, check: Result<(), Failed>) -> Self {
        Decoded { data, distance, check }
    }

    /// The data, if the block passed its check.
    #[must_use]
    pub fn good(self) -> Option<T> {
        self.check.ok().map(|()| self.data)
    }

    /// Whether the block passed its check.
    #[must_use]
    pub const fn is_good(&self) -> bool {
        self.check.is_ok()
    }

    /// The verdict: `Ok(())`, or the check the block failed.
    pub const fn check(&self) -> Result<(), Failed> {
        self.check
    }

    /// How many non-erased received bits disagree with the chosen codeword: the bit errors corrected, if the block is
    /// right.
    #[must_use]
    pub const fn distance(&self) -> u16 {
        self.distance
    }

    /// The decoded data whatever the verdict (for concealment and diagnostics).
    #[must_use]
    pub const fn raw(&self) -> &T {
        &self.data
    }

    /// The data (whatever the verdict), the distance and the verdict.
    pub fn into_parts(self) -> (T, u16, Result<(), Failed>) {
        (self.data, self.distance, self.check)
    }

    /// The data mapped by `f` (a frame's bits into its parameters, say), distance and verdict unchanged.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Decoded<U> {
        Decoded {
            data: f(self.data),
            distance: self.distance,
            check: self.check,
        }
    }

    /// Adds a further check; the first failure stands.
    pub(crate) fn and(self, check: Result<(), Failed>) -> Decoded<T> {
        Decoded {
            check: self.check.and(check),
            ..self
        }
    }
}
