<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-facade

The firmware tools' operations, one call each, and the request dispatcher. A `fw-facade` library (`std`,
host-free): `ngfxe-fw`, the firmware studio and the emulator's factory call it, so that no format crate needs
another ([the tools-layering rule](../../../../../docs/architecture/overview.md#tools-layering-rule)).

The host side (files, sinks) is `ngfxe-fw-host`, above this crate; the vocabulary (`Error`, `OpCtx`, …) is
`ngfxe-fw-core`'s. The default feature `sevenz` opens 7z archives. The tests run on packages and dies made in code; the
real packages are `ngfxe-tests`' `dct4_chain`, `dct3_corpus` and `package_variants`.
