// SPDX-License-Identifier: MPL-2.0 AND BSD-3-Clause

//! The synthesiser's tables, from Beatnik's miniBAE (`minibae/BAE_Source/Common/GenSynth.c` of the BSD-3-Clause
//! release, <https://github.com/heyigor/miniBAE>, revision `0a839334`, 2021-10-16): the DSP's code carries these tables
//! word for word \[C\] — the copies the DSP makes in its RAM at a play, compared whole on the six builds (RM-37 at
//! `0x16B2`, `0x1732`, `0x19B2`, `0x1AB2`, `0x1ADA`, `0x3AC6`; RH-20 at `0x161C`, `0x3424`, `0x169C`, `0x179C`,
//! `0x3904`, `0x3F02`), and they equal miniBAE's.
//!
//! Taken, with how each is held here: `defaultVolumeScale` ("cool S curve version 2") as [`VELOCITY`], its values as
//! they are (`u8`); `expDecayLookup` as [`DECAY`] (16.16 values below 1: `u16`); `fractionalPitchTable` as its excess
//! over `0x10000` ([`fine`] adds it back); `logLookupTable` as [`LOG_TIME`]; `resonantFilterLookup` as [`FILTER_KEY`]
//! (`char` there: `u8`); `majorPitchTable` computed as its `PTmake` macro computes it ([`pitch`]: its `ys`, its twelve
//! numerators, its sixteen divisors). Nothing else of miniBAE's source is copied into ngfxe: the synthesiser's model is
//! written from the DSP's code as measured, its names for miniBAE's routines facts.
//!
//! miniBAE's notice, as its licence asks:
//!
//! ```text
//! Copyright (c) 2009 Beatnik, Inc All rights reserved.
//!
//! Redistribution and use in source and binary forms, with or without
//! modification, are permitted provided that the following conditions are
//! met:
//!
//! Redistributions of source code must retain the above copyright notice,
//! this list of conditions and the following disclaimer.
//!
//! Redistributions in binary form must reproduce the above copyright
//! notice, this list of conditions and the following disclaimer in the
//! documentation and/or other materials provided with the distribution.
//!
//! Neither the name of the Beatnik, Inc nor the names of its contributors
//! may be used to endorse or promote products derived from this software
//! without specific prior written permission.
//!
//! THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS
//! IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED
//! TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
//! PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
//! HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
//! SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED
//! TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
//! PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
//! LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
//! NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
//! SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
//! ```

/// A note's velocity to its volume, indexed by `127 − velocity` (miniBAE's `defaultVolumeScale`, "cool S curve
/// version 2").
pub(crate) const VELOCITY: [u8; 128] = [
    252, 248, 246, 242, 240, 238, 232, 230, 228, 222, 220, 218, 214, 212, 208, 204, //
    200, 198, 194, 190, 190, 184, 182, 180, 174, 172, 170, 166, 164, 160, 158, 154, //
    150, 148, 144, 144, 142, 138, 138, 136, 132, 130, 128, 126, 124, 122, 120, 118, //
    116, 114, 112, 110, 108, 106, 104, 102, 98, 98, 94, 92, 92, 88, 86, 86, //
    82, 80, 78, 74, 74, 72, 68, 68, 66, 62, 62, 62, 58, 58, 56, 54, //
    54, 54, 50, 50, 48, 46, 46, 46, 42, 42, 40, 38, 38, 38, 34, 34, //
    32, 30, 30, 30, 26, 26, 24, 22, 22, 22, 20, 18, 18, 16, 16, 16, //
    12, 12, 12, 10, 10, 10, 8, 8, 8, 4, 4, 4, 2, 2, 1, 0,
];

/// The sustain's decay per slice, 16.16 (each below 1), by 50 ms of decay time (miniBAE's `expDecayLookup`).
pub(crate) const DECAY: [u16; 320] = [
    45000, 55110, 60678, 62370, 63060, 63592, 63876, 64132, 64286, 64438, //
    64534, 64634, 64716, 64716, 64830, 64830, 64918, 64918, 64986, 64986, //
    65040, 65040, 65084, 65084, 65120, 65120, 65152, 65152, 65180, 65180, //
    65204, 65204, 65224, 65224, 65244, 65244, 65260, 65260, 65274, 65274, //
    65288, 65288, 65296, 65296, 65306, 65306, 65316, 65316, 65326, 65326, //
    65336, 65336, 65342, 65342, 65350, 65350, 65356, 65356, 65364, 65364, //
    65372, 65372, 65376, 65376, 65380, 65380, 65384, 65384, 65388, 65388, //
    65394, 65394, 65396, 65396, 65400, 65400, 65404, 65404, 65408, 65408, //
    65412, 65412, 65414, 65414, 65416, 65416, 65418, 65418, 65422, 65422, //
    65424, 65424, 65426, 65426, 65430, 65430, 65432, 65432, 65434, 65434, //
    65438, 65438, 65438, 65438, 65440, 65440, 65442, 65442, 65444, 65444, //
    65446, 65446, 65446, 65446, 65448, 65448, 65450, 65450, 65452, 65452, //
    65454, 65454, 65454, 65454, 65456, 65456, 65456, 65456, 65458, 65458, //
    65460, 65460, 65460, 65460, 65462, 65462, 65462, 65462, 65464, 65464, //
    65466, 65466, 65466, 65466, 65466, 65466, 65468, 65468, 65468, 65468, //
    65470, 65470, 65470, 65470, 65470, 65470, 65472, 65472, 65472, 65472, //
    65474, 65474, 65474, 65474, 65474, 65474, 65476, 65476, 65476, 65476, //
    65478, 65478, 65478, 65478, 65478, 65478, 65480, 65480, 65480, 65480, //
    65482, 65482, 65482, 65482, 65482, 65482, 65482, 65482, 65482, 65482, //
    65484, 65484, 65484, 65484, 65484, 65484, 65484, 65484, 65484, 65484, //
    65486, 65486, 65486, 65486, 65486, 65486, 65486, 65486, 65486, 65486, //
    65486, 65486, 65488, 65488, 65488, 65488, 65488, 65488, 65488, 65488, //
    65490, 65490, 65490, 65490, 65490, 65490, 65490, 65490, 65490, 65490, //
    65490, 65490, 65492, 65492, 65492, 65492, 65492, 65492, 65492, 65492, //
    65494, 65494, 65494, 65494, 65494, 65494, 65494, 65494, 65494, 65494, //
    65496, 65496, 65496, 65496, 65496, 65496, 65496, 65496, 65496, 65496, //
    65498, 65498, 65498, 65498, 65498, 65498, 65498, 65498, 65498, 65498, //
    65498, 65498, 65500, 65500, 65500, 65500, 65500, 65500, 65500, 65500, //
    65502, 65502, 65502, 65502, 65502, 65502, 65502, 65502, 65502, 65502, //
    65502, 65502, 65502, 65502, 65502, 65502, 65502, 65502, 65502, 65502, //
    65504, 65504, 65504, 65504, 65504, 65504, 65504, 65504, 65504, 65504, //
    65504, 65504, 65504, 65504, 65504, 65504, 65504, 65504, 65504, 65504,
];

/// A semitone's 128 steps above 1, 16.16 (miniBAE's `fractionalPitchTable`, each less `0x10000`: [`fine`]).
const FINE_ABOVE: [u16; 128] = [
    0, 30, 59, 89, 118, 148, 178, 207, 237, 267, 296, 326, 356, 386, 415, 445, //
    475, 505, 535, 564, 594, 624, 654, 684, 714, 744, 773, 803, 833, 863, 893, 923, //
    953, 983, 1013, 1043, 1073, 1103, 1134, 1164, 1194, 1224, 1254, 1284, 1314, 1344, 1375, 1405, //
    1435, 1465, 1496, 1526, 1556, 1586, 1617, 1647, 1677, 1708, 1738, 1768, 1799, 1829, 1859, 1890, //
    1920, 1951, 1981, 2012, 2042, 2073, 2103, 2134, 2164, 2195, 2225, 2256, 2287, 2317, 2348, 2379, //
    2409, 2440, 2471, 2501, 2532, 2563, 2593, 2624, 2655, 2686, 2716, 2747, 2778, 2809, 2840, 2871, //
    2902, 2932, 2963, 2994, 3025, 3056, 3087, 3118, 3149, 3180, 3211, 3242, 3273, 3304, 3335, 3366, //
    3397, 3429, 3460, 3491, 3522, 3553, 3584, 3616, 3647, 3678, 3709, 3740, 3772, 3803, 3834, 3866,
];

/// Step `i` of a semitone's 128, 16.16 (miniBAE's `fractionalPitchTable[i]`).
pub(crate) fn fine(i: usize) -> u32 {
    0x1_0000 + u32::from(FINE_ABOVE[i & 0x7F])
}

/// A sustain level's decay time, µs, by `-level` for levels 0..=19 (miniBAE's `logLookupTable`).
pub(crate) const LOG_TIME: [u32; 20] = [
    15_000_000, 10_000_000, 5_000_000, 4_000_000, 3_000_000, 2_500_000, 2_000_000, 1_500_000, 1_000_000,
    700_000, //
    500_000, 400_000, 250_000, 200_000, 150_000, 150_000, 100_000, 100_000, 100_000, 100_000,
];

/// The low-pass filter's frequency added per key when the instrument tracks it (miniBAE's `resonantFilterLookup`).
pub(crate) const FILTER_KEY: [u8; 180] = [
    42, 40, 37, 35, 33, 63, 59, 56, 53, 50, 47, 45, //
    42, 40, 37, 35, 33, 63, 59, 56, 53, 50, 47, 45, //
    42, 40, 37, 35, 33, 32, 30, 28, 27, 50, 47, 45, //
    42, 40, 37, 35, 33, 32, 30, 28, 27, 50, 47, 45, //
    42, 40, 37, 35, 33, 32, 30, 28, 27, 25, 24, 22, //
    21, 20, 19, 18, 17, 16, 15, 14, 13, 13, 12, 11, //
    11, 10, 9, 9, 8, 8, 7, 7, 7, 6, 6, 6, //
    6, 6, 5, 5, 5, 5, 5, 5, 5, 5, 5, 4, //
    4, 4, 4, 4, 4, 4, 4, 4, 3, 0, 0, 0, //
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, //
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, //
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, //
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, //
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, //
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

/// miniBAE's `ys`, the pitch table's scale.
const YS: u32 = 97_271;
/// miniBAE's `PTmake` numerators: one octave's twelve.
const PT_NUM: [u32; 12] = [539, 571, 605, 641, 679, 719, 762, 807, 855, 906, 960, 1017];
/// miniBAE's `PTmake` divisors, one an octave from key −24 up.
const PT_DIV: [u32; 16] = [
    102_400, 51_200, 25_600, 12_800, 6400, 3200, 1600, 800, 400, 200, 100, 50, 25, 25, 25, 25,
];

/// A key's pitch, 16.16, for keys −24..=167 at index `key + 24`, past it the last (miniBAE's `majorPitchTable`,
/// `PTmake`'s values, computed as `PTmake` computes them).
pub(crate) fn pitch(i: usize) -> u32 {
    let i = i.min(191);
    PT_NUM[i % 12] * YS / PT_DIV[i / 12]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn middle_c_is_unity() {
        // PTmake's comment: "first entry of this table should = $1,0000" (key 60)
        assert_eq!(pitch(60 + 24), 0x0001_0000);
        assert_eq!(pitch(0), 539 * 97_271 / 102_400);
        assert_eq!(pitch(191), 1017 * 97_271 / 25);
    }

    #[test]
    fn the_narrowed_tables_keep_minibaes_values() {
        // fractionalPitchTable's ends and a middle entry, expDecayLookup's first and last, the velocity curve's ends
        assert_eq!((fine(0), fine(64), fine(127)), (65_536, 67_456, 69_402));
        assert_eq!((DECAY[0], DECAY[319]), (45_000, 65_504));
        assert_eq!((VELOCITY[0], VELOCITY[127]), (252, 0));
    }
}
