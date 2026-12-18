// SPDX-License-Identifier: MPL-2.0

//! A machine with a NOR and a NAND saves, loads and replays exactly, with no firmware: a hand-made TIKU die
//! ([`PROGRAM`]) on the 6230's board, its NAND beside it as the die's other file (`final.nor`, `final.nand`: a die is
//! a set of files sharing a stem). Needs `--features tiku`.
//!
//! `NGFXE_TIKU_MEDIA_KEEP=DIR` keeps the save's version-4 file as `DIR/v4.snap`, to load into a build without
//! version 4; unset, nothing is kept.

#![allow(clippy::print_stderr)]

use std::path::Path;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_emu_state::d4sn;
use ngfxe_fw_core::tiku::{ENTRY_AT, MAGIC, MAGIC_AT, MARK, MARK_AT, WINDOW_END_AT, WINDOW_START_AT};
use ngfxe_part_mem::nand::{ARRAY_BYTES, PAGE_BYTES, PAGES, SPARE_BYTES};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_tests::session::{Frontend, in_process, sections_differing};

/// The 6230's first board.
const BOARD: &str = "rh12-0660";
/// Its NOR's size.
const NOR: usize = 16 << 20;
/// The block and the page the program programs, and the halfword it writes at the page's start.
const PROGRAMMED: (usize, usize, [u8; 2]) = (3, 1, [0x5A, 0x5A]);
/// The pattern in block 0, page 0 of the NAND given beside the die.
const GIVEN: u8 = 0x42;
/// The steps the session runs: past the program's last store, into its loop.
const STEPS: u64 = 200_000;

/// The instructions at the entry (`0x200`), ARM, little-endian: the adapter at `0x02000000`; `0x5A5A` into buffer 0;
/// block 3, page 1 (one page), buffer 0; command `0x85` (program); then a loop on itself.
const PROGRAM: [u32; 15] = [
    0xE3A0_0402, // mov  r0, #0x02000000
    0xE3A0_105A, // mov  r1, #0x5A
    0xE381_1C5A, // orr  r1, r1, #0x5A00
    0xE1C0_10B0, // strh r1, [r0]            buffer 0's first halfword
    0xE280_2C14, // add  r2, r0, #0x1400     the register file
    0xE3A0_3003, // mov  r3, #3
    0xE1C2_30B2, // strh r3, [r2, #2]        the block
    0xE3A0_3001, // mov  r3, #1
    0xE383_3C01, // orr  r3, r3, #0x100
    0xE1C2_30B4, // strh r3, [r2, #4]        the page (1 << 8) and its count
    0xE3A0_3000, // mov  r3, #0
    0xE1C2_30B6, // strh r3, [r2, #6]        the buffer
    0xE3A0_3085, // mov  r3, #0x85
    0xE1C2_32B0, // strh r3, [r2, #0x20]     the command: program
    0xEAFF_FFFE, // b    .
];

/// The hand-made die: the TIKU header's marks and window, the entry `0x200` and the program there, an identity block
/// that names the 6230, every other byte erased.
fn die() -> Vec<u8> {
    let mut b = vec![0xFFu8; NOR];
    b[MAGIC_AT..MAGIC_AT + 4].copy_from_slice(&MAGIC);
    b[MARK_AT..MARK_AT + 4].copy_from_slice(&MARK);
    b[WINDOW_START_AT..WINDOW_START_AT + 4].copy_from_slice(&0x200u32.to_le_bytes());
    b[WINDOW_END_AT..WINDOW_END_AT + 4].copy_from_slice(&0x1FFCu32.to_le_bytes());
    b[ENTRY_AT..ENTRY_AT + 4].copy_from_slice(&0x200u32.to_le_bytes());
    for (k, w) in PROGRAM.iter().enumerate() {
        b[0x200 + 4 * k..0x204 + 4 * k].copy_from_slice(&w.to_le_bytes());
    }
    let block = b"V 05.50\n07-07-05\nRH12_28_-\n";
    b[0x400..0x400 + block.len()].copy_from_slice(block);
    b
}

/// The NAND given beside the die: erased, but block 0's page 0, which holds [`GIVEN`].
fn nand() -> Vec<u8> {
    let mut n = vec![0xFFu8; ARRAY_BYTES];
    n[..PAGE_BYTES].fill(GIVEN);
    n
}

/// The offset of a page in the array.
const fn page(block: usize, page: usize) -> usize {
    (block * PAGES + page) * (PAGE_BYTES + SPARE_BYTES)
}

/// A scratch folder holding `final.nor` and, with `with_nand`, `final.nand`.
fn folder(name: &str, with_nand: bool) -> TempDir {
    let d = TempDir::new(&format!("tiku-media-{name}")).expect("a scratch directory");
    std::fs::write(d.path().join("final.nor"), die()).unwrap();
    if with_nand {
        std::fs::write(d.path().join("final.nand"), nand()).unwrap();
    }
    d
}

/// The session's options: `--flash D/final.nor --board rh12-0660`, interactive (its identities taken), the DSPs held.
fn options(d: &Path) -> SessionOptions {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(d.join("final.nor").display().to_string())));
    o.board.id = Some(String::from(BOARD));
    o.machine.dsp = DspChoice::Null;
    o.run.interactive = true;
    o
}

/// The inputs as the CLI reads them: the die, and each file beside it the session names (or why not).
fn inputs(o: &SessionOptions) -> SessionInputs {
    let path = o.media.image.as_ref().unwrap().path().as_str().to_owned();
    let mut i = SessionInputs {
        image: Some(Ok(std::fs::read(&path).unwrap())),
        ..SessionInputs::default()
    };
    for (slot, at) in ngfxe_emu_session::open::media::media_beside(o, &i) {
        i.media
            .push((slot, ngfxe_hostlink::frontend::inputs::file_beside(&at, None)));
    }
    i
}

/// A session driven as a frontend drives one, and the lines it printed.
struct Driven {
    f: Frontend,
    lines: Vec<String>,
}

impl Driven {
    fn open(o: SessionOptions) -> Driven {
        let i = inputs(&o);
        Driven::of(Session::open(o, i).unwrap_or_else(|e| panic!("the session opens: {:?} {:?}", e.printed, e.lines)))
    }

    /// `s`, opened: its log begun, its opening's events taken.
    fn of(s: Session) -> Driven {
        let mut d = Driven {
            f: Frontend::new("tiku_media", s),
            lines: Vec::new(),
        };
        d.drain();
        d
    }

    /// Drains the session's events ([`Frontend::drain_with`]), keeping their lines.
    fn drain(&mut self) {
        self.f
            .drain_with(|e| self.lines.extend(e.lines().into_iter().map(|l| l.text.clone())));
    }

    fn run_to(&mut self, to: u64) {
        while self.f.s.steps() < to {
            let stop = self.f.s.run(GuestDuration::Steps(to - self.f.s.steps()));
            self.drain();
            assert!(
                matches!(stop, RunStop::Budget),
                "stopped at {}: {stop:?}",
                self.f.s.steps()
            );
        }
    }

    fn command(&mut self, c: Command) {
        self.f.s.command(c);
        self.drain();
    }

    fn save(&mut self) -> Vec<u8> {
        self.command(Command::SaveSnapshot);
        self.f.saves.last().cloned().unwrap().1
    }
}

/// `ngfxe run --flash D/final.nor --replay D/session.ngrl --steps N --snapshot-out D/replay.snap --quiet`, in process:
/// its exit and its text.
fn replay(d: &Path, steps: u64) -> (u8, String) {
    let (code, so, se) = in_process(&[
        "run",
        "--flash",
        &d.join("final.nor").display().to_string(),
        "--replay",
        &d.join("session.ngrl").display().to_string(),
        "--steps",
        &steps.to_string(),
        "--snapshot-out",
        &d.join("replay.snap").display().to_string(),
        "--quiet",
    ]);
    (code, format!("{so}{se}"))
}

/// The NAND laid from the file beside the die; a D4SN version-4 machine whose save, load and replay (`ngfxe run
/// --replay`, in process) end on the same snapshot; another NAND file beside the die, or none, refused by the medium's
/// name.
#[test]
fn a_machine_with_a_nor_and_a_nand_saves_loads_and_replays_exactly() {
    let scratch = folder("exact", true);
    let d = scratch.path();
    let mut s = Driven::open(options(d));
    assert!(
        s.lines
            .iter()
            .any(|l| l == "tiku.nand: laid from final.nand (8650752 bytes)"),
        "{:#?}",
        s.lines
    );
    // the save at half the run, the run on, the end's snapshot
    s.run_to(STEPS / 2);
    let half = s.save();
    assert_eq!(d4sn::version_of(&half), Some(d4sn::VERSION_4), "two media: version 4");
    if let Some(keep) = std::env::var_os("NGFXE_TIKU_MEDIA_KEEP") {
        std::fs::create_dir_all(&keep).unwrap();
        std::fs::write(Path::new(&keep).join("v4.snap"), &half).unwrap();
    }
    s.run_to(STEPS);
    let end = s.save();
    // load the save and run again: the same machine
    s.command(Command::LoadSnapshot(half.clone()));
    assert_eq!(s.f.s.steps(), STEPS / 2, "the load goes back to the save's step");
    s.run_to(STEPS);
    let again = s.save();
    assert!(
        again == end,
        "the loaded run differs: {}",
        sections_differing(&end, &again)
    );
    // the media a finished session leaves: the NOR as laid, the NAND as the program left it
    let replay_steps = s.f.s.steps();
    s.f.s.end();
    s.drain();
    let f = s.f.s.finish();
    let media: Vec<(MediaSlot, Vec<u8>)> = f
        .media
        .iter()
        .map(|(k, m)| {
            (
                k.clone(),
                ngfxe_emu_session::surface::read_whole(&**m).unwrap().into_owned(),
            )
        })
        .collect();
    let slots: Vec<&str> = media.iter().map(|(k, _)| k.0.as_str()).collect();
    assert_eq!(slots, ["tiku.nor", "tiku.nand"]);
    assert!(media[0].1 == die(), "the NOR as laid");
    let n = &media[1].1;
    let (b, p, half_word) = PROGRAMMED;
    assert_eq!(
        n[page(b, p)..page(b, p) + 2],
        half_word,
        "the page the program programmed"
    );
    assert!(n[page(b, p) + 2..page(b, p) + PAGE_BYTES].iter().all(|&x| x == 0xFF));
    assert!(n[..PAGE_BYTES].iter().all(|&x| x == GIVEN), "the page it was given");
    // the replay of the session's log ends on the same machine
    std::fs::write(d.join("session.ngrl"), &s.f.log).unwrap();
    let (code, text) = replay(d, replay_steps);
    assert_eq!(code, 0, "{text}");
    let got = std::fs::read(d.join("replay.snap")).unwrap();
    assert!(got == again, "the replay differs: {}", sections_differing(&again, &got));
    // another NAND beside the die: refused
    let mut other = nand();
    other[page(9, 0)] = 0x00;
    std::fs::write(d.join("final.nand"), &other).unwrap();
    let (code, text) = replay(d, replay_steps);
    assert_ne!(code, 0);
    assert!(
        text.contains("the medium tiku.nand beside the image is not the logged session's (its SHA-256 differs)"),
        "{text}"
    );
    // none beside it: refused by its name, before the log is read (a die's NAND is never laid erased unasked)
    std::fs::remove_file(d.join("final.nand")).unwrap();
    let (code, text) = replay(d, replay_steps);
    assert_ne!(code, 0);
    assert!(
        text.contains("tiku.nand: no final.nand beside final.nor; a die's other medium is never laid erased unasked"),
        "{text}"
    );
}

/// The die's NAND missing beside it refuses the open by its name, as one no frontend gave or one given under a name the
/// board does not keep; it is laid erased only where the frontend asks for that (the factory's first boot, whose NAND
/// the phone formats) or for an MCU image (`--firmware`, the NOR alone), each with its line.
#[test]
fn a_nand_missing_beside_the_die_is_refused_by_its_name() {
    let scratch = folder("erased", false);
    let d = scratch.path();
    let refusal = |i: SessionInputs| match Session::open(options(d), i) {
        Ok(_) => panic!("the session opened without its NAND"),
        Err(e) => e.lines.join(" | "),
    };
    // as the CLI reads the die: no final.nand beside final.nor
    let text = refusal(inputs(&options(d)));
    assert!(
        text.contains("tiku.nand: no final.nand beside final.nor; a die's other medium is never laid erased unasked"),
        "{text}"
    );
    // a frontend that gave none
    let image = || SessionInputs {
        image: inputs(&options(d)).image,
        ..SessionInputs::default()
    };
    let text = refusal(image());
    assert!(
        text.contains("tiku.nand: none given beside final.nor; a die's other medium is never laid erased unasked"),
        "{text}"
    );
    // the NAND given under the node's own slot, not the board's name for it
    let mut misnamed = image();
    misnamed.media.push((MediaSlot(String::from("nand")), Ok(nand())));
    let text = refusal(misnamed);
    assert!(
        text.contains("nand: this board keeps no medium of that name beside its image (its media: tiku.nand"),
        "{text}"
    );
    // asked for erased
    let mut asked = inputs(&options(d));
    asked.erased.push(MediaSlot(String::from("tiku.nand")));
    let mut s = Driven::of(Session::open(options(d), asked).expect("the session opens with its NAND erased"));
    assert!(
        s.lines.iter().any(|l| l == "tiku.nand: laid erased, as asked"),
        "{:#?}",
        s.lines
    );
    s.run_to(STEPS);
    s.f.s.end();
    s.drain();
    let f = s.f.s.finish();
    let nand = ngfxe_emu_session::surface::read_whole(&*f.media[1].1).unwrap();
    let (b, p, half_word) = PROGRAMMED;
    assert_eq!(nand[page(b, p)..page(b, p) + 2], half_word);
    assert!(
        nand[..PAGE_BYTES].iter().all(|&x| x == 0xFF),
        "erased where nothing was given"
    );
    // an MCU image
    let mut o = options(d);
    o.media.image = Some(ImageSource::Firmware(HostPath(
        d.join("final.nor").display().to_string(),
    )));
    let s = Driven::open(o);
    assert!(
        s.lines
            .iter()
            .any(|l| l == "tiku.nand: laid erased (--firmware lays the NOR alone)"),
        "{:#?}",
        s.lines
    );
}

/// A snapshot of another D4SN version is refused, both ways.
#[test]
fn a_snapshot_of_another_version_is_refused_in_words() {
    let scratch = folder("versions", true);
    let d = scratch.path();
    let mut s = Driven::open(options(d));
    s.run_to(1_000);
    let four = s.save();
    // a version-3 file into this machine (the same file, its version word 3): refused by its version
    let mut three = four.clone();
    three[4] = 3;
    s.command(Command::LoadSnapshot(three));
    assert!(
        s.lines
            .iter()
            .any(|l| l == "refusing snapshot: the snapshot is a version 3 snapshot; this machine's are version 4"),
        "{:#?}",
        s.lines
    );
    // a version-4 file into a one-medium machine (the synthetic UPP program): refused before anything is touched
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from("rm37"));
    o.machine.dsp = DspChoice::Lle;
    o.run.interactive = true;
    let i = SessionInputs {
        image: Some(Ok(ngfxe_emu_testkit::synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    let mut upp = Driven::of(Session::open(o, i).unwrap_or_else(|e| panic!("{:?}", e.lines)));
    upp.run_to(1_000);
    let mine = upp.save();
    assert_eq!(d4sn::version_of(&mine), Some(d4sn::VERSION_3), "one medium: version 3");
    upp.command(Command::LoadSnapshot(four));
    assert!(
        upp.lines
            .iter()
            .any(|l| l.starts_with("refusing snapshot: the snapshot was taken on a different machine")),
        "{:#?}",
        upp.lines
    );
    // ... and its own file with the version word 4: refused by its version
    let mut as_four = mine;
    as_four[4] = 4;
    upp.command(Command::LoadSnapshot(as_four));
    assert!(
        upp.lines
            .iter()
            .any(|l| l == "refusing snapshot: the snapshot is a version 4 snapshot; this machine's are version 3"),
        "{:#?}",
        upp.lines
    );
}

/// A memory card beside the die is one more medium, the third: laid with its line, a row of the snapshot's that another card, or
/// none, is refused by, and pinned in the replay log. With no file there nothing of it is printed, saved or logged.
#[test]
fn a_memory_card_beside_the_die_is_one_more_medium() {
    let scratch = folder("card", true);
    let d = scratch.path();
    let image = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap();
    let file = d.join("final.mmc");
    let slots = |s: &Driven| -> Vec<String> { s.f.s.media().into_iter().map(|(k, _)| k.0).collect() };
    let mut bare = Driven::open(options(d));
    assert_eq!(slots(&bare), ["tiku.nor", "tiku.nand"]);
    assert!(!bare.lines.iter().any(|l| l.contains("mmc")), "{:#?}", bare.lines);
    bare.run_to(STEPS / 2);
    let without = bare.save();
    std::fs::write(&file, image.to_file()).unwrap();
    let mut s = Driven::open(options(d));
    let line = format!("tiku.mmc: laid from final.mmc ({} bytes)", image.to_file().len());
    assert!(s.lines.contains(&line), "{:#?}", s.lines);
    assert_eq!(slots(&s), ["tiku.nor", "tiku.nand", "tiku.mmc"]);
    s.run_to(STEPS / 2);
    let half = s.save();
    assert_eq!(d4sn::version_of(&half), Some(d4sn::VERSION_4));
    assert!(
        half.len() < without.len() + 4096,
        "an unchanged card costs its registers alone"
    );
    s.run_to(STEPS);
    let end = s.save();
    s.command(Command::LoadSnapshot(half.clone()));
    s.run_to(STEPS);
    let again = s.save();
    assert!(
        again == end,
        "the loaded run differs: {}",
        sections_differing(&end, &again)
    );
    // a snapshot is its own card's: with none in, and with another
    let refused = |s: &mut Driven, snap: &[u8]| -> String {
        let before = s.lines.len();
        s.command(Command::LoadSnapshot(snap.to_vec()));
        assert_eq!(s.f.s.steps(), STEPS / 2, "nothing was loaded");
        s.lines[before..].join("\n")
    };
    s.command(Command::LoadSnapshot(half.clone()));
    let said = refused(&mut bare, &half);
    let words = "refusing snapshot: the snapshot was taken with a memory card in the phone, and none is in now";
    assert_eq!(said, words);
    let said = refused(&mut s, &without);
    let words = "refusing snapshot: the snapshot was taken with no memory card in the phone, and one is in now";
    assert_eq!(said, words);
    let mut other = image.clone();
    other.write(0, &[1; 512]);
    std::fs::write(&file, other.to_file()).unwrap();
    let mut t = Driven::open(options(d));
    t.run_to(STEPS / 2);
    let said = refused(&mut t, &half);
    assert!(said.contains("tiku.mmc"), "another card: {said}");
    // the log pins it
    std::fs::write(&file, image.to_file()).unwrap();
    std::fs::write(d.join("session.ngrl"), &s.f.log).unwrap();
    s.run_to(STEPS);
    std::fs::write(d.join("session.ngrl"), &s.f.log).unwrap();
    std::fs::remove_file(&file).unwrap();
    let (code, text) = replay(d, STEPS);
    assert_ne!(code, 0);
    assert!(
        text.contains("the logged session had the medium tiku.mmc beside its image and this one has none"),
        "{text}"
    );
    // bytes that are no card: no card in, and said; the file is left
    std::fs::write(&file, b"a photo").unwrap();
    let u = Driven::open(options(d));
    assert_eq!(slots(&u), ["tiku.nor", "tiku.nand"]);
    assert!(
        u.lines
            .iter()
            .any(|l| l.starts_with("tiku.mmc: final.mmc: ") && l.ends_with("; no card in")),
        "{:#?}",
        u.lines
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"a photo");
}

/// `ngfxe run --nor-out D/out.nor`, in process, with a card beside the die: the die, its NAND and the card beside `out.nor`,
/// the card as its file (the same file, the program never wrote to it), and no other.
#[test]
fn a_run_leaves_a_card_beside_the_die_it_writes_as_the_card_s_file() {
    let scratch = folder("card-out", true);
    let d = scratch.path();
    let card = ngfxe_card::Image::blank(ngfxe_card::SECTORS_32_MB).unwrap().to_file();
    std::fs::write(d.join("final.mmc"), &card).unwrap();
    let out = d.join("out.nor").display().to_string();
    let die = d.join("final.nor").display().to_string();
    let steps = STEPS.to_string();
    let args = [
        "run",
        "--flash",
        &die,
        "--board",
        BOARD,
        "--steps",
        &steps,
        "--nor-out",
        &out,
        "--quiet",
    ];
    let (code, so, se) = in_process(&args);
    assert_eq!(code, 0, "{so}{se}");
    let mut names: Vec<String> = std::fs::read_dir(d)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let kept = ["final.mmc", "final.nand", "final.nor", "out.mmc", "out.nand", "out.nor"];
    assert_eq!(names, kept, "{so}{se}");
    assert!(std::fs::read(d.join("out.mmc")).unwrap() == card, "the card's file");
}
