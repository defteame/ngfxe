// SPDX-License-Identifier: MPL-2.0

//! The uplink heard as samples (`ngfxe_bts::uplink`). A handset that is its own modulator (here the network's GMSK
//! modulator at 4 samples a symbol and 8-bit components, as LLE mode's DSP writes them) is heard by the BTS's receiver:
//! an access burst at its nominal instant (timing 0) and three symbols late (the timing measured), and an SDCCH/8
//! block's four bursts (kept in the front end's log). Another carrier, an idle timeslot and noise are refused.

#[path = "support/air.rs"]
mod air;

use ngfxe_bts::schedule::{self, Combination, Up};
use ngfxe_bts::uplink::{self, Samples};
use ngfxe_bts::{AirConfig, Bts};
use ngfxe_emu_core::Effects;
use ngfxe_gsm::coding::xcch;
use ngfxe_testkit::Rng;
use ngfxe_um::burst::AirBurst;
use ngfxe_um::iq::{Iq, IqFormat};
use ngfxe_um::modem::channel::Channel;
use ngfxe_um::{UmBlock, UmChan};

use air::{Toy, layout, up_access, up_normal};

/// The handset's samples as the six builds' DSP writes them: 4 a symbol, 8-bit components, envelope 89 LSB.
const FMT: IqFormat = IqFormat {
    osr: 4,
    bits: 8,
    ref_dbm: -60,
    ref_amp: 89,
};

/// Machine ticks a sample: a quarter bit at 26 MHz.
const STEP: u64 = 24;

/// Symbols of the handset's samples before bit 0's instant.
const LEAD: i64 = 6;

/// The front end over a toy engine, started at absolute frame `k0`.
fn front_end(k0: u64) -> (Bts, Toy) {
    let l = layout();
    let cfg = AirConfig {
        noise_floor: false,
        ..AirConfig::default()
    };
    let mut bts = Bts::new(&l, &cfg);
    let mut toy = Toy::new(l, 7);
    bts.advance(&mut toy, &mut Effects::default(), air::tick(&l, k0));
    (bts, toy)
}

/// `burst` as the handset sends it in uplink timeslot `tn` of absolute frame `k`, `late` machine ticks after its
/// nominal instant: its samples (the ideal channel) and the first one's tick.
fn transmit(burst: &AirBurst, k: u64, tn: u64, late: u64) -> (u64, Vec<Iq>) {
    let slot_start = k * 120_000 + (uplink::UPLINK_DELAY_SLOTS + tn) * 15_000;
    let t0 = slot_start + late - (LEAD as u64) * 4 * STEP;
    let sent = AirBurst {
        power_cdbm: -6_000,
        ..*burst
    };
    let n = (burst.kind.len() + 2 * LEAD as usize) * 4;
    let mut iq = vec![Iq::default(); n];
    let _ = Channel::new(0).receive(&sent, &FMT, -(LEAD as i32) * 64, &mut iq);
    (t0, iq)
}

fn hear(bts: &mut Bts, toy: &mut Toy, arfcn: u16, t0: u64, iq: &[Iq]) -> Option<uplink::Heard> {
    let s = Samples {
        arfcn,
        t0,
        step: STEP,
        iq,
        fmt: FMT,
    };
    bts.hear_uplink(toy, &mut Effects::default(), &s)
}

/// An access burst at its nominal instant reaches the RACH with its frame and timing 0; three symbols late, with
/// timing 192 τ (within a sample, 16 τ).
#[test]
fn an_access_burst_is_heard_at_its_timing() {
    let k = 51 * 7 + 20;
    let (mut bts, mut toy) = front_end(k);
    let fn_ = (k % u64::from(ngfxe_gsm::tdma::HYPERFRAME)) as u32;
    let (t0, iq) = transmit(&up_access(62, fn_, 0x25, 13), k, 0, 0);
    let h = hear(&mut bts, &mut toy, 62, t0, &iq).unwrap();
    assert!(h.taken, "{h:?}");
    assert_eq!((h.slot.tn, h.slot.frame, h.timing), (0, fn_, 0));
    assert!(h.snr_cdb >= uplink::MIN_SNR_CDB, "{h:?}");
    assert_eq!(toy.rachs(), [(62, fn_, 0x25)]);
    let (t0, iq) = transmit(&up_access(62, fn_ + 1, 0x26, 13), k + 1, 0, 3 * 96);
    let h = hear(&mut bts, &mut toy, 62, t0, &iq).unwrap();
    assert!(h.taken && (h.timing - 192).abs() <= 16, "{h:?}");
    assert_eq!(toy.rachs()[1], (62, fn_ + 1, 0x26));
    assert_eq!(bts.last_uplink(), Some(h));
    assert_eq!(
        bts.uplink_timing(),
        Some((0, h.timing)),
        "the timing range of the bursts taken"
    );
}

/// An SDCCH/8 block's four bursts, each in its uplink frame on TN 1, reach the engine as the block the handset coded.
#[test]
fn an_sdcch_block_is_heard_burst_by_burst() {
    let l = layout();
    let k0: u64 = 51 * 11;
    let (mut bts, mut toy) = front_end(k0);
    let block: [u8; 23] = core::array::from_fn(|i| (i as u8).wrapping_mul(11) ^ 0x3C);
    let e = xcch::encode(&block);
    let mut sent = 0;
    let mut first_block = None;
    for k in k0..k0 + 51 {
        bts.advance(&mut toy, &mut Effects::default(), air::tick(&l, k));
        let fn_ = (k % u64::from(ngfxe_gsm::tdma::HYPERFRAME)) as u32;
        if let Up::Block { chan, sub, pos, first } = schedule::up(Combination::Vii, 1, fn_)
            && chan == UmChan::Sdcch
            && sub == 2
        {
            if pos == 0 && first_block.is_none() {
                first_block = Some(first);
            }
            if first_block != Some(first) {
                continue;
            }
            let (t0, iq) = transmit(&up_normal(62, 1, fn_, &e[usize::from(pos)], 5), k, 1, 0);
            let h = hear(&mut bts, &mut toy, 62, t0, &iq).unwrap();
            assert!(h.taken && h.timing == 0, "{h:?}");
            sent += 1;
        }
    }
    assert_eq!(sent, 4);
    let ups = toy.ups();
    assert_eq!(ups.len(), 1);
    let want = UmBlock {
        arfcn: 62,
        tn: 1,
        chan: UmChan::Sdcch,
        sub: 2,
        frame: first_block.unwrap(),
    };
    assert_eq!(ups[0], (want, block));
    assert_eq!(
        bts.uplink_log(),
        &[(want, block)],
        "the front end keeps what it handed on"
    );
}

/// Radio blocks one after another reach the engine whole on every timeslot packet data may have. From timeslot 4 on a
/// burst ends when the network's next frame has begun, so a block's last one is heard in the frame after the block's.
#[test]
fn a_packet_block_is_heard_whole_on_the_later_timeslots() {
    for tn in 3..8u8 {
        let l = ngfxe_bts::Layout {
            pdch_tn: Some(tn),
            ..layout()
        };
        let cfg = AirConfig {
            noise_floor: false,
            ..AirConfig::default()
        };
        let k0: u64 = 52 * 9;
        let (mut bts, mut toy) = (Bts::new(&l, &cfg), Toy::new(l, 7));
        bts.advance(&mut toy, &mut Effects::default(), air::tick(&l, k0));
        let mut want = Vec::new();
        // a 52-multiframe: twelve blocks
        for k in k0..k0 + 52 {
            let fn_ = (k % u64::from(ngfxe_gsm::tdma::HYPERFRAME)) as u32;
            let Up::Block { chan, sub, pos, first } = schedule::up(Combination::Xiii, tn, fn_) else {
                continue;
            };
            let block: [u8; 23] = core::array::from_fn(|i| (i as u8).wrapping_mul(11) ^ sub);
            if pos == 0 {
                want.push((
                    UmBlock {
                        arfcn: 62,
                        tn,
                        chan,
                        sub,
                        frame: first,
                    },
                    block,
                ));
            }
            let e = xcch::encode(&block);
            let (t0, iq) = transmit(&up_normal(62, tn, fn_, &e[usize::from(pos)], 5), k, u64::from(tn), 0);
            // the network's frames go on until the burst's last sample
            bts.advance(&mut toy, &mut Effects::default(), t0 + STEP * iq.len() as u64);
            let h = hear(&mut bts, &mut toy, 62, t0, &iq).unwrap();
            assert!(h.taken && (h.slot.tn, h.slot.frame) == (tn, fn_), "{h:?}");
        }
        assert_eq!(want.len(), 12);
        assert_eq!(toy.ups(), want, "timeslot {tn}");
        assert_eq!((bts.stats().ul_blocks, bts.stats().ul_bad), (12, 0), "timeslot {tn}");
    }
}

/// Another carrier, a timeslot with no channel, and noise on the RACH are refused (counted as lost).
#[test]
fn what_the_receiver_refuses() {
    let k = 51 * 3 + 5;
    let (mut bts, mut toy) = front_end(k);
    let fn_ = (k % u64::from(ngfxe_gsm::tdma::HYPERFRAME)) as u32;
    let (t0, iq) = transmit(&up_access(62, fn_, 1, 13), k, 0, 0);
    assert!(hear(&mut bts, &mut toy, 63, t0, &iq).is_none(), "another carrier");
    // TN 5: no combination
    let (t0, iq) = transmit(&up_access(62, fn_, 1, 13), k, 5, 0);
    let h = hear(&mut bts, &mut toy, 62, t0, &iq).unwrap();
    assert_eq!((h.slot.tn, h.kind, h.taken), (5, None, false));
    // noise where an access burst belongs
    let mut rng = Rng::salted(3, 9);
    let noise: Vec<Iq> = (0..400)
        .map(|_| Iq {
            i: i16::from(rng.u8() as i8),
            q: i16::from(rng.u8() as i8),
        })
        .collect();
    let t0 = k * 120_000 + 3 * 15_000 - 6 * 96;
    let h = hear(&mut bts, &mut toy, 62, t0, &noise).unwrap();
    assert!(!h.taken, "{h:?}");
    assert!(toy.rachs().is_empty());
    assert_eq!(bts.stats().ul_lost, 3);
}
