// SPDX-License-Identifier: MPL-2.0

//! The operator's gateway's content rules: what a 2003 phone's browser gets from today's web. A pure library: the
//! upstream response and the phone's profile in, the phone's octets out. It uses no host, clock or randomness, so the
//! same response gives the same octets natively and in wasm.
//!
//! Two settings (`--net content=`): `adapted` ([`for_phone`], the default) and `served` ([`as_served`]: the site's
//! octets and type; only a WML deck is compiled for a WSP browser). Both take the browser's [`Profile`] and the
//! [`Upstream`] response and return an [`Answer`].
//!
//! `no_std` + `alloc`.

#![no_std]

extern crate alloc;

pub use adapt::{FILE_TOO_LARGE, for_phone};
pub use boundary::{APP_ACCEPT, Answer, Markup, PAGE_BUDGET, Profile, Upstream, accepts, is_app, notice};
pub use served::as_served;

mod adapt;
mod boundary;
mod build;
pub mod charset;
pub mod doc;
pub mod entity;
mod fit;
mod html;
pub mod image;
mod page;
pub mod render;
mod served;
pub mod url;
mod wml;
pub mod xml;
