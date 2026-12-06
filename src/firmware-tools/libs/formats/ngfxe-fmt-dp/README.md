<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fmt-dp

Data package semantics: what a package's files mean once its installer is unpacked, down to the files the emulator's
factory takes for one variant and the timings of its flash sequence. A `fw-formats` library (`no_std`, no I/O:
callers hand in bytes and file names). A CDMA NFP header's password is never kept.

`resolve` is the variant resolver, a pure function of the two INI manifests and the product folder's names; `ini` and
`xml` are a lenient INI reader and a small bounded XML reader. The tests build their inputs in code; `tests/corpus.rs`
checks every real `.dpc` and one product's variants where the corpus is.
