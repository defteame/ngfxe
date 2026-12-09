// SPDX-License-Identifier: MPL-2.0

//! Writes the studio's synthesised fixtures (`tests/support/mod.rs`, built in code) for a hand run of the page's
//! end-to-end drivers (`src/firmware-tools/apps/ngfxe-fw-studio-ui/test/`): the die at the path given, the installer
//! beside it as `synthetic.exe`, a phone's flash image with made files as `phone.nor` and one of its pictures as
//! `sunset.png`. `tests/tests/web_studio.rs` and `desktop_studio.rs` write their own.
//!
//! ```text
//! cargo run -p ngfxe-fw-studio --example synth_fixture -- OUT.nor
//! ```

#![allow(clippy::print_stdout, clippy::print_stderr)]

#[cfg(all(feature = "engine", not(target_arch = "wasm32")))]
#[path = "../tests/support/mod.rs"]
mod support;

#[cfg(all(feature = "engine", not(target_arch = "wasm32")))]
fn main() -> std::process::ExitCode {
    let Some(out) = std::env::args_os().nth(1).map(std::path::PathBuf::from) else {
        eprintln!("usage: synth_fixture OUT.nor");
        return std::process::ExitCode::from(2);
    };
    let beside = |name: &str| out.with_file_name(name);
    let (exe, phone, picture) = (beside("synthetic.exe"), beside("phone.nor"), beside("sunset.png"));
    for (path, bytes) in [
        (&out, support::die()),
        (&exe, support::installer()),
        (&phone, ngfxe_testkit::synth::album::album()),
        (&picture, ngfxe_testkit::synth::album::sunset()),
    ] {
        if let Err(e) = std::fs::write(path, &bytes) {
            eprintln!("synth_fixture: {}: {e}", path.display());
            return std::process::ExitCode::from(1);
        }
        println!("synth_fixture: {} ({} B)", path.display(), bytes.len());
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(not(all(feature = "engine", not(target_arch = "wasm32"))))]
fn main() {}
