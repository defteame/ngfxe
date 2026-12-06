<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-sounds-tool

The built-in sounds' tool: each stored file made again from its source as the manifest's recipe says, its decodings
and a call's speech frames recorded. A `dev` program, never shipped (native only), which `cargo xtask sounds build`
runs; it links the Opus encoder and the speech frames' bit orders, which the gate's own build does not hold.

- `build --sources DIR [--only ID,…] [--check]`: each stored sound of the assets made again from its source (found in
  `DIR` by its SHA-256; the sources stay outside the repository): resampled, cut, levelled and faded, encoded, its
  decodings and frames recorded in the manifest. `--check` writes nothing and says what differs from the manifest.
- `codecs --fr DIR --amr DIR --amr-decoder EXE`: the two speech encoders' frames held to the 3GPP test material, kept
  outside the repository: the evidence that the frames' bit orders are right.
- `digests [--sounds DIR]`: every decoding the set names, decoded by this build and its SHA-256 printed.
- `decode FILE --rate R --channels C --out RAW`: one file decoded, raw, for a person's ear.

## Credits

It runs [FFmpeg](https://ffmpeg.org) (LGPL-2.1 or later; GPL in builds with its GPL parts) as a separate program,
`NGFXE_FFMPEG` or the one on `PATH`, for what has no Rust here: the sources' MP3 decoding, the resampling, and the
full-rate and AMR speech encoders a call's far end sends (FFmpeg's libgsm and OpenCORE AMR-NB). A re-making with
another FFmpeg may differ, and says so. The Opus files are written by the `ropus` crate's encoder (BSD-3-Clause), a
dependency.
