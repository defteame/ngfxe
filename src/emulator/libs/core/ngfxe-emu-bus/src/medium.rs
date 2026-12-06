// SPDX-License-Identifier: MPL-2.0

//! The `medium` section, version 1: a medium no view maps (a NAND behind its adapter, a card behind its host), one of
//! the node's stores saved whole, one section per instance (`medium.nand`: the leaf `medium`, its slot the instance).
//! A medium a view maps (the NOR in its window) is saved with the view's RAM in the `space` section
//! ([`crate::SpaceState`]).
//!
//! Its length is a build fact (compared, never restored), then its bytes. A load marks the whole store dirty, as the
//! `space` section marks a RAM region it loads.

use alloc::format;

use ngfxe_emu_core::{ResultCode, Visit, Visitor};

use ngfxe_emu_core::StoreId;

use crate::store::Stores;

/// The `medium` section's version.
pub const MEDIUM_STATE_VERSION: u32 = 1;
/// The `medium` section's leaf; the node composes the name with the medium's slot as instance (`medium.nand`).
pub const MEDIUM_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("medium", MEDIUM_STATE_VERSION);

/// One store of the node's arena, visited as a `medium` section: its length, then its bytes.
#[derive(Debug)]
pub struct MediumState<'a> {
    /// The node's stores.
    pub stores: &'a mut Stores,
    /// The medium's store.
    pub store: StoreId,
}

impl Visit for MediumState<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let len = self.stores.bytes(self.store).len();
        v.field("medium.len");
        v.fact(len as u64, "a medium's length");
        if !v.ok() {
            return;
        }
        v.field("medium.bytes");
        v.bytes(self.stores.bytes_mut(self.store));
        if v.loading() && v.ok() {
            let Ok(n) = u32::try_from(len) else {
                v.fail(
                    ResultCode::ErrState,
                    format!("{}: a medium of {len} bytes is past a 32-bit dirty map", v.section()),
                );
                return;
            };
            self.stores.mark_dirty(self.store, 0, n);
        }
    }
}
