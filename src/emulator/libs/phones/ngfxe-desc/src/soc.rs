// SPDX-License-Identifier: MPL-2.0

//! The SoC lines' vocabulary (L3, L4): one module per line, named by its slug, with a revision's facts and the
//! attachment points of a node of that line, each with its [`Role`](crate::part::Role).
//!
//! Generic descriptor structs reach these only through enum variants ([`SocFacts`](crate::silicon::SocFacts),
//! [`Attach`](crate::part::Attach)), so no other line's literal carries a line's field (the chip-names rule). A new
//! SoC line is a new module here, a [`SocKind`](crate::silicon::SocKind) variant and a node crate.

pub mod mad;
pub mod omap1;
pub mod rap;
pub mod tiku;
pub mod upp;
pub mod wd2;
