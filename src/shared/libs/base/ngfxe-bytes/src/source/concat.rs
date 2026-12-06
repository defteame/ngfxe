// SPDX-License-Identifier: MPL-2.0

//! [`Concat`]: byte ranges of several sources read as one: an InstallShield file split across
//! volumes, a multi-volume set's member. Never copies; a read that spans a part boundary is split, `extent_at` is
//! forwarded to the part holding the offset.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ops::Range;

use crate::{Cost, DriveCtx, Extent, IoError, ReadAt, Source};

/// Parts `(source, range)` in order; offset 0 of the concatenation is `parts[0].1.start` of `parts[0].0`.
#[derive(Clone)]
pub struct Concat {
    parts: Box<[(Source, Range<u64>)]>,
    /// `starts[i]` = the offset where part `i` begins in the concatenation (prefix sums).
    starts: Box<[u64]>,
    len: u64,
}

impl core::fmt::Debug for Concat {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Concat")
            .field("parts", &self.parts.len())
            .field("len", &self.len)
            .finish_non_exhaustive()
    }
}

impl Concat {
    /// The concatenation of `parts`; each range must lie inside its source.
    ///
    /// # Errors
    /// [`IoError::UnexpectedEof`] for a range outside its source or a reversed range; [`IoError::LimitExceeded`]
    /// when the total length overflows `u64`.
    pub fn new(parts: Vec<(Source, Range<u64>)>) -> Result<Self, IoError> {
        let mut starts = Vec::with_capacity(parts.len());
        let mut len: u64 = 0;
        for (src, r) in &parts {
            if r.start > r.end || r.end > src.len() {
                return Err(IoError::UnexpectedEof {
                    offset: r.start,
                    wanted: r.end.saturating_sub(r.start),
                    len: src.len(),
                });
            }
            starts.push(len);
            len = len
                .checked_add(r.end.saturating_sub(r.start))
                .ok_or(IoError::LimitExceeded {
                    what: "concat.len",
                    limit: u64::MAX,
                })?;
        }
        Ok(Concat {
            parts: parts.into_boxed_slice(),
            starts: starts.into_boxed_slice(),
            len,
        })
    }

    /// The part holding `off` (the last part starting at or before it, skipping empty parts), with its start.
    fn part_at(&self, off: u64) -> Option<(usize, u64)> {
        if off >= self.len {
            return None;
        }
        let i = self.starts.partition_point(|&s| s <= off).checked_sub(1)?;
        // an empty part shares its start with the next one; partition_point already chose the last of them
        Some((i, *self.starts.get(i)?))
    }
}

impl ReadAt for Concat {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let mut done = 0usize;
        let mut at = off;
        while done < buf.len() {
            let Some((i, start)) = self.part_at(at) else {
                break;
            };
            let Some((src, r)) = self.parts.get(i) else {
                break;
            };
            let within = at.saturating_sub(start);
            let room = r.end.saturating_sub(r.start).saturating_sub(within);
            let want = usize::try_from(room).map_or(buf.len().saturating_sub(done), |room| {
                room.min(buf.len().saturating_sub(done))
            });
            let Some(dst) = buf.get_mut(done..done.saturating_add(want)) else {
                break;
            };
            src.read_exact_at(r.start.saturating_add(within), dst)?;
            done = done.saturating_add(want);
            at = at.saturating_add(want as u64);
        }
        Ok(done)
    }

    fn cost(&self) -> Cost {
        self.parts.iter().map(|(s, _)| s.cost()).max().unwrap_or(Cost::Memory)
    }

    fn extent_at(&self, off: u64) -> Extent {
        let Some((i, start)) = self.part_at(off) else {
            return Extent::Data { end: self.len };
        };
        let Some((src, r)) = self.parts.get(i) else {
            return Extent::Data { end: self.len };
        };
        let part_end = start.saturating_add(r.end.saturating_sub(r.start));
        let map = |e: u64| start.saturating_add(e.min(r.end).saturating_sub(r.start)).min(part_end);
        match src.extent_at(r.start.saturating_add(off.saturating_sub(start))) {
            Extent::Data { end } => Extent::Data { end: map(end) },
            Extent::Hole { end, fill } => Extent::Hole { end: map(end), fill },
        }
    }

    fn drive(&self, upto: u64, cx: &dyn DriveCtx) -> Result<(), IoError> {
        let upto = upto.min(self.len);
        for ((src, r), &start) in self.parts.iter().zip(self.starts.iter()) {
            if start >= upto {
                break;
            }
            let need = upto.saturating_sub(start).min(r.end.saturating_sub(r.start));
            src.drive(r.start.saturating_add(need), cx)?;
        }
        Ok(())
    }
}
