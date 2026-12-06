// SPDX-License-Identifier: MPL-2.0

//! The downlink heard continuously (`ngfxe_bts::hear`). A receiver on the cell's carrier hears each timeslot's burst in
//! place: the FCCH as its tone, the SCH and a BCCH block decoding to what the network sent. A window heard in blocks
//! equals the window heard whole; the level reads back; another carrier, and ticks outside the frame on the air, are
//! the noise floor; the injected errors match the configured rate; hearing draws nothing from the channel's generator.

#[path = "support/air.rs"]
mod air;

use ngfxe_bts::hear::{TAU_PER_FRAME, TAU_PER_SLOT};
use ngfxe_bts::{AirConfig, Bts, Layout};
use ngfxe_emu_core::Effects;
use ngfxe_gsm::burst as layout;
use ngfxe_gsm::coding::{Soft, sch, xcch};
use ngfxe_gsm::tdma;
use ngfxe_um::burst::{BITS, Kind};
use ngfxe_um::iq::{Iq, IqFormat};
use ngfxe_um::level;
use ngfxe_um::modem::demod;
use ngfxe_um::{UmBlock, UmChan};

use air::Toy;

/// The MFI's sample period in machine ticks: 2 samples a symbol, a symbol 96 ticks of 26 MHz.
const STEP: u64 = 48;

/// A front end over the toy, advanced to absolute frame `k`.
fn at_frame(l: &Layout, cfg: &AirConfig, k: u64) -> (Toy, Bts) {
    let mut toy = Toy::new(*l, 7);
    let mut bts = Bts::new(l, cfg);
    let mut fx = Effects::default();
    bts.advance(&mut toy, &mut fx, air::tick(l, k));
    (toy, bts)
}

/// The machine tick `tau` τ into frame `k`.
fn tick_at(l: &Layout, k: u64, tau: u64) -> u64 {
    air::tick(l, k) + tau * l.ticks_per_frame / TAU_PER_FRAME
}

/// A timeslot's window heard from its start: 155 symbols at 2 samples a symbol, inside the timeslot's 156.25.
fn slot_window(bts: &Bts, l: &Layout, fmt: &IqFormat, k: u64, tn: u64) -> Vec<Iq> {
    let mut iq = vec![Iq::default(); 310];
    let h = bts.hear(l.arfcn, fmt, tick_at(l, k, tn * TAU_PER_SLOT), STEP, &mut iq);
    assert_eq!(h.burst, 310, "{h:?}");
    iq
}

#[test]
fn a_window_heard_block_by_block_is_the_window_heard_whole() {
    let l = air::layout();
    let fmt = air::format(2);
    let (_, bts) = at_frame(&l, &AirConfig::default(), 3 * 51 + 2);
    // a window across every timeslot boundary of the frame, from a tick that is no whole τ
    let t0 = air::tick(&l, 3 * 51 + 2) + 1;
    let n = (l.ticks_per_frame - 1) / STEP;
    let mut whole = vec![Iq::default(); n as usize];
    let h = bts.hear(l.arfcn, &fmt, t0, STEP, &mut whole);
    assert_eq!((h.burst as u64, h.quiet, h.outside), (n, 0, 0));
    let mut blocks = vec![Iq::default(); n as usize];
    for (b, chunk) in blocks.chunks_mut(16).enumerate() {
        bts.hear(l.arfcn, &fmt, t0 + b as u64 * 16 * STEP, STEP, chunk);
    }
    assert_eq!(whole, blocks);
    // and heard again, the same
    let mut again = vec![Iq::default(); n as usize];
    bts.hear(l.arfcn, &fmt, t0, STEP, &mut again);
    assert_eq!(whole, again);
}

#[test]
fn the_fcch_is_heard_on_ts0_as_its_tone_and_the_sch_decodes() {
    let l = air::layout();
    let fmt = air::format(2);
    // FN mod 51 = 10: an FCCH on TS0; 11: the SCH (45.002 clause 7 table 3)
    let k = 7 * 51 + 10;
    let (_, bts) = at_frame(&l, &AirConfig::default(), k);
    assert_eq!(bts.burst(0).kind, Kind::FrequencyCorrection);
    let iq = slot_window(&bts, &l, &fmt, k, 0);
    let hz = demod::tone_hz(&iq, &fmt, 0, 0);
    assert!((hz - 67_708).abs() <= 10, "the FCCH's tone: {hz} Hz");
    // the next frame: the SCH, decoded to the cell's BSIC and the frame's number
    let (_, bts) = at_frame(&l, &AirConfig::default(), k + 1);
    assert_eq!(bts.burst(0).kind, Kind::Synchronization);
    let iq = slot_window(&bts, &l, &fmt, k + 1, 0);
    let rx = demod::receive(&iq, &fmt, 0, Kind::Synchronization, 2).expect("the SCH's training fits");
    assert_eq!(rx.bits[..BITS], bts.burst(0).bits[..BITS], "every bit decided");
    let mut s = [Soft::from_bit(0); BITS];
    for (s, &b) in s.iter_mut().zip(&rx.bits) {
        *s = Soft::from_bit(b);
    }
    let info = sch::decode(&layout::synchronization_rx(&s))
        .good()
        .expect("the SCH's parity");
    assert_eq!(info.bsic, l.bsic);
    assert_eq!(info, sch::SchInfo::at(l.bsic, (k + 1) as u32).unwrap());
}

#[test]
fn a_bcch_block_heard_over_its_four_frames_is_the_networks() {
    let l = air::layout();
    let fmt = air::format(2);
    let cfg = AirConfig::default();
    let mut toy = Toy::new(l, 7);
    let mut bts = Bts::new(&l, &cfg);
    let mut fx = Effects::default();
    // the BCCH's block in frames 2..5 of a 51-multiframe (combination IV)
    let first = 11 * 51 + 2;
    let mut e = [[Soft::from_bit(0); 116]; 4];
    for (b, k) in (first..first + 4).enumerate() {
        bts.advance(&mut toy, &mut fx, air::tick(&l, k));
        let iq = slot_window(&bts, &l, &fmt, k, 0);
        let rx = demod::receive(&iq, &fmt, 0, Kind::Normal { tsc: l.tsc() }, 2).expect("a BCCH burst");
        e[b] = air::coded(&rx.bits);
    }
    let got = xcch::decode(&e).good().expect("the block's fire code");
    let want = toy
        .sent(&UmBlock {
            arfcn: l.arfcn,
            tn: 0,
            chan: UmChan::Bcch,
            sub: 0,
            frame: tdma::fn_add(0, first as i64),
        })
        .expect("the toy sent the block");
    assert_eq!(got, want);
}

#[test]
fn the_level_reads_back_and_another_carrier_is_the_floor() {
    let l = air::layout();
    let fmt = IqFormat {
        osr: 2,
        bits: 16,
        ref_dbm: -62,
        ref_amp: 8000,
    };
    let (_, bts) = at_frame(&l, &AirConfig::default(), 5 * 51 + 30);
    // a whole frame: C0 is at one power in every timeslot
    let n = (l.ticks_per_frame / STEP) as usize;
    let mut iq = vec![Iq::default(); n];
    bts.hear(l.arfcn, &fmt, air::tick(&l, 5 * 51 + 30), STEP, &mut iq);
    let got = level::window_cdbm(&fmt, &iq).unwrap();
    assert_eq!(level::rxlev(got), level::rxlev(100 * l.rxlev_dbm), "{got} cdBm");
    assert!((got - level::centre_cdbm(l.rxlev_dbm)).abs() <= 10, "{got} cdBm");
    // another carrier: the floor, NOISE_DBM + 10·log10(2) unfiltered at 2 samples a symbol
    let quiet_fmt = IqFormat { ref_dbm: -100, ..fmt };
    let h = bts.hear(l.arfcn + 1, &quiet_fmt, air::tick(&l, 5 * 51 + 30), STEP, &mut iq);
    assert_eq!((h.burst, h.quiet as usize), (0, n));
    let floor = level::window_cdbm(&quiet_fmt, &iq).unwrap();
    assert!(
        (floor - (100 * ngfxe_um::NOISE_DBM + 301)).abs() <= 15,
        "the floor: {floor} cdBm"
    );
}

#[test]
fn ticks_outside_the_frame_on_the_air_are_the_floor_counted() {
    let l = air::layout();
    let fmt = air::format(2);
    let (_, bts) = at_frame(&l, &AirConfig::default(), 100);
    let mut iq = vec![Iq::default(); 64];
    // straddling the frame's start: the samples before it are outside
    let t0 = air::tick(&l, 100) - 32 * STEP;
    let h = bts.hear(l.arfcn, &fmt, t0, STEP, &mut iq);
    assert_eq!((h.outside, h.burst, h.quiet), (32, 32, 0));
    // before any frame: quiet
    let fresh = Bts::new(&l, &AirConfig::default());
    let h = fresh.hear(l.arfcn, &fmt, 0, STEP, &mut iq);
    assert_eq!((h.quiet, h.burst, h.outside), (64, 0, 0));
}

#[test]
fn the_injected_errors_are_the_configured_rate_and_hearing_draws_nothing() {
    let l = air::layout();
    let fmt = air::format(2);
    let cfg = AirConfig {
        ber_ppm: 11_500,
        seed: 42,
        ..AirConfig::default()
    };
    let mut toy = Toy::new(l, 7);
    let mut bts = Bts::new(&l, &cfg);
    let mut twin = bts.clone();
    let mut fx = Effects::default();
    let (mut errors, mut bits) = (0u64, 0u64);
    for k in 51..51 + 400 {
        bts.advance(&mut toy.clone(), &mut fx, air::tick(&l, k));
        twin.advance(&mut toy, &mut fx, air::tick(&l, k));
        // every normal burst of the frame (TS0's blocks and dummies, the other timeslots' dummies)
        for tn in 0..8u64 {
            let b = *bts.burst(tn as u8);
            if !matches!(b.kind, Kind::Normal { .. } | Kind::Dummy) {
                continue;
            }
            let iq = slot_window(&bts, &l, &fmt, k, tn);
            let rx = demod::receive(&iq, &fmt, 0, b.kind, 2).expect("a normal burst");
            for &(a, e) in b.kind.coded() {
                for i in a..e {
                    bits += 1;
                    errors += u64::from(rx.bits[i] != b.bits[i]);
                }
            }
        }
    }
    let ppm = errors * 1_000_000 / bits.max(1);
    // RXQUAL 3's test point: five standard deviations of a binomial count either side; the rate's standard deviation in
    // ppm is √(p(1 − p)/n) · 10⁶ = √(11,500 · 988,500 / n)
    let sd = (11_500u64 * 988_500 / bits.max(1)).isqrt();
    assert!(
        ppm.abs_diff(11_500) <= 5 * sd,
        "{ppm} ppm over {bits} coded bits (sd {sd} ppm)"
    );
    // hearing drew nothing from the channel: the twin that never heard receives what the hearer receives
    let (start, n) = air::window(2);
    let (mut a, mut b) = (vec![Iq::default(); n], vec![Iq::default(); n]);
    bts.receive(l.arfcn, 0, &fmt, start, &mut a);
    twin.receive(l.arfcn, 0, &fmt, start, &mut b);
    assert_eq!(a, b);
    assert_eq!(bts, twin);
}
