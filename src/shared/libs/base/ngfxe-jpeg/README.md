<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-jpeg

What the baseline JPEG encoders share: the zig-zag order, the example tables of ITU-T T.81's Annex K, the IJG quality
scale, Annex C's Huffman codes and a bit writer that stuffs `FF` bytes. A `no_std` library of the `base` layer, used by
the emulated camera (`ngfxe-part-camera`) and the network's transcoder (`ngfxe-transcode`); the crate docs list its
items.

## Credits

The quality scale is the one the Independent JPEG Group's libjpeg defines ([ijg.org](https://ijg.org), the IJG
licence); it is written anew here, and no IJG code is used. The tables are ITU-T T.81's.
