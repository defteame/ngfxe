// SPDX-License-Identifier: MPL-2.0

//! What the CLI's integration tests share: the program run in process over buffers ([`run`], [`ngfxe`]:
//! `ngfxe_cli::main_with`), a path as text ([`s`]), and for the pre-built images' tests a synthetic image in a cache
//! with this ngfxe's factory stamp ([`synthetic_die`], [`stamp`], [`cache_with`]). Scratch folders are the test kit's
//! `TempDir`.

#![allow(dead_code, reason = "each test file uses its own part of the harness")]

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ngfxe_emu_factory::stamp::{
    DieStamp, Final, HostStamp, Key, Laid, McuStamp, Producer, SCHEMA, StageA, StageC, Stamp, fingerprint,
};
use ngfxe_emu_factory::{FACTORY_REV, MACHINE_BEHAVIOUR};
use ngfxe_host::console::Console;
/// One of the program's streams, kept (the test kit's).
pub(crate) use ngfxe_testkit::console::Buf;
use ngfxe_testkit::synth::mcu;

/// The build the synthetic die stands in for: a recipe's (the factory knows it), so `publish` takes it.
pub(crate) const BUILD: &str = "rh20-0408";

/// `ngfxe ARGS…`, in process: exit code, stdout, stderr as written.
pub(crate) fn run(args: &[&str]) -> (u8, Buf, Buf) {
    let mut v: Vec<OsString> = vec![OsString::from("ngfxe")];
    v.extend(args.iter().map(OsString::from));
    let (o, e) = (Buf::default(), Buf::default());
    let code = {
        let mut con = Console::with(Box::new(o.clone()), Box::new(e.clone()));
        ngfxe_cli::main_with(v, &mut con)
    };
    (code, o, e)
}

/// `ngfxe ARGS…`: exit code, stdout, stderr as text.
pub(crate) fn ngfxe(args: &[&str]) -> (u8, String, String) {
    let (code, o, e) = run(args);
    (code, o.text(), e.text())
}

/// A path as an argument.
pub(crate) fn s(p: &Path) -> String {
    p.display().to_string()
}

/// A synthetic MCU image in the shape the machine reads (the test kit's `synth::mcu::stamp`: the header's end pointer,
/// the entry branch, the identity block) over its filler; long erased runs, as a die has.
pub(crate) fn synthetic_die(version: &str) -> Vec<u8> {
    let mut img = mcu::patterned(0x2_0000);
    img[0x8000..].fill(0xFF);
    mcu::stamp(&mut img, &[&format!("V {version}\n23-09-26\nRH-20\n(test)")]);
    img
}

/// This ngfxe's factory stamp of `die` for [`BUILD`] (the facts a stamp holds; the steps made up).
pub(crate) fn stamp(die: &[u8]) -> Vec<u8> {
    let recipe = ngfxe_emu_factory::find(BUILD).expect("a recipe");
    let f = fingerprint(die);
    let key = Key {
        recipe: recipe.key_fields(),
        inputs: [("installer".to_owned(), fingerprint(b"an installer"))].into(),
        factory: FACTORY_REV,
        machine: MACHINE_BEHAVIOUR,
        board: None,
        dsp: None,
    };
    Stamp {
        schema: SCHEMA.to_owned(),
        build: BUILD.to_owned(),
        title: recipe.title.to_owned(),
        recipe_digest: key.digest(),
        key,
        producer: Producer::this(),
        mcu: McuStamp {
            how: "corpus".to_owned(),
            image: fingerprint(b"an image"),
        },
        laid: Laid {
            ucp: fingerprint(b"u"),
            ppm: fingerprint(b"p"),
            pmm: Some(fingerprint(b"m")),
            pmm_base: Some("0x01A00000".to_owned()),
            nai: None,
        },
        lay: None,
        stage_a: Some(StageA {
            send_at: 1,
            before_extract_ms: 5000,
            before_extract_from: "default".to_owned(),
            laid_sha256: f.sha256.clone(),
            step_0x45: 2,
            result: 1,
            answer: String::new(),
            steps: 3,
            sha256: f.sha256.clone(),
            files: 0,
            bytes: 0,
            folders: 0,
        }),
        final_lay: Some(Final {
            sha256: f.sha256.clone(),
        }),
        stage_c: Some(StageC {
            answered: true,
            answers: Vec::new(),
            off_at: 4,
            off_reason: "off".to_owned(),
            sha256: f.sha256.clone(),
        }),
        first_boot: None,
        first_start: None,
        bringup: None,
        die: DieStamp {
            image: f,
            golden: "differs".to_owned(),
            media: Vec::new(),
        },
        variant: None,
        host: HostStamp {
            built: "2026-09-25T12:00:00Z".to_owned(),
            millis: 1,
        },
    }
    .to_json()
    .into_bytes()
}

/// A die cache under `dir` holding `die` as [`BUILD`]'s, with its stamp.
pub(crate) fn cache_with(dir: &Path, die: &[u8]) -> PathBuf {
    let dies = dir.join("dies");
    let rev = dies.join(BUILD).join(format!("r{FACTORY_REV}"));
    std::fs::create_dir_all(&rev).expect("the cache");
    std::fs::write(rev.join("final.nor"), die).expect("the die");
    std::fs::write(rev.join("stamp.json"), stamp(die)).expect("the stamp");
    dies
}
