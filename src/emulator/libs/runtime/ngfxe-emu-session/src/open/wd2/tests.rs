// SPDX-License-Identifier: MPL-2.0

//! The WD2 opener on a synthetic core and its variant (`ngfxe-testkit`'s `synth::wd2`: a core whose ROM runs into die
//! 1 and names itself in its `sw.txt` there, a variant whose extension ROM lies in die 1): each form read by its ROM, a
//! die laid on each registered board and read back at the dies' bases, the refusals in words.

use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build as set};
use ngfxe_testkit::synth::launcher::installer_b;
use ngfxe_testkit::synth::wd2::{self as syn, DIE1_AT, DIE1_FILE, EXT_VIRT, SW_TXT, WINDOW_END};

use super::*;

/// The lines the synthetic core's `sw.txt` holds: a type designator no build registers.
const SW: [&str; 4] = ["V 1.0001.1", "01-02-09", "XW-01", "(c)NMP"];

/// A synthetic core named by [`SW`], and a variant of it in two languages.
fn pair(seed: u64) -> (syn::Core, syn::Variant) {
    let mut r = Rng::seeded(Rng::seed_from_env(seed));
    let c = syn::core_named(r.u64(), &SW);
    let v = syn::variant(&c, r.u64(), "26", &[1, 2]);
    (c, v)
}

fn file(b: &[u8]) -> FlashFile {
    FlashFile::parse(b.to_vec(), &Limits::default()).unwrap()
}

/// Keep the three-select and four-select layouts under test regardless of catalogue order.
fn boards() -> Vec<&'static Board> {
    let boards = family_boards();
    for count in [3, 4] {
        assert!(
            boards.iter().any(|b| banks(b).unwrap().len() == count),
            "{count} chip selects"
        );
    }
    boards
}

#[test]
fn a_core_is_named_by_its_sw_txt_in_die_1() {
    let (c, v) = pair(0x7D10);
    let r = read("core.c1", &c.file, None, None).unwrap();
    assert_eq!(r.form, Form::Core { variant: None });
    let id = r.ident.clone().unwrap();
    assert_eq!(
        (id.product.as_str(), id.version.as_str(), id.date.as_str()),
        ("XW-01", "1.0001.1", "01-02-09")
    );
    let sw = r.drive.file(SW_TXT).unwrap();
    assert_eq!(id.va, sw.address + 2, "its V, after the byte-order mark");
    assert!(sw.flash.iter().all(|f| f.start >= u64::from(DIE1_AT)), "in die 1");
    assert_eq!(
        (
            r.drive.map.rows.len(),
            r.drive.core.files.len(),
            r.drive.extension.is_none()
        ),
        (8, 4, true)
    );
    assert_eq!(r.window, 0xA000..WINDOW_END);
    // with its variant: the extension's tree over the core's, the identity the core's
    let r = read("core.c1", &c.file, Some(("v.26", &v.file)), None).unwrap();
    assert_eq!(
        r.form,
        Form::Core {
            variant: Some(String::from("v.26"))
        }
    );
    assert_eq!(r.drive.extension.as_ref().map(|x| x.base), Some(EXT_VIRT));
    assert_eq!(r.drive.files().len(), 4 + 6);
    assert_eq!(r.ident.map(|i| i.product), Ok(String::from("XW-01")));
    // a variant's file given as the variant must be one
    let e = read("core.c1", &c.file, Some(("v.26", &c.rom)), None).unwrap_err();
    assert_eq!((e.stage, e.exit), (OpenStage::Ppm, ExitKind::Refused));
}

#[test]
fn a_die_is_its_board_s_boot_slot_read_at_the_dies_bases() {
    for board in boards() {
        check_die(board);
    }
}

fn check_die(board: &'static Board) {
    let (c, v) = pair(0x7D11);
    let dies = banks(board).unwrap();
    let laid = lay_pair(&file(&c.file), Some(&file(&v.file))).unwrap();
    let die = slot(&*laid.flash, &dies).unwrap();
    assert_eq!(die.len() as u64, slot_len(&dies));
    assert!(reads_as(&die));
    let r = read("die.nor", &die, None, None).unwrap();
    assert_eq!(r.form, Form::Die { board: board.id });
    assert_eq!(r.ident.as_ref().map(|i| i.product.as_str()), Ok("XW-01"));
    assert_eq!((r.drive.files().len(), r.window.clone()), (10, 0xA000..WINDOW_END));
    // the die read at the dies' bases is the flash laid
    let (mut a, mut b) = (vec![0u8; 0x100], vec![0u8; 0x100]);
    r.flash.read_exact_at(u64::from(DIE1_AT), &mut a).unwrap();
    laid.flash.read_exact_at(u64::from(DIE1_AT), &mut b).unwrap();
    assert_eq!(a, b);
    assert_eq!(&a[..DIE1_FILE.1.len()], DIE1_FILE.1);
    // between the dies the view reads erased
    r.flash.read_exact_at(u64::from(DIE1_AT) - 0x100, &mut a).unwrap();
    assert!(a.iter().all(|x| *x == 0xFF));
    // a die of another length is no board's slot; a variant given with a die is refused
    let e = read("short.nor", &die[..die.len() - 0x1000], None, None).unwrap_err();
    assert_eq!((e.stage, e.exit), (OpenStage::Die, ExitKind::Refused));
    assert!(e.lines[0].starts_with("short.nor is "), "{:?}", e.lines);
    let e = read("die.nor", &die, Some(("v.26", &v.file)), None).unwrap_err();
    assert_eq!(e.stage, OpenStage::Ppm);
}

fn test_installer(core: &str, variant: &str, c: syn::Core, v: syn::Variant) -> Vec<u8> {
    let files = vec![
        IsFile::new(core, 0, c.file, false),
        IsFile::new(variant, 0, v.file, false),
    ];
    installer_b(&set(&IsSetSpec::new(&[""], files))).bytes
}

#[test]
fn each_pinned_installer_resolves_its_version_and_slot() {
    let mut rng = Rng::seeded(Rng::seed_from_env(0x7D12));
    let mut tested = 0;
    for (build, core, variant) in pinned_pairs() {
        let (p, b) = ngfxe_catalogue::CATALOGUE.build(build).unwrap();
        let pins = b.pins.unwrap();
        let version = format!("V {}", b.mcu_version().unwrap().id_fragment());
        let lines = [version.as_str(), "01-02-09", p.designator, "(c)NMP"];
        let c = syn::core_named(rng.u64(), &lines);
        let v = syn::variant(&c, rng.u64(), variant.rsplit('.').next().unwrap(), &[1, 2]);
        let package = test_installer(core, variant, c, v);
        let n = named("package.exe", &package, None, None).unwrap();
        assert_eq!(
            n.read.form,
            Form::Installer {
                build,
                core: String::from(core),
                variant: String::from(variant)
            }
        );
        assert_eq!(n.read.drive.files().len(), 10);
        assert_eq!(n.resolution.resolved.build.map(|x| x.id), Some(build));
        assert_eq!(n.resolution.resolved.board.id, pins.board.id);
        let dies = banks(pins.board).unwrap();
        assert_eq!(n.media.media[0].bytes.len() as u64, slot_len(&dies));
        tested += 1;
    }
    assert!(tested >= 2, "each product has a pinned pair");
}

#[test]
fn an_installer_lays_the_pair_a_registered_build_pins() {
    // With an unregistered identity the names alone must identify the pair.
    for (build, core, variant) in pinned_pairs() {
        let (c, v) = pair(0x7D12);
        let package = test_installer(core, variant, c, v);
        let r = read("package.exe", &package, None, None).unwrap();
        assert_eq!(
            r.form,
            Form::Installer {
                build,
                core: String::from(core),
                variant: String::from(variant)
            }
        );
        assert_eq!(r.drive.files().len(), 10);
    }
    // a package that holds no pinned pair is no WD2 image
    let readme = vec![IsFile::new("readme.txt", 0, b"a package's text\r\n".to_vec(), true)];
    let other = installer_b(&set(&IsSetSpec::new(&[""], readme))).bytes;
    let e = read("other.exe", &other, None, None).unwrap_err();
    assert_eq!((e.stage, e.exit), (OpenStage::Image, ExitKind::Refused));
    let not = format!("other.exe is not a {PLATFORM} image");
    assert!(e.lines[0].starts_with(&not), "{:?}", e.lines);
}

#[test]
fn named_on_its_board_it_lays_the_slot_and_reads_the_die_s_table() {
    for board in boards() {
        check_named(board);
    }
}

fn check_named(board: &'static Board) {
    let (c, v) = pair(0x7D13);
    let n = named("core.c1", &c.file, Some(("v.26", &v.file)), Some(board.id)).unwrap();
    assert_eq!(n.resolution.resolved.board.id, board.id);
    assert!(n.resolution.resolved.board_given && !n.resolution.resolved.paired);
    let node = ResolvedNode::of(board, board.step_node.id).unwrap();
    let medium = ngfxe_assembly::boot_medium(&node).unwrap();
    let [m] = &n.media.media[..] else { panic!("one medium") };
    assert_eq!((m.slot, m.bytes.len() as u64), (medium, slot_len(&n.dies)));
    // the padding in die 0, the file after it in die 1
    let d = &n.read.drive;
    assert_eq!(n.dies_of(d.file("System/Data/pad.bin").unwrap()), [0]);
    assert_eq!(n.dies_of(d.file(DIE1_FILE.0).unwrap()), [1]);
    assert!(!n.soc.is_empty());
    assert!(n.soc.iter().all(|r| r.ev.is_some_and(|e| e.cite().names_source())));
    for (k, die) in n.dies.iter().enumerate() {
        let name = format!("NOR.CS{k}");
        let row = n
            .soc
            .iter()
            .find(|r| r.name == name)
            .expect("the flash bank in the board's map");
        assert_eq!(row.place, Some([die.base, die.bytes]));
    }
    // the die it laid, named again: the same files
    let again = named("die.nor", &m.bytes, None, Some(board.id)).unwrap();
    assert_eq!(again.read.form, Form::Die { board: board.id });
    assert_eq!(again.read.drive.files().len(), d.files().len());
    // with no board: the product no build registers is the catalogue's refusal
    let e = named("core.c1", &c.file, None, None).unwrap_err();
    assert_eq!(e.stage, OpenStage::Board);
    assert!(
        e.lines[0].starts_with("core.c1: ") && e.lines[0].contains("XW-01"),
        "{:?}",
        e.lines
    );
}

#[test]
fn an_image_is_told_by_its_bytes_and_identified_with_no_machine() {
    let (c, v) = pair(0x7D14);
    assert!(reads_as(&c.file) && reads_as(&v.file) && reads_as(&c.rom));
    assert!(!reads_as(&[0u8; 0x1000]) && !reads_as(&[]));
    // the core's ROM as a running phone reads it, iRomSize bytes: a dump, refused by name
    assert_eq!(Platform::of(Some(&c.rom)), THIS);
    let e = read("SYM.ROM", &c.rom, None, None).unwrap_err();
    assert_eq!((e.stage, e.exit), (OpenStage::Image, ExitKind::Refused));
    assert!(e.lines[0].contains("SYM.ROM is a ROM dump"), "{:?}", e.lines);
    assert_eq!(Platform::of(Some(&c.file)), THIS);
    assert_eq!(Platform::of(Some(&[0u8; 0x1000])), Platform::Dct4);
    let e = super::super::entry_only("core.c1", &Ok(c.file.clone()), false);
    assert_eq!((e.platform, e.exit), (THIS, ExitKind::Ok), "{:?}", e.stderr);
    assert_eq!(e.identity.as_ref().map(|i| i.product.as_str()), Some("XW-01"));
    let vector = u32::from_le_bytes([c.rom[0], c.rom[1], c.rom[2], c.rom[3]]);
    assert_eq!((e.word, e.branch_at, e.entry), (vector, 0, decode_branch(vector, 8)));
    assert!(e.entry.is_some());
    assert_eq!(e.stdout.len(), 3, "{:?}", e.stdout);
    assert!(
        e.stdout[0].starts_with("firmware  XW-01  V 1.0001.1  01-02-09  (sw.txt"),
        "{:?}",
        e.stdout
    );
    assert!(
        e.stdout[2].starts_with("rom       4 files from 0x50000000 under the boot memory map at 0x0000064C (8 rows)"),
        "{:?}",
        e.stdout
    );
    // --quiet: the entry alone
    let e = entry_only("core.c1", &Ok(c.file.clone()), true);
    assert_eq!(e.stdout.len(), 1, "{:?}", e.stdout);
}

fn die_at(base: u32, bytes: u32) -> FlashDie {
    FlashDie {
        node: "a-node",
        refdes: None,
        base,
        bytes,
    }
}

/// Three dies as a WD2 board fits them, in small: two at 0 and `0x2000` (the chip selects the core and its variant are
/// laid in), one at `0x4000` that nothing writes.
fn small_banks() -> Vec<FlashDie> {
    vec![die_at(0, 0x1000), die_at(0x2000, 0x1000), die_at(0x4000, 0x800)]
}

/// The slot is each die's span of the laid flash in base order, erased past it; read at flash addresses, it gives
/// the flash back in the banks and erased bytes between them.
#[test]
fn the_slot_is_the_dies_end_to_end_and_reads_back_at_their_addresses() {
    let flash: Vec<u8> = (0..0x2800u32).map(|i| (i.wrapping_mul(31) >> 3) as u8).collect();
    let src = ngfxe_bytes::Memory::new(flash.clone());
    let banks = small_banks();
    let s = slot(&src, &banks).unwrap();
    assert_eq!(s.len(), 0x2800);
    assert_eq!(&s[..0x1000], &flash[..0x1000]);
    assert_eq!(
        &s[0x1000..0x1800],
        &flash[0x2000..0x2800],
        "the second die, what the flash holds of it"
    );
    assert!(
        s[0x1800..].iter().all(|b| *b == ERASED),
        "past the flash, and the third die"
    );
    let view = FlashView::over(&s, &banks);
    assert_eq!(view.len(), 0x4800);
    let mut back = vec![0u8; 0x4800];
    view.read_exact_at(0, &mut back).unwrap();
    assert_eq!(&back[..0x1000], &flash[..0x1000]);
    assert!(back[0x1000..0x2000].iter().all(|b| *b == ERASED), "between the dies");
    assert_eq!(&back[0x2000..0x2800], &flash[0x2000..0x2800]);
    assert!(back[0x2800..].iter().all(|b| *b == ERASED));
    // a read across a bank's edge, and one past the end
    let mut edge = [0u8; 8];
    view.read_exact_at(0xFFC, &mut edge).unwrap();
    assert_eq!(&edge[..4], &flash[0xFFC..0x1000]);
    assert_eq!(edge[4..], [ERASED; 4]);
    assert_eq!(view.read_at(0x4800, &mut edge).unwrap(), 0);
}

#[test]
fn a_run_lays_a_core_and_its_variant_in_the_boot_slot_and_refuses_in_words() {
    for board in boards() {
        check_run(board);
    }
}

fn check_run(board: &'static Board) {
    let (c, v) = pair(0x7D15);
    let no = Signatures::default();
    let spec = Spec::firmware("core.c1", &c.file).with_ppm("v.26", &v.file);
    let res = resolve(&spec, Some(board.id)).unwrap();
    assert_eq!(res.resolved.board.id, board.id);
    let o = lay(res, &spec, no).unwrap();
    let [m] = &o.media.media[..] else { panic!("one medium") };
    let named = named("core.c1", &c.file, Some(("v.26", &v.file)), Some(board.id)).unwrap();
    assert_eq!(
        *m.bytes, *named.media.media[0].bytes,
        "the run lays the slot the opener names"
    );
    assert_eq!(o.image.code, (0, WINDOW_END), "the core as its key covers it");
    assert!(o.lines[0].starts_with("flash     core.c1 laid with v.26: the boot slot 0x00000000 + "));
    // the landmarks are the ISA boundary the ROM's tables name: the synthetic ROM has no channel driver
    assert!(
        matches!(&o.landmarks, LandmarkSource::Unavailable(why) if why == "the ISA boundary: no System/Libs/enosdriver.ldd in the ROM drive"),
        "{:?}",
        o.landmarks
    );
    let res = || resolve(&spec, Some(board.id)).unwrap();
    let refused = |r: Result<Opened, OpenError>| r.err().expect("refused");
    // --flash takes a whole die; --pmm is not read; a die takes no --ppm
    let e = refused(lay(res(), &Spec::flash("core.c1", &c.file), no));
    assert_eq!((e.stage, e.exit), (OpenStage::Die, ExitKind::Refused));
    let pmm = Spec::firmware("core.c1", &c.file).with_pmm("pm.bin", &[0u8; 4]);
    assert_eq!(refused(lay(res(), &pmm, no)).stage, OpenStage::Pmm);
    let ppm = Spec::flash("die.nor", m.bytes.as_ref()).with_ppm("v.26", &v.file);
    assert_eq!(refused(lay(res(), &ppm, no)).stage, OpenStage::Ppm);
    // the die laid, given whole
    let o = lay(res(), &Spec::flash("die.nor", m.bytes.as_ref()), no).unwrap();
    assert_eq!(*o.media.media[0].bytes, *m.bytes);
    let file = Signatures {
        file: Some(""),
        builtin: false,
    };
    let o = lay(res(), &Spec::flash("die.nor", m.bytes.as_ref()), file).unwrap();
    assert!(matches!(o.landmarks, LandmarkSource::Unavailable(_)));
    assert_eq!(
        o.lines.last(),
        Some(&format!(
            "--signatures: unused, no signature set reads a {PLATFORM} image"
        )),
        "a signature file given is said unused"
    );
}

/// A session on `die` on this board: the memory card `card` in its slot where given, and `restore` its
/// `--snapshot-in` (`start.snap`) where given.
fn session_on(
    board: &'static Board,
    die: &[u8],
    card: Option<&[u8]>,
    restore: Option<&[u8]>,
) -> Result<crate::Session, OpenError> {
    session_with(board, die, card, restore, None)
}

/// With `app` set, open as the app does, including any explicit settings.
fn session_with(
    board: &'static Board,
    die: &[u8],
    card: Option<&[u8]>,
    restore: Option<&[u8]>,
    app: Option<&[(&str, bool)]>,
) -> Result<crate::Session, OpenError> {
    use ngfxe_emu_proto::common::{HostPath, MediaSlot};
    use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    o.board.id = Some(String::from(board.id));
    o.outputs.quiet = true;
    o.run.interactive = true;
    let mut inputs = crate::SessionInputs {
        image: Some(Ok(die.to_vec())),
        ..crate::SessionInputs::default()
    };
    if let Some(c) = card {
        inputs.media.push((MediaSlot(String::from("wd2.mmc")), Ok(c.to_vec())));
    }
    if let Some(s) = restore {
        o.snapshots.restore = Some(HostPath(String::from("start.snap")));
        inputs.restore = Some(Ok(s.to_vec()));
    }
    if let Some(settings) = app {
        inputs.speed = settings.iter().map(|&(k, v)| (String::from(k), v)).collect();
        crate::Session::open_app(o, inputs)
    } else {
        crate::Session::open(o, inputs)
    }
}

#[test]
fn the_app_selects_its_speed_switches_on_the_phone_and_respects_overrides() {
    for board in boards() {
        check_app_speed(board);
    }
}

fn check_app_speed(board: &'static Board) {
    use ngfxe_emu_proto::api::{Command, Event};

    let (c, v) = pair(0x7D16);
    let parts = named("core.c1", &c.file, Some(("v.26", &v.file)), Some(board.id)).unwrap();
    let die = &parts.media.media[0].bytes;
    let mut ordinary = session_on(board, die, None, None).unwrap_or_else(|e| panic!("{:?}", e.lines));
    assert!(ordinary.speed.is_empty());
    let mut app = session_with(board, die, None, None, Some(&[])).unwrap_or_else(|e| panic!("{:?}", e.lines));
    // the node's own list, each switch on
    let node = &ordinary.assembled.machine.nodes()[0];
    let expected: Vec<_> = ngfxe_emu_core::surface::PhoneIo::app_speed_switches(node)
        .iter()
        .map(|&s| (String::from(s), true))
        .collect();
    assert!(expected.len() > 1);
    assert_eq!(app.speed, expected);
    assert_eq!(ordinary.app_speed(), app.app_speed());
    assert!(app.app_speed().into_iter().eq(expected.iter().map(|(name, _)| name)));
    let run = |session: &mut crate::Session| {
        let _ = session.run(crate::GuestDuration::Steps(1_000));
        session.command(Command::SaveSnapshot);
        let mut events = Vec::new();
        session.drain_events(&mut events);
        events
            .into_iter()
            .find_map(|e| match e {
                Event::Snapshot(t) => Some(t.bytes),
                _ => None,
            })
            .expect("a snapshot")
    };
    let saved = run(&mut ordinary);
    assert_eq!(run(&mut app), saved);
    let mut restored = session_with(board, die, None, Some(&saved), Some(&[("mcu-batch", false)]))
        .unwrap_or_else(|e| panic!("{:?}", e.lines));
    let check = |s: &crate::Session| {
        assert_eq!(s.speed.len(), expected.len());
        for (name, _) in &expected {
            assert!(s.speed.iter().any(|(k, on)| k == name && *on == (name != "mcu-batch")));
        }
    };
    check(&restored);
    restored.command(Command::LoadSnapshot(saved));
    check(&restored);
    assert_eq!(run(&mut restored), run(&mut ordinary));
}

/// The session's lines since its last drain.
fn lines_of(s: &mut crate::Session) -> Vec<String> {
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    ev.iter().flat_map(|e| e.lines()).map(|l| l.text.clone()).collect()
}

/// A snapshot taken with a memory card in its slot is that card's: a session opened with the card restores it, at its
/// open and by the command, and one with none refuses it in words. The node tells the session its card
/// (`PhoneIo::memory_card_changes`, `PhoneIo::memory_card`), as TIKU's does.
#[test]
fn a_snapshot_taken_with_a_card_in_opens_again_with_the_card_alone() {
    for board in boards() {
        check_card_snapshot(board);
    }
}

fn check_card_snapshot(board: &'static Board) {
    use ngfxe_emu_proto::api::{Command, Event};
    let (c, v) = pair(0x7D15);
    let named = named("core.c1", &c.file, Some(("v.26", &v.file)), Some(board.id)).unwrap();
    let die = named.media.media[0].bytes.to_vec();
    let card = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap();
    let mut s = session_on(board, &die, Some(&card.to_file()), None).unwrap_or_else(|e| panic!("{:?}", e.lines));
    let _ = s.run(crate::GuestDuration::Steps(1_000));
    s.command(Command::SaveSnapshot);
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    let snap = ev
        .into_iter()
        .find_map(|e| match e {
            Event::Snapshot(t) => Some(t.bytes),
            _ => None,
        })
        .expect("a snapshot");
    // the card in again: restored at the open, and by the command
    let mut again =
        session_on(board, &die, Some(&card.to_file()), Some(&snap)).unwrap_or_else(|e| panic!("{:?}", e.lines));
    assert_eq!(again.steps(), s.steps(), "restored");
    assert_eq!(s.memory_card_changes(), Some(0), "the card in its slot, unwritten");
    assert!(s.memory_card() == Some(card.clone()), "the card as it was laid");
    assert!(
        again.memory_card_changes().is_some(),
        "the card in the restored phone's slot"
    );
    assert!(
        again.memory_card() == Some(card.clone()),
        "the card as the snapshot holds it"
    );
    let _ = lines_of(&mut again);
    again.command(Command::LoadSnapshot(snap.clone()));
    let said = lines_of(&mut again);
    assert!(!said.iter().any(|l| l.starts_with("refusing snapshot")), "{said:#?}");
    // none in: refused, at the open and by the command
    let e = session_on(board, &die, None, Some(&snap)).err().expect("refused");
    assert_eq!(
        (e.exit, e.lines.first().map(String::as_str)),
        (
            ExitKind::SnapshotRefused,
            Some("refusing snapshot: start.snap was taken with a memory card in the phone, and none is in now")
        )
    );
    assert_eq!(e.taken_by, None, "no other version's: the card alone is missing");
    let mut bare = session_on(board, &die, None, None).unwrap_or_else(|e| panic!("{:?}", e.lines));
    let _ = lines_of(&mut bare);
    bare.command(Command::LoadSnapshot(snap));
    let said = lines_of(&mut bare);
    assert!(
        said.iter()
            .any(|l| l
                == "refusing snapshot: the snapshot was taken with a memory card in the phone, and none is in now"),
        "{said:#?}"
    );
    assert_eq!(bare.load_taken_by(), None, "nor by the command");
}
