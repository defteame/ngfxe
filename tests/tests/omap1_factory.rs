// SPDX-License-Identifier: MPL-2.0

//! The lay of a phone with an application engine (`ngfxe_emu_factory::procedure::dct4_ape`), through the factory's own
//! entry (`ngfxe_emu_factory::ensure`) on a host in memory. Needs `--features upp-omap1`.
//!
//! A firmware trial (`--ignored`; it skips, and says so, without `NGFXE_FIRMWARES` or the shelf): the 9500's first
//! build, `ra2-v4.55.01`, made by name from the 44.0 EMEA package and the 9300's package its flash loader is in. The
//! modem's plaintext is the image its pins key. The modem's flash and the engine's DiskOnChip, written by the chip
//! maker's own loader, are the ones recorded. Then the phone's first start: each key answered by another page, the phone
//! at rest at the end and its modem's flash the die its build pins, to which a published image is held. A second make
//! gives the same die. A few minutes each natively.
//!
//! No firmware byte is kept.

use ngfxe_card::disk::Disk;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_ape;
use ngfxe_emu_factory::{NoLibrary, Options, die_path, ensure, medium_path};
use ngfxe_testkit::Root;
use ngfxe_testkit::trial::{root_or_skip, say};
use ngfxe_tests::factory_host::MemHost;

/// The build.
const BUILD: &str = "ra2-v4.55.01";
/// The shelf's archives and the packages in them: the phone's own, and the 9300's, whose flash loader writes the
/// DiskOnChip.
const PACKAGES: [(&str, &str); 2] = [
    ("9500 RA-2.zip", "9500 RA-2/RA-2_v_44.0_CCS_emea.exe"),
    ("9300 RAE-6.zip", "9300 RAE-6/RAE-6_ccs_apac_dp_v_1_0_MCUSW4_53.exe"),
];
/// The modem's flash as laid: its image and the made records behind it, the rest erased \[C:run: `dct4-ape` r1\].
const MODEM: &str = "b48bf753463cf1908092702c9ca538b11100452ed272a41abf81d699ae93fe32";
/// The engine's DiskOnChip as laid, by its raw contents, and how many of its 4,096 blocks hold something: the core, the
/// Euro English variant and its user disk \[C:run: `dct4-ape` r1\].
const CHIP: (&str, usize) = ("e044bcf2c1d473bcd68f088abf61296604344b10e06efeb15d2da4c4205bc38e", 1142);

#[test]
#[ignore = "a firmware trial: the 9500's first build from NGFXE_FIRMWARES"]
fn the_9500s_first_build_is_laid_as_recorded_and_twice_the_same() {
    let test = "omap1_factory::the_9500s_first_build_is_laid_as_recorded_and_twice_the_same";
    let r = ngfxe_emu_factory::recipe(BUILD, &NoLibrary).expect("its recipe, by name");
    assert_eq!(r.procedure, dct4_ape::PROCEDURE);
    let loader = r.loader.as_ref().expect("its loader's package").installer.clone();
    let mut firmwares = std::collections::BTreeMap::new();
    for (name, (shelf, member)) in [r.installer.clone(), loader].into_iter().zip(PACKAGES) {
        let Some(root) = root_or_skip(test, Root::Firmwares, shelf) else {
            return;
        };
        let bytes = ngfxe_testkit::files::zip_member(&root.path(shelf), member)
            .unwrap_or_else(|e| panic!("{test}: {shelf}!{member}: {e}"));
        firmwares.insert(name, bytes);
    }
    let (_, b) = ngfxe_catalogue::CATALOGUE.build(BUILD).expect("the build");
    let key = b.key().expect("its key");
    // the lay before the first start, among the stages' files
    let work = |name: &str| format!("{}work/{name}", die_path(BUILD).trim_end_matches("final.nor"));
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
        assert_eq!(sha256_hex(nor).to_string(), MODEM, "{test}: {make}: the modem's flash");
        assert_eq!((got.0.as_str(), got.1), CHIP, "{test}: {make}: the DiskOnChip");
        let f = s.first_start.as_ref().expect("its first start, each key answered");
        assert_eq!(
            f.keys as usize,
            r.first_start.len(),
            "{test}: {make}: every key pressed"
        );
        let phone = Disk::open(&cache[&medium_path(BUILD, &medium.slot)]).expect("the DiskOnChip's file");
        let changed = phone.changed(&chip).count();
        assert!(changed > 0, "{test}: {make}: the first start wrote on the DiskOnChip");
        let die = (
            f.off_at,
            changed,
            s.die.image.sha256.clone(),
            sha256_hex(&phone.raw()).to_string(),
        );
        say(&format!(
            "{test}: {make}: {} keys, at rest and the blocks changed: {die:?}",
            f.keys
        ));
        dies.push(die);
    }
    assert_eq!(dies[0], dies[1], "{test}: two makes give the same die");
    assert_eq!(Some(dies[0].2.as_str()), r.die(), "{test}: the die its build pins");
    say(&format!("{test}: PASS"));
}
