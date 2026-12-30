<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-card

A memory card's image: its sectors in pieces of 4 KiB, of which only those that are not empty are held. A `no_std` library of
the `base` layer: the card's model (`ngfxe-part-mem`) keeps the phone's card in it, the readers of a phone's files and the
apps read and make one.

- `Image`: sectors read and written, the pieces that differ from another image, a digest.
- Its file, with a check at its end ([the format](../../../../../docs/formats/memory-card.md)), and a raw image as a card
  reader makes one, in and out.
- `disk`: a DiskOnChip's blocks, as a phone was made with them and as they are now, and its file
  ([the format](../../../../../docs/formats/diskonchip.md)).
- `volumes`: the volumes its maker's software lays on a DiskOnChip, each read as the bytes a phone sees there.
- `images`: the directory of the images in one of them, which the phone starts from.
- The card's password, which the phone sets and the card checks. The file keeps it, a raw image does not.

A file or an image may be a stranger's: lengths are bounded before anything is allocated, and nothing panics.
