<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-parity

Rust against Rust: `ngfxe-ab` runs two `ngfxe` binaries, a base commit's and its head's, on the same dies with the same
command lines, and compares every file they write. It proves that a change keeps the machine's behaviour; with the
goldens it is the machine's regression baseline. A native-only `dev` crate, never shipped.

`cargo xtask parity ab --base REV [--head REV] [--long] [options]` builds both binaries, each in a temporary worktree,
runs `ngfxe-ab` and cleans up: exit 0 the proof holds, 1 it does not (each differing file with its first difference), 2
a usage error, 3 unavailable. The default tier runs it whenever `cargo xtask parity-path` says a change can touch the
machine.

| Leg | Each build runs | Compared |
|---|---|---|
| `boot` | a 400 M-step boot, a snapshot every 25 M steps | the snapshots whole; stdout, stderr, exit |
| `dr4t` | the first 6 M steps, traced | the DR4T trace, record by record |
| `dsp` | the boot with the DSP's and the SWIs' logs | stdout, stderr, exit |
| `scenarios` | every default-tier scenario, planned and judged by the tier's runner | each phase's output and files |
| `plans` (`--long`) | the snapshot plans' runs | every run's output and files |

A golden move names what it moves: `--expect PATTERN` must move, `--allow PATTERN` may, and `--moves FILE` holds such
lines, the file a golden move's commit carries ([golden moves](../../../CONTRIBUTING.md#golden-moves)); everything else
must stay byte-equal. `--bisect` narrows a differing boot to its first differing step, and `--plant` puts a difference
into B's files, the negative control that `tests/tests/parity_ab.rs` runs.
