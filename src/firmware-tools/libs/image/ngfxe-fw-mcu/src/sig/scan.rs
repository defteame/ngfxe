// SPDX-License-Identifier: MPL-2.0

//! The resolver: one pass over the image finds every position whose prefilter tag some variant wants, each candidate
//! is decided by the SHA-256 of its masked window, and the union rule turns hits into values
//! (`docs/formats/signatures.md#resolution`).
//!
//! Exactness: the format's rule emits a start `s` iff `s % stride == 0`, `s + len <= n` and
//! `img[s+k] & mask[k] == pattern[k]` for every `k`. Here `s` is emitted iff the same alignment and bounds hold, the
//! tag of the bytes at `s + anchor_off` equals the variant's (implied by a match: those bytes are fully significant),
//! and `SHA-256(img[s..s+len] & mask)` equals the variant's digest (equivalent to the masked compare, a SHA-256
//! collision aside). The prefilter only ever skips positions that cannot match, so the hit sets are equal; hits are
//! then counted in the format's order (variant by variant, ascending address) through the union accumulator.

use alloc::vec;
use alloc::vec::Vec;

use super::{Kind, PREFILTER_WIDTH, SigResult, SigSet, Status, VALUES_MAX, Variant, masked_digest, tag_of_key};

/// The variants that want each tag, for one prefilter width.
struct Bucket {
    /// The prefilter width (1–3; a `/2` set only ever uses 3).
    width: usize,
    /// A bit per tag: some variant wants it.
    bits: Vec<u64>,
    /// `(tag, sig, variant)`, sorted by tag.
    list: Vec<(u16, usize, usize)>,
}

/// The buckets of the variants of `sigs`.
fn buckets(set: &SigSet, sigs: &[usize]) -> Vec<Bucket> {
    let mut out: Vec<Bucket> = Vec::new();
    for &si in sigs {
        let Some(s) = set.sigs.get(si) else { continue };
        for (vi, v) in s.variants.iter().enumerate() {
            let w = v.prefilter_width();
            if w == 0 {
                continue;
            }
            let idx = match out.iter().position(|b| b.width == w) {
                Some(i) => i,
                None => {
                    out.push(Bucket {
                        width: w,
                        bits: vec![0u64; 1024],
                        list: Vec::new(),
                    });
                    out.len().saturating_sub(1)
                }
            };
            let Some(b) = out.get_mut(idx) else { continue };
            let t = usize::from(v.tag);
            if let Some(word) = b.bits.get_mut(t >> 6) {
                *word |= 1u64 << (t & 63);
            }
            b.list.push((v.tag, si, vi));
        }
    }
    for b in &mut out {
        b.list.sort_unstable();
    }
    out
}

/// Every candidate start per (sig, variant), ascending.
fn candidates(set: &SigSet, sigs: &[usize], img: &[u8]) -> Vec<Vec<Vec<usize>>> {
    let mut out: Vec<Vec<Vec<usize>>> = set.sigs.iter().map(|s| vec![Vec::new(); s.variants.len()]).collect();
    let table = buckets(set, sigs);
    let mut key: u32 = 0;
    for (j, &b) in img.iter().enumerate() {
        key = ((key << 8) | u32::from(b)) & 0x00FF_FFFF;
        for Bucket { width, bits, list } in &table {
            let Some(pos) = j.checked_add(1).and_then(|e| e.checked_sub(*width)) else {
                continue;
            };
            let k = key & (u32::MAX >> (32usize.saturating_sub(8usize.saturating_mul(*width))));
            let t = tag_of_key(k);
            let hit = bits
                .get(usize::from(t) >> 6)
                .is_some_and(|word| word & (1u64 << (t & 63)) != 0);
            if !hit {
                continue;
            }
            let from = list.partition_point(|(tt, _, _)| *tt < t);
            for &(tt, si, vi) in list.get(from..).unwrap_or_default() {
                if tt != t {
                    break;
                }
                let Some(v) = set.sigs.get(si).and_then(|s| s.variants.get(vi)) else {
                    continue;
                };
                let Some(start) = pos.checked_sub(v.anchor.0) else {
                    continue;
                };
                if !start.is_multiple_of(v.isa.stride()) || start.saturating_add(v.len()) > img.len() {
                    continue;
                }
                if let Some(list) = out.get_mut(si).and_then(|s| s.get_mut(vi)) {
                    list.push(start);
                }
            }
        }
    }
    out
}

/// Whether the window at `start` matches `v`: the SHA-256 of the masked window ([`masked_digest`]).
fn matches(v: &Variant, img: &[u8], start: usize) -> bool {
    img.get(start..start.saturating_add(v.len()))
        .is_some_and(|window| masked_digest(window, &v.mask) == v.digest)
}

/// The union-of-variants accumulator.
struct Union {
    values: [u32; VALUES_MAX],
    value_variant: [u8; VALUES_MAX],
    nvalues: usize,
    hits: u32,
    overflow: bool,
}

impl Union {
    fn emit(&mut self, set: &SigSet, kind: Kind, vi: usize, v: &Variant, img: &[u8], off: usize) {
        self.hits = self.hits.wrapping_add(1);
        let val = match kind {
            Kind::Literal => {
                let Some(p) = off.checked_add(usize::from(v.lit_off)) else {
                    return;
                };
                // C: `if (p + 4u > st->nimg) return;` -- the hit counts, no value
                match ngfxe_bytes::endian::be_u32(img, p) {
                    Some(w) => w,
                    None => return,
                }
            }
            Kind::Code => set.flash_base.wrapping_add(off as u32).wrapping_add(v.addend as u32),
        };
        if self.values.get(..self.nvalues).is_some_and(|vs| vs.contains(&val)) {
            return;
        }
        if self.nvalues >= VALUES_MAX {
            self.overflow = true;
            return;
        }
        if let (Some(slot), Some(var)) = (
            self.values.get_mut(self.nvalues),
            self.value_variant.get_mut(self.nvalues),
        ) {
            *slot = val;
            *var = u8::try_from(vi).unwrap_or(u8::MAX);
            self.nvalues = self.nvalues.saturating_add(1);
        }
    }
}

/// Resolves the landmarks `sigs` of `set` over `img`, in the order given.
pub(super) fn resolve(set: &SigSet, sigs: &[usize], img: &[u8]) -> Vec<SigResult> {
    const { assert!(PREFILTER_WIDTH <= 3, "the rolling key holds three bytes") };
    let cands = candidates(set, sigs, img);
    let mut out = Vec::with_capacity(sigs.len());
    for &si in sigs {
        let Some(s) = set.sigs.get(si) else {
            continue;
        };
        let mut u = Union {
            values: [0; VALUES_MAX],
            value_variant: [0; VALUES_MAX],
            nvalues: 0,
            hits: 0,
            overflow: false,
        };
        for (vi, v) in s.variants.iter().enumerate() {
            let starts = cands
                .get(si)
                .and_then(|c| c.get(vi))
                .map(Vec::as_slice)
                .unwrap_or_default();
            for &start in starts {
                if matches(v, img, start) {
                    u.emit(set, s.kind, vi, v, img, start);
                }
            }
        }
        let status = if u.nvalues == 1 && !u.overflow {
            Status::Resolved
        } else if u.nvalues == 0 {
            Status::Miss
        } else {
            Status::Ambiguous
        };
        out.push(SigResult {
            status,
            variant: if status == Status::Resolved {
                u.value_variant[0]
            } else {
                0
            },
            nvalues: u16::try_from(u.nvalues).unwrap_or(u16::MAX),
            hits: u.hits,
            value: if status == Status::Resolved { u.values[0] } else { 0 },
        });
    }
    out
}
