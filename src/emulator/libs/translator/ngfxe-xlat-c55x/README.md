<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-xlat-c55x

The translator's C55x front end: the Lead3 core's own pre-decoded bundles turned into the engine's IR (`ngfxe-xlat`)
one block at a time, held to the interpreter by the lockstep test (`ngfxe-tests`' `xlat_lockstep`). Layer
`translator`, `no_std`, no `unsafe`; the UPP node runs it in LLE mode, whose speed rests on it.

The crate docs list its parts: the guest ABI for the Lead3, the front end, the content-keyed cache, the dispatcher and
the wire for blocks made on another worker.

Design: [the code translator](../../../../../docs/architecture/processors-and-dsp.md#the-code-translator).
