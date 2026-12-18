<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-sounds

What the machine names when it wants a built-in sound (the network's far end, the radio's stations), and what a host
looks up and decodes to answer it. Layer `base`, `no_std`.

- The set (`ITEMS`, `Item`, `find`, `SET_SHA256`): each stored file of `modules/ngfxe-assets/sounds/` with its
  SHA-256, the decodings the machine takes of it and a call's far end's speech frames. `cargo xtask gen sounds`
  generates it from the assets' `sounds.yaml`; never edit it by hand. `SET_SHA256`, the set's identity a replay
  log's header names, is the SHA-256 of the manifest's records written as JSON (`Manifest::identity`): byte for byte
  the `sounds.json` the manifest was before it was YAML, so the identity did not change with the format. `EXTENDS`
  names the earlier sets this one holds unchanged, each kept as its identity's JSON in the assets' `sounds/history/`,
  so a replay log that names one still replays.
- `ogg`: the Ogg Opus reader.
- `opus` (feature `decode`): the decoder, [ropus](https://crates.io/crates/ropus) (BSD-3-Clause). No machine crate
  turns it on.
- `manifest` (feature `manifest`): the manifest as data, its canonical text, the set's identity and the credits.

The writer, PCM to Ogg Opus, is in the sounds tool (`ngfxe-sounds-tool`). The sounds themselves are not under the
code's licence: each keeps its own, as `sounds.yaml` and the assets' `CREDITS.md` record
([LICENSING.md](../../../../../LICENSING.md)).
