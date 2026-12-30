<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-media

A phone's files, read out of its flash image. Each store has one reader, in a format crate (`ngfxe-fmt-pm`, `ngfxe-fmt-cnt`, `ngfxe-fmt-fat`,
`ngfxe-fmt-lffs` and `ngfxe-fmt-symbian`); this crate
finds the stores in an image and puts them together once, so the apps' Phone content, the firmware studio and both command
lines list the same files and give the same bytes. A `no_std` library of the layer `fw-media`, between the format crates
and the facade.

- `Media::open` finds the stores by the tables in the image's own firmware: no per-build table.
- `entries` are the live files: path, size, time, kind (by `ngfxe-media`, from the bytes), attributes, checksum and marks.
  `read` gives one's bytes.
- `nodes` and `Rom` are every file and folder of a Symbian phone's drives, C: and Z:, the system's own among them: names,
  sizes, attributes and places, no file's bytes read for them. A Series 60 phone's Z: is in its flash image, that of a phone
  with a DiskOnChip in the images it starts from (`Rom::of_images`).
- `extents` and `spans` say where in the image a file and the stores lie, for a caller that follows a running phone.
- `PrebuiltSet` is what a phone came with, taken from its image as it left the factory or from its content pack.
- `Integrity` says whether the phone was writing when the image was taken.

Marks are facts. Nothing here refuses, hides or leaves out a file for one: what is shown and saved is the callers' to
decide. A Series 60 phone's own system folders are left out of `entries` here, once for every caller: they are no person's
files. Its C: drive is read whole or refused whole.

An image is hostile until read: every walk is bounded, no bytes are read twice into a file, and an image that cannot be a
phone's is refused in words. `ngfxe-fuzz`'s `phone_media` harness reads it whole.
