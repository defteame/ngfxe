<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-camera

The camera: the STV0900-class accelerator emulated at its host boundary, the sensor's scenes and the byte-exact JPEG
encoder. Layer `models-part`, `no_std`; the UPP node wires it to the UIF's camera link.

- `CamHwa` (`camhwa`): the accelerator as the phone's software sees it over the UIF camera link (commands, registers,
  viewfinder, night mode's longer exposure, the still in 4,096-byte blocks, interrupt), with its `camera` section.
- `jpeg::encode`: the still's baseline JPEG, at the quality the phone asks the accelerator for; the accelerator
  compresses a photo, not the phone [C].
- `Tcm8100` (`tcm8100`): the TCM8100MD, the 6230's and the 6600's VGA sensor, whose registers are on an I²C bus and whose
  pictures go to the chip's camera port, with no accelerator between.
- `TsbMx` (`tsb_mx`): the 7610's camera module, Toshiba's, whose registers are on an I²C bus and whose pictures, its
  own JPEG stream among them, go to the chip's camera port, with no accelerator between.
- `Sensor`: either of the two behind one face, for a node whose boards have one or the other.
- `Scene`: what the sensor sees, the built-in test card or a picture the host supplies; the part of it a zoom leaves.
- `Exposure`: how long the two modules expose a picture: a longer one takes several pictures' times and brightens a dark
  scene.

## Latent defects, kept as they are

Fixing any is a golden move.

- A raw still over 256 KiB (a VGA picture raw) never becomes ready; a JPEG over 256 KiB likewise.
- The scene's frame clock counts stills too (a still moves the test card's square).
- `pack` drops the last pixel of an odd count (the firmware asks only even sizes).
- `1B` clears a still only once it has been read to its end.
- A `D0` frame swallows the next three bytes, and a `D0` outside a parameter block is not seen as a later block's
  format.
- The JPEG's DC Huffman table ends before category 12 (unreachable for 8-bit samples).

## Credits

[The Independent JPEG Group's libjpeg](https://ijg.org) (the IJG licence): the encoder's forward DCT is a port of
libjpeg 6b's `jfdctint.c` (`jpeg_fdct_islow`, Copyright (C) 1991-1996, Thomas G. Lane), and `src/jpeg.rs` keeps IJG's
notice and terms. This software is based in part on the work of the Independent JPEG Group. The encoder's tables,
quality scale, Huffman codes and bit writer are `ngfxe-jpeg`'s.
