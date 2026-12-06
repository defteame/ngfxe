<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-host

The firmware tools' host services over `ngfxe-host`: files read at an offset, spill files, the extraction sink, the
export write and the data roots. The tools' host layer (`fw-host`, native only) and their only crate that touches the
file system, used by `ngfxe-fw` and the studio. Nothing is written over a file or inside a git work tree unless the
caller allows it. Its tests are unit tests (`src/tests.rs`).
