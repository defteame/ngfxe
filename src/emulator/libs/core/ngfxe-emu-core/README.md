<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-emu-core

The emulation framework's shared types, which nearly every emulator crate depends on. Layer `emu-framework`,
`no_std`, no floating point. It names no chip
([the chip-names rule](../../../../../docs/architecture/overview.md#chip-names-rule)).

- `time` (`TimeBase`, `ClockDomain`), `sched` (`EventQueue`), `effects` and `ctx` (`Effects`, `Ctx`), `access`, `net`.
- `node`: `Node`, `StepNode`, `NodeRun`, `Processor`, `RunOn`, `Timed`, `DmaEngine`, `DebugPort`; `crossing`
  (`StepCrossing`): what a core's run asks its bus at a step.
- `link`: a node's link port (`PortId`), what crosses a link to another node (`LinkItem`), and the board's links as the
  machine runs them (`Links`); the link kinds are `ngfxe-links`'.
- `visit`: the state visit (`Visit`, `Visitor`), which `ngfxe-emu-state` re-exports with its derive.
- `section`: a model's `Leaf` and the names a node composes from them (`Sections`).
- `surface` (`PhoneIo`: a node's part of the user's surface) and `inspect` (`Inspect`: its debugging views).
- `pins`: the buses a block's pins carry, as transactions a part answers.
- `lle`: what a model holds for LLE mode; `build`: the framework's half of every node crate's builder.
- `fidelity`, `evidence`: a model's rung on the fidelity ladder and the evidence tags its facts carry.

Features: `dsp-lle` compiles the models' LLE-mode code (without it LLE mode is refused); `schema-names` keeps the
field names the snapshot schema writer takes (without it they are compiled out).

Design: [the machine](../../../../../docs/architecture/machine.md).
