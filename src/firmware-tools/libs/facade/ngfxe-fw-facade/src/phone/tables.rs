// SPDX-License-Identifier: MPL-2.0

//! A flash image's tables: its files with their facts, its records and pages, and every file in one zip.

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_fmt_pm::store::{Fate, RecordRow, page_state_name};
use ngfxe_fw_core::Error;
use ngfxe_fw_mcu::ident::{FwIdent, IdentError};
use ngfxe_fw_media::{Entry as File, Layout, Mark, Media, PhoneTime, PrebuiltSet, Store};
use ngfxe_fw_proto::phone::{
    PhoneFile, PhoneFiles, PhoneMark, PhonePage, PhoneRecord, PhoneRecords, PhoneStore, PhoneStoreFacts, RecordState,
    RecordUse,
};
use ngfxe_media::Kind;
use ngfxe_media::names::{Taken, display_name, host_file_name, zip_path};
use ngfxe_zip::{DosTime, StreamWriter};

use super::flash::Flash;
use super::structure::Image;
use super::{HISTORY, PMM, node_path, record_name, steps, view_path};

/// The identity of the software in `layout`'s image `bytes`, of either byte order.
pub(super) fn identity(bytes: &[u8], layout: &Layout) -> Result<FwIdent, IdentError> {
    let mcu = bytes.get(layout.mcu.clone()).unwrap_or_default();
    if Layout::little_endian(bytes) {
        ngfxe_fw_mcu::tiku::ident::identify(mcu, layout.base)
    } else {
        ngfxe_fw_mcu::ident::identify(mcu, layout.base)
    }
}

/// The files of `flash`, marked with those its phone `came_with`, and whether anything told them.
fn marked<'a>(flash: &'a Flash, came_with: Option<&PrebuiltSet>) -> Result<(Media<'a>, bool), Error> {
    let mut media = flash.media()?;
    let own = match came_with {
        Some(_) => None,
        // the content pack the phone was made with, where it is still in the image
        None => media.window().and_then(PrebuiltSet::of_pack),
    };
    let set = came_with.or(own.as_ref()).filter(|s| !s.is_empty());
    if let Some(set) = set {
        media.mark(set);
    }
    let told = set.is_some();
    Ok((media, told))
}

fn mark(m: Mark) -> Option<PhoneMark> {
    Some(match m {
        Mark::Prebuilt => PhoneMark::Prebuilt,
        Mark::ForwardLocked => PhoneMark::ForwardLocked,
        // an image is no running phone
        Mark::BeingWritten => return None,
        Mark::CutShort => PhoneMark::CutShort,
        Mark::TwoCopies => PhoneMark::TwoCopies,
        Mark::NoData => PhoneMark::NoData,
        Mark::Deleted => PhoneMark::Deleted,
        Mark::OlderCopy => PhoneMark::OlderCopy,
    })
}

pub(super) const fn store(s: Store) -> PhoneStore {
    match s {
        Store::FileManager => PhoneStore::FileManager,
        // a flash image has no memory card in; a card's files lie on a FAT volume too
        // the studio opens no Series 60 phone's image yet
        Store::Fat | Store::Card | Store::Drive | Store::Rom => PhoneStore::Fat,
    }
}

/// `t` as the protocols write it.
fn time_text(t: PhoneTime) -> String {
    let PhoneTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
    } = t;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}")
}

/// `t` as a zip dates a file; the earliest date it has where the phone gave none.
fn dos_time(t: Option<PhoneTime>) -> DosTime {
    t.map_or(DosTime::EARLIEST, |t| DosTime {
        time: u16::from(t.hour) << 11 | u16::from(t.minute) << 5 | u16::from(t.second / 2),
        date: t.year.saturating_sub(1980) << 9 | u16::from(t.month) << 5 | u16::from(t.day),
    })
}

fn file_row(e: &File, record: Option<(u16, u16)>, path: String) -> PhoneFile {
    let stored = e.store_type.and_then(Kind::of_store_type);
    PhoneFile {
        id: e.id.to_string(),
        name: display_name(&e.name),
        folder: e.folder.iter().map(|f| display_name(f)).collect(),
        kind: e.kind.kind,
        kind_by: e.kind.by,
        size: e.size,
        time: e.time.map(time_text),
        store_type: e.store_type,
        stored_as: stored.filter(|k| *k != e.kind.kind && e.kind.kind != Kind::Unknown),
        marks: e.marks.iter().filter_map(mark).collect(),
        path,
        save_as: host_file_name(&e.name, e.saved_as()),
        label: e.log_label(),
        store: store(e.store),
        recorded_size: e.recorded_size,
        attributes: e.attrs.to_string(),
        record: record.map(|(id, sub)| format!("{id}/{sub}")),
    }
}

/// Every file of `flash`, then what it still holds of files that are no more; those the phone `came_with` marked so.
///
/// # Errors
/// [`Error::Unsupported`] when no store in it is read.
pub fn files(flash: &Flash, came_with: Option<&PrebuiltSet>) -> Result<PhoneFiles, Error> {
    let (media, prebuilt_known) = marked(flash, came_with)?;
    let bases = [Store::FileManager, Store::Fat].map(|s| (s, flash.base(s, false)));
    let mut stores = Vec::new();
    let mut nodes: BTreeMap<u32, String> = BTreeMap::new();
    for (s, base) in &bases {
        let Some(base) = base else { continue };
        let (folders, files) = steps(&media, *s, None);
        if folders.is_empty() && files.is_empty() {
            continue;
        }
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        stores.push(PhoneStoreFacts {
            store: store(*s),
            folders: count(folders.len()),
            files: count(files.len()),
            bytes: media.entries().iter().filter(|e| e.store == *s).map(|e| e.size).sum(),
        });
        nodes.extend(files.into_iter().map(|(id, p)| (id, node_path(base, &p))));
    }
    let mut rows: Vec<PhoneFile> = media
        .entries()
        .iter()
        .filter_map(|e| Some(file_row(e, media.record(e.id), nodes.remove(&e.id.0)?)))
        .collect();
    let history = media.history();
    for s in [Store::FileManager, Store::Fat] {
        let Some(base) = flash.base(s, true) else { continue };
        let (_, gone) = steps(&media, s, Some(&history));
        let theirs = history.entries().iter().filter(|e| e.store == s);
        rows.extend(theirs.filter_map(|e| {
            let node = node_path(&base, gone.get(&e.id.0)?);
            Some(file_row(e, history.record(e.id), node))
        }));
    }
    let marked = |m| history.entries().iter().filter(|e| e.marks.has(m)).count();
    let integrity = media.integrity();
    Ok(PhoneFiles {
        path: flash.path().to_owned(),
        nand: flash.nand.as_ref().map(|(p, _)| p.clone()),
        missing: flash.missing(),
        prebuilt_known,
        at_rest: integrity.at_rest(),
        verdict: integrity.to_string(),
        stores,
        deleted: u32::try_from(marked(Mark::Deleted)).unwrap_or(u32::MAX),
        older: u32::try_from(marked(Mark::OlderCopy)).unwrap_or(u32::MAX),
        files: rows,
    })
}

const fn record_state(f: Fate) -> Option<RecordState> {
    match f {
        Fate::Live => Some(RecordState::Live),
        Fate::Superseded => Some(RecordState::OlderCopy),
        Fate::Deleted => Some(RecordState::Deleted),
        Fate::Unfinished => Some(RecordState::Unfinished),
        // space a write set aside: nothing is in it yet
        Fate::Reserved => None,
    }
}

/// What the record ids among `rows` are for, as far as known, in the build whose software `image` holds.
pub(super) fn uses(image: &Image) -> Vec<RecordUse> {
    let build = identity(&image.flash.bytes, &image.layout);
    let ids: BTreeSet<u16> = image.rows.iter().map(|r| r.id).collect();
    ids.into_iter()
        .filter_map(ngfxe_fw_kb::records::use_of)
        .map(|u| RecordUse {
            record: u.id,
            words: u.words.to_owned(),
            measured: build
                .as_ref()
                .is_ok_and(|b| u.measured.contains(&(b.product.as_str(), b.version.as_str()))),
        })
        .collect()
}

/// The records and pages of `image`, whose NOR is the node at `path`.
#[must_use]
pub fn records(image: &Image, path: &str) -> PhoneRecords {
    let mut live: BTreeMap<usize, u32> = BTreeMap::new();
    for r in image.rows.iter().filter(|r| r.fate() == Fate::Live) {
        let n = live.entry(r.page).or_default();
        *n = n.saturating_add(r.total);
    }
    let mut index: BTreeMap<usize, u32> = BTreeMap::new();
    let mut pages = Vec::with_capacity(image.pages.len());
    for p in &image.pages {
        index.insert(p.page, u32::try_from(pages.len()).unwrap_or(u32::MAX));
        let live = live.get(&p.page).copied().unwrap_or(0);
        pages.push(PhonePage {
            address: p.addr,
            size: p.sector,
            category: p.cat,
            state: page_state_name(p.state).to_owned(),
            generation: p.generation,
            records: u32::try_from(p.records).unwrap_or(u32::MAX),
            live,
            dead: p.usable.saturating_sub(p.free).saturating_sub(live),
            free: p.free,
        });
    }
    // a second live copy has the next node of the name, as the graph numbers them: in the scan's order, the page table's
    let mut live: Vec<&RecordRow> = image.rows.iter().filter(|r| r.fate() == Fate::Live).collect();
    live.sort_by_key(|r| (r.page, r.addr));
    let mut seen: BTreeMap<String, u32> = BTreeMap::new();
    let mut names: BTreeMap<u32, String> = BTreeMap::new();
    for r in live {
        let name = record_name(r.id, r.sub, r.fraglink);
        let n = seen.entry(name.clone()).or_default();
        *n = n.saturating_add(1);
        names.insert(r.addr, if *n > 1 { format!("{name};{n}") } else { name });
    }
    let records = image
        .rows
        .iter()
        .filter_map(|r| {
            Some(PhoneRecord {
                name: names
                    .remove(&r.addr)
                    .unwrap_or_else(|| record_name(r.id, r.sub, r.fraglink)),
                record: r.id,
                address: r.addr,
                len: r.len,
                page: index.get(&r.page).copied().unwrap_or(u32::MAX),
                state: record_state(r.fate())?,
            })
        })
        .collect();
    PhoneRecords {
        path: path.to_owned(),
        view: view_path(path, PMM, None),
        history: view_path(path, PMM, Some(HISTORY)),
        uses: uses(image),
        pages,
        records,
    }
}

/// Every file of `flash` in one zip, with those its phone `came_with` where `prebuilt`: each under its folders, its names
/// safe on every computer, dated as the phone dated it. `step` is told the files done and in all.
///
/// # Errors
/// [`Error::Unsupported`] when no store in it is read; what `step` answers; a zip that would pass what a zip holds.
pub fn archive(
    flash: &Flash,
    came_with: Option<&PrebuiltSet>,
    prebuilt: bool,
    mut step: impl FnMut(u64, u64) -> Result<(), Error>,
) -> Result<Vec<u8>, Error> {
    let (media, _) = marked(flash, came_with)?;
    let chosen: Vec<&File> = media
        .entries()
        .iter()
        .filter(|e| prebuilt || !e.marks.has(Mark::Prebuilt))
        .collect();
    let full = |_| Error::Limit {
        what: "a zip archive",
        limit: u64::from(u32::MAX),
        needed: flash.bytes.len() as u64,
    };
    let mut taken = Taken::default();
    let mut zip = StreamWriter::new(true);
    let mut out = Vec::new();
    for (done, e) in chosen.iter().enumerate() {
        step(done as u64, chosen.len() as u64)?;
        // a file whose bytes are gone has nothing to save
        let Ok(bytes) = media.read(e.id) else { continue };
        let path = taken.free(&zip_path(e.folder.iter().map(String::as_str), &e.name, e.saved_as()));
        out.extend_from_slice(&zip.file(&path, &bytes, dos_time(e.time)).map_err(full)?);
        out.extend_from_slice(&bytes);
    }
    out.extend_from_slice(&zip.finish().map_err(full)?);
    Ok(out)
}
