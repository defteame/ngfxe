// SPDX-License-Identifier: MPL-2.0

//! 45.004 §2's modulator against its clause: the pulse table by numerical integration, the samples against §2.5's sum
//! term by term, hand-derived known answers (which a pulse of the wrong BT and a modulator without the differential
//! encoding fail), the envelope, the phase's continuity, the frequency correction burst's tone, and determinism.

#[path = "support/air.rs"]
mod air;
#[path = "support/reference.rs"]
mod reference;

use ngfxe_gsm::burst::AccessSync;
use ngfxe_testkit::Rng;
use ngfxe_um::burst::{AirBurst, Kind, Slot};
use ngfxe_um::fixed::{self, Cplx, QUARTER};
use ngfxe_um::modem::channel::{Channel, TwoPath};
use ngfxe_um::modem::demod;
use ngfxe_um::modem::gmsk::{self, GSM, PULSE_BT_0_3, Pulse};

const Q30: f64 = (1u64 << 30) as f64;

/// The reference pulse in Q30, rounded.
fn table(bt: f64) -> [u32; 193] {
    let q = reference::pulse(bt);
    core::array::from_fn(|k| (q[k] * Q30).round() as u32)
}

#[test]
fn the_pulse_table_is_the_clause_integrated() {
    let q = reference::pulse(0.3);
    let worst = (0..=192)
        .map(|k| (f64::from(PULSE_BT_0_3[k]) - q[k] * Q30).abs())
        .fold(0.0, f64::max);
    assert!(
        worst <= 4.0,
        "the table and the integration differ by {worst} LSB of Q30"
    );
    assert_eq!(PULSE_BT_0_3[0], 1 << 29, "Q(0) = ½: g is even");
    assert!(PULSE_BT_0_3.windows(2).all(|w| w[0] <= w[1]), "Q rises");
    assert!((1u32 << 30) - PULSE_BT_0_3[192] <= 1, "Q(3T) = 1 to within an LSB");
    // the check tells another BT's pulse apart
    let other = reference::pulse(0.5);
    assert!((0..=192).any(|k| (f64::from(PULSE_BT_0_3[k]) - other[k] * Q30).abs() > 1e5));
}

/// Samples of `bits` at osr 4 over [−8T, 156T) with amplitude 8000 and φ₀ = 0.
fn samples(pulse: &Pulse<'_>, bits: &[u8]) -> Vec<Cplx> {
    let mut out = vec![Cplx::default(); 164 * 4];
    gmsk::modulate(pulse, bits, 4, -512, 8000, 0, &mut out);
    out
}

/// Whether `lib` follows §2.5's sum for `bits` with the reference pulse: each sample times the first one's conjugate
/// against A²·e^(j(φ(t_n) − φ(t_0))), to 3 LSB of A².
fn follows_the_clause(lib: &[Cplx], bits: &[u8]) -> bool {
    let q = reference::pulse(0.3);
    let ph = reference::phases(bits, &q, -512, 16, lib.len());
    let a2 = 8000.0 * 8000.0;
    let (r0, i0) = (f64::from(lib[0].re), f64::from(lib[0].im));
    lib.iter().zip(&ph).all(|(x, p)| {
        let (xr, xi) = (f64::from(x.re), f64::from(x.im));
        // x · conj(x0)
        let (pr, pi) = (xr * r0 + xi * i0, xi * r0 - xr * i0);
        let (c, s) = reference::cos_sin(p - ph[0]);
        (pr - a2 * c).abs() <= 3.0 * 8000.0 * 2.0 && (pi - a2 * s).abs() <= 3.0 * 8000.0 * 2.0
    })
}

/// A normal burst of random coded bits.
fn random_bits(rng: &mut Rng) -> [u8; 148] {
    air::random_burst(rng, Kind::Normal { tsc: 2 }).bits
}

#[test]
fn the_samples_are_the_clauses_sum_term_by_term() {
    let mut rng = Rng::salted(0xD52_1001, 1);
    for _ in 0..6 {
        let bits = random_bits(&mut rng);
        assert!(follows_the_clause(&samples(&GSM, &bits), &bits));
    }
    // the other bursts' bit patterns too: all 0 (FCCH), the dummy burst, an access burst
    for bits in [[0u8; 148], ngfxe_gsm::burst::dummy()] {
        assert!(follows_the_clause(&samples(&GSM, &bits), &bits));
    }
    let ab = AirBurst::access(Slot::default(), &[1; 36], AccessSync::Ts2);
    assert!(follows_the_clause(&samples(&GSM, ab.modulating()), ab.modulating()));
}

/// A modulator under test: a pulse, bits, the first sample's time (τ) and the samples to fill, at osr 1.
type Modulate = dyn Fn(&Pulse<'_>, &[u8], i32, &mut [Cplx]);

/// Known answers by hand from the clause. All 1s: d̂ = 0 and α = +1 throughout (§2.3), and Σ_i g(t − iT) = 1/T
/// (the rect pulses tile the axis), so the phase gains exactly π/2 a symbol: at osr 1 the samples go round the
/// quadrants. A lone 0 among 1s flips twice, at its bit and the next; halfway between them Q(T/2) + Q(−T/2) = 1, so
/// the phase is the ramp less exactly π, whatever the pulse.
fn known_answers(pulse: &Pulse<'_>, modulate: &Modulate) -> bool {
    let mut quad = [Cplx::default(); 8];
    modulate(pulse, &[1; 148], 0, &mut quad);
    let a = 8000;
    let ramp_ok = quad
        .iter()
        .enumerate()
        .all(|(k, x)| *x == fixed::polar(a, (k as u32).wrapping_mul(QUARTER)));
    let mut bits = [1u8; 148];
    bits[70] = 0;
    let mut mid = [Cplx::default(); 1];
    let t = 64 * 70 + 32;
    modulate(pulse, &bits, t, &mut mid);
    let ramp = (t as u32).wrapping_mul(1 << 24);
    let flip_ok = mid[0] == fixed::polar(a, ramp.wrapping_add(1 << 31));
    // one symbol after a lone flip (the frequency correction burst's first bit) the phase is the ramp less π·Q(T),
    // Q(T) ≈ 0.9716 for BT = 0.3 by the reference's integration
    let mut after = [Cplx::default(); 1];
    modulate(pulse, &[0; 148], 64, &mut after);
    let q_t = (reference::pulse(0.3)[64] * Q30).round() as u32;
    let want = fixed::polar(a, (64u32 << 24).wrapping_sub(2 * q_t));
    let pulse_ok = (after[0].re - want.re).abs() <= 2 && (after[0].im - want.im).abs() <= 2;
    ramp_ok && flip_ok && pulse_ok
}

/// The library's modulator at osr 1 from `start`.
fn plain(pulse: &Pulse<'_>, bits: &[u8], start: i32, out: &mut [Cplx]) {
    gmsk::modulate(pulse, bits, 1, start, 8000, 0, out);
}

/// The same, fed the bits' running parity, which its differential encoding undoes: α = 1 − 2d, a modulator without
/// 45.004 §2.3.
fn without_differential_encoding(pulse: &Pulse<'_>, bits: &[u8], start: i32, out: &mut [Cplx]) {
    let mut acc = 1u8; // the dummy 1s before the burst
    let fed: Vec<u8> = bits
        .iter()
        .map(|&b| {
            acc ^= b;
            acc
        })
        .collect();
    gmsk::modulate(pulse, &fed, 1, start, 8000, 0, out);
}

#[test]
fn the_known_answers_hold_and_catch_a_wrong_pulse_and_a_missing_differential_encoding() {
    assert!(known_answers(&GSM, &plain));
    let bt05 = table(0.5);
    assert!(
        !known_answers(&Pulse { table: &bt05 }, &plain),
        "a pulse of BT = 0.5 passed"
    );
    assert!(
        !known_answers(&GSM, &without_differential_encoding),
        "no differential encoding passed"
    );
    // the term-by-term comparison catches both too
    let mut rng = Rng::salted(0xD52_1002, 2);
    let bits = random_bits(&mut rng);
    assert!(!follows_the_clause(&samples(&Pulse { table: &bt05 }, &bits), &bits));
    let mut undiff = vec![Cplx::default(); 164 * 4];
    let mut acc = 1u8;
    let fed: Vec<u8> = bits
        .iter()
        .map(|&b| {
            acc ^= b;
            acc
        })
        .collect();
    gmsk::modulate(&GSM, &fed, 4, -512, 8000, 0, &mut undiff);
    assert!(!follows_the_clause(&undiff, &bits));
}

#[test]
fn the_envelope_is_constant_and_the_phase_continuous() {
    let mut rng = Rng::salted(0xD52_1003, 3);
    for osr in [2u8, 4, 8, 16] {
        let bits = random_bits(&mut rng);
        let mut out = vec![Cplx::default(); 164 * usize::from(osr)];
        gmsk::modulate(&GSM, &bits, osr, -512, 8000, rng.u32(), &mut out);
        for x in &out {
            let r2 = i64::from(x.re).pow(2) + i64::from(x.im).pow(2);
            assert!((r2 - 64_000_000).abs() <= 2 * 8000 * 2, "|x|² = {r2}");
        }
        // the instantaneous frequency is within ±1/(4T) (h = ½), at most a quarter turn a symbol
        for w in out.windows(2) {
            let (a, b) = (w[0], w[1]);
            let re = i64::from(b.re) * i64::from(a.re) + i64::from(b.im) * i64::from(a.im);
            let im = i64::from(b.im) * i64::from(a.re) - i64::from(b.re) * i64::from(a.im);
            let step = fixed::atan2(im, re) as i32;
            assert!(
                step.unsigned_abs() <= QUARTER / u32::from(osr) + (1 << 20),
                "a step of {step} at osr {osr}"
            );
        }
    }
}

#[test]
fn the_frequency_correction_burst_is_a_tone_1625_24_khz_up() {
    for (osr, freq) in [(4u8, 0), (4, -5000), (8, -700), (2, 250), (4, 3000), (16, 73)] {
        let fmt = air::format(osr);
        let mut b = AirBurst::frequency_correction(Slot::default());
        b.power_cdbm = -6000;
        b.freq = freq;
        let mut ch = Channel::new(7);
        let (iq, start, _) = air::transmit(&mut ch, &b, &fmt, 8);
        let hz = demod::tone_hz(&iq, &fmt, start, 0);
        // 1625000/24 = 67708.33 Hz
        assert!((hz - 67_708 - freq).abs() <= 2, "osr {osr}, offset {freq}: {hz} Hz");
    }
}

#[test]
fn a_seed_gives_the_same_samples_and_the_golden_pins_the_arithmetic() {
    let fmt = air::format(4);
    let mut rng = Rng::salted(0xD52_1004, 4);
    let b = air::random_burst(&mut rng, Kind::Normal { tsc: 5 });
    let noisy = |seed: u64| {
        let mut ch = Channel::new(seed);
        ch.ebn0_cdb = Some(600);
        ch.freq = 137;
        ch.timing = 21;
        ch.two_path = Some(TwoPath {
            delay: 40,
            gain: Cplx::new(9000, -12000),
        });
        ch.flip = 1 << 26;
        air::transmit(&mut ch, &b, &fmt, 8)
    };
    let (a, _, sa) = noisy(99);
    let (a2, _, sa2) = noisy(99);
    assert_eq!(a, a2, "the same seed, the same samples");
    assert_eq!(sa, sa2);
    let (c, _, _) = noisy(100);
    assert_ne!(a, c, "another seed, other samples");
    // fixed bits, a fixed seed, every impairment on: the digest pins the integer arithmetic on every host
    let fixed_bits: [u8; 116] = core::array::from_fn(|k| ((k * 29 + 3) % 5 < 2) as u8);
    let mut gb = AirBurst::normal(Slot::default(), &fixed_bits, 5);
    gb.power_cdbm = -6000;
    let mut ch = Channel::new(0x5EED);
    ch.ebn0_cdb = Some(600);
    ch.freq = 137;
    ch.timing = 21;
    ch.two_path = Some(TwoPath {
        delay: 40,
        gain: Cplx::new(9000, -12000),
    });
    ch.flip = 1 << 26;
    let (g, _, _) = air::transmit(&mut ch, &gb, &fmt, 8);
    assert_eq!(
        air::digest(&g),
        GOLDEN,
        "the modem's arithmetic changed: a golden move, with its reason"
    );
}

/// [`a_seed_gives_the_same_samples_and_the_golden_pins_the_arithmetic`]'s digest: FNV-1a over the window's samples.
/// It changes only with a deliberate change of the modem's arithmetic.
const GOLDEN: u64 = 17_939_798_946_044_693_380;
