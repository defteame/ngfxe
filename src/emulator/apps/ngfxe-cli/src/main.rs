// SPDX-License-Identifier: MPL-2.0

//! `ngfxe`: the command line. The program is [`ngfxe_cli::main_with`].

use ngfxe_host::console::Console;

fn main() {
    let mut con = Console::process();
    let code = ngfxe_cli::main_with(std::env::args_os().collect(), &mut con);
    drop(con);
    std::process::exit(i32::from(code));
}
