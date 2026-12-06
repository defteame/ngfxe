<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-cli

`ngfxe-fw`, the firmware tools' command line. Its verbs (`identify`, `extract`, `decrypt`, `mcu`, `pm`, `fs`, `die`,
`census`) run over the facade (`ngfxe-fw-facade`) and the tools' host services (`ngfxe-fw-host`). `ngfxe-fw --help`
lists them; [the crate's documentation](src/lib.rs) describes their outputs and exit codes.

An input is a host path or a path into one (`installer.exe!/@overlay!/Disk1/…`). Outputs are never written inside a
git work tree or over a file unless asked (`--allow-git-tree`, `--replace`), and keys are never printed.

Build it with `cargo build --release -p ngfxe-fw-cli` (the program is `target/release/ngfxe-fw`). Its tests
(`tests/cli.rs`) run the program on inputs made in code, and on the corpus and the firmware library where this computer
has them (skipped with a message otherwise).
