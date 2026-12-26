// SPDX-License-Identifier: MPL-2.0

//! The family's builds' content caps (`ngfxe_products_upp::content`), in the shape `ngfxe-content` plans with. Every
//! fact cites a namespaced source; every build names its product and version, has the five predefined folders (each
//! reached by an id on drive 1 or a path of aliases) and a route for every kind its transports carry; every route's
//! recipe fits its kind and transport and reaches its folder. A fact is measured on the builds it was run on and
//! derived on the others. The first six builds' values are pinned; a later build (the 3220's 06.22) is held to the same
//! rules and pins its own.

use ngfxe_desc::content::{ContentCaps, ContentKind, FsFolder, InstallRecipe, SettingsOta, Transport};
use ngfxe_desc::{Ev, Fact, FactValue, PartRef, Role, SwVersion, Tag};
use ngfxe_products_upp::content::CAPS;

/// The caps of the build with product `designator` and MCU software `sw`, by the descriptors' lookup.
fn for_build(designator: &str, sw: SwVersion) -> Option<&'static ContentCaps> {
    ngfxe_desc::content::for_build(CAPS, designator, sw)
}

/// The caps of the build the factory names `id` (`"rh20-0408"`).
fn by_id(id: &str) -> Option<&'static ContentCaps> {
    CAPS.iter().copied().find(|c| c.id == id)
}

/// Whether evidence names its source (`Cite::names_source`).
fn cites(ev: &Ev) -> bool {
    ev.cite().names_source()
}

fn fact<T: FactValue>(what: &str, f: &Fact<T>, bad: &mut Vec<String>) {
    match f {
        Fact::Known(_, ev) if !cites(ev) => bad.push(format!("{what}: {:?}", ev.src())),
        Fact::Unknown("") => bad.push(format!("{what}: unknown without a reason")),
        _ => {}
    }
}

#[test]
fn every_content_fact_cites_its_source() {
    let mut bad = Vec::new();
    for c in CAPS {
        fact(&format!("{} sw", c.id), &c.sw, &mut bad);
        fact(&format!("{} settings_ota", c.id), &c.settings_ota, &mut bad);
        fact(&format!("{} settings_note", c.id), &c.settings_note, &mut bad);
        fact(&format!("{} browser_home", c.id), &c.browser_home, &mut bad);
        fact(&format!("{} java profile", c.id), &c.java.profile, &mut bad);
        fact(&format!("{} java configuration", c.id), &c.java.configuration, &mut bad);
        let l = &c.limits;
        fact(&format!("{} file_max", c.id), &l.file_max, &mut bad);
        fact(&format!("{} name_max", c.id), &l.name_max, &mut bad);
        fact(&format!("{} name_forbidden", c.id), &l.name_forbidden, &mut bad);
        fact(&format!("{} jar_max", c.id), &l.jar_max, &mut bad);
        fact(&format!("{} jad_max", c.id), &l.jad_max, &mut bad);
        fact(&format!("{} data_size_max", c.id), &l.data_size_max, &mut bad);
        fact(&format!("{} fbus_write_max", c.id), &l.fbus_write_max, &mut bad);
        for t in c.transports {
            if !cites(&t.ev) {
                bad.push(format!("{} {:?}", c.id, t.transport));
            }
            for s in t.before {
                if !cites(&s.ev) {
                    bad.push(format!("{} step {:?}", c.id, s.text));
                }
            }
        }
        for r in c.routes {
            if !cites(&r.ev) {
                bad.push(format!("{} route {:?} {:?}", c.id, r.kind, r.transport));
            }
            for s in r.after {
                if !cites(&s.ev) {
                    bad.push(format!("{} step {:?}", c.id, s.text));
                }
            }
        }
        for f in c.folders {
            if !cites(&f.ev) {
                bad.push(format!("{} folder {:?}", c.id, f.folder));
            }
        }
    }
    assert!(bad.is_empty(), "facts without a namespaced citation: {bad:#?}");
}

/// Whether the product of `c`'s build has a camera: a board of it with a camera accelerator fitted at its camera host,
/// as the catalogue's card reads one (`ngfxe_catalogue::card`).
fn has_camera(c: &ContentCaps) -> bool {
    ngfxe_products_upp::PRODUCTS
        .iter()
        .filter(|p| p.designator == c.designator)
        .flat_map(|p| p.boards.iter())
        .flat_map(|b| b.nodes.iter())
        .any(|n| {
            n.roles().any(|(part, role)| {
                matches!(role, Role::CameraHost)
                    && part
                        .fit
                        .default_part()
                        .is_some_and(|r| matches!(r, PartRef::CameraHwa(_)))
            })
        })
}

/// What a phone that keeps files takes.
fn check(c: &ContentCaps) {
    // the build's product and version, found both ways
    let sw = c.sw.value().unwrap();
    assert!(std::ptr::eq(for_build(c.designator, sw).unwrap(), c));
    assert!(std::ptr::eq(by_id(c.id).unwrap(), c));
    // the five folders (Photos where the phone has a camera), each reached by an id on drive 1 or a path of two aliases
    // (under the Gallery or Java)
    for role in [
        FsFolder::Games,
        FsFolder::Applications,
        FsFolder::Graphics,
        FsFolder::Photos,
        FsFolder::Tones,
    ] {
        if role == FsFolder::Photos && !has_camera(c) {
            assert!(c.folder(role).is_none(), "{}: a Photos folder without a camera", c.id);
            continue;
        }
        let f = c.folder(role).unwrap_or_else(|| panic!("{} has no {role:?}", c.id));
        if let Some(id) = f.id {
            assert_eq!(id >> 16, 1, "{} {role:?}", c.id);
        }
        assert!(
            f.aliases.is_empty() || (f.aliases.len() == 2 && f.aliases.iter().all(|a| a.starts_with("predef"))),
            "{} {role:?}",
            c.id
        );
        assert!(
            f.id.is_some() || !f.aliases.is_empty(),
            "{} {role:?}: neither an id nor a path",
            c.id
        );
    }
    // a route for every kind its transports carry; a calendar entry only with infrared (only the inbox takes one); an
    // AMR recording, music, a video clip, a Symbian app and any other file on none of these phones
    for k in ContentKind::ALL {
        let none = [
            ContentKind::SymbianApp,
            ContentKind::Amr,
            ContentKind::Mp3,
            ContentKind::Aac,
            ContentKind::ThreeGp,
            ContentKind::File,
        ];
        if none.contains(&k) {
            assert!(!c.takes(k), "{} {k:?}", c.id);
        } else if k != ContentKind::VCalendar || c.transport(Transport::Irda).is_some() {
            assert!(c.takes(k), "{} {k:?}", c.id);
        }
    }
    // each recipe fits its kind and transport, and reaches its folder by id or by path
    let has_id = |f: FsFolder| c.folder(f).is_some_and(|f| f.id.is_some());
    let has_path = |f: FsFolder| c.folder(f).is_some_and(|f| !f.aliases.is_empty());
    for r in c.routes {
        let reaches = match r.recipe {
            InstallRecipe::FsSuite { game, other, .. } => has_id(game) && has_id(other),
            InstallRecipe::FsFile { folder, .. } => has_id(folder),
            InstallRecipe::ObexFolderSuite { game, other } => has_path(game) && has_path(other),
            InstallRecipe::FsPathFile { folder } | InstallRecipe::ObexFolderFile { folder } => has_path(folder),
            InstallRecipe::ObexInbox { .. } | InstallRecipe::PhonebookWrite | InstallRecipe::FsPathInto => true,
            // a phone with drives, which none of these is
            InstallRecipe::PcSuiteFile { .. } => false,
        };
        assert!(
            reaches,
            "{}: {:?} by {:?}: its folder unreached",
            c.id, r.kind, r.recipe
        );
        let fits = match r.recipe {
            InstallRecipe::FsSuite { .. } => r.kind == ContentKind::MidletSuite && r.transport == Transport::Fbus,
            InstallRecipe::ObexFolderSuite { .. } => {
                r.kind == ContentKind::MidletSuite && r.transport == Transport::Irda
            }
            InstallRecipe::FsFile { .. } | InstallRecipe::FsPathFile { .. } | InstallRecipe::FsPathInto => {
                r.kind != ContentKind::MidletSuite && r.transport == Transport::Fbus
            }
            InstallRecipe::ObexFolderFile { .. } | InstallRecipe::ObexInbox { .. } => {
                r.kind != ContentKind::MidletSuite && r.transport == Transport::Irda
            }
            InstallRecipe::PhonebookWrite => r.kind == ContentKind::VCard && r.transport == Transport::Fbus,
            InstallRecipe::PcSuiteFile { .. } => false,
        };
        assert!(fits, "{}: {:?} over {:?} by {:?}", c.id, r.kind, r.transport, r.recipe);
        assert!(
            c.transport(r.transport).is_some(),
            "{}: a route over a transport it lacks",
            c.id
        );
    }
    // a 99-character name on every build (the object's 0xC8 bytes of name), and the file system's bound known
    assert_eq!(c.limits.name_max.value(), Some(99));
    assert!(c.limits.file_max.value().is_some(), "{}: its file system's bound", c.id);
    // the operator's settings over the air, measured on each build
    assert!(
        matches!(c.settings_ota, Fact::Known(_, ev) if ev.tag == Tag::C),
        "{}",
        c.id
    );
    // the note the settings bring up, read on each build: its title, and the presses to Save from it
    assert!(
        matches!(c.settings_note, Fact::Known(n, ev)
            if ev.tag == Tag::C && n.received.ends_with(" received") && n.save.ends_with(", then Save")),
        "{}: {:?}",
        c.id,
        c.settings_note
    );
    // the way to the operator's home page, walked on each build: a menu, then its first item, Home
    assert!(
        matches!(c.browser_home, Fact::Known(w, ev) if ev.tag == Tag::C && w.ends_with(" › Home")),
        "{}: {:?}",
        c.id,
        c.browser_home
    );
    // the Java platform, read in each build's User-Agent: MIDP-1.0 with CLDC-1.0, or MIDP-2.0 with CLDC-1.1
    let java = (c.java.profile, c.java.configuration);
    assert!(
        matches!(java, (Fact::Known(p, pe), Fact::Known(k, ke))
            if pe.tag == Tag::C && ke.tag == Tag::C
                && matches!((p, k), ("MIDP-1.0", "CLDC-1.0") | ("MIDP-2.0", "CLDC-1.1"))),
        "{}: {java:?}",
        c.id
    );
}

/// The first six builds, whose caps' values are pinned here (the family's build count is not pinned).
const SIX: [&str; 6] = [
    "rh20-0408",
    "rh20-0634",
    "rm37-0310",
    "rm37-0410",
    "rm37-0420",
    "rm37-0440",
];

/// The first six builds' caps, in that order.
fn six() -> Vec<&'static ContentCaps> {
    SIX.iter()
        .map(|id| by_id(id).unwrap_or_else(|| panic!("{id}: its caps")))
        .collect()
}

/// The flat index holds each registered build's caps in the catalogue's order, with the build's id and its MCU image's
/// designator and version.
#[test]
fn the_index_is_the_builds_caps() {
    let builds: Vec<_> = ngfxe_products_upp::PRODUCTS
        .iter()
        .flat_map(|p| p.builds.iter())
        .filter_map(|b| b.content.map(|c| (b, c)))
        .collect();
    assert_eq!(builds.len(), CAPS.len());
    for ((b, c), i) in builds.iter().zip(CAPS) {
        assert!(std::ptr::eq(*c, *i), "{}", b.id);
        assert_eq!(c.id, b.id);
        assert_eq!(Some(c.designator), b.mcu_designator(), "{}", b.id);
        assert_eq!(c.sw.value(), b.mcu_version(), "{}", b.id);
    }
}

/// The 8310 has no file system: it takes a card by infrared, and nothing else by any link.
#[test]
fn a_phone_that_keeps_no_files_takes_a_card_alone() {
    let bare: Vec<_> = CAPS.iter().filter(|c| c.folders.is_empty()).collect();
    assert_eq!(bare.iter().map(|c| c.id).collect::<Vec<_>>(), ["nhm7-v0620"]);
    for c in bare {
        let takes: Vec<_> = ContentKind::ALL.into_iter().filter(|k| c.takes(*k)).collect();
        assert_eq!(takes, [ContentKind::VCard], "{}", c.id);
        assert!(
            matches!(c.routes, [r] if r.transport == Transport::Irda
                && matches!(r.recipe, InstallRecipe::ObexInbox { .. })),
            "{}",
            c.id
        );
        assert!(c.transport(Transport::Fbus).is_none() && c.transport(Transport::Irda).is_some());
    }
}

#[test]
fn every_build_has_its_folders_routes_and_limits() {
    for c in CAPS.iter().filter(|c| !c.folders.is_empty()) {
        check(c);
    }
    // the first six: the file systems' bounds, the JAD's 5,000, and the operator's settings (the WAP 1.x phone takes
    // the OTA settings format, the WAP 2.0 one authenticated OMA client provisioning)
    for c in six() {
        let rm37 = c.designator == "RM-37";
        assert_eq!(c.limits.file_max.value(), Some(if rm37 { 65_536 } else { 524_288 }));
        assert_eq!(c.limits.jad_max.value(), Some(5_000), "{}", c.id);
        assert_eq!(
            c.settings_ota.value(),
            Some(if rm37 {
                SettingsOta::OtaSettings
            } else {
                SettingsOta::ClientProvisioning
            }),
            "{}",
            c.id
        );
    }
    let v = |major, minor| SwVersion::MajorMinor { major, minor };
    assert_eq!(for_build("RH-20", v(4, 8)).map(|c| c.id), Some("rh20-0408"));
    assert_eq!(for_build("RM-37", v(4, 40)).map(|c| c.id), Some("rm37-0440"));
    assert!(for_build("RM-37", v(4, 8)).is_none());
    // the Java limits differ between the builds (survey:content)
    let jar: Vec<Option<u32>> = six().iter().map(|c| c.limits.jar_max.value()).collect();
    assert_eq!(
        jar,
        [
            Some(79_000),
            Some(85_000),
            Some(65_536),
            Some(65_536),
            Some(65_536),
            Some(65_536)
        ]
    );
}

#[test]
fn a_fact_run_on_one_build_is_measured_there_and_derived_on_the_others() {
    // survey:content: pictures and a MIDI tone over the cable, a vCalendar to the inbox and the largest write were run
    // on 04.08 and 03.10 and derived on the others (the same server and messages); the suites, folder browsing, the
    // vCard both ways and the JPEG to RH-20's inbox were run on each of the first six
    for c in six() {
        let run = matches!(c.id, "rh20-0408" | "rm37-0310");
        let once = if run { Tag::C } else { Tag::D };
        let route = |kind: ContentKind, transport: Transport, recipe: fn(&InstallRecipe) -> bool| {
            c.routes_of(kind)
                .find(|r| r.transport == transport && recipe(&r.recipe))
                .unwrap_or_else(|| panic!("{}: no {kind:?} over {transport:?}", c.id))
        };
        for kind in [
            ContentKind::Jpeg,
            ContentKind::Gif,
            ContentKind::Png,
            ContentKind::Bmp,
            ContentKind::Wbmp,
            ContentKind::Midi,
        ] {
            let r = route(kind, Transport::Fbus, |_| true);
            assert_eq!(r.ev.tag, once, "{}: {kind:?} over the cable", c.id);
            let r = route(kind, Transport::Irda, |x| {
                matches!(x, InstallRecipe::ObexFolderFile { .. })
            });
            assert_eq!(r.ev.tag, Tag::C, "{}: {kind:?} by folder browsing", c.id);
        }
        let vcal = route(ContentKind::VCalendar, Transport::Irda, |_| true);
        assert_eq!(vcal.ev.tag, once, "{}: a vCalendar to the inbox", c.id);
        assert!(
            vcal.after.iter().all(|s| s.ev.tag == once),
            "{}: the vCalendar's step",
            c.id
        );
        match c.limits.fbus_write_max {
            Fact::Known(30_000, ev) => assert_eq!(ev.tag, once, "{}: the largest write", c.id),
            other => panic!("{}: the largest write {other:?}", c.id),
        }
        for (kind, transport) in [
            (ContentKind::MidletSuite, Transport::Fbus),
            (ContentKind::MidletSuite, Transport::Irda),
            (ContentKind::VCard, Transport::Irda),
            (ContentKind::VCard, Transport::Fbus),
        ] {
            assert_eq!(
                route(kind, transport, |_| true).ev.tag,
                Tag::C,
                "{}: {kind:?} over {transport:?}",
                c.id
            );
        }
        if c.designator == "RH-20" {
            let inbox = route(ContentKind::Jpeg, Transport::Irda, |x| {
                matches!(x, InstallRecipe::ObexInbox { .. })
            });
            assert_eq!(inbox.ev.tag, Tag::C, "{}: a JPEG to the inbox", c.id);
        }
        // a derived fact names the builds it was run on, and says it was not run on this one
        for r in c
            .routes
            .iter()
            .filter(|r| r.ev.tag == Tag::D && r.kind != ContentKind::NokiaTone)
        {
            assert!(
                r.ev.src().contains("not run on"),
                "{}: {:?} over {:?}",
                c.id,
                r.kind,
                r.transport
            );
        }
    }
}

/// The 3220's 06.22 (Series 40 second edition): Java folders by id in the FileManager, the Gallery by path in its own
/// volume, over the cable alone (no infrared, so no calendar entry), with its own bounds.
#[test]
fn the_3220_takes_by_id_and_by_path_over_the_cable_alone() {
    let c = by_id("rh37-v0622").expect("the 3220's caps");
    let transports: Vec<Transport> = c.transports.iter().map(|t| t.transport).collect();
    assert_eq!(transports, [Transport::Fbus]);
    assert!(!c.takes(ContentKind::VCalendar));
    let id = |role| c.folder(role).and_then(|f| f.id);
    assert_eq!(
        (id(FsFolder::Games), id(FsFolder::Applications)),
        (Some(0x0001_0008), Some(0x0001_0007))
    );
    for (role, name) in [
        (FsFolder::Graphics, "predefgraphics"),
        (FsFolder::Photos, "predefphotos"),
        (FsFolder::Tones, "predeftones"),
    ] {
        let f = c.folder(role).expect("a Gallery folder");
        assert_eq!((f.id, f.name, f.aliases), (None, name, &["predefgallery", name][..]));
    }
    // a suite by id, every picture and tone by path, a card by the phonebook write: one route a kind (no AMR recording,
    // music, video clip, Symbian app or other file)
    let none = [
        ContentKind::SymbianApp,
        ContentKind::VCalendar,
        ContentKind::Amr,
        ContentKind::Mp3,
        ContentKind::Aac,
        ContentKind::ThreeGp,
        ContentKind::File,
    ];
    for k in ContentKind::ALL.into_iter().filter(|k| !none.contains(k)) {
        let routes: Vec<&InstallRecipe> = c.routes_of(k).map(|r| &r.recipe).collect();
        let ok = match k {
            ContentKind::MidletSuite => matches!(routes[..], [InstallRecipe::FsSuite { .. }]),
            ContentKind::VCard => matches!(routes[..], [InstallRecipe::PhonebookWrite]),
            _ => matches!(routes[..], [InstallRecipe::FsPathFile { .. }]),
        };
        assert!(ok, "{k:?}: {routes:?}");
    }
    let l = &c.limits;
    assert_eq!(
        [
            l.file_max.value(),
            l.jar_max.value(),
            l.jad_max.value(),
            l.data_size_max.value(),
            l.fbus_write_max.value()
        ],
        [Some(524_288), Some(140_000), Some(10_240), Some(32_768), Some(30_000)]
    );
    assert_eq!(c.settings_ota.value(), Some(SettingsOta::ClientProvisioningAppAddr));
}

/// The note each build shows when the operator's settings arrive, as its screen spells it, and the presses to Save:
/// three titles among the phones, and the one build whose note opens with Show.
#[test]
fn each_build_says_the_settings_came_in_its_own_words() {
    let words = |id: &str| {
        by_id(id)
            .and_then(|c| c.settings_note.value())
            .map(|n| (n.received, n.save))
    };
    let options = "Options, then Save";
    for id in ["rh20-0408", "rh20-0634", "npl5-v0317"] {
        assert_eq!(words(id), Some(("Connection settings received", options)), "{id}");
    }
    for id in [
        "rh19-v0310",
        "rh19-v0631",
        "rm37-0310",
        "rm37-0410",
        "rm37-0420",
        "rm37-0440",
        "nhl4jx-v0541",
    ] {
        assert_eq!(words(id), Some(("Service settings received", options)), "{id}");
    }
    assert_eq!(
        words("rh37-v0622"),
        Some(("Configuration sett. received", "Show, then Save"))
    );
}
