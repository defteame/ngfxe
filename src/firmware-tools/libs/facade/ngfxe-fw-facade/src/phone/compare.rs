// SPDX-License-Identifier: MPL-2.0

//! Two flash images held against each other: the erase blocks whose bytes differ (of a phone with a NAND, its blocks too),
//! the permanent memory's records and the files of every store added, removed and changed. A record written again elsewhere with the same data is counted apart:
//! a clean-up moves thousands and changes nothing. The records a build writes again at every start are told from the rest
//! where that build's start was measured.

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_fmt_pm::store::{FRAG_MASTER, Fate, PageRow, RecordRow, fragment_index};
use ngfxe_fw_mcu::ident::FwIdent;
use ngfxe_fw_media::{Entry, Media, Store};
use ngfxe_fw_proto::phone::{Change, ComparedBlocks, ComparedFile, ComparedRecord, PhoneCompare};
use ngfxe_media::names::display_name;

use super::structure::Image;
use super::tables::{identity, store, uses};
use super::{PMM, node_path, record_name, steps, view_path};

/// The flash's erase block.
const BLOCK: usize = 0x1_0000;

/// One side of a comparison.
#[derive(Clone, Copy, Debug)]
pub struct Side<'a> {
    /// The image.
    pub image: &'a Image,
    /// Its node.
    pub path: &'a str,
}

/// What tells a live record from the others of its store.
type Key = (u16, u16, u8);

/// The live records of `image`, by what tells them apart, each with its number among the copies of its key; of two copies,
/// the last, the one the phone's files are read from.
fn live(image: &Image) -> BTreeMap<Key, (&RecordRow, u32)> {
    let mut rows: Vec<&RecordRow> = image.rows.iter().filter(|r| r.fate() == Fate::Live).collect();
    // in the scan's order, the page table's, as the graph numbers them
    rows.sort_by_key(|r| (r.page, r.addr));
    let mut out: BTreeMap<Key, (&RecordRow, u32)> = BTreeMap::new();
    for r in rows {
        let n = out.get(&(r.id, r.sub, r.fraglink)).map_or(0, |(_, n)| *n);
        out.insert((r.id, r.sub, r.fraglink), (r, n.saturating_add(1)));
    }
    out
}

/// Whether `a` and `b`, records of one key, hold the same. An index names its pieces by their addresses, which a move
/// changes: two that name as many pieces are the same, and the pieces are compared as records of their own.
fn same(a: (&Image, &RecordRow), b: (&Image, &RecordRow)) -> bool {
    let data = |(image, row): (&Image, &RecordRow)| -> Vec<u8> {
        row.payload(&image.layout.space(&image.flash.bytes))
            .unwrap_or_default()
            .to_vec()
    };
    let (x, y) = (data(a), data(b));
    let order = a.0.layout.geometry.form.order;
    let pieces = |d: &[u8]| fragment_index(d, order).map(|p| p.len());
    x == y || a.1.fraglink == FRAG_MASTER && pieces(&x).is_some() && pieces(&x) == pieces(&y)
}

fn firmware(image: &Image) -> Option<FwIdent> {
    identity(&image.flash.bytes, &image.layout).ok()
}

/// The records added, removed and changed from `a` to `b`, and how many were written again with the same data.
fn records(a: &Side<'_>, b: &Side<'_>, start_up: &[(u16, u16)]) -> (Vec<ComparedRecord>, u32) {
    let (was, is) = (live(a.image), live(b.image));
    let keys: BTreeSet<Key> = was.keys().chain(is.keys()).copied().collect();
    let mut out = Vec::new();
    let mut moved = 0u32;
    for key in keys {
        let (x, y) = (was.get(&key).copied(), is.get(&key).copied());
        let change = match (x, y) {
            (Some((x, _)), Some((y, _))) if same((a.image, x), (b.image, y)) => {
                moved = moved.saturating_add(u32::from(x.addr != y.addr));
                continue;
            }
            (Some(_), Some(_)) => Change::Changed,
            (Some(_), None) => Change::Removed,
            _ => Change::Added,
        };
        let name = record_name(key.0, key.1, key.2);
        let node = |s: &Side<'_>, r: Option<(&RecordRow, u32)>| {
            let view = view_path(s.path, PMM, None);
            r.map(|(_, n)| {
                if n > 1 {
                    format!("{view}/{name};{n}")
                } else {
                    format!("{view}/{name}")
                }
            })
        };
        out.push(ComparedRecord {
            record: key.0,
            change,
            len_a: x.map(|(r, _)| r.len),
            len_b: y.map(|(r, _)| r.len),
            a: node(a, x),
            b: node(b, y),
            start_up: start_up.contains(&(key.0, key.1)),
            name,
        });
    }
    (out, moved)
}

/// The files of `side` by their store and path, with each one's node.
fn files<'m>(media: &'m Media<'_>, side: &Side<'_>) -> BTreeMap<(Store, String, u32), (&'m Entry, String)> {
    let mut out = BTreeMap::new();
    for (s, base) in [Store::FileManager, Store::Fat].map(|s| (s, side.image.flash.base(s, false))) {
        let Some(base) = base else { continue };
        let (_, nodes) = steps(media, s, None);
        // of two files of one path, the n-th is held to the n-th
        let mut seen: BTreeMap<String, u32> = BTreeMap::new();
        for e in media.entries().iter().filter(|e| e.store == s) {
            let Some(node) = nodes.get(&e.id.0) else { continue };
            let n = seen.entry(e.path()).or_default();
            out.insert((s, e.path(), *n), (e, node_path(&base, node)));
            *n = n.saturating_add(1);
        }
    }
    out
}

/// The files added, removed and changed from `a` to `b`.
fn compared_files(a: &Side<'_>, b: &Side<'_>) -> Vec<ComparedFile> {
    let (Ok(x), Ok(y)) = (a.image.flash.media(), b.image.flash.media()) else {
        return Vec::new();
    };
    let (was, is) = (files(&x, a), files(&y, b));
    let keys: BTreeSet<&(Store, String, u32)> = was.keys().chain(is.keys()).collect();
    keys.into_iter()
        .filter_map(|key| {
            let (p, q) = (was.get(key), is.get(key));
            let change = match (p, q) {
                (Some((p, _)), Some((q, _))) if x.read(p.id) == y.read(q.id) => return None,
                (Some(_), Some(_)) => Change::Changed,
                (Some(_), None) => Change::Removed,
                _ => Change::Added,
            };
            let (e, _) = q.or(p)?;
            let shown: Vec<String> = e.folder.iter().chain([&e.name]).map(|n| display_name(n)).collect();
            let node = |f: Option<&(&Entry, String)>| f.map(|(_, n)| n.clone());
            Some(ComparedFile {
                change,
                store: store(e.store),
                name: shown.join(" › "),
                size_a: p.map(|(e, _)| e.size),
                size_b: q.map(|(e, _)| e.size),
                a: node(p),
                b: node(q),
            })
        })
        .collect()
}

/// `b` held against `a`: what changed from the one to the other.
#[must_use]
pub fn compare(a: &Side<'_>, b: &Side<'_>) -> PhoneCompare {
    fn nor(i: &Image) -> &[u8] {
        let end = i.flash.nand.as_ref().map_or(i.flash.bytes.len(), |(_, at)| *at);
        i.flash.bytes.get(..end).unwrap_or_default()
    }
    let (x, y) = (nor(a.image), nor(b.image));
    let differ = |x: &[u8], y: &[u8], block: usize| -> Vec<u32> {
        (0u32..)
            .zip(x.chunks(block).zip(y.chunks(block)))
            .filter(|(_, (p, q))| p != q)
            .map(|(i, _)| i)
            .collect()
    };
    let blocks = differ(x, y, BLOCK);
    let nand = match (&a.image.flash.nand, &b.image.flash.nand) {
        (Some((pa, ia)), Some((pb, ib))) => {
            let (p, q) = (
                a.image.flash.bytes.get(*ia..).unwrap_or_default(),
                b.image.flash.bytes.get(*ib..).unwrap_or_default(),
            );
            let block = ngfxe_fmt_cnt::nand::BLOCK;
            Some(ComparedBlocks {
                a: pa.clone(),
                b: pb.clone(),
                block: u32::try_from(block).unwrap_or(u32::MAX),
                blocks: differ(p, q, block),
                of_blocks: u32::try_from(p.len().max(q.len()).div_ceil(block)).unwrap_or(u32::MAX),
            })
        }
        _ => None,
    };
    let of = |image: &Image| -> BTreeMap<u32, PageRow> { image.pages.iter().map(|p| (p.addr, p.clone())).collect() };
    let (was, is) = (of(a.image), of(b.image));
    let afresh = is
        .iter()
        .filter(|(at, p)| was.get(at).is_some_and(|o| o.generation != p.generation))
        .count();
    let (fa, fb) = (firmware(a.image), firmware(b.image));
    let same_firmware = fa.as_ref().map(|f| (&f.product, &f.version)) == fb.as_ref().map(|f| (&f.product, &f.version));
    let start_up = fb
        .filter(|_| same_firmware)
        .map_or(&[][..], |f| ngfxe_fw_kb::records::start_up(&f.product, &f.version));
    let (records, moved) = records(a, b, start_up);
    PhoneCompare {
        a: a.path.to_owned(),
        b: b.path.to_owned(),
        same_firmware,
        blocks,
        of_blocks: u32::try_from(x.len().max(y.len()).div_ceil(BLOCK)).unwrap_or(u32::MAX),
        base: b.image.layout.base,
        nand,
        pages_afresh: u32::try_from(afresh).unwrap_or(u32::MAX),
        records,
        moved,
        files: compared_files(a, b),
        uses: uses(b.image),
    }
}
