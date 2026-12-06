<!-- SPDX-License-Identifier: MPL-2.0 -->

# xtask

The gate and the developer commands of the ngfxe workspace, run as `cargo xtask <command>` (the workspace's alias). A
`dev` program, never shipped (native only). `cargo xtask help` lists every command with its options, and
`cargo xtask <command> --help` one command's. `cargo xtask validate` runs a tier of the gate and ends with the one line
to read ([the gate](../../CONTRIBUTING.md#the-gate)); its steps are in `src/gate/validate/steps.rs`. A check prints its
findings one a line and exits 0 when clean, 1 on findings and 2 on a usage or internal error; a command refuses an
option it does not take before it runs.

## Adding a command

Every command is one row of `COMMANDS` in `src/commands.rs`, in the usage's order, and nothing else wires it: the
usage, each command's `--help`, the dispatch and the options it takes are all read from the row.

- How it runs (`Run`): `Report` for a command of xtask's own (0 clean, 1 findings, 2 an error); `Check` for a check
  that takes nothing but `--self-test`; `Exit` for one with exit codes of its own (a skip's 77); `Program` for another
  program's command line, passed on whole (`parity ab`, `bench`, `metrics`, `dsp`).
- Its entries (`Entry`): one for each form of the command, each with its group (the usage's section), its
  synopsis, where its description starts (`Column`, `Spaces(n)` or `Under`) and the description's lines.
- Its options are its synopses' (`--check`, `-o`), and `--self-test` where a description ends with
  "(--self-test)"; any other is refused. What follows `--`, or a word whose synopsis passes `ARGS...` on, is another
  program's.

So: write the command's function (`fn command(root: &Path, rest: &[String]) -> Result<bool>`, in its section's folder,
its options read with `util::args::{has, value}`) and add its row where the usage should list it. A check adds its
`CHECK` (`util::report::check!("check-x", check, self_test)`), which its row runs and the gate's rows name. The tests in
`src/commands.rs` hold every row to these rules.

A generator that reads only files is xtask's own: a module under `src/gen/`, a word of `gen`, a `--check` step of the
gate. One that needs a crate's code is that crate's pair of tests (`<name>_is_current`, and `write_<name>` ignored),
registered in `src/gen/pairs.rs`. Both hold their text by `src/util/generated.rs`.

## Where the code is

`src/main.rs` is the program's entry and `src/commands.rs` the command table. Each section of the usage is a folder of
its own, or for a section of one command that command's module; `src/util/` is what every section reads.

| The usage's section | Its code |
|---|---|
| The gate | `src/gate/`: `validate/`, `slot`, `fmt`, `prettier`, `scopes` |
| Checks | `src/checks/`: a module per `check-*` command, `guard`, `skins/`, `sounds`, `clippy_conf`, `derived_allow/` |
| Reports | `src/reports/`: `unused_pub`, `code_diff` |
| Generators | `src/gen/`: `pairs`, `crates/`, `products`, `env`, `emulation/`; `src/catalog.rs`, `src/assets.rs` |
| Parity: Rust against Rust | `src/parity/`: `ab`, `ab_cache`, `worktree`, `inputs`, `path`, `gui_path` |
| Speed, Metrics, The Lead3 DSP | `src/bench.rs`, `src/metrics.rs`, `src/dsp.rs` |
| Adding a phone, The corpus's manifests | `src/new_product/`, `src/corpus.rs` |
| The high-resolution sources | `src/assets.rs`, `src/assets/`, `src/catalog.rs` |
| What ships | `src/ship/`: `web/`, `web_app`, `desktop`, `npm`, `notices`, `gateway`, `deploy/`, `release`, … |
| Linux and fuzzing | `src/linux/`: `docker`, `fuzz`, `engine` |
| The real phone tools, Test MIDlets | `src/phonetools.rs`, `src/midlets.rs` |
| Setup | `hooks`, in `src/commands.rs` |

The folders name each other one way, as a test in `src/main.rs` holds: `util` is under everything; the checks, the
generators, parity and the builds read only what is below them; the gate is over what it runs, and the command table
over all.

## Credits

xtask runs other programs and links none of them, each at the version `deploy/tools.toml` pins where it pins one:

- the gate's tools: [cargo-nextest](https://nexte.st), [cargo-deny](https://github.com/EmbarkStudios/cargo-deny),
  [typos](https://github.com/crate-ci/typos) (each MIT or Apache-2.0) and [taplo](https://github.com/tamasfe/taplo)
  (MIT);
- the builds': [wasm-bindgen](https://github.com/wasm-bindgen/wasm-bindgen) (MIT or Apache-2.0),
  [Binaryen](https://github.com/WebAssembly/binaryen)'s `wasm-opt` (Apache-2.0), and for the installers the Tauri CLI's
  bundler with [NSIS](https://nsis.sourceforge.io) (zlib);
- `deploy check`'s: [Helm](https://helm.sh), [kubeconform](https://github.com/yannh/kubeconform) (both Apache-2.0),
  [actionlint](https://github.com/rhysd/actionlint) (MIT) and [ShellCheck](https://github.com/koalaman/shellcheck)
  (GPL-3.0);
- Docker, for the Linux leg, the fuzzing and `phonetools`, whose image runs [gnokii](https://github.com/pkot/gnokii)
  0.6.31 and [Gammu](https://github.com/gammu/gammu) 1.42 (both GPL-2.0) against an emulated phone;
- through the programs it starts, cargo-fuzz (`tools/fuzz/ngfxe-fuzz-targets/`), radare2 (`ngfxe-c55x-radare`) and
  FFmpeg (`ngfxe-sounds-tool`); and for `midlets`, a JDK 8 and ProGuard, installed outside the repository.
