<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-write

The writers of a die: its layout, the laid die, the PMM writer and the static die with its checks. A `fw-domain`
library of the tools track (`no_std`, host-free: bytes in, bytes out), used by the facade and, on the emulator's side,
by the command line, the session and the app shell, which lay a die before the machine runs.

The image facts it reads are `ngfxe-fw-mcu`'s; it shares no code with the PMM reader (`ngfxe-fmt-pm`) and never reads
the knowledge base. The tests (`tests/lay.rs`, `tests/layout.rs`, `tests/pmm.rs`, `tests/die.rs`) run on images made in
code; `tests/corpus.rs` lays six builds against the hash-only `tests/golden/laid-dies-ref.tsv`, and `ngfxe-tests`'
`dct4_chain` and `pm_readings` hold the dies and the written PMMs to their recorded bytes.
