<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-app-shell

The emulator's app without a machine, the shell: the phones and firmware images it keeps, an image identified, the
library's cards, a launch planned, the skins fitted, and each host's storage. Layer `app-lib`; the session driver
(`ngfxe-app-driver`) runs the phone and serves a page's requests over this crate, and the command line's `ngfxe skin`
reads packages with it.

No machine is in its graph: it never reaches the assembly, the machine or a node crate (`cargo xtask check-layers`
holds that on its whole dependency closure). An image is identified with the firmware tools' image facts
(`ngfxe-fw-mcu`, `ngfxe-fw-write`) and the catalogue's card, giving the session's answer
(`tests/tests/app_shell_card.rs` holds the two equal), and a launch fills the session's options, never the session.

One launcher, two storages: what the library lists, how a launch is planned and what a phone's operations write are
decided once, in portable modules; a host only reads and writes.

- Everywhere: `image`, `intake` (a file judged from its bytes before an import keeps it), `face`, `skin` (the built-in
  packages compiled in and the imported ones), `skincheck`, `skinsvg` and `skinedit` (a skin checked, its outlines to
  and from SVG, and kept as the editor does), `cards`, `library`, `launch`, `phones`, `keys`, `pins`, `kept`, `journal`,
  `startdie`, `dsp`, `xlat_store` (the translators' stores for each phone and build: for now none written or taken, an
  earlier build's a leftover), `zip` (*Export phone instance*'s archive), `storage` (the web core's storage as one
  trait) and `storage_use` (what a host keeps, by kind, and what no phone uses: *Storage…*).
- `native` (feature `native`, the desktop's): its folders, the pre-built images (with `ngfxe-images`), the registries
  kept, the DSP choice, content, the dialogs, and the folder each phone's files were last saved to.
- `skinfile` (off wasm32, with or without `native`): a skin package read from files, for the desktop's core and
  `ngfxe skin`.
- `web` (wasm32): the browser's storage (OPFS, else IndexedDB, else memory) and the files a page hands over.

`native` and `skinfile` are a host's layer ([the host boundary](../../../../../docs/architecture/overview.md#host-boundary)) and say so at
their top. The native tests need the feature: `cargo test -p ngfxe-app-shell --features native`.

Design: [the app's crates](../../../../../docs/architecture/apps.md#the-apps-crates).
