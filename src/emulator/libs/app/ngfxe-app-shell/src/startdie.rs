// SPDX-License-Identifier: MPL-2.0

//! The die a snapshot restores onto (any of a phone's snapshots, not only the last session's). A snapshot names the die
//! its session started from by hash (`d4sn`'s `die`: FNV-1a 64 over the laid die, as `ngfxe-assembly` computes it for a
//! session with snapshots), and a session restores a snapshot only onto that die. So among a phone folder's start dies
//! (each replay's `start.nor`, newest first), then its image, the host opens the one whose hash is the snapshot's; with
//! none, the newest replay's (the session then says why it refuses). A session opened from a snapshot keeps its own
//! start die in its replay (`start.nor`), as one from the kept die does, so the snapshots taken in it find theirs.
//!
//! A die's hash is computed here; the hash a snapshot's head names is read as the session reads it
//! (`ngfxe_emu_session::snapshot::die_of`, which the session driver calls: the shell links no machine).

use ngfxe_digest::fnv::fnv1a64_of;

/// A whole die's hash as a session with snapshots computes it (its bytes as laid: a whole die is laid as it is).
#[must_use]
pub fn die_hash(bytes: &[u8]) -> u64 {
    fnv1a64_of(bytes)
}

/// The start dies a host reads in turn for the one a snapshot names, as the host names them: each replay folder's
/// (`start` of its number among the folder's `replays`: [`crate::launch::replay_numbers`]), newest first, then the
/// image. The first whose [`die_hash`] is the snapshot's is the one.
pub fn candidates<P>(mut replays: Vec<u64>, start: impl Fn(u64) -> P, image: P) -> impl Iterator<Item = P> {
    replays.sort_unstable_by(|a, b| b.cmp(a));
    replays.into_iter().map(start).chain(core::iter::once(image))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_die_is_known_by_its_bytes() {
        let die = vec![0x5Au8; 4096];
        assert_eq!(die_hash(&die), die_hash(&die.clone()));
        assert_ne!(die_hash(&die), die_hash(&die[1..]));
    }

    #[test]
    fn the_replays_start_dies_are_read_newest_first_then_the_image() {
        let c: Vec<String> =
            candidates(vec![2, 10, 1], |n| format!("replays/{n}/start.nor"), "a.fls".to_owned()).collect();
        assert_eq!(
            c,
            [
                "replays/10/start.nor",
                "replays/2/start.nor",
                "replays/1/start.nor",
                "a.fls"
            ]
        );
        assert_eq!(
            candidates(Vec::new(), |n| n, 0).collect::<Vec<_>>(),
            [0],
            "the image alone"
        );
    }
}
