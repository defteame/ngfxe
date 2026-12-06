<!-- SPDX-License-Identifier: MPL-2.0 -->

# The emulator

The phone emulator. `apps/` holds its programs: the command line (`ngfxe`), the desktop app, the browser's own
modules (the virtual PC, the firmware builds, the built-in sounds' decoder) and the web app (`apps/ngfxe-app-ui`, npm
`@ngfxe/app-ui`). `libs/<group>/` holds its libraries by domain: the framework and the machine (`core`), the
processors (`cpu`), the DSP (`dsp`), the hardware models (`hardware`), the SoC compositions (`nodes`), the phones
(`phones`), the network (`network`), the PC's wire (`wire`), the session and the factory (`runtime`), the translator
(`translator`), the built-in sounds (`sound`), the host adapters (`host`) and the app's model and protocol (`app`).
`data/` says of every family, node and part of the product catalog how the emulator stands with it: its status, the
crate that models it or will, the code that implements it (`cargo xtask gen emulation` checks it and writes
[the hardware coverage](../../docs/architecture/hardware-coverage.md)).

Every crate's place and layer, and [where new code goes](../../docs/architecture/repo-layout.md#where-new-code-goes):
[the layout](../../docs/architecture/repo-layout.md). The design: [the overview](../../docs/architecture/overview.md).
The guides: [the documents' index](../../docs/README.md#guides).
