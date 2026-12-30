// SPDX-License-Identifier: MPL-2.0

//! The WD2 procedure (`ngfxe_emu_factory::procedure::dct4_wd2`), through the factory's own entry
//! (`ngfxe_emu_factory::ensure`) on a host in memory. Needs `--features wd2`.
//!
//! - A synthesised pair (`ngfxe-testkit`'s `synth::wd2`: a core whose ROM runs into its second die and a variant of
//!   it, in an installer), laid on the 7610's first board by the procedure's lay alone (`dct4_wd2::lay`): the die is
//!   the board's boot slot (its three NOR dies end to end), both of Nokia's ROM digests match over it. The same pair in
//!   two installers, the variant and its product codes in one of their own, gives the same die.
//! - Firmware trials (`--ignored`; each skips, and says so, without `NGFXE_FIRMWARES` or the 7610's shelf): the 7610's
//!   first build, `rh51-v4.0421.4`, made by name from its EA 1.0 installer: its core's plaintext the image its pins
//!   key; its lay the one recorded, both digests matching over it with the ranges and MD5s measured on the shelf
//!   \[C:run: 2026-12-24\]; then its factory state, each step held to the phone's own answer on the FBUS cable (the
//!   factory set, the start-up reason and the receive tuning its rule makes written by the PERM server and read back,
//!   the power-off) and the phone switching itself off; then its first boot, the reason asked and found, the C: drive
//!   formatted and set up by the phone's own code, the phone's own write of the reason once its factory settings are
//!   restored read back (100), the power-off once the drive has settled answered and the phone off; then its first
//!   start, S60's questions answered and the network's time switched on, the phone restarting itself on the last key,
//!   the power-off answered and the phone off; the die the one the build pins, a bring-up die, its permanent memory and
//!   its C: drive written. The die is made once and kept in the die cache (`NGFXE_CACHE`, as `ngfxe factory build`
//!   keeps it; about 40 minutes natively). Started again, the die mounts its C: drive and keeps it: no question of the
//!   reason at EStart's point, its first question the start's later read, which finds 100, no block of the drive's die
//!   erased, no start-up note, the screen the idle screen, no question for the time before it. The installer's table
//!   offering its `.02` (Euro-A) as the reference variant and its `.26` (Russia), the measured unit's, as another, both
//!   complete.
//! - The same trial, shorter, of the 6600's build, `nhl10-v5.53.0`, from its two installers, EUR 5.0 with the core
//!   and EUR 5.06 with the Euro-A variant: its lay the one recorded, both digests matching over it on the board's four
//!   dies; its factory state, its first boot and its first start answered and the phone off at the steps recorded; the
//!   die the one the build pins (about 22 minutes natively).
//!
//! No firmware byte is kept.

use ngfxe_bytes::ReadAt;
use ngfxe_desc::{BuildPins, FilePin};
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::inputs::Files;
use ngfxe_emu_factory::procedure::dct4_wd2::{self, FlashView};
use ngfxe_emu_factory::{BuildRecipe, Host, NoLibrary, Options, Stamp, Trust, die_path, ensure};
use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_fw_facade::wd2::{Reading, check};
use ngfxe_testkit::Root;
use ngfxe_testkit::corpus::CacheError;
use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build};
use ngfxe_testkit::synth::launcher::installer_b;
use ngfxe_testkit::synth::wd2 as syn;
use ngfxe_testkit::trial::{root_or_skip, say, skip};
use ngfxe_tests::factory_host::{CacheHost, MemHost};
use ngfxe_tests::session::steady;

/// The first build.
const BUILD: &str = "rh51-v4.0421.4";
/// Its lay alone, the boot slot the node runs from reset: the core and `.02` laid, both digests matching
/// \[C:run: 2026-12-24\].
const LAID: &str = "d0b59228681fc0181ee8cb537d45bc80423716879e912088078d84fc17d2a61a";
/// Its factory state's answers on the FBUS cable, in order: (what, step, the first 20 bytes as the PC received them)
/// \[C:run: behaviour 45\]. A made record's read-back is longer: the factory itself holds it to the record whole.
const FACTORY_STATE: [(&str, u64, &str); 10] = [
    (
        "factory set Full: NVD_SET_DEFAULT_RESP, status 0",
        256_085_760,
        "01 1b 00 02 00 00 00 00",
    ),
    (
        "the start-up reason written: PERM's answer, status 0",
        300_173_568,
        "01 1c 00 03 00 01 05 04 09 00",
    ),
    (
        "the start-up reason read back: status 0, the value written",
        310_194_432,
        "01 1c 00 05 00 01 00 00 00 00 00 00 00 0e 00 00 00 02 69 00",
    ),
    (MADE_WRITTEN, 315_540_224, "01 1c 00 03 00 01 05 04 0a 00"),
    (
        MADE_READ,
        320_455_680,
        "01 1c 00 05 00 01 00 00 00 00 00 00 00 7e 00 00 00 72 10 ac",
    ),
    (MADE_WRITTEN, 325_528_064, "01 1c 00 03 00 01 05 04 0b 00"),
    (
        MADE_READ,
        330_446_592,
        "01 1c 00 05 00 01 00 00 00 00 00 00 00 7a 00 00 00 6e 10 ac",
    ),
    (MADE_WRITTEN, 335_527_936, "01 1c 00 03 00 01 05 04 0c 00"),
    (
        MADE_READ,
        340_446_208,
        "01 1c 00 05 00 01 00 00 00 00 00 00 00 7a 00 00 00 6e 10 ac",
    ),
    ("power off: 68 00", 360_133_888, "01 24 00 68 00 00"),
];
/// The answers to a made record's write and read: PM record 1's subs 0, 4 and 8, the three bands' receive tuning.
const MADE_WRITTEN: &str = "a record the factory makes written: PERM's answer, status 0";
const MADE_READ: &str = "the record read back: status 0, the bytes written";
/// The phone off after the power-off: its step and the power chip's reason, the cellular software's own power-off from
/// its shutdown timer \[C:run: behaviour 45\].
const FACTORY_STATE_OFF: (u64, &str) = (
    613_951_210,
    "the firmware wrote WDR = 0 (hw_uem_poweroff) -- the run ends here",
);
/// The factory state's die, the first boot's input \[C:run\]: the same under behaviours 35, 41, 42 and 43.
const FACTORY_STATE_DIE: &str = "78219971a2a4bbc4ec5f3bb72f29f2a9993eef99ddf75d37ee657f2a5a99fd76";
/// The first boot as recorded: the step the kernel side asked the start-up reason (found), the bytes the phone wrote
/// on its C: drive's die, the phone's answers (PERM's read-back of the reason the phone wrote itself, then the
/// power-off) by their steps, then the phone off and the power chip's reason \[C:run: behaviour 45\].
const FIRST_BOOT: (u64, u64, [u64; 2], u64, &str) = (
    100_666_324,
    364_182,
    [5_600_194_560, 5_700_133_888],
    5_721_529_579,
    "the firmware wrote WDR = 0 (hw_uem_poweroff) -- the run ends here",
);
/// The first boot's die, the first start's input \[C:run: behaviour 45\].
const FIRST_BOOT_DIE: &str = "68cf7a7ca1223bbb781eaee53540b1fdb3ae52ccd729a2f18ab43451097fc353";
/// The first start as recorded: how many keys, the step the phone restarted itself at, the power-off's answer, the
/// phone off, and the bytes its C: drive's die then holds \[C:run: behaviour 45\].
const FIRST_START: (u32, u64, u64, u64, u64) = (23, 4_064_729_482, 5_080_534_016, 5_099_276_640, 756_103);
/// The power chip's reason as the phone goes off after it: its clock runs by then, its alarm at midnight.
const FIRST_START_OFF: &str = "the firmware wrote WDR = 0 (hw_uem_poweroff) -- the run ends here (the RTC alarm falls \
                               past --steps)";
/// The next boot's budget: past S60's start to its idle screen, which stands from about 450 M \[C:run\].
const NEXT_TICKS: u64 = 1_000_000_000;
/// Where EStart asks the start-up reason after a failed mount of the C: drive: at about 101 M steps (the first boot's
/// question) \[C:run: behaviour 44\]. The start's own first read comes at about 133 M once the SIM card is modelled
/// \[C:run: behaviour 44\], so a question past this step is another program's.
const NEXT_ESTART: u64 = 110_000_000;
/// The next boot's questions of the start-up reason, all past EStart's point: the first the start's later read, which
/// finds the phone's own 100, so no restore of factory settings follows, and how many in all \[C:run: behaviour 45\].
const NEXT_REASONS: (u64, usize) = (132_965_413, 8);
/// The start-up note's screen, "Phone start-up failed. Contact the retailer.", by its digest (`tests/src/wd2.rs`'s
/// `SCREEN_SHA256`).
const START_UP_NOTE: &str = ngfxe_tests::wd2::SCREEN_SHA256;
/// The next boot's screen at its budget, by the digest of its RGB888 rows: the idle screen of a phone no cell answers
/// \[C:run\].
const NEXT_SCREEN: &str = "42323a34b597a8b44ab72ff2974fd1104bf390531ae3e67be33bc63083b238fc";
/// The shelf archive and its EA 1.0 installer.
const SHELF: &str = "7610 RH-51.zip";
const MEMBER: &str = "7610 RH-51/RH-51_dp_EA_v_1_0_MCU4_0421_4-Jun03-115058.exe";

/// The 6600's build, its shelf archive and its two installers: the core's, EUR 5.0, and the variant's, EUR 5.06.
const BUILD_6600: &str = "nhl10-v5.53.0";
const SHELF_6600: &str = "6600 NHL-10.zip";
const MEMBER_6600: &str = "6600 NHL-10/NHL-10_dp_EUR_v_5_0_MCUSW5_53_0.exe";
const VARIANT_MEMBER_6600: &str = "6600 NHL-10/NHL-10_dp_EUR_v_5_06_MCUSW5_53_0.exe";
/// Its lay alone: the core and the variant `.02`, on the board's four dies end to end \[C:run: `dct4-wd2` r6\].
const LAID_6600: &str = "ad1a684b854556a4d51e05d0cc788fb5a3d59e2f74281cf9aafc9d492517d092";
/// Its factory state: the phone off after the power-off, and its die, the first boot's input \[C:run: behaviour 44\].
const FACTORY_STATE_6600: (u64, &str) = (
    613_951_511,
    "2d0a214351e9240e3526a8a2de0660b4e538eec839790c5c67c2b0b231571e90",
);
/// Its first boot: the step the kernel side asked the start-up reason, the bytes the phone wrote on its C: drive, the
/// steps of the read-back of its own reason and of the power-off's answer, and the phone off \[C:run: behaviour 44\].
const FIRST_BOOT_6600: (u64, u64, [u64; 2], u64) =
    (106_178_408, 476_954, [5_600_195_328, 5_700_134_400], 5_719_625_686);
/// Its first boot's die, the first start's input, and its first start, as [`FIRST_START`] \[C:run: behaviour 45\].
const FIRST_BOOT_DIE_6600: &str = "3781ead5e47ee3e4354ae88856cf97939306b27ed808b0805ff5b9312642cbc2";
const FIRST_START_6600: (u32, u64, u64, u64, u64) = (25, 4_936_186_865, 5_954_134_528, 5_972_257_892, 945_447);
/// Its C: drive in the boot slot: from the first whole block past the variant's extension ROM to the second die's end.
const C_DRIVE_6600: std::ops::Range<usize> = 0x0094_0000..0x0100_0000;

/// The first board, as the catalogue registers it with the family.
fn first_board() -> &'static ngfxe_desc::Board {
    pins_of(BUILD).board
}

/// The build `build`'s pins, with the wd2 family.
fn pins_of(build: &str) -> &'static BuildPins {
    let (_, b) = ngfxe_catalogue::CATALOGUE.build(build).expect("the build");
    b.pins.expect("its pins")
}

/// Each entry's first and last address, MD5 (hex) and whether it matches, over a die laid on `board`'s banks.
fn digests_over(die: &[u8], r: &BuildRecipe) -> Vec<(u8, u32, u32, String, bool)> {
    let banks = dct4_wd2::banks(r).expect("the board's banks");
    let view = FlashView::over(die, &banks);
    check(&view)
        .expect("the die reads")
        .into_iter()
        .map(|c| {
            (
                c.digest.entry,
                c.digest.first,
                c.digest.last,
                ngfxe_bytes::hex::Hex(&c.digest.md5).to_string(),
                matches!(c.reading, Reading::Matches(_)),
            )
        })
        .collect()
}

/// An installer of `files`.
fn installer_of(files: Vec<IsFile>) -> Vec<u8> {
    installer_b(&build(&IsSetSpec::new(&[""], files))).bytes
}

/// The synthesised pair's files: the core; the variant and a product code's file naming both.
fn synthetic_pair() -> (IsFile, [IsFile; 2], syn::Core, syn::Variant) {
    let c = syn::core(0x7D02);
    let v = syn::variant(&c, 0x26, "26", &[1, 2]);
    let code = b"[ProductInfo]\r\nProductType=XW-01\r\nPpmId=XW01PE10001.26\r\nDescription=Region A\r\n\r\n\
                 [Flashing]\r\nImageFile=XW01PE10001.C1\r\nImageFileVersion=1.0001.1\r\n"
        .to_vec();
    let core = IsFile::new("XW01PE10001.C1", 0, c.file.clone(), false);
    let variant = [
        IsFile::new("XW01PE10001.26", 0, v.file.clone(), false),
        IsFile::new("0600001.ini", 0, code, true),
    ];
    (core, variant, c, v)
}

/// The synthesised pair's recipe, from one installer.
fn synthetic_recipe() -> BuildRecipe {
    BuildRecipe {
        build: String::from("wd2-synthetic-pair"),
        title: String::from("a synthesised core and variant"),
        product: String::from("XW-01"),
        firmware: String::from("1.0001.1"),
        installer: String::from("package.exe"),
        variant_installer: None,
        loader: None,
        dpc: None,
        mcu: String::from("XW01PE10001.C1"),
        corpus_mcu: None,
        ucp: String::new(),
        ppm: String::from("XW01PE10001.26"),
        nai: None,
        pm: None,
        sw_type: None,
        made: &[],
        settings: &[],
        first_start: &[],
        first_desk: None,
        switches_off: false,
        first_use: &[],
        trust: Trust::Unverified,
        board: first_board(),
        dsp: DspChoice::Lle,
        procedure: dct4_wd2::PROCEDURE,
        variant: None,
    }
}

#[test]
fn a_pair_in_two_installers_is_laid_as_from_one() {
    let (core, variant, _, _) = synthetic_pair();
    let [ppm, code] = variant.clone();
    let one = synthetic_recipe();
    let two = BuildRecipe {
        variant_installer: Some(String::from("variants.exe")),
        ..one.clone()
    };
    let mut host = MemHost::default();
    let whole = installer_of(vec![core.clone(), ppm, code]);
    host.firmwares.insert(one.installer.clone(), whole);
    let files = Files::read(&one, &host).expect("its file");
    let expected = dct4_wd2::lay(&one, &host, &files).expect("the die laid from one");
    // the variant and its product codes in an installer of their own
    host.firmwares.insert(two.installer.clone(), installer_of(vec![core]));
    let alone = Files::read(&one, &host).expect("its file");
    let e = dct4_wd2::lay(&one, &host, &alone).expect_err("no variant");
    assert!(e.to_string().contains("XW01PE10001.26 is not in package.exe"), "{e}");
    let e = Files::read(&two, &host).expect_err("the second one absent");
    assert!(e.to_string().contains("variants.exe"), "{e}");
    let second = installer_of(variant.to_vec());
    host.firmwares.insert(String::from("variants.exe"), second.clone());
    let files = Files::read(&two, &host).expect("its two files");
    assert_eq!(
        dct4_wd2::lay(&two, &host, &files).expect("the die laid from two"),
        expected
    );
    // each is an input of its own, and the key names both; a recipe of one installer keys what it always has
    let inputs = files.fingerprints();
    let roles: Vec<&str> = inputs.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(roles, ["installer", "variant-installer"]);
    assert_eq!(inputs[1].1.sha256, sha256_hex(&second).to_string());
    let key = |r: &BuildRecipe| serde_json::to_value(r.key_fields()).expect("its key");
    assert_eq!(key(&two)["variant-installer"], "variants.exe");
    assert!(key(&one).get("variant-installer").is_none());
    assert_eq!(key(&two.of_one_installer()), key(&one));
    // a member neither holds is named with both
    let lacks = BuildRecipe {
        ppm: String::from("XW01PE10001.27"),
        variant_installer: Some(String::from("variants.exe")),
        ..one
    };
    let e = dct4_wd2::lay(&lacks, &host, &files).expect_err("no such variant");
    let words = "XW01PE10001.27 is not in package.exe or variants.exe";
    assert!(e.to_string().contains(words), "{e}");
}

#[test]
fn a_synthetic_pair_is_laid_into_the_boot_slot_and_held_to_both_digests() {
    let (core, [ppm, code], c, v) = synthetic_pair();
    let installer = installer_of(vec![core, ppm, code]);
    let r = synthetic_recipe();
    let mut host = MemHost::default();
    host.firmwares.insert(r.installer.clone(), installer);
    let files = Files::read(&r, &host).expect("its files");
    let die = dct4_wd2::lay(&r, &host, &files).expect("the die laid");
    // the board's three dies end to end: 16 MiB at 0, 16 MiB at 0x02000000, 8 MiB at 0x04000000
    let banks = dct4_wd2::banks(&r).unwrap();
    assert_eq!(
        banks.iter().map(|d| (d.base, d.bytes)).collect::<Vec<_>>(),
        [(0, 0x0100_0000), (0x0200_0000, 0x0100_0000), (0x0400_0000, 0x0080_0000)]
    );
    assert_eq!(die.len(), 0x0280_0000);
    // the core's ROM in die 0 and die 1 as the CPU reads it, the variant's re-stamps over it, its extension in die 1
    let view = FlashView::over(&die, &banks);
    let mut at_die1 = vec![0u8; 0x1000];
    view.read_exact_at(u64::from(syn::DIE1_AT), &mut at_die1).unwrap();
    assert_eq!(at_die1, c.rom[syn::DIE0 as usize..syn::DIE0 as usize + 0x1000]);
    let mut ext = vec![0u8; v.extension.len()];
    view.read_exact_at(u64::from(syn::EXT_AT), &mut ext).unwrap();
    assert_eq!(ext, v.extension);
    assert!(
        die[0x0200_0000..].iter().all(|b| *b == 0xFF),
        "the C: drive's die erased"
    );
    let got = digests_over(&die, &r);
    assert_eq!(
        got.iter().map(|g| (g.0, g.4)).collect::<Vec<_>>(),
        [(0, true), (1, true)],
        "{got:?}"
    );
    // laid again: the same bytes
    assert_eq!(dct4_wd2::lay(&r, &host, &files).expect("laid again"), die);
}

/// The installer `pin` names, the member `member` of the archive `shelf`, checked against it; `None`, a loud skip,
/// without the root or the archive.
fn installer_or_skip(test: &str, pin: &FilePin, shelf: &str, member: &str) -> Option<Vec<u8>> {
    let root = root_or_skip(test, Root::Firmwares, shelf)?;
    let bytes = ngfxe_testkit::files::zip_member(&root.path(shelf), member)
        .unwrap_or_else(|e| panic!("{test}: {shelf}!{member}: {e}"));
    assert_eq!(
        (bytes.len() as u64, sha256_hex(&bytes).to_string()),
        (pin.digest.size, pin.digest.sha256.to_owned()),
        "{test}: the installer is the one the pins name"
    );
    Some(bytes)
}

#[test]
#[ignore = "a firmware trial: the 7610's first build from NGFXE_FIRMWARES"]
fn the_7610s_first_build_is_laid_then_booted_for_its_factory_state_and_first_start() {
    let test = "wd2_factory::the_7610s_first_build_is_laid_then_booted_for_its_factory_state_and_first_start";
    let Some(installer) = installer_or_skip(test, &pins_of(BUILD).package, SHELF, MEMBER) else {
        return;
    };
    let dies = match ngfxe_testkit::corpus::cache_root() {
        Ok(root) => root.join("dies"),
        Err(CacheError::Usage(why)) => panic!("{test}: {why}"),
        Err(e) => {
            skip(test, &format!("no die cache ({e})"));
            return;
        }
    };
    let r = ngfxe_emu_factory::recipe(BUILD, &NoLibrary).expect("its recipe, by name");
    assert_eq!((r.procedure, r.ucp.as_str()), (dct4_wd2::PROCEDURE, ""));
    // the die made once and kept in the die cache, as `ngfxe factory build` keeps it; its key checked at each use
    let host = CacheHost {
        firmwares: [(r.installer.clone(), installer)].into(),
        dies,
    };
    // the lay alone: the boot slot the node runs from reset, held to both digests
    let files = Files::read(&r, &host).expect("its files");
    let laid = dct4_wd2::lay(&r, &host, &files).expect("the die laid");
    assert_eq!(laid.len(), 0x0280_0000, "{test}: the boot slot");
    assert_eq!(
        digests_over(&laid, &r),
        [
            (
                0,
                0x51C0_0000,
                0x51DE_1FFF,
                String::from("ef63c4f07919545c007ead18f508dd5b"),
                true
            ),
            (
                1,
                0x5000_9000,
                0x518F_2FFF,
                String::from("9a5a9a14eadd95fe41a7c02983d0ed82"),
                true
            ),
        ],
        "{test}"
    );
    assert_eq!(sha256_hex(&laid).to_string(), LAID, "{test}: the lay recorded");
    // the die: the lay booted for its factory state, then its first boot, then its first start
    let started = std::time::Instant::now();
    let ready = ensure(&r, &host, &Options::default()).expect("the die made");
    say(&format!(
        "{test}: the die {:?} in {:.1?}",
        ready.status,
        started.elapsed()
    ));
    let s = &ready.stamp;
    let (_, b) = ngfxe_catalogue::CATALOGUE.build(BUILD).expect("the first build");
    let key = b.pins.and_then(|p| p.mcu).expect("its key");
    assert_eq!(
        (s.mcu.image.size, s.mcu.image.sha256.as_str()),
        (key.size, key.sha256),
        "{test}: the core's plaintext is the image its pins key"
    );
    assert!(s.mcu.how.contains("Nokia's ROM digests match"), "{test}: {}", s.mcu.how);
    assert_eq!(
        s.lay.as_ref().map(|l| (l.procedure.as_str(), l.sha256.as_str())),
        Some((format!("dct4-wd2 r{}", dct4_wd2::REVISION).as_str(), LAID)),
        "{test}: the stamp's lay"
    );
    assert!(
        s.is_bringup(),
        "{test}: a bring-up die, its stamp naming what its lay leaves out"
    );
    assert_eq!(s.key.dsp.as_deref(), Some("lle"), "{test}: the DSP's own code ran");
    // the factory state: each step answered by the phone, then the phone off; its die
    let c = s.stage_c.as_ref().expect("its factory state");
    let answers: Vec<(&str, u64, &str)> = c
        .answers
        .iter()
        .map(|a| (a.what.as_str(), a.at, a.bytes.get(..20 * 3 - 1).unwrap_or(&a.bytes)))
        .collect();
    say(&format!(
        "{test}: the factory state's answers {answers:?}; off at {} ({}); its die {}",
        c.off_at, c.off_reason, c.sha256
    ));
    assert_eq!(answers, FACTORY_STATE, "{test}: the phone's answers, in order");
    assert_eq!(
        (c.answered, c.off_at, c.off_reason.as_str(), c.sha256.as_str()),
        (true, FACTORY_STATE_OFF.0, FACTORY_STATE_OFF.1, FACTORY_STATE_DIE),
        "{test}: the phone off by its own power-off, its die the one recorded"
    );
    // the first boot: the reason asked and found, the C: drive formatted by the phone, its own reason written and read
    // back, then the phone off
    let f = s.first_boot.as_ref().expect("its first boot");
    let first: Vec<(&str, u64, &str)> = f
        .answers
        .iter()
        .map(|a| (a.what.as_str(), a.at, a.bytes.as_str()))
        .collect();
    say(&format!(
        "{test}: the first boot: the reason asked at {}, {} bytes written on the C: drive's die; {first:?}; off at {} \
         ({})",
        f.reason_at, f.written, f.off_at, f.off_reason
    ));
    assert_eq!(
        (f.reason_at, f.written, first, f.off_at, f.off_reason.as_str()),
        (
            FIRST_BOOT.0,
            FIRST_BOOT.1,
            vec![
                (
                    "the start-up reason read back: status 0, the phone's 100",
                    FIRST_BOOT.2[0],
                    "01 1c 00 05 00 01 00 00 00 00 00 00 00 0e 00 00 00 02 64 00"
                ),
                ("power off: 68 00", FIRST_BOOT.2[1], "01 24 00 68 00 00")
            ],
            FIRST_BOOT.3,
            FIRST_BOOT.4
        ),
        "{test}: the first boot as recorded"
    );
    let die = host.read(&die_path(&r.build)).expect("the die in the cache");
    assert_eq!(sha256_hex(&die).to_string(), s.die.image.sha256);
    assert_eq!(f.sha256, FIRST_BOOT_DIE, "{test}: the first boot's die as recorded");
    assert_eq!(die.len(), 0x0280_0000, "{test}: the boot slot");
    first_start(test, &ready.stamp, &die[0x0200_0000..], FIRST_START);
    assert!(laid[0x0200_0000..].iter().all(|x| *x == 0xFF));
    // the permanent memory, the second die's top 256 KiB in the slot: written by the phone, where the lay left it erased
    let pmm = 0x0100_0000 + (0x02FC_0000 - 0x0200_0000)..0x0200_0000;
    assert!(
        laid[pmm.clone()].iter().all(|x| *x == 0xFF),
        "{test}: the lay's permanent memory erased"
    );
    assert!(
        die[pmm].iter().any(|x| *x != 0xFF),
        "{test}: the permanent memory written"
    );
    // the die its build pins (a cached stamp's word is its build's)
    assert_eq!(
        Some(s.die.image.sha256.as_str()),
        b.reference_die(),
        "{test}: the die the build pins"
    );
    next_boot(test, die);
    say(&format!(
        "{test}: PASS: die {} ({} to its pin when made)",
        s.die.image.sha256, s.die.golden
    ));
}

/// The first start in the stamp `s`, held to `recorded` ([`FIRST_START`]): the questions answered, the network's time
/// switched on, the phone's own restart on the last key, its power-off answered and the phone off by its own hand; the
/// die it left the die, with that many bytes written on its C: drive, `c_drive`.
fn first_start(test: &str, s: &Stamp, c_drive: &[u8], recorded: (u32, u64, u64, u64, u64)) {
    let f = s.first_start.as_ref().expect("its first start");
    let answered: Vec<(&str, u64, &str)> = f
        .answers
        .iter()
        .map(|a| (a.what.as_str(), a.at, a.bytes.as_str()))
        .collect();
    let written = c_drive.iter().filter(|x| **x != 0xFF).count() as u64;
    say(&format!(
        "{test}: the first start: {} keys, the phone's own restart at {:?}; {answered:?}; off at {} ({}); {written} \
         bytes written on the C: drive",
        f.keys, f.restart_at, f.off_at, f.off_reason
    ));
    let (keys, restart_at, off, off_at, bytes) = recorded;
    assert_eq!(
        (f.keys, f.restart_at, answered, f.off_at, f.off_reason.as_str(), written),
        (
            keys,
            Some(restart_at),
            vec![("power off: 68 00", off, "01 24 00 68 00 00")],
            off_at,
            FIRST_START_OFF,
            bytes
        ),
        "{test}: the first start as recorded"
    );
    assert_eq!(f.sha256, s.die.image.sha256, "{test}: the first start's die is the die");
}

/// The 6600's build, made as the 7610's is: laid on its board's four dies, then booted for its factory state, its first
/// boot and its first start, into the die it pins.
#[test]
#[ignore = "a firmware trial: the 6600's build from NGFXE_FIRMWARES"]
fn the_6600s_build_is_laid_and_booted_into_the_die_it_pins() {
    let test = "wd2_factory::the_6600s_build_is_laid_and_booted_into_the_die_it_pins";
    let pins = pins_of(BUILD_6600);
    let second = pins.variant_package.as_ref().expect("its variant's own package");
    let Some(installer) = installer_or_skip(test, &pins.package, SHELF_6600, MEMBER_6600) else {
        return;
    };
    let Some(variant) = installer_or_skip(test, second, SHELF_6600, VARIANT_MEMBER_6600) else {
        return;
    };
    let dies = match ngfxe_testkit::corpus::cache_root() {
        Ok(root) => root.join("dies"),
        Err(CacheError::Usage(why)) => panic!("{test}: {why}"),
        Err(e) => {
            skip(test, &format!("no die cache ({e})"));
            return;
        }
    };
    let r = ngfxe_emu_factory::recipe(BUILD_6600, &NoLibrary).expect("its recipe, by name");
    assert_eq!((r.procedure, r.ucp.as_str()), (dct4_wd2::PROCEDURE, ""));
    let host = CacheHost {
        firmwares: [
            (r.installer.clone(), installer),
            (r.variant_installer.clone().expect("the second installer"), variant),
        ]
        .into(),
        dies,
    };
    // the lay alone, held to both digests: the variant's extension ROM in the second die, the core's over the first two
    // chip selects
    let files = Files::read(&r, &host).expect("its files");
    let laid = dct4_wd2::lay(&r, &host, &files).expect("the die laid");
    assert_eq!(laid.len(), 0x0200_0000, "{test}: the boot slot, four dies of 8 MiB");
    let digests: Vec<(u32, u32, bool)> = digests_over(&laid, &r)
        .into_iter()
        .map(|(_, first, last, _, matches)| (first, last, matches))
        .collect();
    assert_eq!(
        digests,
        [(0x5170_0000, 0x5183_8FFF, true), (0x5000_9000, 0x515F_EFFF, true)],
        "{test}"
    );
    assert_eq!(sha256_hex(&laid).to_string(), LAID_6600, "{test}: the lay recorded");
    // the die: made once and kept in the die cache, its key checked at each use
    let started = std::time::Instant::now();
    let ready = ensure(&r, &host, &Options::default()).expect("the die made");
    say(&format!(
        "{test}: the die {:?} in {:.1?}",
        ready.status,
        started.elapsed()
    ));
    let s = &ready.stamp;
    let (_, b) = ngfxe_catalogue::CATALOGUE.build(BUILD_6600).expect("the build");
    let key = pins.mcu.expect("its key");
    assert_eq!(
        (s.mcu.image.size, s.mcu.image.sha256.as_str()),
        (key.size, key.sha256),
        "{test}: the core's plaintext is the image its pins key"
    );
    assert!(s.is_bringup(), "{test}: a bring-up die");
    assert_eq!(s.key.dsp.as_deref(), Some("lle"), "{test}: the DSP's own code ran");
    let c = s.stage_c.as_ref().expect("its factory state");
    say(&format!(
        "{test}: the factory state: off at {}; its die {}",
        c.off_at, c.sha256
    ));
    assert_eq!(
        (c.answered, c.answers.len(), c.off_at, c.sha256.as_str()),
        (true, FACTORY_STATE.len(), FACTORY_STATE_6600.0, FACTORY_STATE_6600.1),
        "{test}: the factory state's steps answered by the phone, the phone off, its die the one recorded"
    );
    let f = s.first_boot.as_ref().expect("its first boot");
    let answered: Vec<u64> = f.answers.iter().map(|a| a.at).collect();
    say(&format!(
        "{test}: the first boot: the reason asked at {}, {} bytes written on the C: drive; answers at {answered:?}; off \
         at {}",
        f.reason_at, f.written, f.off_at
    ));
    assert_eq!(
        (f.reason_at, f.written, answered.as_slice(), f.off_at),
        (
            FIRST_BOOT_6600.0,
            FIRST_BOOT_6600.1,
            FIRST_BOOT_6600.2.as_slice(),
            FIRST_BOOT_6600.3
        ),
        "{test}: the first boot as recorded"
    );
    // the C: drive, in the die it shares with the extension ROM: written by the phone, where the lay left it erased
    let die = host.read(&die_path(&r.build)).expect("the die in the cache");
    assert_eq!(sha256_hex(&die).to_string(), s.die.image.sha256);
    assert!(laid[C_DRIVE_6600].iter().all(|x| *x == 0xFF));
    assert_eq!(
        f.sha256, FIRST_BOOT_DIE_6600,
        "{test}: the first boot's die as recorded"
    );
    first_start(test, &ready.stamp, &die[C_DRIVE_6600], FIRST_START_6600);
    assert_eq!(
        Some(s.die.image.sha256.as_str()),
        b.reference_die(),
        "{test}: the die the build pins"
    );
    say(&format!(
        "{test}: PASS: die {} ({} to its pin when made)",
        s.die.image.sha256, s.die.golden
    ));
}

/// The phone started again from the die, as a session runs it: its C: drive mounted on flash, so the
/// kernel side asks no start-up reason at EStart's point (it asks only after a failed mount), the reason never "not
/// found", its first question the start's later read, which finds the phone's own 100; the drive kept, no block of its
/// die erased (no format, no restore of factory settings); the start-up note gone from the screen, which shows the idle
/// screen and no question, by its digest.
fn next_boot(test: &str, die: Vec<u8>) {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    // no cell on the air, as the factory's runs
    o.net.cell.on = false;
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    let inputs = SessionInputs {
        image: Some(Ok(die)),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).unwrap_or_else(|e| panic!("{test}: the session: {:?}", e.lines));
    let stop = s.run(GuestDuration::Steps(NEXT_TICKS));
    let mut events = Vec::new();
    s.drain_events(&mut events);
    let asked: Vec<(u64, &str)> = events
        .iter()
        .filter_map(|e| match e {
            Event::Osmo(o)
                if o.line.text.contains(dct4_wd2::REASON_READ) || o.line.text.contains(dct4_wd2::REASON_NOT_FOUND) =>
            {
                Some((o.step, o.line.text.as_str()))
            }
            _ => None,
        })
        .collect();
    let frames = s.frames();
    let shown = frames.first().map(|f| sha256_hex(f.rgb).to_string());
    // the C: drive's die, the slot's third: its blocks erased in the run
    let erased = match s.assembled().machine.nodes().first() {
        Some(ngfxe_assembly::any::AnyNode::Wd2(n)) => n.fab().devs().nor.get(2).map(|d| d.nor.n_erase),
        _ => None,
    };
    say(&format!(
        "{test}: the next boot: {} steps, {stop:?}; the start-up reason's lines (step, text) {asked:?}; the C: drive's \
         die's erases {erased:?}; the screen {shown:?}",
        s.steps()
    ));
    assert!(matches!(stop, RunStop::Budget), "{test}: the next boot runs its budget");
    steady(&s).unwrap_or_else(|e| panic!("{test}: {e:?}"));
    assert!(
        asked
            .iter()
            .all(|(at, t)| *at > NEXT_ESTART && !t.contains(dct4_wd2::REASON_NOT_FOUND)),
        "{test}: C: mounted on flash: no question of the start-up reason at EStart's point, none \"not found\": {asked:?}"
    );
    assert_eq!(
        (asked.first().map(|(at, _)| *at), asked.len()),
        (Some(NEXT_REASONS.0), NEXT_REASONS.1),
        "{test}: the start's later reads, as recorded"
    );
    assert_eq!(
        erased,
        Some(0),
        "{test}: C: kept: no block of its die erased, no format and no restore of factory settings"
    );
    assert_ne!(shown.as_deref(), Some(START_UP_NOTE), "{test}: the start-up note gone");
    assert_eq!(
        shown.as_deref(),
        Some(NEXT_SCREEN),
        "{test}: the next boot's screen as recorded"
    );
}

#[test]
#[ignore = "a firmware trial: the 7610's first build from NGFXE_FIRMWARES"]
fn the_7610s_first_installer_offers_euro_a_as_the_reference_variant() {
    let test = "wd2_factory::the_7610s_first_installer_offers_euro_a_as_the_reference_variant";
    let Some(installer) = installer_or_skip(test, &pins_of(BUILD).package, SHELF, MEMBER) else {
        return;
    };
    let offered = ngfxe_emu_factory::personal::variants("package.exe", &installer);
    let o = offered
        .iter()
        .find(|o| o.build == BUILD)
        .unwrap_or_else(|| panic!("{test}: no table of {BUILD}: {offered:?}"));
    let reference = o
        .reference
        .and_then(|i| o.entries.get(i))
        .unwrap_or_else(|| panic!("{test}: no reference entry"));
    assert_eq!(
        (
            reference.ppm.as_deref(),
            reference.mcu.as_deref(),
            reference.content.as_deref(),
            reference.complete
        ),
        (Some("RH51PE404214.02"), Some("RH51_52PE404214.C1"), None, true),
        "{test}"
    );
    assert!(reference.codes().any(|c| c == "0511523"), "{test}: its reference code");
    let v = ngfxe_emu_factory::Variant::of_entry(reference).expect("its variant, the whole pack");
    let (p, b) = ngfxe_catalogue::CATALOGUE.build(BUILD).expect("the first build");
    let r = ngfxe_emu_factory::for_variant(p, b, &v, ngfxe_desc::PmSource::ProductFile, &NoLibrary);
    assert_eq!(
        r.map(|r| r.build),
        Some(String::from(BUILD)),
        "{test}: the reference variant's recipe is the build's own"
    );
    // the measured unit's variant, chosen from the same installer: a die of its own beside the reference one
    let unit = o
        .entries
        .iter()
        .find(|e| e.ppm.as_deref() == Some(ngfxe_tests::wd2::UNIT_VARIANT))
        .unwrap_or_else(|| panic!("{test}: no entry of the unit's variant"));
    assert!(
        unit.complete && unit.codes().any(|c| c == "0514486"),
        "{test}: {unit:?}"
    );
    let v = ngfxe_emu_factory::Variant::of_entry(unit).expect("its variant, the whole pack");
    let r = ngfxe_emu_factory::for_variant(p, b, &v, ngfxe_desc::PmSource::ProductFile, &NoLibrary).expect("a recipe");
    assert_eq!(
        (r.build.as_str(), r.ppm.as_str()),
        ("rh51-v4.0421.4-0514486", ngfxe_tests::wd2::UNIT_VARIANT),
        "{test}: named by its code"
    );
    say(&format!(
        "{test}: PASS: {} entries; the reference under {:?}",
        o.entries.len(),
        reference.codes().collect::<Vec<_>>()
    ));
}
