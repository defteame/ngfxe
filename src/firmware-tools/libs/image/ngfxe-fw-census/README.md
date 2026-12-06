<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-census

The library census: a fact record for every image and package of a firmware library (DCT-4, BB5, DCT-3), an inventory
for emulator work, and its roll-up per product type. A `fw-runtime` library (`std`, host-free): it takes plaintext bytes
and container facts and returns records; walking a library is the facade's (`ngfxe_fw_facade::census`), files and
threads are `ngfxe-fw census`'s.

A record holds addresses, sizes, counts, digests and short identifiers: never firmware bytes, a key, a passage of
text, a phone's own data or anything of BB5's signing. A security partition is listed by name only, and
`ngfxe-fw census --check` refuses a record that says more. A table an image carries of itself is read by
`ngfxe-fw-mcu`. The tests are unit tests on bytes made in code; `tests/kb_tables.rs` writes and checks the knowledge
base's census tables (`cargo xtask gen census`).
