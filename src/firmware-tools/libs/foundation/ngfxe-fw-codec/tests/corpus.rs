// SPDX-License-Identifier: MPL-2.0

//! The codecs on real bytes, as loud-skip trials: each needs `NGFXE_CORPUS` (the firmware corpus) and is *ignored* with
//! the reason in its name when it is absent, or fails when `NGFXE_REQUIRE_CORPUS` is set. Every input is verified
//! against the corpus `SHA256SUMS` first.
//!
//! The containers are walked by small readers written here from the formats as measured, independent of the format
//! crates, so the codecs see exactly the bytes a real package hands them.

use std::fmt::Display;

use exact::decode_exact;
use ngfxe_digest::{Hex, sha256_hex};
use ngfxe_fw_codec::lzma::{LzmaDecoder, LzmaProps};
use ngfxe_fw_codec::mszip::MszipDecoder;
use ngfxe_fw_codec::{CodecError, CodecLimits, is_chunk};
use ngfxe_testkit::corpus::{Corpus, Root};
use ngfxe_testkit::reference::cfdata_csum;
use ngfxe_testkit::sums::Sha256Sums;
use ngfxe_testkit::synth::pftw::deobfuscate;
#[cfg(not(feature = "lzx"))]
use ngfxe_testkit::trial::Trial;
use ngfxe_testkit::trial::{self, Checks, Failed};

#[path = "support/exact.rs"]
mod exact;

/// A family-A (PackageForTheWeb) data package installer of the corpus: a PE, `u32 L`, the settings blob, an MS-CAB.
const LAUNCHER: &str = "2-firmware/packages-downloaded/RH-20_DP_ver_7_0_mcusw_04_08-Mar10-171253.exe";
/// An extracted InstallShield set with its file table dumped by a dump tool (`filelist.txt`).
const IS_SET: &str = "2-firmware/mcusw-workdir";
/// A DPcompactor LZMA `.dpc`.
const DPC: &str = "2-firmware/extracted/rh20-mcusw-05.15/archive.dpc";

fn fail<E: Display>(e: E) -> Failed {
    Failed::from(e.to_string())
}

fn u16le(b: &[u8], at: usize) -> Result<u16, Failed> {
    b.get(at..at + 2)
        .map(|x| u16::from_le_bytes([x[0], x[1]]))
        .ok_or_else(|| fail(format!("u16 at {at} is past the end")))
}

fn u32le(b: &[u8], at: usize) -> Result<u32, Failed> {
    b.get(at..at + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .ok_or_else(|| fail(format!("u32 at {at} is past the end")))
}

fn read(c: &Corpus, sums: &Sha256Sums, rel: &str) -> Result<Vec<u8>, Failed> {
    c.read_verified(rel, sums).map_err(fail)
}

/// The PE overlay start: the end of the furthest section's raw data.
fn pe_overlay(d: &[u8]) -> Result<usize, Failed> {
    if d.get(..2) != Some(b"MZ") {
        return Err(fail("not MZ"));
    }
    let e = u32le(d, 0x3C)? as usize;
    if d.get(e..e + 4) != Some(b"PE\0\0") {
        return Err(fail("no PE header"));
    }
    let nsec = usize::from(u16le(d, e + 6)?);
    let optsz = usize::from(u16le(d, e + 20)?);
    let table = e + 24 + optsz;
    let mut end = 0usize;
    for i in 0..nsec {
        let h = table + 40 * i;
        let (size, ptr) = (u32le(d, h + 16)? as usize, u32le(d, h + 20)? as usize);
        if size > 0 {
            end = end.max(ptr + size);
        }
    }
    Ok(end)
}

struct CabFile {
    name: String,
    size: u32,
    uoff: u32,
}

struct Cab<'a> {
    cb_cabinet: u32,
    type_compress: u16,
    files: Vec<CabFile>,
    blocks: Vec<(u32, &'a [u8], u16)>,
}

/// An MSZIP folder decoded whole into one buffer, each block's DEFLATE stream reaching back into the bytes before it:
/// the oracle the ring decoder is held to (`miniz_oxide` directly, no code of the crate).
fn folder_whole(blocks: &[(u32, &[u8], u16)]) -> Result<Vec<u8>, Failed> {
    use miniz_oxide::inflate::TINFLStatus;
    use miniz_oxide::inflate::core::inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    use miniz_oxide::inflate::core::{DecompressorOxide, decompress};
    let total: usize = blocks.iter().map(|(_, _, n)| usize::from(*n)).sum();
    let mut out = vec![0u8; total];
    let mut state = Box::<DecompressorOxide>::default();
    let mut pos = 0usize;
    for (i, (_, data, n)) in blocks.iter().enumerate() {
        let deflate = data
            .strip_prefix(b"CK")
            .ok_or_else(|| fail(format!("block {i}: no CK")))?;
        let end = pos + usize::from(*n);
        state.init();
        let (status, _, written) = decompress(
            &mut state,
            deflate,
            &mut out[..end],
            pos,
            TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
        );
        if status != TINFLStatus::Done || written != usize::from(*n) {
            return Err(fail(format!("block {i}: {status:?}, {written} of {n} bytes")));
        }
        pos = end;
    }
    Ok(out)
}

/// An MS-CAB with one folder and no reserve areas.
fn read_cab(b: &[u8]) -> Result<Cab<'_>, Failed> {
    if b.get(..8) != Some(b"MSCF\0\0\0\0") || b.get(0x18..0x1A) != Some(&[3, 1]) {
        return Err(fail("not an MSCF 1.3 header"));
    }
    let cb_cabinet = u32le(b, 8)?;
    let coff_files = u32le(b, 0x10)? as usize;
    let (cfolders, cfiles, flags) = (u16le(b, 0x1A)?, u16le(b, 0x1C)?, u16le(b, 0x1E)?);
    if cfolders != 1 || flags != 0 {
        return Err(fail(format!("one folder, no flags expected ({cfolders}, {flags:#x})")));
    }
    let coff_cab_start = u32le(b, 0x24)? as usize;
    let cdata = u16le(b, 0x28)?;
    let type_compress = u16le(b, 0x2A)?;
    let mut files = Vec::new();
    let mut at = coff_files;
    for _ in 0..cfiles {
        let (size, uoff) = (u32le(b, at)?, u32le(b, at + 4)?);
        let name_start = at + 16;
        let nul = b
            .get(name_start..)
            .and_then(|r| r.iter().position(|&c| c == 0))
            .ok_or_else(|| fail("CFFILE name without NUL"))?;
        let name = String::from_utf8_lossy(&b[name_start..name_start + nul]).into_owned();
        files.push(CabFile { name, size, uoff });
        at = name_start + nul + 1;
    }
    let mut blocks = Vec::new();
    let mut at = coff_cab_start;
    for _ in 0..cdata {
        let csum = u32le(b, at)?;
        let cb_data = usize::from(u16le(b, at + 4)?);
        let cb_uncomp = u16le(b, at + 6)?;
        let data = b
            .get(at + 8..at + 8 + cb_data)
            .ok_or_else(|| fail("a CFDATA block runs past the end"))?;
        blocks.push((csum, data, cb_uncomp));
        at += 8 + cb_data;
    }
    Ok(Cab {
        cb_cabinet,
        type_compress,
        files,
        blocks,
    })
}

fn mszip_launcher(c: &Corpus, k: &mut Checks) -> Result<(), Failed> {
    let sums = c.sums().map_err(fail)?;
    let exe = read(c, &sums, LAUNCHER)?;
    let overlay = pe_overlay(&exe)?;
    k.eq("overlay offset (PFTW 4.1 cluster)", overlay, 0x47000)?;
    let l = u32le(&exe, overlay)? as usize;
    let blob = exe.get(overlay + 4..overlay + 4 + l).ok_or_else(|| fail("blob"))?;
    let plain = deobfuscate(blob);
    k.eq("settings blob magic", &plain[..4], b"SCG\x01".as_slice())?;
    let cab_bytes = &exe[overlay + 4 + l..];
    let cab = read_cab(cab_bytes)?;
    k.eq("blob +4 = cbCabinet (ScgCabSize)", u32le(&plain, 4)?, cab.cb_cabinet)?;
    k.eq("typeCompress (MSZIP)", cab.type_compress & 0xF, 1)?;
    let bad_sums = cab
        .blocks
        .iter()
        .filter(|(csum, data, uncomp)| *csum != 0 && *csum != cfdata_csum(data, *uncomp))
        .count();
    k.eq("CFDATA checksum failures", bad_sums, 0)?;

    let limits = CodecLimits::default();
    // the 64 KiB ring, the window carried across per-block resets
    let mut r = MszipDecoder::new(&limits).map_err(fail)?;
    let mut folder_r = Vec::new();
    for (i, (_, data, uncomp)) in cab.blocks.iter().enumerate() {
        r.decode_block(data, *uncomp, &mut |p| {
            folder_r.extend_from_slice(p);
            Ok(())
        })
        .map_err(|e| fail(format!("block {i}: {e}")))?;
    }
    let total: u64 = cab.files.iter().map(|f| u64::from(f.size)).sum();
    k.eq("folder length = sum of CFFILE sizes", folder_r.len() as u64, total)?;
    // the whole folder in one buffer gives identical bytes (on real data)
    k.ok(
        "the whole-folder decode equals the ring's",
        folder_whole(&cab.blocks)? == folder_r,
    )?;

    // the members: InstallShield volumes carry ISc(, and the InstallShield runtime equals the corpus's copy
    for f in &cab.files {
        let member = &folder_r[f.uoff as usize..(f.uoff + f.size) as usize];
        let base = f.name.rsplit('\\').next().unwrap_or(&f.name).to_ascii_lowercase();
        if base == "data1.hdr" || base == "data2.cab" || base == "data1.cab" {
            k.eq(&format!("{base} starts with ISc("), &member[..4], b"ISc(".as_slice())?;
        }
        if base == "engine32.cab" || base == "setup.exe" {
            let rel = format!("{IS_SET}/Disk1/{base}");
            let want = sums.get(&rel).map(|d| Hex(d.as_slice()).to_string());
            k.eq(
                &format!("{base} equals {rel}"),
                Some(sha256_hex(member).to_string()),
                want,
            )?;
        }
    }
    // measured on this launcher: 1,571 blocks, 9 members, a 51,469,961-byte folder
    k.eq(
        "blocks, members, folder bytes",
        (cab.blocks.len(), cab.files.len(), total),
        (1_571, 9, 51_469_961),
    )?;
    Ok(())
}

struct IsFile {
    name: String,
    flags: u32,
    expanded: u64,
    compressed: u64,
    offset: u64,
    volume: u32,
    md5: String,
}

/// A dump tool's file table: `idx name flg exp comp off vol dir md5` (name may hold spaces).
fn read_filelist(text: &str) -> Result<Vec<IsFile>, Failed> {
    let mut out = Vec::new();
    let mut in_table = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("idx ") {
            in_table = true;
            continue;
        }
        if !in_table || t.is_empty() {
            continue;
        }
        let f: Vec<&str> = t.split_whitespace().collect();
        if f.len() < 9 {
            return Err(fail(format!("filelist line: {t}")));
        }
        let n = f.len();
        let p = |s: &str| s.parse::<u64>().map_err(fail);
        out.push(IsFile {
            name: f[1..n - 7].join(" "),
            flags: p(f[n - 7])? as u32,
            expanded: p(f[n - 6])?,
            compressed: p(f[n - 5])?,
            offset: p(f[n - 4])?,
            volume: p(f[n - 3])? as u32,
            md5: f[n - 1].to_owned(),
        });
    }
    Ok(out)
}

fn is_chunks(c: &Corpus, k: &mut Checks) -> Result<(), Failed> {
    let sums = c.sums().map_err(fail)?;
    let list = read(c, &sums, &format!("{IS_SET}/filelist.txt"))?;
    let files = read_filelist(&String::from_utf8_lossy(&list))?;
    let vol1 = read(c, &sums, &format!("{IS_SET}/Disk1/data1.cab"))?;
    let vol2 = read(c, &sums, &format!("{IS_SET}/Disk1/data2.cab"))?;
    let (mut decoded, mut bytes, mut chunks) = (0usize, 0u64, 0usize);
    for f in &files {
        // compressed (4), not split (1), not an invalid placeholder (8), with bytes
        if f.flags & 4 == 0 || f.flags & 9 != 0 || f.expanded == 0 {
            continue;
        }
        let vol = match f.volume {
            1 => &vol1,
            2 => &vol2,
            v => return Err(fail(format!("{}: volume {v} is not in this set", f.name))),
        };
        let stream = vol
            .get(f.offset as usize..(f.offset + f.compressed) as usize)
            .ok_or_else(|| fail(format!("{}: past the end of its volume", f.name)))?;
        // chunk by chunk, each from a fresh state: every non-final chunk 32 KiB, the whole the expanded size
        let ranges = is_chunk::split_chunks(stream).map_err(|e| fail(format!("{}: {e}", f.name)))?;
        let mut data = Vec::new();
        for (i, r) in ranges.iter().enumerate() {
            let rep = is_chunk::inflate_chunk(&stream[r.clone()], &mut data)
                .map_err(|e| fail(format!("{} chunk {i}: {e}", f.name)))?;
            if i + 1 < ranges.len() && rep.produced != is_chunk::CHUNK_OUT {
                return Err(fail(format!("{} chunk {i}: {} bytes", f.name, rep.produced)));
            }
        }
        k.eq(&format!("{} expanded size", f.name), data.len() as u64, f.expanded)?;
        let md5 = Hex(&ngfxe_digest::md5(&data)).to_string();
        k.eq(&format!("{} IsMd5", f.name), md5, f.md5.clone())?;
        decoded += 1;
        bytes += f.expanded;
        chunks += ranges.len();
    }
    // measured on this set: 214 of 233 files are compressed, unsplit and non-empty; 1,785 chunks
    k.eq(
        "files decoded, bytes, chunks",
        (decoded, bytes, chunks),
        (214, 52_947_688, 1_785),
    )?;
    Ok(())
}

fn dpc(c: &Corpus, k: &mut Checks) -> Result<(), Failed> {
    let sums = c.sums().map_err(fail)?;
    let d = read(c, &sums, DPC)?;
    let props = LzmaProps::parse(&d).map_err(fail)?;
    k.eq("properties byte", props.props, 0x5D)?;
    let count = u32le(&d, 5)? as usize;
    let mut at = 9usize;
    let mut total = 0u64;
    for _ in 0..count {
        let namelen = u32le(&d, at)? as usize;
        let name = d.get(at + 4..at + 4 + namelen).ok_or_else(|| fail("name"))?;
        k.ok("printable member name", name.iter().all(|b| (0x20..0x7F).contains(b)))?;
        let (z1, size, z2) = (
            u32le(&d, at + 4 + namelen)?,
            u32le(&d, at + 8 + namelen)?,
            u32le(&d, at + 12 + namelen)?,
        );
        k.ok("reserved directory words are zero", z1 == 0 && z2 == 0)?;
        total += u64::from(size);
        at += 16 + namelen;
    }
    let stream = &d[at..];
    let limits = CodecLimits::default();
    let (one, consumed) = decode_exact(props, stream, total, &limits).map_err(fail)?;
    k.eq("decoded length = directory total", one.len() as u64, total)?;
    k.ok("the stream fits the file", consumed <= stream.len())?;
    // the streaming decoder, 1 MiB of input and 256 KiB of output at a time, gives the same bytes
    let mut dec = LzmaDecoder::new(props, total, &limits).map_err(fail)?;
    let mut out = Vec::with_capacity(total as usize);
    let mut buf = vec![0u8; 256 * 1024];
    let mut pos = 0usize;
    while !dec.is_done() {
        let end = (pos + (1 << 20)).min(stream.len());
        let s = dec
            .decode(&stream[pos..end], &mut buf, end == stream.len())
            .map_err(fail)?;
        out.extend_from_slice(&buf[..s.produced]);
        pos += s.consumed;
    }
    k.ok("in slices equals at once", out == one)?;
    // the trap is unrepresentable, and a short stream is an error, never a short success
    let cut = &stream[..stream.len() - 4096];
    let short = decode_exact(props, cut, total, &limits).map(|(d, _)| d.len());
    k.ok(
        &format!("a cut stream is Truncated ({short:?})"),
        matches!(short, Err(CodecError::Truncated { .. })),
    )?;
    // measured on this archive: 1,196 members, 205,861,133 bytes from a 22,585,702-byte stream that ends the file
    k.eq("members, bytes", (count, total), (1_196, 205_861_133))?;
    k.eq("the stream ends the file", consumed, stream.len())?;
    Ok(())
}

#[cfg(feature = "lzx")]
fn lzx_engine(c: &Corpus, k: &mut Checks) -> Result<(), Failed> {
    use ngfxe_fw_codec::lzx::LzxDecoder;
    let sums = c.sums().map_err(fail)?;
    let bytes = read(c, &sums, &format!("{IS_SET}/Disk1/engine32.cab"))?;
    let cab = read_cab(&bytes)?;
    k.eq("typeCompress (LZX)", cab.type_compress & 0xF, 3)?;
    let window = ((cab.type_compress >> 8) & 0x1F) as u8;
    k.eq("LZX window bits", window, 21)?;
    let bad_sums = cab
        .blocks
        .iter()
        .filter(|(csum, data, uncomp)| *csum != 0 && *csum != cfdata_csum(data, *uncomp))
        .count();
    k.eq("CFDATA checksum failures", bad_sums, 0)?;
    let mut dec = LzxDecoder::new(window).map_err(fail)?;
    let mut folder = Vec::new();
    for (i, (_, data, uncomp)) in cab.blocks.iter().enumerate() {
        dec.decode_block(data, *uncomp, &mut |p| {
            folder.extend_from_slice(p);
            Ok(())
        })
        .map_err(|e| fail(format!("block {i}: {e}")))?;
    }
    let total: u64 = cab.files.iter().map(|f| u64::from(f.size)).sum();
    k.eq("folder length = sum of CFFILE sizes", folder.len() as u64, total)?;
    for f in &cab.files {
        let lower = f.name.to_ascii_lowercase();
        if lower.ends_with(".dll") || lower.ends_with(".exe") {
            let at = f.uoff as usize;
            k.eq(
                &format!("{} starts with MZ", f.name),
                &folder[at..at + 2],
                b"MZ".as_slice(),
            )?;
        }
    }
    k.eq(
        "blocks, members, folder bytes",
        (cab.blocks.len(), cab.files.len(), total),
        (41, 9, 1_317_544),
    )?;
    Ok(())
}

fn main() {
    let lzx_name = "lzx: the InstallShield engine cabinet (LZX:21) decodes, every member where it belongs";
    #[cfg(feature = "lzx")]
    let lzx = trial::root_trial(
        lzx_name,
        Root::Corpus,
        &[&format!("{IS_SET}/Disk1/engine32.cab")],
        lzx_engine,
    );
    #[cfg(not(feature = "lzx"))]
    let lzx = Trial::test(format!("{lzx_name} [unavailable: feature lzx is off]"), || {
        Err(Failed::from("run with --features lzx"))
    })
    .with_ignored_flag(true);
    trial::run(vec![
        trial::root_trial(
            "mszip: a family-A launcher's cabinet decodes; the ring and a whole-folder decode agree",
            Root::Corpus,
            &[LAUNCHER, "SHA256SUMS"],
            mszip_launcher,
        ),
        trial::root_trial(
            "is-chunk: every compressed file of an InstallShield set matches its descriptor MD5",
            Root::Corpus,
            &[&format!("{IS_SET}/filelist.txt"), &format!("{IS_SET}/Disk1/data2.cab")],
            is_chunks,
        ),
        trial::root_trial(
            "lzma: a DPcompactor archive.dpc decodes to exactly its directory's total",
            Root::Corpus,
            &[DPC, "SHA256SUMS"],
            dpc,
        ),
        lzx,
    ]);
}
