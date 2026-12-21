<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-emu-machine

Runs a phone: the generic machine's step, the horizon its fast paths stop at, sync points and snapshots. Layer
`machine`, `no_std`, under [the generic-machine rule](../../../../../docs/architecture/overview.md#generic-machine-rule).
`ngfxe-assembly` builds the nodes it runs, and the session drives it.

- `Machine`: runs, saves and loads, and reads the user's surface from the nodes.
- `Runner`: the session's side of each cadence (keys, host links, frames, sound).
- `joined`: a board of several nodes, the step node and the others beside it, joined by links.
- `audit`: checks each skip against the work it replaces.

The tests run on the test kit's toy phone (`ngfxe-emu-testkit`), with no firmware; `tests/joined.rs` on two toy nodes
of its own.

Design: [the machine](../../../../../docs/architecture/machine.md).
