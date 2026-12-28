// SPDX-License-Identifier: MPL-2.0

//! The phones' operations decided: a phone made from a flash image, renamed, given another DSP, duplicated, started;
//! its snapshots listed; what each operation writes, from the facts a host read. Both hosts call these, the web core
//! (`web::phones`, over the browser's storage) and the desktop's core (`core_thread::phones`, over its folders); each
//! does the reading and writing, and words a refusal itself.

use ngfxe_app_model::folder::{self, PhoneRecord};
use ngfxe_app_model::options::PhoneOptions;
use ngfxe_app_proto::library::SnapshotInfo;
use ngfxe_app_proto::protocol::DspMode;

use crate::cards;
use crate::image::PhoneImage;

/// A DSP as a phone's record names it: `lle` (the phone's own DSP code), else `hle` (the stand-in).
#[must_use]
pub fn dsp_word(dsp: DspMode) -> &'static str {
    if dsp == DspMode::Lle { "lle" } else { "hle" }
}

/// A new phone's name made safe and unique among the phones' `names`, and a free folder name for it among `slugs`
/// (compared without regard to case): `name` as typed, else `fallback`.
#[must_use]
pub fn place(name: &str, fallback: &str, names: &[String], slugs: &[String]) -> (String, String) {
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let clean = folder::clean_name(name);
    let name = folder::unique_name(if clean.is_empty() { fallback } else { &clean }, &refs);
    let slug = folder::slug_of_name(&name, |s| slugs.iter().any(|t| t.eq_ignore_ascii_case(s)));
    (name, slug)
}

/// The record of a phone made now (`now`, seconds since 1970) from the image `img`, listed by `key`, with the name
/// `name` and the DSP `dsp`, including what it is made as: its board (the person's choice in `options`, else the
/// image's), its DSP per slot, its fitted parts ([`crate::pins::made`]).
#[must_use]
pub fn made(name: String, now: i64, dsp: DspMode, key: &str, img: &PhoneImage, options: &PhoneOptions) -> PhoneRecord {
    let mut record = PhoneRecord {
        name,
        made: now,
        started: 0,
        dsp: dsp_word(dsp).to_owned(),
        image: key.to_owned(),
        image_sha256: img.sha256_hex(),
        ..PhoneRecord::default()
    };
    let board = cards::board_of(options, Some(img));
    let dsp_name = record.dsp.clone();
    crate::pins::made(&mut record, &board, &dsp_name);
    record
}

/// The media that lie beside the flash image of a phone made as `record` says, by slot: those the factory lays on its
/// board (`ngfxe_desc::media::laid_on`: the 6230's NAND). None for a board of one medium.
#[must_use]
pub fn beside_image(record: &PhoneRecord) -> Vec<&'static str> {
    let board = ngfxe_catalogue::CATALOGUE.board(&record.board);
    board.into_iter().flat_map(ngfxe_desc::media::laid_on).collect()
}

/// Those of the media beside a flash image that a part of the phone starts from (`ngfxe_desc::media::started_from`: the
/// 9500's DiskOnChip), by slot, on the board `board`. No first boot formats one, so a phone is neither made nor started
/// without it.
#[must_use]
pub fn starts_from(board: &str) -> Vec<&'static str> {
    let board = ngfxe_catalogue::CATALOGUE.board(board);
    let slots = board.into_iter().flat_map(ngfxe_desc::media::started_from);
    slots.map(|(_, slot)| slot).collect()
}

/// Why no phone is made of a flash image that came without its medium `slot`, one of [`starts_from`].
#[must_use]
pub fn not_made_without(slot: &str) -> String {
    format!(
        "The phone was not made: a part of the flash image is missing, its {}. Add both files of the image together.",
        slot.to_uppercase()
    )
}

/// Renames the phone of `record` to `name` as typed, unique among the other phones' `names` (its own name, compared
/// without regard to case, does not count).
///
/// # Errors
/// For the person: a name with nothing in it.
pub fn rename(record: &mut PhoneRecord, name: &str, names: &[String]) -> Result<(), &'static str> {
    let clean = folder::clean_name(name);
    if clean.is_empty() {
        return Err("A phone's name cannot be empty");
    }
    let others: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| !n.eq_ignore_ascii_case(&record.name))
        .collect();
    record.name = folder::unique_name(&clean, &others);
    Ok(())
}

/// An edit that gives no name: a record with none (a phone without a record) takes its folder's name, so what the edit
/// writes names it; a named one stays as it is.
pub fn name_if_nameless(record: &mut PhoneRecord, slug: &str) {
    if record.name.is_empty() {
        slug.clone_into(&mut record.name);
    }
}

/// The name a duplicate of the phone in folder `slug` gets when the person gives none: `Copy of <its name>`, else (no
/// record) its folder's name.
#[must_use]
pub fn copy_name(old: &PhoneRecord, slug: &str) -> String {
    if old.name.is_empty() {
        slug.to_owned()
    } else {
        format!("Copy of {}", old.name)
    }
}

/// The record of a duplicate of `old`'s phone made now under `name`: its DSP, image and what it was made as, with its
/// own name, made now and never started.
#[must_use]
pub fn copied(old: PhoneRecord, name: String, now: i64) -> PhoneRecord {
    PhoneRecord {
        name,
        made: now,
        started: 0,
        ..old
    }
}

/// The record of a phone started now: its own with the time; for a phone without a record, whose die `img` is, one made
/// without a name (named from its firmware).
#[must_use]
pub fn started(record: Option<PhoneRecord>, img: &PhoneImage, now: i64) -> PhoneRecord {
    let mut r = record.unwrap_or_else(|| PhoneRecord {
        image_sha256: img.sha256_hex(),
        ..PhoneRecord::default()
    });
    r.started = now;
    r
}

/// A snapshot as the page lists it: the file `file` (its path as the host names it) called `name` in its folder, its
/// size, and the text of the file holding the name the person gave it (none: no such file).
#[must_use]
pub fn snapshot_info(name: &str, file: String, size: u64, given: Option<&str>) -> SnapshotInfo {
    SnapshotInfo {
        taken: folder::snapshot_time(name).unwrap_or(0),
        lle: name.contains("-lle-"),
        rewind: !cards::persons_snapshot(name),
        name: given.map(|t| t.trim().to_owned()).unwrap_or_default(),
        file,
        size,
    }
}

/// A phone's snapshots in the page's order: newest first, those of one second by their files, last first.
pub fn newest_first(list: &mut [SnapshotInfo]) {
    list.sort_by(|a, b| b.taken.cmp(&a.taken).then(b.file.cmp(&a.file)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_phones_name_is_clean_and_unique_and_its_folder_free() {
        let names = vec!["My phone".to_owned(), "my phone 2".to_owned()];
        let slugs = vec!["my-phone".to_owned(), "MY-PHONE-2".to_owned()];
        assert_eq!(
            place("  My   phone ", "x", &names, &slugs),
            ("My phone 3".to_owned(), "my-phone-3".to_owned())
        );
        // nothing typed: the fallback, made unique the same way
        assert_eq!(
            place(" \t ", "My phone", &names, &[]),
            ("My phone 3".to_owned(), "my-phone-3".to_owned())
        );
        assert_eq!(place("Mine", "x", &[], &[]), ("Mine".to_owned(), "mine".to_owned()));
    }

    #[test]
    fn a_phone_made_records_its_image_its_dsp_and_what_it_is_made_as() {
        let img = PhoneImage {
            sha256: [7; 32],
            ..PhoneImage::default()
        };
        let r = made(
            "Mine".to_owned(),
            1_790_000_000,
            DspMode::Lle,
            "images/a.fls",
            &img,
            &PhoneOptions::default(),
        );
        assert_eq!(
            (r.name.as_str(), r.made, r.started, r.dsp.as_str()),
            ("Mine", 1_790_000_000, 0, "lle")
        );
        assert_eq!((r.image.as_str(), r.image_sha256), ("images/a.fls", "07".repeat(32)));
        assert!(
            r.board.is_empty() && r.slots.is_empty(),
            "an image that resolves to no board pins none"
        );
        // the person's board, pinned with each of its DSP slots and its fitted parts
        let board = ngfxe_catalogue::CATALOGUE.boards().next().expect("a registered board");
        let o = PhoneOptions {
            board: board.id.to_owned(),
            ..PhoneOptions::default()
        };
        let r = made("Mine".to_owned(), 1, DspMode::Hle, "k", &img, &o);
        assert_eq!(r.board, board.id);
        assert!(!r.slots.is_empty() && r.slots.values().all(|d| d == "hle"));
    }

    /// What lies beside a phone's image is its board's to say: nothing for a board of one medium, or one not known.
    #[test]
    fn a_board_says_which_media_lie_beside_its_image() {
        let of = |board: &str| {
            beside_image(&PhoneRecord {
                board: board.to_owned(),
                ..PhoneRecord::default()
            })
        };
        assert!(of("").is_empty() && of("no such board").is_empty());
        for board in ngfxe_catalogue::CATALOGUE.boards() {
            let laid: Vec<_> = ngfxe_desc::media::laid_on(board).collect();
            assert_eq!(of(board.id), laid, "{}", board.id);
            let starts = starts_from(board.id);
            assert!(starts.iter().all(|s| laid.contains(s)), "{}", board.id);
        }
        assert!(starts_from("no such board").is_empty());
    }

    #[test]
    fn a_rename_is_unique_among_the_others_and_never_empty() {
        let names = vec!["Mine".to_owned(), "Yours".to_owned()];
        let mut r = PhoneRecord {
            name: "Mine".to_owned(),
            ..PhoneRecord::default()
        };
        assert_eq!(rename(&mut r, "  ", &names), Err("A phone's name cannot be empty"));
        assert_eq!(r.name, "Mine");
        // its own name in another case is its own
        assert_eq!(rename(&mut r, "MINE", &names), Ok(()));
        assert_eq!(r.name, "MINE");
        let names = vec!["MINE".to_owned(), "Yours".to_owned()];
        assert_eq!(rename(&mut r, "yours", &names), Ok(()));
        assert_eq!(r.name, "yours 2");
    }

    #[test]
    fn an_edit_without_a_name_names_only_a_nameless_phone() {
        let mut r = PhoneRecord::default();
        name_if_nameless(&mut r, "desk");
        assert_eq!(r.name, "desk");
        r.name = "My phone".to_owned();
        name_if_nameless(&mut r, "desk");
        assert_eq!(r.name, "My phone");
    }

    #[test]
    fn a_duplicate_is_the_phone_again_made_now_and_never_started() {
        let old = PhoneRecord {
            name: "Mine".to_owned(),
            made: 5,
            started: 9,
            dsp: "lle".to_owned(),
            image: "images/a.fls".to_owned(),
            board: "b".to_owned(),
            ..PhoneRecord::default()
        };
        assert_eq!(copy_name(&old, "mine"), "Copy of Mine");
        assert_eq!(copy_name(&PhoneRecord::default(), "ab-12-0100-ff"), "ab-12-0100-ff");
        let r = copied(old.clone(), "Copy of Mine".to_owned(), 77);
        assert_eq!((r.name.as_str(), r.made, r.started), ("Copy of Mine", 77, 0));
        assert_eq!((r.dsp, r.image, r.board), (old.dsp, old.image, old.board));
    }

    #[test]
    fn a_phone_started_has_a_record_with_the_time() {
        let img = PhoneImage {
            sha256: [1; 32],
            ..PhoneImage::default()
        };
        let kept_before = started(None, &img, 42);
        assert_eq!((kept_before.name.as_str(), kept_before.started), ("", 42));
        assert_eq!(kept_before.image_sha256, "01".repeat(32));
        let own = PhoneRecord {
            name: "Mine".to_owned(),
            image_sha256: "ff".to_owned(),
            ..PhoneRecord::default()
        };
        let r = started(Some(own), &img, 43);
        assert_eq!(
            (r.name.as_str(), r.image_sha256.as_str(), r.started),
            ("Mine", "ff", 43)
        );
    }

    #[test]
    fn snapshots_are_listed_newest_first_with_what_their_names_say() {
        let mut list = vec![
            snapshot_info(
                "snap-20261001-101500.snap",
                "s/snap-20261001-101500.snap".to_owned(),
                10,
                None,
            ),
            snapshot_info(
                "snap-lle-20261002-080000.snap",
                "s/snap-lle-20261002-080000.snap".to_owned(),
                20,
                Some(" before the call \n"),
            ),
            snapshot_info("rewind-123.snap", "s/rewind-123.snap".to_owned(), 30, None),
            snapshot_info(
                "rewind-lle-20261003-080000.snap",
                "s/rewind-lle-20261003-080000.snap".to_owned(),
                50,
                None,
            ),
            snapshot_info(
                "snap-20261001-101500-2.snap",
                "s/snap-20261001-101500-2.snap".to_owned(),
                40,
                None,
            ),
        ];
        assert!(list[1].lle && !list[1].rewind && list[1].name == "before the call" && list[1].taken > 0);
        assert!(list[2].rewind && list[2].taken == 0 && !list[0].lle);
        // a capture from before a failure says when that was
        assert!(list[3].rewind && list[3].lle && list[3].taken > list[1].taken);
        newest_first(&mut list);
        let files: Vec<&str> = list.iter().map(|s| s.file.as_str()).collect();
        assert_eq!(
            files,
            [
                "s/rewind-lle-20261003-080000.snap",
                "s/snap-lle-20261002-080000.snap",
                "s/snap-20261001-101500.snap",
                "s/snap-20261001-101500-2.snap",
                "s/rewind-123.snap"
            ]
        );
    }
}
