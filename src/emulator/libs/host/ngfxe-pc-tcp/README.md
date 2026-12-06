<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-pc-tcp

A socket shell over `ngfxe-pc`'s engines: the PC at the far end of the phone's cable and air, on a TCP connection and
the wall clock (`--fbus-tcp`, `--ir-tcp`). Layer `host-adapters`: it may touch sockets and the clock. The protocols
themselves live in `ngfxe-pc`, sans-IO.

- `wire`: the TCP connection and the wall clock the peers' timeouts run on.
- `drive`: an engine given a wire and its clock.
- `fbus`, `irda`: the FBUS and IrDA peers (gnokii's and Gammu's request sequences, receiving and pushing over IrOBEX).

The real gnokii and Gammu run against an emulated phone as separate programs, in their Docker kit
(`cargo xtask phonetools`).

Design: [host links](../../../../../docs/architecture/apps.md#host-links).
