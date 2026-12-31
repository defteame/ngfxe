<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-xlat-wasm

The translator's browser executor: the engine's IR (`ngfxe-xlat`) lowered to WebAssembly modules generated at run time,
the only code generation a browser allows, compiled by the browser's own engine, instantiated against the core's own
memory and called through its function table. Layer `translator`, `no_std`; in LLE mode the UPP node uses it in the
web core for both guests, the DSP and the MCU (the flags `dsp.xlat` and `mcu.xlat`, `?xlat=off` and `?mcuxlat=off` to
interpret), and the bench and the lab run it in Node and in a browser.

- `lower`: one wasm function a block, for the browser engines' baseline and optimising tiers, and the module's ABI.
- `exec`: `WasmExec`, batches of blocks into modules, blocks waiting for their module, hot chains in one function, or
  links followed from any function into any other.
- `maker`, `maker_hook`: the blocks made on a second worker, as the job, the maker's side and the answer.
- `js`: `JsHost`, the browser engine's compiler, this module's memory and table, the call; with the trampolines'
  context, the crate's one `unsafe` module, listed in `repo-policy.toml`.

## Credits

Generating wasm at run time over the core's own memory and function table follows [v86](https://github.com/copy/v86)'s
pattern (BSD-2-Clause): the idea only, no code.

Design: [the code translator](../../../../../docs/architecture/processors-and-dsp.md#the-code-translator).
