<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-device-bench

The emulator's one device-test bench: a model's accesses through the device bracket, the fabrics a test needs, a
block's table held to a register tool's rows, and the state round trip. A `dev` crate, never shipped, on the framework
alone (`ngfxe-emu-core`, `ngfxe-emu-bus`, `ngfxe-emu-state`), so that every model crate's tests can take it without
linking a second copy of a model: the IP blocks', the parts' and the power chip's, the DSP boundary's, the UPP node's,
the network's, the framework's and the trials'.

- `Bench`: a test's context and its recording fabric; each access through the device bracket from the master, space,
  origin and attributes the test sets, at its time and width; strict (no abort) or masked reads; a timed model
  advanced; the refusals counted and the lines kept.
- `Recorder`, `Cmd`, `NullSink`, `NoDevices`: the recording fabric (every raise and lower, in order); a fabric that
  keeps nothing; a bus with no device behind it.
- `tool_access`, `assert_tool_rows`, `assert_rows`: a block's table held to a register tool's rows
  `(offset, name, access code)`.
- `round_trip`, `round_trip_bytes`: a section saved, loaded into its twin and saved again, byte for byte.

A crate's own test helpers stay in its `tests/support/` ([contributing](../../../CONTRIBUTING.md)).
