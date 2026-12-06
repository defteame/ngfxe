// SPDX-License-Identifier: MPL-2.0

//! The hex view's model: what the view shows (a node, or a range of it such as a die's region) and the 64 KiB pages of
//! bytes read for it through `Read` — an LRU of at most [`KEEP`] pages, the pages in view and the next one asked for,
//! at most [`IN_FLIGHT`] at a time. Each page keeps the engine's word on which of its bytes are holes and which are
//! masked (unit data), so the view draws them apart and never shows a masked byte as data.

use std::collections::{BTreeMap, VecDeque};
use std::ops::Range;
use std::sync::Arc;

use ngfxe_fw_proto::{ByteRange, ErrorDoc, Masked, ReqId};

/// A page's size, bytes.
pub const PAGE: u64 = 64 * 1024;
/// Pages kept.
pub const KEEP: usize = 64;
/// Page reads in flight at most.
pub const IN_FLIGHT: usize = 4;

/// Parses a go-to text: `0x…` hex, else decimal; an address at or above `address` counts from it.
#[must_use]
pub fn parse_goto(text: &str, address: u64) -> Option<u64> {
    let t = text.trim().replace('_', "");
    let v = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(h) => u64::from_str_radix(h, 16).ok()?,
        None => t.parse().ok()?,
    };
    Some(if address > 0 && v >= address { v - address } else { v })
}

/// What the view shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HexTarget {
    /// The node (private).
    pub path: String,
    /// The first byte shown, a node offset.
    pub start: u64,
    /// Bytes shown.
    pub len: u64,
    /// The address the address column gives the first byte (a die's flash address; else the node offset).
    pub address: u64,
    /// The node's unit-data bytes revealed (the user's consent for this node, never persisted).
    pub reveal: bool,
}

/// One page's bytes and the engine's word on them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageData {
    /// The node offset of its first byte.
    pub start: u64,
    /// The bytes (masked ones zero).
    pub bytes: Vec<u8>,
    /// Never-written ranges.
    pub holes: Vec<ByteRange>,
    /// Masked ranges.
    pub masked: Vec<Masked>,
}

/// What one offset holds, for the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Byte {
    /// A byte.
    Data(u8),
    /// Never written.
    Hole,
    /// Masked (unit data).
    Masked,
    /// Not read yet.
    Missing,
}

#[derive(Clone, Debug)]
enum Page {
    Loading(ReqId),
    Ready(Arc<PageData>),
    Failed(ErrorDoc),
}

/// The hex view's model.
#[derive(Clone, Debug, Default)]
pub struct HexModel {
    target: Option<HexTarget>,
    pages: BTreeMap<u64, Page>,
    lru: VecDeque<u64>,
}

impl HexModel {
    /// What it shows.
    #[must_use]
    pub fn target(&self) -> Option<&HexTarget> {
        self.target.as_ref()
    }

    /// Shows `t` (dropping the pages of another node or reveal state); returns the reads to cancel.
    pub fn set_target(&mut self, t: Option<HexTarget>) -> Vec<ReqId> {
        if self.target == t {
            return Vec::new();
        }
        let same_bytes = matches!((&self.target, &t), (Some(a), Some(b)) if a.path == b.path && a.reveal == b.reveal);
        let mut cancel = Vec::new();
        if !same_bytes {
            cancel = self.loading().collect();
            self.pages.clear();
            self.lru.clear();
        }
        self.target = t;
        cancel
    }

    fn loading(&self) -> impl Iterator<Item = ReqId> + '_ {
        self.pages.values().filter_map(|p| match p {
            Page::Loading(id) => Some(*id),
            _ => None,
        })
    }

    /// The byte at view offset `off`.
    #[must_use]
    pub fn byte(&self, off: u64) -> Byte {
        let Some(t) = &self.target else {
            return Byte::Missing;
        };
        let abs = t.start.saturating_add(off);
        match self.pages.get(&(abs / PAGE)) {
            Some(Page::Ready(p)) => {
                if p.masked.iter().any(|m| m.range.contains(abs)) {
                    Byte::Masked
                } else if p.holes.iter().any(|h| h.contains(abs)) {
                    Byte::Hole
                } else {
                    usize::try_from(abs - p.start)
                        .ok()
                        .and_then(|i| p.bytes.get(i))
                        .map_or(Byte::Missing, |b| Byte::Data(*b))
                }
            }
            _ => Byte::Missing,
        }
    }

    /// The page reads needed to show view offsets `visible` (and the page after): `(page index, node range)` for
    /// each page not read and not on its way, at most as many as leave [`IN_FLIGHT`] reads in flight.
    #[must_use]
    pub fn wanted(&self, visible: Range<u64>) -> Vec<(u64, ByteRange)> {
        let Some(t) = &self.target else {
            return Vec::new();
        };
        if t.len == 0 {
            return Vec::new();
        }
        let end_node = t.start.saturating_add(t.len);
        let a = t.start.saturating_add(visible.start) / PAGE;
        let b = t
            .start
            .saturating_add(visible.end.max(visible.start + 1))
            .min(end_node)
            .saturating_sub(1)
            / PAGE
            + 1;
        let busy = self.loading().count();
        (a..=b)
            .filter(|p| p.saturating_mul(PAGE) < end_node && !self.pages.contains_key(p))
            .take(IN_FLIGHT.saturating_sub(busy))
            .map(|p| {
                let s = p * PAGE;
                (p, ByteRange::new(s, (s + PAGE).min(end_node.max(s))))
            })
            .collect()
    }

    /// A read for page `p` went out as `id`.
    pub fn loading_page(&mut self, p: u64, id: ReqId) {
        self.pages.insert(p, Page::Loading(id));
    }

    /// Whether `id` is a read of this model's (a stale one — the target changed — is not).
    #[must_use]
    pub fn owns(&self, id: ReqId) -> Option<u64> {
        self.pages.iter().find_map(|(k, p)| match p {
            Page::Loading(x) if *x == id => Some(*k),
            _ => None,
        })
    }

    /// Page `p` arrived.
    pub fn ready(&mut self, p: u64, data: PageData) {
        self.pages.insert(p, Page::Ready(Arc::new(data)));
        self.lru.retain(|x| *x != p);
        self.lru.push_back(p);
        while self.lru.len() > KEEP {
            if let Some(old) = self.lru.pop_front() {
                self.pages.remove(&old);
            }
        }
    }

    /// Page `p` failed.
    pub fn failed(&mut self, p: u64, e: ErrorDoc) {
        self.pages.insert(p, Page::Failed(e));
    }

    /// The first page failure, for the view to say.
    #[must_use]
    pub fn failure(&self) -> Option<&ErrorDoc> {
        self.pages.values().find_map(|p| match p {
            Page::Failed(e) => Some(e),
            _ => None,
        })
    }

    /// Whether a masked byte is among the pages read.
    #[must_use]
    pub fn any_masked(&self) -> bool {
        self.pages
            .values()
            .any(|p| matches!(p, Page::Ready(d) if !d.masked.is_empty()))
    }

    /// Reads in flight.
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.loading().count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_fw_proto::PrivacyDto;

    fn target(start: u64, len: u64) -> HexTarget {
        HexTarget {
            path: "d.nor".into(),
            start,
            len,
            address: 0x0100_0000 + start,
            reveal: false,
        }
    }

    #[test]
    fn pages_are_asked_for_what_shows_and_answer_cells() {
        let mut h = HexModel::default();
        assert!(h.set_target(Some(target(0x2_0000, 0x3_0000))).is_empty());
        let w = h.wanted(0..0x100);
        assert_eq!(
            w.iter().map(|x| x.0).collect::<Vec<_>>(),
            [2, 3],
            "the page in view and the next"
        );
        h.loading_page(2, ReqId(7));
        assert_eq!(h.owns(ReqId(7)), Some(2));
        assert_eq!(h.wanted(0..0x100).iter().map(|x| x.0).collect::<Vec<_>>(), [3]);
        let mut bytes = vec![0xAB; PAGE as usize];
        bytes[0x10] = 0;
        h.ready(
            2,
            PageData {
                start: 0x2_0000,
                bytes,
                holes: vec![ByteRange::new(0x2_0020, 0x2_0030)],
                masked: vec![Masked {
                    range: ByteRange::new(0x2_0010, 0x2_0011),
                    class: PrivacyDto::UnitData,
                    why: "x".into(),
                }],
            },
        );
        assert_eq!(h.byte(0), Byte::Data(0xAB));
        assert_eq!(h.byte(0x10), Byte::Masked, "masked, not the zero it reads as");
        assert_eq!(h.byte(0x25), Byte::Hole);
        assert_eq!(h.byte(0x1_0000), Byte::Missing);
        assert!(h.any_masked());
        // a new node drops the pages and names the reads to cancel
        h.loading_page(3, ReqId(8));
        let cancel = h.set_target(Some(HexTarget {
            path: "other".into(),
            ..target(0, 16)
        }));
        assert_eq!(cancel, [ReqId(8)]);
        assert_eq!(h.byte(0), Byte::Missing);
        assert_eq!(h.wanted(0..16), [(0, ByteRange::new(0, 16))], "clamped to the node");
    }

    #[test]
    fn the_lru_keeps_its_bound() {
        let mut h = HexModel::default();
        let _ = h.set_target(Some(target(0, PAGE * 100)));
        for p in 0..(KEEP as u64 + 5) {
            h.ready(
                p,
                PageData {
                    start: p * PAGE,
                    bytes: vec![1; 4],
                    holes: vec![],
                    masked: vec![],
                },
            );
        }
        assert_eq!(h.byte(0), Byte::Missing, "the oldest page went");
        assert_eq!(h.byte((KEEP as u64 + 4) * PAGE), Byte::Data(1));
    }

    #[test]
    fn go_to_takes_offsets_and_addresses() {
        assert_eq!(parse_goto("0x10", 0), Some(16));
        assert_eq!(parse_goto("4096", 0), Some(4096));
        assert_eq!(parse_goto("0x01800000", 0x0100_0000), Some(0x80_0000), "an address");
        assert_eq!(
            parse_goto("0x200", 0x0100_0000),
            Some(0x200),
            "an offset below the base"
        );
        assert_eq!(parse_goto("zz", 0), None);
    }
}
