<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-emu-factory

Builds a phone's die, the flash image it starts from, from Nokia's firmware files. Layer `runtime`, std but host-free.
`ngfxe factory` is its native host and `ngfxe-web-factory` the browser's; the apps reach it through
`ngfxe-app-factory`.

- `recipe`: a die's recipe from the catalogue, with or without a product file (`<build id>-bare`).
- `procedure`: the lay procedures (`dct4`, `dct4-image`, `dct4-areas`, `dct4-ppm`, `dct4-s30`, `dct4-tiku`; with the
  feature `wd2`, the WD2 procedure `dct4-wd2`, its die laid and booted for its factory state and its first boot; with
  `upp-omap1`, the lay of a phone with an application engine, `dct4-ape`, its engine's DiskOnChip written by the chip
  maker's own loader, then the phone started and its start-up assistant answered).
- `inputs`, `stages`, `make`: the package's members read through `ngfxe-fw-facade`; a stage as a session run; a build
  cached or made.
- `stamp`: the stamp beside a die and the cache key.
- `personal`, `set`, `variant`, `unlisted`: a person's own package; one given as loose files; a variant other than the
  reference one; a version no build registers, marked untested.
- `host`, `error`, `support`: what a host supplies, why a build gave no die, what this ngfxe runs and builds.

The die cache is `NGFXE_CACHE`'s `dies/` (layout in `make`). `tests/tests/factory.rs` holds every registered build's
die to its golden shard's `_dies`, byte for byte (the full build is `--ignored` and needs the firmware).

Design: [the factory](../../../../../docs/architecture/phones-as-data.md#the-factory).
