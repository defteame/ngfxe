// SPDX-License-Identifier: MPL-2.0 AND BSD-2-Clause

//! The RAR 1.5–4.x archive structure (the 7-byte marker `Rar!` `1A 07 00`), read as libarchive's RAR reader reads it
//! (`libarchive/archive_read_support_format_rar.c`, libarchive 3.8.9: `archive_read_format_rar_read_header`,
//! `read_header`, its names; the BSD-2-Clause notice below, which this file keeps).
//!
//! ```text
//! block    HEAD_CRC u16le (the low half of the CRC-32 of the rest of the header) ‖ HEAD_TYPE u8 ‖ HEAD_FLAGS u16le
//!          ‖ HEAD_SIZE u16le ‖ [ADD_SIZE u32le: flag 0x8000, and always for a file] ‖ the rest of the header
//!          ‖ ADD_SIZE bytes of data
//! types    0x72 marker · 0x73 main · 0x74 file · 0x75 comment · 0x76 authenticity · 0x77 subblock
//!          · 0x78 recovery · 0x79 signature · 0x7A service (new subblock) · 0x7B end of archive
//! file     PACK_SIZE u32 ‖ UNP_SIZE u32 ‖ HOST_OS u8 ‖ FILE_CRC u32 ‖ FTIME u32 ‖ UNP_VER u8 ‖ METHOD u8
//!          ‖ NAME_SIZE u16 ‖ ATTR u32 ‖ [HIGH_PACK_SIZE u32, HIGH_UNP_SIZE u32: flag 0x0100] ‖ FILE_NAME ‖ …
//! ```
//!
//! A file's flags: 0x0001 / 0x0002 split before / after (a member of several volumes: listed, refused), 0x0004 a
//! password's (refused), 0x0010 solid (it continues the previous member's stream), 0x00E0 the dictionary (`0xE0` a
//! directory), 0x0100 64-bit sizes, 0x0200 a Unicode name (its name, a NUL, then its UTF-16 form encoded against it, as
//! libarchive decodes it). The method `0x30` is stored, `0x31`–`0x35` compressed by the coder whose version `UNP_VER`
//! names: 29 and 36 (RAR 2.9 and later: [`ngfxe_fw_codec::rar::unpack29`]) are read; 15, 20 and 26 (RAR 1.5 and 2.x)
//! are refused in words. A main header with its 0x0080 flag (encrypted headers) refuses the archive. The main and file
//! headers' CRCs are checked; the other blocks are skipped by their sizes.
//!
//! ```text
//! Copyright (c) 2003-2007 Tim Kientzle
//! Copyright (c) 2011 Andres Mejia
//! All rights reserved.
//!
//! Redistribution and use in source and binary forms, with or without
//! modification, are permitted provided that the following conditions
//! are met:
//! 1. Redistributions of source code must retain the above copyright
//!    notice, this list of conditions and the following disclaimer.
//! 2. Redistributions in binary form must reproduce the above copyright
//!    notice, this list of conditions and the following disclaimer in the
//!    documentation and/or other materials provided with the distribution.
//!
//! THIS SOFTWARE IS PROVIDED BY THE AUTHOR(S) ``AS IS'' AND ANY EXPRESS OR
//! IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES
//! OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED.
//! IN NO EVENT SHALL THE AUTHOR(S) BE LIABLE FOR ANY DIRECT, INDIRECT,
//! INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT
//! NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
//! DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
//! THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
//! (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF
//! THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
//! ```

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{le_u16, le_u32};
use ngfxe_fw_core::read::{bad, read_upto, short};
use ngfxe_fw_core::{Error, Limits, Source};

use super::{Member, Method, RAR};

/// The marker block.
pub(crate) const SIGNATURE: [u8; 7] = [0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x00];

const MARK_HEAD: u8 = 0x72;
const MAIN_HEAD: u8 = 0x73;
const FILE_HEAD: u8 = 0x74;
const NEWSUB_HEAD: u8 = 0x7A;
const ENDARC_HEAD: u8 = 0x7B;

const MHD_PASSWORD: u16 = 0x0080;
const HD_ADD_SIZE_PRESENT: u16 = 0x8000;

const FHD_SPLIT_BEFORE: u16 = 0x0001;
const FHD_SPLIT_AFTER: u16 = 0x0002;
const FHD_PASSWORD: u16 = 0x0004;
const FHD_SOLID: u16 = 0x0010;
const FHD_LARGE: u16 = 0x0100;
const FHD_UNICODE: u16 = 0x0200;
const DICTIONARY_MASK: u16 = 0x00E0;
const FILE_IS_DIRECTORY: u16 = 0x00E0;

const METHOD_STORE: u8 = 0x30;

/// The host systems whose attributes are DOS's (MS-DOS, OS/2, Windows), and DOS's directory bit.
const HOST_DOS: [u8; 3] = [0, 1, 2];
const ATTR_DOS_DIRECTORY: u32 = 0x10;
/// The Unix host, and its file type bits.
const HOST_UNIX: u8 = 3;
const UNIX_TYPE: u32 = 0o170_000;
const UNIX_DIRECTORY: u32 = 0o040_000;
const UNIX_LINK: u32 = 0o120_000;

/// The fixed part of a file header after the block's seven bytes.
const FILE_FIXED: usize = 25;

/// The members of the RAR 4 archive in `src` (its marker at 0), in archive order (module docs).
///
/// # Errors
/// [`Error::Format`]: a header that does not parse or whose CRC disagrees, encrypted headers, a data area past the
/// archive's end; a limit on the entries.
pub(crate) fn members(src: &Source, limits: &Limits) -> Result<Vec<Member>, Error> {
    let len = src.len();
    let mut out = Vec::new();
    let mut at = SIGNATURE.len() as u64;
    while at < len {
        let base = read_upto(src, at, 7)?;
        if base.len() < 7 {
            // an archive without its end block ends here (libarchive's reader takes it so)
            break;
        }
        let kind = base.get(2).copied().unwrap_or(0);
        let flags = le_u16(&base, 3).unwrap_or(0);
        let size = u64::from(le_u16(&base, 5).unwrap_or(0));
        if size < 7 {
            return Err(bad(RAR, at, "a block's size"));
        }
        let header = read_upto(src, at, size)?;
        if (header.len() as u64) < size {
            return Err(short(RAR, at, size.saturating_sub(header.len() as u64)));
        }
        let crc = le_u16(&header, 0).unwrap_or(0);
        let crc_ok = (crc32fast::hash(header.get(2..).unwrap_or_default()) & 0xFFFF) as u16 == crc;
        let mut next = at.saturating_add(size);
        match kind {
            MARK_HEAD => {}
            MAIN_HEAD => {
                if flags & MHD_PASSWORD != 0 {
                    return Err(Error::unsupported(
                        Some(RAR),
                        "a RAR archive whose headers a password protects",
                    ));
                }
                if !crc_ok {
                    return Err(bad(RAR, at, "the main header's CRC"));
                }
            }
            FILE_HEAD => {
                if !crc_ok {
                    return Err(bad(RAR, at, "a file header's CRC"));
                }
                let (mut m, packed) = file(&header, flags).map_err(|field| bad(RAR, at, field))?;
                let end = next.checked_add(packed).ok_or_else(|| bad(RAR, at, "a packed size"))?;
                if end > len {
                    return Err(short(RAR, next, end.saturating_sub(len)));
                }
                m.data = next..end;
                next = end;
                if out.len() as u64 >= limits.max_entries {
                    return Err(Error::Limit {
                        what: "entries per container",
                        limit: limits.max_entries,
                        needed: (out.len() as u64).saturating_add(1),
                    });
                }
                out.push(m);
            }
            ENDARC_HEAD => break,
            0x75..=0x79 | NEWSUB_HEAD => {
                if flags & HD_ADD_SIZE_PRESENT != 0 || kind == NEWSUB_HEAD {
                    let add = u64::from(le_u32(&header, 7).ok_or_else(|| bad(RAR, at, "a block's added size"))?);
                    next = next
                        .checked_add(add)
                        .ok_or_else(|| bad(RAR, at, "a block's added size"))?;
                }
            }
            _ => return Err(bad(RAR, at, "a block type RAR does not have")),
        }
        at = next;
    }
    Ok(out)
}

/// A file header (module docs): its member, and its packed size (its place is the caller's).
fn file(h: &[u8], flags: u16) -> Result<(Member, u64), &'static str> {
    if h.len() < 7 + FILE_FIXED {
        return Err("a file header shorter than its fields");
    }
    let field = |at: usize| le_u32(h, at).ok_or("a file header's field");
    let mut packed = u64::from(field(7)?);
    let mut size = u64::from(field(11)?);
    let host = h.get(15).copied().unwrap_or(0);
    let crc = field(16)?;
    let unp_ver = h.get(24).copied().unwrap_or(0);
    let method = h.get(25).copied().unwrap_or(0);
    let name_size = usize::from(le_u16(h, 26).ok_or("a file header's field")?);
    let attr = field(28)?;
    let mut p = 7 + FILE_FIXED;
    if flags & FHD_LARGE != 0 {
        packed |= u64::from(field(p)?) << 32;
        size |= u64::from(field(p.saturating_add(4))?) << 32;
        p = p.saturating_add(8);
    }
    let raw = h
        .get(p..p.saturating_add(name_size))
        .ok_or("a name runs past its header")?;
    let name = if flags & FHD_UNICODE != 0 {
        unicode_name(raw)
    } else {
        oem_name(raw)
    };
    let dir = flags & DICTIONARY_MASK == FILE_IS_DIRECTORY
        || (HOST_DOS.contains(&host) && attr & ATTR_DOS_DIRECTORY != 0)
        || (host == HOST_UNIX && attr & UNIX_TYPE == UNIX_DIRECTORY);
    let m = if dir {
        Method::None
    } else if flags & FHD_PASSWORD != 0 {
        Method::Encrypted
    } else if flags & (FHD_SPLIT_BEFORE | FHD_SPLIT_AFTER) != 0 {
        Method::Split
    } else if host == HOST_UNIX && attr & UNIX_TYPE == UNIX_LINK {
        Method::Refused("a link")
    } else if method == METHOD_STORE {
        Method::Stored
    } else if !(0x31..=0x35).contains(&method) {
        Method::Refused("a compression method RAR does not have")
    } else if unp_ver == 29 || unp_ver == 36 {
        Method::Rar29 {
            solid: flags & FHD_SOLID != 0,
        }
    } else {
        Method::Refused("compressed by RAR 1.5 or 2.x, whose coder this reader does not have")
    };
    Ok((
        Member {
            name,
            dir,
            size: if dir { 0 } else { size },
            crc: Some(crc),
            method: m,
            data: 0..0,
        },
        packed,
    ))
}

/// A name in the archiver's OEM code page (read as code page 437), its folders by `/`.
fn oem_name(raw: &[u8]) -> String {
    let n = ngfxe_fw_core::entry::Name::decode(raw, ngfxe_fw_core::entry::NameEnc::Cp437);
    n.display().replace('\\', "/")
}

/// A Unicode name (libarchive's decoding): the bytes to its NUL are the name in the OEM code page; after it, its UTF-16
/// form encoded against them; with no NUL, the name in UTF-8.
fn unicode_name(raw: &[u8]) -> String {
    let Some(nul) = raw.iter().position(|b| *b == 0) else {
        return String::from_utf8_lossy(raw).replace('\\', "/");
    };
    let end = raw.len();
    let byte = |i: usize| raw.get(i).copied().unwrap_or(0);
    let mut offset = nul.saturating_add(1);
    let high = if offset >= end {
        0u8
    } else {
        offset = offset.saturating_add(1);
        byte(offset.saturating_sub(1))
    };
    let mut units: Vec<u16> = Vec::new();
    let max = end;
    let (mut flagbyte, mut flagbits) = (0u8, 0u32);
    while offset < end && units.len() < max {
        if flagbits == 0 {
            flagbyte = byte(offset);
            offset = offset.saturating_add(1);
            flagbits = 8;
        }
        flagbits = flagbits.saturating_sub(2);
        match (flagbyte >> flagbits) & 3 {
            0 => {
                if offset >= end {
                    continue;
                }
                units.push(u16::from(byte(offset)));
                offset = offset.saturating_add(1);
            }
            1 => {
                if offset >= end {
                    continue;
                }
                units.push((u16::from(high) << 8) | u16::from(byte(offset)));
                offset = offset.saturating_add(1);
            }
            2 => {
                if offset.saturating_add(1) >= end {
                    offset = end;
                    continue;
                }
                units.push((u16::from(byte(offset.saturating_add(1))) << 8) | u16::from(byte(offset)));
                offset = offset.saturating_add(2);
            }
            _ => {
                if offset >= end {
                    continue;
                }
                let length = byte(offset);
                offset = offset.saturating_add(1);
                let (extra, hi) = if length & 0x80 != 0 {
                    if offset >= end {
                        continue;
                    }
                    offset = offset.saturating_add(1);
                    (byte(offset.saturating_sub(1)), high)
                } else {
                    (0, 0)
                };
                for _ in 0..usize::from(length & 0x7F) + 2 {
                    if units.len() >= max {
                        break;
                    }
                    let cp = units.len();
                    units.push((u16::from(hi) << 8) | u16::from(byte(cp).wrapping_add(extra)));
                }
            }
        }
    }
    // the decoded form ends at its first NUL unit (libarchive's string ends there)
    if let Some(z) = units.iter().position(|u| *u == 0) {
        units.truncate(z);
    }
    String::from_utf16_lossy(&units).replace('\\', "/")
}
