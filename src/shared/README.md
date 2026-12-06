<!-- SPDX-License-Identifier: MPL-2.0 -->

# Shared

The libraries several products use and none owns, by group under `libs/`:

- `base/`: the leaves: byte sources and readers, checksums and hashes, ZIP, what the JPEG encoders share, ngfxe's
  signatures.
- `host/`: the host services (files, roots, clocks, codecs), the HTTPS clients' setup, the WebSocket protocol, the
  site's header policy, the desktop programs' updates, and `@ngfxe/host-web`, what a page shares with both desktop
  programs.
- `isa/`: the ARM and C55x instruction sets and the Lead3's delta register.
- `soc/`: the SoCs' register maps both tracks read.
- `ui/`: the design system the emulator's app, the firmware studio, the catalog browser and the landing site share: the
  UI kit, the token contract, the themes and the brand.

A library here depends only on other shared ones, but for what an emulator-only service behind a feature brings
(`ngfxe-host`'s `sounds`). A library of one product that another reuses stays in that product's folder. Every crate's
place: [the layout](../../docs/architecture/repo-layout.md).
