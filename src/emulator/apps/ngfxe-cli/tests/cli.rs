// SPDX-License-Identifier: MPL-2.0

//! `ngfxe` without firmware, over files the test makes: the board list, the usage refusals and their exit codes, a
//! snapshot's header and two snapshots compared, two DR4T and two LST1 traces compared, `identify` and `run` refusing
//! what does not read. The program runs in process over buffers (`ngfxe_cli::main_with`); the firmware tests are in
//! `tests/tests/` (`replay_trial.rs` and the boot tests beside it).

use ngfxe_cli::exit;
use ngfxe_emu_instruments::trace::{Dr4tWriter, Header, TraceRec};
use ngfxe_emu_session::snapshot::d4sn::{self, SnapId, SnapInfo};
use ngfxe_host::console::line_bytes;

mod support;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::synth::die::{PPM_AREAS, WINDOW_BASE, enciphered_main, ppm_of};
use ngfxe_testkit::synth::phoenix::{container, records_from_image, typical_mcu_tokens};
use ngfxe_testkit::synth::ppm::{FmanEntry, WindowSpec, window};
// the streams as written: this file compares bytes
use support::run as ngfxe;

fn p(d: &std::path::Path, f: &str) -> String {
    d.join(f).display().to_string()
}

#[test]
fn the_board_list_is_the_catalogues() {
    let (code, out, _) = ngfxe(&["board", "list"]);
    assert_eq!(code, exit::OK);
    assert_eq!(out.bytes(), line_bytes(&ngfxe_catalogue::CATALOGUE.board_list(), false));
}

#[test]
fn usage_errors_and_refusals_have_the_tables_codes() {
    let (code, out, _) = ngfxe(&["--help"]);
    assert_eq!(code, exit::OK);
    assert!(out.text().contains("identify"), "{}", out.text());
    assert!(out.text().contains("Usage: ngfxe <COMMAND>"), "{}", out.text());
    assert_eq!(ngfxe(&["nosuch"]).0, exit::USAGE);
    assert_eq!(ngfxe(&["run"]).0, exit::USAGE, "an image is required");
    // a flag `ngfxe run` does not take, the phone window's (the desktop app's) among them: clap's words
    let (code, _, err) = ngfxe(&["run", "--window", "2", "img.bin"]);
    assert_eq!(code, exit::USAGE);
    assert!(
        err.text().contains("unexpected argument '--window' found"),
        "{}",
        err.text()
    );
    let (code, out, _) = ngfxe(&["run", "--help"]);
    assert_eq!(code, exit::OK);
    assert!(out.text().contains("--replay <LOG>"), "{}", out.text());
    let scratch = TempDir::new("cli-refusals").expect("a scratch directory");
    let d = scratch.path();
    let (code, _, err) = ngfxe(&["run", &p(d, "nosuch.bin"), "--steps", "1M"]);
    assert_eq!(code, exit::REJECTED, "{}", err.text());
    assert!(err.text().starts_with("ngfxe run: cannot open"), "{}", err.text());
    // --audio-out is created before the image is read, and a refusal before the WAV is opened leaves it empty
    let (code, _, err) = ngfxe(&["run", &p(d, "nosuch.bin"), "--audio-out", &p(d, "a.wav")]);
    assert_eq!(code, exit::REJECTED, "{}", err.text());
    assert!(err.text().starts_with("ngfxe run: cannot open"), "{}", err.text());
    assert_eq!(
        std::fs::metadata(d.join("a.wav")).map(|m| m.len()).ok(),
        Some(0),
        "the empty WAV"
    );
    std::fs::write(d.join("junk.ngrl"), b"not a log").expect("a file");
    let (code, _, err) = ngfxe(&["run", "img.bin", "--replay", &p(d, "junk.ngrl")]);
    assert_eq!(code, exit::REJECTED, "{}", err.text());
    std::fs::write(d.join("junk.bin"), vec![0u8; 4096]).expect("a file");
    let (code, _, err) = ngfxe(&["identify", &p(d, "junk.bin")]);
    assert_eq!(code, exit::REJECTED);
    assert!(
        err.text().starts_with("ngfxe identify: ") && err.text().contains("does not decode as a DCT-4 MCU image"),
        "{}",
        err.text()
    );
    let (code, _, _) = ngfxe(&["identify", &p(d, "nosuch.bin")]);
    assert_eq!(code, exit::REJECTED);
}

/// A TIKU image is named as one: `ngfxe identify` reads its header's marks, its identity block (a field spelled as the
/// flash files are named, here in a made-up series) and the entry word its header names, and `--json` says the
/// platform it was read as; the identity resolves no machine (no product of that name), which `--json` says.
#[test]
fn identify_names_a_tiku_image_as_tiku() {
    let scratch = TempDir::new("cli-identify-tiku").expect("a scratch directory");
    let d = scratch.path();
    let mut b = vec![0x5Au8; 0x2000];
    // the header's marks (+0x100, +0x128), its enciphered window [0x200, 0x1FFC) (+0x174, +0x178), its entry (+0x1E0)
    b[0x100..0x104].copy_from_slice(&[0x7E, 0xAD, 0x1B, 0xB6]);
    b[0x128..0x12C].copy_from_slice(b"KaeP");
    b[0x174..0x178].copy_from_slice(&0x200u32.to_le_bytes());
    b[0x178..0x17C].copy_from_slice(&0x1FFCu32.to_le_bytes());
    b[0x1E0..0x1E4].copy_from_slice(&0x200u32.to_le_bytes());
    let block = b"V 05.50\n07-07-05\nXY12_34_-\n";
    b[0x400..0x400 + block.len()].copy_from_slice(block);
    std::fs::write(d.join("mcu.bin"), &b).expect("a file");
    let (code, out, err) = ngfxe(&["identify", &p(d, "mcu.bin")]);
    assert_eq!(code, exit::OK, "{}", err.text());
    assert_eq!(
        out.text().lines().collect::<Vec<_>>(),
        [
            "firmware  XY-12  V 05.50  07-07-05  (identity block 0x00000400)",
            "entry     0x00000200   (the header's entry word at 0x000001E0: a TIKU image)"
        ]
    );
    let (code, out, _) = ngfxe(&["identify", "--json", &p(d, "mcu.bin")]);
    assert_eq!(code, exit::OK);
    let v: serde_json::Value = serde_json::from_str(out.text().trim()).expect("one JSON object");
    assert_eq!(
        (&v["platform"], &v["identity"]["product"], &v["entry"]),
        (
            &serde_json::json!("dct4-tiku"),
            &serde_json::json!("XY-12"),
            &serde_json::json!(512)
        )
    );
    assert!(
        v["machine"]["refused"].as_str().is_some_and(|w| w.contains("XY-12")),
        "{v}"
    );
}

/// `--dsp hle` on a program the stand-in has not admitted: an image nothing pairs, run on a named board, records no
/// program, so the stand-in by name (for every slot or for one) is refused before anything is built, with the usage
/// code; the DSP's own code runs it.
#[test]
fn the_stand_in_by_name_is_refused_on_a_program_it_has_not_admitted() {
    let scratch = TempDir::new("cli-not-admitted").expect("a scratch directory");
    let d = scratch.path();
    // an image with no identity: the reset branch at the DCT-4 format's place and nothing else
    let mut img = vec![0xFFu8; 744];
    img[0x100..0x104].copy_from_slice(&0xEA00_003Eu32.to_be_bytes());
    std::fs::write(d.join("syn.bin"), img).expect("an image");
    let image = p(d, "syn.bin");
    let run = |dsp: &str| {
        ngfxe(&[
            "run",
            &image,
            "--board",
            "rh20-0901",
            "--dsp",
            dsp,
            "--steps",
            "1K",
            "--quiet",
        ])
    };
    for dsp in ["hle", "upp.dsp=hle", "dsp=hle"] {
        let (code, out, err) = run(dsp);
        assert_eq!(code, exit::USAGE, "{dsp}: {}", err.text());
        assert_eq!(
            err.text().trim_end(),
            format!(
                "ngfxe run: --dsp {dsp}: this DSP program has not been admitted for the stand-in; it runs emulated"
            ),
            "{dsp}"
        );
        assert_eq!(out.text(), "", "{dsp}: nothing ran");
    }
    let (code, _, err) = run("lle");
    assert_eq!(code, exit::OK, "{}", err.text());
}

/// `--ir-tcp` on a board with no infrared, the cable asked for beside it: refused in words that say what works, before
/// any link is said to listen.
#[test]
fn a_phone_without_infrared_refuses_its_port_before_any_link_listens() {
    let scratch = TempDir::new("cli-no-infrared").expect("a scratch directory");
    let d = scratch.path();
    let mut img = vec![0xFFu8; 744];
    img[0x100..0x104].copy_from_slice(&0xEA00_003Eu32.to_be_bytes());
    std::fs::write(d.join("syn.bin"), img).expect("an image");
    let (code, out, err) = ngfxe(&[
        "run",
        &p(d, "syn.bin"),
        "--board",
        "rh37-6253",
        "--fbus-tcp",
        "127.0.0.1:0",
        "--ir-tcp",
        "127.0.0.1:0",
        "--steps",
        "1K",
    ]);
    assert_eq!(code, exit::USAGE, "{}", err.text());
    assert_eq!(
        err.text().trim_end().lines().last(),
        Some(
            "ngfxe run: --ir-tcp: this phone has no infrared (board rh37-6253). Leave out --ir-tcp; its cable works (--fbus-tcp)"
        )
    );
    assert!(!out.text().contains("listening"), "{}", out.text());
}

/// `--sounds` and a folder with no sounds in it: refused by its name before anything runs (the run it would give is not
/// the one asked for: a call's far end is silent, and every state after it another). `none` is the way to ask for that.
#[test]
fn a_sounds_folder_without_sounds_is_refused_before_anything_runs() {
    let scratch = TempDir::new("cli-no-sounds").expect("a scratch directory");
    let d = scratch.path();
    let mut img = vec![0xFFu8; 744];
    img[0x100..0x104].copy_from_slice(&0xEA00_003Eu32.to_be_bytes());
    std::fs::write(d.join("syn.bin"), img).expect("an image");
    std::fs::create_dir(d.join("empty")).expect("a folder");
    let image = p(d, "syn.bin");
    let run = |sounds: &str| {
        ngfxe(&[
            "run",
            &image,
            "--board",
            "rh20-0901",
            "--sounds",
            sounds,
            "--steps",
            "1K",
            "--quiet",
        ])
    };
    for folder in [p(d, "nosuch"), p(d, "empty")] {
        let (code, out, err) = run(&folder);
        assert_eq!(code, exit::USAGE, "{folder}: {}", err.text());
        assert_eq!(
            err.text().trim_end(),
            format!(
                "ngfxe run: --sounds {folder}: no sounds.yaml in that folder. Name the folder of the built-in sounds, \
                 or run without them: --sounds none"
            )
        );
        assert_eq!(out.text(), "", "{folder}: nothing ran");
    }
    let (code, _, err) = run("none");
    assert_eq!(code, exit::OK, "{}", err.text());
}

/// `ngfxe factory` and a build without a product file, without firmware: the image is named `<build>-bare` wherever a
/// build is taken, `--no-product-file` asks for it and needs only the installer, a file that is no installer is refused
/// as such, and the images published are the reference ones.
#[test]
fn the_factory_names_a_build_without_a_product_file() {
    let scratch = TempDir::new("cli-factory-bare").expect("a scratch directory");
    let d = scratch.path();
    let (dies, empty, out_dir) = (p(d, "dies"), p(d, "empty"), p(d, "out"));
    std::fs::create_dir_all(d.join("empty")).expect("an empty root");
    let bare = format!("{}-bare", support::BUILD);
    let title = ngfxe_emu_factory::find(&bare).expect("the recipe").title;
    assert!(title.ends_with("(no product file)"), "{title}");
    // named like a build: listed as not built; with no name, a die the cache does not hold is not listed
    let (code, out, _) = ngfxe(&["factory", "list", "--dies", &dies, &bare]);
    assert_eq!(code, exit::OK);
    assert!(
        out.text().contains(&format!("{bare} -- not built ({title})")),
        "{}",
        out.text()
    );
    let (code, out, _) = ngfxe(&["factory", "list", "--dies", &dies]);
    assert_eq!(code, exit::OK);
    assert!(
        out.text().contains(support::BUILD) && !out.text().contains(&bare),
        "{}",
        out.text()
    );
    // --no-product-file: the installer is all it asks for (here absent: a skip that names it, and no product file)
    let roots = ["--firmwares", &empty, "--corpus", &empty, "--dies", &dies];
    for name in [support::BUILD, bare.as_str()] {
        let mut args = vec!["factory", "build", "--no-product-file"];
        args.extend(roots);
        args.push(name);
        let (code, out, err) = ngfxe(&args);
        assert_eq!(code, exit::SKIPPED, "{} {}", out.text(), err.text());
        assert!(
            out.text().contains(&format!("SKIP   {bare} installer absent")),
            "{}",
            out.text()
        );
    }
    // the reference recipe asks for its product file too, as it did (the installer is asked first)
    let mut args = vec!["factory", "build"];
    args.extend(roots);
    args.push(support::BUILD);
    let (code, out, _) = ngfxe(&args);
    assert_eq!(code, exit::SKIPPED);
    assert!(
        out.text()
            .contains(&format!("SKIP   {:<10} installer absent", support::BUILD)),
        "{}",
        out.text()
    );
    let (code, _, err) = ngfxe(&["factory", "build", "--no-product-file", "nosuch"]);
    assert_eq!(code, exit::USAGE);
    assert!(err.text().contains("unknown build(s) nosuch"), "{}", err.text());
    // a person's own files: what is no installer is said so; --pm goes with --installer
    std::fs::write(d.join("setup.exe"), b"MZ not an installer").expect("a file");
    let (code, _, err) = ngfxe(&["factory", "build", "--dies", &dies, "--installer", &p(d, "setup.exe")]);
    assert_eq!(code, exit::USAGE);
    assert!(
        err.text()
            .contains("not a data package installer of a firmware this ngfxe builds"),
        "{}",
        err.text()
    );
    let (code, _, err) = ngfxe(&["factory", "build", "--installer", &p(d, "nosuch.exe"), "--dies", &dies]);
    assert_eq!(code, exit::REJECTED, "{}", err.text());
    assert_eq!(ngfxe(&["factory", "build", "--pm", &p(d, "x.pm")]).0, exit::USAGE);
    assert_eq!(
        ngfxe(&["factory", "build", "--installer", &p(d, "setup.exe"), support::BUILD]).0,
        exit::USAGE,
        "a person's files name no build"
    );
    // the images published are the builds' reference dies
    let (code, _, err) = ngfxe(&[
        "factory",
        "publish",
        "--no-build",
        "--dies",
        &dies,
        "--out",
        &out_dir,
        &bare,
    ]);
    assert_eq!(code, exit::USAGE);
    assert!(
        err.text().contains("a die laid without a product file"),
        "{}",
        err.text()
    );
}

/// `ngfxe factory` and a variant, without firmware: a cached variant's image is listed with its build's, named by its
/// variant and *untested variant*; a variant's image id is a BUILD, refused in words without its package;
/// `--variant` and `--language` go one at a time; `variants` of a file that is no installer says so.
#[test]
fn the_factory_names_a_variant() {
    let scratch = TempDir::new("cli-factory-variant").expect("a scratch directory");
    let d = scratch.path();
    let (dies, empty) = (p(d, "dies"), p(d, "empty"));
    std::fs::create_dir_all(d.join("empty")).expect("an empty root");
    // a variant's die in the cache: its stamp names the variant
    let id = format!("{}-0510960", support::BUILD);
    let die = support::synthetic_die("04.08");
    let mut stamp: serde_json::Value = serde_json::from_slice(&support::stamp(&die)).expect("a stamp");
    stamp["build"] = serde_json::json!(id);
    stamp["title"] = serde_json::json!("a variant of the build · Euro E");
    stamp["variant"] = serde_json::json!({"code": "0510960", "group": "Euro E", "letter": "E",
        "languages": ["ENGL", "UKRA"], "ppm": {"size": 1, "sha256": "00"}, "content": {"size": 1, "sha256": "00"}});
    for (rel, bytes) in [
        (
            ngfxe_emu_factory::stamp_path(&id),
            serde_json::to_vec_pretty(&stamp).expect("json"),
        ),
        (ngfxe_emu_factory::die_path(&id), die.clone()),
    ] {
        let path = ngfxe_host::files::under(&d.join("dies"), &rel);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
        std::fs::write(path, bytes).expect("written");
    }
    for names in [&[][..], &[support::BUILD][..], &[id.as_str()][..]] {
        let mut args = vec!["factory", "list", "--dies", &dies];
        args.extend(names);
        let (code, out, _) = ngfxe(&args);
        assert_eq!(code, exit::OK, "{names:?}");
        assert!(
            out.text().contains(&id) && out.text().contains("Euro E -- untested variant"),
            "{names:?}: {}",
            out.text()
        );
    }
    let (code, out, _) = ngfxe(&["factory", "list", "--json", "--dies", &dies, &id]);
    assert_eq!(code, exit::OK);
    let doc: serde_json::Value = serde_json::from_str(out.text().trim()).expect("one document");
    assert_eq!(doc["builds"][0]["variant"], "Euro E", "{doc}");
    assert_eq!(doc["builds"][0]["trial"], ngfxe_emu_factory::NOT_TRIALLED);
    // a variant's die id is a BUILD: without its package, refused in words
    let roots = ["--firmwares", &empty, "--corpus", &empty, "--dies", &dies];
    let mut args = vec!["factory", "build"];
    args.extend(roots);
    args.push(&id);
    let (code, _, err) = ngfxe(&args);
    assert_eq!(code, exit::USAGE, "{}", err.text());
    assert!(err.text().contains(support::BUILD), "{}", err.text());
    let mut args = vec!["factory", "build", "--variant", "Euro E", "--language", "uk"];
    args.extend(roots);
    assert_eq!(ngfxe(&args).0, exit::USAGE, "one way to name it");
    // variants: a file that is no installer
    std::fs::write(d.join("setup.exe"), b"MZ not an installer").expect("a file");
    let (code, out, _) = ngfxe(&["factory", "variants", "--installer", &p(d, "setup.exe")]);
    assert_eq!(code, exit::REJECTED);
    assert!(out.text().contains("no table of variants"), "{}", out.text());
}

/// A package's files themselves, in a folder and of a version no build registers: the variants they make are named by
/// the files, whole where a content goes with the pack; without the main image, no variant is.
#[test]
fn the_factory_reads_a_package_s_files_in_a_folder() {
    let scratch = TempDir::new("cli-factory-folder").expect("a scratch directory");
    let files = scratch.path().join("RH-19");
    std::fs::create_dir_all(files.join("packs")).expect("a folder");
    let write = |name: &str, bytes: &[u8]| std::fs::write(files.join(name), bytes).expect("a file");
    let pack = |plain: &[u8]| {
        let records = records_from_image(WINDOW_BASE, plain, 0x4000, &[]);
        container(0xA2, &typical_mcu_tokens(&PPM_AREAS), &records)
    };
    let content = window(&WindowSpec::ucp(&[FmanEntry::file("/", "a.txt", 1, b"xb1")]));
    write("rh19__09.980", &enciphered_main("9.98", "RH-19", 0x1D2C));
    write("packs/rh19__09.98b", &pack(&ppm_of("9.98", "RH-19", "b")));
    write("packs/rh19__09.98d", &pack(&ppm_of("9.98", "RH-19", "d")));
    write("packs/rh19__09.98.ucp_xb1", &pack(&content));
    write("notes.txt", b"no file of a package");
    let folder = p(scratch.path(), "RH-19");
    let (code, out, err) = ngfxe(&["factory", "variants", "--json", "--installer", &folder]);
    assert_eq!(code, exit::OK, "{} {}", out.text(), err.text());
    let doc: serde_json::Value = serde_json::from_str(out.text().trim()).expect("one document");
    assert_eq!(doc["builds"][0]["build"], "rh19-v0998", "{doc}");
    let entries = doc["builds"][0]["entries"].as_array().expect("its variants");
    let told: Vec<_> = entries
        .iter()
        .map(|e| (&e["die"], &e["complete"], &e["trial"]))
        .collect();
    let untested = serde_json::json!(ngfxe_emu_factory::NOT_TESTED);
    assert_eq!(
        told,
        [
            (&"rh19-v0998-pack-b".into(), &true.into(), &untested),
            (&"rh19-v0998-pack-d".into(), &false.into(), &untested),
        ],
        "{doc}"
    );
    std::fs::remove_file(files.join("rh19__09.980")).expect("removed");
    let (code, _, err) = ngfxe(&[
        "factory",
        "build",
        "--installer",
        &folder,
        "--dies",
        &p(scratch.path(), "dies"),
    ]);
    assert_eq!(code, exit::USAGE, "{}", err.text());
}

/// A registry buffer (`ngfxe_emu_state::registry`'s framing): the count, then each section's name, version, length
/// and bytes.
fn payload(sections: &[(&str, u32, &[u8])]) -> Vec<u8> {
    let mut b = (sections.len() as u32).to_le_bytes().to_vec();
    for (name, version, bytes) in sections {
        b.extend_from_slice(&(name.len() as u16).to_le_bytes());
        b.extend_from_slice(name.as_bytes());
        b.extend_from_slice(&version.to_le_bytes());
        b.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        b.extend_from_slice(bytes);
    }
    b
}

fn snap(steps: u64, payload: &[u8]) -> Vec<u8> {
    let info = SnapInfo {
        id: SnapId {
            machine_config: 1,
            firmware: 2,
            options: 3,
            die: 4,
        },
        tick: steps,
        steps,
        payload_len: payload.len() as u64,
    };
    d4sn::write(&info, payload)
}

#[test]
fn snapshots_are_read_and_compared() {
    let scratch = TempDir::new("cli-snapshots").expect("a scratch directory");
    let d = scratch.path();
    let one = payload(&[("ctx", 2, &[1, 2, 3, 4]), ("cpu", 1, &[9; 8])]);
    let two = payload(&[("ctx", 2, &[1, 2, 7, 4]), ("cpu", 1, &[9; 8])]);
    std::fs::write(d.join("a.snap"), snap(1000, &one)).expect("a file");
    std::fs::write(d.join("b.snap"), snap(1000, &one)).expect("a file");
    std::fs::write(d.join("c.snap"), snap(2000, &two)).expect("a file");
    let (code, out, err) = ngfxe(&["snapshot", "info", &p(d, "a.snap")]);
    assert_eq!(code, exit::OK, "{}", err.text());
    assert!(out.text().contains("2 section(s)"), "{}", out.text());
    assert!(out.text().contains("steps 1000  tick 1000"), "{}", out.text());
    let (code, out, _) = ngfxe(&["snapshot", "info", "--json", &p(d, "a.snap")]);
    assert_eq!(code, exit::OK);
    let v: serde_json::Value = serde_json::from_str(out.text().trim()).expect("one JSON object");
    assert_eq!(v["steps"], 1000);
    assert_eq!(v["ids"]["die"], "0000000000000004");
    let (code, out, _) = ngfxe(&["snapshot", "diff", &p(d, "a.snap"), &p(d, "b.snap")]);
    assert_eq!(code, exit::OK, "{}", out.text());
    assert!(out.text().contains("the snapshots are the same"));
    let (code, out, _) = ngfxe(&["snapshot", "diff", &p(d, "a.snap"), &p(d, "c.snap")]);
    assert_eq!(code, exit::FAILURE);
    assert!(out.text().contains("header steps: A 1000"), "{}", out.text());
    assert!(out.text().contains("ctx+2: no row"), "{}", out.text());
    assert!(out.text().contains("1 section(s) differ"), "{}", out.text());
    let (code, out, _) = ngfxe(&["snapshot", "sections", &p(d, "a.snap")]);
    assert_eq!(code, exit::OK);
    assert!(
        out.text().contains("cpu") && out.text().contains("8 byte(s)"),
        "{}",
        out.text()
    );
    std::fs::write(d.join("x.snap"), b"not a snapshot").expect("a file");
    assert_eq!(ngfxe(&["snapshot", "sections", &p(d, "x.snap")]).0, exit::REJECTED);
}

fn dr4t(values: &[u32]) -> Vec<u8> {
    let mut w = Dr4tWriter::new(&Header::new(7, 9));
    for (k, v) in values.iter().enumerate() {
        w.record(&TraceRec {
            ts: k as u64,
            pc: 0x0100_0000,
            addr: 0x0601_0112,
            value: *v,
            size: 2,
            is_write: true,
            tag: 0,
            flags: 0,
            aux: 0,
            lr: 0,
            ..TraceRec::default()
        });
    }
    w.take_bytes()
}

/// An LST1 trace with no regions: `S` records at `pcs`.
fn lst1(pcs: &[u32]) -> Vec<u8> {
    let mut t = Vec::from(*b"LST1");
    t.extend_from_slice(&0u32.to_le_bytes());
    for pc in pcs {
        t.push(b'S');
        t.extend_from_slice(&pc.to_le_bytes());
        t.extend_from_slice(&0u32.to_le_bytes());
    }
    t
}

#[test]
fn traces_are_compared() {
    let scratch = TempDir::new("cli-traces").expect("a scratch directory");
    let d = scratch.path();
    std::fs::write(d.join("a.dr4t"), dr4t(&[1, 2, 3])).expect("a file");
    std::fs::write(d.join("b.dr4t"), dr4t(&[1, 5, 3])).expect("a file");
    std::fs::write(d.join("a.lst1"), lst1(&[0x100, 0x104])).expect("a file");
    std::fs::write(d.join("b.lst1"), lst1(&[0x100, 0x108])).expect("a file");
    let (code, out, _) = ngfxe(&["trace", "diff", &p(d, "a.dr4t"), &p(d, "a.dr4t")]);
    assert_eq!(code, exit::OK, "{}", out.text());
    let (code, out, _) = ngfxe(&["trace", "diff", &p(d, "a.dr4t"), &p(d, "b.dr4t")]);
    assert_eq!(code, exit::FAILURE);
    assert!(out.text().contains("record 1 differs: value"), "{}", out.text());
    let (code, out, _) = ngfxe(&["trace", "diff", "--json", &p(d, "a.lst1"), &p(d, "b.lst1")]);
    assert_eq!(code, exit::FAILURE);
    let v: serde_json::Value = serde_json::from_str(out.text().trim()).expect("one JSON object");
    assert_eq!(v["first"]["index"], 1);
    assert_eq!(v["first"]["instruction"], 2);
    assert_eq!(ngfxe(&["trace", "diff", &p(d, "a.lst1"), &p(d, "a.lst1")]).0, exit::OK);
    std::fs::write(d.join("x.bin"), b"neither").expect("a file");
    assert_eq!(
        ngfxe(&["trace", "diff", &p(d, "x.bin"), &p(d, "a.lst1")]).0,
        exit::REJECTED
    );
    // a trace that does not start from a state record is not a replay's
    assert_eq!(ngfxe(&["trace", "replay", &p(d, "a.lst1")]).0, exit::REJECTED);
}
