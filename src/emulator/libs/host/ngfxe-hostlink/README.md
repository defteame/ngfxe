<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-hostlink

The phone's cable and air to host tools: TCP and WebSocket endpoints, the TCP-WebSocket bridge, link logs, the virtual
PC, and a frontend's loop around a session's slices. Layer `host-adapters`. `ngfxe run` and the apps' driver both use
it, so the work around a slice is written once.

- `endpoint`, `tcp`, `web`: a far end as a trait, the native TCP port, and the web worker's search for the bridge and
  its WebSocket there.
- `bind`, `guard`, `state`: a port that is this program's alone, a browser's request refused before the phone hears it,
  and what a link is doing, typed.
- `link`, `links`, `log`: one link's frontend half, a session's two links between slices, and `--link-log`.
- `frontend`: the session's guest time, a snapshot's file, the rewind capture, and the session's inputs from files.
- `bridge`: `ngfxe bridge`, which serves web pages' links on loopback only, to ngfxe's own pages and those
  `--allow-origin` names.
- `far`, `virtual_pc`: a link's far end (a tool or the PC, one at a time), and the virtual PC in process.
- `poc`: the push-to-talk link between two sessions (`--poc-link`).

The virtual PC's tests need its feature: `cargo test -p ngfxe-hostlink --features virtual-pc`.

Design: [host links](../../../../../docs/architecture/apps.md#host-links) and
[content install](../../../../../docs/architecture/apps.md#content-install).
