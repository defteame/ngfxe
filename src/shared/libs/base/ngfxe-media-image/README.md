<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-media-image

The pictures of old phones that a browser does not decode, or not whole: GIF's frames, composed as a viewer shows them,
WBMP and the pictures of picture messages. A `no_std` library of the `base` layer. The operator's gateway (`ngfxe-transcode`) reads a still
with it, and a preview of a phone's file an animation.

- `gif`: the first frame on its logical screen, or every frame with its disposal, its time and the loop count.
- `wbmp`: a wireless bitmap.
- `nokia`: a picture message's picture (Smart Messaging's bitmap, `.ota`).
- `picture`: a file of a kind this crate decodes, as `Picture`, within a preview's limits.

Every decoder is bounded by the caller: the pixels of a frame, and for an animation the frames and their sum. A file cut
short gives what came before and says so.
