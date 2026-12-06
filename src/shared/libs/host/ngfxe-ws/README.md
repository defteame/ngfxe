<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-ws

The WebSocket protocol's server side ([RFC 6455](https://www.rfc-editor.org/rfc/rfc6455)): the handshake's accept key,
a client's frames checked and joined with no I/O of their own, a blocking reader over them, and the frames a server
writes. A host-free `std` library of the `host-services` layer, so the bridge (`ngfxe-hostlink`) and the gateway's
relay speak one implementation: the bridge reads through `recv` at 1 MiB a message, and the gateway runs the core over
its socket's buffer at 32 KiB a message. A client's side (`read_frame`, `client_frame`) serves the tests and
`cargo xtask gateway probe-relay`. The crate docs describe the parts.

It is written here rather than taken from `tungstenite`, which would add `sha1` 0.10, `rand` and more to the build.
