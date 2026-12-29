// SPDX-License-Identifier: MPL-2.0

//! The UPP8M v3 dies' ids as the boards had them before their correction ([`DIE_IDS`]), and the configuration hashes of
//! the boards whose view became the whole glass ([`VIEWS`]), whose RF part gained its receive delay ([`RX_DELAYS`]) or that
//! gained facts after their phones were first kept ([`KEPT`]), so that snapshots saved by earlier versions keep restoring.
//!
//! Up to 0.4.3 the v3.01B2 die answered 0x1130 and the v3.5 dies 0x1131. The releases' accepted-id lists give the pair
//! the other way round, and the descriptors now do. A snapshot carries the id its die answered (the DSPMIF's build
//! fact) and, for a board outside the reference set, the configuration hash of the machine digest it was pinned at
//! ([`crate::machine_config_id`]). A session restores such a snapshot with the id it was saved with, for that session
//! alone (`ngfxe-emu-session`'s `die_ids`); a fresh start answers the corrected id.
//!
//! Up to 0.4.4 the colour phones showed the 128 x 128 frame window of their 130 x 130 glass; they now show the whole
//! glass. The view is in the machine digest, so a board outside the reference set has another configuration hash
//! since; a snapshot carries the one from before, and restores under it (the session's same second try). The view a
//! snapshot was saved with is not held to the board's (`ngfxe-part-display`'s `lcd` section).
//!
//! Up to 0.4.5 the 8310's HAGAR 5 named no receive delay; it now does, so its board has another configuration hash
//! since, and a 0.4.5 snapshot restores under the one from before by the same second try. The delay line's section is
//! optional (`ngfxe-node-upp`), so a snapshot without it restores with the line empty.
//!
//! The 9500's board and the 7710's gain facts while their phones are kept already: each digest a phone of theirs may
//! carry has a line, and what the board gains loads in such a phone as after a reset.
//!
//! A board's hash may move more than once, and its phones may have been kept before each move: [`digests_before`] gives
//! every digest the tables have of it. Nothing here enters a descriptor, a digest or a key.

use ngfxe_desc::Board;
use ngfxe_digest::fnv::fnv1a64_of;

/// A board whose die answered the other id of the v3 pair before the correction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DieIdBefore {
    /// The board's id.
    pub board: &'static str,
    /// The id its die answers now: its descriptor's.
    pub now: u16,
    /// The id it answered before: the pair's other.
    pub before: u16,
    /// Its machine digest as pinned before (`machine-digests.tsv`); `None` for a reference board, whose configuration
    /// id carries none.
    pub digest_before: Option<u64>,
}

/// Every board on a UPP8M v3 die, in the catalogue's order: the 6220's three, the 3220's and the 5140's.
pub const DIE_IDS: [DieIdBefore; 5] = [
    DieIdBefore {
        board: "rh20-0901",
        now: 0x1131,
        before: 0x1130,
        digest_before: None,
    },
    DieIdBefore {
        board: "rh20-0910",
        now: 0x1130,
        before: 0x1131,
        digest_before: None,
    },
    DieIdBefore {
        board: "rh20-0913",
        now: 0x1130,
        before: 0x1131,
        digest_before: None,
    },
    DieIdBefore {
        board: "rh37-6253",
        now: 0x1130,
        before: 0x1131,
        digest_before: Some(0x25f2_271a_4c54_f544),
    },
    DieIdBefore {
        board: "npl5-r1",
        now: 0x1130,
        before: 0x1131,
        digest_before: Some(0xe239_1270_cac5_67b9),
    },
];

/// The entry of `board_id`, when its die answered the other id before the correction.
#[must_use]
pub fn die_id_before(board_id: &str) -> Option<&'static DieIdBefore> {
    DIE_IDS.iter().find(|d| d.board == board_id)
}

impl DieIdBefore {
    /// The pair's other id to `id`: the id before for the id now, and the id now for the id before; `None` for an id
    /// of neither.
    #[must_use]
    pub fn other(&self, id: u16) -> Option<u16> {
        if id == self.now {
            Some(self.before)
        } else if id == self.before {
            Some(self.now)
        } else {
            None
        }
    }

    /// The configuration hash `board`, this entry's, had before the correction: its configuration id with the digest
    /// it was pinned at then. A reference board's is its hash now.
    #[must_use]
    pub fn config_hash_before(&self, board: &Board) -> u64 {
        fnv1a64_of(crate::hash::config_id_with(board, self.digest_before).as_bytes())
    }
}

/// A digest a board outside the reference set had before a correction moved its configuration hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DigestBefore {
    /// The board's id.
    pub board: &'static str,
    /// Its machine digest as pinned before (`machine-digests.tsv`).
    pub digest_before: u64,
}

/// Every board outside the reference set whose view became the whole glass: the 3220's, the 5140's and the 7250i's
/// three. Its digest before has the 128 x 128 frame window as its view. The reference boards' configuration ids carry no
/// digest, so theirs did not move.
pub const VIEWS: [DigestBefore; 5] = [
    DigestBefore {
        board: "rh37-6253",
        digest_before: 0x272b_d873_4055_2bf5,
    },
    DigestBefore {
        board: "npl5-r1",
        digest_before: 0xd6f4_193b_32de_1b30,
    },
    DigestBefore {
        board: "nhl4jx-1040",
        digest_before: 0x38b5_2004_dc28_e834,
    },
    DigestBefore {
        board: "nhl4jx-1455",
        digest_before: 0x856a_c2a5_4068_5c15,
    },
    DigestBefore {
        board: "nhl4jx-1465",
        digest_before: 0x6adc_6b4e_2ec8_e872,
    },
];

/// The entry of `board_id`, when its configuration hash moved with its view.
#[must_use]
pub fn view_before(board_id: &str) -> Option<&'static DigestBefore> {
    VIEWS.iter().find(|v| v.board == board_id)
}

/// Every board whose configuration hash moved when its RF part gained its receive delay after 0.4.5: the 8310's, its
/// HAGAR 5 (`ngfxe-parts`' rf.rs). Its digest before is 0.4.5's, so a snapshot 0.4.5 saved of the 8310 restores.
pub const RX_DELAYS: [DigestBefore; 1] = [DigestBefore {
    board: "nhm7-0801",
    digest_before: 0x4b2c_e554_041e_7cda,
}];

/// The entry of `board_id`, when its configuration hash moved with its RF part's receive delay.
#[must_use]
pub fn rx_delay_before(board_id: &str) -> Option<&'static DigestBefore> {
    RX_DELAYS.iter().find(|v| v.board == board_id)
}

/// Each digest a board was used with before it gained facts, the oldest first. The 9500's: before its modem's boot ROM
/// had a time of its own after a reset, and before its board had its Bluetooth chip, its infrared transceiver and its
/// USB connector. The 7710's: before its radio was wired to its codec.
pub const KEPT: &[DigestBefore] = &[
    DigestBefore {
        board: "ra2-r1",
        digest_before: 0x405b_62e6_3760_20c6,
    },
    #[cfg(feature = "upp-omap1")]
    DigestBefore {
        board: "rm12-r1",
        digest_before: 0x1685_796d_1ea8_f7fc,
    },
];

/// The tables of the corrections above that keep the die as it is.
const DIGESTS: [&[DigestBefore]; 3] = [&VIEWS, &RX_DELAYS, KEPT];

/// The digests `board_id` had before, one for each time such a correction moved its configuration hash: its view
/// ([`VIEWS`]), its RF part's receive delay ([`RX_DELAYS`]) or the facts it gained ([`KEPT`]). None for a board whose
/// hash never moved.
pub fn digests_before(board_id: &str) -> impl Iterator<Item = &'static DigestBefore> {
    DIGESTS.into_iter().flatten().filter(move |v| v.board == board_id)
}

impl DigestBefore {
    /// The configuration hash `board`, this entry's, had before the correction: its configuration id with the digest it
    /// was pinned at then.
    #[must_use]
    pub fn config_hash_before(&self, board: &Board) -> u64 {
        fnv1a64_of(crate::hash::config_id_with(board, Some(self.digest_before)).as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::{CATALOGUE, machine_config_hash, pinned_digest};

    /// The configuration hashes the 0.4.2 build wrote into its snapshots of the 3220 (RH-37 06.22) and the 5140 (NPL-5
    /// 03.17), read from their headers.
    const SAVED_BY_0_4_2: [(&str, u64); 2] = [("rh37-6253", 0xe33e_254f_b454_9943), ("npl5-r1", 0x523a_f4c0_0484_8cb5)];

    #[test]
    fn the_five_are_every_board_on_a_v3_die() {
        let mut on_v3: Vec<&str> = CATALOGUE
            .boards()
            // a two-node phone's modem has the die too, and no snapshot from before the correction
            .filter(|b| b.nodes.len() == 1 && b.nodes.iter().any(|n| n.silicon.id.starts_with("upp8m-v3")))
            .map(|b| b.id)
            .collect();
        on_v3.sort_unstable();
        on_v3.dedup();
        let mut listed: Vec<&str> = DIE_IDS.iter().map(|d| d.board).collect();
        listed.sort_unstable();
        assert_eq!(on_v3, listed);
    }

    #[test]
    fn each_answers_the_pairs_other_id_now() {
        for d in DIE_IDS {
            let board = CATALOGUE.board(d.board).unwrap();
            let id = board.nodes[0].silicon.upp().and_then(|f| f.asic_id.value());
            assert_eq!(id, Some(d.now), "{}: the descriptor's id", d.board);
            let mut pair = [d.now, d.before];
            pair.sort_unstable();
            assert_eq!(pair, [0x1130, 0x1131], "{}", d.board);
            assert_eq!(
                (d.other(d.now), d.other(d.before), d.other(0x1135)),
                (Some(d.before), Some(d.now), None)
            );
        }
    }

    #[test]
    fn the_hashes_before_are_those_earlier_snapshots_carry() {
        for d in DIE_IDS {
            let board = CATALOGUE.board(d.board).unwrap();
            match d.digest_before {
                None => {
                    assert!(crate::is_reference(d.board), "{}", d.board);
                    assert_eq!(d.config_hash_before(board), machine_config_hash(board), "{}", d.board);
                }
                Some(before) => {
                    assert_ne!(pinned_digest(d.board), Some(before), "{}: re-pinned since", d.board);
                    let (_, saved) = SAVED_BY_0_4_2.iter().find(|(b, _)| *b == d.board).unwrap();
                    assert_eq!(d.config_hash_before(board), *saved, "{}", d.board);
                    assert_ne!(machine_config_hash(board), *saved, "{}", d.board);
                }
            }
        }
        assert_eq!(die_id_before("rm37"), None);
        assert_eq!(die_id_before("npl5-r1").map(|d| d.before), Some(0x1131));
    }

    /// The configuration hash the 7250i's snapshots carried from 0.4.0 to 0.4.4 (NHL-4JX 5.41, its die on
    /// nhl4jx-1040), read from a header.
    const SAVED_7250I: u64 = 0x9602_71d1_52a7_1475;

    /// The boards outside the reference set that no release had before they showed the whole glass, so that no snapshot
    /// of theirs carries another view: the 9500's (its cover display; where its family is registered), the 3100's and
    /// the 6020's.
    const FIRST_ON_THE_GLASS: [&str; 3] = ["ra2-r1", "rh19-2701", "rm30-r1"];

    #[test]
    fn the_views_are_every_board_outside_the_reference_set_on_the_glass() {
        let mut on_glass: Vec<&str> = CATALOGUE
            .boards()
            .filter(|b| !crate::is_reference(b.id))
            .filter(|b| {
                b.ui_node.roles().any(|(_, role)| match role {
                    ngfxe_desc::Role::Display { view: Some(v) } => v
                        .value()
                        .is_some_and(|v| (v.org_row, v.org_col, v.rows, v.cols) == (1, 1, 130, 130)),
                    _ => false,
                })
            })
            .map(|b| b.id)
            .collect();
        on_glass.sort_unstable();
        on_glass.dedup();
        let mut listed: Vec<&str> = VIEWS
            .iter()
            .map(|v| v.board)
            .chain(FIRST_ON_THE_GLASS)
            .filter(|b| *b != "ra2-r1" || CATALOGUE.board(b).is_some())
            .collect();
        listed.sort_unstable();
        assert_eq!(on_glass, listed);
    }

    #[test]
    fn the_hashes_before_the_glass_are_those_earlier_snapshots_carry() {
        for v in VIEWS {
            let board = CATALOGUE.board(v.board).unwrap();
            assert_ne!(
                pinned_digest(v.board),
                Some(v.digest_before),
                "{}: re-pinned since",
                v.board
            );
            assert_ne!(v.config_hash_before(board), machine_config_hash(board), "{}", v.board);
        }
        let b = CATALOGUE.board("nhl4jx-1040").unwrap();
        assert_eq!(view_before("nhl4jx-1040").unwrap().config_hash_before(b), SAVED_7250I);
        // the 3220's and the 5140's hashes before the glass are 0.4.4's, after their dies' correction: not 0.4.2's
        for d in DIE_IDS.iter().filter(|d| d.digest_before.is_some()) {
            let board = CATALOGUE.board(d.board).unwrap();
            let v = view_before(d.board).unwrap();
            assert_ne!(v.config_hash_before(board), d.config_hash_before(board), "{}", d.board);
        }
        assert_eq!(view_before("rh20-0901"), None);
        assert_eq!(view_before("rm37"), None);
    }

    /// The configuration hash 0.4.5 wrote into its snapshots of the 8310 (NHM-7 06.20 on nhm7-0801), read from the
    /// header of one the 0.4.5 command line (be74d24663) wrote.
    const SAVED_8310_BY_0_4_5: u64 = 0xfb00_3682_cd8d_5df9;

    #[test]
    fn the_hash_before_the_receive_delay_is_the_one_0_4_5_snapshots_carry() {
        for v in RX_DELAYS {
            let board = CATALOGUE.board(v.board).unwrap();
            assert_ne!(
                pinned_digest(v.board),
                Some(v.digest_before),
                "{}: re-pinned since",
                v.board
            );
            let delays = board
                .nodes
                .iter()
                .flat_map(|n| n.parts.iter())
                .flat_map(|p| p.fit.parts())
                .filter(|p| matches!(p, ngfxe_desc::PartRef::Rf(r) if r.rx_delay.is_some()))
                .count();
            assert_eq!(delays, 1, "{}: its RF part names a receive delay", v.board);
            assert!(digests_before(v.board).eq([&v]), "{}", v.board);
        }
        let b = CATALOGUE.board("nhm7-0801").unwrap();
        assert_eq!(
            rx_delay_before("nhm7-0801").unwrap().config_hash_before(b),
            SAVED_8310_BY_0_4_5
        );
        assert_ne!(machine_config_hash(b), SAVED_8310_BY_0_4_5);
        assert!(digests_before("nhl4jx-1040").eq(view_before("nhl4jx-1040")));
        assert_eq!(digests_before("rh19-2701").next(), None);
    }

    /// Each entry is a snapshot's own way in: another hash than the board has now, and than its other entries give.
    #[test]
    fn a_boards_digests_before_differ_from_todays_and_from_each_other() {
        for v in DIGESTS.into_iter().flatten() {
            assert!(!crate::is_reference(v.board), "{}: its hash has no digest", v.board);
            let same = digests_before(v.board).filter(|o| o.digest_before == v.digest_before);
            assert_eq!(same.count(), 1, "{}", v.board);
            // a board of a family this build is without has no hash here
            if let Some(board) = CATALOGUE.board(v.board) {
                assert_ne!(v.config_hash_before(board), machine_config_hash(board), "{}", v.board);
            }
        }
    }
}
