// SPDX-License-Identifier: MPL-2.0

//! The lay of a phone with an application engine (`ngfxe_emu_factory::procedure::dct4_ape`), through the factory's own
//! entry (`ngfxe_emu_factory::ensure`) on a host in memory. Needs `--features upp-omap1`.
//!
//! Firmware trials (`--ignored`; each skips, and says so, without `NGFXE_FIRMWARES` or the shelf): the first builds of
//! the 9500, `ra2-v4.55.01`, made by name from the 44.0 EMEA package and the 9300's package its flash loader is in, and
//! of the 7710, `rm12-v02300`, from the 5.1 EMEA package alone. The modem's plaintext is the image the build's pins key.
//! The modem's flash and the engine's DiskOnChip, written by the chip maker's own loader, are the ones recorded. Then
//! the phone's first start: each press answered by another page, the phone at rest at the end and its modem's flash the
//! die its build pins, to which a published image is held. A second make gives the same die. A few minutes each natively.
//!
//! No firmware byte is kept.

use ngfxe_card::disk::Disk;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_ape;
use ngfxe_emu_factory::{NoLibrary, Options, die_path, ensure, medium_path};
use ngfxe_testkit::Root;
use ngfxe_testkit::trial::{root_or_skip, say};
use ngfxe_tests::factory_host::MemHost;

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
};

/// The 7710's: the core, its user disk inside, and the Euro1 variant; the loader from the same package \[C:run:
/// `dct4-ape` r3\].
const RM12: Trial = Trial {
    test: "omap1_factory::the_7710s_first_build_is_laid_as_recorded_and_twice_the_same",
    build: "rm12-v02300",
    packages: &[("7710 RM-12.zip", "7710 RM-12/RM-12_DP_EMEA_v5.1.exe")],
    modem: "c0c60b1e4dd25b8e6b8ca3d8cd62c18dcb1ab804ff17e2ba3436dbc07d1d1496",
    chip: ("882b426cf4c9a65003578e45fa513c098b2fed3743fcec8dea13e63c7f175bdd", 942),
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

/// Makes `t`'s build twice through the factory's entry and holds both to the record and to each other.
fn laid_as_recorded_and_twice_the_same(t: &Trial) {
    let (test, build) = (t.test, t.build);
    let r = ngfxe_emu_factory::recipe(build, &NoLibrary).expect("its recipe, by name");
    assert_eq!(r.procedure, dct4_ape::PROCEDURE);
    let mut names = vec![r.installer.clone()];
    names.extend(r.loader.as_ref().map(|l| l.installer.clone()));
    names.dedup();
    assert_eq!(
        names.len(),
        t.packages.len(),
        "{test}: the packages asked for: {names:?}"
    );
    let mut firmwares = std::collections::BTreeMap::new();
    for (name, (shelf, member)) in names.into_iter().zip(t.packages.iter().copied()) {
        let Some(root) = root_or_skip(test, Root::Firmwares, shelf) else {
            return;
        };
        let bytes = ngfxe_testkit::files::zip_member(&root.path(shelf), member)
            .unwrap_or_else(|e| panic!("{test}: {shelf}!{member}: {e}"));
        firmwares.insert(name, bytes);
    }
    let (_, b) = ngfxe_catalogue::CATALOGUE.build(build).expect("the build");
    let key = b.key().expect("its key");
    // the lay before the first start, among the stages' files
    let work = |name: &str| format!("{}work/{name}", die_path(build).trim_end_matches("final.nor"));
    let mut dies = Vec::new();
    for make in ["made", "made again"] {
        let host = MemHost {
            firmwares: firmwares.clone(),
            ..MemHost::default()
        };
        let started = std::time::Instant::now();
        let s = ensure(&r, &host, &Options::default()).expect("the die made").stamp;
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
        let f = s.first_start.as_ref().expect("its first start, each press answered");
        assert_eq!(f.keys as usize, r.first_start.len(), "{test}: {make}: every press made");
        let phone = Disk::open(&cache[&medium_path(build, &medium.slot)]).expect("the DiskOnChip's file");
        let changed = phone.changed(&chip).count();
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
