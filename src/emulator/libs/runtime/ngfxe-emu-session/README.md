<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-emu-session

Every frontend's way into the machine: the runtime that opens, runs and commands a phone and gives its
events, frames, audio and snapshots, in the protocol's values. Layer `runtime`: std but host-free (no file, clock,
thread, socket or environment; paths and bytes are data), and `Send`. It reaches a machine only through
`ngfxe-assembly` ([the generic-machine rule](../../../../../docs/architecture/overview.md#generic-machine-rule)). The
crate docs (`src/lib.rs`) list its parts.

`--dsp` takes `hle`, `null`, `lle`, `shadow` (LLE with the HLE predicting beside it) and `replay:FILE`. The features
`tiku`, `dsp-lle`, `xlat-wasm` and `mcu-xlat-wasm` turn on the assembly's.

Design: [the host side](../../../../../docs/architecture/machine.md#the-host-side) and
[options and replay logs](../../../../../docs/architecture/machine.md#options-and-replay-logs).
