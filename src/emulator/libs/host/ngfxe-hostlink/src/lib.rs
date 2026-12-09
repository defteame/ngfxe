// SPDX-License-Identifier: MPL-2.0

//! The phone's cable and air to host tools: TCP and WebSocket endpoints, the bridge, link logs, the virtual PC, a
//! frontend loop. It is what `--fbus-tcp` and `--ir-tcp` put on the host. The machine's half of a link is
//! `ngfxe-emu-session`'s ([`link`]).
//!
//! The virtual PC in process (`virtual_pc`) is behind the feature `virtual-pc`, off by default. The apps never turn it
//! on: their PC is a separate module (`docs/architecture/apps.md#content-install`; in the browser it stays outside the
//! machine module and its budget), and the far ends lend it the cable ([`far::PcCable`]).

#[cfg(not(target_arch = "wasm32"))]
pub mod bind;
pub mod bridge;
pub mod endpoint;
pub mod far;
pub mod frontend;
#[cfg(not(target_arch = "wasm32"))]
pub mod guard;
pub mod hold;
pub mod link;
pub mod links;
pub mod log;
#[cfg(not(target_arch = "wasm32"))]
pub mod poc;
#[cfg(any(test, target_arch = "wasm32"))]
mod search;
pub mod state;
#[cfg(not(target_arch = "wasm32"))]
pub mod tcp;
#[cfg(feature = "virtual-pc")]
pub mod virtual_pc;
#[cfg(target_arch = "wasm32")]
pub mod web;

pub use endpoint::{Counts, Endpoint, Opens, Polled};
pub use far::{Far, PcCable};
pub use link::HostLink;
pub use links::{Links, SliceAsk, SlicePlan};
pub use state::{LinkState, NoLink};
#[cfg(not(target_arch = "wasm32"))]
pub use tcp::TcpEndpoint;
#[cfg(feature = "virtual-pc")]
pub use virtual_pc::{FarEnd, VirtualPc};
