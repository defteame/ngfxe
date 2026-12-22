<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-xlat-native

The translator's desktop executor: blocks of the engine's IR (`ngfxe-xlat`) compiled with Cranelift into the process at
run time and run under the guest's dispatcher. Layer `translator`, native targets only; the UPP node uses it for both
guests in native builds (the command line, the desktop app), and the tests run the test kit's toy guest on it.

- `lower`: one Cranelift function a block, which by construction touches only the register file and the frame at its
  fields' offsets, the guest's memory through its lowering, and the trampolines.
- `Native` (`jit`): the module the blocks are compiled into, on the machine's thread or on compiler threads, the call
  and the trampolines. `NativeOptions`: the executor's settings (Cranelift, the write log, fields in memory, chaining,
  threads, the hot count, the code arena, huge pages).
- `CodeArena` (`arena`): where the blocks' code lies, sealed by default (no page writable and executable at once).
- `host`: how new code reaches the processor's other cores, asked before the first block.

A host that does not let the process run code it wrote is known at once (`Native::new` makes a small function and runs
it) and gives its reason; the phone is then interpreted. A block refused later is interpreted too.

`jit`, `arena` and `host` are the crate's `unsafe` modules, each listed with its reason in `repo-policy.toml`;
`lower`'s module documentation holds the safety argument the call of a block's code rests on.

Design: [the code translator](../../../../../docs/architecture/processors-and-dsp.md#the-code-translator).
