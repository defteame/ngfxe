<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-codec

Bounded decompressors: MSZIP, InstallShield chunks, DEFLATE, LZMA with the exact size, LZX and RAR. A `fw-foundation`
library (`no_std`) and the tools' one home of DEFLATE: every decoder has an output limit, allocates fallibly and never
panics on hostile input. A codec compiled out keeps its entry points and answers `CodecError::Unsupported`, naming the
feature (`lzx` links `std`).

The tests decode streams made by the test kit's own encoders (`tests/codecs.rs`) and, where the corpus is, real bytes
(`tests/corpus.rs`); the RAR coders are tested through `ngfxe-fmt-archive`'s archives.

## Credits

The `rar` module is a port of [libarchive](https://www.libarchive.org)'s RAR readers (BSD-2-Clause; libarchive
3.8.9's `archive_read_support_format_rar.c` and `archive_read_support_format_rar5.c`), whose notice the ported files
keep (`MPL-2.0 AND BSD-2-Clause`). Its PPMd model is a port of the PPMd var.H code libarchive carries
(`archive_ppmd7.c`, by Igor Pavlov after Dmitry Shkarin; public domain).
