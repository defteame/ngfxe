// SPDX-License-Identifier: MPL-2.0

//! The uplink heard as samples from LLE mode's DSP, which is its own GMSK modulator (the MFI paces its samples out in
//! the CTSI's TX window, `ngfxe_ip_upp::mfi::tx`). The BTS's receiver decides the burst, which goes on to
//! [`Bts::uplink`].
//!
//! **Where** \[D\]: an uplink frame begins three timeslots after the downlink frame of the same number, and a handset
//! with no timing advance sends bit 0 at its timeslot's start as the downlink's timing reaches it (45.002 §4.3.1,
//! 45.010 §6.4). The air here has no distance, so bit 0's nominal instant is the uplink timeslot's start on the
//! network's clock. The burst's middle sample picks the timeslot and frame.
//!
//! **What** \[D\], by the schedule ([`schedule::up`]): an access burst on a RACH (whichever of TS0–TS2 fits best), a
//! normal burst in the BCC's training sequence on a block or traffic group, nothing on an idle or PTCCH slot (counted
//! as lost).
//!
//! **Bits**: the reference receiver's (`ngfxe_um::modem::demod`: timing searched within ±[`SEARCH`] symbols, channel
//! estimated on the training span, maximum-likelihood sequence) \[S: the uplink's channel is ideal, so the burst is the
//! handset's modulation alone\]; a fit worse than [`MIN_SNR_CDB`] takes nothing. The timing found (what a BTS would
//! measure as the timing advance, 64 τ a bit period) and the fit are kept for the caller ([`Bts::last_uplink`]).

use ngfxe_um::burst::{AirBurst, Kind, Link, Slot};
use ngfxe_um::iq::{Iq, IqFormat};
use ngfxe_um::modem::demod;

use ngfxe_gsm::burst::AccessSync;

use ngfxe_emu_core::Effects;

use super::hear::TAU_PER_FRAME;
use super::schedule::{self, Up};
use super::{Bts, Engine};
use crate::inc;

/// The receiver's timing search, symbols either side of the nominal instant \[S\].
pub const SEARCH: i32 = 8;
/// The worst fit the receiver takes, hundredths of a decibel \[S\]: a clean burst fits far better, noise or another
/// kind of burst far worse.
pub const MIN_SNR_CDB: i32 = 1_000;
/// Timeslots an uplink frame begins after the downlink's (45.002 §4.3.1).
pub const UPLINK_DELAY_SLOTS: u64 = 3;

/// A handset's transmitted samples: `iq[k]` is the sample at machine tick `t0 + k · step` on carrier `arfcn`, in
/// format `fmt`.
#[derive(Copy, Clone, Debug)]
pub struct Samples<'a> {
    /// The carrier.
    pub arfcn: u16,
    /// The first sample's machine tick.
    pub t0: u64,
    /// Machine ticks between two samples.
    pub step: u64,
    /// The samples.
    pub iq: &'a [Iq],
    /// Their format.
    pub fmt: IqFormat,
}

/// What the receiver made of one burst heard on the uplink.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Heard {
    /// Where it was heard (carrier, timeslot, frame).
    pub slot: Slot,
    /// What the schedule has there, as received; `None` for a slot that takes nothing.
    pub kind: Option<Kind>,
    /// Where bit 0's instant was found against its nominal place, τ (64 a bit period): the timing a BTS would measure.
    pub timing: i32,
    /// The receiver's fit, hundredths of a decibel.
    pub snr_cdb: i32,
    /// Handed on to [`Bts::uplink`].
    pub taken: bool,
}

impl Bts {
    /// The last burst heard on the uplink as samples, as the receiver found it (transient).
    #[must_use]
    pub const fn last_uplink(&self) -> Option<Heard> {
        self.last_up
    }

    /// The earliest and latest timing τ of the bursts heard as samples and taken (transient).
    #[must_use]
    pub const fn uplink_timing(&self) -> Option<(i32, i32)> {
        self.up_timing
    }

    /// Hears a handset's transmitted samples `s`: the slot and kind come from the network's timing and schedule, the
    /// bits from the reference receiver, and a burst taken goes on to [`Bts::uplink`]. Returns what the receiver made
    /// of it; `None` before the first frame, on another carrier, or for samples before the first uplink frame.
    pub fn hear_uplink<E: Engine + ?Sized>(&mut self, net: &mut E, fx: &mut Effects, s: &Samples<'_>) -> Option<Heard> {
        let Samples {
            arfcn,
            t0,
            step,
            iq,
            fmt,
        } = *s;
        inc(&mut self.stats.ul_bursts);
        if !self.started || arfcn != self.layout.arfcn || iq.is_empty() {
            inc(&mut self.stats.ul_lost);
            return None;
        }
        let tpf = self.layout.ticks_per_frame.max(8);
        let slot_ticks = tpf / 8;
        let mid = t0.saturating_add(step.saturating_mul(iq.len() as u64 / 2));
        let Some(t_ul) = mid.checked_sub(UPLINK_DELAY_SLOTS * slot_ticks) else {
            inc(&mut self.stats.ul_lost);
            return None;
        };
        let k = t_ul / tpf;
        let tn = ((t_ul - k * tpf) / slot_ticks).min(7) as u8;
        let slot_start = k * tpf + (UPLINK_DELAY_SLOTS + u64::from(tn)) * slot_ticks;
        let frame = net.clock(k.wrapping_mul(tpf)).frame;
        let slot = Slot {
            arfcn,
            tn,
            frame,
            link: Link::Uplink,
        };
        // the first sample's place against bit 0's nominal instant, τ
        let start = (i128::from(t0) - i128::from(slot_start)) * i128::from(TAU_PER_FRAME) / i128::from(tpf);
        let start = i32::try_from(start).unwrap_or(i32::MIN);
        let kinds: &[Kind] = match schedule::up(self.layout.combination(tn), tn, frame) {
            Up::Rach => &[
                Kind::Access { sync: AccessSync::Ts0 },
                Kind::Access { sync: AccessSync::Ts1 },
                Kind::Access { sync: AccessSync::Ts2 },
            ],
            Up::Block { .. } | Up::Traffic { .. } => &[Kind::Normal { tsc: self.layout.tsc() }],
            Up::Ptcch | Up::Idle => &[],
        };
        let mut best: Option<(Kind, demod::Received)> = None;
        for &kind in kinds {
            if let Some(rx) = demod::receive(iq, &fmt, start, kind, SEARCH)
                && best.as_ref().is_none_or(|b| rx.snr_cdb > b.1.snr_cdb)
            {
                best = Some((kind, rx));
            }
        }
        let heard = match best {
            Some((kind, rx)) => {
                let taken = rx.snr_cdb >= MIN_SNR_CDB;
                Heard {
                    slot,
                    kind: Some(kind),
                    timing: rx.timing,
                    snr_cdb: rx.snr_cdb,
                    taken,
                }
            }
            None => Heard {
                slot,
                kind: None,
                timing: 0,
                snr_cdb: 0,
                taken: false,
            },
        };
        self.last_up = Some(heard);
        match (heard.taken, best) {
            (true, Some((kind, rx))) => {
                self.up_timing = Some(match self.up_timing {
                    Some((lo, hi)) => (lo.min(rx.timing), hi.max(rx.timing)),
                    None => (rx.timing, rx.timing),
                });
                // `uplink` counts the burst again; count it once
                self.stats.ul_bursts = self.stats.ul_bursts.wrapping_sub(1);
                let b = AirBurst {
                    timing: rx.timing,
                    ..AirBurst::new(slot, kind, rx.bits)
                };
                self.uplink(net, fx, &b);
            }
            _ => inc(&mut self.stats.ul_lost),
        }
        Some(heard)
    }
}
