// SPDX-License-Identifier: MPL-2.0

//! The `space` section, version 1.
//!
//! The region list is the build's and must match: the region count and each region's base, size, widths,
//! executability and alias delta are build facts (compared, never restored). A region's kind, writability and wait
//! states are state (a device changes them while the machine runs: the NOR's window flips between array and command
//! kind). Each RAM region's contents follow its attributes, flagged in the stream (`has`) so a reader needs no model to
//! find them. On load the flag is the snapshot's: a region the snapshot holds as RAM must have a backing here. Then the
//! space's counters and the whole 16-entry unmapped-window table, empty entries included.

use alloc::format;

use ngfxe_emu_core::{Fact, ResultCode, Skip, Visit, Visitor};

use crate::order::{Be32, ByteOrder};
use crate::store::Stores;
use crate::view::{MAX_REGIONS, View, kind};

/// The `space` section's version.
pub const SPACE_STATE_VERSION: u32 = 1;
/// The `space` section's leaf, from which the node whose map it is composes the name.
pub const SPACE_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("space", SPACE_STATE_VERSION);

/// A view and its stores, visited as the `space` section: the same bytes whatever the view's order (RAM contents are
/// the stores' bytes).
#[derive(Debug)]
pub struct SpaceState<'a, B: ByteOrder = Be32> {
    /// The view.
    pub view: &'a mut View<B>,
    /// The stores its RAM regions live in.
    pub stores: &'a mut Stores,
}

impl<B: ByteOrder> Visit for SpaceState<'_, B> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let sp = &mut *self.view;
        v.field("sp->nregions");
        v.fact(u64::from(sp.nregions), "the number of regions");
        let n = usize::from(sp.nregions).min(MAX_REGIONS);
        let mut i = 0;
        while i < n && v.ok() {
            let r = &mut sp.region[i];
            v.field("r->base");
            v.fact(u64::from(r.base), "a region's base");
            v.field("r->size");
            v.fact(u64::from(r.size), "a region's size");
            v.field("r->kind");
            v.u8(&mut r.kind.0);
            v.field("r->widths");
            v.fact(u64::from(r.widths), "a region's access widths");
            v.field("r->exec_ok");
            v.fact(u64::from(r.exec_ok), "whether a region executes");
            v.field("r->writable");
            v.bool(&mut r.writable);
            v.skip(Skip::Wiring); // notify, backing, dev
            let mut ws = [r.ws[0][0], r.ws[0][1], r.ws[1][0], r.ws[1][1]];
            v.field("r->ws");
            v.bytes(&mut ws);
            if v.ok() {
                r.ws = [[ws[0], ws[1]], [ws[2], ws[3]]];
            }
            v.field("r->alias_delta");
            v.fact(r.alias_delta.fact_bits(), "a region's alias offset");
            v.skip(Skip::Wiring); // name
            // The contents of RAM, by the kind just visited, flagged in the stream so a reader needs no model.
            let mut has = r.kind == kind::RAM && r.backing.is_some();
            v.field("has");
            v.bool(&mut has);
            if has && r.backing.is_none() {
                let why = format!(
                    "region {} holds RAM in the snapshot and has no backing here",
                    name_or_q(r.name)
                );
                v.fail(ResultCode::ErrMismatch, why);
                return;
            }
            if has && let Some(b) = r.backing {
                let size = r.size as usize;
                let start = b.offset as usize;
                match self.stores.bytes_mut(b.store).get_mut(start..start + size) {
                    Some(bytes) => {
                        v.field("r->backing");
                        v.bytes(bytes);
                        if v.loading() && v.ok() {
                            self.stores.mark_dirty(b.store, b.offset, r.size);
                        }
                    }
                    None => {
                        let why = format!("region {}'s backing is outside its store", name_or_q(r.name));
                        v.fail(ResultCode::ErrState, why);
                        return;
                    }
                }
            }
            i += 1;
        }
        v.skip(Skip::Unused); // regions past nregions
        v.skip(Skip::Wiring); // page, fine_of, nfine, fine: the decode, from the list; the sentinel
        let c = &mut sp.counters;
        v.field("sp->n_reads");
        v.u64(&mut c.n_reads);
        v.field("sp->n_writes");
        v.u64(&mut c.n_writes);
        v.field("sp->n_unmapped");
        v.u64(&mut c.n_unmapped);
        v.field("sp->n_width_violations");
        v.u64(&mut c.n_width_violations);
        for s in sp.unmapped.iter_mut() {
            v.field("sp->unmapped[k].window");
            v.u32(&mut s.window);
            v.field("sp->unmapped[k].first_addr");
            v.u32(&mut s.first_addr);
            v.field("sp->unmapped[k].first_pc");
            v.u32(&mut s.first_pc);
            v.field("sp->unmapped[k].n_read");
            v.u64(&mut s.n_read);
            v.field("sp->unmapped[k].n_write");
            v.u64(&mut s.n_write);
        }
        v.field("sp->n_unmapped_sites");
        v.u32(&mut sp.n_unmapped_sites);
        v.field("sp->n_unmapped_sites_dropped");
        v.u32(&mut sp.n_unmapped_sites_dropped);
        if v.loading() && v.ok() && sp.n_unmapped_sites as usize > sp.unmapped.len() {
            // refused, never trusted: the count indexes the table
            let why = format!(
                "{}: {} unmapped sites; the table holds 16",
                v.section(),
                sp.n_unmapped_sites
            );
            v.fail(ResultCode::ErrFormat, why);
        }
        v.skip(Skip::Wiring); // mmio_obs, bus_fault and their users
    }
}

const fn name_or_q(name: &'static str) -> &'static str {
    if name.is_empty() { "?" } else { name }
}
