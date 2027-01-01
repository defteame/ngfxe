// SPDX-License-Identifier: MPL-2.0

//! The lay of a phone with an application engine (`ngfxe_emu_factory::procedure::dct4_ape`), through the factory's own
//! entry (`ngfxe_emu_factory::ensure`) on a host in memory. Needs `--features upp-omap1`.
//!
//! Firmware trials (`--ignored`; each skips, and says so, without `NGFXE_FIRMWARES` or the shelf): the first builds of
//! the 9500, `ra2-v4.55.01`, made by name from the 44.0 EMEA package and the 9300's package its flash loader is in, and
//! of the 7710, `rm12-v02300`, from the 5.1 EMEA package alone. The modem's plaintext is the image the build's pins key.
//! The modem's flash and the engine's DiskOnChip, written by the chip maker's own loader, are the ones recorded. Then
//! the phone's first start: each press answered by another page, the phone at rest at the end and its modem's flash the
//! die its build pins, to which a published image is held. A second make, by the apps' and the command line's way from
//! files a person gives (`ngfxe_emu_factory::personal`), gives the same die; each file is known for what it is, and one
//! missing is asked for by its phone's name. The files of each package unpacked are the same set. A few minutes each natively.
//!
//! No firmware byte is kept.

use ngfxe_card::disk::Disk;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::inputs::Package;
use ngfxe_emu_factory::procedure::dct4_ape;
use ngfxe_emu_factory::recipe::BuildRecipe;
use ngfxe_emu_factory::support::FileRole;
use ngfxe_emu_factory::{NoLibrary, Options, die_path, ensure, medium_path, personal, read_stamp};
use ngfxe_testkit::Root;
use ngfxe_testkit::trial::{root_or_skip, say};
use ngfxe_tests::factory_host::MemHost;
use ngfxe_tests::loose;

/// Files as a person gives them: each one's name and bytes.
type Given = Vec<(String, Vec<u8>)>;

/// A build's trial: what it is made from, and what its lay gives.
struct Trial {
    /// The test's name, as its lines say it.
    test: &'static str,
    /// The build.
    build: &'static str,
    /// The shelf's archives and the packages in them, in the recipe's order: the phone's own, then the one its flash
    /// loader is taken from, where that is another.
    packages: &'static [(&'static str, &'static str)],
    /// The modem's flash as laid: its image and the made records behind it, the rest erased.
    modem: &'static str,
    /// The engine's DiskOnChip as laid, by its raw contents, and how many of its 4,096 blocks hold something.
    chip: (&'static str, usize),
    /// What a person reads of each package given, in the same order.
    known: &'static [&'static str],
    /// The builds the phone's own package holds: this one, and a version no product lists.
    holds: &'static [&'static str],
    /// What a person reads who gives the phone's own package alone, where that is not enough.
    asks: Option<&'static str>,
}

/// The 9500's: the core, the Euro English variant and its user disk; the loader from the 9300's package \[C:run:
/// `dct4-ape` r3\].
const RA2: Trial = Trial {
    test: "omap1_factory::the_9500s_first_build_is_laid_as_recorded_and_twice_the_same",
    build: "ra2-v4.55.01",
    packages: &[
        ("9500 RA-2.zip", "9500 RA-2/RA-2_v_44.0_CCS_emea.exe"),
        ("9300 RAE-6.zip", "9300 RAE-6/RAE-6_ccs_apac_dp_v_1_0_MCUSW4_53.exe"),
    ],
    modem: "b48bf753463cf1908092702c9ca538b11100452ed272a41abf81d699ae93fe32",
    chip: ("e044bcf2c1d473bcd68f088abf61296604344b10e06efeb15d2da4c4205bc38e", 1142),
    known: &[
        "a data package installer (RA-2 MCU 05.22(07); RA-2 MCU 04.51(05), untested version); its flash loader is in a \
         package of the Nokia 9300",
        "a package of the Nokia 9300: the flash loader in it is needed beside the installer of the Nokia 9500 \
         Communicator",
    ],
    // the package's Arabic editions are of the version before
    holds: &["ra2-v4.55.01", "ra2-v4.51.5"],
    asks: Some(
        "The Nokia 9500 Communicator also needs the package of the Nokia 9300 for its flash loader: add \
         RAE-6_ccs_apac_dp_v_1_0_MCUSW4_53.exe or RAE-6_ccs_euro_dp_v_1_2_MCUSW4_53.exe",
    ),
};

/// The 7710's: the core, its user disk inside, and the Euro1 variant; the loader from the same package \[C:run:
/// `dct4-ape` r3\].
const RM12: Trial = Trial {
    test: "omap1_factory::the_7710s_first_build_is_laid_as_recorded_and_twice_the_same",
    build: "rm12-v02300",
    packages: &[("7710 RM-12.zip", "7710 RM-12/RM-12_DP_EMEA_v5.1.exe")],
    modem: "c0c60b1e4dd25b8e6b8ca3d8cd62c18dcb1ab804ff17e2ba3436dbc07d1d1496",
    chip: ("882b426cf4c9a65003578e45fa513c098b2fed3743fcec8dea13e63c7f175bdd", 942),
    known: &["a data package installer (RM-12 MCU 04.10.0)"],
    holds: &["rm12-v02300"],
    asks: None,
};

#[test]
#[ignore = "a firmware trial: the 9500's first build from NGFXE_FIRMWARES"]
fn the_9500s_first_build_is_laid_as_recorded_and_twice_the_same() {
    laid_as_recorded_and_twice_the_same(&RA2);
}

#[test]
#[ignore = "a firmware trial: the 7710's first build from NGFXE_FIRMWARES"]
fn the_7710s_first_build_is_laid_as_recorded_and_twice_the_same() {
    laid_as_recorded_and_twice_the_same(&RM12);
}

#[test]
#[ignore = "a firmware trial: the 9500's and the 7710's packages from NGFXE_FIRMWARES"]
fn each_package_is_known_and_one_missing_is_asked_for() {
    let test = "omap1_factory::each_package_is_known_and_one_missing_is_asked_for";
    for t in [&RA2, &RM12] {
        let Some((r, firmwares)) = packages(test, t) else {
            return;
        };
        // under names that say nothing: a file is known by what it holds
        let given: Given = (firmwares.iter().enumerate())
            .map(|(n, (_, b))| (format!("{n}.exe"), b.clone()))
            .collect();
        let known: Vec<_> = given.iter().map(|(n, b)| personal::identify(n, b)).collect();
        assert_eq!(known.iter().map(|i| i.what.as_str()).collect::<Vec<_>>(), t.known);
        let roles = [Some(FileRole::Installer), Some(FileRole::LoaderPackage)];
        for (i, (role, builds)) in known.iter().zip(roles.into_iter().zip([t.holds, &[t.build]])) {
            assert_eq!(i.role, role);
            assert_eq!(i.builds, builds);
        }
        assert!(known[0].loader_of.is_empty());
        // the packages in either order; the phone's own alone; the other phone's alone
        let laid = |files: &[(String, Vec<u8>)]| personal::packages(&r, files).map(|(_, p)| p);
        let turned: Vec<_> = given.iter().rev().cloned().collect();
        for files in [&given, &turned] {
            let p = laid(files).expect("all given");
            assert_eq!(p.package, Package::One(given[0].1.clone()));
            assert_eq!(p.loader.is_some(), given.len() == 2);
        }
        assert_eq!(laid(&given[..1]).err().as_deref(), t.asks);
        if let Some(other) = given.get(1) {
            let why = laid(std::slice::from_ref(other)).expect_err("no package of the phone's own");
            assert!(why.ends_with(&r.installer), "{why}");
            assert_eq!(known[1].loader_of, [t.build]);
        }
        say(&format!("{test}: {}: {:#?}", t.build, t.known));
    }
    say(&format!("{test}: PASS"));
}

#[test]
#[ignore = "a firmware trial: the 9500's and the 7710's packages from NGFXE_FIRMWARES, unpacked"]
fn each_package_unpacked_is_the_same_files() {
    let test = "omap1_factory::each_package_unpacked_is_the_same_files";
    for t in [&RA2, &RM12] {
        let Some((r, firmwares)) = packages(test, t) else {
            return;
        };
        // the files its phone is laid from, out of its installer and out of the archive in it
        let own = &firmwares[0].1;
        let names = r.package_files();
        let mut files: Given = Vec::new();
        for n in &names {
            let member = loose::members(own, r.dpc.as_deref(), &[n]).or_else(|_| loose::members(own, None, &[n]));
            files.extend(member.unwrap_or_else(|e| panic!("{test}: {}: {e}", t.build)));
        }
        let folder: Given = files
            .iter()
            .map(|(n, b)| (format!("{}/{n}", r.product), b.clone()))
            .collect();
        let known = personal::identify_files(&r.product, folder.clone());
        assert_eq!(
            (known.role, known.builds.as_slice()),
            (Some(FileRole::FlashFile), &[t.build.to_owned()][..])
        );
        assert_eq!(known.members.len(), names.len(), "{test}: {}: {}", t.build, known.what);
        for own in [&files, &folder] {
            let given: Given = own.iter().chain(&firmwares[1..]).cloned().collect();
            let (laid, p) = personal::packages(&r, &given).expect("all given");
            assert_eq!((laid.build, laid.dpc), (r.build.clone(), None));
            let Package::Set(set) = p.package else {
                panic!("{test}: {}: not a set of files", t.build)
            };
            assert!(
                files.iter().all(|f| set.contains(f)),
                "{test}: {}: another file",
                t.build
            );
            assert!(p.loader.is_some(), "{test}: {}: its flash loader", t.build);
        }
        say(&format!("{test}: {}: {}", t.build, known.what));
    }
    // both packages in one folder: each its own phone's
    let shelf = [&RA2, &RM12].map(|t| packages(test, t));
    let [Some((_, ra2)), Some((_, rm12))] = shelf else {
        return;
    };
    let all: Given = ra2
        .into_iter()
        .chain(rm12)
        .map(|(n, b)| (format!("installers/{n}"), b))
        .collect();
    let known = personal::identify_files("installers", all);
    assert_eq!(
        (known.role, known.builds, known.loader_of),
        (
            Some(FileRole::Installer),
            [RA2.holds, RM12.holds].concat().into_iter().map(String::from).collect(),
            RA2.holds.iter().copied().map(String::from).collect()
        )
    );
    say(&format!("{test}: {}", known.what));
    say(&format!("{test}: PASS"));
}

/// `t`'s recipe by name, and the packages it asks for, in its order, from the shelf; `None` where one is not there
/// (said).
fn packages(test: &str, t: &Trial) -> Option<(BuildRecipe, Given)> {
    let r = ngfxe_emu_factory::recipe(t.build, &NoLibrary).expect("its recipe, by name");
    assert_eq!(r.procedure, dct4_ape::PROCEDURE);
    let mut names = vec![r.installer.clone()];
    names.extend(r.loader.as_ref().map(|l| l.installer.clone()));
    names.dedup();
    assert_eq!(
        names.len(),
        t.packages.len(),
        "{test}: the packages asked for: {names:?}"
    );
    let mut firmwares = Vec::new();
    for (name, (shelf, member)) in names.into_iter().zip(t.packages.iter().copied()) {
        let root = root_or_skip(test, Root::Firmwares, shelf)?;
        let bytes = ngfxe_testkit::files::zip_member(&root.path(shelf), member)
            .unwrap_or_else(|e| panic!("{test}: {shelf}!{member}: {e}"));
        firmwares.push((name, bytes));
    }
    Some((r, firmwares))
}

/// Makes `t`'s build twice, through the factory's entry and from the files as a person gives them, and holds both to
/// the record and to each other.
fn laid_as_recorded_and_twice_the_same(t: &Trial) {
    let (test, build) = (t.test, t.build);
    let Some((r, firmwares)) = packages(test, t) else {
        return;
    };
    let (_, b) = ngfxe_catalogue::CATALOGUE.build(build).expect("the build");
    let key = b.key().expect("its key");
    // the lay before the first start, among the stages' files
    let work = |name: &str| format!("{}work/{name}", die_path(build).trim_end_matches("final.nor"));
    let (mut dies, mut laid) = (Vec::new(), None);
    for (make, given) in [("made", false), ("made again, from the files given", true)] {
        let started = std::time::Instant::now();
        let (host, s) = if given {
            let host = MemHost::default();
            let built = personal::build_given(build, firmwares.clone(), &host).expect("the die made");
            assert!(built.reference && !built.cached, "{test}: {make}: {built:?}");
            let s = read_stamp(&host, build).expect("its stamp");
            (host, Box::new(s))
        } else {
            let host = MemHost {
                firmwares: firmwares.iter().cloned().collect(),
                ..MemHost::default()
            };
            let s = ensure(&r, &host, &Options::default()).expect("the die made").stamp;
            (host, s)
        };
        say(&format!("{test}: {make} in {:.1?}", started.elapsed()));
        assert_eq!(
            (s.mcu.image.size, s.mcu.image.sha256.as_str()),
            (key.size, key.sha256),
            "{test}: {make}: the modem's plaintext is the image its pins key"
        );
        let [medium] = s.die.media.as_slice() else {
            panic!("{test}: {make}: one medium beside the die: {:?}", s.die.media);
        };
        let cache = host.cache.lock().expect("the host's files");
        // a build from a person's files keeps no stage's files: its phone is held to the first one below
        if !given {
            let nor = &cache[&work("laid.nor")];
            let chip = Disk::open(&cache[&work("laid.nand")]).expect("the DiskOnChip as laid");
            let held = (0..chip.blocks()).filter(|n| chip.block(*n).is_some()).count();
            let got = (sha256_hex(&chip.raw()).to_string(), held);
            say(&format!(
                "{test}: {make}: the modem's flash {}, the chip {got:?}",
                sha256_hex(nor)
            ));
            assert_eq!(
                sha256_hex(nor).to_string(),
                t.modem,
                "{test}: {make}: the modem's flash"
            );
            assert_eq!((got.0.as_str(), got.1), t.chip, "{test}: {make}: the DiskOnChip");
            laid = Some(chip);
        }
        let chip = laid.as_ref().expect("the lay before the first start");
        let f = s.first_start.as_ref().expect("its first start, each press answered");
        assert_eq!(f.keys as usize, r.first_start.len(), "{test}: {make}: every press made");
        let phone = Disk::open(&cache[&medium_path(build, &medium.slot)]).expect("the DiskOnChip's file");
        let changed = phone.changed(chip).count();
        assert!(changed > 0, "{test}: {make}: the first start wrote on the DiskOnChip");
        let die = (
            f.off_at,
            changed,
            s.die.image.sha256.clone(),
            sha256_hex(&phone.raw()).to_string(),
        );
        say(&format!(
            "{test}: {make}: {} presses, at rest and the blocks changed: {die:?}",
            f.keys
        ));
        dies.push(die);
    }
    assert_eq!(dies[0], dies[1], "{test}: two makes give the same die");
    assert_eq!(Some(dies[0].2.as_str()), r.die(), "{test}: the die its build pins");
    say(&format!("{test}: PASS"));
}
