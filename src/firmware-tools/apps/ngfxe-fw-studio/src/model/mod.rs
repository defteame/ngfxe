// SPDX-License-Identifier: MPL-2.0

//! The view models: plain Rust, tested without a window. `crate::core` drives them; the page draws what the core sends.
//!
//! - [`explorer`]: the roots, the nodes, the tree, the selection, the requests in flight, the jobs;
//! - [`hexpages`]: the hex view's target and its 64 KiB pages;
//! - [`paths`]: VFS path ancestors, deep links, sizes for people;
//! - [`log`]: the log's tail;
//! - [`recent`]: the recent inputs the native host keeps (never a reveal, a key or a byte of firmware).

pub mod explorer;
pub mod hexpages;
pub mod log;
pub mod paths;
pub mod recent;
