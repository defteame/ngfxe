// SPDX-License-Identifier: MPL-2.0

//! What the app says of what a phone takes from a computer (`image::takes`), held against every build's content caps: a kind
//! is said where the build has a route that gives it a place on the phone, and nowhere else. So is what a way chosen
//! under *Send by* does not take (`image::send_ways`), with the way it goes instead.

use ngfxe_app_shell::image::{send_ways, takes};
use ngfxe_catalogue::caps;
use ngfxe_desc::content::{ContentCaps, ContentKind, InstallRecipe, Transport};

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

#[test]
fn what_a_way_does_not_take_is_said_with_the_way_it_goes() {
    let mut said = 0;
    for c in caps::all() {
        for (way, t) in send_ways(c).iter().zip(by_send_way(c)) {
            // the words of the kinds that no route of this link gives a place, and of those that one does
            let kept = |by: bool| {
                let routes = c.routes.iter();
                let routes = routes.filter(|r| !matches!(r.recipe, InstallRecipe::FsPathInto));
                let of = routes.filter(|r| (r.transport == t) == by);
                of.filter_map(|r| words(r.kind)).collect::<Vec<_>>()
            };
            let taken = kept(true);
            let all = way.others.join(" ");
            for w in kept(false) {
                let there = all.to_lowercase().contains(&w.to_lowercase());
                assert_eq!(there, !taken.contains(&w), "{} by {:?}: {w} in {all:?}", c.id, way.via);
            }
            for w in taken {
                assert!(
                    !all.to_lowercase().contains(&w.to_lowercase()),
                    "{}: {w} in {all:?}",
                    c.id
                );
            }
            for one in &way.others {
                assert!(
                    one.starts_with(char::is_uppercase) && one.ends_with('.'),
                    "{}: {one}",
                    c.id
                );
            }
            said += way.others.len();
        }
    }
    assert!(said > 0, "no build has a kind that a way of its own does not take");
}

/// The build's links as `send_ways` has them: the FBUS cable first.
fn by_send_way(caps: &ContentCaps) -> Vec<Transport> {
    let mut links: Vec<Transport> = caps.transports.iter().map(|t| t.transport).collect();
    links.sort_by_key(|t| *t != Transport::Fbus);
    links
}

/// The 6230 by infrared: it takes the files its Gallery keeps, and no app.
#[cfg(feature = "tiku")]
#[test]
fn an_app_that_infrared_does_not_take_is_installed_over_the_cable() {
    use ngfxe_app_model::content::Via;
    let ways = send_ways(caps::by_id("rh12-v0550").expect("a build of the catalogue"));
    let by = |via: Via| ways.iter().find(|w| w.via == via).expect("a way of its own");
    assert_eq!(by(Via::Infrared).others, ["Java apps are installed over the cable."]);
}
