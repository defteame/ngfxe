// SPDX-License-Identifier: MPL-2.0

//! What a phone can do that not every phone can, as the apps are told it (`ngfxe_catalogue::face::FaceAbilities`):
//! every model they offer states its software's, the statements agree with what its builds record, and its faces carry
//! them. What nobody has read counts as able, so it is offered.

#![cfg(feature = "upp")] // the pinned entries are the upp family's

use std::collections::BTreeSet;

use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::catalogue::Catalogue;
use ngfxe_catalogue::face::{FaceAbilities, board_face};
use ngfxe_catalogue::support::table;
use ngfxe_desc::content::ContentKind;
use ngfxe_desc::{Abilities, CableLists, Capabilities, Family, FamilyStatus, NetProgram, Product};

/// A phone with all of them.
const ALL: FaceAbilities = FaceAbilities {
    multimedia: true,
    java: true,
    browser: true,
    html: true,
    pages_end_browser: false,
    pages_slow: false,
    long_start_s: None,
    files: true,
    lists: CableLists::ALL,
    content: true,
    folders: true,
    drives: false,
    camera: true,
    infrared: true,
    packet_data: true,
    battery_charge: true,
    mail: NetProgram::No,
    stream: NetProgram::No,
    sync: NetProgram::No,
};

fn product(designator: &str) -> &'static Product {
    CATALOGUE
        .products()
        .find(|p| p.designator == designator)
        .unwrap_or_else(|| panic!("{designator}: built in"))
}

/// No offer of the apps' rests on what nobody has looked at.
#[test]
fn every_model_the_apps_offer_states_its_abilities() {
    for m in table().models {
        let a = product(&m.product).abilities;
        assert!(a.multimedia.value().is_some(), "{}: multimedia messages", m.product);
        assert!(a.java.value().is_some(), "{}: Java apps", m.product);
        assert!(a.browser.value().is_some(), "{}: a browser", m.product);
        assert!(a.html.value().is_some(), "{}: HTML pages", m.product);
        assert!(a.files.value().is_some(), "{}: files", m.product);
        // one that keeps files on a card has its lists read there, over no cable
        let by_files = a.card_menu.value().is_some();
        assert!(by_files || a.lists.value().is_some(), "{}: its lists", m.product);
        // what is said of its apps on the card stands under the way there
        assert!(
            by_files || a.card_apps_numbered.value() != Some(true),
            "{}: its card",
            m.product
        );
    }
}

/// A model whose browser reads HTML has a browser, and so has one whose builds' settings form is known: the operator's
/// settings are its browser's.
#[test]
fn a_model_that_reads_pages_or_takes_settings_has_a_browser() {
    let mut n = 0;
    for p in CATALOGUE.products() {
        let settings = p
            .shared_builds()
            .filter_map(|b| b.content)
            .any(|c| c.settings_ota.value().is_some());
        if p.abilities.html.value() == Some(true) || settings {
            assert_eq!(p.abilities.browser.value(), Some(true), "{}", p.designator);
            n += 1;
        }
    }
    assert!(n >= 4, "the reference phones at least");
}

/// A model with a build that takes a Java app by some route runs Java apps.
#[test]
fn a_model_that_takes_java_apps_runs_them() {
    let mut n = 0;
    for p in CATALOGUE.products() {
        let takes = |c: &ngfxe_desc::content::ContentCaps| c.routes_of(ContentKind::MidletSuite).next().is_some();
        if p.shared_builds().filter_map(|b| b.content).any(takes) {
            assert_eq!(p.abilities.java.value(), Some(true), "{}", p.designator);
            n += 1;
        }
    }
    assert!(n >= 4, "the reference phones at least");
}

/// Of the phones the apps offer, those with a streaming player, and how each gets its access point: no other is offered
/// the operator's streaming server.
#[test]
fn the_models_with_a_streaming_player() {
    let mut with: Vec<(&str, bool, bool)> = CATALOGUE
        .products()
        .filter_map(|p| p.abilities.stream.value().map(|s| (p.designator, s)))
        .filter(|(_, s)| *s != NetProgram::No)
        .map(|(d, s)| (d, s.sent(), s.menu().is_some()))
        .collect();
    with.sort_unstable();
    let mut want = Vec::new();
    if cfg!(feature = "wd2") {
        want.push(("NHL-10", false, true));
    }
    if cfg!(feature = "tiku") {
        want.push(("RH-12", true, false));
    }
    if cfg!(feature = "wd2") {
        want.push(("RH-51", true, false));
    }
    assert_eq!(with, want);
    // and every phone offered has been looked at
    for m in table().models {
        assert!(
            product(&m.product).abilities.stream.value().is_some(),
            "{}: a streaming player",
            m.product
        );
    }
}

/// The models whose browser some pages end, whose new phones the apps start with pages converted: each reads HTML,
/// as no other page was seen to do it.
#[test]
fn the_models_whose_browser_some_pages_end() {
    let mut with: Vec<&str> = CATALOGUE
        .products()
        .filter(|p| p.abilities.pages_end_browser.value() == Some(true))
        .inspect(|p| assert_eq!(p.abilities.html.value(), Some(true), "{}", p.designator))
        .map(|p| p.designator)
        .collect();
    with.sort_unstable();
    let mut want = Vec::new();
    if cfg!(feature = "wd2") {
        want.extend(["NHL-10", "RH-51"]);
    }
    if cfg!(feature = "upp-omap1") {
        want.push("RM-12");
    }
    assert_eq!(with, want);
    // and its faces say so
    for p in CATALOGUE.products() {
        for b in p.boards {
            let says = board_face(&CATALOGUE, b).is_ok_and(|f| f.abilities.pages_end_browser);
            assert_eq!(says, with.contains(&p.designator), "{}", b.id);
        }
    }
}

/// The models measured to keep a person waiting a minute and longer for an article as its site sends it, whose new
/// phones the apps start with pages converted. The others are not measured, and say so.
#[test]
fn the_models_whose_articles_come_slowly() {
    let mut with: Vec<&str> = CATALOGUE
        .products()
        .filter(|p| p.abilities.pages_slow.value() == Some(true))
        .inspect(|p| assert_ne!(p.abilities.html.value(), Some(false), "{}", p.designator))
        .map(|p| p.designator)
        .collect();
    with.sort_unstable();
    let want: &[&str] = if cfg!(feature = "upp-omap1") {
        &["RA-2", "RM-12"]
    } else {
        &[]
    };
    assert_eq!(with, want);
    // and its faces say so
    for p in CATALOGUE.products() {
        for b in p.boards {
            let says = board_face(&CATALOGUE, b).is_ok_and(|f| f.abilities.pages_slow);
            assert_eq!(says, with.contains(&p.designator), "{}", b.id);
        }
    }
}

/// Each model that keeps the pages its browser opened, with the way to clear them.
const KEEP_PAGES: &[(&str, &str)] = &[
    ("NHL-4JX", "Services › Clear the cache"),
    ("NHM-7", "Services › Clear the cache"),
    ("RH-19", "Services › Clear the cache"),
    ("RM-37", "Services › Clear the cache"),
];

/// The models whose browser shows a page it has opened before without asking the network again, and the way their menus
/// clear such pages. Those with no browser have none to clear.
#[test]
fn the_models_that_keep_pages() {
    let mut with: Vec<(&str, &str)> = CATALOGUE
        .products()
        .filter_map(|p| Some((p.designator, p.abilities.cache_menu.value().flatten()?)))
        .collect();
    with.sort_unstable();
    assert_eq!(with, KEEP_PAGES);
    for p in CATALOGUE.products() {
        if p.abilities.browser.value() == Some(false) {
            assert_eq!(p.abilities.cache_menu.value(), None, "{}", p.designator);
        }
    }
}

/// The models whose idle screen takes a minute and longer to stand, which the apps start as fast as the computer can
/// unless a person chose otherwise.
#[test]
fn the_models_that_take_long_to_start() {
    let long = |p: &Product| p.abilities.long_start_s.value();
    let mut with: Vec<&str> = CATALOGUE
        .products()
        .filter(|p| long(p).is_some())
        .map(|p| p.designator)
        .collect();
    with.sort_unstable();
    let want: &[&str] = if cfg!(feature = "upp-omap1") {
        &["RA-2", "RM-12"]
    } else {
        &[]
    };
    assert_eq!(with, want);
    // and its faces say so
    for p in CATALOGUE.products() {
        for b in p.boards {
            let says = board_face(&CATALOGUE, b).unwrap().abilities.long_start_s;
            assert_eq!(says, long(p), "{}", b.id);
            assert!(says.is_none_or(|s| s >= 60), "{}: a minute and longer", b.id);
        }
    }
}

/// A model with a build whose folders are known keeps files.
#[test]
fn a_model_with_folders_keeps_files() {
    let mut n = 0;
    for p in CATALOGUE.products() {
        if p.shared_builds()
            .filter_map(|b| b.content)
            .any(|c| !c.folders.is_empty())
        {
            assert_eq!(p.abilities.files.value(), Some(true), "{}", p.designator);
            n += 1;
        }
    }
    assert!(n >= 4, "the reference phones at least");
}

/// Each model's, on every board of it: the four with all of them, one with no infrared, one with no camera either, one
/// that takes cards alone and has infrared, a browser for WAP pages, packet data and its lists, and the three that have
/// none and give a computer their contacts alone.
#[test]
fn a_face_carries_its_model_s_abilities() {
    let with = |sync| FaceAbilities { sync, ..ALL };
    let no_infrared = FaceAbilities { infrared: false, ..ALL };
    let none = FaceAbilities {
        multimedia: false,
        java: false,
        // WAP pages alone
        browser: true,
        html: false,
        pages_end_browser: false,
        pages_slow: false,
        long_start_s: None,
        files: false,
        lists: CableLists::ALL,
        content: false,
        folders: false,
        drives: false,
        camera: false,
        infrared: true,
        // its radio has GPRS
        packet_data: true,
        battery_charge: true,
        mail: NetProgram::No,
        stream: NetProgram::No,
        sync: NetProgram::No,
    };
    // nor infrared, nor a browser, nor packet data
    let contacts = FaceAbilities {
        infrared: false,
        browser: false,
        packet_data: false,
        lists: CableLists::CONTACTS,
        ..none
    };
    for (designator, want) in [
        ("RH-20", with(NetProgram::SENT_ALONE_BESIDE)),
        ("RM-37", with(NetProgram::Sent)),
        ("NHL-4JX", with(NetProgram::Sent)),
        ("NPL-5", with(NetProgram::SENT_ALONE_BESIDE)),
        (
            "RH-37",
            FaceAbilities {
                sync: NetProgram::SentAlone,
                ..no_infrared
            },
        ),
        (
            "RH-19",
            FaceAbilities {
                camera: false,
                ..no_infrared
            },
        ),
        // cards from a computer, and no file
        ("NHM-7", FaceAbilities { content: true, ..none }),
        ("RH-64", contacts),
        ("RM-4", contacts),
        ("RH-18", contacts),
    ] {
        for b in product(designator).boards {
            // its e-mail program: `a_face_says_which_e_mail_and_sync_programs_the_phone_has`
            let has = board_face(&CATALOGUE, b).map(|f| FaceAbilities {
                mail: want.mail,
                ..f.abilities
            });
            assert_eq!(has, Ok(want), "{}", b.id);
        }
    }
}

/// The phones whose contacts are read from their memory, and where they are in it: below the last 64 KiB of the flash,
/// which hold what is the phone's own and which nothing here reads.
#[test]
fn the_models_whose_contacts_are_read_from_their_memory() {
    let with = CATALOGUE.products().filter_map(|p| {
        let a = p.abilities.contacts_in.value().flatten()?;
        assert_eq!(
            p.abilities.lists.value(),
            Some(CableLists::CONTACTS),
            "{}",
            p.designator
        );
        Some((p.designator, a.at, a.at + a.len))
    });
    assert_eq!(with.collect::<Vec<_>>(), [("RH-64", 0x003C_0000, 0x003F_0000)]);
}

/// A computer reaches the folders of a phone that takes content by a route into them; an inbox alone is none, and no
/// phone has the one without the other.
#[test]
fn folders_are_reached_where_a_route_writes_into_them() {
    for p in CATALOGUE.products() {
        let into = p
            .shared_builds()
            .filter_map(|b| b.content)
            .flat_map(|c| c.routes)
            .any(|r| r.recipe.into_folders());
        assert_eq!(p.opens_folders(), into, "{}", p.designator);
        assert!(p.takes_content() || !into, "{}", p.designator);
    }
}

/// Drives are reached where a route writes onto them: the 7610's, the 9500's and the 7710's over the USB cable. The 6600's
/// infrared fills its Inbox alone.
#[cfg(all(feature = "wd2", feature = "upp-omap1"))]
#[test]
fn drives_are_reached_where_a_route_writes_onto_them() {
    let on: Vec<&str> = CATALOGUE
        .products()
        .filter(|p| p.opens_drives())
        .map(|p| p.designator)
        .collect();
    assert_eq!(on, ["RH-51", "RA-2", "RM-12"]);
    for b in on.iter().flat_map(|p| product(p).boards) {
        let a = board_face(&CATALOGUE, b).map(|f| f.abilities);
        assert!(a.is_ok_and(|a| a.drives && !a.folders && a.content), "{}", b.id);
    }
}

/// A face says whether its board has a buzzer, whose sound a person may choose: of the phones the apps offer, the 1100
/// and the 8310.
#[test]
fn a_face_says_whether_the_phone_has_a_buzzer() {
    let with: Vec<&str> = table()
        .models
        .iter()
        .map(|m| product(&m.product))
        .filter(|p| {
            p.boards
                .iter()
                .any(|b| board_face(&CATALOGUE, b).is_ok_and(|f| f.buzzer))
        })
        .map(|p| p.designator)
        .collect();
    assert_eq!(with, ["RH-18", "NHM-7"]);
}

/// A face says whether its board has Bluetooth, where a wireless headset can be near the phone.
#[test]
fn a_face_says_whether_the_phone_has_bluetooth() {
    let with: BTreeSet<&str> = CATALOGUE
        .boards()
        .filter(|b| board_face(&CATALOGUE, b).is_ok_and(|f| f.bluetooth))
        .filter_map(|b| CATALOGUE.product_of(b.id))
        .map(|p| p.designator)
        .collect();
    let mut want = BTreeSet::new();
    if cfg!(feature = "tiku") {
        want.insert("RH-12");
    }
    if cfg!(feature = "wd2") {
        want.extend(["NHL-10", "RH-51"]);
    }
    if cfg!(feature = "upp-omap1") {
        want.extend(["RA-2", "RM-12"]);
    }
    assert_eq!(with, want);
}

/// A phone's battery can start at a given charge where its family's node crate runs one, and stays full everywhere
/// else. A board whose UI node is not its step node has no face yet and is passed over.
#[test]
fn a_battery_starts_at_a_given_charge_where_the_family_runs_one() {
    let mut can = 0;
    for f in CATALOGUE.families {
        let boards = f.products.iter().flat_map(|p| p.boards.iter().copied());
        for b in boards.filter(|b| b.ui_node.id == b.step_node.id) {
            let want = b.battery.is_some() && f.capabilities.battery_charge.contains(&b.step_node.silicon.soc);
            assert_eq!(
                board_face(&CATALOGUE, b).map(|f| f.abilities.battery_charge),
                Ok(want),
                "{}",
                b.id
            );
            can += usize::from(want);
        }
    }
    assert!(can >= 4, "the reference phones at least");
}

/// Which phones have an e-mail and a Sync program of their own, whether each takes its settings over the air, and
/// whether a person has to know something at the e-mail program's first opening.
#[test]
fn a_face_says_which_e_mail_and_sync_programs_the_phone_has() {
    for (designator, has, sent, first, sync) in [
        ("RH-51", true, true, false, true),
        ("NHL-10", true, true, false, true),
        ("RH-12", true, true, true, true),
        ("RH-37", true, true, true, true),
        ("RM-30", true, true, true, true),
        ("NPL-5", true, true, false, true),
        ("RH-20", true, false, false, true),
        ("RH-18", false, false, false, false),
        ("RM-37", false, false, false, true),
        ("NHL-4JX", false, false, false, true),
        ("RH-19", false, false, false, false),
        ("NHM-7", false, false, false, false),
    ] {
        // a build without its family lists no such phone
        for p in CATALOGUE.products().filter(|p| p.designator == designator) {
            for b in p.boards {
                let able = board_face(&CATALOGUE, b).unwrap().abilities;
                let mail = able.mail;
                assert_eq!(
                    (
                        mail != NetProgram::No,
                        mail.sent(),
                        mail.first_opening().is_some(),
                        able.sync.sent()
                    ),
                    (has, sent, first, sync),
                    "{}",
                    b.id
                );
            }
        }
    }
}

/// What nobody has read of a model counts as able, beside what its board and its builds record.
#[test]
fn what_is_not_known_is_offered() {
    let real = product("NHM-7");
    let unread: &'static Product = Box::leak(Box::new(Product {
        abilities: Abilities::unread("a test's"),
        ..*real
    }));
    let family: &'static Family = Box::leak(Box::new(Family {
        name: "a test's",
        products: Box::leak(Box::new([unread])),
        status: FamilyStatus::Sketch,
        machine_digests: &[],
        capabilities: Capabilities::NONE,
    }));
    let catalogue = Catalogue {
        families: Box::leak(Box::new([family])),
    };
    let face = board_face(&catalogue, real.boards[0]).expect("a face");
    assert_eq!(
        face.abilities,
        FaceAbilities {
            folders: false,
            drives: false,
            camera: false,
            // a family that models nothing runs no battery
            battery_charge: false,
            ..ALL
        }
    );
}
