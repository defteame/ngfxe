// SPDX-License-Identifier: MPL-2.0

//! Where the hosts keep their phones (`docs/architecture/apps.md#the-apps-crates`): one tree of files named by relative
//! `/`-separated paths, laid out by [`layout`]. The web core keeps it in the origin's storage (OPFS through its
//! synchronous handles, else IndexedDB, else memory) through `ngfxe-app-shell`'s `storage::Storage`; the desktop keeps
//! the same layout in a folder through `std::fs` (the shell's `native::folders`).

pub mod layout;
