<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-emu-spec

The session options' parsers: the options judged late from their spellings, the C runtime's number syntax, a step
count, the `--dsp` request, and the refusal they answer with. Layer `spec`, `no_std`, host-free. Parsing a spelling
needs no machine, so the argument parser (`ngfxe-args`) and the scripts use these without the session; the session
judges the same spellings with the same functions and re-exports these modules.

- `spec`: the options judged after the image is read (`--keys`, `--adc`, `--battery`, `--sim`, `--fold-at`, the panel
  and camera, a listen address).
- `cnum`: the C runtime's number syntax as MSVC's runtime reads it, measured (`ngfxe-bytes`' parser, re-exported).
- `count`: a step count as a person writes one (`250M`, `1.5G`, `0x100`), exact.
- `dsp`: `DspRequest`, `--dsp`'s value.
- `OpenError`: why an open refuses.

Design: [errors, layer by layer](../../../../../docs/architecture/overview.md#errors).
