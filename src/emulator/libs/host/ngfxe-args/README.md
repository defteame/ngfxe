<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-args

The session options as `ngfxe run`'s command-line arguments: every flag becomes one `SessionOptions` field. Layer
`host-adapters`, though it touches nothing of the host; `ngfxe-cli` flattens it into `ngfxe run`.

- `native`: `ngfxe run`'s flags, a clap derive (`SessionArgs`). The flag reference,
  [`docs/reference/cli-flag-map.md`](../../../../../docs/reference/cli-flag-map.md), is generated from it by
  `cargo xtask gen flag-map`.
- `values`: the value grammars, with numbers read as the MSVC runtime reads them.

`tests/flags.rs` keeps the reference current, and `tests/roundtrip.rs` checks that options rendered as a command line
parse back to themselves.

Design: [the command line](../../../../../docs/guide/running-ngfxe.md#the-command-line).
