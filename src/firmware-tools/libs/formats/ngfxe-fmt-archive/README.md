<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fmt-archive

General archives: zip, CDMA NFP packages, 7z, gzip, RAR and the Internet Archive's upload database, the archives the
firmware libraries and data packages come in. A `fw-formats` library (`no_std`), registered by the facade. Its zip
reader streams from a source and takes ZIP64 and self-extractors; a whole archive held in memory (a JAR, a skin
package) is `ngfxe-zip`'s. 7z needs the feature `sevenz` (through `sevenz-rust2`, which links `std`).

Every parser is bounded: hostile input gives a typed error, never a panic (`tests/hostile.rs`, `tests/rar_hostile.rs`
and the fuzz target `archive`). The other tests build their archives in code; `tests/corpus.rs` reads the real ones
where the corpus is.

## Credits

The RAR reader is a port of [libarchive](https://www.libarchive.org)'s two RAR readers (BSD-2-Clause): the RAR 4
headers here (`src/rar/headers4.rs`, from libarchive 3.8.9's `archive_read_support_format_rar.c`) and the decoders in
`ngfxe-fw-codec`. The ported files keep libarchive's notice (`MPL-2.0 AND BSD-2-Clause`). The RAR 5 container is read
as RARLAB's [technical note](https://www.rarlab.com/technote.htm) describes it; RARLAB's UnRAR source is not read,
ported or linked, and the repository holds no RAR encoder.
