// SPDX-License-Identifier: MPL-2.0

//! DCT-3 FIASCO block streams (`phoenix.fiasco`): the flash files of the DCT-3 installers (the MCU image `….xx0` and
//! the language packs `….xxa`…), in zips, WinZip and Wise self-extractors and Freeman packages alike.
//!
//! ```text
//! block   0x0B ‖ address u24be ‖ dchk ‖ length u24be ‖ hchk ‖ data[length]
//!         hchk = ones(bytes +1..+7)   (the one's complement of their byte sum; FiascoBlockSum)
//!         dchk = twos(data)           (the two's complement of the data's byte sum)
//! ```
//!
//! It is the DCT-4 `0x14` record with a three-byte address: the length is u24 big-endian at `+5` and the header is nine
//! bytes (measured on 1,040 + 904 blocks; the nokia-dct3-emulator firmware manager's `u16le` at `+5` is wrong, hidden
//! by every block being `0x2000` bytes). The walk reads blocks back to back and must land exactly on the end of the
//! file (`ChainToEof`); a byte that is not `0x0B` at a block boundary stops it with its offset (`FLS0003`), never a
//! scan for the next block. A header sum that fails stops the walk too (its length cannot be trusted, `FLS1001`); a
//! data sum that fails is recorded and the walk goes on (`FLS1002`).
//!
//! Assembly (`@flash`): every block at `address − 0x200000` (the DCT-3 MCU's flash base), fill `0xFF`, holes kept.
//! Offset 0 of the view is flash offset 0 whatever the file's lowest address, so the version window of an MCU file sits
//! at `0x1FC` of the view and a language pack keeps its own address. A file whose lowest address is above the flash
//! base also has the `@window` view, the same bytes from that address on (a DCT-4 `@flash:cpu`'s convention): a
//! language pack's `PPM\0` header then sits at offset 0, where `ppm.window` reads it. A stream is a run of blocks whose
//! addresses continue each other; one file holds one or more (040 blocks in 12 streams inside one Freeman payload).
//! Blocks that overlap an earlier one are reported (`FLS0005`) and hidden.
//!
//! Measured on the DCT-3 corpus: 1,590 FIASCO files and 142,117 blocks; every block of every file is `0x2000` bytes but
//! the last of a stream, 1,586 files are one stream, and every header and data sum passes but one data sum inside a
//! damaged download, which its container already flags.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::be_u24;
use ngfxe_bytes::{Source, Sparse, SparseExtent};
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource};
use ngfxe_fw_core::facet::FacetSet;
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit, ViewContent, ViewDesc};
use ngfxe_fw_core::read::{bad, bad_magic};
use ngfxe_fw_core::{Check, CheckKind, Diagnostic, Error, FormatId, Gap, OpCtx, Outcome, Span, Verdict};

use crate::format::whole_node;
use crate::sum::{ones, twos};

/// `phoenix.fiasco`.
pub const FIASCO: FormatId = FormatId::new("phoenix.fiasco");
/// The block tag.
pub const TAG: u8 = 0x0B;
/// The block header's length.
pub const HEADER_LEN: usize = 9;
/// The CPU address of flash offset 0 (the DCT-3 MCU's flash base).
pub const FLASH_BASE: u32 = 0x0020_0000;
/// The erased-flash fill.
pub const FILL: u8 = 0xFF;
/// The most blocks walked (a 16 MiB flash in 0x2000-byte blocks is 2,048).
const BLOCKS_MAX: usize = 1 << 20;

/// One block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// Where the block starts in the file.
    pub at: u64,
    /// The flash address of its data.
    pub address: u32,
    /// The data's length.
    pub len: u32,
    /// `FiascoBlockSum` over the header (`hchk`).
    pub header_ok: bool,
    /// `FiascoBlockSum` over the data (`dchk`).
    pub data_ok: bool,
}

impl Block {
    /// Where the data starts in the file.
    #[must_use]
    pub fn data_at(&self) -> u64 {
        self.at.saturating_add(HEADER_LEN as u64)
    }

    /// The flash addresses the data covers.
    #[must_use]
    pub fn addresses(&self) -> Range<u64> {
        let a = u64::from(self.address);
        a..a.saturating_add(u64::from(self.len))
    }
}

/// A run of blocks whose addresses continue each other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    /// The first block's index.
    pub first: usize,
    /// The number of blocks.
    pub blocks: usize,
    /// The flash addresses it covers.
    pub addresses: Range<u64>,
}

/// Why a walk stopped before the end of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// A byte that is not `0x0B` at a block boundary.
    NotABlock,
    /// A header sum that fails.
    HeaderSum,
    /// A block that runs past the end of the file.
    Truncated,
}

/// A walked FIASCO file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fiasco {
    /// The blocks, in file order.
    pub blocks: Vec<Block>,
    /// The streams, in file order.
    pub streams: Vec<Stream>,
    /// Where the walk ended.
    pub end: u64,
    /// Why it stopped short of the end of the file, if it did.
    pub stop: Option<Stop>,
    /// Blocks hidden because they overlap an earlier block.
    pub overlaps: Vec<usize>,
}

/// The flash addresses the blocks walked so far cover: disjoint intervals, adjacent ones merged, so a check costs a
/// logarithm of the intervals whatever the block count (a hostile file of a million blocks stays linear-log).
#[derive(Default)]
struct Covered(BTreeMap<u64, u64>);

impl Covered {
    fn overlaps(&self, r: &Range<u64>) -> bool {
        if r.is_empty() {
            return false;
        }
        let before = self
            .0
            .range(..=r.start)
            .next_back()
            .is_some_and(|(_, &end)| end > r.start);
        let after = self.0.range(r.start..).next().is_some_and(|(&start, _)| start < r.end);
        before || after
    }

    fn insert(&mut self, r: &Range<u64>) {
        if r.is_empty() {
            return;
        }
        let (mut start, mut end) = (r.start, r.end);
        if let Some((&s, &e)) = self.0.range(..=start).next_back()
            && e == start
        {
            start = s;
            self.0.remove(&s);
        }
        if let Some(&e) = self.0.get(&end) {
            self.0.remove(&end);
            end = e;
        }
        self.0.insert(start, end);
    }
}

/// The block header at the start of `b`: `(address, dchk, length, hchk)`, when `b` holds nine bytes and starts with
/// the tag.
#[must_use]
pub fn block_header(b: &[u8]) -> Option<(u32, u8, u32, u8)> {
    let h: &[u8; HEADER_LEN] = b.get(..HEADER_LEN)?.try_into().ok()?;
    if h[0] != TAG {
        return None;
    }
    Some((be_u24(h, 1)?, h[4], be_u24(h, 5)?, h[8]))
}

/// Whether the header sum of the block header at the start of `b` holds.
#[must_use]
pub fn header_sum_ok(b: &[u8]) -> bool {
    match (b.get(1..8), b.get(8)) {
        (Some(body), Some(&hchk)) => ones(body) == hchk,
        _ => false,
    }
}

impl Fiasco {
    /// Walks the blocks of `data`, checking both sums of each.
    ///
    /// # Errors
    /// `Error::Format` when the file does not start with a valid block (tag and header sum); `Error::Limit` for more
    /// than a million blocks.
    pub fn parse(data: &[u8]) -> Result<Fiasco, Error> {
        if block_header(data).is_none() || !header_sum_ok(data) {
            return Err(bad_magic(FIASCO, 0));
        }
        let total = data.len() as u64;
        let mut blocks: Vec<Block> = Vec::new();
        let mut streams: Vec<Stream> = Vec::new();
        let mut overlaps = Vec::new();
        let mut covered = Covered::default();
        let mut at = 0u64;
        let mut stop = None;
        while at < total {
            let off = usize::try_from(at).map_err(|_| Error::Internal)?;
            let rest = data.get(off..).unwrap_or_default();
            let Some((address, dchk, len, _)) = block_header(rest) else {
                stop = Some(if rest.first() == Some(&TAG) {
                    Stop::Truncated
                } else {
                    Stop::NotABlock
                });
                break;
            };
            if !header_sum_ok(rest) {
                stop = Some(Stop::HeaderSum);
                break;
            }
            let data_end = HEADER_LEN.checked_add(usize::try_from(len).map_err(|_| Error::Internal)?);
            let Some(payload) = data_end.and_then(|e| rest.get(HEADER_LEN..e)) else {
                stop = Some(Stop::Truncated);
                break;
            };
            if blocks.len() >= BLOCKS_MAX {
                return Err(Error::Limit {
                    what: "FIASCO blocks",
                    limit: BLOCKS_MAX as u64,
                    needed: (BLOCKS_MAX as u64).saturating_add(1),
                });
            }
            let block = Block {
                at,
                address,
                len,
                header_ok: true,
                data_ok: twos(payload) == dchk,
            };
            let range = block.addresses();
            if covered.overlaps(&range) {
                overlaps.push(blocks.len());
            } else {
                covered.insert(&range);
            }
            match streams.last_mut() {
                Some(s) if s.addresses.end == range.start => {
                    s.blocks = s.blocks.saturating_add(1);
                    s.addresses.end = range.end;
                }
                _ => streams.push(Stream {
                    first: blocks.len(),
                    blocks: 1,
                    addresses: range,
                }),
            }
            blocks.push(block);
            at = at.saturating_add(HEADER_LEN as u64).saturating_add(u64::from(len));
        }
        Ok(Fiasco {
            blocks,
            streams,
            end: at.min(total),
            stop,
            overlaps,
        })
    }

    /// Whether the walk consumed the whole file.
    #[must_use]
    pub fn to_eof(&self) -> bool {
        self.stop.is_none()
    }

    /// The number of blocks whose data sum fails.
    #[must_use]
    pub fn bad_data(&self) -> usize {
        self.blocks.iter().filter(|b| !b.data_ok).count()
    }

    /// The flash offsets (address − [`FLASH_BASE`]) the blocks cover, as `(lowest, end)`; `None` for no block or a
    /// block below the flash base.
    #[must_use]
    pub fn flash_extent(&self) -> Option<Range<u64>> {
        let base = u64::from(FLASH_BASE);
        let lo = self.blocks.iter().map(|b| u64::from(b.address)).min()?;
        let hi = self.blocks.iter().map(|b| b.addresses().end).max()?;
        Some(lo.checked_sub(base)?..hi.checked_sub(base)?)
    }

    /// The assembled flash image over `file` (the FIASCO file's bytes): offset 0 = flash offset 0 (address
    /// `0x200000`), every block at `address − 0x200000`, fill `0xFF`, overlapping blocks hidden.
    ///
    /// # Errors
    /// `Error::Format` when a block lies below the flash base; what building the sparse source fails with.
    pub fn flash(&self, file: &Source) -> Result<Source, Error> {
        let extent = self
            .flash_extent()
            .ok_or_else(|| bad(FIASCO, 0, "block address below the flash base"))?;
        let base = u64::from(FLASH_BASE);
        let mut extents: Vec<SparseExtent> = Vec::with_capacity(self.blocks.len());
        for (i, b) in self.blocks.iter().enumerate() {
            if b.len == 0 || self.overlaps.contains(&i) {
                continue;
            }
            let r = b.addresses();
            extents.push(SparseExtent {
                range: r.start.saturating_sub(base)..r.end.saturating_sub(base),
                src: file.clone(),
                src_off: b.data_at(),
                seg: u32::try_from(i).unwrap_or(u32::MAX),
            });
        }
        extents.sort_by_key(|e| e.range.start);
        Ok(Arc::new(Sparse::new(extents, FILL, extent.end).map_err(Error::from)?))
    }

    /// The assembled bytes from the lowest address written (offset 0 = that address), fill `0xFF`.
    ///
    /// # Errors
    /// As [`Fiasco::flash`].
    pub fn window(&self, file: &Source) -> Result<Source, Error> {
        let extent = self
            .flash_extent()
            .ok_or_else(|| bad(FIASCO, 0, "block address below the flash base"))?;
        let flash = self.flash(file)?;
        Ok(Arc::new(ngfxe_bytes::Window::new(
            flash,
            extent.start,
            extent.end.saturating_sub(extent.start),
        )?))
    }
}

/// An opened FIASCO file: no entries, one `@flash` view.
pub struct FiascoContainer {
    src: Source,
    walk: Fiasco,
    views: Vec<ViewDesc>,
    checks: Vec<Check>,
    diags: Vec<Diagnostic>,
}

impl core::fmt::Debug for FiascoContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FiascoContainer")
            .field("blocks", &self.walk.blocks.len())
            .field("streams", &self.walk.streams.len())
            .field("stop", &self.walk.stop)
            .finish_non_exhaustive()
    }
}

impl FiascoContainer {
    /// Opens the FIASCO file in `src`.
    ///
    /// # Errors
    /// As [`Fiasco::parse`]; `Error::Limit` above the node limit.
    pub fn open(src: &Source, ctx: &OpCtx<'_>) -> Result<FiascoContainer, Error> {
        let data = whole_node(src, ctx.limits.node_bytes)?;
        let walk = Fiasco::parse(&data)?;
        let mut diags = Vec::new();
        let mut checks = Vec::new();
        let bad = walk.bad_data();
        let mut header = Check::new(
            CheckKind::FiascoBlockSum,
            if walk.stop == Some(Stop::HeaderSum) {
                Verdict::Fail
            } else {
                Verdict::Pass
            },
        );
        header.span = Some(Span::here(0..walk.end));
        checks.push(header);
        checks.push(Check::new(
            CheckKind::FiascoBlockSum,
            if bad == 0 { Verdict::Pass } else { Verdict::Fail },
        ));
        checks.push(Check::new(
            CheckKind::ChainToEof,
            if walk.to_eof() { Verdict::Pass } else { Verdict::Fail },
        ));
        if bad > 0 {
            diags.push(codes::FLS1002.diag(format!("{bad} FIASCO blocks fail their data sum")));
        }
        match walk.stop {
            Some(Stop::HeaderSum) => {
                diags.push(codes::FLS1001.diag(format!("the block at {:#x} fails its header sum", walk.end)));
            }
            Some(Stop::NotABlock) => {
                diags.push(codes::FLS0003.diag(format!("no FIASCO block at {:#x}: the walk stops", walk.end)));
            }
            Some(Stop::Truncated) => {
                diags.push(codes::FLS0004.diag(format!("the block at {:#x} runs past the end", walk.end)));
            }
            None => {}
        }
        if !walk.overlaps.is_empty() {
            diags.push(codes::FLS0005.diag(format!(
                "{} blocks overlap an earlier block (hidden)",
                walk.overlaps.len()
            )));
        }
        let mut views = Vec::new();
        if let Some(extent) = walk.flash_extent() {
            views.push(ViewDesc {
                name: "flash",
                arg: None,
                facets: FacetSet::EMPTY,
            });
            if extent.start > 0 {
                views.push(ViewDesc {
                    name: "window",
                    arg: None,
                    facets: FacetSet::EMPTY,
                });
            }
        }
        Ok(FiascoContainer {
            src: src.clone(),
            walk,
            views,
            checks,
            diags,
        })
    }

    /// The walk.
    #[must_use]
    pub fn walk(&self) -> &Fiasco {
        &self.walk
    }
}

impl Container for FiascoContainer {
    fn entries(&self) -> &[Entry] {
        &[]
    }

    fn open_entry(&self, _i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        Err(Error::NotFound)
    }

    fn views(&self) -> &[ViewDesc] {
        &self.views
    }

    fn open_view(&self, i: usize, _arg: Option<&str>, _ctx: &OpCtx<'_>) -> Result<ViewContent, Error> {
        let source = match self.views.get(i).map(|v| v.name) {
            Some("flash") => self.walk.flash(&self.src)?,
            Some("window") => self.walk.window(&self.src)?,
            _ => return Err(Error::NotFound),
        };
        Ok(ViewContent {
            source: Some(EntrySource::Bytes(source)),
            origin: EntryOrigin::Assembled { parts: Vec::new() },
            container: None,
        })
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }

    fn outcome(&self) -> Outcome {
        match self.walk.stop {
            None if self.walk.bad_data() == 0 => Outcome::Supported,
            None => Outcome::Partial {
                missing: alloc::vec![Gap {
                    what: "blocks whose data sum fails (damaged)".into(),
                }],
            },
            Some(_) => Outcome::Partial {
                missing: alloc::vec![Gap {
                    what: "the block walk stops before the end of the file".into(),
                }],
            },
        }
    }
}

/// The `phoenix.fiasco` format: a first block whose tag and header sum hold, and whose data sum holds when the probe
/// window has its data.
#[derive(Clone, Copy, Debug, Default)]
pub struct FiascoFormat;

impl Format for FiascoFormat {
    fn id(&self) -> FormatId {
        FIASCO
    }

    fn priority(&self) -> i16 {
        10
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        let Some((address, dchk, len, _)) = block_header(p.head) else {
            return;
        };
        if !header_sum_ok(p.head) || address < FLASH_BASE {
            return;
        }
        let end = HEADER_LEN.saturating_add(usize::try_from(len).unwrap_or(usize::MAX));
        match p.head.get(HEADER_LEN..end) {
            Some(data) if twos(data) == dchk => out.push(
                Candidate::new(FIASCO, 85, ProbeFit::Exact)
                    .because("a FIASCO block: tag 0x0B, header and data sums", Some(0..end as u64)),
            ),
            Some(_) => {}
            None if end as u64 > p.len => out.push(
                Candidate::new(FIASCO, 40, ProbeFit::Truncated)
                    .because("a FIASCO block header past the end", Some(0..HEADER_LEN as u64)),
            ),
            None => out.push(
                Candidate::new(FIASCO, 60, ProbeFit::Plausible)
                    .because("a FIASCO block header (tag and header sum)", Some(0..HEADER_LEN as u64)),
            ),
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        Ok(Box::new(FiascoContainer::open(src, ctx)?))
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{Fiasco, Stop, block_header, header_sum_ok};
    use crate::sum::{ones, twos};

    fn block(address: u32, data: &[u8]) -> Vec<u8> {
        let mut h = alloc::vec![0x0B];
        h.extend_from_slice(&address.to_be_bytes()[1..]);
        h.push(twos(data));
        h.extend_from_slice(&(data.len() as u32).to_be_bytes()[1..]);
        h.push(ones(&h[1..8]));
        h.extend_from_slice(data);
        h
    }

    #[test]
    fn blocks_walk_streams_and_stops() {
        let mut f = block(0x20_0000, &[1u8; 0x20]);
        f.extend(block(0x20_0020, &[2u8; 0x10]));
        f.extend(block(0x34_0000, &[3u8; 8]));
        assert_eq!(block_header(&f), Some((0x20_0000, twos(&[1u8; 0x20]), 0x20, f[8])));
        assert!(header_sum_ok(&f));
        let w = Fiasco::parse(&f).unwrap();
        assert_eq!((w.blocks.len(), w.streams.len(), w.stop), (3, 2, None));
        assert_eq!(w.streams[0].addresses, 0x20_0000..0x20_0030);
        assert_eq!(w.flash_extent(), Some(0..0x14_0008));
        let mut junk = f.clone();
        junk.push(0x55);
        assert_eq!(Fiasco::parse(&junk).unwrap().stop, Some(Stop::NotABlock));
        let mut cut = f.clone();
        cut.truncate(f.len() - 2);
        assert_eq!(Fiasco::parse(&cut).unwrap().stop, Some(Stop::Truncated));
        let mut bad_data = f.clone();
        bad_data[12] ^= 1;
        let w = Fiasco::parse(&bad_data).unwrap();
        assert_eq!((w.bad_data(), w.stop), (1, None));
        assert!(Fiasco::parse(&[0x0B, 0, 0]).is_err());
    }
}
