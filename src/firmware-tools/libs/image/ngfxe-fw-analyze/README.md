<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-analyze

The Lead3 DSP's program in a DCT-4 image analysed: recursive descent, coverage, the port and MMR census, the call graph
and the jump and function tables; TIKU's two DSP programs classed. A `fw-runtime` library (`std`, host-free) over
`ngfxe-fw-mcu`'s DSP image and `ngfxe-isa-c55x`'s decoder; `ngfxe-fw mcu dsp --census` prints its report, and
`ngfxe-tests`' trials `dsp_image` and `dsp_tables` check it on real dies.

The tests run on DSP programs assembled in code (`tests/c55x.rs`, `tests/tiku.rs`).

## The earlier analysis

An earlier, unpublished analysis of the DSP image had three rules this crate keeps, so its numbers can be reconciled
with that analysis's:

- its flow classifier, `Rules::EARLIER`: no parallel pairs (a label counts from the end of its own instruction),
  `BCC L8, src RELOP K8` not followed, `RESET` falling through; the crate's own rules are `Rules::LEAD3`;
- its port resolution, which the census follows: an AR-indirect port is the value of the last `MOV #K16, ARn` before
  the access in address order, forgotten at every branch, call, return and undecoded site;
- its code and data classes, which `c55x::coverage` uses: per KiB of flash, code where over 5 % was reached, or where at
  least three relative branches with targets within 1 KiB were tested and at least 90 % landed on an instruction the
  linear decode starts; data where at least three were tested and under 60 % landed; unclear otherwise.
