// SPDX-License-Identifier: MPL-2.0

//! The die a snapshot restores onto (any of a phone's snapshots, not only the last session's). A snapshot names the die
//! its session started from by hash (`d4sn`'s `die`: FNV-1a 64 over the laid die, as `ngfxe-assembly` computes it for a
//! session with snapshots), and a session restores a snapshot only onto that die. So among a phone folder's start dies
//! (each replay's `start.nor`, newest first), then its image, the host opens the one whose hash is the snapshot's; with
//! none, the newest replay's (the session then says why it refuses). A session opened from a snapshot keeps its own
//! start die in its replay (`start.nor`), as one from the kept die does, so the snapshots taken in it find theirs.
//!
//! A replay keeps its start die packed beside that name (`start.nor.gz`; a folder an earlier version wrote holds
//! `start.nor` itself) with the die's hash beside it (`start.hash`, [`hash_text`]): a host reads only the copy whose
//! hash is the snapshot's, and the folder keeps the replays its snapshots need by their hashes alone
//! (`crate::launch::needed`). A folder without the hash has it written at its first need.
//!
//! A die's hash is computed here; the hash a snapshot's head names is read as the session reads it
//! (`ngfxe_emu_session::snapshot::die_of`, which the session driver calls: the shell links no machine).
//!
//! Also the die a phone that never ran starts from ([`first_die`]): what *Export phone instance* carries as the memory
//! of a phone that has none yet, so the zip brings the phone back on a machine without its image.

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_fw_write::lay::{Content, DieBoard, Input as LayInput, Spec};
use ngfxe_fw_write::layout::Nor;

use crate::image::{ResolveError, image_machine};

/// Why a snapshot's flash image is not read: a snapshot has only what differs from the die its session started from.
pub const NO_START_DIE: &str = "the flash image the snapshot was taken on is no longer here";

/// A whole die's hash as a session with snapshots computes it (its bytes as laid: a whole die is laid as it is).
#[must_use]
pub fn die_hash(bytes: &[u8]) -> u64 {
    fnv1a64_of(bytes)
}

/// A start die's hash as its replay folder keeps it beside the copy (`ngfxe_app_model::folder::START_HASH`): 16 hex
/// digits and a line's end.
#[must_use]
pub fn hash_text(hash: u64) -> String {
    format!("{hash:016x}\n")
}

/// The hash a replay folder's `start.hash` holds on its first line ([`hash_text`]; a host that keeps more media may
/// say more of the start on the lines after it); `None` for anything else.
#[must_use]
pub fn hash_of_text(text: &[u8]) -> Option<u64> {
    let t = core::str::from_utf8(text).ok()?.lines().next()?.trim();
    if t.len() != 16 {
        return None;
    }
    u64::from_str_radix(t, 16).ok()
}

/// A session's start as a snapshot restores onto it: its die's hash, and the memory card it was laid with where the phone
/// takes one (its sectors and digest, as the snapshot's `mmc.medium` records it: `ngfxe_emu_session::snapshot::card_of`).
/// Two sessions from one die with two cards are two starts: a replay folder is kept for the one a snapshot needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    /// The die's hash ([`die_hash`]).
    pub die: u64,
    /// The card's sectors and digest (`ngfxe_card::Image::digest`), or none.
    pub card: Option<(u32, u64)>,
}

/// A replay folder's `start.hash` with its card's line after the die's ([`hash_text`]): `mmc <sectors> <digest>`, or
/// `mmc none`.
#[must_use]
pub fn start_text(start: &Start) -> String {
    let card = match start.card {
        Some((sectors, digest)) => format!("mmc {sectors} {digest:016x}"),
        None => String::from("mmc none"),
    };
    format!("{}{card}\n", hash_text(start.die))
}

/// The card a replay folder's `start.hash` says its start had ([`start_text`]'s second line): `Some(None)` for none,
/// `None` where it says nothing of a card (written before it was looked at, or by a host that keeps no card).
#[must_use]
pub fn card_of_text(text: &[u8]) -> Option<Option<(u32, u64)>> {
    let line = core::str::from_utf8(text).ok()?.lines().nth(1)?;
    let mut words = line.split_whitespace();
    if words.next()? != "mmc" {
        return None;
    }
    match (words.next()?, words.next()) {
        ("none", None) => Some(None),
        (sectors, Some(digest)) => Some(Some((sectors.parse().ok()?, u64::from_str_radix(digest, 16).ok()?))),
        _ => None,
    }
}

/// The folder in a phone's `replays/` that keeps its memory cards, one file a card state ([`shared_card_name`]): every
/// replay folder whose start had that card names it on its `start.hash` card line ([`start_text`]), and on the desktop
/// links its `start.mmc` to it. A card is kept as its file is, unpacked: photos and music pack by a tenth at most, and
/// its file holds no empty piece. A start whose card is one kept already writes none.
pub const SHARED_CARDS: &str = "cards";

/// A shared card's file name in [`SHARED_CARDS`]: `<sectors>-<digest>.mmc`.
#[must_use]
pub fn shared_card_name(card: (u32, u64)) -> String {
    format!("{}-{:016x}.mmc", card.0, card.1)
}

/// The ending of the note beside a phone's own card ([`card_note_text`]): `upp.mmc.digest`.
pub const CARD_NOTE: &str = ".digest";

/// A memory card file's stamp: its length and the check at its end (a card's file ends with the check of all it holds,
/// chained through each addition: `ngfxe_card`), which tells one state of the file from another without reading the
/// rest. `None` for a file too short to be a card's.
#[must_use]
pub fn card_stamp(file: &[u8]) -> Option<(u64, u64)> {
    let tail = file.len().checked_sub(8).and_then(|at| file.get(at..))?;
    Some((file.len() as u64, u64::from_le_bytes(tail.try_into().ok()?)))
}

/// The note beside a phone's own card ([`CARD_NOTE`]): the stamp of the file it was written for ([`card_stamp`]) and the
/// card that file holds (its sectors and digest), so a start knows its card without hashing it.
#[must_use]
pub fn card_note_text(stamp: (u64, u64), card: (u32, u64)) -> String {
    format!(
        "{} {:016x} {} {:016x}
",
        stamp.0, stamp.1, card.0, card.1
    )
}

/// The card a note says the file of `stamp` holds; `None` where the note is of another state of the file, or none.
#[must_use]
pub fn card_noted(note: &[u8], stamp: (u64, u64)) -> Option<(u32, u64)> {
    let mut w = core::str::from_utf8(note).ok()?.split_whitespace();
    let len: u64 = w.next()?.parse().ok()?;
    let check = u64::from_str_radix(w.next()?, 16).ok()?;
    let sectors: u32 = w.next()?.parse().ok()?;
    let digest = u64::from_str_radix(w.next()?, 16).ok()?;
    ((len, check) == stamp).then_some((sectors, digest))
}

/// `start.hash`'s text ([`start_text`]) with its card line set to `card`, its die's line kept; `None` where it has none.
#[must_use]
pub fn with_card_line(text: &[u8], card: Option<(u32, u64)>) -> Option<String> {
    let die = hash_of_text(text)?;
    Some(start_text(&Start { die, card }))
}

/// The start dies a host reads in turn for the one a snapshot names, as the host names them: each replay folder's
/// (`start` of its number among the folder's `replays`: [`crate::launch::replay_numbers`]), newest first, then the
/// image. The first whose [`die_hash`] is the snapshot's is the one.
pub fn candidates<P>(mut replays: Vec<u64>, start: impl Fn(u64) -> P, image: P) -> impl Iterator<Item = P> {
    replays.sort_unstable_by(|a, b| b.cmp(a));
    replays.into_iter().map(start).chain(core::iter::once(image))
}

/// The first of `candidates` whose hash is `die`, read by `read`, and its bytes.
pub fn find<P>(
    candidates: impl Iterator<Item = P>,
    die: u64,
    read: impl Fn(&P) -> Option<Vec<u8>>,
) -> Option<(P, Vec<u8>)> {
    candidates
        .filter_map(|c| read(&c).map(|b| (c, b)))
        .find(|(_, b)| die_hash(b) == die)
}

/// The die a phone that never ran starts from, made of its flash image `bytes` (named `name`) as a session lays one
/// with no options of its own: a whole die as it is; an MCU image on its board's blank NOR, the image at its start
/// (`ngfxe_fw_write::lay::lay`).
///
/// # Errors
/// Why not, in words: the image does not stage, resolves to no board this build runs, or does not lay on it.
pub fn first_die(name: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    let machine = image_machine(name, bytes).map_err(|e| match e {
        ResolveError::TwoProducts => format!("{name} carries the identities of two products"),
        ResolveError::Catalogue(r) => r.why,
        ResolveError::Other(why) => why,
    })?;
    let staged = ngfxe_fw_write::lay::stage(&LayInput {
        name,
        content: Content::Bytes(bytes),
    })
    .map_err(|r| r.to_string())?;
    let card = &machine.card;
    if u32::try_from(staged.len()).is_ok_and(|n| n == card.flash_bytes) {
        return Ok(staged.to_vec());
    }
    let board = DieBoard {
        id: card.board_id,
        nor: Nor {
            base: card.flash_base,
            size: card.flash_bytes,
        },
    };
    ngfxe_fw_write::lay::lay(&board, &Spec::firmware(name, staged))
        .map(|laid| laid.die)
        .map_err(|r| r.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dies_hash_is_kept_as_text_and_read_back() {
        let h = die_hash(b"a die");
        assert_eq!(hash_of_text(hash_text(h).as_bytes()), Some(h));
        assert_eq!(hash_text(0x0123_4567_89ab_cdef), "0123456789abcdef\n");
        // the first line's: what a host says after it is no matter here
        assert_eq!(
            hash_of_text(b"0123456789abcdef\nmore of the start\n"),
            Some(0x0123_4567_89ab_cdef)
        );
        for bad in [
            &b""[..],
            b"0123",
            b"0123456789abcdefg",
            b"z123456789abcdef",
            b"\xff\xfe",
        ] {
            assert_eq!(hash_of_text(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_cards_note_holds_for_its_files_state_alone() {
        let file = [
            b"NGFXCARD".as_slice(),
            &[1, 2, 3],
            &0x1122_3344_5566_7788u64.to_le_bytes(),
        ]
        .concat();
        let stamp = card_stamp(&file).unwrap();
        assert_eq!(stamp, (19, 0x1122_3344_5566_7788));
        assert_eq!(card_stamp(&[1, 2, 3]), None);
        let note = card_note_text(stamp, (62_720, 0xabc));
        assert_eq!(card_noted(note.as_bytes(), stamp), Some((62_720, 0xabc)));
        // another state of the file: another length or another check
        assert_eq!(card_noted(note.as_bytes(), (20, stamp.1)), None);
        assert_eq!(card_noted(note.as_bytes(), (19, 1)), None);
        assert_eq!(card_noted(b"", stamp), None);
        assert_eq!(shared_card_name((62_720, 0xabc)), "62720-0000000000000abc.mmc");
        let text = start_text(&Start { die: 5, card: None });
        assert_eq!(
            with_card_line(text.as_bytes(), Some((1, 2))),
            Some(start_text(&Start {
                die: 5,
                card: Some((1, 2))
            }))
        );
        assert_eq!(with_card_line(b"", None), None);
    }

    #[test]
    fn a_starts_card_is_kept_on_the_line_after_its_die() {
        for card in [Some((62_720, 0x0123_4567_89ab_cdef)), None] {
            let s = Start { die: 0xfeed, card };
            let text = start_text(&s);
            assert_eq!(
                (hash_of_text(text.as_bytes()), card_of_text(text.as_bytes())),
                (Some(0xfeed), Some(card))
            );
        }
        assert_eq!(
            start_text(&Start { die: 1, card: None }),
            "0000000000000001\nmmc none\n"
        );
        // the die's line alone says nothing of a card; a line that is not a card's neither
        assert_eq!(card_of_text(hash_text(7).as_bytes()), None);
        assert_eq!(card_of_text(b"0000000000000007\nmmc 12\n"), None);
        assert_eq!(card_of_text(b"0000000000000007\nsim none\n"), None);
    }

    #[test]
    fn a_phone_that_never_ran_starts_from_its_image_laid_as_a_session_lays_it() {
        // an MCU image: laid at the start of its board's NOR, the die the board's whole NOR
        let mut img = ngfxe_testkit::synth::mcu::spin(0x4000);
        ngfxe_testkit::synth::mcu::stamp(&mut img, &["V 04.08\n23-09-26\nRH-20\n(test)"]);
        let die = first_die("mine.bin", &img).expect("laid");
        assert_eq!(die.len(), 16 << 20);
        assert_eq!(die.get(..img.len()), Some(&img[..]));
        // a whole die: as it is
        assert_eq!(first_die("whole.nor", &die).expect("a whole die"), die);
        // no flash image: why, in words
        assert!(first_die("notes.txt", b"not a flash image").is_err());
    }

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
        let held = |p: &String| (p != "replays/10/start.nor").then(|| p.clone().into_bytes());
        let all = || candidates(vec![2, 10], |n| format!("replays/{n}/start.nor"), "a.fls".to_owned());
        assert_eq!(
            find(all(), die_hash(b"a.fls"), held),
            Some(("a.fls".to_owned(), b"a.fls".to_vec()))
        );
        assert_eq!(find(all(), die_hash(b"replays/10/start.nor"), held), None, "not there");
    }
}
