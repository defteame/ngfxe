// SPDX-License-Identifier: MPL-2.0

//! What the app says of what a phone takes from a computer (`image::takes`), held against every build's content caps: a kind
//! is said where the build has a route that gives it a place on the phone, and nowhere else.

use ngfxe_app_shell::image::takes;
use ngfxe_catalogue::caps;
use ngfxe_desc::content::{ContentCaps, ContentKind, InstallRecipe};

/// The words a kind is said by, one or more of them a kind; none for a file that no app of the phone's is known to open.
fn words(kind: ContentKind) -> Option<&'static str> {
    Some(match kind {
        ContentKind::MidletSuite => "Java",
        ContentKind::SymbianApp => "Symbian",
        ContentKind::Mp3 | ContentKind::Aac => "music",
        ContentKind::ThreeGp => "video clips",
        ContentKind::Midi | ContentKind::NokiaTone => "ringtones",
        ContentKind::Amr => "recordings",
        ContentKind::Jpeg | ContentKind::Gif | ContentKind::Png | ContentKind::Bmp | ContentKind::Wbmp => "pictures",
        ContentKind::VCard => "business cards",
        ContentKind::VCalendar => "calendar entries",
        ContentKind::File => return None,
    })
}

/// The words of every kind that a route of `caps` puts where the phone keeps it, a folder that a person chose aside.
fn by_table(caps: &ContentCaps) -> Vec<&'static str> {
    let kept = caps
        .routes
        .iter()
        .filter(|r| !matches!(r.recipe, InstallRecipe::FsPathInto));
    let mut all: Vec<&str> = kept.filter_map(|r| words(r.kind)).collect();
    all.sort_unstable();
    all.dedup();
    all
}

#[test]
fn every_build_says_what_its_table_takes() {
    let mut every: Vec<&str> = ContentKind::ALL.into_iter().filter_map(words).collect();
    every.sort_unstable();
    every.dedup();
    for c in caps::all() {
        let said = takes(c).unwrap_or_default();
        // its first word is written with a capital, whichever it is
        let low = said.to_lowercase();
        let found: Vec<&str> = every
            .iter()
            .copied()
            .filter(|w| low.contains(&w.to_lowercase()))
            .collect();
        assert_eq!(found, by_table(c), "{}: {said:?}", c.id);
        assert_eq!(said.is_empty(), c.routes.is_empty(), "{}", c.id);
        // it stands at the head of a sentence
        assert!(
            said.is_empty() || said.starts_with(char::is_uppercase),
            "{}: {said}",
            c.id
        );
    }
}

#[test]
fn the_words_as_they_read() {
    let infrared = "Java apps, ringtones, pictures, business cards and calendar entries";
    let cable = "Java apps, ringtones, pictures and business cards";
    let mut want = vec![
        ("nhl4jx-v0541", infrared),
        ("nhm7-v0620", "Business cards"),
        ("npl5-v0317", infrared),
        ("rh19-v0310", cable),
        ("rh20-0634", infrared),
        ("rh37-v0622", cable),
        ("rm30-v0522", infrared),
        ("rm37-0440", infrared),
    ];
    if cfg!(feature = "tiku") {
        want.push((
            "rh12-v0550",
            "Java apps, music, video clips, ringtones, recordings, pictures, business cards and calendar entries",
        ));
    }
    if cfg!(feature = "wd2") {
        want.push((
            "nhl10-v5.53.0",
            "Java and Symbian apps, ringtones, recordings, pictures, business cards and calendar entries",
        ));
        want.push((
            "rh51-v4.0421.4",
            "Java and Symbian apps, music, video clips, ringtones, recordings, pictures, business cards and calendar \
             entries",
        ));
    }
    for (id, said) in want {
        assert_eq!(caps::by_id(id).and_then(takes).as_deref(), Some(said), "{id}");
    }
}
