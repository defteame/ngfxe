<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-emu-script

The scripted inputs: the scenario engine and language, key scripts, the FBUS and network host scripts. Layer `runtime`,
`no_std`. Each driver is a host-free value the session's runner calls at its cadence, and reaches the machine only
through a port the session implements, so the crate knows no node and no model
([the generic-machine rule](../../../../../docs/architecture/overview.md#generic-machine-rule)).

- `keys`: key edges and plugs (`--keys`, a session's, a scenario's) and their lines.
- `scenario`: `--scenario`'s `.scn` language and engine, the screen hash, `expect=`.
- `fbus`: the scripted PC on the FBUS cable (`--fbus-send` and its companions), framed with `ngfxe-phonet`.
- `net`: the network's host script (`--sms-in`, `--call-in`, `--hangup`, `--settings-in`, `--position-in`,
  `--time-in`, a session's).
- `uart`: `HostUart`, a phone's serial port seen from outside.

Design: [the step](../../../../../docs/architecture/machine.md#the-step).
