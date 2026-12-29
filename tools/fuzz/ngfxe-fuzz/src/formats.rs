// SPDX-License-Identifier: MPL-2.0

//! The container formats of the tools track, a harness per format crate: every format of the crate's registry probes
//! the bytes, opens what it recognises, and the container is walked as the VFS walks it — facts, checks and
//! diagnostics, every view and every entry read (up to [`READ_MAX`]) and walked again, two levels deep — under
//! `ngfxe-testkit`'s fuzzing limits; then the crate's direct entry points.

use ngfxe_bytes::{IoError, Memory, Source};
use ngfxe_fmt_pm::geometry::Form;
use ngfxe_fmt_pm::{FileManager, Geometry, PmFile, Space, scan};
use ngfxe_fw_codec::is_chunk;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_fw_core::format::{Container, Format};
use ngfxe_fw_core::{Error, Limits, OpCtx};
use ngfxe_testkit::fw::{self, Bound, Reader};

use crate::{pick, take_u64};

/// The largest view or entry a walk reads (a hostile header may declare more; the formats refuse or bound it).
pub const READ_MAX: u64 = 1 << 20;
/// How deep a walk descends into what it read.
const DEPTH: u32 = 2;
/// Every read of a walk: at most [`READ_MAX`], the stated lengths not held.
const BOUND: Bound = Bound::Max(READ_MAX);

fn limits() -> Limits {
    ngfxe_testkit::fuzz_limits()
}

/// A compressed InstallShield file's chunks inflated in order, refused once past [`READ_MAX`] (the test kit links no
/// codec of its own).
fn chunks(input: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    for r in is_chunk::split_chunks(input).map_err(IoError::from)? {
        let chunk = input.get(r).ok_or(Error::Internal)?;
        is_chunk::inflate_chunk(chunk, &mut out).map_err(IoError::from)?;
        if out.len() as u64 > READ_MAX {
            return Err(Error::Internal);
        }
    }
    Ok(out)
}

/// Every format of `formats` over `b`, and what each opens, walked; the probe sees both ends of `b`.
fn walk(formats: &[Box<dyn Format>], b: &[u8], ctx: &OpCtx<'_>, depth: u32) {
    let src: Source = Memory::source(b.to_vec());
    let p = fw::both_ends(b, None);
    for f in formats {
        for c in fw::probe(f.as_ref(), &p) {
            if let Ok(container) = f.open(&src, &c, ctx) {
                walk_container(formats, container.as_ref(), ctx, depth);
            }
        }
    }
}

fn walk_container(formats: &[Box<dyn Format>], c: &dyn Container, ctx: &OpCtx<'_>, depth: u32) {
    let _ = (c.outcome(), c.checks().len(), c.diagnostics().len());
    let mut found = Vec::new();
    for i in 0..c.views().len().min(16) {
        if let Ok(v) = c.open_view(i, None, ctx)
            && let Some(EntrySource::Bytes(s)) = v.source
            && let Ok(bytes) = fw::read_within(&s, BOUND)
        {
            found.push(bytes);
        }
    }
    // each entry as the VFS materialises it: read, streamed, chunk-inflated, or cut from its shared stream
    let r = Reader::new(c).bounded(BOUND).chunks(&chunks);
    for i in 0..c.entries().len().min(64) {
        if c.entries()[i].len.is_some_and(|n| n > READ_MAX) {
            continue;
        }
        if let Ok(bytes) = r.entry(i, ctx) {
            found.push(bytes);
        }
    }
    if depth < DEPTH {
        for b in found {
            walk(formats, &b, ctx, depth + 1);
        }
    }
}

/// Probes, opens and walks `data` with `formats` under the fuzzing limits.
fn walk_all(formats: &[Box<dyn Format>], data: &[u8]) {
    let d = DefaultCtx::with_limits(limits());
    walk(formats, data, &d.ctx(), 0);
}

/// The installers (`ngfxe_fmt_installer`): the registry walked (launchers down to their cabinets), an InstallShield
/// header opened alone, and the PE, NE, PackageForTheWeb, WinZip, Wise, MS-CAB and InstallShield header readers.
pub fn installer(data: &[u8]) {
    use ngfxe_fmt_installer::{isc, mscf, ne, pe, pftw, winzip, wise};
    walk_all(&ngfxe_fmt_installer::formats(), data);
    let d = DefaultCtx::with_limits(limits());
    let _ = isc::IsCabinet::open(data, Vec::new(), &d.ctx());
    let _ = isc::Header::parse(data, &limits());
    let _ = isc::common_header(data);
    let _ = pe::parse(data, data.len() as u64);
    let _ = ne::parse(data, data.len() as u64);
    let _ = pftw::detect(data);
    let _ = pftw::settings(&pftw::deobfuscate(data));
    let _ = winzip::settings(data);
    let _ = wise::head(data);
    let _ = mscf::header(data);
}

/// The archives (`ngfxe_fmt_archive`): the registry walked (zip, 7z, gzip, NFP, IA metadata, RAR), and the zip directory, the
/// gzip member header (`ngfxe_fw_codec`'s), the 7z signature header and listing, the NFP tests, the SQLite carver and
/// the IA item reader.
pub fn archive(data: &[u8]) {
    use ngfxe_fmt_archive::{ia_meta, nfp, sevenz, zip};
    walk_all(&ngfxe_fmt_archive::formats(), data);
    let src: Source = Memory::source(data.to_vec());
    let l = limits();
    let _ = zip::read_directory(&src, &l);
    let _ = ngfxe_fw_codec::gzip::member_header(data);
    let _ = sevenz::signature_header(data);
    let _ = sevenz::read_listing(&src, &l);
    let _ = ngfxe_fmt_archive::rar::read_listing(&src, &l);
    let _ = nfp::looks_like_nfp(data, data.len() as u64);
    let _ = nfp::nfp_in_head(data);
    let _ = ia_meta::varint(data);
    let _ = ia_meta::db_header(data);
    let _ = ia_meta::carve(data);
    let _ = ia_meta::IaMeta::parse(data);
    let _ = ia_meta::item(data);
}

/// The Data Package formats (`ngfxe_fmt_dp`): the registry walked (`.dpc`, INIs, manifests), and the `.dpc`
/// directory, the INI reader and its consumers, the XML reader and the Care manifests, the product profiles, the NFP
/// index.
pub fn dp(data: &[u8]) {
    use ngfxe_fmt_dp::{care, dct3, dpc, ini, manifest, nfp, profile, xml};
    walk_all(&ngfxe_fmt_dp::formats(), data);
    let _ = dpc::parse_directory(data, data.len() as u64, &limits());
    let i = ini::Ini::parse(data);
    let _ = manifest::ProductTypeIni::from_ini(&i);
    let _ = manifest::ProductCodeIni::from_ini(&i);
    let _ = dct3::MarketIni::from_ini(&i);
    let _ = dct3::FlashUpdateIni::from_ini(&i);
    let _ = nfp::NfpHeader::from_ini(&i);
    let _ = ini::decode_text(data);
    let _ = xml::parse(data);
    let _ = care::Vpl::parse(data);
    let _ = care::Signatures::parse(data);
    let _ = care::ProductConfig::parse(data);
    let _ = care::VariantConfig::parse(data);
    let _ = dct3::profile_word(data);
    if let (Some(dict), Some(p)) = (profile::dictionary(data), profile::profile(data)) {
        let _ = profile::decode(&p, 0, &dict);
    }
    let _ = nfp::index(data);
}

/// The Phoenix containers (`ngfxe_fmt_phoenix`): the registry walked (views are read only up to [`READ_MAX`]: a view
/// can span gigabytes of holes), the parse under the fuzzing limits with the BB5 analysis over it, the header sniff and
/// token walk, FIASCO and the enciphered TDMA header.
pub fn phoenix(data: &[u8]) {
    use ngfxe_fmt_phoenix::{Phoenix, bb5, crypted, fiasco, header, sniff};
    walk_all(&ngfxe_fmt_phoenix::formats(), data);
    if let Ok(p) = Phoenix::parse(data, &limits()) {
        let _ = bb5::analyse(&p, data);
    }
    if let Some(s) = sniff(data, data.len() as u64) {
        let _ = header::walk_tokens(data, &s);
    }
    let _ = header::header_fields(data);
    let _ = fiasco::Fiasco::parse(data);
    let _ = fiasco::block_header(data);
    let _ = fiasco::header_sum_ok(data);
    let _ = crypted::header(data);
}

/// The PPM and UCP windows (`ngfxe_fmt_ppm`): the registry walked, the chunk walk, the FileManager content list and a
/// language pack's languages as the tools name them (`ngfxe_fw_kb`'s table).
pub fn ppm(data: &[u8]) {
    use ngfxe_fmt_ppm::{Ppm, fman, model};
    walk_all(&ngfxe_fmt_ppm::formats(), data);
    if let Ok(p) = Ppm::parse(data) {
        let _ = fman::entries(&p, data);
        let _ = fman::fman_chunk(&p);
        for name in p.languages() {
            let _ = ngfxe_fw_kb::languages::pack_language(&name);
        }
    }
    let _ = model::magic(data);
    let _ = fman::fman_crc(data);
}

/// A geometry of the shape the RH-20 builds have (one device, 80 record types), located in a synthetic MCU image.
fn geometry() -> Option<Geometry> {
    use ngfxe_testkit::synth::mcu::{McuSpec, image};
    use ngfxe_testkit::synth::pmm::{TablesSpec, lay_tables};
    let mut img = image(&McuSpec {
        len: 0x2_0000,
        ..McuSpec::typical(7)
    });
    let _ = lay_tables(&mut img, 0x8000, &TablesSpec::one_device(80));
    Geometry::locate(&img).ok()
}

/// Permanent memory (`ngfxe_fmt_pm`): the `.pm` text; the geometry locator over the bytes; the store scan and the
/// FileManager over hostile flash under a real geometry (selector bit 0), or over the input as a whole image with the
/// geometry in it (bit 1; with bit 2 a little-endian one), where each page is read once and the records are no more than the
/// image holds; a fragment index and one object decoded.
pub fn pm(data: &[u8]) {
    let (sel, rest) = pick(data);
    let _ = PmFile::parse(rest);
    let (form, base) = if sel & 4 == 4 {
        (Form::LITTLE, 0)
    } else {
        (Form::BIG, ngfxe_fmt_pm::geometry::FLASH_LO)
    };
    if let Ok(g) = Geometry::locate_as(form, rest)
        && sel & 2 == 2
    {
        let space = Space::of(form.order, base, rest);
        for d in 0..g.devices.len() {
            let s = scan(&space, &g, d);
            let mut pages: Vec<_> = s.pages.iter().map(|p| (p.addr, p.addr + p.sector)).collect();
            pages.sort_unstable();
            assert!(pages.windows(2).all(|w| w[0].1 <= w[1].0), "a page over another");
            assert!(s.records.len() <= rest.len() / 16, "{} records", s.records.len());
            let _ = (FileManager::read(&space, &s), ngfxe_fmt_pm::store::dead(&space, &g, d));
        }
    }
    if sel & 1 == 1
        && let Some(g) = geometry()
    {
        let mut flat = rest.to_vec();
        flat.resize(0x4000, 0xFF);
        let space = Space::flat(0x01FF_C000, &flat);
        let s = scan(&space, &g, 0);
        let _ = FileManager::read(&space, &s);
    }
    let _ = ngfxe_fmt_pm::store::fragment_index(rest, form.order);
    let (id, obj) = take_u64(rest, 2);
    let _ = ngfxe_fmt_pm::filemanager::decode_object(id as u16, obj, form.order);
}

/// Symbian images (`ngfxe_fmt_symbian`): the registry walked, the summary, the ROM, extension-ROM and ROFS headers,
/// the ROFS listing and the ROM directory walk; the input as a store, its streams, as a database, its rows, and as a
/// compressed text.
pub fn symbian(data: &[u8]) {
    use ngfxe_fmt_symbian::{database::Database, rofs, rom, romdir, scsu, store};
    walk_all(&ngfxe_fmt_symbian::formats(), data);
    let _ = ngfxe_fmt_symbian::summarise(data);
    let _ = ngfxe_fmt_symbian::format::ImageKind::of(data);
    let _ = rom::RomHeader::parse(data);
    let _ = rom::ExtRomHeader::parse(data);
    if let Some(h) = rofs::RofsHeader::parse(data) {
        let origin = rofs::origin(&h);
        let _ = rofs::listing(data, &h, origin, 10_000);
    }
    let (root, image) = take_u64(data, 4);
    let vm = romdir::VMem::one(0x8000_0000, image);
    let _ = romdir::walk(&vm, root as u32, 10_000);
    let _ = scsu::expand(data, None);
    let _ = scsu::expand(image, Some(root as usize));
    if let Some(s) = store::Store::open(data) {
        let _ = s.streams().filter_map(|n| s.stream(n)).count();
    }
    if let Some(mut text) = store::Direct::open(data).and_then(|s| s.named(root as u32)) {
        let _ = text.text();
    }
    if let Some(db) = Database::open(data) {
        for table in ["CONTACTS", "IDENTITYTABLE", "EMAILTABLE", "Event", "Type"] {
            assert!(db.rows(table).is_none_or(|r| r.rows.len() <= data.len()));
        }
    }
}
