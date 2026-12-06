// SPDX-License-Identifier: MPL-2.0

//! GSM TDMA arithmetic of 3GPP TS 45.002 and TS 45.010, in fixed-width integers whose wraps are kept (each function
//! names its width). The handset's layer 1 (`ngfxe-dsp-hle-mdi`) and the virtual network (`ngfxe-vnet`) both use it,
//! so they agree on which block is on the air in each frame. Multiframes: 51 frames for control (combination IV on TS0
//! of the BCCH carrier, VII elsewhere), 26 for traffic (combination I: TCH/F + SACCH/T), 52 for a PDCH.

/// Frames in a hyperframe, 26 × 51 × 2048: FN runs 0 .. 2,715,647 (45.002 §4.3.3).
pub const HYPERFRAME: u32 = 2_715_648;

/// Machine ticks in one TDMA frame of 60/13 ms (4.615 ms, 45.010 §5.8), rounded to the nearest tick: 120,000 at
/// 26 MHz (u64, wrapping).
#[must_use]
pub const fn ticks_per_frame(machine_hz: u64) -> u64 {
    machine_hz.wrapping_mul(60).wrapping_add(6500) / 13000
}

/// `fn + d` modulo the hyperframe, in `[0, HYPERFRAME)` (i64 sum, truncating `%`, a negative remainder folded up).
#[must_use]
pub const fn fn_add(fn_: u32, d: i64) -> u32 {
    let r = (fn_ as i64).wrapping_add(d) % HYPERFRAME as i64;
    (if r < 0 { r + HYPERFRAME as i64 } else { r }) as u32
}

/// `a - b` modulo the hyperframe, in `[0, HYPERFRAME)`, as `a + HYPERFRAME - b` in u64 (which wraps for `b` past
/// `a + HYPERFRAME`).
#[must_use]
pub const fn fn_sub(a: u32, b: u32) -> u32 {
    ((a as u64 + HYPERFRAME as u64).wrapping_sub(b as u64) % HYPERFRAME as u64) as u32
}

/// T3' of an SCH frame, `(T3 - 1) / 10`; meaningful only at the five SCH positions. At T3 = 0 the u32 subtraction
/// wraps and the quotient truncated to a byte is `0x99`.
#[must_use]
pub const fn t3p(fn_: u32) -> u8 {
    ((fn_ % 51).wrapping_sub(1) / 10) as u8
}

/// FN from T1 = FN div 1326, T2 = FN mod 26 and T3 = FN mod 51 (45.002 §3.3.2.2):
/// `51 × ((T3 − T2) mod 26) + T3 + 1326 T1` (u32 arithmetic).
#[must_use]
pub const fn fn_from_t(t1: u32, t2: u32, t3: u32) -> u32 {
    let d = t3.wrapping_add(26).wrapping_sub(t2 % 26) % 26;
    51u32
        .wrapping_mul(d)
        .wrapping_add(t3)
        .wrapping_add(1326u32.wrapping_mul(t1))
        % HYPERFRAME
}

/// FN from the 16-bit starting-time / request-reference form (44.018 §10.5.2.38, §10.5.2.30: T1' = T1 mod 32, T3,
/// T2): the latest FN at or before `near` with that residue in the 42,432-frame (32 × 1326) cycle.
#[must_use]
pub const fn fn_from_reduced(t1p: u32, t3: u32, t2: u32, near: u32) -> u32 {
    let cyc = 42_432u32;
    let r = fn_from_t(t1p % 32, t2, t3) % cyc;
    let back = (near % cyc + cyc - r) % cyc;
    fn_sub(near, back)
}

/// What TS0 of the BCCH carrier carries in a frame: 45.002's combination IV with nine CCCH blocks (the `mf51_v_*`
/// functions are named after combination V).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum Mf51Slot {
    /// Nothing (frame 50).
    Idle = 0,
    /// A frequency-correction burst.
    Fcch,
    /// A synchronisation burst.
    Sch,
    /// The BCCH norm block, frames 2..5.
    Bcch,
    /// One of the nine CCCH blocks.
    Ccch,
}

/// First frames (mod 51) of the nine CCCH blocks (45.002 table 3).
const CCCH_START: [u8; 9] = [6, 12, 16, 22, 26, 32, 36, 42, 46];

/// First frame (mod 51) of CCCH block `blk` (0..8); 0xFF past block 8.
#[must_use]
pub const fn mf51_v_ccch_start(blk: u8) -> u8 {
    if blk < 9 { CCCH_START[blk as usize] } else { 0xFF }
}

/// What TS0 of the BCCH carrier carries in frame `fn_`, with the 4-frame block's index (CCCH 0..8; 0 for the BCCH)
/// and the frame's position in it; both 0 for a single-frame slot.
#[must_use]
pub fn mf51_v_slot(fn_: u32) -> (Mf51Slot, u8, u8) {
    let t3 = (fn_ % 51) as u8;
    if t3 == 50 {
        return (Mf51Slot::Idle, 0, 0);
    }
    if t3.is_multiple_of(10) {
        return (Mf51Slot::Fcch, 0, 0);
    }
    if t3 % 10 == 1 {
        return (Mf51Slot::Sch, 0, 0);
    }
    if (2..=5).contains(&t3) {
        return (Mf51Slot::Bcch, 0, t3 - 2);
    }
    let mut b = 0u8;
    while b < 9 {
        let s = CCCH_START[b as usize];
        if t3 >= s && t3 < s + 4 {
            return (Mf51Slot::Ccch, b, t3 - s);
        }
        b += 1;
    }
    (Mf51Slot::Idle, 0, 0)
}

/// TC of 45.002 §6.3.1.3, `(FN div 51) mod 8`: selects the System Information type in this multiframe's BCCH norm
/// block.
#[must_use]
pub const fn bcch_tc(fn_: u32) -> u8 {
    ((fn_ / 51) % 8) as u8
}

/// A block of combination VII: SDCCH/8 + SACCH/8 on one timeslot.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum DedKind {
    /// No block.
    None = 0,
    /// A subchannel's SDCCH.
    Sdcch,
    /// A subchannel's SACCH.
    Sacch,
}

/// The downlink block that frame `fn_` ends on this timeslot, and its subchannel; `(DedKind::None, 0)` otherwise.
/// SACCH/8 subchannels 0..3 end in even multiframes and 4..7 in odd ones (the 102-frame cycle).
#[must_use]
pub fn sdcch8_dl_block_end(fn_: u32) -> (DedKind, u8) {
    let t3 = (fn_ % 51) as u8;
    let odd = ((fn_ / 51) % 2) as u8;
    if t3 <= 31 && t3 % 4 == 3 {
        return (DedKind::Sdcch, t3 / 4);
    }
    if (35..=47).contains(&t3) && t3 % 4 == 3 {
        return (DedKind::Sacch, (t3 - 35) / 4 + 4 * odd);
    }
    (DedKind::None, 0)
}

/// The uplink block that frame `fn_` starts, and its subchannel (combination VII's 15-frame uplink offset, 45.002
/// table 3); `(DedKind::None, 0)` otherwise.
#[must_use]
pub fn sdcch8_ul_block_start(fn_: u32) -> (DedKind, u8) {
    let t3 = (fn_ % 51) as u8;
    let odd = ((fn_ / 51) % 2) as u8;
    if (15..=43).contains(&t3) && (t3 - 15).is_multiple_of(4) {
        return (DedKind::Sdcch, (t3 - 15) / 4);
    }
    if t3 == 47 {
        return (DedKind::Sacch, 4 * odd);
    }
    if t3 <= 8 && t3.is_multiple_of(4) {
        // SACCH/8 1..3 (5..7) start in the next multiframe and take the previous one's parity.
        return (DedKind::Sacch, 1 + t3 / 4 + 4 * (odd ^ 1));
    }
    (DedKind::None, 0)
}

/// The first frame of the TCH/F traffic block that frame `fn_` completes, if any. Blocks of four frames start at
/// FN mod 26 = 0, 4, 8, 13, 17 and 21.
#[must_use]
pub fn tchf_block_end(fn_: u32) -> Option<u32> {
    let f26 = fn_ % 26;
    if !matches!(f26, 3 | 7 | 11 | 16 | 20 | 24) {
        return None;
    }
    Some(fn_add(fn_, -3))
}

/// Whether frame `fn_` starts a TCH/F traffic block.
#[must_use]
pub const fn tchf_block_start(fn_: u32) -> bool {
    matches!(fn_ % 26, 0 | 4 | 8 | 13 | 17 | 21)
}

/// The first frame of the SACCH/TF block that frame `fn_` completes on timeslot `tn`, if any. Its four bursts are 26
/// frames apart, the first at FN mod 104 = 12 + 13 TN (mod 104) (45.002 §7 table 1).
#[must_use]
pub fn tchf_sacch_end(fn_: u32, tn: u8) -> Option<u32> {
    let b0 = (12 + 13 * (u32::from(tn) & 7)) % 104;
    if fn_ % 104 != (b0 + 78) % 104 {
        return None;
    }
    Some(fn_add(fn_, -78))
}

/// Last frames (mod 52) of the PDCH's radio blocks B0..B11.
const PDCH_END: [u8; 12] = [3, 7, 11, 16, 20, 24, 29, 33, 37, 42, 46, 50];

/// The number (0..11) and first frame of the PDCH radio block that frame `fn_` completes, if any. Twelve blocks of
/// four frames start at FN mod 52 = 0, 4, 8, 13, 17, 21, 26, 30, 34, 39, 43 and 47; frames 12 and 38 carry the PTCCH,
/// 25 and 51 are idle (45.002 §6.3.2.2).
#[must_use]
pub fn pdch_block_end(fn_: u32) -> Option<(u8, u32)> {
    let f52 = fn_ % 52;
    for (b, &end) in PDCH_END.iter().enumerate() {
        if u32::from(end) == f52 {
            return Some((b as u8, fn_add(fn_, -3)));
        }
    }
    None
}

/// Whether frame `fn_` starts a PDCH radio block: three frames before a block end of [`pdch_block_end`] (45.002
/// §6.3.2.2).
#[must_use]
pub fn pdch_block_start(fn_: u32) -> bool {
    let f52 = fn_ % 52;
    PDCH_END.iter().any(|&end| u32::from(end) - 3 == f52)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frame arithmetic on reference cases worked from 45.002 (§3.3.2.2 T1/T2/T3, §6 multiframes).
    #[test]
    fn tdma_reference_cases() {
        // FN 225: T1 0, T2 17, T3 21 (an SCH frame); FN 2999: T1 2, T2 9, T3 41.
        assert_eq!(fn_from_t(0, 225 % 26, 225 % 51), 225);
        assert_eq!(fn_from_t(2999 / 1326, 2999 % 26, 2999 % 51), 2999);
        assert_eq!(fn_from_t(2047, 2_715_647 % 26, 2_715_647 % 51), 2_715_647);
        let rach = 575u32;
        assert_eq!(fn_from_reduced(rach / 1326 % 32, rach % 51, rach % 26, 700), 575);
        assert_eq!(fn_sub(3, 5), HYPERFRAME - 2);
        assert_eq!(ticks_per_frame(26_000_000), 120_000);

        assert_eq!(mf51_v_slot(0), (Mf51Slot::Fcch, 0, 0));
        assert_eq!(mf51_v_slot(41), (Mf51Slot::Sch, 0, 0));
        assert_eq!(mf51_v_slot(5), (Mf51Slot::Bcch, 0, 3));
        assert_eq!(mf51_v_slot(39), (Mf51Slot::Ccch, 6, 3));
        assert_eq!(mf51_v_slot(50), (Mf51Slot::Idle, 0, 0));
        assert_eq!(mf51_v_ccch_start(8), 46);

        assert_eq!(sdcch8_dl_block_end(3), (DedKind::Sdcch, 0));
        assert_eq!(sdcch8_dl_block_end(31), (DedKind::Sdcch, 7));
        assert_eq!(sdcch8_dl_block_end(35), (DedKind::Sacch, 0));
        assert_eq!(sdcch8_dl_block_end(51 + 35), (DedKind::Sacch, 4));
        assert_eq!(sdcch8_dl_block_end(49).0, DedKind::None);
        assert_eq!(sdcch8_ul_block_start(15), (DedKind::Sdcch, 0));
        assert_eq!(sdcch8_ul_block_start(43), (DedKind::Sdcch, 7));
        assert_eq!(sdcch8_ul_block_start(47), (DedKind::Sacch, 0));
        assert_eq!(sdcch8_ul_block_start(51 + 4), (DedKind::Sacch, 2));

        // Combination I: six traffic blocks per 26-multiframe, none across 12/25; the SACCH/TF of TN 2 starts at
        // FN mod 104 = 38 and ends 78 frames later.
        let mut blocks = 0u32;
        for f in 0..26u32 {
            if let Some(first) = tchf_block_end(f + 26) {
                blocks += 1;
                assert!(tchf_block_start(first));
                assert!(first % 26 != 12 && first % 26 != 25);
            }
        }
        assert_eq!(blocks, 6);
        assert_eq!(tchf_sacch_end(104 + 12, 2), Some(38));
        assert_eq!(tchf_sacch_end(104 + 12, 0), None);
    }

    /// A frame that ends or starts no block returns none, with subchannel, index and position 0.
    #[test]
    fn a_frame_with_no_block_answers_none() {
        assert_eq!(sdcch8_dl_block_end(49), (DedKind::None, 0));
        assert_eq!(sdcch8_ul_block_start(49), (DedKind::None, 0));
        assert_eq!(tchf_block_end(12), None);
        assert_eq!(tchf_sacch_end(0, 0), None);
        assert_eq!(pdch_block_end(12), None);
        assert_eq!(mf51_v_slot(0), (Mf51Slot::Fcch, 0, 0));
    }

    /// The kept wraps: `fn_add` folds a negative sum up, `fn_sub` wraps in u64, `t3p` wraps at T3 = 0.
    #[test]
    fn arithmetic_wraps_at_the_edges() {
        assert_eq!(fn_add(0, -1), HYPERFRAME - 1);
        assert_eq!(fn_add(HYPERFRAME - 1, 1), 0);
        assert_eq!(fn_add(5, -(i64::from(HYPERFRAME) * 3)), 5);
        // b past a + HYPERFRAME: the u64 sum wraps before the modulo (2^64 - 4,292,251,647 mod 2,715,648)
        assert_eq!(fn_sub(0, u32::MAX), 1_253_377);
        // (0 - 1) / 10 in u32 = 429496729, truncated to a byte: 0x99
        assert_eq!(t3p(0), 0x99);
        assert_eq!(t3p(41), 4);
        assert_eq!(pdch_block_end(50), Some((11, 47)));
        assert_eq!(pdch_block_end(3), Some((0, 0)));
        assert_eq!(pdch_block_end(52 + 3), Some((0, 52)));
        assert_eq!(bcch_tc(51 * 12), 4);
    }

    /// The PDCH's twelve blocks start at the frames 45.002 §6.3.2.2 lists, three frames before each end
    /// `pdch_block_end` finds, in every multiframe.
    #[test]
    fn the_blocks_of_the_52_multiframe_start_where_they_end_less_three() {
        let starts: alloc::vec::Vec<u32> = (0..52).filter(|&f| pdch_block_start(f)).collect();
        assert_eq!(starts, [0, 4, 8, 13, 17, 21, 26, 30, 34, 39, 43, 47]);
        for f in 0..52 * 3 {
            assert_eq!(
                pdch_block_start(f),
                pdch_block_end(f + 3).is_some_and(|(_, first)| first == f),
                "frame {f}"
            );
        }
    }
}
