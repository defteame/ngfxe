// SPDX-License-Identifier: MPL-2.0

//! [`AirBurst`]: the radio boundary one layer below [`AirL2`](crate::AirL2). Per `(ARFCN, TN, FN)` one burst of hard
//! modulating bits in either direction, laid out as 45.002 §5.2 gives them (`ngfxe_gsm::burst`), with its training
//! sequence, received power and timing and frequency offsets. A demodulator's soft bits are `ngfxe_gsm::coding::Soft`.

use ngfxe_gsm::burst::{self as layout, AccessSync};

/// The bits of a full burst, BN0..BN147.
pub const BITS: usize = layout::BITS;
/// The bits of an access burst, BN0..BN87.
pub const ACCESS_BITS: usize = layout::ACCESS_BITS;

/// Which way a burst goes.
#[derive(Copy, Clone, Default, PartialEq, Eq, Hash, Debug)]
pub enum Link {
    /// Network to handset.
    #[default]
    Downlink,
    /// Handset to network.
    Uplink,
}

/// Where a burst is on the air.
#[derive(Copy, Clone, Default, PartialEq, Eq, Hash, Debug)]
pub struct Slot {
    /// The ARFCN.
    pub arfcn: u16,
    /// The timeslot, 0..7.
    pub tn: u8,
    /// The TDMA frame number (45.002 §4.3.3).
    pub frame: u32,
    /// The direction.
    pub link: Link,
}

/// What a burst is, and so how its bits are laid out (45.002 §5.2).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// A normal burst with training sequence code `tsc` (0..7, set 1).
    Normal {
        /// The training sequence code.
        tsc: u8,
    },
    /// A synchronization burst.
    Synchronization,
    /// A frequency correction burst.
    FrequencyCorrection,
    /// A dummy burst.
    Dummy,
    /// An access burst with the synch. sequence `sync`.
    Access {
        /// TS0, TS1 or TS2.
        sync: AccessSync,
    },
}

impl Kind {
    /// The burst's modulating bits: 148, or 88 for an access burst.
    #[must_use]
    pub const fn len(self) -> usize {
        match self {
            Kind::Access { .. } => ACCESS_BITS,
            _ => BITS,
        }
    }

    /// Always false (the pair of [`Kind::len`]).
    #[must_use]
    pub const fn is_empty(self) -> bool {
        false
    }

    /// The runs of coded bits e(k) the burst carries, as `[first, end)` bit numbers (45.002 §5.2.3–§5.2.7): 116 in a
    /// normal burst (with the stealing flags), 78 in a synchronization burst, 36 in an access burst, none otherwise.
    #[must_use]
    pub const fn coded(self) -> &'static [(usize, usize)] {
        match self {
            Kind::Normal { .. } => &[(3, 61), (87, 145)],
            Kind::Synchronization => &[(3, 42), (106, 145)],
            Kind::Access { .. } => &[(49, 85)],
            Kind::FrequencyCorrection | Kind::Dummy => &[],
        }
    }

    /// The span a receiver estimates the channel on, `[first, end)`: the training sequence (normal and dummy,
    /// BN61..BN86), the extended training sequence (synchronization, BN42..BN105), the extended tail and synch.
    /// sequence (access, BN0..BN48); none for the frequency correction burst, whose bits are all equal.
    #[must_use]
    pub const fn training(self) -> Option<(usize, usize)> {
        match self {
            Kind::Normal { .. } | Kind::Dummy => Some((61, 87)),
            Kind::Synchronization => Some((42, 106)),
            Kind::Access { .. } => Some((0, 49)),
            Kind::FrequencyCorrection => None,
        }
    }

    /// Whether a receiver knows bit `bn` in advance: tail bits and the [`Kind::training`] span; every bit of a
    /// frequency correction burst.
    #[must_use]
    pub const fn is_known(self, bn: usize) -> bool {
        if bn >= self.len() {
            return true;
        }
        match self {
            Kind::FrequencyCorrection => true,
            Kind::Access { .. } => bn < 49 || bn >= 85,
            _ => {
                let (a, b) = match self.training() {
                    Some(t) => t,
                    None => (0, 0),
                };
                bn < 3 || bn >= 145 || (bn >= a && bn < b)
            }
        }
    }

    /// The burst with its coded bits all 0: what a receiver knows of it.
    #[must_use]
    pub fn template(self) -> [u8; BITS] {
        let mut b = [0u8; BITS];
        match self {
            Kind::Normal { tsc } => b = layout::normal(&[0; 116], tsc),
            Kind::Synchronization => b = layout::synchronization(&[0; 78]),
            Kind::FrequencyCorrection => b = layout::frequency_correction(),
            Kind::Dummy => b = layout::dummy(),
            Kind::Access { sync } => b[..ACCESS_BITS].copy_from_slice(&layout::access(&[0; 36], sync)),
        }
        b
    }
}

/// One burst on the air.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct AirBurst {
    /// Where it is.
    pub slot: Slot,
    /// What it is.
    pub kind: Kind,
    /// Its modulating bits BN0.., `kind.len()` of them, the rest 0.
    pub bits: [u8; BITS],
    /// Its power at the receiver's antenna, in hundredths of a dBm (the network's: the cell's level, centred in its
    /// RXLEV class, [`crate::level`]).
    pub power_cdbm: i32,
    /// Its arrival relative to the timeslot's nominal timing, in τ = T/64 (positive: late).
    pub timing: i32,
    /// Its carrier's offset from the channel's nominal frequency, in Hz.
    pub freq: i32,
}

impl AirBurst {
    /// A burst at 0 dBm, nominal timing and frequency.
    #[must_use]
    pub const fn new(slot: Slot, kind: Kind, bits: [u8; BITS]) -> AirBurst {
        AirBurst {
            slot,
            kind,
            bits,
            power_cdbm: 0,
            timing: 0,
            freq: 0,
        }
    }

    /// A normal burst of 116 coded bits and training sequence code `tsc` (45.002 §5.2.3).
    #[must_use]
    pub fn normal(slot: Slot, e: &[u8; 116], tsc: u8) -> AirBurst {
        AirBurst::new(slot, Kind::Normal { tsc: tsc & 7 }, layout::normal(e, tsc))
    }

    /// A synchronization burst of 78 coded bits (45.002 §5.2.5).
    #[must_use]
    pub fn synchronization(slot: Slot, e: &[u8; 78]) -> AirBurst {
        AirBurst::new(slot, Kind::Synchronization, layout::synchronization(e))
    }

    /// The frequency correction burst (45.002 §5.2.4).
    #[must_use]
    pub fn frequency_correction(slot: Slot) -> AirBurst {
        AirBurst::new(slot, Kind::FrequencyCorrection, layout::frequency_correction())
    }

    /// The dummy burst (45.002 §5.2.6).
    #[must_use]
    pub fn dummy(slot: Slot) -> AirBurst {
        AirBurst::new(slot, Kind::Dummy, layout::dummy())
    }

    /// An access burst of 36 coded bits with synch. sequence `sync` (45.002 §5.2.7).
    #[must_use]
    pub fn access(slot: Slot, e: &[u8; 36], sync: AccessSync) -> AirBurst {
        let mut bits = [0u8; BITS];
        bits[..ACCESS_BITS].copy_from_slice(&layout::access(e, sync));
        AirBurst::new(slot, Kind::Access { sync }, bits)
    }

    /// The burst's modulating bits: 148, or 88 for an access burst.
    #[must_use]
    pub fn modulating(&self) -> &[u8] {
        &self.bits[..self.kind.len()]
    }

    /// Copies the coded bits e(0..) into `out`; returns how many (116, 78, 36 or 0).
    pub fn coded(&self, out: &mut [u8]) -> usize {
        let mut n = 0;
        for &(a, b) in self.kind.coded() {
            out[n..n + (b - a)].copy_from_slice(&self.bits[a..b]);
            n += b - a;
        }
        n
    }
}
