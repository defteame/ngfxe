// SPDX-License-Identifier: MPL-2.0

//! `ngfxe-fw`: the firmware-tools command line. The program is [`ngfxe_fw_cli::main_with`].

fn main() {
    let (mut out, mut err) = (std::io::stdout().lock(), std::io::stderr().lock());
    let code = ngfxe_fw_cli::main_with(std::env::args_os().collect(), &mut out, &mut err);
    drop((out, err));
    std::process::exit(i32::from(code));
}
