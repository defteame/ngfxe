// SPDX-License-Identifier: MPL-2.0

//! The seeded noisy channel at the network's end: raw bit errors injected on the downlink at the middle of an RXQUAL
//! class's test range (45.008 §8.2.4), through the modem and the reference receiver, and the xCCH blocks decoded.
//! **Each band edge is derived, not fitted**: the raw bit-error rate within five binomial standard deviations of the
//! injected one (so in its class); the bad blocks under a union bound over the code's weight spectrum at RXQUAL 2 and
//! 3, and above the sphere-packing bound at RXQUAL 7; no wrong block past the fire code. The engine sends uniformly
//! random blocks, as the sphere-packing bound assumes. Two runs with one seed match.

#[path = "support/air.rs"]
mod air;

use std::collections::BTreeMap;

use ngfxe_bts::schedule::{self, Combination, Down};
use ngfxe_bts::{AirConfig, Bts};
use ngfxe_emu_core::Effects;
use ngfxe_gsm::coding::interleave::BURST;
use ngfxe_gsm::coding::{Soft, xcch};
use ngfxe_testkit::Rng;
use ngfxe_um::UmBlock;
use ngfxe_um::burst::Kind;
use ngfxe_um::modem::channel::rxqual;

use air::Toy;

/// One point of the run and its bands.
struct Point {
    /// Injected raw bit errors, ppm.
    ppm: u32,
    /// The RXQUAL class the measured rate must fall in.
    class: u8,
    /// The raw bit-error rate's band, ppm, inclusive.
    raw: (u64, u64),
    /// The bad blocks' band of [`BLOCKS`], inclusive.
    bad: (u32, u32),
}

/// Blocks a point.
const BLOCKS: u32 = 200;

const POINTS: [Point; 5] = [
    Point {
        ppm: 0,
        class: 0,
        raw: (0, 0),
        bad: (0, 0),
    },
    Point {
        ppm: 5_750,
        class: 2,
        raw: (4_508, 6_992),
        bad: (0, 3),
    },
    Point {
        ppm: 11_500,
        class: 3,
        raw: (9_750, 13_250),
        bad: (0, 6),
    },
    Point {
        ppm: 46_000,
        class: 5,
        raw: (42_561, 49_439),
        bad: (0, BLOCKS),
    },
    Point {
        ppm: 175_000,
        class: 7,
        raw: (168_763, 181_237),
        bad: (167, BLOCKS),
    },
];

/// What a point's run measured.
#[derive(Debug, PartialEq, Eq)]
struct Measured {
    /// Coded bits the receiver decided wrong, of `bits`.
    errors: u64,
    bits: u64,
    /// Blocks decoded wrong or failing the fire code.
    bad: u32,
    /// Blocks decoded wrong that passed the fire code.
    undetected: u32,
    /// FNV-1a of every sample heard.
    digest: u64,
}

/// [`BLOCKS`] BCCH and CCCH blocks of TS0 through a channel injecting `ppm`.
fn run(ppm: u32, seed: u64) -> Measured {
    let l = air::layout();
    let mut toy = Toy::new(l, seed ^ 0xA5A5);
    let cfg = AirConfig {
        ber_ppm: ppm,
        seed,
        ..AirConfig::default()
    };
    let mut bts = Bts::new(&l, &cfg);
    let mut fx = Effects::default();
    let fmt = air::format(2);
    let mut rx: BTreeMap<u32, [[Soft; BURST]; 4]> = BTreeMap::new();
    let mut m = Measured {
        errors: 0,
        bits: 0,
        bad: 0,
        undetected: 0,
        digest: 0,
    };
    let mut blocks = 0;
    let mut k = 51 * 26 * 11;
    while blocks < BLOCKS {
        bts.advance(&mut toy, &mut fx, air::tick(&l, k));
        k += 1;
        let fn_ = bts.frame().unwrap();
        let Down::Block { chan, sub, pos, first } = schedule::down(Combination::Iv, 0, fn_) else {
            continue;
        };
        if pos != 0 && !rx.contains_key(&first) {
            continue;
        }
        let (clean, kind) = (bts.burst(0).bits, bts.burst(0).kind);
        assert!(matches!(kind, Kind::Normal { .. }));
        let h = air::listen(&mut bts, l.arfcn, 0, kind, &fmt);
        m.digest ^= air::digest(&h.iq).rotate_left(u32::from(pos) * 16);
        let bits = h.bits.expect("the burst is received");
        for r in [3..61, 87..145] {
            m.errors += r.clone().filter(|&i| bits[i] != clean[i]).count() as u64;
            m.bits += r.len() as u64;
        }
        rx.entry(first).or_insert([[Soft::ERASED; BURST]; 4])[usize::from(pos)] = air::coded(&bits);
        if pos == 3 {
            let bursts = rx.remove(&first).unwrap();
            let block = UmBlock {
                arfcn: l.arfcn,
                tn: 0,
                chan,
                sub,
                frame: first,
            };
            let sent = toy.sent(&block).unwrap();
            let (data, _, check) = xcch::decode(&bursts).into_parts();
            if data != sent || check.is_err() {
                m.bad += 1;
            }
            if data != sent && check.is_ok() {
                m.undetected += 1;
            }
            blocks += 1;
        }
    }
    m
}

#[test]
fn the_noisy_channel_falls_in_its_bands() {
    let mut rng = Rng::salted(0xD53_0100, 100);
    for p in &POINTS {
        let m = run(p.ppm, rng.u64());
        assert_eq!(m.bits, u64::from(BLOCKS) * 464);
        let ppm = m.errors * 1_000_000 / m.bits;
        assert!(
            p.raw.0 * m.bits <= m.errors * 1_000_000 && m.errors * 1_000_000 <= p.raw.1 * m.bits,
            "{} ppm injected: a raw BER of {ppm} ppm is outside [{}, {}]",
            p.ppm,
            p.raw.0,
            p.raw.1
        );
        assert_eq!(rxqual(ppm as u32), p.class, "{} ppm injected: RXQUAL", p.ppm);
        assert!(
            (p.bad.0..=p.bad.1).contains(&m.bad),
            "{} ppm injected: {} bad blocks of {BLOCKS}, outside [{}, {}]",
            p.ppm,
            m.bad,
            p.bad.0,
            p.bad.1
        );
        assert_eq!(
            m.undetected, 0,
            "{} ppm injected: a wrong block passed the fire code",
            p.ppm
        );
    }
}

#[test]
fn the_noisy_channel_is_the_same_run_twice() {
    let a = run(46_000, 0x1234_5678);
    let b = run(46_000, 0x1234_5678);
    assert_eq!(a, b);
    let c = run(46_000, 0x1234_5679);
    assert_ne!(a.digest, c.digest, "another seed, other noise");
}
