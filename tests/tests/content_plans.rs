// SPDX-License-Identifier: MPL-2.0

//! `ngfxe-content` on synthetic content and the registered builds' caps (`ngfxe_catalogue::caps`): kinds sniffed from
//! the bytes, suites checked and their JADs made, the refusals, and each build's measured plan (route, folder, file
//! types, operations).

use ngfxe_content::fixture as synth;

use ngfxe_catalogue::caps;
use ngfxe_content::midlet::{Suite, SuiteError};
use ngfxe_content::plan::{FsRef, ObexTarget};
use ngfxe_content::zip::{JAR, Zip, ZipError};
use ngfxe_content::{
    Content, InstallPlan, Item, Kind, Options, PcOp, gather, no_route, plan, plan_all, plan_route, routes_for, sniff,
};
use ngfxe_desc::content::{ContentCaps, ContentKind, InstallRecipe, Route, Transport};
use ngfxe_phonet::fs::fs_crc16;

const FBUS: &[Transport] = &[Transport::Fbus];
const IRDA: &[Transport] = &[Transport::Irda];

fn opts(t: &'static [Transport]) -> Options<'static> {
    Options {
        transports: t,
        ..Options::default()
    }
}

fn one(items: &[Item], c: &ContentCaps, o: &Options<'_>) -> InstallPlan {
    let mut v = plan_all(items, c, o);
    assert_eq!(v.len(), 1, "{v:?}");
    v.remove(0).unwrap_or_else(|r| panic!("{r}"))
}

/// The builds whose phone keeps files, apps and tones among them; the 8310 keeps none, and takes a card alone.
fn keeping_files() -> impl Iterator<Item = &'static &'static ContentCaps> {
    caps::all().filter(|c| !c.folders.is_empty())
}

#[test]
fn the_midlet_class_files_are_well_formed() {
    for (name, b) in synth::midlet_classes(0x00FF00) {
        assert_eq!(
            &b[..8],
            &[0xCA, 0xFE, 0xBA, 0xBE, 0, 3, 0, 45],
            "{name}: magic, version 45.3"
        );
        // the constant pool's count, and the class ends with no attribute
        let count = u16::from_be_bytes([b[8], b[9]]);
        assert!(count > 10, "{name}: {count}");
        assert_eq!(&b[b.len() - 2..], &[0, 0]);
    }
    let jar = synth::jar("NgTest", 0x00FF00, "");
    let zip = Zip::read(&jar, JAR).unwrap();
    let names: Vec<&str> = zip.entries().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["META-INF/MANIFEST.MF", "NgMid.class", "NgCan.class"]);
}

#[test]
fn kinds_come_from_the_bytes() {
    let cases: Vec<(Vec<u8>, &str, Kind)> = vec![
        (synth::jar("A", 1, ""), "a.zip", Kind::Jar),
        (synth::jad("A", b"x", "a.jar"), "a.txt", Kind::Jad),
        (synth::midi(&[60]), "tone.bin", Kind::Midi),
        (synth::gif(), "photo.jpg", Kind::Gif),
        (synth::png(4, 3), "p", Kind::Png),
        (synth::bmp(5, 2), "b.gif", Kind::Bmp),
        (synth::jpeg(), "j", Kind::Jpeg),
        (synth::wbmp(9, 3), "w.wbmp", Kind::Wbmp),
        (synth::vcard("Iris", "Tester", "+15550099"), "c.txt", Kind::VCard),
        (synth::vcalendar("x"), "c.ics", Kind::VCalendar),
        (vec![0x02, 0x4A, 0x3A, 0x51, 0, 0], "t", Kind::NokiaTone),
        (b"#!AMR\n\x3c\0".to_vec(), "r.mid", Kind::Amr),
        (synth::sis("A"), "a.jar", Kind::Sis),
        (b"hello".to_vec(), "x.jar", Kind::Unknown),
    ];
    for (b, name, want) in cases {
        assert_eq!(sniff(&b, name), want, "{name}");
    }
    let got = gather(&[
        Item::new("p", &synth::png(16, 8)),
        Item::new("j.jpg", &synth::jpeg()),
        Item::new("w.wbmp", &synth::wbmp(12, 5)),
    ]);
    let dims: Vec<(u32, u32)> = got
        .iter()
        .map(|r| match r {
            Ok(Content::Picture(_, p, _)) => (p.width, p.height),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(dims, [(16, 8), (8, 8), (12, 5)]);
}

#[test]
fn a_jad_pairs_with_its_jar_and_a_lone_jar_gets_one() {
    let jar = synth::jar("NgTest", 0x00FF00, "Nokia-MIDlet-Category: Game\r\n");
    let jad = synth::jad("NgTest", &jar, "ng.jar");
    // the JAD names the JAR by its MIDlet-Jar-URL, among other files
    let got = gather(&[
        Item::new("d/other.jar", &synth::jar("Other", 1, "")),
        Item::new("d/NgTest.jad", &jad),
        Item::new("d/ng.jar", &jar),
    ]);
    assert_eq!(got.len(), 2);
    let Ok(Content::Suite(s)) = &got[1] else {
        panic!("{:?}", got[1])
    };
    assert_eq!(s.jad.as_deref(), Some(jad.as_slice()));
    assert!(s.is_game());
    assert_eq!(s.jad_jar_name(), Some("ng.jar"));
    // a lone JAR: its JAD made in the phone's shape, and it checks with the JAR
    let lone = Suite::check(&jar, None).unwrap();
    let made = lone.jad_for("NgTest.jar");
    let text = String::from_utf8(made.clone()).unwrap();
    assert!(
        text.starts_with("MIDlet-1: NgTest, , NgMid\r\nMIDlet-Name: NgTest\r\n"),
        "{text}"
    );
    assert!(text.contains("Nokia-MIDlet-Category: Game\r\n"));
    assert!(text.ends_with(&format!(
        "MIDlet-Jar-Size: {}\r\nMIDlet-Jar-URL: NgTest.jar\r\n",
        jar.len()
    )));
    assert!(Suite::check(&jar, Some(&made)).is_ok());
}

#[test]
fn what_the_java_manager_lists_as_broken_is_refused_in_words() {
    let jar = synth::jar("NgTest", 1, "");
    // the JAD's size one byte off (the phone greys the suite)
    let off = String::from_utf8(synth::jad("NgTest", &jar, "NgTest.jar"))
        .unwrap()
        .replace(&jar.len().to_string(), &(jar.len() + 1).to_string());
    let r = gather(&[Item::new("NgTest.jar", &jar), Item::new("NgTest.jad", off.as_bytes())]);
    let e = r[0].as_ref().unwrap_err();
    assert!(e.why.contains("the phone would list the suite as broken"), "{e}");
    // the JAD's name not the manifest's
    let other = synth::jad("NameInJad", &jar, "NgTest.jar");
    assert!(matches!(
        Suite::check(&jar, Some(&other)),
        Err(SuiteError::Mismatch("MIDlet-Name", _, _))
    ));
    // a JAD alone
    let r = gather(&[Item::new("x.jad", &synth::jad("X", b"12345", "x.jar"))]);
    assert!(r[0].as_ref().unwrap_err().why.contains("without its JAR"));
    // an AMR recording is content; a wideband one and a text are not
    let r = gather(&[
        Item::new("r.amr", b"#!AMR\n\0"),
        Item::new("w.amr", b"#!AMR-WB\n\0"),
        Item::new("n.txt", b"notes"),
    ]);
    assert!(matches!(&r[0], Ok(Content::Amr(..))), "{r:?}");
    assert!(r[1].as_ref().unwrap_err().why.contains("wideband"), "{r:?}");
    // a text is a file of no kind, which only a folder a person chose takes
    assert!(matches!(&r[2], Ok(Content::File(..))), "{r:?}");
    // a MIDP-2.0 suite: a warning on a MIDP-1.0 build, none on a MIDP-2.0 one (a build's platform comes from its
    // firmware's User-Agent)
    let m2 = synth::manifest("New", "").replace("MIDP-1.0", "MIDP-2.0");
    let classes = synth::midlet_classes(1);
    let jar2 = ngfxe_content::fixture::build_stored(&[
        ("META-INF/MANIFEST.MF", m2.as_bytes()),
        (classes[0].0, &classes[0].1),
        (classes[1].0, &classes[1].1),
    ]);
    let s = Suite::check(&jar2, None).unwrap();
    assert_eq!((s.profile.as_str(), s.configuration.as_str()), ("MIDP-2.0", "CLDC-1.0"));
    let first = caps::by_id("rh20-0408").unwrap();
    let second = caps::by_id("rh37-v0622").unwrap();
    let w = s.platform_warnings(&first.java, first.title);
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(
        w[0].contains("asks for MIDP-2.0") && w[0].contains(first.title) && w[0].contains("runs MIDP-1.0"),
        "{w:?}"
    );
    assert!(s.platform_warnings(&second.java, second.title).is_empty());
    // a CLDC-1.1 suite: more than the first edition gives, what the 3220 runs
    let m11 = m2.replace("CLDC-1.0", "CLDC-1.1");
    let jar11 = ngfxe_content::fixture::build_stored(&[
        ("META-INF/MANIFEST.MF", m11.as_bytes()),
        (classes[0].0, &classes[0].1),
        (classes[1].0, &classes[1].1),
    ]);
    let s11 = Suite::check(&jar11, None).unwrap();
    assert_eq!(s11.platform_warnings(&first.java, first.title).len(), 2);
    assert!(s11.platform_warnings(&second.java, second.title).is_empty());
    // a MIDP-1.0 suite asks for no more than any build with Java runs
    let s1 = Suite::check(&jar, None).unwrap();
    for c in keeping_files() {
        assert!(s1.platform_warnings(&c.java, c.title).is_empty(), "{}", c.id);
    }
}

#[test]
fn zip_bombs_and_path_games_are_refused() {
    use ngfxe_content::fixture::build_stored;
    let evil = build_stored(&[("META-INF/MANIFEST.MF", b"x"), ("../../escape.class", b"x")]);
    assert!(matches!(
        Suite::check(&evil, None),
        Err(SuiteError::Zip(ZipError::BadName(_)))
    ));
    // a deflated entry that inflates to more than it declares
    let payload = vec![0u8; 100_000];
    let deflated = miniz_oxide::deflate::compress_to_vec(&payload, 9);
    let mut z = build_stored(&[("big.bin", &deflated)]);
    let cd = z.len() - 22 - (46 + 7);
    z[cd + 10] = 8; // deflated
    let declared = 1000u32; // but it inflates to 100,000
    z[cd + 24..cd + 28].copy_from_slice(&declared.to_le_bytes());
    let zip = Zip::read(&z, JAR).unwrap();
    assert_eq!(
        zip.read_entry(zip.entry("big.bin").unwrap()),
        Err(ZipError::Inflate(String::from("big.bin")))
    );
}

#[test]
fn the_six_builds_are_found_and_take_every_kind() {
    // every registered build's caps, the reference set's six among them
    assert_eq!(
        caps::all().count(),
        ngfxe_catalogue::CATALOGUE
            .builds()
            .filter(|(_, b)| b.content.is_some())
            .count()
    );
    for (_, b) in ngfxe_catalogue::CATALOGUE.reference().builds() {
        assert!(caps::by_id(b.id).is_some(), "{}: its caps", b.id);
    }
    for c in keeping_files() {
        let sw = c.sw.value().unwrap();
        assert!(std::ptr::eq(caps::for_build(c.designator, sw).unwrap(), *c));
        assert!(std::ptr::eq(caps::by_id(c.id).unwrap(), *c));
        // every kind; a calendar entry only where the build has infrared (only the inbox takes one; the 3220 has
        // none), an AMR recording only where the Gallery keeps recordings (the 6230)
        let ir = c.transport(Transport::Irda);
        let recordings = c.folder(ngfxe_desc::content::FsFolder::Recordings).is_some();
        assert_eq!(c.takes(ContentKind::Amr), recordings, "{}", c.id);
        // music, clips and any file into a chosen folder, a Symbian app's among them, only where the Gallery keeps
        // music (the 6230)
        let music = c.folder(ngfxe_desc::content::FsFolder::Music).is_some();
        for k in ContentKind::ALL {
            let media = matches!(
                k,
                ContentKind::Mp3
                    | ContentKind::Aac
                    | ContentKind::ThreeGp
                    | ContentKind::SymbianApp
                    | ContentKind::File
            );
            if media {
                assert_eq!(c.takes(k), music, "{} takes {k:?}", c.id);
            } else if (k != ContentKind::VCalendar || ir.is_some()) && (k != ContentKind::Amr || recordings) {
                assert!(c.takes(k), "{} takes {k:?}", c.id);
            }
        }
        // files over the cable first; cards to the inbox by infrared where there is one, else the phonebook write
        for k in [ContentKind::MidletSuite, ContentKind::Jpeg, ContentKind::Midi] {
            assert_eq!(
                c.routes_of(k).next().unwrap().transport,
                Transport::Fbus,
                "{} {k:?}",
                c.id
            );
        }
        assert_eq!(
            c.routes_of(ContentKind::VCard).next().unwrap().transport,
            if ir.is_some() { Transport::Irda } else { Transport::Fbus },
            "{}",
            c.id
        );
        if let Some(ir) = ir {
            assert!(ir.before[0].text.contains("Infrared"), "{}", c.id);
        }
        assert!(c.transport(Transport::Fbus).unwrap().before.is_empty());
    }
}

/// A game over the cable on each build: the suite's folder in the build's games folder, its JAD and JAR typed as the
/// phone types its own, written in chunks, with the phone's CRC.
#[test]
fn a_game_over_the_cable_on_each_build() {
    let jar = synth::jar("NgTest", 0x00FF00, "Nokia-MIDlet-Category: Game\r\n");
    let games = [
        ("rh20-0408", 0x0001_000D),
        ("rh20-0634", 0x0001_000E),
        ("rm37-0310", 0x0001_000A),
    ];
    for (id, folder) in games {
        let c = caps::by_id(id).unwrap();
        let p = one(&[Item::new("NgTest.jar", &jar)], c, &Options::default());
        assert_eq!((p.kind, p.transport), (ContentKind::MidletSuite, Transport::Fbus));
        assert_eq!(p.lands, "Games or Applications");
        assert_eq!(p.files[0].name, "NgTest.jad");
        assert_eq!(p.files[1].name, "NgTest.jar");
        assert_eq!(p.files[1].fs_crc, fs_crc16(&jar));
        assert_eq!(
            p.ops,
            vec![
                PcOp::FsCheckFolder {
                    id: folder,
                    name: String::from("games")
                },
                PcOp::FsNeedSpace { bytes: p.bytes() },
                PcOp::FsMakeFolder {
                    parent: FsRef::Folder(folder),
                    name: String::from("NgTest"),
                    slot: 0
                },
                PcOp::FsWriteFile {
                    parent: FsRef::Made(0),
                    file: 0,
                    fs_type: 0x0001_0005,
                    chunk: 4096
                },
                PcOp::FsWriteFile {
                    parent: FsRef::Made(0),
                    file: 1,
                    fs_type: 0x0010_0001,
                    chunk: 4096
                },
            ],
            "{id}"
        );
        assert!(p.before.is_empty() && p.after.is_empty() && p.warnings.is_empty());
    }
    // no category: Applications, as the phone files a downloaded suite
    let app = synth::jar("NgApp", 1, "");
    let p = one(
        &[Item::new("NgApp.jar", &app)],
        caps::by_id("rm37-0410").unwrap(),
        &Options::default(),
    );
    assert_eq!(
        p.ops[0],
        PcOp::FsCheckFolder {
            id: 0x0001_0009,
            name: String::from("applications")
        }
    );
}

#[test]
fn a_game_by_infrared_folder_browsing() {
    let jar = synth::jar("IrGame", 0xFF8000, "Nokia-MIDlet-Category: Game\r\n");
    let jad = synth::jad("IrGame", &jar, "IrGame.jar");
    let c = caps::by_id("rm37-0310").unwrap();
    let p = one(
        &[Item::new("IrGame.jad", &jad), Item::new("IrGame.jar", &jar)],
        c,
        &opts(IRDA),
    );
    assert_eq!(
        p.recipe,
        InstallRecipe::ObexFolderSuite {
            game: ngfxe_desc::content::FsFolder::Games,
            other: ngfxe_desc::content::FsFolder::Applications
        }
    );
    assert_eq!(p.files[0].bytes, jad, "a given JAD goes as given");
    let names: Vec<String> = p
        .ops
        .iter()
        .map(|o| match o {
            PcOp::ObexConnect { target } => format!("connect {target:?}"),
            PcOp::ObexSetPath { name, create } => format!("setpath {name}{}", if *create { " +" } else { "" }),
            PcOp::ObexPut { file, mime } => format!("put {} {mime:?}", p.files[*file].name),
            PcOp::ObexDisconnect => String::from("disconnect"),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        names,
        [
            "connect FolderBrowsing",
            "setpath predefjava",
            "setpath predefgames",
            "setpath IrGame +",
            "put IrGame.jad None",
            "put IrGame.jar None",
            "disconnect"
        ]
    );
    assert_eq!(p.before, ["Turn on infrared: Menu › Connectivity › Infrared"]);
    let _ = ObexTarget::Inbox;
}

/// The 6230's infrared starts in the Gallery: a picture goes straight into its folder, where the cable names the whole path,
/// and a Java app goes over the cable alone, into the folder of its kind by number.
#[cfg(feature = "tiku")]
#[test]
fn a_phone_whose_infrared_starts_in_the_gallery() {
    let c = caps::by_id(ngfxe_tests::tiku::BUILD).unwrap();
    let path = |o: &Options<'_>| -> Vec<String> {
        one(&[Item::new("a.gif", &synth::gif())], c, o)
            .ops
            .iter()
            .filter_map(|o| match o {
                PcOp::ObexSetPath { name, create: false } => Some(name.clone()),
                PcOp::FsPathWriteFile { path, .. } => Some(path.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(path(&opts(IRDA)), ["predefgraphics"]);
    assert_eq!(path(&opts(FBUS)), [r"A:\predefgallery\predefgraphics\a.gif"]);
    let jar = synth::jar(
        "NgTest",
        1,
        "Nokia-MIDlet-Category: Game
",
    );
    let game = [Item::new("NgTest.jar", &jar)];
    assert_eq!(
        one(&game, c, &Options::default()).ops[0],
        PcOp::FsCheckFolder {
            id: 0x0001_0005,
            name: String::from("games")
        }
    );
    let why = plan_all(&game, c, &opts(IRDA)).remove(0).unwrap_err().why;
    assert!(why.contains("only over the cable"), "{why}");
}

#[test]
fn the_limits_of_each_build_refuse_in_words() {
    // a suite of 70,000 bytes: runs on 04.08 (79,000) and 06.34 (85,000), not on RM-37 (65,536)
    let big = synth::jar_padded("Big", 70_000 - 1400);
    let n = big.len();
    assert!((66_000..79_000).contains(&n), "{n}");
    for c in keeping_files() {
        let r = plan_all(&[Item::new("Big.jar", &big)], c, &Options::default());
        // refused where the caps' bound (not the product's) is below the suite
        let below = c.limits.jar_max.value().is_some_and(|m| (m as usize) < n);
        assert_eq!(r[0].is_err(), below, "{}", c.id);
        if let Err(e) = &r[0] {
            assert!(e.why.contains("runs suites of at most 65536 bytes"), "{e}");
        }
    }
    // a picture of 600 kB: refused wherever the phone has a bound (512 KiB on RH-20 and the 3220, 64 KiB on RM-37)
    let mut huge = synth::bmp(8, 8);
    huge.resize(600 * 1024, 0);
    for c in caps::all().filter(|c| c.limits.file_max.value().is_some()) {
        let r = plan_all(&[Item::new("huge.bmp", &huge)], c, &Options::default());
        assert!(r[0].as_ref().unwrap_err().why.contains("keeps in one file"), "{}", c.id);
    }
    // a name with the phone's forbidden characters is made safe; the extension follows the bytes
    let p = one(
        &[Item::new("a:b*c?.jpg", &synth::gif())],
        caps::by_id("rh20-0408").unwrap(),
        &Options::default(),
    );
    assert_eq!(p.files[0].name, "abc.gif");
}

#[test]
fn pictures_tones_cards_and_calendars_follow_their_routes() {
    let c = caps::by_id("rh20-0408").unwrap();
    let p = one(
        &[Item::new("t.mid", &synth::midi(&[60, 64, 67]))],
        c,
        &Options::default(),
    );
    assert_eq!(
        p.recipe,
        InstallRecipe::FsFile {
            folder: ngfxe_desc::content::FsFolder::Tones,
            fs_type: 0x0004_0002
        }
    );
    assert_eq!(
        p.ops[0],
        PcOp::FsCheckFolder {
            id: 0x0001_0006,
            name: String::from("Tones")
        }
    );
    let p = one(&[Item::new("p.png", &synth::png(4, 4))], c, &Options::default());
    assert_eq!(
        p.recipe,
        InstallRecipe::FsFile {
            folder: ngfxe_desc::content::FsFolder::Graphics,
            fs_type: 0x0002_0006
        }
    );
    // a vCard: the phone's inbox first, over infrared
    let card = synth::vcard("Iris", "Tester", "+15550099");
    let p = one(&[Item::new("iris.vcf", &card)], c, &Options::default());
    assert_eq!(p.recipe, InstallRecipe::ObexInbox { mime: "text/x-vcard" });
    assert_eq!(
        p.ops[0],
        PcOp::ObexConnect {
            target: ObexTarget::Inbox
        }
    );
    assert_eq!(p.after, ["The phone says \"Business card received\": Show, then Save"]);
    // over the cable alone: the phonebook write, the name and the number
    let p = one(&[Item::new("iris.vcf", &card)], c, &opts(FBUS));
    assert_eq!(
        p.ops,
        vec![PcOp::PhonebookWrite {
            name: String::from("Iris Tester"),
            number: String::from("+15550099")
        }]
    );
    // a vCalendar goes to the inbox only: over the cable alone it is refused
    let cal = synth::vcalendar("ngfxe test");
    assert_eq!(
        one(&[Item::new("n.vcs", &cal)], c, &Options::default()).recipe,
        InstallRecipe::ObexInbox {
            mime: "text/x-vcalendar"
        }
    );
    let r = plan_all(&[Item::new("n.vcs", &cal)], c, &opts(FBUS));
    assert!(
        r[0].as_ref().unwrap_err().why.contains("only over infrared"),
        "{:?}",
        r[0]
    );
    // RM-37 has no inbox route for pictures: over infrared a JPEG goes by folder browsing
    let p = one(
        &[Item::new("j.jpg", &synth::jpeg())],
        caps::by_id("rm37-0440").unwrap(),
        &opts(IRDA),
    );
    assert_eq!(
        p.recipe,
        InstallRecipe::ObexFolderFile {
            folder: ngfxe_desc::content::FsFolder::Graphics
        }
    );
    assert_eq!(p.files[0].name, "j.jpg");
}

/// The routes over the links at hand ([`routes_for`]) and, with none, the reason ([`no_route`]) as the planner and the
/// install queue give it.
#[test]
fn no_route_over_the_links_at_hand_is_refused_in_words() {
    let cal = synth::vcalendar("ngfxe test");
    let k = ContentKind::VCalendar;
    for c in caps::all() {
        let r = plan_all(&[Item::new("n.vcs", &cal)], c, &opts(FBUS));
        let why = &r[0].as_ref().unwrap_err().why;
        assert!(routes_for(c, k, FBUS).is_empty(), "{}", c.id);
        if c.takes(k) {
            // only the inbox takes one, by infrared, by Bluetooth or by either, the link its build takes first named first
            let over: Vec<Transport> = c.routes_of(k).map(|r| r.transport).collect();
            let by = match over[..] {
                [Transport::Irda] => "infrared",
                [Transport::Bluetooth] => "Bluetooth",
                [Transport::Irda, Transport::Bluetooth] => "infrared or Bluetooth",
                [Transport::Bluetooth, Transport::Irda] => "Bluetooth or infrared",
                _ => panic!("{}: {over:?}", c.id),
            };
            let irda = usize::from(over.contains(&Transport::Irda));
            assert_eq!(routes_for(c, k, IRDA).len(), irda, "{}", c.id);
            let only = format!("{} takes a calendar entry (vCalendar) only over {by}", c.title);
            assert_eq!(*why, format!("{only}, which is not open here"));
            assert_eq!(
                no_route(c, k, "which this phone has not"),
                format!("{only}, which this phone has not")
            );
        } else {
            assert_eq!(*why, format!("{} does not take a calendar entry (vCalendar)", c.title));
            assert_eq!(*why, no_route(c, k, "which this phone has not"));
        }
    }
}

#[test]
fn a_plan_is_the_same_twice() {
    let items = [
        Item::new("NgTest.jar", &synth::jar("NgTest", 1, "")),
        Item::new("t.mid", &synth::midi(&[60])),
    ];
    for c in keeping_files() {
        assert_eq!(
            plan_all(&items, c, &Options::default()),
            plan_all(&items, c, &Options::default())
        );
        let _ = plan(&gather(&items)[0].clone().unwrap(), c, &Options::default()).unwrap();
    }
}

/// The trials' media (`tests/media/README.md`): a 4 s tone as MP3 with LAME's Info frame, a 3 s one as AAC in ADTS frames,
/// and a 3 s clip of one colour with the tone, H.263 and AMR in 3GP.
const MP3: &[u8] = include_bytes!("../media/tone660-info.mp3");
const AAC: &[u8] = include_bytes!("../media/tone660.aac");
const CLIP: &[u8] = include_bytes!("../media/clip660.3gp");

/// A folder a person chose, as the phone names it and as a person reads it.
#[cfg(feature = "tiku")]
fn chosen(path: &[&str], words: &str) -> plan::PutInto {
    plan::PutInto {
        id: None,
        path: path.iter().map(|p| (*p).to_owned()).collect(),
        words: words.to_owned(),
        card: false,
    }
}

/// The 6230 takes music and clips into its Gallery's folders by path, and any file into a folder a person chose; what
/// 05.50 does not play goes into such a folder with a note, and is refused elsewhere in the phone's words.
#[cfg(feature = "tiku")]
#[test]
fn the_6230_takes_music_clips_and_any_file_and_says_what_it_does_not_play() {
    let c = caps::by_id("rh12-v0550").unwrap();
    for (name, bytes, kind, lands, folder) in [
        (
            "Tone.mp3",
            MP3,
            ContentKind::Mp3,
            "Gallery › Music files",
            "predefmusic",
        ),
        (
            "Tone.aac",
            AAC,
            ContentKind::Aac,
            "Gallery › Music files",
            "predefmusic",
        ),
        (
            "Clip.3gp",
            CLIP,
            ContentKind::ThreeGp,
            "Gallery › Video clips",
            "predefvideos",
        ),
    ] {
        let p = one(&[Item::new(name, bytes)], c, &opts(FBUS));
        assert_eq!((p.kind, p.lands.as_str()), (kind, lands), "{name}");
        assert!(p.warnings.is_empty(), "{name}: {:?}", p.warnings);
        let path = format!("A:\\predefgallery\\{folder}\\{name}");
        assert!(
            p.ops
                .iter()
                .any(|o| matches!(o, PcOp::FsPathWriteFile { path: at, .. } if *at == path)),
            "{name}: {:?}",
            p.ops
        );
    }
    // a file 05.50 keeps but does not play: into a chosen folder with a note, refused where none was chosen
    let graphics = chosen(&["predefgallery", "predefgraphics"], "Gallery › Graphics");
    let into = Options {
        transports: FBUS,
        into: Some(&graphics),
        ..Options::default()
    };
    for (name, bytes, says) in [
        (
            "Song.wav",
            &b"RIFF\0\0\0\0WAVEfmt something else"[..],
            "The Nokia 6230 doesn't play WAV files.",
        ),
        (
            "Song.m4a",
            &b"\0\0\0\x1cftypM4A \0\0\x02\0M4A mp42isom"[..],
            "The Nokia 6230 doesn't play M4A files. It plays MP3 and AAC (.aac).",
        ),
        (
            "Film.mp4",
            &b"\0\0\0\x1cftypisom\0\0\x02\0isomiso2mp41"[..],
            "The Nokia 6230 doesn't play MP4 videos. It plays 3GP.",
        ),
        (
            "Paper.pdf",
            &b"%PDF-1.4 a file"[..],
            "The Nokia 6230 doesn't open PDF files.",
        ),
        (
            "Chess.sis",
            &synth::sis("Chess")[..],
            "The Nokia 6230 doesn't open SIS files.",
        ),
    ] {
        let r = plan_all(&[Item::new(name, bytes)], c, &opts(FBUS));
        assert_eq!(r[0].as_ref().unwrap_err().why, says, "{name}");
        let p = one(&[Item::new(name, bytes)], c, &into);
        assert_eq!(p.lands, "Gallery › Graphics", "{name}");
        assert_eq!(
            p.warnings,
            [format!(
                "{says} It keeps this one; opening it says \"File format not supported\"."
            )],
            "{name}"
        );
    }
    // an MP3 whose first frame is a tag frame as ffmpeg writes it: it goes, and the phone's trouble with it is said
    let mut ffmpeg = MP3.to_vec();
    ffmpeg[3] = 0xC0;
    let p = one(&[Item::new("Tone.mp3", &ffmpeg)], c, &opts(FBUS));
    assert_eq!(p.warnings.len(), 1, "{:?}", p.warnings);
    assert!(
        p.warnings[0].starts_with("The Nokia 6230 stops on this MP3"),
        "{:?}",
        p.warnings
    );
    // a long file says how long the cable takes, and what is quicker
    let mut long = MP3.to_vec();
    long.resize(1_000_000, 0);
    let p = one(&[Item::new("Long.mp3", &long)], c, &opts(FBUS));
    assert!(
        p.slow.as_ref().is_some_and(
            |w| w.starts_with("About 2 minutes over the cable") && w.ends_with("add it to its memory card.")
        ),
        "{:?}",
        p.slow
    );
    let p = one(&[Item::new("Long.mp3", &long)], c, &opts(IRDA));
    assert_eq!(p.slow, None, "not of infrared");
}

/// The UPP builds take no music, no clips and no other file: each is refused in the build's words, as before, whatever
/// its name. A build with no content caps (the 6020's 03.52) has nothing to plan with and is left out.
#[test]
fn the_upp_builds_still_refuse_music_clips_and_other_files() {
    let other = b"%PDF-1.4 a file".to_vec();
    let wav = b"RIFF\0\0\0\0WAVEfmt something else".to_vec();
    let sis = synth::sis("Chess");
    let mut checked = Vec::new();
    for c in keeping_files().filter(|c| c.folder(ngfxe_desc::content::FsFolder::Music).is_none()) {
        checked.push(c.id);
        for (name, bytes, why) in [
            ("Tone.mp3", MP3, format!("{} does not take an MP3 music file", c.title)),
            ("Tone.aac", AAC, format!("{} does not take an AAC music file", c.title)),
            ("Clip.3gp", CLIP, format!("{} does not take a 3GP video clip", c.title)),
            (
                "Chess.sis",
                &sis[..],
                format!("{} does not take a Symbian app (SIS)", c.title),
            ),
            (
                "Song.wav",
                &wav[..],
                String::from("a file of a kind the phones do not take"),
            ),
            (
                "Paper.pdf",
                &other[..],
                String::from("a file of a kind the phones do not take"),
            ),
        ] {
            let r = plan_all(&[Item::new(name, bytes)], c, &Options::default());
            assert_eq!(r[0].as_ref().unwrap_err().why, why, "{}: {name}", c.id);
        }
    }
    let with_caps: Vec<&str> = (ngfxe_tests::builds().family("upp").trialled().files().ids().into_iter())
        .filter(|id| caps::by_id(id).is_some())
        .collect();
    assert_eq!(checked, with_caps);
}

/// A Symbian app is called what its file calls it, and goes to a phone's inbox as one file with its MIME type, its name
/// ending in `.sis` whatever it was. A file that gives no name is called by its own.
#[test]
fn a_symbian_app_goes_to_the_inbox_as_one_file() {
    let bytes = synth::sis("Chess Master");
    let got = gather(&[
        Item::new("d/chess_1_2.SIS", &bytes),
        Item::new("later.sisx", b"\x7A\x1A\x20\x10\0\0\0\0"),
    ]);
    let titles: Vec<String> = got.iter().map(|c| c.as_ref().unwrap().title()).collect();
    assert_eq!(titles, ["Chess Master", "later.sisx"]);
    // no phone of these builds has the route: one of a card's by infrared, for the app
    let c = caps::by_id("rh20-0408").unwrap();
    let mime = Kind::Sis.mime();
    let route = Route {
        kind: ContentKind::SymbianApp,
        recipe: InstallRecipe::ObexInbox { mime },
        ..*c.route(ContentKind::VCard, |t| t == Transport::Irda).unwrap()
    };
    let content = got[0].as_ref().unwrap();
    let p = plan_route(content, c, &route, &opts(IRDA)).unwrap();
    assert_eq!((p.title.as_str(), p.kind), ("Chess Master", ContentKind::SymbianApp));
    assert_eq!((p.files[0].name.as_str(), &p.files[0].bytes), ("chess_1_2.sis", &bytes));
    assert_eq!(
        p.ops,
        [
            PcOp::ObexConnect {
                target: ObexTarget::Inbox
            },
            PcOp::ObexPut {
                file: 0,
                mime: Some(String::from("application/vnd.symbian.install")),
            },
            PcOp::ObexDisconnect,
        ]
    );
    assert!(p.warnings.is_empty(), "{:?}", p.warnings);
}
