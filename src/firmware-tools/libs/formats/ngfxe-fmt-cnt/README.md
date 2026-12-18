<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fmt-cnt

The sector stores of the later Series 40 phones: a FAT volume's 512-byte sectors kept in NOR flash (the 3220's Gallery) or
in a NAND (the 6230's). A sector is never rewritten in place: its new copy is appended to a block, the old one given up, and
a block of old copies is erased and used again. A `fw-formats` library (`no_std`, bounded: hostile bytes give no store, never
a panic).

`Store::read` (`nand::Store::read`) takes a flash area and finds each live sector; `Store::volume` puts them in order, which `ngfxe-fmt-fat`
reads. Copies that are no longer live are listed by `Store::dead` alone, for the firmware studio's history.

Measured on the 3220's images, as the factory leaves them, after a first boot, and after files were written and the
phone's own clean-up had run, and on the 6230's NAND, whose remapper was also read in the firmware.
