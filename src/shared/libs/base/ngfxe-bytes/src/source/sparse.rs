// SPDX-License-Identifier: MPL-2.0

//! [`Sparse`]: extents of data in a space of `fill`: a flattened flash space, a sector image, a die.
//! A byte that no extent covers reads as `fill` and is reported as a hole, so "never written" stays distinct from
//! "written `0xFF`": a decrypt and the die hash depend on the difference.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ops::Range;

use crate::{Cost, DriveCtx, Extent, IoError, ReadAt, Source};

/// One run of data: `range` of the space reads `src` from `src_off`. `seg` names the record or segment it came from
/// (provenance); `Sparse` never reads it.
#[derive(Clone)]
pub struct SparseExtent {
    /// Where the run lies in the space.
    pub range: Range<u64>,
    /// The bytes.
    pub src: Source,
    /// Where `range.start` is in `src`.
    pub src_off: u64,
    /// The segment (record) index, for provenance.
    pub seg: u32,
}

impl core::fmt::Debug for SparseExtent {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SparseExtent")
            .field("range", &self.range)
            .field("src_off", &self.src_off)
            .field("seg", &self.seg)
            .finish_non_exhaustive()
    }
}

/// A space of `len` bytes: the extents' data where they lie, `fill` elsewhere.
#[derive(Clone, Debug)]
pub struct Sparse {
    extents: Box<[SparseExtent]>,
    fill: u8,
    len: u64,
}

impl Sparse {
    /// A space of `len` bytes over `extents`, which must be sorted, non-overlapping, non-empty, inside the space and
    /// inside their sources. Overlaps are resolved before a `Sparse` is built (the address space's overlap policy);
    /// this type never decides precedence.
    ///
    /// # Errors
    /// [`IoError::UnexpectedEof`] naming the first extent that breaks a rule.
    pub fn new(extents: Vec<SparseExtent>, fill: u8, len: u64) -> Result<Self, IoError> {
        let mut prev_end = 0u64;
        for e in &extents {
            let n = e.range.end.saturating_sub(e.range.start);
            let src_end = e.src_off.checked_add(n);
            let bad = e.range.start >= e.range.end
                || e.range.start < prev_end
                || e.range.end > len
                || src_end.is_none_or(|end| end > e.src.len());
            if bad {
                return Err(IoError::UnexpectedEof {
                    offset: e.range.start,
                    wanted: n,
                    len,
                });
            }
            prev_end = e.range.end;
        }
        Ok(Sparse {
            extents: extents.into_boxed_slice(),
            fill,
            len,
        })
    }

    /// The index of the first extent that ends after `off`.
    fn first_after(&self, off: u64) -> usize {
        self.extents.partition_point(|e| e.range.end <= off)
    }
}

impl ReadAt for Sparse {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        if off >= self.len {
            return Ok(0);
        }
        let n = usize::try_from(self.len.saturating_sub(off)).map_or(buf.len(), |room| room.min(buf.len()));
        let Some(out) = buf.get_mut(..n) else {
            return Ok(0);
        };
        out.fill(self.fill);
        let end = off.saturating_add(n as u64);
        for e in self.extents.get(self.first_after(off)..).unwrap_or_default() {
            if e.range.start >= end {
                break;
            }
            let from = e.range.start.max(off);
            let to = e.range.end.min(end);
            let (Ok(a), Ok(b)) = (
                usize::try_from(from.saturating_sub(off)),
                usize::try_from(to.saturating_sub(off)),
            ) else {
                continue;
            };
            if let Some(dst) = out.get_mut(a..b) {
                e.src
                    .read_exact_at(e.src_off.saturating_add(from.saturating_sub(e.range.start)), dst)?;
            }
        }
        Ok(n)
    }

    fn cost(&self) -> Cost {
        self.extents.iter().map(|e| e.src.cost()).max().unwrap_or(Cost::Memory)
    }

    /// Adjacent extents coalesce into one data run (the trait's "maximal run of one kind"); a gap is a hole up to the
    /// next extent or the end.
    fn extent_at(&self, off: u64) -> Extent {
        if off >= self.len {
            return Extent::Data { end: self.len };
        }
        let i = self.first_after(off);
        match self.extents.get(i) {
            Some(e) if e.range.start <= off => {
                let mut end = e.range.end;
                for next in self.extents.get(i.saturating_add(1)..).unwrap_or_default() {
                    if next.range.start != end {
                        break;
                    }
                    end = next.range.end;
                }
                Extent::Data { end }
            }
            Some(e) => Extent::Hole {
                end: e.range.start,
                fill: self.fill,
            },
            None => Extent::Hole {
                end: self.len,
                fill: self.fill,
            },
        }
    }

    fn drive(&self, upto: u64, cx: &dyn DriveCtx) -> Result<(), IoError> {
        for e in self.extents.iter() {
            if e.range.start >= upto {
                break;
            }
            let need = upto.min(e.range.end).saturating_sub(e.range.start);
            e.src.drive(e.src_off.saturating_add(need), cx)?;
        }
        Ok(())
    }
}
