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
use ngfxe_testkit::synth::symbian::{rofs, rom, version_text};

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
