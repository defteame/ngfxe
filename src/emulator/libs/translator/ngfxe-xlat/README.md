<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-xlat

The translator's engine, generic over its guests: guest code becomes one structured IR per block, run by an executor in
place of the interpreter's steps wherever the core is in the state the block assumes. The interpreter stays the
reference and the fallback, and lockstep tests hold every executor to it. Layer `translator`, `no_std`, no `unsafe`; it
depends on no guest and no other ngfxe crate. Its modules are listed in `src/lib.rs`.

The executors are this crate's safe one, `ngfxe-xlat-native` (Cranelift, on the desktop) and `ngfxe-xlat-wasm`
(WebAssembly, in the browser); the front ends are `ngfxe-xlat-c55x` (the Lead3) and `ngfxe-xlat-arm` (the MCU). The
feature `ops` counts the safe executor's operations, for measurements.

## Credits

The run loop's lookup and the soft TLB take the shape of [QEMU](https://www.qemu.org)'s (`lookup_tb_ptr`, its
softmmu): ideas only, no code (QEMU is GPL-2.0).

Design: [the code translator](../../../../../docs/architecture/processors-and-dsp.md#the-code-translator).
