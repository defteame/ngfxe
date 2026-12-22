// SPDX-License-Identifier: MPL-2.0

//! The A/B's tests: the boot points, the legs and plants parsed, pass A's inputs, step order, the planted
//! differences named.

use super::compare::natural;
use super::passes::s;
use super::*;

/// Each side runs with its own built-in sounds: the `sounds/` beside a side's binary goes
/// beside the binary the pass runs, whole; a side with none leaves nothing there — not the other side's.
#[test]
fn each_side_runs_with_its_own_sounds_beside_it() {
    let d = std::env::temp_dir().join(format!("ngfxe-ab-sounds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let (a, b, bin) = (
        d.join("base"),
        d.join("head"),
        d.join("scratch").join("bin").join("ngfxe"),
    );
    for side in [&a, &b] {
        std::fs::create_dir_all(side).unwrap();
        std::fs::write(side.join("ngfxe"), b"a program").unwrap();
    }
    std::fs::create_dir_all(a.join(passes::SOUNDS).join("radio")).unwrap();
    std::fs::write(a.join(passes::SOUNDS).join(passes::SOUNDS_MANIFESTS[0]), b"{}").unwrap();
    std::fs::write(a.join(passes::SOUNDS).join("radio").join("a.ogg"), b"OggS").unwrap();
    std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let beside = bin.parent().unwrap().join(passes::SOUNDS);
    assert!(
        passes::sounds_beside(&a.join("ngfxe"), &bin).unwrap(),
        "A's sounds placed"
    );
    assert_eq!(
        std::fs::read(beside.join("radio").join("a.ogg")).unwrap(),
        b"OggS",
        "whole, its folders too"
    );
    assert!(!passes::sounds_beside(&b.join("ngfxe"), &bin).unwrap(), "B has none");
    assert!(!beside.exists(), "B does not hear A's sounds");
    let _ = std::fs::remove_dir_all(&d);
}

/// The next pass's binary takes the place of one still held: a program that runs, which the system maps as it does one a
/// scanner reads after its end, refuses to be written over.
#[test]
fn a_pass_places_its_program_where_the_last_one_s_is_still_held() {
    const HELD: &str = "NGFXE_AB_TEST_HELD";
    if std::env::var_os(HELD).is_some() {
        // the program held: this test's own binary, until the test ends it
        loop {
            std::thread::park();
        }
    }
    let d = ngfxe_testkit::scratch::TempDir::new("ab-held").unwrap();
    let (next, bin) = (d.path().join("next"), d.path().join("ngfxe.exe"));
    std::fs::write(&next, b"the next program").unwrap();
    passes::program_at(&std::env::current_exe().unwrap(), &bin).unwrap();
    let mut held = Command::new(&bin)
        .args([
            "--exact",
            "ab::tests::a_pass_places_its_program_where_the_last_one_s_is_still_held",
        ])
        .env(HELD, "1")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let placed: Vec<_> = (0..2)
        .map(|_| {
            passes::program_at(&next, &bin)
                .map_err(|e| e.to_string())
                .map(|()| std::fs::read(&bin).unwrap())
        })
        .collect();
    let still = held.try_wait().unwrap();
    held.kill().unwrap();
    held.wait().unwrap();
    assert!(still.is_none(), "the program before was still held");
    for p in placed {
        assert_eq!(p.unwrap(), b"the next program");
    }
}

#[test]
fn the_boot_points_are_sixteen_evenly_spaced() {
    let p = boot_points(BOOT_STEPS);
    assert_eq!(p.len(), 16, "one run takes them all");
    assert_eq!((p[0], p[15]), (25_000_000, 400_000_000));
}

#[test]
fn legs_and_plants_parse() {
    assert_eq!(Leg::parse("dsp"), Some(Leg::Dsp));
    assert_eq!(Leg::parse("nope"), None);
    assert_eq!(
        Plant::parse("snap:boot/b1:s-25000000.snap:upp.ctsi:6").unwrap(),
        Plant::Snap {
            rel: PathBuf::from("boot/b1"),
            file: PathBuf::from("s-25000000.snap"),
            section: s("upp.ctsi"),
            offset: 6,
        }
    );
    assert_eq!(
        Plant::parse("swap:dsp/b1:dsp.out:10").unwrap(),
        Plant::Swap {
            rel: PathBuf::from("dsp/b1"),
            file: PathBuf::from("dsp.out"),
            line: 10,
        }
    );
    assert!(Plant::parse("swap:dsp/b1:dsp.out:0").is_err());
    assert!(Plant::parse("flip:x").is_err());
}

/// Pass A's inputs (the base's pass, made before): each of them moves the text; B, the job quota and the gate's own
/// variables do not; nothing is made under the scratch root.
#[test]
fn pass_a_inputs_name_what_decides_the_tree() {
    let dir = std::env::temp_dir().join(format!("ngfxe-parity-inputs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b, die) = (dir.join("a.exe"), dir.join("b.exe"), dir.join("b1.nor"));
    std::fs::write(&a, b"A one").unwrap();
    std::fs::write(&b, b"B one").unwrap();
    std::fs::write(&die, b"die one").unwrap();
    let o = Opts {
        a: a.clone(),
        b: b.clone(),
        a_label: s("A"),
        b_label: s("B"),
        repo: dir.clone(),
        legs: vec![Leg::Boot, Leg::Dr4t],
        builds: vec![die.display().to_string()],
        jobs: 1,
        retries: 2,
        long_scenarios: false,
        device_content: None,
        scenario_mode: ScenarioMode::Tier,
        plants: Vec::new(),
        moves: Vec::new(),
        bisect: false,
        env: Vec::new(),
        b_args: Vec::new(),
        boot_steps: BOOT_STEPS,
        dr4t_steps: DR4T_STEPS,
    };
    let scratch = dir.join("scratch");
    let t = pass_a_inputs(&o, &scratch).unwrap();
    assert!(t.contains(&format!("a {}", file_sha256(&a).unwrap())), "{t}");
    assert!(
        t.contains(&format!("run-root {}", scratch.join("run").display())),
        "{t}"
    );
    assert!(
        t.contains(&format!("{} {}", die.display(), file_sha256(&die).unwrap())),
        "{t}"
    );
    assert!(!scratch.exists(), "nothing is made");
    // what is no input
    std::fs::write(&b, b"B two").unwrap();
    let o2 = Opts {
        jobs: 8,
        retries: 0,
        bisect: true,
        b_args: vec![s("--keys")],
        moves: vec![Move::parse(true, "boot/*/s-*.snap").unwrap()],
        ..o.clone()
    };
    assert_eq!(
        pass_a_inputs(&o2, &scratch).unwrap(),
        t,
        "B, the jobs, the moves and B's arguments"
    );
    // each input moves it
    let moved = |x: &Opts, at: &Path| pass_a_inputs(x, at).unwrap() != t;
    assert!(moved(&o, &dir.join("elsewhere")), "the run root");
    assert!(
        moved(
            &Opts {
                boot_steps: 1_000,
                ..o.clone()
            },
            &scratch
        ),
        "a length"
    );
    assert!(
        moved(
            &Opts {
                legs: vec![Leg::Boot],
                ..o.clone()
            },
            &scratch
        ),
        "the legs"
    );
    assert!(
        moved(
            &Opts {
                env: vec![(s("K"), s("V"))],
                ..o.clone()
            },
            &scratch
        ),
        "a variable"
    );
    std::fs::write(&die, b"die two").unwrap();
    assert!(moved(&o, &scratch), "the die's bytes");
    std::fs::write(&die, b"die one").unwrap();
    std::fs::write(&a, b"A two").unwrap();
    assert!(moved(&o, &scratch), "A's binary");
    for v in [
        "NGFXE_CACHE",
        "NGFXE_SINGLESTEP",
        "TEMP",
        "LOCALAPPDATA",
        "RUST_BACKTRACE",
    ] {
        assert!(decides_a_run(v), "{v}");
    }
    for v in [
        "NGFXE_JOBS",
        "NGFXE_SLOT_HELD",
        "NGFXE_SLOT",
        "NGFXE_AB_CACHE_GB",
        "NGFXE_PARITY_AB",
        "NFW_LOG",
        "PATH",
    ] {
        assert!(!decides_a_run(v), "{v}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn step_order_is_numeric() {
    let mut v = [
        PathBuf::from("s-100000000.snap"),
        PathBuf::from("s-25000000.snap"),
        PathBuf::from("boot.out"),
        PathBuf::from("s.snap"),
    ];
    v.sort_by_key(|p| natural(p));
    assert_eq!(v[1], PathBuf::from("s-25000000.snap"));
    assert_eq!(v[2], PathBuf::from("s-100000000.snap"));
}

/// The negative controls through the unit comparison: the same files on both sides compare equal; a byte planted
/// in a snapshot section and two swapped stdout lines are each named.
#[test]
fn planted_differences_are_named() {
    use ngfxe_emu_state::d4sn::{self, SnapId, SnapInfo};
    let root = std::env::temp_dir().join(format!("ngfxe-parity-ab-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let rel = PathBuf::from("boot").join("b1");
    let mut reg = 1u32.to_le_bytes().to_vec();
    reg.extend_from_slice(&8u16.to_le_bytes());
    reg.extend_from_slice(b"upp.ctsi");
    reg.extend_from_slice(&1u32.to_le_bytes());
    reg.extend_from_slice(&16u64.to_le_bytes());
    reg.extend_from_slice(&[0xAA; 16]);
    let snap = d4sn::write(
        &SnapInfo {
            id: SnapId::default(),
            tick: 2_250_000_000,
            steps: 25_000_000,
            payload_len: 0,
        },
        &reg,
    );
    for side in ["A", "B"] {
        let d = root.join(side).join(&rel);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("s-25000000.snap"), &snap).unwrap();
        std::fs::write(d.join("boot.out"), b"flash x\nOSMO a\nOSMO b\n").unwrap();
        std::fs::write(d.join("boot.exit"), b"0\n").unwrap();
    }
    let u = Unit {
        leg: Leg::Boot,
        build: s("b1"),
        name: s("boot"),
        rel: rel.clone(),
        die: PathBuf::from("die"),
        host_clock: false,
        work: Work::Boot,
    };
    let r = compare_unit(&u, (&root.join("A"), &root.join("B")), [None, None], &[], None);
    assert_eq!(r.verdict, Verdict::Same);
    assert_eq!((r.files, r.runs), (3, 1));
    Plant::parse("snap:boot/b1:s-25000000.snap:upp.ctsi:6")
        .unwrap()
        .apply(&root.join("B"))
        .unwrap();
    Plant::parse("swap:boot/b1:boot.out:2")
        .unwrap()
        .apply(&root.join("B"))
        .unwrap();
    let r = compare_unit(&u, (&root.join("A"), &root.join("B")), [None, None], &[], None);
    assert_eq!(r.verdict, Verdict::Differ);
    assert_eq!(r.diffs.len(), 2, "{:?}", r.diffs);
    assert_eq!(r.diffs[0].path, PathBuf::from("boot.out"));
    assert_eq!(r.diffs[0].what, "line 2: A «OSMO a», B «OSMO b»");
    assert!(r.diffs[1].what.starts_with("upp.ctsi+6 "), "{}", r.diffs[1].what);
    assert!(r.diffs[1].what.contains("A 0xAA, B 0xAB"), "{}", r.diffs[1].what);
    // a golden move naming the snapshot's section: that file is MOVED, the line is still a failure
    let moves = [Move::parse(true, "boot/*/s-*.snap#upp.ctsi").unwrap()];
    let r = compare_unit(&u, (&root.join("A"), &root.join("B")), [None, None], &moves, None);
    assert_eq!(r.verdict, Verdict::Differ, "the swapped line is outside every move");
    assert_eq!(
        (&r.diffs[0].moved_by[..], &r.diffs[1].moved_by[..]),
        (&[][..], &[0][..])
    );
    // naming the line's file too: the unit MOVED
    let moves = [
        Move::parse(true, "boot/*/s-*.snap#upp.ctsi").unwrap(),
        Move::parse(false, "boot/*/boot.out").unwrap(),
    ];
    let r = compare_unit(&u, (&root.join("A"), &root.join("B")), [None, None], &moves, None);
    assert_eq!(r.verdict, Verdict::Moved);
    // a section move that names another section does not cover it: the byte is outside it
    let moves = [Move::parse(true, "boot/*/s-*.snap#upp.uem").unwrap()];
    let r = compare_unit(&u, (&root.join("A"), &root.join("B")), [None, None], &moves, None);
    assert!(r.diffs[1].moved_by.is_empty());
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("differs outside `expect boot/*/s-*.snap#upp.uem` too: upp.ctsi")),
        "{:?}",
        r.notes
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// The section moves of several golden moves judged at once: a snapshot that differs in two sections, each named by
/// another move, is covered by the two together and counts for both; with one of them alone it differs outside it;
/// two moves that name the same section are both met by it.
#[test]
fn section_moves_cover_a_snapshot_together() {
    use ngfxe_emu_state::d4sn::{self, SnapId, SnapInfo};
    let root = std::env::temp_dir().join(format!("ngfxe-parity-ab-together-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let rel = PathBuf::from("boot").join("b1");
    let mut reg = 2u32.to_le_bytes().to_vec();
    for name in ["upp.ctsi", "upp.uem"] {
        reg.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
        reg.extend_from_slice(name.as_bytes());
        reg.extend_from_slice(&1u32.to_le_bytes());
        reg.extend_from_slice(&16u64.to_le_bytes());
        reg.extend_from_slice(&[0xAA; 16]);
    }
    let snap = d4sn::write(
        &SnapInfo {
            id: SnapId::default(),
            tick: 2_250_000_000,
            steps: 25_000_000,
            payload_len: 0,
        },
        &reg,
    );
    for side in ["A", "B"] {
        let d = root.join(side).join(&rel);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("s-25000000.snap"), &snap).unwrap();
        std::fs::write(d.join("boot.exit"), b"0\n").unwrap();
    }
    for p in [
        "snap:boot/b1:s-25000000.snap:upp.ctsi:6",
        "snap:boot/b1:s-25000000.snap:upp.uem:3",
    ] {
        Plant::parse(p).unwrap().apply(&root.join("B")).unwrap();
    }
    let u = Unit {
        leg: Leg::Boot,
        build: s("b1"),
        name: s("boot"),
        rel: rel.clone(),
        die: PathBuf::from("die"),
        host_clock: false,
        work: Work::Boot,
    };
    let judge = |moves: &[&str]| {
        let moves: Vec<Move> = moves.iter().map(|m| Move::parse(true, m).unwrap()).collect();
        compare_unit(&u, (&root.join("A"), &root.join("B")), [None, None], &moves, None)
    };
    // one move names one of the two sections: the other is outside it
    let r = judge(&["boot/*/s-*.snap#upp.ctsi"]);
    assert_eq!(r.verdict, Verdict::Differ);
    assert!(r.diffs[0].moved_by.is_empty());
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("differs outside `expect boot/*/s-*.snap#upp.ctsi` too: upp.uem")),
        "{:?}",
        r.notes
    );
    // two moves, one section each: MOVED, by both
    let r = judge(&["boot/*/s-*.snap#upp.ctsi", "boot/b1/*.snap#upp.uem"]);
    assert_eq!(r.verdict, Verdict::Moved, "{:?}", r.notes);
    assert_eq!(r.diffs[0].moved_by, [0, 1]);
    // a third that matches but names neither section takes no part
    let r = judge(&[
        "boot/*/s-*.snap#upp.ctsi",
        "boot/*/*.snap#upp.lcd",
        "boot/b1/*.snap#upp.uem",
    ]);
    assert_eq!(r.verdict, Verdict::Moved);
    assert_eq!(r.diffs[0].moved_by, [0, 2]);
    // two moves that name the same section, and a third the other: each takes part
    let r = judge(&[
        "boot/*/s-*.snap#upp.uem",
        "boot/*/s-*.snap#upp.uem",
        "boot/*/*.snap#upp.ctsi",
    ]);
    assert_eq!(r.diffs[0].moved_by, [0, 1, 2]);
    // a file move covers the snapshot whole, with the section moves that name a part of it
    let r = judge(&["boot/*/s-*.snap#upp.ctsi", "boot/*/s-*.snap"]);
    assert_eq!(r.verdict, Verdict::Moved);
    assert_eq!(r.diffs[0].moved_by, [0, 1]);
    // with the sections of no move: the note names every move that matched
    let r = judge(&["boot/*/s-*.snap#upp.lcd", "boot/*/*.snap#upp.ctsi"]);
    assert_eq!(r.verdict, Verdict::Differ);
    assert!(
        r.notes.iter().any(|n| n.contains(
            "differs outside `expect boot/*/s-*.snap#upp.lcd`, `expect boot/*/*.snap#upp.ctsi` too: upp.uem"
        )),
        "{:?}",
        r.notes
    );
    let _ = std::fs::remove_dir_all(&root);
}
