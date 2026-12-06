<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fuzz-targets

cargo-fuzz's package: one libFuzzer target for each harness of [`ngfxe-fuzz`](../ngfxe-fuzz/README.md), a thin
`fuzz_target!` over the function the stable smoke runs. The targets and this package's manifest are generated from
`ngfxe_fuzz::TARGETS` by that crate's `tests/fuzz_targets.rs`, never edited by hand. It is a workspace of its own, with
its own `Cargo.lock` (the root's versions and `libfuzzer-sys`), which the main workspace never builds: it needs a
nightly for cargo-fuzz's sanitizer flags.

- `cargo xtask fuzz [--secs N] [--only A,B]` runs every target for N seconds (`NGFXE_FUZZ_SECS`, 30 by default):
  natively where cargo-fuzz works, else in the `fuzz` stage of `tools/xtask/docker/Dockerfile` (a pinned nightly and
  cargo-fuzz), else the targets are compiled on stable and the run is a loud skip. The long tier runs it.
- By hand, with cargo-fuzz and a nightly, from the repository's root:
  `cargo +nightly fuzz run --fuzz-dir tools/fuzz/ngfxe-fuzz-targets <target>`.

The corpora and crash artifacts (`corpus/` and `artifacts/` here, `target/fuzz-corpus/`) start from the harnesses'
synthetic seeds and are never committed.

## Credits

The targets run under [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) (MIT or Apache-2.0) and libFuzzer, LLVM's
fuzzer, linked through [libfuzzer-sys](https://github.com/rust-fuzz/libfuzzer) (NCSA for libFuzzer, a licence outside
`deny.toml`'s list).
