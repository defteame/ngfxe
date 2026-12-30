// SPDX-License-Identifier: MPL-2.0

//! The content caps of a build as a frontend finds them: by the image identity's designator and version spelling, over
//! the enabled families: the builds whose caps were measured (the six tested builds, the 7250i's 5.41, the 3220's
//! 06.22, the 6020's 05.22, the 3100's 06.31 and 03.10), and nothing else.

use ngfxe_desc::content::{ContentKind, Transport};

#[test]
fn a_build_is_found_by_its_identity_s_spelling() {
    for (designator, version, id) in [
        ("RH-20", "a4.08", "rh20-0408"),
        ("RH-20", "6.34", "rh20-0634"),
        ("RM-37", "3.10", "rm37-0310"),
        ("RM-37", "04.10", "rm37-0410"),
        ("RM-37", "4.20", "rm37-0420"),
        ("RM-37", "4.40", "rm37-0440"),
        ("NHL-4JX", "5.41", "nhl4jx-v0541"),
        ("RH-37", "06.22", "rh37-v0622"),
        ("RM-30", "05.22", "rm30-v0522"),
        ("RH-19", "6.31", "rh19-v0631"),
        ("RH-19", "03.10", "rh19-v0310"),
        ("NHM-7", "06.20", "nhm7-v0620"),
    ] {
        let c = ngfxe_catalogue::content_caps(designator, version)
            .unwrap_or_else(|| panic!("{designator} {version}: no content caps"));
        assert_eq!(c.id, id);
    }
    assert!(
        ngfxe_catalogue::content_caps("RH-20", "5.02").is_none(),
        "a build nobody measured"
    );
    assert!(ngfxe_catalogue::content_caps("RM-37", "not a version").is_none());
    assert!(ngfxe_catalogue::content_caps("NHM-2", "4.08").is_none());
    assert!(
        ngfxe_catalogue::content_caps("RH-37", "4.94").is_none(),
        "a 3220 build nobody measured"
    );
}

/// The wd2 family's two (its feature `wd2`): the form of the operator's settings each takes is known, and the links that
/// put files and programs on each.
#[cfg(feature = "wd2")]
#[test]
fn the_wd2_builds_take_the_operator_s_settings_files_and_programs() {
    use ngfxe_desc::content::{InstallRecipe, SettingsOta};
    // the links that carry files to each
    for (designator, version, id, links) in [
        (
            "RH-51",
            "4.0421.4",
            "rh51-v4.0421.4",
            &[Transport::Usb, Transport::Bluetooth][..],
        ),
        (
            "NHL-10",
            "5.53.0",
            "nhl10-v5.53.0",
            &[Transport::Irda, Transport::Bluetooth][..],
        ),
    ] {
        let c = ngfxe_catalogue::content_caps(designator, version)
            .unwrap_or_else(|| panic!("{designator} {version}: no content caps"));
        assert_eq!(c.id, id);
        // the OTA settings format names no HTTP proxy: their browsers would open each site themselves, past the gateway
        assert_eq!(
            c.settings_ota.value(),
            Some(SettingsOta::ClientProvisioningByName),
            "{id}"
        );
        let given: Vec<Transport> = c.transports.iter().map(|t| t.transport).collect();
        assert_eq!(given, links, "{id}");
        assert!(
            c.transports
                .iter()
                .all(|t| t.before.is_empty() == (t.transport == Transport::Usb)),
            "{id}: how it goes on; the cable needs no menu"
        );
        assert!(c.folders.is_empty(), "{id}");
        for &t in links {
            // an app of either kind, a picture and a tone; the Inbox takes a card and an entry too, a drive any file
            let own = match t {
                Transport::Usb => &[ContentKind::ThreeGp, ContentKind::File],
                _ => &[ContentKind::VCard, ContentKind::VCalendar],
            };
            let both = [
                ContentKind::MidletSuite,
                ContentKind::SymbianApp,
                ContentKind::Jpeg,
                ContentKind::Midi,
            ];
            for &k in both.iter().chain(own) {
                assert!(
                    c.routes_of(k).any(|r| r.transport == t),
                    "{id}: {} over {t:?}",
                    k.words()
                );
            }
        }
        for r in c.routes {
            assert!(links.contains(&r.transport), "{id}: {r:?}");
            let asks = match r.recipe {
                InstallRecipe::ObexInbox { .. } => true,
                InstallRecipe::PcSuiteFile { open, card, .. } => {
                    assert_eq!(open, r.kind.is_app(), "{id}: {r:?}");
                    assert_eq!(card.is_none(), open, "{id}: a program not on the card: {r:?}");
                    // its Gallery has the card's files and the phone's own in one
                    assert!(card.is_none_or(|c| c.lands == r.lands), "{id}: {r:?}");
                    open
                }
                _ => panic!("{id}: {r:?}"),
            };
            assert_eq!(!r.after.is_empty(), asks, "{id}: what the phone asks: {r:?}");
        }
    }
}

/// The upp-omap1 family's builds: the form of the operator's settings each takes is known, and the links that put files and
/// programs on each. A program opened over the cable stays a file on the phone's own drive; every other file goes to the
/// memory card where one is in.
#[cfg(feature = "upp-omap1")]
#[test]
fn the_two_processor_phones_take_the_operator_s_settings_files_and_programs() {
    use ngfxe_desc::content::{InstallRecipe, SettingsOta};
    let (nine, seven) = (
        &[Transport::Usb, Transport::Bluetooth, Transport::Irda][..],
        &[Transport::Usb, Transport::Bluetooth][..],
    );
    for (product, version, id, links) in [
        ("RA-2", "4.55.01", "ra2-v4.55.01", nine),
        ("RM-12", "2.300", "rm12-v2.300", seven),
    ] {
        let c = ngfxe_catalogue::content_caps(product, version).expect("its caps");
        assert_eq!(c.id, id);
        // the OTA settings format names a WAP gateway: their browser speaks HTTP to a proxy; and of two access points
        // they start with the one that has none
        assert_eq!(
            c.settings_ota.value(),
            Some(SettingsOta::ClientProvisioningThroughProxy),
            "{id}"
        );
        let given: Vec<Transport> = c.transports.iter().map(|t| t.transport).collect();
        assert_eq!(given, links, "{id}");
        let menu = |t: &ngfxe_desc::content::TransportCaps| !t.before.is_empty();
        assert!(
            c.transports.iter().all(|t| menu(t) == (t.transport != Transport::Usb)),
            "{id}"
        );
        for &t in links {
            let own = match t {
                Transport::Usb => &[ContentKind::Mp3, ContentKind::ThreeGp, ContentKind::File],
                _ => &[ContentKind::VCard, ContentKind::VCalendar][..],
            };
            let both = [ContentKind::MidletSuite, ContentKind::SymbianApp, ContentKind::Jpeg];
            for &k in both.iter().chain(own) {
                assert!(
                    c.routes_of(k).any(|r| r.transport == t),
                    "{id}: {} over {t:?}",
                    k.words()
                );
            }
        }
        for r in c.routes {
            let asks = match r.recipe {
                InstallRecipe::ObexInbox { .. } => true,
                InstallRecipe::PcSuiteFile { card, open, stays, .. } => {
                    let app = r.kind.is_app();
                    assert_eq!((card.is_none(), open, stays), (app, app, app), "{id}: {r:?}");
                    assert!(card.is_none_or(|c| c.lands.starts_with("Memory card")), "{id}: {r:?}");
                    assert!(app || r.lands.starts_with("My files › "), "{id}: {r:?}");
                    open
                }
                _ => panic!("{id}: {r:?}"),
            };
            assert_eq!(!r.after.is_empty(), asks, "{id}: what the phone asks: {r:?}");
            // the phone's list tells of a program from its Inbox alone
            assert_eq!(
                r.listed(),
                r.kind.is_app() && r.transport != Transport::Usb,
                "{id}: {r:?}"
            );
        }
        assert_eq!(c.card_drive(), Some("D:"), "{id}");
        assert!(c.syncs.iter().all(|s| s.unversioned && !s.notes), "{id}");
    }
}

/// A Java app sent into this phone's Inbox stays a file it doesn't open: no link offers it that way.
#[cfg(feature = "tiku")]
#[test]
fn no_link_puts_a_java_app_into_an_inbox_that_doesn_t_open_it() {
    use ngfxe_desc::content::InstallRecipe;
    let c = ngfxe_catalogue::content_caps("RH-12", "05.50").expect("its caps");
    let ways: Vec<&InstallRecipe> = c.routes_of(ContentKind::MidletSuite).map(|r| &r.recipe).collect();
    assert!(!ways.is_empty(), "it takes Java apps");
    assert!(
        !ways.iter().any(|w| matches!(w, InstallRecipe::ObexInbox { .. })),
        "{ways:?}"
    );
}

/// A build that puts files onto its memory card says by which letter the phone knows the card's drive: every such route
/// names it, and all of them the same.
#[test]
fn every_route_onto_a_card_names_its_drive() {
    for c in ngfxe_catalogue::caps::all() {
        for r in c.routes.iter().filter(|r| r.recipe.onto_drives()) {
            let drive = r.recipe.card_drive();
            assert!(drive.is_some(), "{}: {r:?}", c.id);
            assert_eq!(drive, c.card_drive(), "{}: {r:?}", c.id);
        }
    }
}

/// A build that takes its links in order has the cable's routes before Bluetooth's, for every kind; one with the FBUS
/// cable leaves the choice to its person, whatever else it has.
#[test]
fn usb_comes_before_bluetooth() {
    use ngfxe_desc::content::Transport as Link;
    for c in ngfxe_catalogue::caps::all() {
        let own = |l| c.transport(l).is_some();
        let newer = own(Link::Usb) || own(Link::Bluetooth);
        assert_eq!(c.in_order(), newer && !own(Link::Fbus), "{}", c.id);
        for r in c.routes.iter().filter(|r| r.transport == Link::Usb) {
            let first = c
                .routes_of(r.kind)
                .find(|r| matches!(r.transport, Link::Usb | Link::Bluetooth));
            assert_eq!(first.map(|r| r.transport), Some(Link::Usb), "{}: {:?}", c.id, r.kind);
        }
    }
}

/// The builds whose files were seen to arrive at a PC, and by which link; no other build has a PC there for it.
#[test]
fn the_builds_that_send_files_are_the_ones_seen_to() {
    let mut sends: Vec<(&str, Vec<Transport>)> = ngfxe_catalogue::caps::all()
        .filter(|c| !c.sends.is_empty())
        .map(|c| (c.id, c.sends.iter().map(|s| s.transport).collect()))
        .collect();
    sends.sort_by_key(|(id, _)| *id);
    let by_air = [
        (
            "nhl10-v5.53.0",
            cfg!(feature = "wd2"),
            vec![Transport::Irda, Transport::Bluetooth],
        ),
        ("nhl4jx-v0541", true, vec![Transport::Irda]),
        ("nhm7-v0620", true, vec![Transport::Irda]),
        ("npl5-v0317", true, vec![Transport::Irda]),
        (
            "ra2-v4.55.01",
            cfg!(feature = "upp-omap1"),
            vec![Transport::Bluetooth, Transport::Irda],
        ),
        (
            "rh12-v0550",
            cfg!(feature = "tiku"),
            vec![Transport::Irda, Transport::Bluetooth],
        ),
        ("rh20-0408", true, vec![Transport::Irda]),
        ("rh20-0634", true, vec![Transport::Irda]),
        ("rh51-v4.0421.4", cfg!(feature = "wd2"), vec![Transport::Bluetooth]),
        ("rm12-v2.300", cfg!(feature = "upp-omap1"), vec![Transport::Bluetooth]),
        ("rm30-v0352", true, vec![Transport::Irda]),
        ("rm30-v0522", true, vec![Transport::Irda]),
        ("rm37-0310", true, vec![Transport::Irda]),
        ("rm37-0410", true, vec![Transport::Irda]),
        ("rm37-0420", true, vec![Transport::Irda]),
        ("rm37-0440", true, vec![Transport::Irda]),
    ];
    let want: Vec<_> = by_air
        .into_iter()
        .filter(|(_, here, _)| *here)
        .map(|(id, _, links)| (id, links))
        .collect();
    assert_eq!(sends, want);
}

/// The page says of these builds alone that they install Symbian apps.
#[test]
fn the_builds_that_install_symbian_apps_are_symbian_s() {
    let mut install: Vec<&str> = ngfxe_catalogue::caps::all()
        .filter(|c| c.has_a_place_for(ContentKind::SymbianApp))
        .map(|c| c.id)
        .collect();
    install.sort_unstable();
    let want: Vec<&str> = [
        ("nhl10-v5.53.0", cfg!(feature = "wd2")),
        ("ra2-v4.55.01", cfg!(feature = "upp-omap1")),
        ("rh51-v4.0421.4", cfg!(feature = "wd2")),
        ("rm12-v2.300", cfg!(feature = "upp-omap1")),
    ]
    .into_iter()
    .filter_map(|(id, here)| here.then_some(id))
    .collect();
    assert_eq!(install, want);
}

/// A Symbian app is a file to this phone: it goes into a folder a person chose, and is not installed.
#[cfg(feature = "tiku")]
#[test]
fn a_symbian_app_kept_as_a_file_is_not_installed() {
    let c = ngfxe_catalogue::content_caps("RH-12", "05.50").expect("its caps");
    assert!(c.takes(ContentKind::SymbianApp));
    assert!(!c.has_a_place_for(ContentKind::SymbianApp));
}

/// The builds synchronised with a PC in a run, and by which link; no other build is offered it.
#[test]
fn the_builds_that_synchronise_with_a_pc_are_the_ones_seen_to() {
    let mut syncs: Vec<(&str, Vec<Transport>)> = ngfxe_catalogue::caps::all()
        .filter(|c| !c.syncs.is_empty())
        .map(|c| (c.id, c.syncs.iter().map(|s| s.transport).collect()))
        .collect();
    syncs.sort_by_key(|s| s.0);
    let want: Vec<_> = [
        ("npl5-v0317", vec![Transport::Irda], true),
        (
            "ra2-v4.55.01",
            vec![Transport::Usb, Transport::Bluetooth],
            cfg!(feature = "upp-omap1"),
        ),
        ("rh12-v0550", vec![Transport::Usb], cfg!(feature = "tiku")),
        ("rh20-0634", vec![Transport::Irda], true),
        ("rh37-v0622", vec![Transport::Fbus], true),
        (
            "rh51-v4.0421.4",
            vec![Transport::Usb, Transport::Bluetooth],
            cfg!(feature = "wd2"),
        ),
        (
            "rm12-v2.300",
            vec![Transport::Usb, Transport::Bluetooth],
            cfg!(feature = "upp-omap1"),
        ),
        ("rm30-v0352", vec![Transport::Irda], true),
        ("rm30-v0522", vec![Transport::Fbus, Transport::Irda], true),
    ]
    .into_iter()
    .filter(|w| w.2)
    .map(|w| (w.0, w.1))
    .collect();
    assert_eq!(syncs, want);
}

/// A Sync program is left out by its build's fact, and with it that of every version of the phone nobody measured.
#[test]
fn a_sync_program_is_left_out_by_a_version_s_fact() {
    let off = |product, version| {
        let id = ngfxe_catalogue::FirmwareIdentity {
            product: Some(product),
            version: Some(version),
            product_type: None,
            key: None,
        };
        let r = ngfxe_catalogue::resolve(&id, None).expect("a machine");
        r.sync_off().map(|s| s.why)
    };
    let why = off("RH-20", "4.08").expect("left out");
    assert!(why.ends_with('.'), "whole sentences: {why}");
    assert_eq!(off("RH-20", "5.15"), Some(why), "nobody measured it");
    for (product, version) in [
        ("RH-20", "6.34"),
        ("RM-37", "4.40"),
        ("RM-37", "9.99"),
        ("NPL-5", "3.17"),
    ] {
        assert_eq!(off(product, version), None, "{product} {version}");
    }
}

/// The caps serialise (`ngfxe-desc`'s `serde` feature), so a family's caps can be shipped as data: each build's id,
/// designator, version, routes and limits, each fact with its tag and citation (a survey's, or the build's own record).
#[test]
fn the_caps_serialise() {
    for c in ngfxe_catalogue::caps::all() {
        let v = serde_json::to_value(c).expect("serialises");
        assert_eq!(v["id"], c.id);
        assert_eq!(v["designator"], c.designator);
        assert!(
            v["routes"].as_array().is_some_and(|r| r.len() == c.routes.len()),
            "{}",
            c.id
        );
        assert!(v["sw"]["Known"][1]["tag"] == "C", "{}: {}", c.id, v["sw"]);
        assert!(
            v["sw"]["Known"][1]["cite"]
                .as_str()
                .is_some_and(|s| s.contains("survey:") || s.starts_with("builds.yaml: the build ")),
            "{}",
            c.id
        );
    }
}

/// The hardware version a phone without one is given is that of its product's first board that has one.
#[test]
fn a_phone_is_given_its_board_s_version() {
    for p in ngfxe_catalogue::CATALOGUE.products() {
        let known = p.boards.iter().find_map(|b| b.hwid.value()).map(|h| h.first);
        for s in p.builds.iter().filter_map(|b| b.content).flat_map(|c| c.syncs) {
            assert_eq!(s.version, known, "{}", p.designator);
        }
    }
}

/// The flat index and the catalogue agree: each registered build's caps are the ones its identity finds both ways.
#[test]
fn the_index_is_the_catalogue_s() {
    let mut n = 0;
    for (_, b) in ngfxe_catalogue::CATALOGUE.builds() {
        let Some(c) = b.content else { continue };
        let version = ngfxe_catalogue::support::version_text(b.mcu_version().unwrap());
        let designator = b.mcu_designator().unwrap();
        let by_catalogue = ngfxe_catalogue::CATALOGUE.content_caps(designator, &version).unwrap();
        let by_index = ngfxe_catalogue::content_caps(designator, &version).unwrap();
        assert!(std::ptr::eq(by_catalogue, c) && std::ptr::eq(by_index, c), "{}", b.id);
        n += 1;
    }
    assert_eq!(n, ngfxe_catalogue::caps::all().count());
}

/// The JSON `s` without its member `"key":{…}` or `"key":[…]` (strings in it hold no unbalanced brace that matters,
/// quotes and escapes are followed).
fn without_member(s: &str, key: &str) -> String {
    let head = format!(",\"{key}\":");
    let Some(at) = s.find(&head) else {
        return s.to_owned();
    };
    let (mut depth, mut in_str, mut esc) = (0u32, false, false);
    for (i, c) in s[at + head.len()..].char_indices() {
        match (in_str, esc, c) {
            (true, true, _) => esc = false,
            (true, false, '\\') => esc = true,
            (true, false, '"') => in_str = false,
            (false, _, '"') => in_str = true,
            (false, _, '{' | '[') => depth += 1,
            (false, _, '}' | ']') => {
                depth -= 1;
                if depth == 0 {
                    let end = at + head.len() + i + 1;
                    return format!("{}{}", &s[..at], &s[end..]);
                }
            }
            _ => {}
        }
    }
    s.to_owned()
}

/// The six tested builds' and the 7250i's caps serialise to pinned JSON (each build's length and FNV-1a fingerprint,
/// the evidence's citations included), so a field added, renamed or moved, or a value changed, shows here. `java` (each
/// build's Java platform) is taken out before the pin and checked on its own: MIDP-1.0 and CLDC-1.0 on all seven, each
/// tagged `C`; so is `browser_home` (the way to the operator's home page): Services › Home on all seven, tagged `C`;
/// `settings_note` (the note the operator's settings bring up): each build's own title, then Options and Save, tagged
/// `C`; and `sends` (the links it sends files by): infrared on all seven, tagged `C`.
#[test]
fn the_seven_builds_caps_serialise_as_they_did() {
    for (id, len, fnv) in [
        ("rh20-0408", 0x28B0, 0x6856_EF1D_88B1_5796),
        ("rh20-0634", 0x288D, 0x85F9_A295_AF17_9BDA),
        ("rm37-0310", 0x2397, 0x0AC2_44E5_4B7E_7B9A),
        ("rm37-0410", 0x2595, 0xDD0B_1091_BA96_7DAE),
        ("rm37-0420", 0x2595, 0x3BD6_9ED7_F266_2CCE),
        ("rm37-0440", 0x2595, 0x850D_CE96_678C_561A),
        ("nhl4jx-v0541", 0x269C, 0xCFD3_6F99_B155_3F85),
    ] {
        let c = ngfxe_catalogue::caps::by_id(id).unwrap_or_else(|| panic!("{id}: its caps"));
        let full = serde_json::to_string(c).expect("serialises");
        let v: serde_json::Value = serde_json::from_str(&full).expect("JSON");
        for part in ["profile", "configuration"] {
            let known = &v["java"][part]["Known"];
            let want = if part == "profile" { "MIDP-1.0" } else { "CLDC-1.0" };
            assert!(
                known[0] == want && known[1]["tag"] == "C",
                "{id}: java {part}: {}",
                v["java"]
            );
        }
        let home = &v["browser_home"]["Known"];
        assert!(
            home[0] == "Services › Home" && home[1]["tag"] == "C",
            "{id}: browser_home: {}",
            v["browser_home"]
        );
        let note = &v["settings_note"]["Known"];
        let title = if id.starts_with("rh20") {
            "Connection settings received"
        } else {
            "Service settings received"
        };
        assert!(
            note[0]["received"] == title && note[0]["save"] == "Options, then Save" && note[1]["tag"] == "C",
            "{id}: settings_note: {}",
            v["settings_note"]
        );
        let sends = v["sends"].as_array().expect("its links");
        assert!(
            sends.len() == 1 && sends[0]["transport"] == "Irda" && sends[0]["ev"]["tag"] == "C",
            "{id}: sends: {sends:?}"
        );
        let mut s = full;
        for part in ["java", "browser_home", "settings_note", "sends"] {
            s = without_member(&s, part);
            assert!(!s.contains(&format!("\"{part}\"")), "{id}: the {part} member taken out");
        }
        assert_eq!(
            (s.len(), ngfxe_digest::fnv::fnv1a64_of(s.as_bytes())),
            (len, fnv),
            "{id}: its caps serialise otherwise than pinned:
{s}"
        );
    }
}
