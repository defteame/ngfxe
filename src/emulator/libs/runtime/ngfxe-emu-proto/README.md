<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-emu-proto

The session protocol: the values a frontend or host exchanges with a session without linking a machine. Layer `proto`,
`no_std`. The crate's docs describe the data plane and the replay log's formats.

- `options`: `SessionOptions`, every option of a run; `Default` is a run with no flag.
- `api`: the session's commands, events and report, and the replay log's header and records.
- `payload`, `common`, `relay`: the data they carry, and the relay's rules as a host keeps them.
- `factory`: the factory's revision and stamp schema, and its die cache's layout.
- `plane`: PCM chunks a page's audio worklet reads without a decoder.
- `testing` (feature `testing`): seeded values of every API type for the round-trip tests.

Design: [options and replay logs](../../../../../docs/architecture/machine.md#options-and-replay-logs).
