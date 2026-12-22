<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-catalogue

The catalogue of the enabled families, the only door to their products, and the resolver from an image identity to a
legal board. Layer `catalogue`, `no_std`. The session, the assembly, the factory, the apps' shell and model, the
command line and xtask all ask it, and nothing else reaches a family's products crate but `ngfxe-node-tiku`'s tests
([the products rule](../../../../../docs/architecture/overview.md#products-rule)). Its features are the families:
`upp` (the default), `tiku` (the 6230), `wd2` (the 7610) and `upp-omap1` (the 9500 Communicator), the last three in no
default bundle.

It holds every product, board, pairing and build of the enabled families, resolves an image's identity to a legal
board (there is no default board), judges whether this build can model a board, and gives the machine configuration
hash and [digest](../../../../../docs/formats/hash-folds.md#the-machine-digest). Its crate docs list each module.

The checks over the data (`composition`, `connectors::check`, `lights::check`, `dsp::check`) are public, so tests here
and elsewhere hold the data to its rules. The crate's `tests/` hold every resolver rule, every fact's evidence, the
pinned digests, the sketches, the `tiku`, `wd2` and `upp-omap1` families, and the catalogue against the product
catalog's folders.

Design: [the catalogue](../../../../../docs/architecture/phones-as-data.md#the-catalogue).
