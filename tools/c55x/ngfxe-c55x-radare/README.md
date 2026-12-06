<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-c55x-radare

The Lead3 decoder against a stock radare2, run as a separate program: every instruction start of each tested build's
DSP code put in a category (exact agreement by canonical rules, a known gap of radare2's, or a class to triage against
the manual). A `dev` program, never shipped (native only), kept apart from the N-version reference, which must never
reach the product's decoder, and from xtask, which links no decoder.

`cargo xtask dsp r2-compare [--build B]... [--examples N] [--keep DIR] [--synthetic N]` runs it, and the long tier runs
`--gate`. It reads the code the descent reaches and the linear sweep (`ngfxe-fw-analyze`), and with `--synthetic`
seeded samples of every row from the decoder's own encoder. Without radare2 or a die it skips loudly. radare2's output
is tool output over firmware bytes: the report prints counts and first examples, nothing is written into the repository,
and `--keep DIR` must lie outside every git tree.

## Credits

[radare2](https://github.com/radareorg/radare2) (LGPL-3.0) is found as `NGFXE_ORACLE_R2`, else `radare2` or `r2` on
`PATH`, and run stock as a separate program; it is never vendored or linked, and its readings are facts only [R].
