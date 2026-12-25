// SPDX-License-Identifier: MPL-2.0

//! The six Symbian formats on synthetic images from the testkit's independent builder (`synth::symbian`): an EKA2 and
//! an EKA1 core ROM, a ROFS with its version files, a ROFx whose core holds some of its files, each probed by exactly
//! its own format, opened, listed (names, sizes, the bytes of every file that lies in the image), and summarised; the
//! `sw.txt` text; a file outside the image keeps its name and length, its reads fail and the outcome names the gap.

use ngfxe_bytes::Memory;
use ngfxe_fmt_symbian::format::ImageKind;
use ngfxe_fmt_symbian::rom::Kernel;
use ngfxe_fmt_symbian::{formats, summarise};
use ngfxe_fw_core::Outcome;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::{EntryKind, EntrySource};
use ngfxe_fw_core::format::{Candidate, Container};
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::symbian::{ext_rom_eka1, rofs, rom, tree_data_start, version_text};

/// The formats that claim `b`, and the container the first one opens.
fn open(b: &[u8]) -> (Vec<Candidate>, Box<dyn Container>) {
    let d = DefaultCtx::default();
    let probe = fw::head_only(b, None);
    let fs = formats();
    let cands: Vec<Candidate> = fs.iter().flat_map(|f| fw::probe(f.as_ref(), &probe)).collect();
    assert_eq!(cands.len(), 1, "exactly one format claims it: {cands:?}");
    let f = fs.iter().find(|f| f.id() == cands[0].format).unwrap();
    let c = f.open(&Memory::source(b.to_vec()), &cands[0], &d.ctx()).unwrap();
    (cands, c)
}

/// `(path, bytes)` of every file entry; `None` where the bytes cannot be read.
fn files(c: &dyn Container) -> Vec<(String, u64, Option<Vec<u8>>)> {
    let d = DefaultCtx::default();
    let mut out = Vec::new();
    for (i, e) in c.entries().iter().enumerate() {
        if e.kind != EntryKind::File {
            continue;
        }
        let (EntrySource::Bytes(s), _) = c.open_entry(i, &d.ctx()).unwrap() else {
            panic!("bytes")
        };
        let mut v = vec![0u8; s.len() as usize];
        let bytes = s.read_exact_at(0, &mut v).ok().map(|()| v);
        out.push((e.name.display().to_owned(), e.len.unwrap(), bytes));
    }
    out
}

#[test]
fn core_roms_of_both_kernels_list_their_trees() {
    let mut r = Rng::seeded(1);
    let (k, e, a) = (r.bytes(700), r.bytes(90), r.bytes(33));
    for (eka2, id, kernel) in [
        (true, "symbian.rom.eka2", Kernel::Eka2),
        (false, "symbian.rom.eka1", Kernel::Eka1),
    ] {
        let img = rom(
            eka2,
            0x8000_0000,
            &[("sys/bin/ekern.exe", &k), ("sys/bin/efile.exe", &e), ("a.txt", &a)],
        );
        let (cands, c) = open(&img);
        assert_eq!(cands[0].format.as_str(), id);
        let dirs: Vec<String> = c
            .entries()
            .iter()
            .filter(|e| e.kind == EntryKind::Dir)
            .map(|e| e.name.display().to_owned())
            .collect();
        assert_eq!(dirs, ["sys", "sys/bin"]);
        let got = files(c.as_ref());
        assert_eq!(got.len(), 3);
        for (path, want) in [("sys/bin/ekern.exe", &k), ("sys/bin/efile.exe", &e), ("a.txt", &a)] {
            let f = got
                .iter()
                .find(|f| f.0 == path)
                .unwrap_or_else(|| panic!("{path} in {got:?}"));
            assert_eq!((f.1, f.2.as_ref()), (want.len() as u64, Some(want)));
        }
        assert_eq!(c.outcome(), Outcome::Supported);
        let s = summarise(&img).unwrap();
        assert_eq!((s.kind, s.files, s.dirs, s.readable), (ImageKind::Rom(kernel), 3, 2, 3));
    }
}

#[test]
fn a_rofs_lists_its_files_and_its_summary_reads_the_version_files() {
    let mut r = Rng::seeded(2);
    let sw = version_text(&["V 30.0.011", "29-06-09", "RM-000", "(C) N"]);
    let model = version_text(&["Synthetic 1"]);
    let app = r.bytes(1_000);
    let img = rofs(
        0,
        &[
            ("resource/versions/sw.txt", &sw),
            ("resource/versions/model.txt", &model),
            ("sys/bin/app.exe", &app),
            ("private/10000000/x.dat", &r.bytes(10)),
        ],
        &[],
    );
    let (cands, c) = open(&img);
    assert_eq!(cands[0].format.as_str(), "symbian.rofs");
    let got = files(c.as_ref());
    assert_eq!(got.len(), 4);
    assert_eq!(
        got.iter().find(|f| f.0 == "sys/bin/app.exe").unwrap().2.as_ref(),
        Some(&app)
    );
    let s = summarise(&img).unwrap();
    assert_eq!(
        (s.kind, s.files, s.readable, s.stop),
        (ImageKind::Rofs(false), 4, 4, None)
    );
    assert_eq!(
        s.versions,
        [
            ("sw.txt".to_owned(), "V 30.0.011\n29-06-09\nRM-000\n(C) N".to_owned()),
            ("model.txt".to_owned(), "Synthetic 1".to_owned())
        ]
    );
}

#[test]
fn a_rofx_counts_from_its_core_and_its_core_files_are_named_but_unreadable() {
    let mut r = Rng::seeded(3);
    let mine = r.bytes(64);
    let img = rofs(
        0x0120_0000,
        &[
            ("System/Data/mine.ini", &mine),
            ("System/Data/core.ini", &r.bytes(20)),
            ("System/Libs/c.dll", &r.bytes(30)),
        ],
        &["System/Data/core.ini", "System/Libs/c.dll"],
    );
    let (cands, c) = open(&img);
    assert_eq!(cands[0].format.as_str(), "symbian.rofx");
    let got = files(c.as_ref());
    assert_eq!(got.len(), 3);
    assert_eq!(
        got.iter().find(|f| f.0 == "System/Data/mine.ini").unwrap().2.as_ref(),
        Some(&mine)
    );
    let core = got.iter().find(|f| f.0 == "System/Data/core.ini").unwrap();
    assert_eq!((core.1, core.2.is_none()), (20, true), "named, sized, unreadable");
    let Outcome::Partial { missing } = c.outcome() else {
        panic!("partial")
    };
    assert!(missing[0].what.contains("2 files"), "{missing:?}");
    let s = summarise(&img).unwrap();
    assert_eq!((s.kind, s.files, s.readable), (ImageKind::Rofs(true), 3, 1));
}

// ---- a ROM placed in pieces by a layout rule ------------------------------------------------------------------------

/// The base of the placed ROM's tests.
const PLACED_BASE: u32 = 0x5000_0000;
/// Where its second piece's virtual space starts (as an offset from the base) and where it lies in the node.
const SPLIT: u64 = 0x1_0000;
const SECOND_AT: u64 = 0x4_0000;
/// Where the extension ROM lies in its node.
const EXT_IN_NODE: u64 = 0x2_0000;
const EXT_BASE: u32 = 0x5800_0000;

/// The rule of these tests: an EKA1 core at [`PLACED_BASE`] is split at [`SPLIT`], its second piece at [`SECOND_AT`];
/// a node long enough holds an extension ROM at [`EXT_IN_NODE`] (its length read from its header, which the rule may
/// not see: a fixed 4 KiB here).
fn split_rule(head: &[u8], len: u64) -> Option<ngfxe_fmt_symbian::RomLayout> {
    use ngfxe_fmt_symbian::{Piece, RomLayout};
    let h = ngfxe_fmt_symbian::rom::RomHeader::parse(head)?;
    if h.base != PLACED_BASE {
        return None;
    }
    if len == EXT_IN_NODE + 0x1000 {
        return Some(RomLayout {
            rom: vec![Piece {
                virt: PLACED_BASE,
                at: 0,
                len: EXT_IN_NODE,
            }],
            extension: vec![Piece {
                virt: EXT_BASE,
                at: EXT_IN_NODE,
                len: 0x1000,
            }],
        });
    }
    Some(RomLayout {
        rom: vec![
            Piece {
                virt: PLACED_BASE,
                at: 0,
                len: SPLIT,
            },
            Piece {
                virt: PLACED_BASE + SPLIT as u32,
                at: SECOND_AT,
                len: len - SECOND_AT,
            },
        ],
        extension: Vec::new(),
    })
}

/// Every candidate the layout formats give `b`, best first, and the container the first one opens.
fn open_placed(b: &[u8]) -> (Vec<Candidate>, Box<dyn Container>) {
    let d = DefaultCtx::default();
    let probe = fw::head_only(b, None);
    let fs = ngfxe_fmt_symbian::formats_with(split_rule);
    let mut cands: Vec<Candidate> = fs.iter().flat_map(|f| fw::probe(f.as_ref(), &probe)).collect();
    cands.sort_by_key(|c| std::cmp::Reverse(c.confidence));
    let f = fs.iter().find(|f| f.id() == cands[0].format).unwrap();
    let c = f.open(&Memory::source(b.to_vec()), &cands[0], &d.ctx()).unwrap();
    (cands, c)
}

#[test]
fn a_placed_rom_is_walked_through_its_pieces() {
    let mut r = Rng::seeded(4);
    let (k, tail) = (r.bytes(300), r.bytes(0x3000));
    // a ROM whose `across` file runs over the split and whose `beyond` file lies past it: the builder lays the root's
    // files first (k.exe), then a/'s in their order
    let paths = ["a/across.bin", "a/beyond.bin", "k.exe"];
    let across_at = (tree_data_start(0x200, &paths) + k.len()).next_multiple_of(4);
    let across = r.bytes(SPLIT as usize - across_at + 0x100);
    let img = rom(
        false,
        PLACED_BASE,
        &[(paths[0], &across), (paths[1], &tail), (paths[2], &k)],
    );
    assert!(img.len() as u64 > SPLIT + 0x1000);
    // the node: the first piece at 0, FF between, the second piece at SECOND_AT
    let mut node = vec![0xFF; SECOND_AT as usize + img.len() - SPLIT as usize];
    node[..SPLIT as usize].copy_from_slice(&img[..SPLIT as usize]);
    node[SECOND_AT as usize..].copy_from_slice(&img[SPLIT as usize..]);
    // read as one run, the tree's files past the split read the FF between the pieces
    let (_, plain) = open(&node);
    let got = files(plain.as_ref());
    let beyond = got.iter().find(|f| f.0 == "a/beyond.bin").unwrap();
    assert_ne!(beyond.2.as_ref(), Some(&tail), "without the rule");
    // placed by the rule, every file reads its own bytes
    let (cands, c) = open_placed(&node);
    assert_eq!(cands[0].format.as_str(), "symbian.rom.eka1");
    let got = files(c.as_ref());
    for (path, want) in [("a/across.bin", &across), ("a/beyond.bin", &tail), ("k.exe", &k)] {
        let f = got
            .iter()
            .find(|f| f.0 == path)
            .unwrap_or_else(|| panic!("{path} in {got:?}"));
        assert_eq!(f.2.as_ref(), Some(want), "{path}");
    }
    assert_eq!(c.outcome(), Outcome::Supported);
}

#[test]
fn an_extension_rom_inside_a_flash_space_is_claimed_there() {
    let mut r = Rng::seeded(5);
    let mine = r.bytes(48);
    let core = rom(false, PLACED_BASE, &[("sys/k.exe", &r.bytes(64))]);
    let ext = ext_rom_eka1(
        EXT_BASE,
        63_230_000_000_000_000,
        0x1234,
        &[
            ("System/Versions/lang.txt", &[b'2', 0, b'6', 0]),
            ("System/Apps/A/A.r01", &mine),
            ("System/Apps/A/A.r157", &mine),
        ],
    );
    assert_eq!(ext.len(), 0x1000);
    let mut node = vec![0xFF; EXT_IN_NODE as usize + ext.len()];
    node[..core.len()].copy_from_slice(&core);
    node[EXT_IN_NODE as usize..].copy_from_slice(&ext);
    let (cands, c) = open_placed(&node);
    assert_eq!(
        cands
            .iter()
            .map(|c| (c.format.as_str(), c.confidence, c.at))
            .collect::<Vec<_>>(),
        [("symbian.ext-rom.eka1", 90, EXT_IN_NODE), ("symbian.rom.eka1", 80, 0)],
        "the extension above the core it extends"
    );
    let got = files(c.as_ref());
    assert_eq!(
        got.iter().find(|f| f.0 == "System/Apps/A/A.r01").unwrap().2.as_ref(),
        Some(&mine)
    );
    // its summary, as a variant's extension ROM is read alone: the variant's id and the resources' languages
    let s = summarise(&ext).unwrap();
    assert_eq!(s.kind, ImageKind::ExtRom(Kernel::Eka1));
    assert_eq!(s.versions, [("lang.txt".to_owned(), "26".to_owned())]);
    assert_eq!(s.languages, [1, 157]);
    // a resource the tree names in the core, below the extension (the 6600's English), is one of its languages too
    let name: Vec<u8> = "A.r01".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let at = ext.windows(name.len()).position(|w| w == name).unwrap() - 6;
    let mut in_core = ext.clone();
    in_core[at..at + 4].copy_from_slice(&PLACED_BASE.to_le_bytes());
    let t = summarise(&in_core).unwrap();
    assert_eq!(
        (t.readable, t.files),
        (s.readable - 1, s.files),
        "its bytes are not in the extension"
    );
    assert_eq!(t.languages, [1, 157]);
    for (name, lang) in [
        ("A.r01", Some(1)),
        ("Z/b.R157", Some(157)),
        ("A.rsc", None),
        ("A.r1", None),
        ("A.r123456", None),
        ("r01", None),
    ] {
        assert_eq!(ngfxe_fmt_symbian::resource_language(name), lang, "{name}");
    }
}
