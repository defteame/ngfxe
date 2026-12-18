// SPDX-License-Identifier: MPL-2.0

//! The `nor` section: the attach's state around the die's and the die's array. The codec is written by hand, as the
//! array is saved as the 4 KiB chunks that differ from the die as laid.
//!
//! Saving walks the dirty map (only a chunk it names can differ) and writes a `u32` count, then each differing chunk's
//! `u32` offset and bytes, in address order. Loading lays the die back as laid (erased, then the base), clears the
//! dirty map, then lays and marks each chunk: the die holds exactly what was saved, and the map covers exactly the
//! chunks restored. The base's length and FNV-1a-64 are checked facts, so a restore onto another die is refused.
//!
//! The window's kind, writability and wait states belong to the `space` section (the view's). A load re-derives from
//! the restored die the kinds the attach records, which are what the region table holds at every instruction
//! boundary.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_bus::Stores;
use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{Skip, Visit, Visitor};

use super::attach::NorAttach;
use super::die::{CHUNK, Nor};

/// The `nor` section's version.
pub const STATE_VERSION: u32 = 1;
/// The `nor` section's leaf (`nor` on the UPP node, a flat name its format keeps).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("nor", STATE_VERSION);
/// The die's state version, inside the attach's section.
pub const DIE_STATE_VERSION: u32 = 1;

/// Where a `nor` section has the die's size, and where its array begins: the attach's facts, the part's and the die's
/// state come first, each of a fixed width (`tests/nor_attach.rs` reads a saved section by them).
const SIZE_AT: usize = 176;
const ARRAY_AT: usize = 335;
/// The largest die [`die_of`] takes.
const DIE_MAX: usize = 64 << 20;

/// The die a `nor` section holds, read without a machine: `laid`, the die as the run laid it, erased past its end, with
/// the section's chunks over it. The section is a file's: any bytes are taken.
///
/// # Errors
/// In words: the section is cut short or holds what no save writes, or `laid` is not the die it was saved over.
pub fn die_of(section: &[u8], laid: &[u8]) -> Result<Vec<u8>, String> {
    let cut = || String::from("the flash in it is cut short");
    let long = |at: usize| {
        let b = section.get(at..).and_then(<[u8]>::first_chunk::<8>).ok_or_else(cut)?;
        Ok::<u64, String>(u64::from_le_bytes(*b))
    };
    let size = usize::try_from(long(SIZE_AT)?)
        .ok()
        .filter(|n| *n <= DIE_MAX)
        .ok_or_else(|| String::from("the flash in it is larger than any this reads"))?;
    let laid = laid.get(..size).unwrap_or(laid);
    if long(ARRAY_AT)? != laid.len() as u64 || long(ARRAY_AT + 8)? != ngfxe_digest::fnv::fnv1a64_of(laid) {
        return Err(String::from("it was not taken on this flash image"));
    }
    let mut die = laid.to_vec();
    die.resize(size, 0xFF);
    let (count, mut rest) = section
        .get(ARRAY_AT + 16..)
        .and_then(<[u8]>::split_first_chunk::<4>)
        .ok_or_else(cut)?;
    for _ in 0..u32::from_le_bytes(*count) {
        let (at, after) = rest.split_first_chunk::<4>().ok_or_else(cut)?;
        let at = u32::from_le_bytes(*at) as usize;
        if !at.is_multiple_of(CHUNK) || at >= size {
            return Err(format!("the flash in it has a piece at 0x{at:08X}"));
        }
        let to = &mut die[at..(at + CHUNK).min(size)];
        let (bytes, after) = after.split_at_checked(to.len()).ok_or_else(cut)?;
        to.copy_from_slice(bytes);
        rest = after;
    }
    Ok(die)
}

/// The die without its array: the part as build facts, then the command and operation state, the registers and the
/// counters.
fn visit_die(n: &mut Nor, v: &mut dyn Visitor) {
    let c = n.cfg;
    v.skip(Skip::Wiring); // name
    v.skip(Skip::Wiring); // geom
    v.field("c->geom->total_bytes");
    v.same_u32(c.geom.total_bytes, "the part's size");
    v.field("c->geom->nregions");
    v.same_u32(c.geom.nregions, "the part's sector regions");
    v.field("c->cmdset");
    v.fact(c.cmdset as u64, "the part's command set");
    v.field("c->jedec.mfr");
    v.fact(u64::from(c.jedec.mfr), "the part's manufacturer id (--flash-id)");
    v.field("c->jedec.dev");
    v.fact(u64::from(c.jedec.dev), "the part's device id (--flash-id)");
    v.field("c->jedec.ext");
    v.fact(u64::from(c.jedec.ext), "the part's extended id (--flash-id)");
    v.field("c->rcr_reset");
    v.fact(u64::from(c.rcr_reset), "the part's RCR reset value");
    v.field("c->t_program");
    v.fact(c.t_program, "the part's program time (--nor-instant)");
    v.field("c->t_erase");
    v.fact(c.t_erase, "the part's erase time (--nor-instant)");
    v.field("c->t_erase_small");
    v.fact(c.t_erase_small, "the part's small-sector erase time");
    v.field("c->t_suspend");
    v.fact(c.t_suspend, "the part's suspend latency");
    v.skip(Skip::Wiring); // mem
    v.field("n->mem_bytes");
    v.fact(n.mem_bytes() as u64, "the die's size");
    // The dirty map is the array visit's: a load rebuilds it from the chunks it restores.
    v.skip(Skip::Derived); // dirty
    v.skip(Skip::Derived); // dirty_ok
    v.field("n->unlock");
    v.u8(&mut n.unlock);
    v.field("n->pending");
    v.u8(&mut n.pending);
    v.field("n->mode");
    v.enum_bits(&mut n.mode, 4);
    v.field("n->op");
    v.enum_bits(&mut n.op, 4);
    v.field("n->op_off");
    v.u32(&mut n.op_off);
    v.field("n->op_sector_base");
    v.u32(&mut n.op_sector_base);
    v.field("n->op_sector_bytes");
    v.u32(&mut n.op_sector_bytes);
    v.field("n->op_expect");
    v.u16(&mut n.op_expect);
    v.field("n->buf_left");
    v.u16(&mut n.buf_left);
    v.field("n->busy_until");
    v.u64(&mut n.busy_until);
    v.field("n->suspended");
    v.bool(&mut n.suspended);
    v.field("n->suspend_at");
    v.u64(&mut n.suspend_at);
    v.field("n->erase_left");
    v.u64(&mut n.erase_left);
    v.field("n->op_failed");
    v.bool(&mut n.op_failed);
    v.field("n->dq6");
    v.u8(&mut n.dq6);
    v.field("n->dq2");
    v.u8(&mut n.dq2);
    v.field("n->sr");
    v.u16(&mut n.sr);
    v.field("n->fault");
    v.enum_bits(&mut n.fault, 4);
    v.field("n->rcr");
    v.u16(&mut n.rcr);
    v.field("n->cfgreg_word");
    v.u32(&mut n.cfgreg_word);
    v.field("n->n_cfgreg_writes");
    v.u32(&mut n.n_cfgreg_writes);
    v.field("n->burst_configured");
    v.bool(&mut n.burst_configured);
    v.field("n->n_program");
    v.u64(&mut n.n_program);
    v.field("n->n_erase");
    v.u64(&mut n.n_erase);
    v.field("n->n_suspend");
    v.u64(&mut n.n_suspend);
    v.field("n->n_resume");
    v.u64(&mut n.n_resume);
    v.field("n->n_reset");
    v.u64(&mut n.n_reset);
    v.field("n->n_suspend_late");
    v.u64(&mut n.n_suspend_late);
    v.field("n->t_busy_program");
    v.u64(&mut n.t_busy_program);
    v.field("n->t_busy_erase");
    v.u64(&mut n.t_busy_erase);
    v.field("n->n_bad_width");
    v.u64(&mut n.n_bad_width);
    v.field("n->n_ignored_cmd");
    v.u64(&mut n.n_ignored_cmd);
    v.skip(Skip::Wiring); // plane_id
    v.skip(Skip::Wiring); // plane_cfi
}

/// The banks' read modes, where each has its own: after everything else, so that the sections of the other parts and
/// the places [`die_of`] reads at stay as they are.
fn visit_bank_modes(n: &mut Nor, v: &mut dyn Visitor) {
    if n.has_bank_modes() {
        v.field("n->bank_modes");
        v.u64(&mut n.bank_modes);
    }
}

/// The array as the chunks that differ from `base` (`base_bytes` of it; the rest, or all of it without a base, erased
/// 0xFF). `base_fnv` is the base's FNV-1a-64 when its holder keeps it.
fn visit_array(
    n: &Nor,
    stores: &mut Stores,
    base: Option<&[u8]>,
    base_bytes: usize,
    base_fnv: Option<u64>,
    v: &mut dyn Visitor,
) {
    if !v.ok() {
        return;
    }
    let fnv = base_fnv.unwrap_or_else(|| n.base_fnv(base, base_bytes));
    let base_bytes = base_bytes.min(n.mem_bytes());
    // The base is what the run laid; a restore onto another base is refused.
    v.field("(u64)base_bytes");
    v.same_u64(base_bytes as u64, "the die as laid (its length)");
    v.field("fnv");
    v.same_u64(fnv, "the die as laid");
    let mem_bytes = n.mem_bytes();
    let store = n.store();
    if !v.loading() {
        // Only a chunk the dirty map names can differ; the rest equal the base and are not read.
        let mut at: Vec<u32> = Vec::new();
        let mut off = 0;
        while off < mem_bytes {
            if n.chunk_dirty(stores, off / CHUNK) {
                let len = (mem_bytes - off).min(CHUNK);
                if n.chunk_differs(stores, base, base_bytes, off, len) {
                    at.push(off as u32);
                }
            }
            off += CHUNK;
        }
        let mut count = at.len() as u32;
        v.field("count");
        v.u32(&mut count);
        for &o in &at {
            if !v.ok() {
                break;
            }
            let mut oo = o;
            v.field("o");
            v.u32(&mut oo);
            let len = (mem_bytes - o as usize).min(CHUNK);
            v.field("n->mem + o");
            v.bytes(&mut stores.bytes_mut(store)[o as usize..o as usize + len]);
        }
        return;
    }
    let mut count = 0u32;
    v.field("count");
    v.u32(&mut count);
    if !v.ok() {
        return;
    }
    // The die as laid, clean; then the chunks, each dirty from here.
    {
        let m = stores.bytes_mut(store);
        m.fill(0xFF);
        if let Some(b) = base
            && base_bytes != 0
        {
            m[..base_bytes].copy_from_slice(&b[..base_bytes]);
        }
    }
    if let Some(d) = stores.dirty_mut(store) {
        d.clear();
    }
    let mut i = 0;
    while i < count && v.ok() {
        let mut o = 0u32;
        v.field("o");
        v.u32(&mut o);
        if !v.ok() {
            return;
        }
        if !(o as usize).is_multiple_of(CHUNK) || o as usize >= mem_bytes {
            v.fail(ResultCode::ErrFormat, format!("a die chunk at 0x{o:08X}"));
            return;
        }
        let len = (mem_bytes - o as usize).min(CHUNK);
        n.mark_written(stores, o as usize, len);
        v.field("n->mem + o");
        v.bytes(&mut stores.bytes_mut(store)[o as usize..o as usize + len]);
        i += 1;
    }
}

/// The die alone, its state then its array against a base whose FNV the visit works out (the device test's die round
/// trip).
#[derive(Debug)]
pub struct NorDieSection<'a> {
    /// The die.
    pub nor: &'a mut Nor,
    /// The arena holding its array.
    pub stores: &'a mut Stores,
    /// The die as laid; `None`: erased.
    pub base: Option<&'a [u8]>,
    /// The base's length.
    pub base_bytes: usize,
}

impl Visit for NorDieSection<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        visit_die(self.nor, v);
        visit_array(self.nor, self.stores, self.base, self.base_bytes, None, v);
        visit_bank_modes(self.nor, v);
    }
}

/// The `nor` section of a machine: the attach, its die and the die's array.
#[derive(Debug)]
pub struct NorSection<'a> {
    /// The attach.
    pub att: &'a mut NorAttach,
    /// The arena holding the die.
    pub stores: &'a mut Stores,
}

impl Visit for NorSection<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let a = &mut *self.att;
        let c = a.cfg;
        // The die's visit checks the part; these check the window.
        v.skip(Skip::Derived); // cfg.nor
        v.field("c->cmdset_explicit");
        v.fact(u64::from(c.cmdset_explicit), "whether the command set was forced");
        v.field("c->base");
        v.fact(u64::from(c.base), "the flash window");
        v.field("c->size");
        v.fact(u64::from(c.size), "the flash window's size");
        v.field("c->alias_base");
        v.fact(u64::from(c.alias_base), "the raw alias window");
        v.field("c->exec_ok");
        v.fact(u64::from(c.exec_ok), "whether the flash executes");
        v.field("c->widths");
        v.fact(u64::from(c.widths), "the flash window's access widths");
        v.skip(Skip::Wiring); // region_name
        v.skip(Skip::Wiring); // alias_name
        let ws = |t: [[u8; 2]; 2]| [t[0][0], t[0][1], t[1][0], t[1][1]];
        v.field("c->ws_async");
        v.fact_bytes(&ws(c.ws_async), "the asynchronous wait states");
        v.field("c->ws_burst");
        v.fact_bytes(&ws(c.ws_burst), "the burst wait states");
        v.field("c->burst_at_reset");
        v.fact(u64::from(c.burst_at_reset), "whether the die bursts from reset");
        v.skip(Skip::Wiring); // image
        v.field("c->image_bytes");
        v.fact(c.image_bytes as u64, "the die image's length");

        visit_die(&mut a.nor, v);
        v.skip(Skip::Derived); // image_fnv
        v.skip(Skip::Derived); // image_fnv_known
        visit_array(
            &a.nor,
            self.stores,
            a.image.as_deref(),
            c.image_bytes,
            Some(a.image_fnv),
            v,
        );

        v.skip(Skip::Wiring); // dev
        v.skip(Skip::Wiring); // space
        v.skip(Skip::Wiring); // region
        v.skip(Skip::Wiring); // alias
        v.field("a->fast_reads");
        v.fact(u64::from(a.fast_reads), "whether array reads take the fast path");
        v.field("a->burst_ws_installed");
        v.bool(&mut a.burst_ws_installed);
        v.field("a->n_read");
        v.u64(&mut a.n_read);
        v.field("a->n_write");
        v.u64(&mut a.n_write);
        v.field("a->n_peek");
        v.u64(&mut a.n_peek);
        v.field("a->n_kind_flips");
        v.u64(&mut a.n_kind_flips);
        v.field("a->n_array_reads_via_device");
        v.u64(&mut a.n_array_reads_via_device);
        v.field("a->n_burst_enable");
        v.u64(&mut a.n_burst_enable);
        v.field("a->n_ws_installs");
        v.u64(&mut a.n_ws_installs);
        v.field("a->n_probe_writes");
        v.u64(&mut a.n_probe_writes);
        v.field("a->n_access_burst_timed");
        v.u64(&mut a.n_access_burst_timed);
        v.field("a->burst_enabled_at_access");
        v.u64(&mut a.burst_enabled_at_access);
        v.field("a->burst_enabled_at_tick");
        v.u64(&mut a.burst_enabled_at_tick);
        visit_bank_modes(&mut a.nor, v);
        if v.loading() && v.ok() {
            // What the view's regions hold at every instruction boundary (the `space` section restores them).
            let want = a.want_kind();
            a.kind_region = want;
            a.kind_alias = want;
        }
    }
}
