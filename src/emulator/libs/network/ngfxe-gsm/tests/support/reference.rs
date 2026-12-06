// SPDX-License-Identifier: MPL-2.0

//! Reference encoders written from 45.003's formulas as printed (long division for each parity clause, the
//! convolutional codes' `c(2k) = u(k) + u(k−3) + u(k−4)` and AMR's `r(k) = u(k) + …` recursions with their
//! termination formulas, the channels' u(k) and c(k) assignments), in code independent of the library's table-driven
//! one: an N-version check. The importance and sorting tables are data shared with the library and checked separately.

#![allow(dead_code)]
// The clauses' assignments are transcribed index by index, as printed ("c(k) = ic0(k) for k = 0,1,2,3"); clippy's
// rewrites would hide that.
#![allow(clippy::manual_memcpy, clippy::needless_range_loop)]

use ngfxe_gsm::coding::interleave::position;
use ngfxe_gsm::coding::pdtch::{Cs, USF_6, USF_12};
use ngfxe_gsm::coding::tch_afs::{INBAND_SPEECH, Mode};
use ngfxe_gsm::coding::tch_fs::efr::{CRC_BITS, TABLE_6};
use ngfxe_gsm::coding::tch_fs::fr::IMPORTANCE;

/// A polynomial from its exponents, as a coefficient vector from the highest power down.
pub(crate) fn poly(exponents: &[usize]) -> Vec<u8> {
    let deg = *exponents.iter().max().unwrap();
    let mut p = vec![0u8; deg + 1];
    for &e in exponents {
        p[deg - e] = 1;
    }
    p
}

/// The remainder of `num` divided by `g` (degree r), both from the highest power down: r coefficients from D^(r−1)
/// down, by long division over GF(2).
pub(crate) fn remainder(num: &[u8], g: &[u8]) -> Vec<u8> {
    let r = g.len() - 1;
    let mut n = num.to_vec();
    for i in 0..n.len().saturating_sub(r) {
        if n[i] == 1 {
            for (j, &gj) in g.iter().enumerate() {
                n[i + j] ^= gj;
            }
        }
    }
    n[n.len() - r..].to_vec()
}

/// The parity p(0..r) of a clause: d(0)D^(K+r−1) + … + d(K−1)D^r + p(0)D^(r−1) + … + p(r−1), divided by g, leaves
/// `rem` (from D^(r−1) down): p = (d·D^r mod g) + rem.
pub(crate) fn parity(d: &[u8], g: &[u8], rem: &[u8]) -> Vec<u8> {
    let r = g.len() - 1;
    let mut num = d.to_vec();
    num.extend(std::iter::repeat_n(0, r));
    let x = remainder(&num, g);
    x.iter().zip(rem).map(|(a, b)| a ^ b).collect()
}

/// All ones, r coefficients: 1 + D + … + D^(r−1).
pub(crate) fn ones(r: usize) -> Vec<u8> {
    vec![1; r]
}

/// x(k), 0 for k outside the block.
fn at(x: &[u8], k: isize) -> u8 {
    if k < 0 || k as usize >= x.len() {
        0
    } else {
        x[k as usize]
    }
}

/// §3.1.2.2 (and §4.1.3, §4.6.1, §4.7, §5.1.2.3): c(2k) = u(k) + u(k−3) + u(k−4), c(2k+1) = u(k) + u(k−1) +
/// u(k−3) + u(k−4), over u as given (tail bits included by the caller).
pub(crate) fn half(u: &[u8]) -> Vec<u8> {
    let mut c = Vec::new();
    for k in 0..u.len() as isize {
        c.push(at(u, k) ^ at(u, k - 3) ^ at(u, k - 4));
        c.push(at(u, k) ^ at(u, k - 1) ^ at(u, k - 3) ^ at(u, k - 4));
    }
    c
}

/// §3.9.4.4 for one mode, written out: the r(k) recursion, the C(nk + j) formulas for k in the block, and the
/// termination formulas with r(k) = 0.
pub(crate) fn afs(mode: Mode, u: &[u8]) -> Vec<u8> {
    let ku = u.len();
    let mut r: Vec<u8> = Vec::new();
    let rr = |r: &Vec<u8>, k: isize| at(r, k);
    let mut c = Vec::new();
    let m = if matches!(mode, Mode::Afs7_95 | Mode::Afs5_9 | Mode::Afs4_75) {
        6
    } else {
        4
    };
    for k in 0..(ku + m) as isize {
        let term = k as usize >= ku;
        let uk = at(u, k);
        // r(k) = u(k) + feedback, or 0 in termination
        let rk = if term {
            0
        } else {
            match mode {
                Mode::Afs12_2 => uk ^ rr(&r, k - 3) ^ rr(&r, k - 4),
                Mode::Afs10_2 | Mode::Afs7_4 | Mode::Afs6_7 | Mode::Afs5_15 => {
                    uk ^ rr(&r, k - 1) ^ rr(&r, k - 2) ^ rr(&r, k - 3) ^ rr(&r, k - 4)
                }
                Mode::Afs7_95 => uk ^ rr(&r, k - 2) ^ rr(&r, k - 3) ^ rr(&r, k - 5) ^ rr(&r, k - 6),
                Mode::Afs5_9 | Mode::Afs4_75 => {
                    uk ^ rr(&r, k - 1) ^ rr(&r, k - 2) ^ rr(&r, k - 3) ^ rr(&r, k - 4) ^ rr(&r, k - 6)
                }
            }
        };
        r.push(rk);
        let x = |d: isize| rr(&r, k - d);
        match mode {
            Mode::Afs12_2 => {
                // C(2k) = u(k); termination: r(k−3) + r(k−4)
                c.push(if term { x(3) ^ x(4) } else { uk });
                c.push(x(0) ^ x(1) ^ x(3) ^ x(4));
            }
            Mode::Afs10_2 | Mode::Afs7_4 => {
                c.push(x(0) ^ x(1) ^ x(3) ^ x(4));
                c.push(x(0) ^ x(2) ^ x(4));
                c.push(if term { x(1) ^ x(2) ^ x(3) ^ x(4) } else { uk });
            }
            Mode::Afs7_95 => {
                c.push(if term { x(2) ^ x(3) ^ x(5) ^ x(6) } else { uk });
                c.push(x(0) ^ x(1) ^ x(4) ^ x(6));
                c.push(x(0) ^ x(1) ^ x(2) ^ x(3) ^ x(4) ^ x(6));
            }
            Mode::Afs6_7 => {
                let sys = if term { x(1) ^ x(2) ^ x(3) ^ x(4) } else { uk };
                c.push(x(0) ^ x(1) ^ x(3) ^ x(4));
                c.push(x(0) ^ x(2) ^ x(4));
                c.push(sys);
                c.push(sys);
            }
            Mode::Afs5_9 => {
                let sys = if term { x(1) ^ x(2) ^ x(3) ^ x(4) ^ x(6) } else { uk };
                c.push(x(0) ^ x(2) ^ x(3) ^ x(5) ^ x(6));
                c.push(x(0) ^ x(1) ^ x(4) ^ x(6));
                c.push(sys);
                c.push(sys);
            }
            Mode::Afs5_15 => {
                let sys = if term { x(1) ^ x(2) ^ x(3) ^ x(4) } else { uk };
                c.push(x(0) ^ x(1) ^ x(3) ^ x(4));
                c.push(x(0) ^ x(1) ^ x(3) ^ x(4));
                c.push(x(0) ^ x(2) ^ x(4));
                c.push(sys);
                c.push(sys);
            }
            Mode::Afs4_75 => {
                let sys = if term { x(1) ^ x(2) ^ x(3) ^ x(4) ^ x(6) } else { uk };
                c.push(x(0) ^ x(2) ^ x(3) ^ x(5) ^ x(6));
                c.push(x(0) ^ x(2) ^ x(3) ^ x(5) ^ x(6));
                c.push(x(0) ^ x(1) ^ x(4) ^ x(6));
                c.push(sys);
                c.push(sys);
            }
        }
    }
    c
}

/// Octets to bits by 44.004 §7.10: bit m of octet n is d(8(n−1)+m−1).
pub(crate) fn bits(octets: &[u8], n: usize) -> Vec<u8> {
    (0..n).map(|k| (octets[k / 8] >> (k % 8)) & 1).collect()
}

/// Drops the listed positions.
pub(crate) fn drop_positions(c: &[u8], gone: &[usize]) -> Vec<u8> {
    c.iter()
        .enumerate()
        .filter(|(k, _)| !gone.contains(k))
        .map(|(_, &b)| b)
        .collect()
}

/// §4.1.1–§4.1.3: a SACCH-coded block's c(0..455).
pub(crate) fn xcch(block: &[u8; 23]) -> Vec<u8> {
    let d = bits(block, 184);
    let p = parity(&d, &poly(&[40, 26, 23, 17, 3, 0]), &ones(40));
    let mut u = d;
    u.extend(p);
    u.extend([0, 0, 0, 0]);
    half(&u)
}

/// §3.1.2: TCH/FS's c(0..455) from d(0..259).
pub(crate) fn tch_fs(d: &[u8]) -> Vec<u8> {
    let p = parity(&d[..50], &poly(&[3, 1, 0]), &ones(3));
    let mut u = vec![0u8; 189];
    for k in 0..=90 {
        u[k] = d[2 * k];
        u[184 - k] = d[2 * k + 1];
    }
    for k in 0..3 {
        u[91 + k] = p[k];
    }
    let mut c = half(&u);
    for k in 0..78 {
        c.push(d[182 + k]);
    }
    c
}

/// Table 2's d(0..259) from a full-rate frame's 76 parameters.
pub(crate) fn fr_d(params: &[u16; 76]) -> Vec<u8> {
    IMPORTANCE
        .iter()
        .map(|&(p, b)| ((params[usize::from(p) - 1] >> b) & 1) as u8)
        .collect()
}

/// §3.1.1: EFR's w(1..260) (as w[0..260]) from s(1..244), written out clause by clause.
pub(crate) fn efr_w(s: &[u8]) -> Vec<u8> {
    let sv = |j: usize| s[j - 1];
    let mut w = vec![0u8; 261]; // w[k] is w(k); w[0] unused
    for k in 1..=71 {
        w[k] = sv(k);
    }
    for k in 74..=123 {
        w[k] = sv(k - 2);
    }
    for k in 126..=178 {
        w[k] = sv(k - 4);
    }
    for k in 181..=230 {
        w[k] = sv(k - 6);
    }
    for k in 233..=252 {
        w[k] = sv(k - 8);
    }
    w[72] = sv(70);
    w[73] = sv(70);
    w[124] = sv(120);
    w[125] = sv(120);
    w[179] = sv(173);
    w[180] = sv(173);
    w[231] = sv(223);
    w[232] = sv(223);
    let b: Vec<u8> = CRC_BITS.iter().map(|&j| sv(usize::from(j))).collect();
    let p = parity(&b, &poly(&[8, 4, 3, 2, 0]), &[0; 8]);
    for k in 253..=260 {
        w[k] = p[k - 253];
    }
    w[1..].to_vec()
}

/// EFR's c(0..455) from s(1..244): §3.1.1, Table 6, then §3.1.2.
pub(crate) fn efr(s: &[u8]) -> Vec<u8> {
    let w = efr_w(s);
    let d: Vec<u8> = TABLE_6.iter().map(|&k| w[usize::from(k) - 1]).collect();
    tch_fs(&d)
}

/// §3.9.4: an AMR speech frame's c(0..455).
pub(crate) fn afs_speech(mode: Mode, s: &[u8], id: u8) -> Vec<u8> {
    let kd = mode.bits();
    let k1a = mode.class_1a();
    let d: Vec<u8> = (0..kd).map(|j| s[usize::from(mode.sorting()[j])]).collect();
    let p = parity(&d[..k1a], &poly(&[6, 5, 3, 2, 1, 0]), &ones(6));
    let mut u = d[..k1a].to_vec();
    u.extend(p);
    u.extend_from_slice(&d[k1a..]);
    let full = afs(mode, &u);
    let gone: Vec<usize> = mode.punctured().iter().map(|&x| usize::from(x)).collect();
    let pp = drop_positions(&full, &gone);
    assert_eq!(pp.len(), 448);
    let mut c: Vec<u8> = (0..8).map(|j| (INBAND_SPEECH[usize::from(id)] >> j) & 1).collect();
    c.extend(pp);
    c
}

/// §4.7: the SCH's e(0..77) from d(0..24).
pub(crate) fn sch(d: &[u8]) -> Vec<u8> {
    let p = parity(d, &poly(&[10, 8, 6, 5, 4, 2, 0]), &ones(10));
    let mut u = d.to_vec();
    u.extend(p);
    u.extend([0, 0, 0, 0]);
    half(&u)
}

/// §4.6.1: an 8-bit access burst's e(0..35).
pub(crate) fn rach(ra: u8, bsic: u8) -> Vec<u8> {
    let d = bits(&[ra], 8);
    let p = parity(&d, &poly(&[6, 5, 3, 2, 1, 0]), &ones(6));
    let b: Vec<u8> = (0..6).map(|k| (bsic >> (5 - k)) & 1).collect();
    let mut u = d;
    u.extend((0..6).map(|k| b[k] ^ p[k]));
    u.extend([0, 0, 0, 0]);
    half(&u)
}

/// §5.3.2: an 11-bit access burst's e(0..35).
pub(crate) fn rach11(block: &[u8; 2], bsic: u8) -> Vec<u8> {
    let d = bits(block, 11);
    let p = parity(&d, &poly(&[6, 5, 3, 2, 1, 0]), &ones(6));
    let b: Vec<u8> = (0..6).map(|k| (bsic >> (5 - k)) & 1).collect();
    let mut u = d;
    u.extend((0..6).map(|k| b[k] ^ p[k]));
    u.extend([0, 0, 0, 0]);
    drop_positions(&half(&u), &[0, 2, 5, 37, 39, 41])
}

/// §5.1.2–§5.1.4: a CS-2, CS-3 or CS-4 block's c(0..455).
pub(crate) fn cs(cs: Cs, block: &[u8]) -> Vec<u8> {
    let k = cs.bits();
    let d = bits(block, k);
    let p = parity(&d, &poly(&[16, 12, 5, 0]), &ones(16));
    let usf = usize::from(d[0] * 4 + d[1] * 2 + d[2]);
    match cs {
        Cs::Cs1 => xcch(block[..23].try_into().unwrap()),
        Cs::Cs4 => {
            let mut c: Vec<u8> = (0..12).map(|i| ((USF_12[usf] >> (11 - i)) & 1) as u8).collect();
            c.extend_from_slice(&d[3..]);
            c.extend(p);
            c
        }
        Cs::Cs2 | Cs::Cs3 => {
            let mut u: Vec<u8> = (0..6).map(|i| (USF_6[usf] >> (5 - i)) & 1).collect();
            u.extend_from_slice(&d[3..]);
            u.extend(p);
            u.extend([0, 0, 0, 0]);
            let full = half(&u);
            let gone: Vec<usize> = if cs == Cs::Cs2 {
                (3..=146)
                    .filter(|j| ![9, 21, 33, 45, 57, 69, 81, 93, 105, 117, 129, 141].contains(j))
                    .map(|j| 3 + 4 * j)
                    .collect()
            } else {
                (2..=111).flat_map(|j| [3 + 6 * j, 5 + 6 * j]).collect()
            };
            drop_positions(&full, &gone)
        }
    }
}

/// §3.1.3 / §4.1.4 written out: the sub-block and position of coded bit k of block n = 0.
pub(crate) fn interleave_rule(k: usize, diagonal: bool) -> (usize, usize) {
    let b = if diagonal { k % 8 } else { k % 4 };
    (b, 2 * ((49 * k) % 57) + ((k % 8) / 4))
}

/// Whether the library's `position` agrees with the rule (a sanity check for the negative controls).
pub(crate) fn position_is_rule() -> bool {
    (0..456).all(|k| position(k) == interleave_rule(k, false).1)
}
