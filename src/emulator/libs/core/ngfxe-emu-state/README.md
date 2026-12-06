<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-emu-state

Machine state: the visitors that save, load and hash a model, the section registry, the D4SN snapshot file, the rewind
ring, and `#[derive(Visit)]`. Layer `emu-framework`, `no_std`. Every model with state implements `Visit`, and the
machine and the session save phones through it.

- `visitors`, `registry`, `d4sn`: a model's bytes, a machine's sections, the snapshot file (versions 2, 3 and 4).
- `rewind`: whole-machine captures kept in memory.
- `schema`, `diff`: what each byte of a snapshot is, and two snapshots compared, naming the field of each difference.

The tests cover the derive (with compile-fail cases), the primitives, the registry's and the file's refusals, the
schema writer and the rewind ring.

Design: [state and saves](../../../../../docs/architecture/machine.md#state-and-saves).
