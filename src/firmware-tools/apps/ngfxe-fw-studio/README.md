<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-studio

The firmware studio: a firmware file shown as a tree (a die's regions, a package's members), any node's bytes in a hex
view, and the die checks. Three parts:

- the core (`core::Studio`): turns the studio protocol's commands (`ngfxe_fw_proto::studio`) into calls on its model,
  and the model's state into events for the page, `@ngfxe/fw-studio-ui`;
- the desktop program `ngfxe-fw-studio` (feature `shell`): the page in the system's web view (Tauri 2) over the core
  on its own thread, with the system's dialogs and its own updates (`ngfxe-update`);
- the web modules: `ngfxe_fw_studio` (the core) and `ngfxe_fw_studio_worker` (the engine), each in a web worker.

The studio never parses firmware: every byte and fact comes from the facade's dispatcher (`ngfxe_fw_facade::rpc`).
What a person opens is shown and exported whole, a phone's own data with a label; no line of the log names a phone's
file. `ngfxe-fw-studio PATH[#NODE]` opens a file at a node, `--out FILE` writes a node's bytes without a window, and
`--help` lists the rest.

Run it with `cargo xtask desktop --studio --run`. `cargo xtask desktop --bundle` makes the portable zips, its own
(`ngfxe-fw-studio-windows-x64-portable.zip`) among them; `cargo xtask web` builds the web modules. Tests:
`tests/studio.rs` and `tests/core.rs` on inputs made in code, `tests/real.rs` on real dies and packages (skipped
without them); the page's end-to-end runs are `ngfxe-tests`' `web_studio` and `desktop_studio`.
