<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-emu-state-derive

The procedural macro behind `#[derive(Visit)]`. Layer `emu-framework`. `ngfxe-emu-state` re-exports it, and models use
it from there; that crate's documentation explains the attributes with an example, and its tests cover the macro,
compile-fail cases included.

Design: [sections](../../../../../docs/architecture/machine.md#sections).
