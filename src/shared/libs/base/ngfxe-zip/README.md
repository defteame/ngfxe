<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-zip

ZIP archives read and written: one bounded reader of stored and deflated members on a caller's limits, name rule and
form, and one writer that stores or deflates when smaller, stamped with the caller's MS-DOS time, so the same files
always write the same bytes; a second writer gives the same archive out piece by piece, so a caller never holds it
whole. A `no_std` library of the `base` layer, used by `ngfxe-content` (a JAR), `ngfxe-skin` (a
skin package), `ngfxe-app-shell` (an exported phone), the fuzz kit and xtask (the desktop programs' portable zips).

No encryption, no ZIP64, no archive over several disks: firmware archives (ZIP64, self-extractors, streamed) are
`ngfxe-fmt-archive`'s. It does not build on the `zip` crate, which needs `std` and allocates before it checks any
bound.
