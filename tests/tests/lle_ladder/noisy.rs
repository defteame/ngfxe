// SPDX-License-Identifier: MPL-2.0

//! The noisy-channel rung.

use super::*;

/// The reference decoder's xCCH block error rate at `ppm` raw bit errors, ‰: `n` random blocks through
/// `ngfxe_gsm::coding::xcch`, each coded bit flipped at the rate (SplitMix64 over a counter, so fixed).
fn reference_bler(ppm: u32, n: u32) -> u32 {
    use ngfxe_digest::mix::splitmix64;
    use ngfxe_gsm::coding::{Soft, xcch};
    let threshold = (u64::from(ppm) << 32) / 1_000_000;
    let mut key = u64::from(ppm);
    let mut next = || {
        key = key.wrapping_add(1);
        splitmix64(key)
    };
    let mut bad = 0;
    for _ in 0..n {
        let mut block = [0u8; xcch::OCTETS];
        for o in &mut block {
            *o = next() as u8;
        }
        let c = xcch::encode_coded(&block);
        let rx: Vec<Soft> = c
            .iter()
            .map(|&b| Soft::from_bit(b ^ u8::from((next() >> 32) < threshold)))
            .collect();
        let rx: [Soft; 456] = rx.try_into().unwrap();
        if xcch::decode_coded(&rx).good() != Some(block) {
            bad += 1;
        }
    }
    bad * 1_000 / n.max(1)
}

/// The band fixed before the runs for the DSP's xCCH block error rate at `ppm`, ‰ (\[S\]: the reference decoder's rate
/// on hard decisions, with room for the DSP's own decoder and a few hundred blocks' sampling): none of note to 1.15 %,
/// at most 15 % at 2.3 %, 5–60 % at 4.6 %, half or more at 9.3 %; at 17.5 % the ladder breaks (no block intact).
fn band(ppm: u32) -> (u32, u32) {
    match ppm {
        0..=11_500 => (0, 50),
        11_501..=23_000 => (0, 150),
        23_001..=46_000 => (50, 600),
        46_001..=93_000 => (500, 1_000),
        _ => (950, 1_000),
    }
}

/// The RXQUAL bands fixed before the runs, over the valid reports at `ppm`: every report within one class of the
/// rate's, at least half in it, RXLEV-FULL within 2 of the cell's. `None` without a valid report.
fn rxqual_verdict(ppm: u32, meas: &[Meas]) -> Option<(bool, String)> {
    let class = rxqual(ppm);
    let valid: Vec<&Meas> = meas.iter().filter(|x| x.valid).collect();
    if valid.is_empty() {
        return None;
    }
    let within = valid.iter().all(|x| x.rxqual_full.abs_diff(class) <= 1);
    let exact = valid.iter().filter(|x| x.rxqual_full == class).count();
    let level = valid.iter().all(|x| x.rxlev_full.abs_diff(CELL_RXLEV) <= 2);
    let ok = within && 2 * exact >= valid.len() && level;
    let full: Vec<u8> = valid.iter().map(|x| x.rxqual_full).collect();
    let sub: Vec<u8> = valid.iter().map(|x| x.rxqual_sub).collect();
    let lev: Vec<u8> = valid.iter().map(|x| x.rxlev_full).collect();
    Some((
        ok,
        format!(
            "class {class}: {} valid report(s), RXQUAL-FULL {full:?} (SUB {sub:?}), {exact} in the class, all within one: \
             {within}; RXLEV-FULL {lev:?}",
            valid.len()
        ),
    ))
}

/// The noisy-channel rung at `ppm` on `build` (RM-37 03.10's row has its pins), on the comparison machine: the xCCH
/// blocks' error rate against the air the DSP heard, in its `band`, printed beside the reference decoder's; the
/// reported RXQUAL in its bands (`rxqual_verdict`); the two rungs pinned (`Noisy`): the reports at 2,800 ppm beside
/// their band, the blocks lost at 46,000 ppm, below theirs. The network's time is off (`Noisy`).
pub(super) fn noisy(build: &'static str, pins: Noisy, ppm: u32, c: &mut Checks) -> Result<(), Failed> {
    let air = AirConfig {
        ber_ppm: ppm,
        ..AirConfig::default()
    };
    let (l, n, _) = run_with(
        build,
        air,
        DspTiming::NONE,
        NOISY_BUDGET,
        Some(NOISY_SMS_AT),
        DspSetup::Lle,
        false,
    )?;
    let reference = reference_bler(ppm, 4_000);
    say(&report(
        build,
        &format!("the no-wait timing, {ppm} ppm raw bit errors"),
        &l,
    ));
    say(&report_net(build, &n));
    let (lo, hi) = band(ppm);
    // no block at all: the ladder broke below BCCH
    let bad = l.air.0 - l.air.1;
    let bler = (bad * 1_000).checked_div(l.air.0).unwrap_or(1_000);
    say(&format!(
        "{build} at {ppm} ppm: the DSP's xCCH block error rate {bler} per mille over {} block(s); the reference \
         decoder's {reference} per mille; the band {lo}-{hi}",
        l.air.0
    ));
    let rq = rxqual_verdict(ppm, &l.meas);
    match &rq {
        Some((ok, text)) => say(&format!(
            "{build} at {ppm} ppm: the reported RXQUAL -- {text}; in the bands fixed before the runs: {ok}"
        )),
        None => say(&format!(
            "{build} at {ppm} ppm: no valid measurement report (no dedicated phase reached): recorded, not a band's \
             failure"
        )),
    }
    if ppm == 46_000 {
        c.eq(
            "46,000 ppm (pin): the posted blocks lost, below the band -- the coder's burst trapping",
            (bad, l.air.0),
            pins.bler_46000,
        )?;
    } else {
        c.ok(
            &format!("{ppm} ppm: the block error rate in the band ({lo}-{hi} per mille)"),
            (lo..=hi).contains(&bler),
        )?;
    }
    match rq {
        Some((ok, text)) => {
            if ppm == 2_800 {
                let full: Vec<u8> = l.meas.iter().filter(|x| x.valid).map(|x| x.rxqual_full).collect();
                c.eq(
                    "2,800 ppm (pin): the valid reports' RXQUAL-FULL as measured",
                    full,
                    pins.rxqual_2800.to_vec(),
                )?;
            }
            c.ok(
                &format!("{ppm} ppm: the reported RXQUAL in the bands fixed before the runs ({text})"),
                ok,
            )
        }
        None => c.ok(
            &format!("{ppm} ppm: no report where the downlink breaks below the access (at 93,000 ppm or more)"),
            ppm >= 93_000,
        ),
    }
}
