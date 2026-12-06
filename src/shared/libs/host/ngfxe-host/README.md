<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-host

Host services: what several products' programs share (the files a run names and writes, the roots, the exit codes, the
portable home, the firmware library's index, the calendar, the URL splitter) and what the emulator's programs alone use
(the console, clocks and pacing, thread placement, the WAV, PNG and picture codecs, the RTC file, the output files;
behind features, the built-in sounds and the camera). A `host-services` library that may touch the host
([the host boundary](../../../../../docs/architecture/overview.md#host-boundary)), used by the emulator's programs,
app libraries and host adapters, `ngfxe-fw-host`, `ngfxe-update`, the product catalog's `ngfxe-catalog-facts`, the
gateway, xtask and the development packages. The crate docs list its modules.

The roots and their variables:
[where things are kept](../../../../../docs/guide/running-ngfxe.md#where-things-are-kept). The two features bring
their own dependencies (`ngfxe-sounds`' decoder; DirectShow on Windows): the command line and the desktop app turn on
`sounds`, the desktop app `capture`. `capture/dshow.rs` and `placement/os.rs` are the crate's two `unsafe` modules.
