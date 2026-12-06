// SPDX-License-Identifier: MPL-2.0

//! The host-free source kinds. `ChunkIndexed` and `Materialized` decode or spill, so they live in the tools' VFS.

mod concat;
mod memory;
mod sparse;
mod unreadable;
mod window;

pub use concat::Concat;
pub use memory::Memory;
pub use sparse::{Sparse, SparseExtent};
pub use unreadable::Unreadable;
pub use window::Window;
