// SPDX-License-Identifier: MPL-2.0

//! Records → address spaces: never one image, a space per kind of record, each a sparse run list flattened with fill
//! `0xFF` (erased NOR, and the value the DCT-4 firmware branches on in the 56-byte hole at `+0x2C`; `decr.c` and
//! `dct4.js` fill `0x00` and differ from the reference there). Holes stay holes; nothing is concatenated across a gap.
//!
//! | space | from | placement |
//! |---|---|---|
//! | `Cpu` | `0x14` | the absolute address; offset 0 of the view is the lowest address written |
//! | `MassMemory(dev)` | `0x2E` | sorted by the sector field: `sector × 512` when every step satisfies `Δ × 512 ≥ previous length`, else bytes when `Δ ≥ previous length`, else file order with a diagnostic (concatenating in file order garbles files after the first clusters) |
//! | `Bt(k)` | `0x20` | group *k*'s chunks concatenated; a group opens at `0x21`/`0x26` (after its `0x25`) and is checked against their length and LE32 XOR (`BtLenXor`) |
//! | `Disk28(id)` | `0x28` | partition *id*'s op-1 payloads concatenated in file order; op 2/4 are erase operations with no bytes |
//! | `Bb5Dev(asic)` | `0x54` | the address, in the space of the block's ASIC (its first device byte) |
//!
//! Records of one file ascend and never overlap: an overlap is reported (`FLS0005`) and the later record (by address,
//! then file order) is hidden whole; overlaps *across* files are the die assembler's business.

use alloc::format;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

use ngfxe_bytes::{Source, Sparse, SparseExtent};
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::{Diagnostic, Error, Span};

use crate::record::{Body, Record};
use crate::sum::Xor32Le;

/// Which address space of a container.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpaceId {
    /// The CPU address space (MCU, PPM, content).
    Cpu,
    /// A mass-memory device's sector image (`0x2E` records, address = 512-byte sector index).
    MassMemory(u8),
    /// A Bluetooth image group (unmapped).
    Bt(u8),
    /// An APE `0x28` partition.
    Disk28(u8),
    /// A BB5 ASIC's flash: the `0x54` blocks of one ASIC (0 the cellular engine, 1 the application engine), keyed by
    /// the first of a block's three device bytes.
    Bb5Dev(u8),
}

/// The space as the tools print it and the census records it (`Cpu`, `MassMemory(1)`, `Disk28(3)`, …): its name, and
/// its device, group, partition or ASIC in decimal.
impl fmt::Display for SpaceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SpaceId::Cpu => f.write_str("Cpu"),
            SpaceId::MassMemory(d) => write!(f, "MassMemory({d})"),
            SpaceId::Bt(k) => write!(f, "Bt({k})"),
            SpaceId::Disk28(id) => write!(f, "Disk28({id})"),
            SpaceId::Bb5Dev(asic) => write!(f, "Bb5Dev({asic})"),
        }
    }
}

/// The erased-flash fill of every space.
pub const FILL: u8 = 0xFF;

/// One data run of a space: `range` (space offsets) reads the file from `file_off`; `record` produced it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Run {
    /// The space offsets.
    pub range: Range<u64>,
    /// Where `range.start` lies in the file.
    pub file_off: u64,
    /// The record index.
    pub record: u32,
}

/// An assembled space: its runs in address order, the address of offset 0, and its length.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpaceView {
    /// Which space.
    pub id: SpaceId,
    /// The address of offset 0 (the lowest address written for `Cpu` and `Bb5Dev`; 0 otherwise).
    pub base: u64,
    /// The flattened length.
    pub len: u64,
    /// The data runs, sorted, non-overlapping.
    pub runs: Vec<Run>,
    /// The erase operations of the space (`Disk28` op 2/4): records, no bytes.
    pub erases: Vec<u32>,
}

impl SpaceView {
    /// The holes between the runs (space offsets).
    #[must_use]
    pub fn holes(&self) -> Vec<Range<u64>> {
        let mut out = Vec::new();
        let mut at = 0u64;
        for r in &self.runs {
            if r.range.start > at {
                out.push(at..r.range.start);
            }
            at = at.max(r.range.end);
        }
        if at < self.len {
            out.push(at..self.len);
        }
        out
    }

    /// The flattened space over `file` (the container's bytes): a `Sparse` of fill `0xFF`, holes kept.
    ///
    /// # Errors
    /// What building the sparse source fails with (a run outside the file: never for a parsed container).
    pub fn source(&self, file: &Source) -> Result<Source, Error> {
        let extents = self
            .runs
            .iter()
            .map(|r| SparseExtent {
                range: r.range.clone(),
                src: file.clone(),
                src_off: r.file_off,
                seg: r.record,
            })
            .collect();
        Ok(Arc::new(Sparse::new(extents, FILL, self.len).map_err(Error::from)?))
    }

    /// Reads `len` bytes at address `addr` of the space over `data` (the whole file): fill `0xFF` below the base and in
    /// the holes.
    #[must_use]
    pub(crate) fn read(&self, data: &[u8], addr: u64, len: usize) -> Vec<u8> {
        let mut out = alloc::vec![FILL; len];
        // bytes below the space's base are fill; the rest is read from the base on
        let skip = self.base.saturating_sub(addr);
        let Ok(skip_n) = usize::try_from(skip) else {
            return out;
        };
        if skip_n >= len {
            return out;
        }
        if skip > 0 {
            let tail = self.read(data, self.base, len.saturating_sub(skip_n));
            if let Some(dst) = out.get_mut(skip_n..) {
                dst.copy_from_slice(&tail);
            }
            return out;
        }
        let off = addr.saturating_sub(self.base);
        let end = off.saturating_add(len as u64);
        let first = self.runs.partition_point(|r| r.range.end <= off);
        for r in self.runs.get(first..).unwrap_or_default() {
            if r.range.start >= end {
                break;
            }
            let lo = r.range.start.max(off);
            let hi = r.range.end.min(end);
            let (Some(src_lo), Some(dst_lo)) = (
                r.file_off.checked_add(lo.saturating_sub(r.range.start)),
                lo.checked_sub(off),
            ) else {
                continue;
            };
            let n = hi.saturating_sub(lo);
            let (Ok(s), Ok(d), Ok(n)) = (usize::try_from(src_lo), usize::try_from(dst_lo), usize::try_from(n)) else {
                continue;
            };
            if let (Some(src), Some(dst)) = (data.get(s..s.saturating_add(n)), out.get_mut(d..d.saturating_add(n))) {
                dst.copy_from_slice(src);
            }
        }
        out
    }

    /// The bytes written (the runs' total).
    #[must_use]
    pub fn data_len(&self) -> u64 {
        self.runs
            .iter()
            .map(|r| r.range.end.saturating_sub(r.range.start))
            .fold(0u64, u64::saturating_add)
    }
}

/// Every space a record stream yields, with the findings of the assembly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spaces {
    /// The spaces, in a fixed order: `Cpu`, `MassMemory`, `Bt`, `Disk28`, `Bb5Dev`.
    pub views: Vec<SpaceView>,
    /// The Bluetooth groups' checks: `(first record, Some(ok))`, `None` when the group announced no length.
    pub bt_checks: Vec<(u32, Option<bool>)>,
    /// Findings.
    pub diagnostics: Vec<Diagnostic>,
}

impl Spaces {
    /// The space `id`.
    #[must_use]
    pub fn get(&self, id: SpaceId) -> Option<&SpaceView> {
        self.views.iter().find(|v| v.id == id)
    }
}

/// An absolute segment: `(address range, file offset, record)`.
type Seg = (Range<u64>, u64, u32);
/// A `0x2E` record: `(sector, length, file offset, record)`.
type SectorRec = (u32, u64, u64, u32);
/// A concatenated run: `(file offset, length, record)`.
type Chunk = (u64, u64, u32);

fn rec_index(i: usize) -> u32 {
    u32::try_from(i).unwrap_or(u32::MAX)
}

/// Flattens absolute segments: in address order (file order among equal starts), a segment that overlaps one placed
/// before it is hidden whole and reported (`FLS0005`); empty segments carry no bytes. `rebase` puts offset 0 at the
/// lowest address placed.
fn flatten(id: SpaceId, segs: &[Seg], rebase: bool, diags: &mut Vec<Diagnostic>) -> Option<SpaceView> {
    if segs.is_empty() {
        return None;
    }
    let mut order: Vec<&Seg> = segs.iter().filter(|(range, _, _)| range.start < range.end).collect();
    order.sort_by_key(|(range, _, _)| range.start);
    // the placed segments start at or below the next one's start and never overlap, so their ends ascend: the next
    // overlaps one of them only if it overlaps the last, and no other (two that both reached past its start would
    // overlap each other)
    let mut placed: Vec<&Seg> = Vec::with_capacity(order.len());
    for seg in order {
        let (range, file_off, _) = seg;
        match placed.last() {
            Some((earlier, earlier_off, _)) if earlier.end > range.start => diags.push(
                codes::FLS0005
                    .diag(format!(
                        "{id:?}: the record at file offset {file_off:#x} overlaps the one at {earlier_off:#x} on \
                         {:#x}..{:#x}: the later is hidden",
                        range.start,
                        earlier.end.min(range.end)
                    ))
                    .at(Span::here(*file_off..file_off.saturating_add(1))),
            ),
            _ => placed.push(seg),
        }
    }
    let lo = if rebase {
        placed.first().map_or(0, |(range, _, _)| range.start)
    } else {
        0
    };
    let hi = placed.iter().map(|(range, _, _)| range.end).max().unwrap_or(lo);
    let runs = placed
        .iter()
        .map(|(range, file_off, record)| Run {
            range: range.start.saturating_sub(lo)..range.end.saturating_sub(lo),
            file_off: *file_off,
            record: *record,
        })
        .collect();
    Some(SpaceView {
        id,
        base: lo,
        len: hi.saturating_sub(lo),
        runs,
        erases: Vec::new(),
    })
}

/// The `0x2E` placement rule over one device's records, in file order.
fn place_sectors(recs: &[SectorRec], diags: &mut Vec<Diagnostic>, dev: u8) -> Vec<Seg> {
    let mut sorted: Vec<&SectorRec> = recs.iter().collect();
    sorted.sort_by_key(|r| (r.0, r.3));
    let steps = || sorted.windows(2).filter_map(|w| Some((w.first()?, w.get(1)?)));
    let sector_units = steps().all(|(a, b)| u64::from(b.0.saturating_sub(a.0)).saturating_mul(512) >= a.1);
    let byte_units = steps().all(|(a, b)| u64::from(b.0.saturating_sub(a.0)) >= a.1);
    if sector_units || byte_units {
        let unit = if sector_units { 512u64 } else { 1 };
        return sorted
            .iter()
            .map(|r| {
                let at = u64::from(r.0).saturating_mul(unit);
                (at..at.saturating_add(r.1), r.2, r.3)
            })
            .collect();
    }
    diags.push(codes::FLS0005.diag(format!(
        "mass-memory device {dev}: sectors overlap in sector and byte units: placed in file order"
    )));
    let mut at = 0u64;
    recs.iter()
        .map(|r| {
            let s = at;
            at = at.saturating_add(r.1);
            (s..at, r.2, r.3)
        })
        .collect()
}

/// A Bluetooth group being collected.
struct BtGroup {
    first: u32,
    want_len: Option<u32>,
    want_xor: Option<u32>,
    chunks: Vec<Chunk>,
    xor: Xor32Le,
}

impl BtGroup {
    fn new(first: u32) -> Self {
        BtGroup {
            first,
            want_len: None,
            want_xor: None,
            chunks: Vec::new(),
            xor: Xor32Le::default(),
        }
    }

    /// Whether the group already holds a length or chunks (a new `0x21`/`0x26` then opens another group).
    fn started(&self) -> bool {
        self.want_len.is_some() || !self.chunks.is_empty()
    }
}

/// The Bluetooth groups of a stream: `0x25` opens a group; `0x21`/`0x26` announce its length (and XOR), opening a
/// new group when the open one already has either; `0x20` chunks join the open group, interleaved `0x14`s or not.
#[derive(Default)]
struct BtGroups {
    done: Vec<BtGroup>,
    open: Option<BtGroup>,
}

impl BtGroups {
    fn open_new(&mut self, first: u32) {
        if let Some(g) = self.open.replace(BtGroup::new(first)) {
            self.done.push(g);
        }
    }

    fn announce(&mut self, first: u32, len: u32, xor: Option<u32>) {
        if self.open.as_ref().is_none_or(BtGroup::started) {
            self.open_new(first);
        }
        if let Some(g) = self.open.as_mut() {
            g.want_len = Some(len);
            g.want_xor = xor;
        }
    }

    fn finish(mut self) -> Vec<BtGroup> {
        if let Some(g) = self.open.take() {
            self.done.push(g);
        }
        self.done
    }
}

/// Concatenates `chunks` into runs from offset 0; returns them and the total.
fn concat(chunks: &[Chunk]) -> (Vec<Run>, u64) {
    let mut at = 0u64;
    let runs = chunks
        .iter()
        .map(|&(off, len, rec)| {
            let r = Run {
                range: at..at.saturating_add(len),
                file_off: off,
                record: rec,
            };
            at = at.saturating_add(len);
            r
        })
        .filter(|r| r.range.start < r.range.end)
        .collect();
    (runs, at)
}

/// Pushes `item` onto the list of `key` in `groups`, creating the list when absent.
fn push_to<T>(groups: &mut Vec<(u8, Vec<T>)>, key: u8, item: T) {
    let i = match groups.iter().position(|(k, _)| *k == key) {
        Some(i) => i,
        None => {
            groups.push((key, Vec::new()));
            groups.len().saturating_sub(1)
        }
    };
    if let Some((_, v)) = groups.get_mut(i) {
        v.push(item);
    }
}

/// Records sorted into their spaces before flattening.
#[derive(Default)]
struct Sorted {
    cpu: Vec<Seg>,
    mm: Vec<(u8, Vec<SectorRec>)>,
    disk_data: Vec<(u8, Vec<Chunk>)>,
    disk_erase: Vec<(u8, Vec<u32>)>,
    bb5: Vec<(u8, Vec<Seg>)>,
    bt: BtGroups,
}

/// Assembles the spaces of `records` (their payloads read from `data`, the whole file).
#[must_use]
pub fn assemble(records: &[Record], data: &[u8]) -> Spaces {
    let mut out = Spaces::default();
    let mut s = Sorted::default();
    for (i, r) in records.iter().enumerate() {
        let idx = rec_index(i);
        let (off, len) = (r.payload.start, r.len());
        match r.body {
            Body::Flash { address } => {
                let a = u64::from(address);
                s.cpu.push((a..a.saturating_add(len), off, idx));
            }
            Body::MassMemory { device, sector } => push_to(&mut s.mm, device, (sector, len, off, idx)),
            Body::BtVersion => s.bt.open_new(idx),
            Body::BtImage { bt_len, bt_xor } => s.bt.announce(idx, bt_len, Some(bt_xor)),
            Body::BtAnnounce { bt_len } => s.bt.announce(idx, bt_len, None),
            Body::BtChunk => {
                if s.bt.open.is_none() {
                    out.diagnostics.push(
                        codes::BT0001
                            .diag("a Bluetooth chunk before any 0x21/0x26 record opens a group")
                            .at(Span::here(r.at..r.end())),
                    );
                    s.bt.open_new(idx);
                }
                let bytes = usize::try_from(r.payload.start)
                    .ok()
                    .zip(usize::try_from(r.payload.end).ok())
                    .and_then(|(a, b)| data.get(a..b))
                    .unwrap_or_default();
                if let Some(g) = s.bt.open.as_mut() {
                    g.xor.update(bytes);
                    g.chunks.push((off, len, idx));
                }
            }
            Body::Disk { partition, op } => {
                if op == 1 {
                    push_to(&mut s.disk_data, partition, (off, len, idx));
                } else {
                    push_to(&mut s.disk_erase, partition, idx);
                }
            }
            Body::Bb5Block { dev, address, .. } => {
                let a = u64::from(address);
                push_to(&mut s.bb5, dev.asic, (a..a.saturating_add(len), off, idx));
            }
            Body::Bb5Cert { .. } => {}
        }
    }
    if let Some(v) = flatten(SpaceId::Cpu, &s.cpu, true, &mut out.diagnostics) {
        out.views.push(v);
    }
    s.mm.sort_by_key(|(d, _)| *d);
    for (dev, recs) in &s.mm {
        let segs = place_sectors(recs, &mut out.diagnostics, *dev);
        if let Some(v) = flatten(SpaceId::MassMemory(*dev), &segs, false, &mut out.diagnostics) {
            out.views.push(v);
        }
    }
    bt_views(s.bt, &mut out);
    let mut parts: Vec<u8> = s
        .disk_data
        .iter()
        .map(|(p, _)| *p)
        .chain(s.disk_erase.iter().map(|(p, _)| *p))
        .collect();
    parts.sort_unstable();
    parts.dedup();
    for p in parts {
        let chunks = s
            .disk_data
            .iter()
            .find(|(k, _)| *k == p)
            .map(|(_, v)| v.as_slice())
            .unwrap_or_default();
        let (runs, len) = concat(chunks);
        let erases = s
            .disk_erase
            .iter()
            .find(|(k, _)| *k == p)
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        out.views.push(SpaceView {
            id: SpaceId::Disk28(p),
            base: 0,
            len,
            runs,
            erases,
        });
    }
    s.bb5.sort_by_key(|(asic, _)| *asic);
    for (asic, segs) in &s.bb5 {
        if let Some(v) = flatten(SpaceId::Bb5Dev(*asic), segs, true, &mut out.diagnostics) {
            out.views.push(v);
        }
    }
    out
}

/// The Bluetooth groups' spaces and checks.
fn bt_views(bt: BtGroups, out: &mut Spaces) {
    for (k, g) in bt.finish().iter().enumerate() {
        let total = g.chunks.iter().map(|c| c.1).fold(0u64, u64::saturating_add);
        let ok = g
            .want_len
            .map(|l| u64::from(l) == total && g.want_xor.is_none_or(|x| x == g.xor.value()));
        if ok == Some(false) {
            out.diagnostics.push(codes::BT1001.diag(format!(
                "Bluetooth group {k}: {total} bytes in {} chunks, announced {} ({})",
                g.chunks.len(),
                g.want_len.unwrap_or(0),
                if g.want_xor.is_some() {
                    "with an LE32 XOR"
                } else {
                    "length only"
                }
            )));
        }
        out.bt_checks.push((g.first, ok));
        let (runs, len) = concat(&g.chunks);
        if !runs.is_empty() {
            out.views.push(SpaceView {
                id: SpaceId::Bt(u8::try_from(k).unwrap_or(u8::MAX)),
                base: 0,
                len,
                runs,
                erases: Vec::new(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{Run, SpaceId, assemble, flatten};
    use crate::header::Kind;
    use crate::record::walk;
    use crate::sum::{ones, twos};

    /// The census's spelling of a space, pinned.
    #[test]
    fn space_names() {
        assert_eq!(alloc::format!("{}", SpaceId::Cpu), "Cpu");
        assert_eq!(alloc::format!("{}", SpaceId::MassMemory(1)), "MassMemory(1)");
        assert_eq!(alloc::format!("{}", SpaceId::Disk28(12)), "Disk28(12)");
        assert_eq!(alloc::format!("{}", SpaceId::Bb5Dev(0)), "Bb5Dev(0)");
    }

    fn r(ty: u8, a: u32, p: &[u8]) -> Vec<u8> {
        let mut h = alloc::vec![ty];
        h.extend_from_slice(&a.to_be_bytes());
        h.push(twos(p));
        h.extend_from_slice(&(p.len() as u32).to_be_bytes()[1..]);
        let c = ones(&h[1..9]);
        h.push(c);
        h.extend_from_slice(p);
        h
    }

    #[test]
    fn the_cpu_space_keeps_the_mcu_hole() {
        let mut d = r(0x14, 0x0100_0000, &[1; 0x2C]);
        d.extend(r(0x14, 0x0100_0064, &[2; 0x1C]));
        let w = walk(&d, 0, Kind::A2, 100);
        let s = assemble(&w.records, &d);
        let cpu = s.get(SpaceId::Cpu).unwrap();
        assert_eq!((cpu.base, cpu.len), (0x0100_0000, 0x80));
        assert_eq!(cpu.holes(), alloc::vec![0x2C..0x64]);
        assert_eq!(cpu.data_len(), 0x48);
    }

    #[test]
    fn overlaps_are_reported_and_the_later_hidden() {
        let mut d = r(0x14, 0x0100_0000, &[1; 0x10]);
        d.extend(r(0x14, 0x0100_0008, &[2; 0x10]));
        let w = walk(&d, 0, Kind::A2, 100);
        let s = assemble(&w.records, &d);
        assert_eq!(s.diagnostics.len(), 1);
        assert_eq!(s.get(SpaceId::Cpu).unwrap().runs.len(), 1);
    }

    #[test]
    fn sectors_place_in_512_byte_units() {
        // device 1: sectors 0 and 2, each 1 KiB (sector units: 2 * 512 >= 1024)
        let mut d = r(0x2E, 0x0100_0000, &[7; 1024]);
        d.extend(r(0x2E, 0x0100_0002, &[8; 1024]));
        let w = walk(&d, 0, Kind::A2, 100);
        let s = assemble(&w.records, &d);
        let mm = s.get(SpaceId::MassMemory(1)).unwrap();
        assert_eq!((mm.len, mm.runs[1].range.start), (2048, 1024));
    }

    fn run(range: core::ops::Range<u64>, file_off: u64, record: u32) -> Run {
        Run {
            range,
            file_off,
            record,
        }
    }

    #[test]
    fn disjoint_segments_keep_their_holes_in_address_order() {
        let mut diags = Vec::new();
        let v = flatten(
            SpaceId::Cpu,
            &[(0x100..0x200, 7, 0), (0x10..0x20, 9, 1)],
            true,
            &mut diags,
        )
        .unwrap();
        assert!(diags.is_empty());
        assert_eq!((v.base, v.len), (0x10, 0x1F0));
        assert_eq!(v.runs, [run(0..0x10, 9, 1), run(0xF0..0x1F0, 7, 0)]);
    }

    #[test]
    fn a_later_segment_that_overlaps_is_hidden_whole() {
        // by address: the third is hidden before the second is placed, though it reaches into it; of two with one start
        // the earlier in the file is kept
        let segs = [
            (0..10, 0x100, 0),
            (20..30, 0x200, 1),
            (5..25, 0x300, 2),
            (20..22, 0x400, 3),
        ];
        let mut diags = Vec::new();
        let v = flatten(SpaceId::Cpu, &segs, false, &mut diags).unwrap();
        assert_eq!(v.runs, [run(0..10, 0x100, 0), run(20..30, 0x200, 1)]);
        let words: Vec<_> = diags.iter().map(|d| d.message.as_ref()).collect();
        assert_eq!(
            words,
            [
                "Cpu: the record at file offset 0x300 overlaps the one at 0x100 on 0x5..0xa: the later is hidden",
                "Cpu: the record at file offset 0x400 overlaps the one at 0x200 on 0x14..0x16: the later is hidden",
            ]
        );
    }

    #[test]
    fn empty_segments_carry_no_bytes() {
        let mut diags = Vec::new();
        let v = flatten(SpaceId::Cpu, &[(4..4, 0, 0), (8..9, 1, 1)], true, &mut diags).unwrap();
        assert_eq!((v.base, v.len, v.runs.len()), (8, 1, 1));
        let v = flatten(SpaceId::Cpu, &[(4..4, 0, 0)], true, &mut diags).unwrap();
        assert_eq!((v.base, v.len, v.runs.len()), (0, 0, 0));
        assert!(flatten(SpaceId::Cpu, &[], true, &mut diags).is_none());
        assert!(diags.is_empty());
    }
}
