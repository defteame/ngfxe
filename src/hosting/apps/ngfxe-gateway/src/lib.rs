// SPDX-License-Identifier: MPL-2.0

//! The hosted gateway: the web phone's fetches under the hosted policy, cross-origin, gated and limited.
//!
//! A page cannot fetch other sites for the phone, so the hosted app's worker posts a `NetRequest`'s canonical bytes
//! (`ngfxe-emu-proto`'s `encode_value`) cross-origin, with credentials, to `/api/internet/v1` on `gw.ngfxe.com` (dev:
//! `gw-dev.ngfxe.com`, both reached through the Cloudflare Tunnel) and gets the `NetAnswer`'s bytes back. The gateway
//! stores no page, cookie or body: only its request lines and an abuser's address, seven days each.
//!
//! The routes, a request's checks in order (each refuses before any later work), the variables, the log and the blocks
//! are in README.md. The fetch is [`HostedClient`]: hyper's client following the desktop fetcher's hops
//! (`ngfxe_host_fetch::plan`) under the hosted policy, the guard checking every hop.
//!
//! The library serves the binary and its tests; its modules are private.

mod admin;
mod blocks;
mod client;
mod config;
mod counts;
mod days;
mod diag;
mod far;
mod gate;
mod gateway;
mod http;
mod intake;
mod limits;
mod log;
mod metrics;
mod relay;
mod server;

pub use admin::health;
pub use client::HostedClient;
pub use config::{BlockKey, Config, Env, RELAY_TCP, Source, admin_default};
pub use days::Days;
pub use diag::{DIAG_MAX, kinds_json};
pub use gate::Gate;
pub use gateway::{Clock, Fetching, Gateway, SystemClock};
pub use limits::{DAY_MS, Key, SITE_WAIT};
pub use log::{Kept, Sink, Stdout};
pub use server::{Server, Spawned};

/// The API's path, of wire version 1 (`ngfxe_emu_proto::gateway`'s, which the app's core asks).
pub const API_V1: &str = ngfxe_emu_proto::gateway::INTERNET_PATH;

/// The wire versions served, newest first: a release that changes the wire serves the previous one too, for one
/// release.
pub(crate) const WIRE: &[u16] = &[ngfxe_emu_proto::gateway::NET_WIRE];

/// The relay's path, of its wire version 1 (`ngfxe_emu_proto::gateway`'s).
pub const RELAY_V1: &str = ngfxe_emu_proto::gateway::RELAY_PATH;

/// The app's opt-in counts' path, of their wire version 1 (`counts`).
pub const COUNTS_V1: &str = "/api/counts/v1";

/// A development build's diagnostics' path, of their wire version 1 (`diag`): served only with `NGFXE_GW_DIAG=on`.
pub const DIAG_V1: &str = "/api/diag/v1";

/// The relay's wire versions served, newest first; `GET`'s status names them when the relay is on (`"relay": [1]`).
pub(crate) const RELAY_WIRE: &[u16] = &[ngfxe_emu_proto::gateway::RELAY_WIRE];

/// `d` in whole milliseconds (`u64::MAX` past them): the clock's, the limits' and the log's times.
pub(crate) fn ms(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// A request's body at most, octets: the largest the machine asks (`ngfxe_ipnet::inet`'s bounds: a URL of 2 KiB, the
/// phone's headers of 1 KiB each, the jar's `Cookie` of 4 KiB, a Post's body of 8 KiB) with room to spare.
pub(crate) const BODY_MAX: usize = 32 * 1024;
