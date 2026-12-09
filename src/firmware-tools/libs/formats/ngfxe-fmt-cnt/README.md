<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fmt-cnt

The sector store of the later Series 40 phones (the 3220's Gallery): a FAT volume's 512-byte sectors kept in NOR flash. A
sector is never rewritten in place: its new copy is appended to a block and the old one marked dead, and a block of dead
copies is erased and used again. A `fw-formats` library (`no_std`, bounded: hostile bytes give no store, never a panic).

`Store::read` takes a flash area and finds each live sector; `Store::volume` puts them in order, which `ngfxe-fmt-fat`
reads. Copies that are no longer live are listed by `Store::dead` alone, for the firmware studio's history.

Measured on the 3220's images: as the factory leaves them, after a first boot, and after files were written and the
phone's own clean-up had run.
