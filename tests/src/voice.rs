// SPDX-License-Identifier: MPL-2.0

//! What the trials of a Bluetooth headset hold a call's sound to, beside its loudness.

/// The mixer's samples a second (`ngfxe_part_audio::AUDIO_RATE`).
const RATE: usize = 16_000;
/// A sample counts as loud above this (full scale 32767) \[S\].
const LOUD: u16 = 100;
/// The lags looked at, in samples of the mixer: up to 150 ms, past every ring a phone's DSP keeps a call's sound in.
const LAGS: core::ops::RangeInclusive<usize> = 16..=RATE * 150 / 1_000;
/// The loud samples looked at, spread over the sound.
const LOOKS: usize = 1_500;
/// The largest share of [`stale`] a call's sound may have \[S: speech has some 0.003, a ring read at double pace 0.45\].
pub const STALE_MOST: f64 = 0.05;

/// How much of `pcm` is an old round of itself: the share of its loud samples that are, to the bit, the sample one lag
/// before, at the lag with the most of them. A phone that plays its ring out of step with what fills it has many.
#[must_use]
pub fn stale(pcm: &[i16]) -> f64 {
    let loud: Vec<usize> = (*LAGS.end()..pcm.len())
        .filter(|&i| pcm[i].unsigned_abs() > LOUD)
        .collect();
    let looks: Vec<usize> = loud.iter().step_by((loud.len() / LOOKS).max(1)).copied().collect();
    let most = LAGS
        .map(|lag| looks.iter().filter(|&&i| pcm[i] == pcm[i - lag]).count())
        .max();
    most.unwrap_or(0) as f64 / looks.len().max(1) as f64
}

/// A block's mean this far off 0 is a level (full scale 32767) \[S\].
const LEVEL: i32 = 250;

/// How many blocks of 10 ms of `pcm` stand at a level: their mean is off 0 by more than `LEVEL`, and their samples
/// change sign once at most. Speech and music have none; what a full-rate speech coder makes of the exact zeros after a
/// sound has.
#[must_use]
pub fn held(pcm: &[i16]) -> usize {
    let stands = |b: &&[i16]| {
        let mean = b.iter().map(|&x| i32::from(x)).sum::<i32>() / b.len() as i32;
        mean.abs() > LEVEL && b.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count() <= 1
    };
    pcm.chunks_exact(RATE / 100).filter(stands).count()
}

#[cfg(test)]
mod tests {
    use super::{LEVEL, STALE_MOST, held, stale};

    /// A level is told from silence, from a small one and from a tone, on either side of 0.
    #[test]
    fn a_level_is_told_from_sound() {
        let tone: Vec<i16> = (0..3_200).map(|i| if i % 40 < 20 { 6_000 } else { -4_000 }).collect();
        assert_eq!(
            (held(&tone), held(&[0; 3_200]), held(&[LEVEL as i16; 3_200])),
            (0, 0, 0)
        );
        assert_eq!((held(&[-850; 3_200]), held(&[600; 1_700])), (20, 10));
    }

    /// Noise has next to none; the same noise in frames of 320, the second half of each an old one's, has half.
    #[test]
    fn an_old_round_is_told_from_new_sound() {
        let mut x = 1u32;
        let fresh: Vec<i16> = (0..32_000)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 18) as i16 - 8_192
            })
            .collect();
        assert!(stale(&fresh) < STALE_MOST, "{}", stale(&fresh));
        let mut old = fresh;
        for i in 680..old.len() {
            if i % 320 >= 160 {
                old[i] = old[i - 680];
            }
        }
        assert!(stale(&old) > 0.4, "{}", stale(&old));
        assert!(stale(&[]) == 0.0 && stale(&vec![0; 9_000]) == 0.0, "silence");
    }
}
