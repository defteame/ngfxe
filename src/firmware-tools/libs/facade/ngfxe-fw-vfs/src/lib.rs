// SPDX-License-Identifier: MPL-2.0

//! Sessions over firmware inputs: node arena, path grammar, views, registry execution, caches, layouts.
//!
//! `std`, host-free: it touches no file, clock or thread itself; its spill store arrives in [`HostServices`], and
//! extraction writes through a per-operation sink.
//!
//! - [`Session`]: the node arena (ids monotonic, never reused, stale ids → `InvalidArg`); lazy interpretation: probe
//!   (64 KiB head and tail), rank (confidence, priority, registration order; `REG0001` for ties within fw-core's
//!   `AMBIGUITY_WINDOW`), open (at most three candidates from fw-core's `OPEN_THRESHOLD` up, `REG0002` per failure),
//!   the depth limit and ancestor-loop detection; children (views, then entries) created only when listed or resolved;
//!   container and set views; each node's provenance ([`Origin`]); `close`.
//! - [`path`]: the path grammar, parsing and canonical rendering.
//! - [`Registry`]: explicit, ordered registration of formats and set formats.
//! - [`materialize`]: progressive streams ([`Materialized`](materialize::Materialized)) and InstallShield files
//!   ([`ChunkIndexed`](materialize::ChunkIndexed)).
//! - [`SafePath`] and [`Session::extract`]: sanitisation and extraction (layout `Tree` or `Flat`).
//! - [`host`]: the spill store's traits and their host-free default.

#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]
#![cfg_attr(
    target_arch = "wasm32",
    expect(
        clippy::arc_with_non_send_sync,
        reason = "one pointer type on both targets; browser handles are !Send"
    )
)]

pub mod extract;
pub mod host;
pub mod materialize;
pub mod node;
pub mod path;
pub mod registry;
pub mod safe_path;
mod session;

pub use extract::{BundleFile, BundleManifest, BundleSkip, ExtractLayout, ExtractOpts, ExtractSink, SinkWriter};
pub use host::{HostServices, SpillExtent, SpillStore};
pub use node::{ChildPage, Node, NodeInfo, NodeKind, Origin};
pub use path::NodePath;
pub use registry::{Registry, RegistryBuilder};
pub use safe_path::SafePath;
pub use session::{Config, PROBE_WINDOW, Session};
