// SPDX-License-Identifier: MPL-2.0

//! The WD2 opener (`ngfxe_emu_session::open::wd2`) names a WD2 image by its ROM, with no machine, and lays its board's
//! boot slot; a run asked for on it opens the line's machine (`ngfxe-node-wd2`'s), whose run the boot trial follows
//! (`wd2_boot`). Needs `--features wd2`.
//!
//! - Synthetic legs, which always run (`ngfxe-testkit`'s `synth::wd2`). A core whose `sw.txt` spells the lines of the
//!   7610's first build, and a variant of it: the core, the core with its variant, an installer holding the pair under
//!   the names the build pins, and the die laid from them, each named and laid on the 7610's first board. The core laid
//!   with either registered variant: the same build and board, so a phone made with the other one goes on. An installer
//!   as the 7610's own lay their files, of three versions, two of which no build registers
//!   (`ngfxe_emu_factory::unlisted`): its product-type file names no core and no version, so each is known by the cores
//!   its product codes name, offered with its own variants, and laid from its own pair.
//! - Firmware trials (`--ignored`; each skips, and says so, without `NGFXE_FIRMWARES` or the installer under it): the
//!   7610's first build's EA 1.0 installer and its core alone, and the die the factory lays from that installer (the die
//!   the build pins), each named: RH-51 and 4.0421.4, the boot memory map's 17 rows, the ROM's files over die 0 and die 1
//!   (the core's tree 1,523 files; the drive with the reference variant `.02`, and with `.26` 2,495, as the measured
//!   phone lists its `Z:` \[C:hw: run E0006\]), and every row of the die's SoC table with its evidence. Two later
//!   packages: EA 7.0's version, its reference variant its `.02`; and EA 5.03, which holds three versions' cores and
//!   none of the version in its name, and no product-type file: read by the WD2 rules for such a package, its two later
//!   versions.
//!
//! No firmware byte is kept.

use ngfxe_bytes::Memory;
use ngfxe_desc::{Build, ImageRole};
use ngfxe_digest::sha256_hex;
use ngfxe_emu_core::Node;
use ngfxe_emu_factory::inputs::Files;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_factory::support::{FileRole, Trial};
use ngfxe_emu_factory::unlisted::{self, Unlisted};
use ngfxe_emu_factory::{Host, NoLibrary, Options, Trust, die_path, ensure, personal};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::ExitKind;
use ngfxe_emu_session::open::wd2::{Form, Named, named};
use ngfxe_emu_session::{Session, SessionInputs};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_facade::{Config, HostServices, Session as Tools, package};
use ngfxe_testkit::Root;
use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build};
use ngfxe_testkit::synth::launcher::installer_b;
use ngfxe_testkit::synth::wd2 as syn;
use ngfxe_testkit::trial::{root_or_skip, say};
use ngfxe_tests::factory_host::MemHost;
use ngfxe_tests::wd2::UNIT_VARIANT;

/// The first build.
const BUILD: &str = "rh51-v4.0421.4";
/// Its EA 1.0 installer, under the firmware root.
const INSTALLER: &str = "7610 RH-51/RH-51_dp_EA_v_1_0_MCU4_0421_4-Jun03-115058.exe";
/// The lines its `sw.txt` spells, in die 1 \[C:fw\]; the synthetic core spells them too.
const SW: [&str; 4] = ["V 4.0421.4", "22-05-04", "RH-51", "(c)NMP"];
/// The first build's boot memory map, `(base, size)` in table order: nine flash rows, the on-chip page, the trace
/// window, C:'s die twice, the memory controller, the SDRAM, the PDA page and the USB controller's chip select \[C:fw:
/// the map at `0x64C` of every 7610 build, as `ngfxe-node-wd2`'s table lists it\]; the fourth and fifth rows split at
/// the ROM's root list, which moves by build and moves no span: at `0x308000` on this one \[C:run: this trial,
/// 2026-12-12\].
const BOOT_ROWS: [(u32, u32); 17] = [
    (0x0000_0000, 0xA000),
    (0x0000_A000, 0xF_6000),
    (0x0010_0000, 0x20_0000),
    (0x0030_0000, 0x8000),
    (0x0030_8000, 0xF_8000),
    (0x0040_0000, 0xC0_0000),
    (0x0200_0000, 0x10_0000),
    (0x0210_0000, 0xE0_0000),
    (0x02F0_0000, 0xC_0000),
    (0x0C00_0000, 0x20_0000),
    (0x0D00_0000, 0x100_0000),
    (0x0400_0000, 0x80_0000),
    (0x0400_0000, 0x80_0000),
    (0x0800_0000, 0x1000),
    (0x0A00_0000, 0x100_0000),
    (0x0C12_0000, 0x1000),
    (0x0600_0000, 0x4_0000),
];
/// The files the 7610's first build's ROM lists: its core's tree; the drive with the reference variant, `.02`
/// \[C:run: this trial, 2026-12-24\]; and the drive with the measured unit's, `.26` \[C:hw: the phone's `Z:`, run
/// E0006\].
const CORE_FILES: usize = 1_523;
const DRIVE_FILES: usize = 2_495;
const UNIT_DRIVE_FILES: usize = 2_495;
/// The last version's EA 7.0 installer, under the firmware root, and its SHA-256.
const LAST: (&str, &str) = (
    "7610 RH-51/RH-51_dp_EA_v_7_0_MCU7_0642_0.exe",
    "c951122ceaafba0f875ccdea8161aeedd95af93245ac7965ece15519250a7324",
);
/// The EA 5.03 installer, of more variants for earlier versions, and its SHA-256: it holds the cores of 4.0421.4,
/// 4.0437.4 and 4.0441.0, and none of 5.0509.0 \[C:fw: the catalogue's `builds.yaml`\].
const SEVERAL: (&str, &str) = (
    "7610 RH-51/RH-51_dp_EA_v_5_03_MCU5_0509_0.exe",
    "f77af71cabaeb55cc8cd7f0ad1732b0e7f6b0f29c5b9f8f57f046acf55bb9020",
);

/// The first build.
fn first_build() -> &'static Build {
    ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .expect("the first build, with the wd2 family")
        .1
}

/// The first board: the one the first build's pins lay its die on.
fn first_board() -> &'static ngfxe_desc::Board {
    first_build().pins.expect("its pins").board
}

/// A named image is the first build on its first board: its identity, its build and board by the pairing, its boot
/// slot laid in the node's boot medium, its ROM's files over die 0 and die 1 (none on the third, C:'s), its `sw.txt`
/// in die 1, and every row of the die's SoC table placed or declared with the 7610's own evidence, the map's spans
/// within the table's rows. Returns the drive's files by die.
fn named_as_the_first_build(what: &str, n: &Named) -> [usize; 3] {
    let id = n
        .read
        .ident
        .as_ref()
        .unwrap_or_else(|e| panic!("{what}: its identity: {e}"));
    assert_eq!(
        (id.product.as_str(), id.version.as_str(), id.date.as_str()),
        ("RH-51", "4.0421.4", "22-05-04"),
        "{what}"
    );
    let r = &n.resolution.resolved;
    assert_eq!(
        (r.board.id, r.paired, r.board_given, r.build.map(|b| b.id)),
        (first_board().id, true, false, Some(BUILD)),
        "{what}: the build by its dotted version, the board by the pairing"
    );
    let [m] = &n.media.media[..] else {
        panic!("{what}: one medium")
    };
    let slot: u64 = n.dies.iter().map(|d| u64::from(d.bytes)).sum();
    assert_eq!(
        (m.bytes.len() as u64, n.dies.len()),
        (slot, 3),
        "{what}: the boot slot, the board's three NOR dies end to end"
    );
    // the ROM's files over die 0 and die 1
    let d = &n.read.drive;
    let mut by_die = [0usize; 3];
    for f in d.files() {
        for i in n.dies_of(f) {
            by_die[i] += 1;
        }
    }
    assert!(by_die[0] > 0 && by_die[1] > 0, "{what}: files by die {by_die:?}");
    assert_eq!(by_die[2], 0, "{what}: C:'s die holds no ROM file");
    let sw = d.file("System/Versions/sw.txt").expect("its sw.txt");
    assert_eq!(n.dies_of(sw), [1], "{what}: sw.txt in die 1");
    // every row of the die's SoC table with its evidence, the 7610's own sources
    assert!(!n.soc.is_empty(), "{what}: the die's SoC table");
    for row in &n.soc {
        let ev = row.ev.unwrap_or_else(|| panic!("{what}: {}: its evidence", row.name));
        let src = ev.src();
        assert!(
            ev.cite().names_source() && (src.contains("survey:wd2-7610") || src.contains("survey:rh51-handset")),
            "{what}: {}: {src}",
            row.name
        );
        assert!(
            row.place.is_some() || row.kind == ngfxe_assembly::RowKind::Unplaced,
            "{what}: {}: a place, or declared with none",
            row.name
        );
    }
    let placed: Vec<[u32; 2]> = n.soc.iter().filter_map(|r| r.place).collect();
    for row in &d.map.rows {
        let end = u64::from(row.base) + u64::from(row.size);
        let mut at = u64::from(row.base);
        while at < end {
            let [b, s] = placed
                .iter()
                .find(|[b, s]| u64::from(*b) <= at && at < u64::from(*b) + u64::from(*s))
                .unwrap_or_else(|| panic!("{what}: 0x{at:08X} of the map's row at 0x{:08X}: no row", row.base));
            at = u64::from(*b) + u64::from(*s);
        }
    }
    by_die
}

/// A run asked for on `die` (given with `--flash`) opens the WD2 line's machine on the first board, its boot slot the
/// die as given. `ngfxe identify` names it with no machine.
fn a_run_on_it_opens(what: &str, die: &[u8]) {
    let board = first_board();
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    // no cell on the air, as the factory's runs
    o.net.cell.on = false;
    let inputs = SessionInputs {
        image: Some(Ok(die.to_vec())),
        ..SessionInputs::default()
    };
    let s = Session::open(o, inputs).unwrap_or_else(|e| panic!("{what}: {:?}", e.lines));
    let a = s.assembled();
    assert_eq!(
        (a.facts.board_id, a.behaviour(), Node::kind(&a.machine.nodes()[0])),
        (board.id, ngfxe_node_wd2::BEHAVIOUR, "wd2"),
        "{what}"
    );
    let i = ngfxe_emu_session::open::entry_only("final.nor", &Ok(die.to_vec()), false);
    assert_eq!(
        (i.platform.name(), i.exit, i.identity.map(|x| x.product)),
        ("dct4-wd2", ExitKind::Ok, Some(String::from("RH-51"))),
        "{what}: {:?}",
        i.stderr
    );
}

/// The installer synthesised: the pair under the names the first build's pins give its core and variant.
fn synthetic_installer(c: &syn::Core, v: &syn::Variant) -> Vec<u8> {
    let pins = first_build().pins.expect("its pins");
    let files = vec![
        IsFile::new(pins.member(ImageRole::Mcu).expect("its core"), 0, c.file.clone(), false),
        IsFile::new(
            pins.member(ImageRole::Ppm).expect("its variant"),
            0,
            v.file.clone(),
            false,
        ),
    ];
    installer_b(&build(&IsSetSpec::new(&[""], files))).bytes
}

#[test]
fn a_synthetic_core_and_variant_are_named_in_each_form() {
    let c = syn::core_named(0x7D20, &SW);
    let v = syn::variant(&c, 0x26, "26", &[1, 16, 93]);
    // the core alone: its own tree, four files, the first in die 0
    let n = named("core.c1", &c.file, None, None).unwrap_or_else(|e| panic!("{:?}", e.lines));
    assert_eq!(n.read.form, Form::Core { variant: None });
    assert_eq!(named_as_the_first_build("the core", &n), [1, 3, 0]);
    assert_eq!(n.read.drive.map.rows.len(), 8, "the synthetic map's rows");
    // the core with its variant: the extension's six files in die 1
    let n = named("core.c1", &c.file, Some(("v.26", &v.file)), None).unwrap_or_else(|e| panic!("{:?}", e.lines));
    assert_eq!(named_as_the_first_build("the pair", &n), [1, 3 + 8, 0]);
    // an installer holding the pair under the pinned names
    let package = synthetic_installer(&c, &v);
    let i = named("package.exe", &package, None, None).unwrap_or_else(|e| panic!("{:?}", e.lines));
    assert!(
        matches!(&i.read.form, Form::Installer { build, .. } if *build == BUILD),
        "{:?}",
        i.read.form
    );
    assert_eq!(named_as_the_first_build("the installer", &i), [1, 3 + 8, 0]);
    // the die laid from it, named as the board's boot slot
    let die = i.media.media[0].bytes.to_vec();
    let d = named("final.nor", &die, None, None).unwrap_or_else(|e| panic!("{:?}", e.lines));
    assert_eq!(
        d.read.form,
        Form::Die {
            board: first_board().id
        }
    );
    assert_eq!(named_as_the_first_build("the die", &d), [1, 3 + 8, 0]);
    assert_eq!(&*d.media.media[0].bytes, die.as_slice(), "a die is laid as it is");
    a_run_on_it_opens("the die", &die);
}

/// The first build's core laid with each variant its product registers, the reference one and the one the measured unit
/// runs: either die is named by its ROM as the first build on its board, and a run opens on it. A phone keeps the die
/// it was made with, so one made when the other variant was the reference goes on starting.
#[test]
fn a_die_of_either_registered_variant_is_the_first_builds() {
    let c = syn::core_named(0x7D20, &SW);
    let packs: Vec<&str> = first_build()
        .variants
        .iter()
        .filter_map(|v| v.pack(ImageRole::Ppm))
        .collect();
    assert_eq!(packs, ["02", "26"]);
    let dies: Vec<Vec<u8>> = [(0x02, "02", &[1, 2, 3][..]), (0x26, "26", &[1, 16, 93][..])]
        .iter()
        .map(|(seed, id, languages)| {
            let v = syn::variant(&c, *seed, id, languages);
            let name = format!("RH51PE404214.{id}");
            let pair = named("core.c1", &c.file, Some((&name, &v.file)), None)
                .unwrap_or_else(|e| panic!("{name}: {:?}", e.lines));
            let die = pair.media.media[0].bytes.to_vec();
            let d = named("final.nor", &die, None, None).unwrap_or_else(|e| panic!("{name}: {:?}", e.lines));
            named_as_the_first_build(&name, &d);
            a_run_on_it_opens(&name, &die);
            die
        })
        .collect();
    assert_ne!(dies[0], dies[1], "two dies");
}

/// A product code's file of a synthetic package: its group, its variant by the variant's whole file name, its core and
/// that core's version, which such a file spells without a China build's mark.
fn code_ini(group: &str, variant: &str, core: &str, version: &str) -> Vec<u8> {
    format!(
        "[ProductInfo]\r\nProductType=RH-51\r\nPpmId={variant}\r\nDescription={group}\r\n\r\n[Flashing]\r\n\
         ImageFile={core}\r\nImageFileVersion={}\r\n",
        version.trim_end_matches("ch")
    )
    .into_bytes()
}

/// An installer that lays its files as the 7610's do, the setup's own at its top and the product's in its folder, whose
/// product-type file names no core and no version. It holds three versions' cores, each with a variant under one
/// product code: two versions no build registers, the second a China build, and another image of the first build's
/// version, which its pins don't know. With it, the first of the three cores.
fn installer_of_three_versions() -> (Vec<u8>, Vec<u8>) {
    let type_ini = "[ProductInfo]\r\nProductType=RH-51\r\n\r\n[Flashing]\r\nImageFile=\r\nPPMFile=?\r\n";
    let mut files = vec![
        IsFile::new("setup.dll", 0, b"a setup's own file".to_vec(), true),
        IsFile::new("RH_51.ini", 1, type_ini.as_bytes().to_vec(), true),
    ];
    let mut first = None;
    for (seed, version, stem, core, code, group, id) in [
        (0x7D21, "5.0509.0", "RH51PE505090", "C1", "0511523", "Euro-A", "02"),
        (0x7D31, "4.0437.4ch", "RH51PE404374", "C2", "0514512", "Taiwan", "29"),
        (0x7D41, "4.0421.4", "RH51PE404214", "C9", "0514999", "Region C", "30"),
    ] {
        let spelled = format!("V {version}");
        let c = syn::core_named(seed, &[&spelled, "01-03-05", "RH-51", "(c)NMP"]);
        let v = syn::variant(&c, seed + 1, id, &[1, 16]);
        let (core, variant) = (format!("{stem}.{core}"), format!("{stem}.{id}"));
        let ini = code_ini(group, &variant, &core, version);
        files.push(IsFile::new(&format!("{code}.ini"), 1, ini, true));
        files.push(IsFile::new(&core, 1, c.file.clone(), false));
        files.push(IsFile::new(&variant, 1, v.file, false));
        first.get_or_insert(c.file);
    }
    let set = build(&IsSetSpec::new(&["", "RH-51"], files));
    (installer_b(&set).bytes, first.expect("three versions"))
}

#[test]
fn a_package_of_several_versions_is_known_by_the_cores_its_codes_name() {
    const FIRST: &str = "rh51-v5.0509.0";
    const CHINA: &str = "rh51-v4.0437.4ch";
    // the first build's version on another image: a build of its own, known by its digest too
    const OTHER: &str = "rh51-v4.0421.4-p7e160770";
    let (package, core) = installer_of_three_versions();
    let ids: Vec<String> = unlisted::in_installer("mine.exe", &package)
        .iter()
        .map(Unlisted::id)
        .collect();
    assert_eq!(
        ids,
        [FIRST, CHINA, OTHER],
        "what no build registers, by its cores, in the codes' order"
    );
    // as a host names the file, and the first core given loose
    let i = personal::identify("mine.exe", &package);
    assert_eq!((i.role, &i.builds), (Some(FileRole::Installer), &ids), "{}", i.what);
    assert!(
        i.what.contains("MCU 4.0437.4ch") && i.what.contains("untested version"),
        "{}",
        i.what
    );
    let i = personal::identify("RH51PE505090.C1", &core);
    assert_eq!(
        (i.role, i.builds),
        (Some(FileRole::FlashFile), vec![String::from(FIRST)]),
        "{}",
        i.what
    );
    // each version's variants are those of its own core; the first's holds the product's reference code
    let offered = personal::variants("mine.exe", &package);
    // an offer: its build, each variant's core and pack, the reference one
    type Table<'a> = (&'a str, Vec<[Option<&'a str>; 2]>, Option<usize>);
    let tables: Vec<Table<'_>> = offered
        .iter()
        .map(|o| {
            let pairs = o.entries.iter().map(|e| [e.mcu.as_deref(), e.ppm.as_deref()]).collect();
            (o.build.as_str(), pairs, o.reference)
        })
        .collect();
    assert_eq!(
        tables,
        [
            (FIRST, vec![[Some("RH51PE505090.C1"), Some("RH51PE505090.02")]], Some(0)),
            (CHINA, vec![[Some("RH51PE404374.C2"), Some("RH51PE404374.29")]], None),
            (OTHER, vec![[Some("RH51PE404214.C9"), Some("RH51PE404214.30")]], None),
        ]
    );
    // the first's recipe: its own pair on the pairing's board, the package's rule, no product file; its row alike
    let r = unlisted::from_installer("mine.exe", &package, FIRST, None, None).expect("its recipe");
    let registered = ngfxe_emu_factory::recipe(BUILD, &NoLibrary).expect("the first build's, by name");
    assert_eq!(
        [&r.build, &r.firmware, &r.mcu, &r.ppm, &r.ucp].map(String::as_str),
        [FIRST, "5.0509.0", "RH51PE505090.C1", "RH51PE505090.02", ""]
    );
    assert_eq!(
        (r.board.id, r.procedure, r.made, &r.pm, &r.trust),
        (
            first_board().id,
            registered.procedure,
            registered.made,
            &None,
            &Trust::Unverified
        )
    );
    assert_eq!(ngfxe_emu_factory::support::trial(&r.build), Some(Trial::NotTested));
    let row = Unlisted::by_id(FIRST)
        .and_then(|u| u.support("mine.exe"))
        .expect("its row");
    let files: Vec<FileRole> = row.builds.iter().flat_map(|b| &b.files).map(|f| f.role).collect();
    assert_eq!(files, [FileRole::Installer], "the installer alone");
    // the China build's package holds no reference variant: its own is laid under its own id, chosen or not
    for wanted in [None, Some("0514512")] {
        let laid = unlisted::from_installer("mine.exe", &package, CHINA, None, wanted)
            .unwrap_or_else(|e| panic!("{wanted:?}: {e}"));
        assert_eq!(
            [&laid.build, &laid.mcu, &laid.ppm].map(String::as_str),
            ["rh51-v4.0437.4ch-0514512", "RH51PE404374.C2", "RH51PE404374.29"],
            "{wanted:?}"
        );
    }
    // the first's die, laid from its pair: named by its ROM, of no registered build, on the pairing's board
    let mut host = MemHost::default();
    host.firmwares.insert(r.installer.clone(), package);
    let files = Files::read(&r, &host).expect("its files");
    let die = dct4_wd2::lay(&r, &host, &files).expect("its die laid");
    let n = named("final.nor", &die, None, None).unwrap_or_else(|e| panic!("{:?}", e.lines));
    let id = n.read.ident.as_ref().expect("its identity");
    assert_eq!((id.product.as_str(), id.version.as_str()), ("RH-51", "5.0509.0"));
    let on = &n.resolution.resolved;
    assert_eq!(
        (on.board.id, on.paired, on.build.map(|b| b.id)),
        (first_board().id, true, None)
    );
    a_run_on_it_opens("an untested version's die", &die);
}

/// The file `rel` under the firmware root; `None`, a loud skip, without the root or the file.
fn file_or_skip(test: &str, rel: &str) -> Option<Vec<u8>> {
    let root = root_or_skip(test, Root::Firmwares, rel)?;
    Some(root.read(rel).unwrap_or_else(|e| panic!("{test}: {rel}: {e}")))
}

/// The installer of the first build under the firmware root, checked against its pins; `None`, said, without the root
/// or the file.
fn installer_or_skip(test: &str) -> Option<Vec<u8>> {
    let bytes = file_or_skip(test, INSTALLER)?;
    let pins = first_build().pins.expect("its pins");
    assert_eq!(
        (bytes.len() as u64, sha256_hex(&bytes).to_string()),
        (pins.package.digest.size, pins.package.digest.sha256.to_owned()),
        "{test}: the installer is the one the pins name"
    );
    Some(bytes)
}

/// The 7610's checks of a named image: the map's 17 rows, the core's tree and the drive.
fn the_7610_s_rom(what: &str, n: &Named, drive: usize) {
    let rows: Vec<(u32, u32)> = n.read.drive.map.rows.iter().map(|r| (r.base, r.size)).collect();
    assert_eq!(rows, BOOT_ROWS, "{what}: the boot memory map");
    let d = &n.read.drive;
    assert_eq!(
        (d.core.files.len(), d.files().len(), &d.core.stop),
        (CORE_FILES, drive, &None),
        "{what}: the core's tree and the drive"
    );
}

#[test]
#[ignore = "a firmware trial: the 7610's first build from NGFXE_FIRMWARES"]
fn the_7610s_first_installer_is_named_by_its_rom() {
    let test = "wd2_identify::the_7610s_first_installer_is_named_by_its_rom";
    let Some(bytes) = installer_or_skip(test) else {
        return;
    };
    let n = named("RH-51_dp_EA_v_1_0.exe", &bytes, None, None).unwrap_or_else(|e| panic!("{test}: {:?}", e.lines));
    let pins = first_build().pins.expect("its pins");
    assert_eq!(
        n.read.form,
        Form::Installer {
            build: BUILD,
            core: String::from(pins.member(ImageRole::Mcu).expect("its core")),
            variant: String::from(pins.member(ImageRole::Ppm).expect("its variant")),
        },
        "{test}"
    );
    let by_die = named_as_the_first_build(test, &n);
    the_7610_s_rom(test, &n, DRIVE_FILES);
    let x = n.read.drive.extension.as_ref().expect("its variant's extension ROM");
    // its core out of the installer: alone, its own tree; with the measured unit's variant, that phone's drive
    let tools = Tools::new(Config::default(), HostServices::default()).expect("the tools");
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = tools
        .open_source(Memory::source(bytes), "package.exe", &ctx)
        .expect("the installer opens");
    let core = pins.member(ImageRole::Mcu).expect("its core");
    let [core_bytes, unit] = [core, UNIT_VARIANT].map(|m| {
        package::find(&tools, root, m, &ctx)
            .and_then(|n| package::bytes(&tools, n))
            .unwrap_or_else(|e| panic!("{test}: {m}: {e}"))
    });
    let alone = named(core, &core_bytes, None, None).unwrap_or_else(|e| panic!("{test}: {:?}", e.lines));
    assert_eq!(alone.read.form, Form::Core { variant: None });
    named_as_the_first_build(test, &alone);
    the_7610_s_rom(test, &alone, CORE_FILES);
    let own = named(core, &core_bytes, Some((UNIT_VARIANT, &unit)), None)
        .unwrap_or_else(|e| panic!("{test}: {UNIT_VARIANT}: {:?}", e.lines));
    named_as_the_first_build(test, &own);
    the_7610_s_rom(test, &own, UNIT_DRIVE_FILES);
    say(&format!(
        "{test}: PASS: RH-51 V 4.0421.4; 17 rows; the core's {CORE_FILES} files, the drive's {DRIVE_FILES} with the \
         extension ROM at 0x{:08X} ({} files of its own tree), by die {by_die:?}, and {UNIT_DRIVE_FILES} with \
         {UNIT_VARIANT}; {} SoC rows",
        x.base,
        x.files.len(),
        n.soc.len()
    ));
}

#[test]
#[ignore = "a firmware trial: the 7610's first build from NGFXE_FIRMWARES"]
fn the_7610s_first_die_is_named_by_its_rom() {
    let test = "wd2_identify::the_7610s_first_die_is_named_by_its_rom";
    let Some(installer) = installer_or_skip(test) else {
        return;
    };
    let r = ngfxe_emu_factory::recipe(BUILD, &NoLibrary).expect("its recipe, by name");
    let mut host = MemHost::default();
    host.firmwares.insert(r.installer.clone(), installer);
    ensure(&r, &host, &Options::default()).unwrap_or_else(|e| panic!("{test}: the die laid: {e}"));
    let die = host.read(&die_path(&r.build)).expect("the die in the cache");
    assert_eq!(
        Some(sha256_hex(&die).to_string().as_str()),
        first_build().reference_die(),
        "{test}: the die the build pins"
    );
    let n = named("final.nor", &die, None, None).unwrap_or_else(|e| panic!("{test}: {:?}", e.lines));
    assert_eq!(
        n.read.form,
        Form::Die {
            board: first_board().id
        },
        "{test}"
    );
    let by_die = named_as_the_first_build(test, &n);
    the_7610_s_rom(test, &n, DRIVE_FILES);
    a_run_on_it_opens(test, &die);
    say(&format!(
        "{test}: PASS: the pinned die names RH-51 V 4.0421.4; the drive's {DRIVE_FILES} files by die {by_die:?}; a run \
         opens its machine"
    ));
}

/// The installer `rel` under the firmware root, checked against its SHA-256; `None`, said, without the root or the
/// file.
fn later_or_skip(test: &str, (rel, sha256): (&str, &str)) -> Option<Vec<u8>> {
    let bytes = file_or_skip(test, rel)?;
    assert_eq!(sha256_hex(&bytes).to_string(), sha256, "{test}: {rel}");
    Some(bytes)
}

/// Later packages are known by their cores: the last version's, with the variant it lays by default. EA 5.03 holds
/// three versions' cores and no product-type file (`RH_51.ini`): its product codes' files lie at its installation set's
/// top beside the cores and the variants \[C:fw\], and the factory reads it by the WD2 rules for such a package
/// (`ngfxe_fw_facade::wd2::type_rules`): its two versions no build registers, 4.0437.4 and 4.0441.0, and a code's
/// entry laid with its own variant. The version in its name, 5.0509.0, is named by four codes but its core is not in
/// the package.
#[test]
#[ignore = "a firmware trial: two later packages of the 7610's from NGFXE_FIRMWARES"]
fn the_7610s_later_packages_are_known_by_their_cores() {
    let test = "wd2_identify::the_7610s_later_packages_are_known_by_their_cores";
    let builds = |bytes: &[u8]| -> Vec<String> {
        let mut ids: Vec<String> = unlisted::in_installer("mine.exe", bytes)
            .iter()
            .map(Unlisted::id)
            .collect();
        ids.sort();
        ids
    };
    if let Some(bytes) = later_or_skip(test, LAST) {
        let id = "rh51-v7.0642.0";
        assert_eq!(builds(&bytes), [id], "{test}");
        let r = unlisted::from_installer("mine.exe", &bytes, id, None, None)
            .unwrap_or_else(|e| panic!("{test}: {id}: {e}"));
        assert_eq!(
            [&r.build, &r.mcu, &r.ppm, &r.ucp].map(String::as_str),
            [id, "RH51_52_67_68PE706420.C1", "RH51PE706420.02", ""],
            "{test}: its core with its Euro-A variant"
        );
        say(&format!("{test}: PASS: {}", r.title));
    }
    if let Some(bytes) = later_or_skip(test, SEVERAL) {
        assert_eq!(
            builds(&bytes),
            ["rh51-v4.0437.4", "rh51-v4.0441.0"],
            "{test}: EA 5.03's versions no build registers, read by the WD2 rules"
        );
        let id = "rh51-v4.0441.0";
        let r = unlisted::from_installer("mine.exe", &bytes, id, None, Some("0517073"))
            .unwrap_or_else(|e| panic!("{test}: {id}: {e}"));
        assert_eq!(
            [&r.build, &r.mcu, &r.ppm, &r.ucp].map(String::as_str),
            [
                "rh51-v4.0441.0-0517073",
                "RH51_52_67_68PE404410.C1",
                "RH51PE404410.37",
                ""
            ],
            "{test}: a code's entry, its core with its own variant, the recipe named by its code"
        );
        say(&format!("{test}: PASS: EA 5.03: {}", r.title));
    }
}
