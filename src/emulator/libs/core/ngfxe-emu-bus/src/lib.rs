// SPDX-License-Identifier: MPL-2.0

//! Stores, per-master views in each master's byte order, page tables, the Device trait, register tables, faults, write
//! watches.
//!
//! A node holds one [`View`] per master over shared [`Stores`]. A view's byte order is its type ([`Be32`] by default,
//! [`Le`] where its node names it), so masters of both orders reach one store's bytes, each in its own order
//! ([`order`]); a word-addressed master (the Lead3) reaches them through byte views ([`words`]). A device changes a
//! view only through an effect (`BusChange`, applied at the drain), and every change bumps the view's generation. A
//! DMA engine reaches the bus through a [`MasterPort`] that stamps its master on every access.
//!
//! The hot path allocates nothing and dispatches nothing through `dyn`: [`Bus`] is generic over the node's
//! [`DeviceSet`] (a `match` on a [`DevId`]), its [`BusObserver`] (inlined away with [`NoObserver`]) and its views'
//! [`ByteOrder`].

#![no_std]

extern crate alloc;

pub mod bus;
pub mod device;
pub mod lanes;
pub mod medium;
pub mod order;
pub mod regfile;
pub mod state;
pub mod store;
pub mod view;
pub mod words;

pub use bus::{Bus, BusObserver, MasterPort, NoObserver};
pub use device::{BusFault, BusFaultKind, DevId, Device, DeviceSet};
pub use medium::{MEDIUM_SECTION, MEDIUM_STATE_VERSION, MediumState};
pub use order::{Be32, ByteOrder, Le, Order, crossed};
pub use regfile::{Contract, RegRead, RegRow, RegSpec, RegTable, RegWrite, Slot};
// the fidelity ladder, for `Device::FIDELITY` and a register row's rung
pub use ngfxe_emu_core::{Fidelity, Rung};
pub use state::{SPACE_SECTION, SPACE_STATE_VERSION, SpaceState};
pub use store::{ARENA_ALIGN, Arena, ArenaError, DirtyMap, Store, Stores, StoresExcept, WatchHit};
pub use view::{
    AddError, Backing, DECODE_SPAN, DecodeGeometry, MAX_REGIONS, Region, SENTINEL, SpaceCounters, UnmappedReport,
    UnmappedSite, View, kind, widths,
};
pub use words::{Side, WordWindow};
