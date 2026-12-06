<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-kb

The firmware tools' knowledge tables as Rust code: type designators and their products, the Phoenix tokens, the cipher
profiles (never a key), the language packs' languages and the library census. A `fw-foundation` library (`no_std`)
that reads no file: every table is a `pub const`, and every row names its source (`src`, an id from the product
catalog's `sources.yaml`).

Two families are generated, never edited by hand: `products` by `cargo xtask catalog gen` from the product catalog
(corrections go in the catalog), and `census` by `cargo xtask gen census --library L` from the records `ngfxe-fw census`
writes. `digest()` is pinned by `tests/tables.rs`, which also holds the tables' rules. The crate names products by
design ([the model-names rule](../../../../../docs/architecture/overview.md#model-names-rule)) and never branches on
one.

## Credits

The names of a BB5 header's device and ASIC bytes (`bb5`) are NokiaCooker's, read for facts [R].
