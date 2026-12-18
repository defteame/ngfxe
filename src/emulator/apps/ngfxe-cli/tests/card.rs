// SPDX-License-Identifier: MPL-2.0

//! `ngfxe card` on cards the test makes: a new card, files put on it into a folder (one beside a file of its name with a
//! number), one deleted and one that is not there turned down, a raw image changed as it is and left raw, and nothing written
//! into a git work tree.

use std::path::Path;

use ngfxe_cli::exit;
use ngfxe_testkit::scratch::TempDir;

mod support;
use support::{ngfxe, s};

/// The card's files, as `ngfxe files list` lists them: each one's path on the card.
fn listed(card: &Path) -> Vec<String> {
    let (code, out, err) = ngfxe(&["files", "list", &s(card)]);
    assert_eq!(code, exit::OK, "{err}");
    let mut v: Vec<String> = out
        .lines()
        // a path, without the marks after it (a made-up clip is cut short)
        .filter_map(|l| l.split_once("Memory card/").map(|(_, p)| p.split("  ").next().unwrap_or(p).to_owned()))
        .collect();
    v.sort();
    v
}

#[test]
fn files_go_onto_a_card_and_come_off_it() {
    let scratch = TempDir::new("cli-card").expect("a scratch directory");
    let d = scratch.path();
    let card = d.join("card.mmc");
    let (song, clip) = (d.join("Song.mp3"), d.join("Clip.3gp"));
    std::fs::write(&song, b"ID3 a song").expect("a file");
    std::fs::write(&clip, b"\0\0\0\x1cftyp3gp4 a clip").expect("a file");
    assert_eq!(ngfxe(&["card", "new", &s(&card)]).0, exit::OK);
    let (code, out, err) = ngfxe(&["card", "add", &s(&card), &s(&song), &s(&clip), "--into", "Music files"]);
    assert_eq!(code, exit::OK, "{err}");
    assert!(
        out.contains("added     Music files/Song.mp3") && out.contains("added     Music files/Clip.3gp"),
        "{out}"
    );
    // a file beside one of its name gets a number: nothing on the card is written over
    let (code, out, _) = ngfxe(&["card", "add", &s(&card), &s(&song), "--into", "Music files"]);
    assert_eq!(code, exit::OK);
    assert!(out.contains("added     Music files/Song (2).mp3"), "{out}");
    assert_eq!(
        listed(&card),
        [
            "Music files/Clip.3gp",
            "Music files/Song (2).mp3",
            "Music files/Song.mp3"
        ]
    );
    let (code, out, err) = ngfxe(&["card", "delete", &s(&card), "Music files/Song.mp3"]);
    assert_eq!(code, exit::OK, "{err}");
    assert!(out.contains("1 file(s) deleted"), "{out}");
    let before = std::fs::read(&card).expect("the card");
    let (code, _, err) = ngfxe(&["card", "delete", &s(&card), "Music files/None.mp3"]);
    assert_eq!(code, exit::REJECTED);
    assert_eq!(
        err.trim(),
        "ngfxe card: A file to delete is no longer on the memory card."
    );
    assert_eq!(std::fs::read(&card).expect("the card"), before, "the card as it was");
    assert_eq!(listed(&card), ["Music files/Clip.3gp", "Music files/Song (2).mp3"]);
}

#[test]
fn a_raw_image_stays_raw_and_nothing_goes_into_a_git_work_tree() {
    let scratch = TempDir::new("cli-card-raw").expect("a scratch directory");
    let d = scratch.path();
    let (card, raw) = (d.join("card.mmc"), d.join("card.img"));
    let picture = d.join("Sky.gif");
    std::fs::write(&picture, b"GIF89a\x01\0\x01\0\0\0\0;").expect("a file");
    assert_eq!(ngfxe(&["card", "new", &s(&card)]).0, exit::OK);
    assert_eq!(ngfxe(&["card", "image", &s(&card), &s(&raw)]).0, exit::OK);
    let size = std::fs::metadata(&raw).expect("the image").len();
    let (code, _, err) = ngfxe(&["card", "add", &s(&raw), &s(&picture), "--into", "Images/Holiday"]);
    assert_eq!(code, exit::OK, "{err}");
    assert_eq!(
        std::fs::metadata(&raw).expect("the image").len(),
        size,
        "a raw image still"
    );
    assert_eq!(listed(&raw), ["Images/Holiday/Sky.gif"]);
    // a card in a git work tree is not written
    let tree = d.join("tree");
    std::fs::create_dir_all(tree.join(".git")).expect("a work tree");
    let inside = tree.join("card.mmc");
    std::fs::copy(&card, &inside).expect("a copy");
    let (code, _, err) = ngfxe(&["card", "add", &s(&inside), &s(&picture)]);
    assert_eq!(code, exit::REJECTED);
    assert!(err.contains("git work tree"), "{err}");
}
