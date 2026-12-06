<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-vfs

Sessions over firmware inputs: a tree of nodes opened lazily from a root file and addressed by paths
(`installer.exe!/@overlay!/Disk1/…`). A `fw-runtime` library (`std`, host-free: no file, clock or thread of its own);
the facade's `Session` wraps it with the default registry of formats, and `ngfxe-fw-host` implements its spill store.
Its tests (`tests/session.rs`, `tests/shared.rs`) define an archive format and a set format of their own.
