<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-testkit

Test support for both tracks: the data roots, loud-skip trials, fixtures made in code, and the goldens' plumbing. A
`dev` crate, never shipped. It depends on the base crates, `ngfxe-fw-core` and the host services alone, so that the
tools track's tests never reach the emulator
([the tools-track rule](../../../docs/architecture/overview.md#tools-track-rule)). It reads the environment, as a
development package may ([the host boundary](../../../docs/architecture/overview.md#host-boundary)); nothing here
writes inside the checkout but `generated`, for a generator's test.

- `corpus`, `sums`: the [data roots](../../../docs/guide/running-ngfxe.md#where-things-are-kept), each by its one
  variable; `SHA256SUMS`, read and written; a build's die in the factory's cache, or why there is none.
- `trial`: loud skips. A trial whose input is absent is ignored with the reason in its name, or fails when
  `NGFXE_REQUIRE_CORPUS` is set; a trial that ran no check fails
  ([which skip a trial takes](../../../tests/README.md#loud-skips)).
- `synth`, `reference`: fixtures built in code from the measured formats, never cut from firmware and never sharing code
  with the parsers they feed; naive re-derivations of the checksums whose fast forms are risky.
- `golden`, `generated`: the committed goldens read, and re-recorded under `NGFXE_TRIAL_RECORD`; a generator kept by its
  crate's tests (`<name>_is_current`, and `write_<name>` ignored), which `cargo xtask gen` runs.
- `scratch`, `files`, `fw`: temporary folders outside every git tree, kept where a test failed; the file access the
  libraries' tests may not do themselves; what the VFS does, for the format crates' tests.
- `singlestep`: the SingleStepTests/ARM7TDMI vectors (`NGFXE_SINGLESTEP`), read for the ARM core's and the
  translator's trials.
- `glob`, `rng`, `imei`, `report`, `console`, `http`, `web_stamp`, `cpu`: the one path-glob matcher; seeded randomness
  (`NGFXE_TEST_SEED`) and synthetic secrets; a development program's report; a program's output held for a test;
  HTTP servers on loopback (a folder, or fixed answers by path); the web build's stamp; the host's CPU clocks (the
  crate's one `unsafe` module).
- `device`: a host device (a camera) that two tests must not open at once, held by an OS lock.
- `own_desktop`: a program run on a Windows desktop of its own, so that no window of it is on the person's screen.

A seeded test draws from `rng::Rng::salted` for loops and fixtures, or uses proptest where shrinking a failing case
helps. `NGFXE_TEST_SEED` takes decimal or `0x` hex.

## Credits

The fixtures follow published descriptions, and no other project's code: the 7z builder (`synth::sevenz`) 7-Zip's
`7zFormat.txt` ([7-zip.org](https://www.7-zip.org), public domain); the RAR builder (`synth::rar`) RARLAB's
[technical note](https://www.rarlab.com/technote.htm) and [libarchive](https://www.libarchive.org)'s RAR reader
(BSD-2-Clause). The slow DCT4Crypt reference (`synth::crypt`) holds the cipher's three constant tables, the values
g3gg0, krisha and nok5rev published with no licence, as facts of Nokia's format; the MS-CAB checksum (`reference`) is
the one [libmspack](https://github.com/kyz/libmspack) (LGPL-2.1) computes [R].
[SingleStepTests/ARM7TDMI](https://github.com/SingleStepTests/ARM7TDMI) (MIT) is read from outside the repository;
none of it is copied in.
