// SPDX-License-Identifier: MPL-2.0

//! `ngfxe-fuzz-seeds DIR [TARGET...]`: writes every harness's seeds (or the named ones') to `DIR/<target>/seed-NN`,
//! the corpora libFuzzer starts from (`cargo xtask fuzz`, `tools/xtask/docker/fuzz.sh`). The seeds are synthetic; the
//! directory must lie outside the git tree's tracked paths (the corpora are never committed).

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(dir) = args.next().map(PathBuf::from) else {
        eprintln!("usage: ngfxe-fuzz-seeds DIR [TARGET...]");
        return ExitCode::from(2);
    };
    let only: Vec<String> = args.collect();
    let mut written = 0usize;
    for t in ngfxe_fuzz::TARGETS {
        if !only.is_empty() && !only.iter().any(|o| o == t.name) {
            continue;
        }
        let d = dir.join(t.name);
        if let Err(e) = std::fs::create_dir_all(&d) {
            eprintln!("ngfxe-fuzz-seeds: cannot create {}: {e}", d.display());
            return ExitCode::from(1);
        }
        for (i, s) in (t.seeds)().iter().enumerate() {
            let f = d.join(format!("seed-{i:02}"));
            if let Err(e) = std::fs::write(&f, s) {
                eprintln!("ngfxe-fuzz-seeds: cannot write {}: {e}", f.display());
                return ExitCode::from(1);
            }
            written += 1;
        }
    }
    println!("ngfxe-fuzz-seeds: {written} seeds in {}", dir.display());
    ExitCode::SUCCESS
}
