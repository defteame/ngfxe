// SPDX-License-Identifier: MPL-2.0

//! The GMSK bursts of 3GPP TS 45.002 §5.2 (normal, synchronization, frequency correction, dummy and access) with
//! their tail bits and training and synchronization sequences; a coded block's bits placed in them and taken out; and
//! the reduced TDMA frame number the SCH carries (45.002 §3.3.2.2.1, 45.010 §4).
//!
//! A burst is its modulating bits BN0.. in transmission order, one per `u8` (45.002 §5.2.2: "the bit with the lowest
//! bit number is transmitted first"), without the guard period. The coded bits it carries are 45.003's e(k) (116 in a
//! normal burst, [`crate::coding::interleave`]). Modulation (45.004) and encryption (43.020) are not done here. The
//! training sequences are TSC set 1, the only set without VAMOS (45.002 Table 5.2.3a); on the BCCH and CCCH the TSC
//! is the BCC (§5.2.3.1).

use crate::coding::Soft;

/// Modulating bits of a full burst, BN0..BN147 (without the 8.25-bit guard period).
pub const BITS: usize = 148;
/// Modulating bits of an access burst, BN0..BN87 (without its 68.25-bit extended guard period).
pub const ACCESS_BITS: usize = 88;
/// A full burst: normal, synchronization, frequency correction or dummy.
pub type Burst = [u8; BITS];

/// The training sequence bits BN61..BN86 of TSC set 1 for GMSK, TSC 0..7 (45.002 Table 5.2.3a).
#[rustfmt::skip]
pub const TSC: [[u8; 26]; 8] = [
    [0, 0, 1, 0, 0, 1, 0, 1, 1, 1, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 0, 1, 1, 1],
    [0, 0, 1, 0, 1, 1, 0, 1, 1, 1, 0, 1, 1, 1, 1, 0, 0, 0, 1, 0, 1, 1, 0, 1, 1, 1],
    [0, 1, 0, 0, 0, 0, 1, 1, 1, 0, 1, 1, 1, 0, 1, 0, 0, 1, 0, 0, 0, 0, 1, 1, 1, 0],
    [0, 1, 0, 0, 0, 1, 1, 1, 1, 0, 1, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 1, 1, 1, 0],
    [0, 0, 0, 1, 1, 0, 1, 0, 1, 1, 1, 0, 0, 1, 0, 0, 0, 0, 0, 1, 1, 0, 1, 0, 1, 1],
    [0, 1, 0, 0, 1, 1, 1, 0, 1, 0, 1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 1, 1, 1, 0, 1, 0],
    [1, 0, 1, 0, 0, 1, 1, 1, 1, 1, 0, 1, 1, 0, 0, 0, 1, 0, 1, 0, 0, 1, 1, 1, 1, 1],
    [1, 1, 1, 0, 1, 1, 1, 1, 0, 0, 0, 1, 0, 0, 1, 0, 1, 1, 1, 0, 1, 1, 1, 1, 0, 0],
];

/// The extended training sequence bits BN42..BN105 of the synchronization burst (45.002 Table 5.2.5-3, "unless
/// otherwise stated").
pub const SB_TRAINING: [u8; 64] = [
    1, 0, 1, 1, 1, 0, 0, 1, 0, 1, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, //
    1, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 0, 0, 1, 0, 1, 1, 0, 1, 0, 1, 0, //
    0, 0, 1, 0, 1, 0, 1, 1, 1, 0, 1, 1, 0, 0, 0, 0, 1, 1, 0, 1, 1,
];

/// The mixed bits BN3..BN144 of the dummy burst, as 45.002 §5.2.6 prints them; its line ending without a comma
/// ("…, 1, 0, 1") runs on into the next, as the count of 142 requires \[D\].
pub const DUMMY_MIXED: [u8; 142] = [
    1, 1, 1, 1, 1, 0, 1, 1, 0, 1, 1, 1, 0, 1, 1, 0, 0, 0, 0, 0, 1, 0, 1, //
    0, 0, 1, 0, 0, 1, 1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 1, 0, //
    0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 0, 0, 0, 1, 1, 1, 0, 0, 0, 1, 0, 1, 1, 1, 0, //
    0, 0, 1, 0, 1, 1, 1, 0, 0, 0, 1, 0, 1, //
    0, 1, 1, 1, 0, 1, 0, 0, 1, 0, 1, 0, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 1, 0, 0, //
    1, 1, 1, 1, 0, 1, 0, 0, 1, 1, 1, 1, 1, 0, 0, 0, 1, 0, 0, 1, 0, 1, 1, 1, 1, 1, 0, //
    1, 0, 1, 0,
];

/// The extended tail bits BN0..BN7 of an access burst (45.002 Table 5.2.7-2).
pub const ACCESS_TAIL: [u8; 8] = [0, 0, 1, 1, 1, 0, 1, 0];

/// The synch. sequence bits BN8..BN48 of an access burst: TS0, and TS1 and TS2 for packet access (45.002 Table
/// 5.2.7-3; 44.060 says which one an MS sends).
pub const ACCESS_SYNC: [[u8; 41]; 3] = [
    [
        0, 1, 0, 0, 1, 0, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 1, //
        1, 0, 0, 1, 1, 0, 1, 0, 1, 0, 1, 0, 0, 0, 1, 1, 1, 1, 0, 0, //
        0,
    ],
    [
        0, 1, 0, 1, 0, 1, 0, 0, 1, 1, 1, 1, 1, 0, 0, 0, 1, 0, 0, 0, //
        0, 1, 1, 0, 0, 0, 1, 0, 1, 1, 1, 1, 0, 0, 1, 0, 0, 1, 1, 0, //
        1,
    ],
    [
        1, 1, 1, 0, 1, 1, 1, 1, 0, 0, 1, 0, 0, 1, 1, 1, 0, 1, 0, 1, //
        0, 1, 1, 0, 0, 0, 0, 0, 1, 1, 0, 1, 1, 0, 1, 1, 1, 0, 1, 1, //
        1,
    ],
];

/// An access burst's synch. sequence (45.002 Table 5.2.7-3).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum AccessSync {
    /// TS0: every access burst unless 44.060 says otherwise.
    #[default]
    Ts0,
    /// TS1, for packet access.
    Ts1,
    /// TS2, for packet access.
    Ts2,
}

/// A normal burst (45.002 §5.2.3.1): tail bits, e(0..57) at BN3..BN60, training sequence code `tsc` (0..7, set 1)
/// at BN61..BN86, e(58..115) at BN87..BN144, tail bits. The stealing flags hl(B) and hu(B) (45.003 §3.1.4) are
/// e(57) and e(58), at BN60 and BN87 beside the training sequence.
#[must_use]
pub fn normal(e: &[u8; 116], tsc: u8) -> Burst {
    let mut b = [0u8; BITS];
    b[3..61].copy_from_slice(&e[..58]);
    b[61..87].copy_from_slice(&TSC[usize::from(tsc & 7)]);
    b[87..145].copy_from_slice(&e[58..]);
    b
}

/// The 116 coded bits of a received normal burst.
#[must_use]
pub fn normal_rx(b: &[Soft; BITS]) -> [Soft; 116] {
    let mut e = [Soft::ERASED; 116];
    e[..58].copy_from_slice(&b[3..61]);
    e[58..].copy_from_slice(&b[87..145]);
    e
}

/// A synchronization burst (45.002 §5.2.5): tail bits, e(0..38) at BN3..BN41, the extended training sequence at
/// BN42..BN105, e(39..77) at BN106..BN144, tail bits.
#[must_use]
pub fn synchronization(e: &[u8; 78]) -> Burst {
    let mut b = [0u8; BITS];
    b[3..42].copy_from_slice(&e[..39]);
    b[42..106].copy_from_slice(&SB_TRAINING);
    b[106..145].copy_from_slice(&e[39..]);
    b
}

/// The 78 coded bits of a received synchronization burst.
#[must_use]
pub fn synchronization_rx(b: &[Soft; BITS]) -> [Soft; 78] {
    let mut e = [Soft::ERASED; 78];
    e[..39].copy_from_slice(&b[3..42]);
    e[39..].copy_from_slice(&b[106..145]);
    e
}

/// The frequency correction burst (45.002 §5.2.4): all bits 0, which GMSK turns into an unmodulated carrier
/// 1625/24 kHz above the nominal frequency.
#[must_use]
pub const fn frequency_correction() -> Burst {
    [0; BITS]
}

/// The dummy burst (45.002 §5.2.6): tail bits and the mixed bits.
#[must_use]
pub fn dummy() -> Burst {
    let mut b = [0u8; BITS];
    b[3..145].copy_from_slice(&DUMMY_MIXED);
    b
}

/// An access burst (45.002 §5.2.7): the extended tail bits, the synch. sequence at BN8..BN48, e(0..35) at
/// BN49..BN84, three tail bits.
#[must_use]
pub fn access(e: &[u8; 36], sync: AccessSync) -> [u8; ACCESS_BITS] {
    let mut b = [0u8; ACCESS_BITS];
    b[..8].copy_from_slice(&ACCESS_TAIL);
    b[8..49].copy_from_slice(&ACCESS_SYNC[sync as usize]);
    b[49..85].copy_from_slice(e);
    b
}

/// The 36 coded bits of a received access burst.
#[must_use]
pub fn access_rx(b: &[Soft; ACCESS_BITS]) -> [Soft; 36] {
    let mut e = [Soft::ERASED; 36];
    e.copy_from_slice(&b[49..85]);
    e
}

/// The reduced TDMA frame number an SCH carries (45.002 §3.3.2.2.1): T1 = FN div (26 × 51) (11 bits), T2 = FN mod
/// 26 (5 bits), T3' = (T3 − 1) div 10 with T3 = FN mod 51 (3 bits).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Rfn {
    /// T1, 0..2047.
    pub t1: u16,
    /// T2, 0..25.
    pub t2: u8,
    /// T3', 0..4.
    pub t3p: u8,
}

impl Rfn {
    /// The RFN of frame `fn_` if it carries the SCH (FN mod 51 is 1, 11, 21, 31 or 41: 45.002 Table 3 of clause 7);
    /// `None` otherwise, where T3' is undefined.
    #[must_use]
    pub const fn of_frame(fn_: u32) -> Option<Rfn> {
        let t3 = fn_ % 51;
        if t3 % 10 != 1 {
            return None;
        }
        Some(Rfn {
            t1: ((fn_ / (26 * 51)) & 0x7FF) as u16,
            t2: (fn_ % 26) as u8,
            t3p: ((t3 - 1) / 10) as u8,
        })
    }

    /// The frame number a mobile takes from the SCH: FN = 51((T3 − T2) mod 26) + T3 + 51 × 26 × T1, with T3 =
    /// 10 T3' + 1 (45.010 §4 i)), computed by [`crate::tdma::fn_from_t`].
    #[must_use]
    pub const fn frame(self) -> u32 {
        crate::tdma::fn_from_t(self.t1 as u32, self.t2 as u32, 10 * self.t3p as u32 + 1)
    }
}
