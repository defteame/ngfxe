// SPDX-License-Identifier: MPL-2.0

//! The earlier sets the set extends (`sounds.yaml`'s `extends`, [`ngfxe_sounds::EXTENDS`]): each earlier manifest is
//! kept in the folder's `history/` byte for byte, its SHA-256 its name and the identity the set names, and every file
//! it records is in the set with the same SHA-256, so a replay log that names it still replays. A set that changed or
//! dropped one of its files does not only add ([`additions_only`]).

use ngfxe_sounds::manifest::{HISTORY, Manifest, additions_only};
use ngfxe_testkit::golden::repo_file;

/// The set's manifest.
fn manifest() -> Manifest {
    let bytes = repo_file(&format!("{}/{}", ngfxe_sounds::DIR, ngfxe_sounds::MANIFEST)).expect("the manifest");
    Manifest::parse(&String::from_utf8(bytes).expect("text")).expect("the manifest reads")
}

/// A SHA-256 from its lowercase hex.
fn sha(hex: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (k, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&hex[2 * k..2 * k + 2], 16).expect("hex");
    }
    out
}

/// Each set the manifest extends is the one [`ngfxe_sounds::EXTENDS`] names, in order; its manifest is kept, named by
/// its SHA-256; every file it records is here unchanged, and each decoding and frames file a log of it can name is
/// found in this set by its SHA-256.
#[test]
fn each_earlier_set_is_kept_and_every_file_of_it_is_here_unchanged() {
    let m = manifest();
    let named: Vec<[u8; 32]> = m.extends.iter().map(|h| sha(h)).collect();
    assert_eq!(
        named,
        ngfxe_sounds::EXTENDS,
        "the set's Rust names the sets the manifest extends"
    );
    assert!(
        !named.contains(&ngfxe_sounds::SET_SHA256),
        "a set does not extend itself"
    );
    for hex in &m.extends {
        let path = format!("{}/{HISTORY}/{hex}.json", ngfxe_sounds::DIR);
        let bytes = repo_file(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(
            &ngfxe_digest::sha256_hex(&bytes).to_string(),
            hex,
            "{path}: its name is its SHA-256"
        );
        let text = String::from_utf8(bytes).expect("text");
        let earlier = Manifest::from_identity(&text).expect("the earlier manifest reads");
        assert_eq!(earlier.identity(), text, "{path}: kept as its identity's text");
        additions_only(&earlier, &m).unwrap_or_else(|why| panic!("{path}: {why}"));
        for item in &earlier.items {
            assert!(
                ngfxe_sounds::ITEMS
                    .iter()
                    .any(|i| i.file == item.file && i.sha256 == sha(&item.sha256)),
                "{}",
                item.file
            );
            for want in item
                .forms
                .iter()
                .map(|f| &f.sha256)
                .chain(item.frames.iter().map(|f| &f.sha256))
            {
                assert!(ngfxe_sounds::find(&sha(want)).is_some(), "{}: {want}", item.file);
            }
        }
    }
}

/// Only additions: the same set, or one with a frames file or an item more, holds the earlier one; a file changed or
/// gone, a decoding or a frames file changed, gone or moved, does not, and the refusal names it.
#[test]
fn a_set_that_changed_or_dropped_a_file_does_not_only_add() {
    let earlier = manifest();
    assert_eq!(additions_only(&earlier, &earlier), Ok(()));
    let with = |f: fn(&mut Manifest)| {
        let mut now = earlier.clone();
        f(&mut now);
        additions_only(&earlier, &now)
    };
    let framed = earlier
        .items
        .iter()
        .position(|i| !i.frames.is_empty())
        .expect("an item with frames");
    // additions
    assert_eq!(
        with(|m| {
            let i = m.items.iter().position(|i| !i.frames.is_empty()).unwrap();
            let mut more = m.items[i].frames[0].clone();
            more.file = String::from("calls/more.frames");
            more.sha256 = "00".repeat(32);
            m.items[i].frames.push(more);
        }),
        Ok(())
    );
    assert_eq!(
        with(|m| {
            let mut more = m.items[0].clone();
            more.id = String::from("calls/more");
            more.file = String::from("calls/more.opus");
            m.items.push(more);
        }),
        Ok(())
    );
    // changes and losses, each refused by its file
    let first = earlier.items[0].file.clone();
    assert_eq!(
        with(|m| m.items[0].sha256 = "11".repeat(32)),
        Err(format!("{first}: the earlier set's file changed"))
    );
    assert_eq!(
        with(|m| {
            m.items.remove(0);
        }),
        Err(format!("{first}: the earlier set's item is gone"))
    );
    assert!(
        with(|m| m.items[0].forms[0].samples += 1).is_err(),
        "a decoding changed"
    );
    assert!(with(|m| m.items[0].forms.clear()).is_err(), "a decoding gone");
    let frames = earlier.items[framed].frames[0].file.clone();
    assert_eq!(
        with(|m| {
            let i = m.items.iter().position(|i| !i.frames.is_empty()).unwrap();
            m.items[i].frames[0].sha256 = "22".repeat(32);
        }),
        Err(format!("{frames}: the earlier set's frames changed, went or moved"))
    );
    assert_eq!(
        with(|m| {
            let i = m.items.iter().position(|i| !i.frames.is_empty()).unwrap();
            m.items[i].frames.swap(0, 1);
        }),
        Err(format!("{frames}: the earlier set's frames changed, went or moved")),
        "a frames file moved: what is read by its place would differ"
    );
    assert_eq!(
        with(|m| {
            let i = m.items.iter().position(|i| !i.frames.is_empty()).unwrap();
            m.items[i].frames.remove(0);
        }),
        Err(format!("{frames}: the earlier set's frames changed, went or moved"))
    );
}
