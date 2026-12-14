// SPDX-License-Identifier: MPL-2.0

//! The UPP8M v3 dies' ids as the boards had them before their correction, so that snapshots saved by earlier versions
//! keep restoring ([`DIE_IDS`]).
//!
//! Up to 0.4.3 the v3.01B2 die answered 0x1130 and the v3.5 dies 0x1131. The releases' accepted-id lists give the pair
//! the other way round, and the descriptors now do. A snapshot carries the id its die answered (the DSPMIF's build
//! fact) and, for a board outside the reference set, the configuration hash of the machine digest it was pinned at
//! ([`crate::machine_config_id`]). A session restores such a snapshot with the id it was saved with, for that session
//! alone (`ngfxe-emu-session`'s `die_ids`); a fresh start answers the corrected id. Nothing here enters a descriptor,
//! a digest or a key.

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
            .filter(|b| b.nodes.iter().any(|n| n.silicon.id.starts_with("upp8m-v3")))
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
}
