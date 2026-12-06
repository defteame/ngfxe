// SPDX-License-Identifier: MPL-2.0

//! GMSK modulation (3GPP TS 45.004 §2) in fixed point: the modulating bits of a burst to complex baseband samples.
//!
//! **The clause.** Each bit d_i is differentially encoded, d̂_i = d_i ⊕ d_(i−1), and mapped to α_i = 1 − 2d̂_i
//! (§2.3); before and after the burst the modulator behaves as if bits d = 1 kept coming (§2.2's dummy bits). The
//! α_i excite g(t) = h(t) ∗ rect(t/T), h a Gaussian with BT = 0.3 (§2.4); the phase is φ(t') = Σ_i α_i·π·h·Q(t' −
//! iT) with h = ½ and Q(t) = ∫_(−∞)^t g(u) du (§2.5); the signal is cos(2πf₀t' + φ(t') + φ₀) (§2.6). Here t = t' of
//! the clause, in fine time τ = T/64: bit i's pulse is centred on t = 64i.
//!
//! **The form computed** \[D\]. The rect pulses tile the time axis, so Σ_i g(t − iT) = 1/T for every t: bits with
//! α = +1 everywhere make the phase a straight ramp, π/2 per T (the frequency-correction burst's tone, 1625/24 kHz
//! above the carrier). Writing α_i = 1 − 2·[α_i = −1] gives
//!
//! φ(t) = φ₀ + (π/2)·t/T − π·Σ_(i: α_i = −1) Q(t − iT),
//!
//! a sum over the finitely many "flips" (the i where d_i ≠ d_(i−1), d = 1 outside the burst), exact in turns: the
//! ramp is t·2^24, and a flip takes 2·Q30(t − iT) (π·Q), half a turn once its pulse is complete.
//!
//! **The pulse** Q is tabulated at every τ over [0, 3T] in Q30 ([`PULSE_BT_0_3`]), and Q(−t) = 1 − Q(t) since g is
//! even; beyond ±3T it is 0 or 1 to within one LSB. The table comes from Q's closed form (below), and the tests
//! re-derive it by numerical integration of 45.004's definition. It is data because Q needs erf and exp, which stay
//! out of the runtime.
//!
//! Q(t) = Ψ(t + T/2) − Ψ(t − T/2), Ψ(x) = x·Φ(x) + σ²·φ_σ(x), with Φ and φ_σ the normal distribution and density of
//! standard deviation σ = δT, δ = √(ln 2)/(2π·BT) \[D: ∫Φ = xΦ + σ²φ_σ, and g(t) = Φ(t + T/2) − Φ(t − T/2)\].

use crate::burst::BITS;
use crate::fixed::{self, Cplx, HALF, Turns};

/// Fine time units in a symbol period T: τ = T/64 (T = 48/13 µs, 45.004 §2.1). Sample instants and timing offsets
/// are integers in τ.
pub const TAU_PER_SYMBOL: i32 = 64;

/// The pulse's half-span: Q(t) is 0 for t ≤ −3T and 1 for t ≥ 3T (to within one LSB of Q30).
pub const SPAN: i32 = 3 * TAU_PER_SYMBOL;

/// Q(kτ), k = 0..=192 (t = 0..3T), for 45.004's BT = 0.3, in Q30, rounded; Q(0) = ½ exactly.
#[rustfmt::skip]
pub const PULSE_BT_0_3: [u32; 193] = [
    536870912, 549324294, 561767690, 574191133, 586584702, 598938537, 611242866, 623488022,
    635664466, 647762802, 659773806, 671688436, 683497858, 695193458, 706766865, 718209964,
    729514915, 740674167, 751680470, 762526893, 773206836, 783714037, 794042588, 804186942,
    814141922, 823902728, 833464944, 842824541, 851977885, 860921735, 869653247, 878169974,
    886469863, 894551259, 902412892, 910053882, 917473727, 924672299, 931649838, 938406938,
    944944542, 951263929, 957366705, 963254786, 968930391, 974396021, 979654454, 984708719,
    989562089, 994218064, 998680351, 1002952850, 1007039640, 1010944957, 1014673182, 1018228822,
    1021616495, 1024840912, 1027906864, 1030819200, 1033582822, 1036202658, 1038683659, 1041030776,
    1043248954, 1045343112, 1047318139, 1049178876, 1050930108, 1052576556, 1054122863, 1055573590,
    1056933206, 1058206083, 1059396486, 1060508570, 1061546377, 1062513827, 1063414720, 1064252727,
    1065031396, 1065754141, 1066424249, 1067044875, 1067619044, 1068149651, 1068639461, 1069091114,
    1069507120, 1069889869, 1070241630, 1070564550, 1070860665, 1071131896, 1071380056, 1071606853,
    1071813892, 1072002683, 1072174640, 1072331086, 1072473259, 1072602316, 1072719332, 1072825311,
    1072921185, 1073007817, 1073086010, 1073156504, 1073219984, 1073277083, 1073328384, 1073374421,
    1073415687, 1073452634, 1073485676, 1073515192, 1073541526, 1073564995, 1073585886, 1073604461,
    1073620957, 1073635590, 1073648555, 1073660028, 1073670170, 1073679125, 1073687022, 1073693977,
    1073700097, 1073705475, 1073710195, 1073714334, 1073717957, 1073721127, 1073723896, 1073726312,
    1073728417, 1073730250, 1073731844, 1073733228, 1073734429, 1073735469, 1073736369, 1073737147,
    1073737818, 1073738397, 1073738896, 1073739325, 1073739694, 1073740010, 1073740281, 1073740513,
    1073740712, 1073740881, 1073741026, 1073741149, 1073741254, 1073741343, 1073741419, 1073741483,
    1073741537, 1073741583, 1073741622, 1073741655, 1073741682, 1073741706, 1073741725, 1073741742,
    1073741755, 1073741767, 1073741777, 1073741785, 1073741791, 1073741797, 1073741802, 1073741806,
    1073741809, 1073741811, 1073741814, 1073741815, 1073741817, 1073741818, 1073741819, 1073741820,
    1073741821, 1073741821, 1073741822, 1073741822, 1073741823, 1073741823, 1073741823, 1073741823,
    1073741823,
];

/// A GMSK phase pulse: Q(kτ) for k = 0..=3T in Q30 (the negative half is 1 − Q(−t)).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Pulse<'a> {
    /// Q(kτ), k = 0..=192.
    pub table: &'a [u32; 193],
}

/// 45.004's pulse: BT = 0.3.
pub const GSM: Pulse<'static> = Pulse { table: &PULSE_BT_0_3 };

impl Pulse<'_> {
    /// Q(t), t in τ, Q30.
    #[must_use]
    pub fn at(&self, t: i32) -> u32 {
        if t >= SPAN {
            1 << 30
        } else if t <= -SPAN {
            0
        } else if t >= 0 {
            self.table[t as usize]
        } else {
            (1 << 30) - self.table[(-t) as usize]
        }
    }
}

/// Writes into `out`, ascending, the flips of a burst's bits: the positions i (0..=N) where α_i = −1, that is
/// d_i ≠ d_(i−1) with d = 1 outside the burst (45.004 §2.2, §2.3). Returns how many.
fn flips(bits: &[u8], out: &mut [u16; BITS + 1]) -> usize {
    assert!(bits.len() <= BITS, "a burst has at most {BITS} bits");
    let mut n = 0;
    let mut prev = 1u8;
    for (i, &b) in bits.iter().enumerate() {
        let b = b & 1;
        if b != prev {
            out[n] = i as u16;
            n += 1;
        }
        prev = b;
    }
    if prev != 1 {
        out[n] = bits.len() as u16;
        n += 1;
    }
    n
}

/// The GMSK samples of `bits` (BN0.., 45.002 §5.2): `out[n]` is amp·e^(jφ(t_n)), t_n = `start` + n·64/`osr` τ,
/// φ₀ = `phase0`, the complex envelope of 45.004 §2.6 at baseband, rounded.
///
/// # Panics
///
/// If `osr` is not a power of two up to 64, or `bits` is longer than a burst's [`BITS`].
pub fn modulate(pulse: &Pulse<'_>, bits: &[u8], osr: u8, start: i32, amp: i32, phase0: Turns, out: &mut [Cplx]) {
    assert!(osr.is_power_of_two() && osr <= 64, "osr {osr}: a power of two up to 64");
    let step = TAU_PER_SYMBOL / i32::from(osr);
    let mut all = [0u16; BITS + 1];
    let n = flips(bits, &mut all);
    let fl = &all[..n];
    // a flip whose pulse is complete by t adds half a turn; t only grows, so each is counted once
    let mut done = 0;
    let mut halves = 0u32;
    for (k, o) in out.iter_mut().enumerate() {
        let t = start + k as i32 * step;
        while done < fl.len() && t - TAU_PER_SYMBOL * i32::from(fl[done]) >= SPAN {
            done += 1;
            halves ^= HALF;
        }
        let mut ph = phase0
            .wrapping_add((t as u32).wrapping_mul(1 << 24))
            .wrapping_sub(halves);
        for &i in &fl[done..] {
            let x = t - TAU_PER_SYMBOL * i32::from(i);
            if x <= -SPAN {
                break;
            }
            ph = ph.wrapping_sub(2 * pulse.at(x));
        }
        *o = fixed::polar(amp, ph);
    }
}
