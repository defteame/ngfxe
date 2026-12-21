<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-assembly

Builds a machine from a resolved board: the node, the parts at their attachment points, the links. Layer `assembly`,
`no_std`; it is the session's only way to a machine ([the generic-machine rule](../../../../../docs/architecture/overview.md#generic-machine-rule)). The
session's opener identifies the image, resolves the board and lays the media first; this crate reads no image.

`assemble(Request)` computes the identities, builds the node through the dispatch on `SocKind`, runs the flash check
at reset, reads the board's surface and puts the node on a stepped `Machine`. What a build prints comes back as data,
and a refusal as an `AssemblyError`. The crate docs list the other items.

Each node crate is a feature (`node-upp`, `node-tiku`), and a family's feature (`upp`, the default; `tiku`) bundles its
boards' node crates. `dsp-lle` and the translators' features (`xlat-native`, `xlat-wasm`, `mcu-xlat-wasm`) turn on the
node crates' halves. With no family the crate still builds and refuses every board (`AssemblyError::NoNodeCrate`).
`joined`, off by default, is for boards of several nodes: the machine holds the step node and, in the place of each node
the request declares absent, one that does nothing.

## Credits

`tests/boards_assemble.rs`, which builds every registered board's machine on blank media, is the idea of
[MAME](https://www.mamedev.org)'s `-validate` (GPL-2.0-or-later): the idea only, no code.

Design: [one phone run, end to end](../../../../../docs/architecture/overview.md#one-phone-run-end-to-end) and
[an option, from flag to node](../../../../../docs/architecture/machine.md#an-option-from-flag-to-node).
