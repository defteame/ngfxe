// SPDX-License-Identifier: MPL-2.0

//! The modem tests' helpers: a sample format, a burst through a channel into a window, random bursts of every kind
//! (seeded by the test kit; `NGFXE_TEST_SEED` replays a run), and a digest of samples.

#![allow(dead_code)]

use ngfxe_gsm::burst::AccessSync;
use ngfxe_testkit::Rng;
use ngfxe_um::burst::{AirBurst, Kind, Slot};
use ngfxe_um::iq::{Iq, IqFormat};
use ngfxe_um::modem::channel::Channel;

/// A 16-bit format at `osr`, a −60 dBm signal 8000 LSB in amplitude.
pub(crate) fn format(osr: u8) -> IqFormat {
    IqFormat {
        osr,
        bits: 16,
        ref_dbm: -60,
        ref_amp: 8000,
    }
}

/// The window around a burst, `lead` symbols either side: its start in τ (half a symbol later at osr 1, so a sample
/// falls on each bit's instant, kT + T/2) and its length.
pub(crate) fn window(kind: Kind, osr: u8, lead: usize) -> (i32, usize) {
    let start = -(lead as i32) * 64 + if osr == 1 { 32 } else { 0 };
    (start, (kind.len() + 2 * lead) * usize::from(osr))
}

/// `burst` through `ch` into a window of `lead` symbols either side: the samples, the window's start and the bits
/// modulated (with any injected errors).
pub(crate) fn transmit(ch: &mut Channel, burst: &AirBurst, fmt: &IqFormat, lead: usize) -> (Vec<Iq>, i32, [u8; 148]) {
    let (start, n) = window(burst.kind, fmt.osr, lead);
    let mut iq = vec![Iq::default(); n];
    let sent = ch.receive(burst, fmt, start, &mut iq);
    (iq, start, sent)
}

/// A burst of `kind` with random coded bits, at −60 dBm.
pub(crate) fn random_burst(rng: &mut Rng, kind: Kind) -> AirBurst {
    let slot = Slot::default();
    let mut b = match kind {
        Kind::Normal { tsc } => AirBurst::normal(slot, &core::array::from_fn(|_| rng.u8() & 1), tsc),
        Kind::Synchronization => AirBurst::synchronization(slot, &core::array::from_fn(|_| rng.u8() & 1)),
        Kind::Access { sync } => AirBurst::access(slot, &core::array::from_fn(|_| rng.u8() & 1), sync),
        Kind::FrequencyCorrection => AirBurst::frequency_correction(slot),
        Kind::Dummy => AirBurst::dummy(slot),
    };
    b.power_cdbm = -6000;
    b
}

/// Every kind of burst the receiver takes: eight training sequences, synchronization, three access synch. sequences,
/// dummy.
pub(crate) fn kinds() -> Vec<Kind> {
    let mut k: Vec<Kind> = (0..8).map(|tsc| Kind::Normal { tsc }).collect();
    k.push(Kind::Synchronization);
    for sync in [AccessSync::Ts0, AccessSync::Ts1, AccessSync::Ts2] {
        k.push(Kind::Access { sync });
    }
    k.push(Kind::Dummy);
    k
}

/// A golden's digest: FNV-1a over the samples' bytes, little-endian.
pub(crate) fn digest(iq: &[Iq]) -> u64 {
    use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64};
    iq.iter().fold(FNV1A64_OFFSET, |h, s| {
        fnv1a64(fnv1a64(h, &s.i.to_le_bytes()), &s.q.to_le_bytes())
    })
}
