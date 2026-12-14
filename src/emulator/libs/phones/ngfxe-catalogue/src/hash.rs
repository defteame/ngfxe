// SPDX-License-Identifier: MPL-2.0

//! The machine configuration hash: FNV-1a-64 (`docs/formats/hash-folds.md#fnv-1a-64-over-bytes`, `ngfxe_digest::fnv`)
//! over `"<board>+<silicon>+<companion>"`, with any further node's or companion's id appended and, for a board outside
//! the reference set, `#` and its pinned machine digest. Snapshots and traces carry it, and a snapshot refuses to
//! restore into a machine whose hash differs, so the descriptor ids must stay byte-identical to the recorded ones.

use alloc::string::String;

use ngfxe_desc::Board;
use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64, fnv1a64_of};

use crate::catalogue::Catalogue;
use crate::cstr;

/// The machine digest of a board (`docs/formats/hash-folds.md#the-machine-digest`): FNV-1a-64 over the canonical
/// encoding of every machine-reaching descriptor value ([`ngfxe_desc::digest`]): its nodes, their links, its clocks,
/// bands, step and UI nodes, battery pack and the phone's draw, each value under a key the encoding names itself. No
/// Rust type, field or variant name, title, reference designator, evidence tag, citation or unknown fact's reason
/// enters it, and an absent value writes nothing, so a renamed type or an absent new field moves no board, and a
/// changed value always does.
///
/// It is pinned per board in each product folder's `machine-digests.tsv`, which reaches the catalogue through
/// `Family::machine_digests`; the catalogue's tests hold the two equal (`cargo xtask new-product <designator> --pin`
/// writes a new board's row). The pin ([`pinned_digest`]; a machine's code encodes no descriptor) is folded into the
/// configuration id ([`machine_config_id`]) and the die-cache key only for a board outside the reference set
/// ([`crate::is_reference`]): a descriptor value fixed during bring-up moves the keys once its row is re-pinned, and
/// the four reference boards keep their bytes.
///
/// **The growth rule**: grow digest-reaching types only by variants or optional fields.
pub fn machine_digest(board: &Board) -> u64 {
    struct Fnv(u64);
    impl ngfxe_desc::digest::Sink for Fnv {
        fn write(&mut self, bytes: &[u8]) {
            self.0 = fnv1a64(self.0, bytes);
        }
    }
    let mut h = Fnv(FNV1A64_OFFSET);
    ngfxe_desc::digest::encode(board, &mut h);
    h.0
}

/// The machine digest the enabled families pin for `board_id` ([`crate::Catalogue::pinned_digest`] of
/// [`crate::CATALOGUE`]), if any.
pub fn pinned_digest(board_id: &str) -> Option<u64> {
    crate::CATALOGUE.pinned_digest(board_id)
}

/// The row of `board_id` in a table of pins ([`machine_digest`]'s): `board<TAB>16 hex digits` lines, `#` comments.
pub(crate) fn pin_in(table: &str, board_id: &str) -> Option<u64> {
    table.lines().find_map(|l| {
        let (id, hex) = l.split_once('\t')?;
        (id == board_id && !l.starts_with('#'))
            .then(|| u64::from_str_radix(hex.trim(), 16).ok())
            .flatten()
    })
}

/// The string the configuration hash covers, with its board's pin from the enabled families
/// ([`Catalogue::machine_config_id`] of [`crate::CATALOGUE`]).
pub fn machine_config_id(board: &Board) -> String {
    crate::CATALOGUE.machine_config_id(board)
}

/// The string the configuration hash covers, with its board's pin from `catalogue` ([`Catalogue::pinned_digest`]).
///
/// For a board with one SoC node and one companion (every registered board) it is `"<board>+<silicon>+<companion>"`,
/// at most 191 bytes (a 192-byte buffer). A board with more nodes or companions appends each in order (`+<silicon>`
/// then `+<companion>`… per node); D4SN version 3's `machine` section carries the node table beside it (per node its
/// kind and agent count), compared on load. A board outside the reference set ends with `#<its pinned machine
/// digest>` (16 hex digits; `#unpinned` before its row is pinned, which the tests refuse).
pub(crate) fn config_id_in(catalogue: &Catalogue, board: &Board) -> String {
    config_id_with(board, catalogue.pinned_digest(board.id))
}

/// [`config_id_in`]'s string with `pin` as the board's pinned digest (a correction's digest before,
/// [`crate::corrections`]); a reference board's carries none.
pub(crate) fn config_id_with(board: &Board, pin: Option<u64>) -> String {
    let mut s = String::from(board.id);
    for node in board.nodes {
        s.push('+');
        s.push_str(node.silicon.id);
        for c in node.companions {
            s.push('+');
            s.push_str(c.part.id);
        }
    }
    if !crate::is_reference(board.id) {
        match pin {
            Some(d) => s.push_str(&alloc::format!("#{d:016x}")),
            None => s.push_str("#unpinned"),
        }
    }
    cstr::fit(s, cstr::CFG_ID)
}

/// The machine configuration hash of a board: FNV-1a-64 of [`machine_config_id`].
pub fn machine_config_hash(board: &Board) -> u64 {
    fnv1a64_of(machine_config_id(board).as_bytes())
}
