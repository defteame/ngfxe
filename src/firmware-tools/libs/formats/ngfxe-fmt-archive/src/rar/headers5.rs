// SPDX-License-Identifier: MPL-2.0

//! RAR 5's archive structure (the 8-byte signature `Rar!` `1A 07 01 00`): its header blocks, read as RARLAB's *RAR 5.0
//! archive format* technical note describes them (`rarlab.com/technote.htm`: a description of the container, read for
//! its facts \[R\]; it describes no compression method).
//!
//! ```text
//! block    CRC32 u32le (of the size field and the header) ‖ header size vint ‖ type vint ‖ flags vint
//!          ‖ [extra area size vint: flag 0x0001] ‖ [data size vint: flag 0x0002] ‖ the type's fields ‖ the extra area
//!          ‖ the data area (data size bytes)
//! types    1 main archive · 2 file · 3 service · 4 archive encryption · 5 end of archive
//! vint     seven bits a byte, low first, the high bit set where another byte follows (at most ten)
//! ```
//!
//! A file header gives a member: its flags (0x0001 a directory, 0x0002 a modification time, 0x0004 a CRC-32 of its
//! data, 0x0008 its size unknown), its size, its attributes, its compression information (bits 0–5 the algorithm's
//! version, 0 for RAR 5's own; bit 6 solid; bits 7–9 the method, 0 stored; bits 10–14 the dictionary, 128 KiB shifted
//! by them), its host system and its name (UTF-8, `/` between folders); its extra records: encryption (0x01: the
//! member is refused), a hash (0x02), times, a redirection (0x05: a link, refused). Encrypted headers (type 4)
//! refuse the archive; a member split across volumes (block flags 0x0008, 0x0010) is listed and refused.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::le_u32;
use ngfxe_fw_core::read::{bad, read_upto, short};
use ngfxe_fw_core::{Error, Limits, Source};

use super::{Member, Method, RAR};

/// The signature.
pub(crate) const SIGNATURE: [u8; 8] = [0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x01, 0x00];

/// The block flags (the technote's "header flags").
const HFL_EXTRA: u64 = 0x0001;
const HFL_DATA: u64 = 0x0002;
const HFL_SPLIT_BEFORE: u64 = 0x0008;
const HFL_SPLIT_AFTER: u64 = 0x0010;

/// The header types.
const HEAD_FILE: u64 = 2;
const HEAD_CRYPT: u64 = 4;
const HEAD_END: u64 = 5;

/// The file flags.
const FILE_DIRECTORY: u64 = 0x0001;
const FILE_UTIME: u64 = 0x0002;
const FILE_CRC32: u64 = 0x0004;
const FILE_UNKNOWN_SIZE: u64 = 0x0008;

/// The extra records of a file header.
const EX_CRYPT: u64 = 0x01;
const EX_REDIR: u64 = 0x05;

/// The largest header read (RAR 5 limits a header to 2 MiB).
const HEADER_MAX: u64 = 2 << 20;
/// The largest dictionary taken (RAR 5's own coder: 4 GiB in the format; libarchive's reader takes 64 MiB).
const WINDOW_MAX: u64 = 64 << 20;

/// A cursor over a header's bytes.
struct Cursor<'b> {
    b: &'b [u8],
    at: usize,
}

impl Cursor<'_> {
    fn vint(&mut self) -> Result<u64, &'static str> {
        let mut v = 0u64;
        for k in 0..10u32 {
            let byte = *self.b.get(self.at).ok_or("a number runs past its header")?;
            self.at = self.at.saturating_add(1);
            v |= u64::from(byte & 0x7F).checked_shl(k.saturating_mul(7)).unwrap_or(0);
            if byte & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err("a number longer than ten bytes")
    }

    fn u32(&mut self) -> Result<u32, &'static str> {
        let v = le_u32(self.b, self.at).ok_or("a field runs past its header")?;
        self.at = self.at.saturating_add(4);
        Ok(v)
    }

    fn take(&mut self, n: usize) -> Result<&[u8], &'static str> {
        let end = self.at.checked_add(n).ok_or("a field's length")?;
        let s = self.b.get(self.at..end).ok_or("a field runs past its header")?;
        self.at = end;
        Ok(s)
    }
}

/// The members of the RAR 5 archive in `src` (its signature at 0), in archive order (module docs).
///
/// # Errors
/// [`Error::Format`]: a header that does not parse or whose CRC-32 disagrees, a data area past the archive's end;
/// [`Error::Unsupported`] for encrypted headers; a limit on the entries.
pub(crate) fn members(src: &Source, limits: &Limits) -> Result<Vec<Member>, Error> {
    let len = src.len();
    let mut out = Vec::new();
    let mut at = SIGNATURE.len() as u64;
    while at < len {
        // the CRC and the size field: at most 4 + 10 bytes
        let lead = read_upto(src, at, 14)?;
        let mut c = Cursor { b: &lead, at: 4 };
        let crc = le_u32(&lead, 0).ok_or_else(|| short(RAR, at, 4))?;
        let size = c.vint().map_err(|w| bad(RAR, at, w))?;
        if size == 0 || size > HEADER_MAX {
            return Err(bad(RAR, at, "a header's size"));
        }
        let header_start = at.saturating_add(c.at as u64);
        let header_end = header_start.saturating_add(size);
        // what the CRC covers: the size field and the header
        let covered_at = at.saturating_add(4);
        let covered_len = header_end.saturating_sub(covered_at);
        let covered = read_upto(src, covered_at, covered_len)?;
        if (covered.len() as u64) < covered_len {
            return Err(short(RAR, at, covered_len.saturating_sub(covered.len() as u64)));
        }
        if crc32fast::hash(&covered) != crc {
            return Err(bad(RAR, at, "a header's CRC-32"));
        }
        let header = covered.get(c.at.saturating_sub(4)..).unwrap_or_default();
        let mut h = Cursor { b: header, at: 0 };
        let parsed = (|| -> Result<(u64, u64, u64, u64), &'static str> {
            let kind = h.vint()?;
            let flags = h.vint()?;
            let extra = if flags & HFL_EXTRA != 0 { h.vint()? } else { 0 };
            let data = if flags & HFL_DATA != 0 { h.vint()? } else { 0 };
            Ok((kind, flags, extra, data))
        })();
        let (kind, flags, extra_size, data_size) = parsed.map_err(|w| bad(RAR, at, w))?;
        let data_end = header_end
            .checked_add(data_size)
            .ok_or_else(|| bad(RAR, at, "a data area's size"))?;
        if data_end > len {
            return Err(short(RAR, header_end, data_end.saturating_sub(len)));
        }
        match kind {
            HEAD_CRYPT => {
                return Err(Error::unsupported(
                    Some(RAR),
                    "a RAR archive whose headers a password protects",
                ));
            }
            HEAD_END => break,
            HEAD_FILE => {
                let extra_at = usize::try_from(extra_size)
                    .ok()
                    .and_then(|e| header.len().checked_sub(e))
                    .ok_or_else(|| bad(RAR, at, "an extra area's size"))?;
                let extra = header.get(extra_at..).unwrap_or_default();
                let mut m = file(&mut h, extra).map_err(|w| bad(RAR, at, w))?;
                m.data = header_end..data_end;
                if flags & (HFL_SPLIT_BEFORE | HFL_SPLIT_AFTER) != 0 && !m.dir {
                    m.method = Method::Split;
                }
                if out.len() as u64 >= limits.max_entries {
                    return Err(Error::Limit {
                        what: "entries per container",
                        limit: limits.max_entries,
                        needed: (out.len() as u64).saturating_add(1),
                    });
                }
                out.push(m);
            }
            // the main header, a service header (a comment, a recovery record, …), and what this reader does not know
            _ => {}
        }
        at = data_end;
    }
    Ok(out)
}

/// A file header's fields past its common ones (module docs), its extra area `extra`.
fn file(c: &mut Cursor<'_>, extra: &[u8]) -> Result<Member, &'static str> {
    let flags = c.vint()?;
    let size = c.vint()?;
    let _attributes = c.vint()?;
    if flags & FILE_UTIME != 0 {
        let _mtime = c.u32()?;
    }
    let crc = if flags & FILE_CRC32 != 0 { Some(c.u32()?) } else { None };
    let info = c.vint()?;
    let _host = c.vint()?;
    let name_len = usize::try_from(c.vint()?).map_err(|_| "a name's length")?;
    let name = String::from_utf8_lossy(c.take(name_len)?).into_owned();
    let dir = flags & FILE_DIRECTORY != 0;
    let version = info & 0x3F;
    let method = (info >> 7) & 7;
    let window = 0x2_0000u64 << ((info >> 10) & 15);
    let mut encrypted = false;
    let mut link = false;
    let mut e = Cursor { b: extra, at: 0 };
    while e.at < extra.len() {
        let rec_size = usize::try_from(e.vint()?).map_err(|_| "an extra record's size")?;
        let rec_start = e.at;
        match e.vint()? {
            EX_CRYPT => encrypted = true,
            EX_REDIR => link = true,
            _ => {}
        }
        e.at = rec_start.checked_add(rec_size).ok_or("an extra record's size")?;
    }
    let method = if dir {
        Method::None
    } else if encrypted {
        Method::Encrypted
    } else if link {
        Method::Refused("a link")
    } else if flags & FILE_UNKNOWN_SIZE != 0 {
        Method::Refused("its size is not stated")
    } else if method == 0 {
        Method::Stored
    } else if version != 0 {
        Method::Refused("a compression this reader does not have (a later RAR's)")
    } else if window > WINDOW_MAX {
        Method::Refused("a dictionary larger than 64 MiB")
    } else {
        Method::Rar5 {
            solid: info & 0x40 != 0,
            window: window as usize,
        }
    };
    Ok(Member {
        name: name.replace('\\', "/"),
        dir,
        size: if dir { 0 } else { size },
        crc,
        method,
        data: 0..0,
    })
}
