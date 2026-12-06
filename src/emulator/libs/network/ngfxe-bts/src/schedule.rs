// SPDX-License-Identifier: MPL-2.0

//! Which logical channel each timeslot of the BCCH carrier carries in each TDMA frame, both ways: 3GPP TS 45.002
//! clause 7 (Tables 1 and 3) and §6.3.2.2, for the cell's channel combinations (§6.4.1).
//!
//! | TN | Combination | Downlink | Uplink |
//! |---|---|---|---|
//! | 0 | IV: FCCH + SCH + BCCH + CCCH | 51-multiframe: FCCH at T3 = 0, 10, 20, 30, 40, SCH one frame later, BCCH at 2–5, nine CCCH blocks, 50 idle | RACH in every frame |
//! | `sdcch_tn` | VII: SDCCH/8 + SACCH/C8 | D0–D7 at 0–31, the SACCH/C8 of subchannels 0–3 (even multiframes) or 4–7 (odd) at 32–47, 48–50 idle | the downlink 15 frames later |
//! | `tch_tn` | I: TCH/F + FACCH/F + SACCH/TF | 26-multiframe: traffic in 0–11 and 13–24; SACCH/TF in 12 (even TN) or 25 (odd), its four bursts 26 frames apart from FN mod 104 = 12 + 13·TN; the other of 12 and 25 idle | the same frames |
//! | `pdch_tn` (GPRS) | XIII: PDTCH/F + PACCH/F + PTCCH/F | 52-multiframe: B0–B11 of four frames, PTCCH at 12 and 38, 25 and 51 idle | the same frames |
//! | the others | none | a dummy burst in every frame (the BCCH carrier is always on) | — |
//!
//! TS0 is **combination IV**: SI 3's CCCH_CONF 000 means one CCCH not combined with SDCCHs (44.018 §10.5.2.11), so
//! nine CCCH blocks follow the BCCH (`ngfxe_gsm::tdma`'s `mf51_v_*` name combination V's layout, whose SDCCH/4 would
//! take six of them) \[D\]. A traffic group is the four bursts in which one TCH/F block begins (its even bits) and the
//! one before ends (45.003 §3.1.3's diagonal interleaving over eight bursts), at [`TRAFFIC_GROUPS`].
//!
//! Computed from each combination's structure; `ngfxe-vnet`'s `tests/air_schedule.rs` checks the functions frame by
//! frame against tables typed from the clause.

use ngfxe_gsm::tdma;
use ngfxe_um::UmChan;

/// A channel combination of 45.002 §6.4.1, as this cell lays out its BCCH carrier.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Combination {
    /// IV: FCCH + SCH + BCCH + CCCH (TS0).
    Iv,
    /// VII: SDCCH/8 + SACCH/C8.
    Vii,
    /// I: TCH/F + FACCH/F + SACCH/TF.
    I,
    /// XIII: PDTCH/F + PACCH/F + PTCCH/F.
    Xiii,
    /// Nothing but dummy bursts.
    None,
}

/// What a timeslot of the downlink carries in a frame.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Down {
    /// A frequency correction burst.
    Fcch,
    /// A synchronization burst.
    Sch,
    /// Burst `pos` (0..=3) of block `sub` (a subchannel, CCCH block or radio block) of `chan`, begun in frame `first`.
    Block {
        /// The logical channel.
        chan: UmChan,
        /// The subchannel or block number (as [`UmChan`] reads it).
        sub: u8,
        /// The burst's place in the block.
        pos: u8,
        /// The frame of the block's first burst.
        first: u32,
    },
    /// Burst `pos` (0..=3) of a TCH/F traffic group whose first burst is in frame `first`.
    Traffic {
        /// The burst's place in the group.
        pos: u8,
        /// The group's first frame.
        first: u32,
    },
    /// A PTCCH/D frame (packet timing advance), which this network does not send.
    Ptcch,
    /// Nothing is scheduled.
    Idle,
}

/// What a timeslot of the uplink carries in a frame.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Up {
    /// A random access slot: an access burst may come.
    Rach,
    /// Burst `pos` (0..=3) of block `sub` of `chan`, begun in frame `first`.
    Block {
        /// The logical channel.
        chan: UmChan,
        /// The subchannel or block number.
        sub: u8,
        /// The burst's place in the block.
        pos: u8,
        /// The frame of the block's first burst.
        first: u32,
    },
    /// Burst `pos` (0..=3) of a TCH/F traffic group whose first burst is in frame `first`.
    Traffic {
        /// The burst's place in the group.
        pos: u8,
        /// The group's first frame.
        first: u32,
    },
    /// A PTCCH/U frame: access bursts for the timing advance, which this network does not take.
    Ptcch,
    /// Nothing is scheduled.
    Idle,
}

/// The first frame (FN mod 26) of each TCH/F traffic group, where a block begins (45.002 Table 1).
pub const TRAFFIC_GROUPS: [u8; 6] = [0, 4, 8, 13, 17, 21];

/// FN mod 104 of the first SACCH/TF burst of the TCH/F on `tn`: 12 + 13·TN (45.002 clause 7 Table 1); its four bursts
/// are 26 frames apart.
#[must_use]
const fn sacch_tf_start(tn: u8) -> u32 {
    (12 + 13 * (tn as u32 & 7)) % 104
}

/// The place of traffic frame `f26` (FN mod 26, not 12 or 25) in its group.
const fn traffic_pos(f26: u32) -> u8 {
    let mut g = TRAFFIC_GROUPS.len();
    while g > 0 {
        g -= 1;
        if TRAFFIC_GROUPS[g] as u32 <= f26 {
            return (f26 - TRAFFIC_GROUPS[g] as u32) as u8;
        }
    }
    0
}

/// `fn_` less `back` frames, modulo the hyperframe.
fn back(fn_: u32, back: u32) -> u32 {
    tdma::fn_add(fn_, -i64::from(back))
}

/// Combination VII's downlink in frame `fn_` (channel, subchannel, burst place), or `None` in an idle frame. The
/// uplink is the downlink 15 frames earlier.
fn vii_down(fn_: u32) -> Option<(UmChan, u8, u8)> {
    let t3 = fn_ % 51;
    let odd = ((fn_ / 51) % 2) as u8;
    let pos = (t3 % 4) as u8;
    if t3 < 32 {
        Some((UmChan::Sdcch, (t3 / 4) as u8, pos))
    } else if t3 < 48 {
        Some((UmChan::Sacch, ((t3 - 32) / 4) as u8 + 4 * odd, pos))
    } else {
        None
    }
}

/// Combination I's frame `fn_` on `tn`, either way.
fn i_frame(tn: u8, fn_: u32) -> Option<(UmChan, u8, u32)> {
    let f26 = fn_ % 26;
    let sacch_f26 = if tn.is_multiple_of(2) { 12 } else { 25 };
    if f26 == sacch_f26 {
        let pos = ((fn_ % 104 + 104 - sacch_tf_start(tn)) % 104 / 26) as u8;
        return Some((UmChan::Sacch, pos, back(fn_, 26 * u32::from(pos))));
    }
    if f26 == 12 || f26 == 25 {
        return None; // the idle frame
    }
    let pos = traffic_pos(f26);
    Some((UmChan::Facch, pos, back(fn_, u32::from(pos))))
}

/// Combination XIII's frame `fn_`: a radio block's burst, the PTCCH (`Some(None)`), or idle (`None`).
fn xiii_frame(fn_: u32) -> Option<Option<(u8, u8)>> {
    let f52 = fn_ % 52;
    let (q, r) = (f52 / 13, f52 % 13);
    if r == 12 {
        return if q % 2 == 0 { Some(None) } else { None };
    }
    Some(Some(((3 * q + r / 4) as u8, (r % 4) as u8)))
}

/// What timeslot `tn`, laid out as `comb`, carries downlink in frame `fn_`.
#[must_use]
pub fn down(comb: Combination, tn: u8, fn_: u32) -> Down {
    match comb {
        Combination::Iv => {
            let t3 = fn_ % 51;
            if t3 == 50 {
                return Down::Idle;
            }
            let (g, r) = ((t3 / 10) as u8, (t3 % 10) as u8);
            let (chan, sub, pos) = match r {
                0 => return Down::Fcch,
                1 => return Down::Sch,
                2..=5 if g == 0 => (UmChan::Bcch, 0, r - 2),
                2..=5 => (UmChan::Ccch, 2 * g - 1, r - 2),
                _ => (UmChan::Ccch, 2 * g, r - 6),
            };
            Down::Block {
                chan,
                sub,
                pos,
                first: back(fn_, u32::from(pos)),
            }
        }
        Combination::Vii => match vii_down(fn_) {
            None => Down::Idle,
            Some((chan, sub, pos)) => Down::Block {
                chan,
                sub,
                pos,
                first: back(fn_, u32::from(pos)),
            },
        },
        Combination::I => match i_frame(tn, fn_) {
            None => Down::Idle,
            Some((UmChan::Sacch, pos, first)) => Down::Block {
                chan: UmChan::Sacch,
                sub: 0,
                pos,
                first,
            },
            Some((_, pos, first)) => Down::Traffic { pos, first },
        },
        Combination::Xiii => match xiii_frame(fn_) {
            None => Down::Idle,
            Some(None) => Down::Ptcch,
            Some(Some((blk, pos))) => Down::Block {
                chan: UmChan::Pdch,
                sub: blk,
                pos,
                first: back(fn_, u32::from(pos)),
            },
        },
        Combination::None => Down::Idle,
    }
}

/// What timeslot `tn`, laid out as `comb`, carries uplink in frame `fn_`.
#[must_use]
pub fn up(comb: Combination, tn: u8, fn_: u32) -> Up {
    match comb {
        Combination::Iv => Up::Rach,
        Combination::Vii => match vii_down(back(fn_, 15)) {
            None => Up::Idle,
            Some((chan, sub, pos)) => Up::Block {
                chan,
                sub,
                pos,
                first: back(fn_, u32::from(pos)),
            },
        },
        Combination::I => match i_frame(tn, fn_) {
            None => Up::Idle,
            Some((UmChan::Sacch, pos, first)) => Up::Block {
                chan: UmChan::Sacch,
                sub: 0,
                pos,
                first,
            },
            Some((_, pos, first)) => Up::Traffic { pos, first },
        },
        Combination::Xiii => match xiii_frame(fn_) {
            None => Up::Idle,
            Some(None) => Up::Ptcch,
            Some(Some((blk, pos))) => Up::Block {
                chan: UmChan::Pdch,
                sub: blk,
                pos,
                first: back(fn_, u32::from(pos)),
            },
        },
        Combination::None => Up::Idle,
    }
}

/// The frame of the last burst of a block begun in `first`: three frames on for four consecutive bursts, 78 for a
/// SACCH/TF block.
#[must_use]
pub fn last_frame(comb: Combination, chan: UmChan, first: u32) -> u32 {
    let span = if comb == Combination::I && chan == UmChan::Sacch {
        78
    } else {
        3
    };
    tdma::fn_add(first, span)
}

/// The index of the TCH/F traffic group begun in frame `first` (FN mod 26 one of [`TRAFFIC_GROUPS`]), counted from
/// the hyperframe's frame 0, six a 26-multiframe.
#[must_use]
pub fn group_index(first: u32) -> u32 {
    6 * (first / 26) + group_in_mf(first % 26)
}

/// The group (0..5) that begins at FN mod 26 = `f26`.
const fn group_in_mf(f26: u32) -> u32 {
    let mut g = 0;
    while g < TRAFFIC_GROUPS.len() {
        if TRAFFIC_GROUPS[g] as u32 == f26 {
            return g as u32;
        }
        g += 1;
    }
    0
}

/// Traffic groups in a hyperframe (26 divides it).
pub const GROUPS: u32 = tdma::HYPERFRAME / 26 * 6;
