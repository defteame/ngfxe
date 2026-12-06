// SPDX-License-Identifier: MPL-2.0

//! The firmware tools' parsers below the container formats: MCU image facts, landmark signature files, the
//! decompressors, DCT4Crypt's dispatch and guards, the knowledge base's lookups, the VFS path grammar.

use ngfxe_fw_codec::deflate::Inflater;
use ngfxe_fw_codec::lzma::{LzmaDecoder, LzmaProps};
use ngfxe_fw_codec::mszip::MszipDecoder;
use ngfxe_fw_codec::{CodecLimits, is_chunk};
use ngfxe_fw_crypt::{guard, profile, region};
use ngfxe_fw_kb::{ciphers, dct3 as kb_dct3, designator, languages, products, tokens};
use ngfxe_fw_mcu::entry::{EntryRule, entry_decode};
use ngfxe_fw_mcu::ident::{Rule, identify_with};
use ngfxe_fw_mcu::sig::{self, SigSet};
use ngfxe_fw_mcu::{DCT4_LINK_BASE, checksum, dct3, header, image_facts, pmdir, scatter, span, uem, verify};
use ngfxe_fw_vfs::safe_path::sanitize_component;
use ngfxe_fw_vfs::{SafePath, path};

use crate::{pick, split_nul, take_u64, text};

/// Every fact of an MCU image (`ngfxe_fw_mcu`): the facts `--entry-only` prints, the entry, the checksum, the identity
/// under both rules, the header, the span, the RW scatter record, the decrypt oracles, the DCT-3 version and PPM
/// blocks, the PM directory, the UEM tables through their signature set, and the built-in landmark set resolved and
/// dumped.
pub fn mcu(data: &[u8]) {
    let base = DCT4_LINK_BASE;
    let _ = image_facts(data);
    let _ = entry_decode(data, base, EntryRule::DCT4);
    let _ = checksum::mcu_checksum(data, base);
    let _ = identify_with(data, base, Rule::Dct4);
    let _ = identify_with(data, base, Rule::Bb5);
    let _ = header::McuHeader::parse(data);
    let _ = span::mcu_span(data, base);
    let _ = scatter::scan(data, base);
    let _ = scatter::resolve(data, base);
    let _ = verify::end_pointer(data, base);
    let _ = verify::checksum(data, base);
    let _ = verify::banner(data, base);
    let _ = dct3::version(data);
    let _ = dct3::ppm_header(data);
    let _ = dct3::identify(data, data.len() / 2);
    let _ = pmdir::find(data);
    if let Ok(set) = SigSet::from_def(&sig::DCT4_UEM) {
        let _ = uem::locate(data, &set);
    }
    if let Ok(set) = SigSet::from_def(&sig::DCT4) {
        let res = set.resolve_all(data);
        let _ = set.sigdump(&res, None);
    }
}

/// A deterministic image to resolve a signature file over (no firmware byte: a linear congruence).
fn filler(len: usize) -> Vec<u8> {
    let mut x: u32 = 0x1234_5678;
    (0..len)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8
        })
        .collect()
}

/// `--signatures FILE` (`ngfxe.signatures/1`, `SigSet::parse`): a set that reads is resolved over a synthetic image
/// (the bytes after the first NUL, or a filler) and dumped as `[sigdump]` does.
pub fn signatures(data: &[u8]) {
    let (file, img) = split_nul(data);
    if let Ok(set) = SigSet::parse(&text(file)) {
        let img = if img.is_empty() {
            filler(64 * 1024)
        } else {
            img.to_vec()
        };
        let res = set.resolve_all(&img);
        let _ = set.sigdump(&res, Some("fuzz"));
        for r in 0..res.len().min(4) {
            let _ = set.resolve_one(r, &img);
        }
    }
}

/// The decompressors (`ngfxe_fw_codec`) under 1 MiB of output and 64 MiB of working set, through the entry points the
/// readers use: the streaming DEFLATE inflater, MSZIP blocks, InstallShield chunk streams, the LZMA streaming decoder
/// with an exact size, and LZX with the `lzx-unwinds` feature.
pub fn codec(data: &[u8]) {
    let limits = CodecLimits {
        output: 1 << 20,
        working_set: 1 << 26,
    };
    let (sel, rest) = pick(data);
    let (size, body) = take_u64(rest, 2);
    match sel % 5 {
        0 => {
            if let Ok(mut inf) = Inflater::new(&limits) {
                let _ = inf.feed(body, false, &mut |_| Ok(()));
            }
        }
        1 => {
            // blocks of the given lengths ("CK" and the DEFLATE data), each declaring up to 32 KiB out
            if let Ok(mut d) = MszipDecoder::new(&limits) {
                let mut at = body;
                while at.len() > 2 {
                    let (n, tail) = take_u64(at, 2);
                    let n = (n as usize).min(tail.len());
                    let (block, next) = tail.split_at(n);
                    let _ = d.decode_block(block, (size as u16).min(0x8000), &mut |_| Ok(()));
                    at = next;
                }
            }
        }
        2 => {
            if let Ok(ranges) = is_chunk::split_chunks(body) {
                let mut out = Vec::new();
                for r in ranges {
                    if let Some(chunk) = body.get(r) {
                        let _ = is_chunk::inflate_chunk(chunk, &mut out);
                    }
                    if out.len() > 1 << 20 {
                        break;
                    }
                }
            }
        }
        3 => {
            if body.len() >= 5
                && let Ok(props) = LzmaProps::parse(&body[..5])
                && let Ok(mut dec) = LzmaDecoder::new(props, size.min(1 << 16), &limits)
            {
                let (mut input, mut out) = (&body[5..], vec![0u8; 1 << 12]);
                while !dec.is_done() {
                    match dec.decode(input, &mut out, true) {
                        Ok(s) if s.consumed > 0 || s.produced > 0 => {
                            input = input.get(s.consumed..).unwrap_or_default()
                        }
                        _ => break,
                    }
                }
            }
        }
        _ => lzx(sel, size, body),
    }
}

#[cfg(feature = "lzx-unwinds")]
fn lzx(sel: u8, size: u64, body: &[u8]) {
    use ngfxe_fw_codec::lzx::LzxDecoder;
    if let Ok(mut d) = LzxDecoder::new(15 + (sel >> 4) % 7) {
        let _ = d.decode_block(body, (size as u16).min(0x8000), &mut |_| Ok(()));
    }
}

#[cfg(not(feature = "lzx-unwinds"))]
fn lzx(_sel: u8, _size: u64, _body: &[u8]) {}

/// DCT4Crypt's inputs (`ngfxe_fw_crypt`): the cipher dispatch from `C2`/`C3` values (split at NULs), the flat-MCU
/// dispatch and the header tests, the plaintext guards, the crypt range.
pub fn crypt(data: &[u8]) {
    let (sel, rest) = pick(data);
    match sel % 3 {
        0 => {
            let (c2, more) = split_nul(rest);
            let c3: Vec<&[u8]> = more.split(|b| *b == 0).collect();
            let _ = ngfxe_fw_crypt::dispatch(Some(c2), &c3);
            let _ = ngfxe_fw_crypt::dispatch(None, &c3);
        }
        1 => {
            let _ = ngfxe_fw_crypt::dispatch_flat_mcu(rest);
            let _ = profile::is_dct4_mcu_header(rest);
            let _ = profile::is_tiku_mcu_header(rest);
            let _ = guard::mcu(rest, DCT4_LINK_BASE, rest.len() as u64);
        }
        _ => {
            let (a, r) = take_u64(rest, 4);
            let (b, r) = take_u64(r, 8);
            let (c, r) = take_u64(r, 4);
            let (d, _) = take_u64(r, 4);
            let _ = region::mcu_crypt_range(a as u32, b, c as u32, d as u32);
        }
    }
}

/// The knowledge base's lookups (`ngfxe_fw_kb`): designators and their compound forms, DCT-3 names and file roles,
/// products, a language pack's names for its languages, platform tokens, cipher profiles.
pub fn kb(data: &[u8]) {
    let t = text(data);
    let _ = languages::pack_language(&t);
    let _ = designator::normalise(&t);
    let _ = designator::designators(&t);
    let _ = kb_dct3::normalise(&t);
    let _ = kb_dct3::is_prefix(&t);
    let _ = kb_dct3::file_role(&t);
    let _ = products::find(&t);
    let _ = tokens::c2(data);
    let _ = tokens::c3(data);
    let (a, b) = split_nul(data);
    let _ = ciphers::serving(a, b);
    let _ = ciphers::family_fallback(a);
}

/// The VFS path grammar (`ngfxe_fw_vfs::path`) and the safe output paths (`safe_path`).
pub fn vfs_path(data: &[u8]) {
    let t = text(data);
    let _ = path::split(&t);
    let _ = path::parse_inner(&t);
    let _ = path::parse_segment(&t, 0);
    let _ = sanitize_component(&t);
    let _ = SafePath::new(t.split('/'));
}
