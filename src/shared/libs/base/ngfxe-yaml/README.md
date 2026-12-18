<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-yaml

The YAML ngfxe's data is written in, read and written without a YAML library: the product catalog's facts and the
assets' records (the device content's, the sounds', the skins' fit list and the attribution). A subset of YAML 1.2 that
every YAML reader understands: block mappings and sequences, quoted strings, integers, `null`, `true`, `false`, `[]`, and
one folded block for a paragraph. The catalog's `SCHEMA.md` states it in full.

Each file has one canonical form: read and written again, it is the same bytes, which is how the checks hold its
formatting. A `no_std` library of the `base` layer, used by `ngfxe-catalog-facts`, `ngfxe-sounds` (its `manifest`
feature) and xtask.
