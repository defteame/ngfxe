// SPDX-License-Identifier: MPL-2.0

//! `ngfxe`: the command line. The program is [`ngfxe_cli::main_with`].

use ngfxe_host::console::Console;

/// The code is returned: on Windows, `process::exit` passes over what a program does at its end (one built for
/// `cargo xtask counts make` writes its counts there).
fn main() -> std::process::ExitCode {
    let mut con = Console::process();
    ngfxe_cli::main_with(std::env::args_os().collect(), &mut con).into()
}
