// SPDX-License-Identifier: MPL-2.0

//! Shared by the burst front end's tests: a toy engine that answers every block with seeded random octets and logs
//! every call, and a test handset (the reference receiver of `ngfxe_um::modem::demod` behind a receive window, the
//! coders of `ngfxe_gsm::coding` for its uplink bursts). Seeds come from the test kit (`Rng::salted`;
//! `NGFXE_TEST_SEED` replays a run).

#![allow(dead_code)]

use ngfxe_bts::{Bts, Engine, Layout};
use ngfxe_emu_core::Effects;
use ngfxe_gsm::burst::{self as layout, AccessSync};
use ngfxe_gsm::coding::interleave::BURST;
use ngfxe_gsm::coding::{Soft, rach};
use ngfxe_gsm::tdma;
use ngfxe_testkit::Rng;
use ngfxe_um::burst::{AirBurst, Kind, Link, Slot};
use ngfxe_um::iq::{Iq, IqFormat};
use ngfxe_um::modem::channel::Channel;
use ngfxe_um::modem::demod;
use ngfxe_um::{AirClock, AirL2, L2Block, NOISE_DBM, UmBlock, UmChan};

/// The default cell's layout (`VnetCell::default()`: ARFCN 62, BSIC 13, −62 dBm, SDCCH/8 on TS1, TCH/F on TS2), with
/// a PDCH on TS3.
pub(crate) fn layout() -> Layout {
    Layout {
        arfcn: 62,
        bsic: 13,
        sdcch_tn: 1,
        tch_tn: 2,
        pdch_tn: Some(3),
        pdch_more: 0,
        rxlev_dbm: -62,
        ticks_per_frame: 120_000,
    }
}

/// One call across the radio boundary, as the toy logged it.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum Call {
    /// `clock(now)`.
    Clock(u64),
    /// `dl(block)` and what it answered.
    Dl(UmBlock, Option<L2Block>),
    /// `ul(block, l2)`.
    Ul(UmBlock, L2Block),
    /// `rach(arfcn, frame, ra)`.
    Rach(u16, u32, u8),
}

/// A toy engine: every block it is asked for is seeded random octets (none for the channels in `quiet`), a FACCH
/// block every `steal`-th traffic block (0: never), its TCH/F up while `tch`; it logs every call.
#[derive(Clone)]
pub(crate) struct Toy {
    pub(crate) layout: Layout,
    pub(crate) rng: Rng,
    pub(crate) tch: bool,
    pub(crate) steal: u32,
    pub(crate) quiet: Vec<UmChan>,
    pub(crate) log: Vec<Call>,
    traffic: u32,
}

impl Toy {
    pub(crate) fn new(layout: Layout, seed: u64) -> Toy {
        Toy {
            layout,
            rng: Rng::seeded(seed),
            tch: false,
            steal: 0,
            quiet: Vec::new(),
            log: Vec::new(),
            traffic: 0,
        }
    }

    /// The block the toy sent for `b`, if any.
    pub(crate) fn sent(&self, b: &UmBlock) -> Option<L2Block> {
        self.log.iter().rev().find_map(|c| match c {
            Call::Dl(blk, l2) if blk == b => *l2,
            _ => None,
        })
    }

    /// The blocks handed up, in order.
    pub(crate) fn ups(&self) -> Vec<(UmBlock, L2Block)> {
        self.log
            .iter()
            .filter_map(|c| match *c {
                Call::Ul(b, l2) => Some((b, l2)),
                _ => None,
            })
            .collect()
    }

    /// The access bursts handed up, in order.
    pub(crate) fn rachs(&self) -> Vec<(u16, u32, u8)> {
        self.log
            .iter()
            .filter_map(|c| match *c {
                Call::Rach(a, f, ra) => Some((a, f, ra)),
                _ => None,
            })
            .collect()
    }

    /// The downlink calls, in order: each block asked for and whether one came.
    pub(crate) fn dls(&self) -> Vec<(UmBlock, bool)> {
        self.log
            .iter()
            .filter_map(|c| match *c {
                Call::Dl(b, l2) => Some((b, l2.is_some())),
                _ => None,
            })
            .collect()
    }
}

impl AirL2 for Toy {
    fn rxlev(&self, arfcn: u16) -> i32 {
        if arfcn == self.layout.arfcn {
            self.layout.rxlev_dbm
        } else {
            NOISE_DBM
        }
    }

    fn sync(&self, arfcn: u16) -> Option<u8> {
        (arfcn == self.layout.arfcn).then_some(self.layout.bsic)
    }

    fn clock(&mut self, now: u64) -> AirClock {
        self.log.push(Call::Clock(now));
        let k = now / self.layout.ticks_per_frame;
        AirClock {
            frame: (k % u64::from(tdma::HYPERFRAME)) as u32,
            start: k * self.layout.ticks_per_frame,
        }
    }

    fn dl(&mut self, _: &mut Effects, b: &UmBlock, l2: &mut L2Block) -> bool {
        let answer = if self.quiet.contains(&b.chan) {
            false
        } else if b.chan == UmChan::Facch {
            self.traffic += 1;
            self.steal != 0 && self.traffic.is_multiple_of(self.steal)
        } else {
            true
        };
        if answer {
            for o in l2.iter_mut() {
                *o = self.rng.u8();
            }
        }
        self.log.push(Call::Dl(*b, answer.then_some(*l2)));
        answer
    }

    fn ul(&mut self, _: &mut Effects, b: &UmBlock, l2: &L2Block) {
        self.log.push(Call::Ul(*b, *l2));
    }

    fn rach(&mut self, _: &mut Effects, arfcn: u16, frame: u32, ra: u8) {
        self.log.push(Call::Rach(arfcn, frame, ra));
    }
}

impl Engine for Toy {
    fn layout(&self) -> Layout {
        self.layout
    }

    fn tch_active(&self) -> bool {
        self.tch
    }
}

/// The machine tick at which absolute frame `k` begins.
pub(crate) fn tick(l: &Layout, k: u64) -> u64 {
    k * l.ticks_per_frame
}

/// The handset's receive format: 16-bit samples at `osr`, a −60 dBm signal 8,000 LSB in amplitude (the cell's
/// −61.5 dBm is then about 6,700).
pub(crate) fn format(osr: u8) -> IqFormat {
    IqFormat {
        osr,
        bits: 16,
        ref_dbm: -60,
        ref_amp: 8000,
    }
}

/// The symbols of margin either side of a burst in a receive window.
pub(crate) const LEAD: usize = 4;

/// A receive window around a burst at `osr` samples a symbol: its start (τ) and length in samples.
pub(crate) fn window(osr: u8) -> (i32, usize) {
    let start = -(LEAD as i32) * 64 + if osr == 1 { 32 } else { 0 };
    (start, (148 + 2 * LEAD) * usize::from(osr))
}

/// What the handset's receiver made of a window: the samples, the burst's bits as the network modulated them (with
/// the channel's errors), and the reference receiver's decisions (`None` for an FCCH or no burst).
pub(crate) struct Heard {
    pub(crate) iq: Vec<Iq>,
    pub(crate) start: i32,
    pub(crate) sent: Option<[u8; 148]>,
    pub(crate) bits: Option<[u8; 148]>,
}

/// Listens on `arfcn`, timeslot `tn`, in the frame on the air, expecting a burst of `kind`.
pub(crate) fn listen(bts: &mut Bts, arfcn: u16, tn: u8, kind: Kind, fmt: &IqFormat) -> Heard {
    let (start, n) = window(fmt.osr);
    let mut iq = vec![Iq::default(); n];
    let sent = bts.receive(arfcn, tn, fmt, start, &mut iq);
    let bits = if kind == Kind::FrequencyCorrection {
        None
    } else {
        demod::receive(&iq, fmt, start, kind, 2).map(|r| r.bits)
    };
    Heard { iq, start, sent, bits }
}

/// A normal burst's 116 coded bits from its 148 as soft values (the hard decisions, certain).
pub(crate) fn coded(bits: &[u8; 148]) -> [Soft; BURST] {
    let mut s = [Soft::from_bit(0); 148];
    for (s, &b) in s.iter_mut().zip(bits) {
        *s = Soft::from_bit(b);
    }
    layout::normal_rx(&s)
}

/// The handset's uplink normal burst of coded bits `e` with training sequence `tsc` in `(arfcn, tn, frame)`.
pub(crate) fn up_normal(arfcn: u16, tn: u8, frame: u32, e: &[u8; BURST], tsc: u8) -> AirBurst {
    let slot = Slot {
        arfcn,
        tn,
        frame,
        link: Link::Uplink,
    };
    AirBurst::normal(slot, e, tsc)
}

/// The handset's 8-bit access burst for a cell of BSIC `bsic` in `(arfcn, 0, frame)`.
pub(crate) fn up_access(arfcn: u16, frame: u32, ra: u8, bsic: u8) -> AirBurst {
    let slot = Slot {
        arfcn,
        tn: 0,
        frame,
        link: Link::Uplink,
    };
    AirBurst::access(slot, &rach::encode(ra, bsic), AccessSync::Ts0)
}

/// The handset's 11-bit access burst of value `value` with synch. sequence `sync`.
pub(crate) fn up_access_ext(arfcn: u16, frame: u32, value: u16, bsic: u8, sync: AccessSync) -> AirBurst {
    let slot = Slot {
        arfcn,
        tn: 0,
        frame,
        link: Link::Uplink,
    };
    AirBurst::access(slot, &rach::encode_ext(&rach::ext_block(value), bsic), sync)
}

/// The handset's burst through the air: modulated (45.004), through a channel at the cell's Eb/N0 over the noise floor
/// (48.5 dB) and demodulated by the reference receiver at 2 samples a symbol, so the network gets the receiver's
/// decisions. The machine's uplink carries the bits before the modulator; this checks that uplink bursts survive a
/// modem too.
pub(crate) fn over_the_air(burst: &AirBurst, seed: u64) -> AirBurst {
    let fmt = format(2);
    let mut ch = Channel::new(seed);
    ch.ebn0_cdb = Some(4_850);
    let sent = AirBurst {
        power_cdbm: -6_150,
        ..*burst
    };
    let start = -(LEAD as i32) * 64;
    let mut iq = vec![Iq::default(); (burst.kind.len() + 2 * LEAD) * usize::from(fmt.osr)];
    let modulated = ch.receive(&sent, &fmt, start, &mut iq);
    let rx = demod::receive(&iq, &fmt, start, burst.kind, 2).expect("the reference receiver takes the burst");
    let n = burst.kind.len();
    assert_eq!(&rx.bits[..n], &modulated[..n], "the uplink burst decided whole");
    AirBurst {
        bits: rx.bits,
        ..*burst
    }
}

/// FNV-1a over the samples' bytes, little-endian.
pub(crate) fn digest(iq: &[Iq]) -> u64 {
    use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64};
    iq.iter().fold(FNV1A64_OFFSET, |h, s| {
        fnv1a64(fnv1a64(h, &s.i.to_le_bytes()), &s.q.to_le_bytes())
    })
}
