<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-isa-arm

ARM and Thumb decode tables, the ARM9TDMI's cycle counts (`arm9`) and a disassembler, with no emulator dependency. A `no_std` library of the `isa` layer,
used by the ARM core (`ngfxe-cpu-arm`), the translator's ARM front end (`ngfxe-xlat-arm`), the UPP node and the firmware
tools (`ngfxe-fw-mcu`, `ngfxe-fw-crypt`, `ngfxe-fw-census`); the crate docs list its parts.

`tests/decode_classes.rs` holds every decode class to mGBA's own tables by the SHA-256 of the two tables
`tests/oracle/mgba_tables.c` writes. That generator shows how the digests were made: it needs a copy of mGBA's sources
at the pinned commit, which the repository does not hold, and no check runs it.

## Credits

The decode tables transcribe [mGBA](https://mgba.io)'s `emitter-arm.h` (MPL-2.0, Copyright (c) 2013-2024 Jeffrey
Pfau), and its `emitter-thumb.h` and `arm.c`'s condition table (MPL-2.0, Copyright (c) 2013-2014 Jeffrey Pfau), at
upstream commit `9a36d65767a0ea21616b4d602e2b31eb875b2f18`; the crate's documentation carries mGBA's notice.
