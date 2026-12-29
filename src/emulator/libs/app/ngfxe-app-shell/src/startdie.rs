// SPDX-License-Identifier: MPL-2.0

//! The die a snapshot restores onto (any of a phone's snapshots, not only the last session's). A snapshot names the die
//! its session started from by hash (`d4sn`'s `die`: FNV-1a 64 over the laid die, as `ngfxe-assembly` computes it for a
//! session with snapshots), and a session restores a snapshot only onto that die. So among a phone folder's start dies
//! (each replay's `start.nor`, newest first), then its image, a firmware file as a session lays it ([`image_as`]), the
//! host opens the one whose hash is the snapshot's; with none, the newest replay's (the session then says why it
//! refuses). A session opened from a snapshot keeps its own start die in its replay (`start.nor`), as one from the kept
//! die does, so the snapshots taken in it find theirs.
//!
//! A replay keeps its start die packed beside that name (`start.nor.gz`) with the die's hash beside it (`start.hash`,
//! [`hash_text`]): a host reads only the copy whose hash is the snapshot's, and the folder keeps the replays its
//! snapshots need by their hashes alone (`crate::launch::needed`). A folder without the hash has it written at its
//! first need. `start.nor` itself lies in a folder an earlier version wrote, and in the browser in the folder of a
//! phone that runs or has just stopped: packing a die takes a start longer than writing it, so there the copy is
//! written as it is where the storage has room ([`kept_as_is`]) and packed once the phone has stopped
//! ([`packed_later`]).
//!
//! A phone's first session starts from the library's flash image itself, and its replay keeps no copy of it: the image
//! is there. So before an image of the library gives way to another (an update of a ready-made one, a build) or is
//! deleted, the host keeps it in the folder of every phone that needs it ([`needs_image`]), among its replays
//! ([`KEPT_IMAGES`]): the image goes only once that is done. A kept image stays while a snapshot of the folder names it
//! ([`kept_stays`]).
//!
//! A die's hash is computed here; the hash a snapshot's head names is read as the session reads it
//! (`ngfxe_emu_session::snapshot::die_of`, which the session driver calls: the shell links no machine).
//!
//! Also the die a phone that never ran starts from ([`first_die`]): what *Export phone instance* carries as the memory
//! of a phone that has none yet, so the zip brings the phone back on a machine without its image.

use ngfxe_app_model::folder::REPLAYS_DIR;
use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_fw_write::lay::{Content, DieBoard, Input as LayInput, Spec};
use ngfxe_fw_write::layout::Nor;

use crate::image::{ResolveError, image_machine};

/// Why a snapshot's flash image is not read: a snapshot has only what differs from the die its session started from.
pub const NO_START_DIE: &str = "the flash image the snapshot was taken on is no longer here";

/// What a start from a snapshot is refused with where no flash image here is the one it was taken on, before anything
/// of the phone changes.
pub const SNAPSHOT_WITHOUT_IMAGE: &str = "This snapshot can't start: the flash image it was taken on is no longer \
                                          here. The phone's memory and its other snapshots are as they were.";

/// What a start from a snapshot is refused with where the memory card it was taken with was not kept with its start.
pub const SNAPSHOT_WITHOUT_CARD: &str = "This snapshot can't start: the copy of the memory card it was taken with is \
                                         not here. The phone, its memory card and its other snapshots are as they were.";

/// What is said where a start's memory card could not be kept ([`SHARED_CARDS`]), while the phone runs: a snapshot of
/// this run would be refused later ([`SNAPSHOT_WITHOUT_CARD`]).
pub const CARD_NOT_KEPT: &str = "The memory card as it was at this start could not be kept, so a snapshot saved now \
                                 won't open later. Stop the phone and start it again before you save one.";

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

/// The files among `files` (a phone folder's, `/`-separated paths in it) that a duplicate of the phone takes of its
/// replays, both hosts' rule: for each start its snapshots were taken on (`wanted`), the start media of the newest
/// replay that holds it (`keys`: each replay folder's start, by its number), so that they start in the duplicate too.
/// No log, and no start that no snapshot names. A start's memory card is taken once, the shared file where there is
/// one ([`SHARED_CARDS`]).
#[must_use]
pub fn starts_duplicated<'a>(files: &[&'a str], keys: &[(u64, Start)], wanted: &[Start]) -> Vec<&'a str> {
    let mut taken: Vec<(u64, Start)> = Vec::new();
    for want in wanted {
        if !taken.iter().any(|(_, s)| s == want) {
            taken.extend(keys.iter().filter(|(_, s)| s == want).max_by_key(|(n, _)| *n).copied());
        }
    }
    let starts: Vec<(String, Option<String>)> = taken
        .into_iter()
        .map(|(n, start)| {
            let shared = start
                .card
                .map(|c| format!("{REPLAYS_DIR}/{SHARED_CARDS}/{}", shared_card_name(c)));
            (
                format!("{REPLAYS_DIR}/{n}/start."),
                shared.filter(|s| files.contains(&s.as_str())),
            )
        })
        .collect();
    let goes = |f: &&str| {
        starts.iter().any(|(start, shared)| {
            shared.as_deref() == Some(*f)
                || f.strip_prefix(start.as_str()).is_some_and(|medium| {
                    !medium.ends_with(".tmp") && !(shared.is_some() && medium.starts_with(ngfxe_desc::media::slot::MMC))
                })
        })
    };
    files.iter().copied().filter(|f| goes(f)).collect()
}

/// The smallest copy of a start's medium worth packing later, bytes: a smaller one (a SIM card's) is packed at once.
const AS_IS_FROM: u64 = 1 << 20;

/// How many times a copy's size a storage must still have for the copy to be written as it is: the phone's own memory,
/// its snapshots and its other media want room after it.
const AS_IS_ROOM: u64 = 4;

/// Whether a start's copy of `len` bytes is written as it is, in a storage with `room` bytes left, and packed once the
/// phone has stopped ([`packed_later`]); else it is packed at once.
#[must_use]
pub const fn kept_as_is(len: u64, room: u64) -> bool {
    len >= AS_IS_FROM && room / AS_IS_ROOM >= len
}

/// Whether the file `name` of a replay folder is a start's copy that waits for its packing ([`kept_as_is`]): a medium
/// by its plain name. The memory card's stays as it is, packed or not it is the same size ([`SHARED_CARDS`]).
#[must_use]
pub fn packed_later(name: &str) -> bool {
    name != ngfxe_app_model::folder::START_HASH
        && name
            .strip_prefix("start.")
            .is_some_and(|medium| !medium.contains('.') && medium != ngfxe_desc::media::slot::MMC)
}

/// The folder in a phone's `replays/` that keeps the flash images of the library its snapshots were taken on, once the
/// library's own gave way to another or was deleted: each by its die's hash ([`kept_image_name`]), packed beside that
/// name as a replay folder's copy is, with its other media beside it as beside any die.
pub const KEPT_IMAGES: &str = "images";

/// A kept flash image's name in [`KEPT_IMAGES`]: `<its die's hash>.nor`, 16 hex digits.
#[must_use]
pub fn kept_image_name(die: u64) -> String {
    format!("{die:016x}.nor")
}

/// The file a kept flash image's medium is kept in ([`KEPT_IMAGES`]), packed: its die's (`nor`), or the one of the slot
/// `slot` beside it.
#[must_use]
pub fn kept_file(die: u64, slot: &str) -> String {
    format!("{die:016x}.{slot}{}", ngfxe_app_model::folder::GZ)
}

/// A flash image of the library packed once for every phone that keeps it: its die's hash and its files, each by its
/// name in [`KEPT_IMAGES`] ([`kept_file`]), the die last, so an image whose die is there is whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedImage {
    /// The die's hash ([`die_hash`]).
    pub die: u64,
    /// The files, packed.
    pub files: Vec<(String, Vec<u8>)>,
}

/// Whether the file `name` in [`KEPT_IMAGES`] stays: a kept image's or its medium's, whole, of a die that `named` (the
/// dies the folder's snapshots name) holds. What a write cut short left does not.
#[must_use]
pub fn kept_stays(name: &str, named: &[u64]) -> bool {
    name.ends_with(ngfxe_app_model::folder::GZ)
        && name
            .split_once('.')
            .and_then(|(hash, _)| hash_of_text(hash.as_bytes()))
            .is_some_and(|die| named.contains(&die))
}

/// Whether a phone needs the flash image whose hash is `die` kept before it goes: a snapshot of its folder was taken on
/// it (`wanted`, the snapshots' starts) and no replay folder holds that start (`held`).
#[must_use]
pub fn needs_image(die: u64, wanted: &[Start], held: &[Start]) -> bool {
    wanted.iter().any(|w| w.die == die && !held.contains(w))
}

/// Why an image neither gives way nor is deleted: no copy of it could be kept for the phone named `phone` (`why`, the
/// host's plain words), and where the storage is full, what to do.
#[must_use]
pub fn image_not_kept(phone: &str, why: &str) -> String {
    let said = format!("{phone} needs the flash image that is here now, and a copy of it could not be kept: {why}");
    if why.ends_with(" is full") {
        format!("{said}. Free some space, or delete {phone}'s snapshots, then try again")
    } else {
        said
    }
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

/// The memory card's file as it was when its stamp was `stamp`, in the file as it is now: a running phone adds to the
/// file's end what it writes to its card, so what the file held at the start is its first part still. `None` where the
/// file was written whole since.
#[must_use]
pub fn card_at(file: &[u8], stamp: (u64, u64)) -> Option<&[u8]> {
    let then = file.get(..usize::try_from(stamp.0).ok()?)?;
    (card_stamp(then) == Some(stamp)).then_some(then)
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
/// image kept for the folder by that hash (`kept`: [`KEPT_IMAGES`]), then the library's image. The first whose
/// [`die_hash`] is the snapshot's is the one.
pub fn candidates<P>(mut replays: Vec<u64>, start: impl Fn(u64) -> P, kept: P, image: P) -> impl Iterator<Item = P> {
    replays.sort_unstable_by(|a, b| b.cmp(a));
    replays.into_iter().map(start).chain([kept, image])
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
    if staged.len() as u64 == machine.die_bytes {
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

/// The die a session with no options of its own lays from the flash image `bytes` ([`first_die`]), as a snapshot taken
/// in it names it; `bytes` as they are for a die cache's, a whole die, and where they lay on no board this build runs.
/// `path`: the image's.
#[must_use]
pub fn laid(path: &str, bytes: Vec<u8>) -> Vec<u8> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    if ngfxe_emu_proto::factory::is_die(name) {
        return bytes;
    }
    first_die(name, &bytes).unwrap_or(bytes)
}

/// The library's flash image at `path` as the die whose hash is `die`, where it is that one: `bytes`, its own, for a
/// whole die; a firmware file's as a session lays them ([`laid`]), since that die is what a snapshot taken on it names.
/// Some other die where it is not.
#[must_use]
pub fn image_as(path: &str, bytes: Vec<u8>, die: u64) -> Vec<u8> {
    if die_hash(&bytes) == die {
        bytes
    } else {
        laid(path, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A duplicate takes, once each, the starts its snapshots need: the newest replay's of two alike, its media beside
    /// it, its card's shared file, or the copy in the folder where an earlier version left it there; nothing else.
    #[test]
    fn a_duplicate_takes_the_starts_its_snapshots_need() {
        let start = |die, card| Start { die, card };
        let card = Some((62_720, 0xabc));
        let shared = "replays/cards/62720-0000000000000abc.mmc";
        let files = [
            "snapshots/1.snap",
            "replays/1/session.ngrl",
            "replays/2/start.nor.gz",
            "replays/2/start.hash",
            "replays/3/session.ngrl",
            "replays/3/start.hash",
            "replays/3/start.nor.gz",
            "replays/3/start.nor.gz.tmp",
            "replays/3/start.sim.gz",
            "replays/4/start.hash",
            "replays/4/start.mmc",
            "replays/4/start.nor.gz",
            "replays/30/start.nor.gz",
            shared,
            "replays/cards/62720-0000000000000def.mmc",
        ];
        let keys = [
            (2, start(7, None)),
            (3, start(7, None)),
            (4, start(7, card)),
            (30, start(8, None)),
        ];
        let taken = |files: &[&'static str], wanted: &[Start]| starts_duplicated(files, &keys, wanted);
        assert!(taken(&files, &[]).is_empty());
        // the library's image's alone: no replay holds it
        assert!(taken(&files, &[start(9, None)]).is_empty());
        let third = [
            "replays/3/start.hash",
            "replays/3/start.nor.gz",
            "replays/3/start.sim.gz",
        ];
        assert_eq!(taken(&files, &[start(7, None), start(9, None), start(7, None)]), third);
        assert_eq!(
            taken(&files, &[start(7, card)]),
            ["replays/4/start.hash", "replays/4/start.nor.gz", shared]
        );
        let unshared: Vec<&'static str> = files.into_iter().filter(|f| *f != shared).collect();
        assert_eq!(
            taken(&unshared, &[start(7, card)]),
            ["replays/4/start.hash", "replays/4/start.mmc", "replays/4/start.nor.gz"]
        );
    }

    #[test]
    fn a_start_is_copied_as_it_is_where_there_is_room() {
        let mb = |n: u64| n << 20;
        assert!(kept_as_is(mb(16), mb(64)));
        assert!(!kept_as_is(mb(16), mb(64) - 4), "the phone's own memory wants room too");
        assert!(!kept_as_is(mb(16), 0));
        assert!(!kept_as_is(1000, mb(1000)), "a small one is packed at once");
    }

    #[test]
    fn a_starts_plain_copies_are_packed_later() {
        for name in ["start.nor", "start.nand", "start.sim"] {
            assert!(packed_later(name), "{name}");
        }
        for name in [
            "start.nor.gz",
            "start.nor.gz.tmp",
            "start.hash",
            "start.mmc",
            "session.ngrl",
            "start",
        ] {
            assert!(!packed_later(name), "{name}");
        }
    }

    #[test]
    fn an_image_is_kept_for_a_snapshot_whose_start_no_replay_holds() {
        let start = |die, card| Start { die, card };
        let (image, other, card) = (start(7, None), start(8, None), Some((62_720, 0xabc)));
        // no snapshot, or snapshots of other starts: nothing to keep
        assert!(!needs_image(7, &[], &[]));
        assert!(!needs_image(7, &[other], &[]));
        // one taken on it, and no copy among the replays: kept
        assert!(needs_image(7, &[other, image], &[other]));
        // a replay holds that start: that copy is the snapshot's
        assert!(!needs_image(7, &[image], &[other, image]));
        // a replay of the same die with a card in is another start
        assert!(needs_image(7, &[image], &[start(7, card)]));
    }

    #[test]
    fn a_kept_image_stays_while_a_snapshot_names_it() {
        let name = kept_image_name(0xfeed);
        assert_eq!(name, "000000000000feed.nor");
        assert_eq!(kept_file(0xfeed, "nor"), format!("{name}.gz"));
        for (file, stays) in [
            (kept_file(0xfeed, "nor"), true),
            (kept_file(0xfeed, "nand"), true),
            // what a write cut short left, another die's, and what is none
            (format!("{name}.gz.tmp"), false),
            (name, false),
            (kept_file(1, "nor"), false),
            ("notes.gz".to_owned(), false),
        ] {
            assert_eq!(kept_stays(&file, &[3, 0xfeed]), stays, "{file}");
        }
        assert!(!kept_stays("000000000000feed.nor.gz", &[]));
    }

    #[test]
    fn a_full_storage_is_said_with_what_to_do() {
        assert_eq!(
            image_not_kept("Alone", "the disk is full"),
            "Alone needs the flash image that is here now, and a copy of it could not be kept: the disk is full. Free some \
             space, or delete Alone's snapshots, then try again"
        );
        assert_eq!(
            image_not_kept("Alone", "the disk can't be written to"),
            "Alone needs the flash image that is here now, and a copy of it could not be kept: the disk can't be written to"
        );
    }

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
        // the file as it was, in the one that was added to since; not in one written whole again
        let added = [file.as_slice(), &[9; 20]].concat();
        assert_eq!(card_at(&file, stamp), Some(file.as_slice()));
        assert_eq!(card_at(&added, stamp), Some(file.as_slice()));
        assert_eq!(card_at(&added[1..], stamp), None);
        assert_eq!(card_at(&file[..18], stamp), None);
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
        // a snapshot of it names the die laid, not the file's own bytes; another die's is neither
        let named = die_hash(&die);
        assert_ne!(die_hash(&img), named);
        assert_eq!(image_as("images/mine.bin", img.clone(), named), die);
        assert_eq!(image_as("images/mine.nor", die.clone(), named), die);
        assert_ne!(die_hash(&image_as("images/mine.bin", img.clone(), 7)), 7);
        assert_eq!(laid("images/mine.bin", img), die);
        // a whole die: as it is
        assert_eq!(first_die("whole.nor", &die).expect("a whole die"), die);
        assert_eq!(
            laid("images/notes.txt", b"not a flash image".to_vec()),
            b"not a flash image"
        );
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
    fn the_replays_start_dies_are_read_newest_first_then_the_kept_image_then_the_library_s() {
        let start = |n: u64| format!("replays/{n}/start.nor");
        let c: Vec<String> = candidates(vec![2, 10, 1], start, "kept.nor".to_owned(), "a.fls".to_owned()).collect();
        assert_eq!(
            c,
            [
                "replays/10/start.nor",
                "replays/2/start.nor",
                "replays/1/start.nor",
                "kept.nor",
                "a.fls"
            ]
        );
        assert_eq!(
            candidates(Vec::new(), |n| n, 1, 0).collect::<Vec<_>>(),
            [1, 0],
            "the images alone"
        );
        let held = |p: &String| (p != "replays/10/start.nor").then(|| p.clone().into_bytes());
        let all = || candidates(vec![2, 10], start, "kept.nor".to_owned(), "a.fls".to_owned());
        assert_eq!(
            find(all(), die_hash(b"a.fls"), held),
            Some(("a.fls".to_owned(), b"a.fls".to_vec()))
        );
        assert_eq!(find(all(), die_hash(b"replays/10/start.nor"), held), None, "not there");
    }
}
