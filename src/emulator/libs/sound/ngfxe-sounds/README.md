<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-sounds

What the machine names when it wants a built-in sound (the network's far end, the radio's stations), and what a host
looks up and decodes to answer it. Layer `base`, `no_std`.

- The set (`ITEMS`, `Item`, `find`, `SET_SHA256`): each stored file of `modules/ngfxe-assets/sounds/` with its
  SHA-256, the decodings the machine takes of it and a call's far end's speech frames. `cargo xtask gen sounds`
  generates it from the assets' `sounds.json`; never edit it by hand.
- `ogg`: the Ogg Opus reader.
- `opus` (feature `decode`): the decoder, [ropus](https://crates.io/crates/ropus) (BSD-3-Clause). No machine crate
  turns it on.
- `manifest` (feature `manifest`): the manifest as data, its canonical text and the credits.

The writer, PCM to Ogg Opus, is in the sounds tool (`ngfxe-sounds-tool`). The sounds themselves are not under the
code's licence: each keeps its own, as `sounds.json` and the assets' `CREDITS.md` record
([LICENSING.md](../../../../../LICENSING.md)).
