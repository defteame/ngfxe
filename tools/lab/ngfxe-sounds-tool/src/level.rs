// SPDX-License-Identifier: MPL-2.0

//! The level and the fades, in integers: the whole brought to its RMS target by one gain, then its peaks held under
//! their limit by a look-ahead limiter — the gain each frame needs, the least of it over the next 5 ms, a ramp down to
//! it over those 5 ms and back up over 100 ms — the channels of a frame taken together; then the fades, linear.

/// Full scale: a square wave of this amplitude is 0 dBFS.
const FULL: f64 = 32_768.0;
/// The limiter's look-ahead, milliseconds.
const LOOK_MS: u32 = 5;
/// Its release, milliseconds.
const RELEASE_MS: u32 = 100;
/// Unity, Q15.
const ONE: i64 = 1 << 15;

/// A level in dBFS as an amplitude (`FULL × 10^(db/20)`, rounded).
fn amplitude(db: i32) -> i64 {
    (FULL * 10f64.powf(f64::from(db) / 20.0)).round() as i64
}

/// The integer square root.
fn isqrt(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

/// `pcm` (`ch` channels interleaved, at `rate`) brought to RMS `rms_db` with peaks under `peak_db`.
pub(crate) fn set(pcm: &mut [i16], ch: usize, rate: u32, rms_db: i32, peak_db: i32) {
    if pcm.is_empty() {
        return;
    }
    let sum: u128 = pcm
        .iter()
        .map(|&s| (i128::from(s) * i128::from(s)).unsigned_abs())
        .sum();
    let rms = i64::try_from(isqrt(sum / pcm.len() as u128)).unwrap_or(i64::MAX).max(1);
    let gain_q16 = amplitude(rms_db) * 65_536 / rms;
    let y: Vec<i64> = pcm.iter().map(|&s| (i64::from(s) * gain_q16) >> 16).collect();
    let peak = amplitude(peak_db);
    let frames = y.len() / ch;
    // the gain each frame needs, Q15
    let need: Vec<i64> = (0..frames)
        .map(|f| {
            let m = y[f * ch..f * ch + ch].iter().map(|v| v.abs()).max().unwrap_or(0);
            if m > peak { peak * ONE / m } else { ONE }
        })
        .collect();
    let look = (rate * LOOK_MS / 1000).max(1) as usize;
    // the least over the next `look` frames (a monotonic queue)
    let mut ahead = vec![ONE; frames];
    let mut q: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    for f in (0..frames).rev() {
        while q.back().is_some_and(|&b| need[b] >= need[f]) {
            q.pop_back();
        }
        q.push_back(f);
        while q.front().is_some_and(|&a| a >= f + look) {
            q.pop_front();
        }
        ahead[f] = need[*q.front().unwrap_or(&f)];
    }
    // a ramp down over the look-ahead, then back up over the release
    let attack = (ONE / look as i64).max(1);
    for f in (0..frames.saturating_sub(1)).rev() {
        ahead[f] = ahead[f].min(ahead[f + 1] + attack);
    }
    let release = (ONE / i64::from((rate * RELEASE_MS / 1000).max(1))).max(1);
    let mut g = ONE;
    for f in 0..frames {
        g = (g + release).min(ahead[f]);
        for c in 0..ch {
            let v = (y[f * ch + c] * g) >> 15;
            pcm[f * ch + c] = v.clamp(-peak, peak).clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16;
        }
    }
}

/// Linear fades: in over `in_ms`, out over `out_ms`.
pub(crate) fn fade(pcm: &mut [i16], ch: usize, rate: u32, in_ms: u32, out_ms: u32) {
    let frames = pcm.len() / ch;
    let n_in = (u64::from(rate) * u64::from(in_ms) / 1000) as usize;
    let n_out = (u64::from(rate) * u64::from(out_ms) / 1000) as usize;
    for f in 0..frames {
        let mut g = ONE;
        if f < n_in {
            g = g.min(f as i64 * ONE / n_in as i64);
        }
        let left = frames - f;
        if left <= n_out {
            g = g.min((left as i64 - 1) * ONE / n_out as i64);
        }
        if g < ONE {
            for c in 0..ch {
                let s = &mut pcm[f * ch + c];
                *s = ((i64::from(*s) * g) >> 15) as i16;
            }
        }
    }
}
