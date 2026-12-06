<!-- SPDX-License-Identifier: MPL-2.0 -->

# The firmware tools

Tools that read Nokia's firmware packages and images: the command line `ngfxe-fw` and the firmware studio. They never
depend on the emulator ([the tools-track rule](../../docs/architecture/overview.md#tools-track-rule)); the emulator
uses some of them (image facts, the die writers, the facade).

- `apps/`: `ngfxe-fw-cli` (the program `ngfxe-fw`), `ngfxe-fw-studio` (the studio's core, desktop program and web
  modules) and `@ngfxe/fw-studio-ui` (the studio's page).
- `libs/foundation/`: the vocabulary, decompressors, ciphers and knowledge tables.
- `libs/formats/`: one crate per family of file formats (archives, installers, data packages, flash files, permanent
  memory, PPM packs, Symbian images).
- `libs/image/`: image facts, the die writers, the DSP image's analysis and the library census.
- `libs/facade/`: the operations and their dispatcher, sessions over inputs, host services, the protocol and the
  studio's client.

Where each crate sits: [the layout](../../docs/architecture/repo-layout.md). What the tools do:
[the apps page](../../docs/architecture/apps.md#the-firmware-tools-and-their-studio).
