// SPDX-License-Identifier: MPL-2.0

//! A file kept as one gzip member (RFC 1952) beside its own name ([`SUFFIX`]), written fast and read back checked: how
//! a phone folder keeps the copies of the media its sessions started from (`ngfxe_app_model::folder::GZ`), on both
//! hosts.
//!
//! [`pack`] deflates at the fastest level behind a header that names nothing (no file name, `MTIME` 0, `OS` 255), so
//! the same bytes always pack the same. On a phone's 16 MiB NOR that takes well under a tenth of a second natively and
//! in a worker, to between two fifths and a half of its size: within three points of the slowest level, at a seventh
//! of its time. [`unpack`] reads any member's header (one a person packed again with `gzip`, which names the file),
//! inflates at most the caller's bytes, and checks the trailer's CRC-32 and length.
//!
//! `ngfxe-images` keeps its own reader and level-9 writer for the published images, whose refusals its TypeScript twin
//! words alike.

use miniz_oxide::DataFormat;
use miniz_oxide::deflate::core::{CompressorOxide, TDEFLFlush, compress_to_output};

/// The ending of a file kept packed beside its own name: `start.nor` as `start.nor.gz`.
pub const SUFFIX: &str = ".gz";

/// DEFLATE's level: the fastest.
const LEVEL: u8 = 1;
/// The header [`pack`] writes: DEFLATE, no flags, `MTIME` 0, `XFL` 4 (the fastest), `OS` 255 (unknown).
const HEADER: [u8; 10] = [0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 4, 255];
/// The trailer: CRC-32, then the length modulo 2^32, both little-endian.
const TRAILER: usize = 8;
/// `FLG`'s bits (RFC 1952 §2.3.1): a CRC-16 of the header, extra fields, a file name, a comment, and those reserved.
const FHCRC: u8 = 0x02;
const FEXTRA: u8 = 0x04;
const FNAME: u8 = 0x08;
const FCOMMENT: u8 = 0x10;
const RESERVED: u8 = 0xE0;

/// `data` as one gzip member.
#[must_use]
pub fn pack(data: &[u8]) -> Vec<u8> {
    let mut p = Packer::new(data.len());
    for piece in data.chunks(PIECE) {
        p.feed(piece);
    }
    p.finish()
}

/// The bytes [`pack`] feeds at a time: a caller that packs beside other work ([`Packer`]) looks up between two of them
/// (some two milliseconds in a browser's worker).
pub const PIECE: usize = 256 * 1024;

/// One gzip member made in steps: the same bytes as [`pack`]'s for the same data fed [`PIECE`] by [`PIECE`].
pub struct Packer {
    deflate: Box<CompressorOxide>,
    out: Vec<u8>,
    crc: ngfxe_digest::Crc32,
    fed: usize,
}

impl Packer {
    /// A member of about `len` bytes of data.
    #[must_use]
    pub fn new(len: usize) -> Packer {
        let mut deflate = Box::<CompressorOxide>::default();
        deflate.set_format_and_level(DataFormat::Raw, LEVEL);
        let mut out = Vec::with_capacity(HEADER.len() + len / 2 + TRAILER);
        out.extend_from_slice(&HEADER);
        Packer {
            deflate,
            out,
            crc: ngfxe_digest::Crc32::new(),
            fed: 0,
        }
    }

    /// The next bytes of the data.
    pub fn feed(&mut self, data: &[u8]) {
        self.crc.update(data);
        self.fed = self.fed.wrapping_add(data.len());
        self.deflate(data, TDEFLFlush::None);
    }

    /// What there is of the member since the last time: written away as it comes, nothing of it waits in memory.
    #[must_use]
    pub fn take(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.out)
    }

    /// The member (what [`Packer::take`] did not give yet), its data all fed.
    #[must_use]
    pub fn finish(mut self) -> Vec<u8> {
        self.deflate(&[], TDEFLFlush::Finish);
        self.out.extend_from_slice(&self.crc.finalize().to_le_bytes());
        self.out.extend_from_slice(&isize_of(self.fed).to_le_bytes());
        self.out
    }

    /// The compressor over `data`, its output appended (a `Vec` takes all it gives).
    fn deflate(&mut self, data: &[u8], flush: TDEFLFlush) {
        let out = &mut self.out;
        let _ = compress_to_output(&mut self.deflate, data, flush, |b| {
            out.extend_from_slice(b);
            true
        });
    }
}

/// A length as a trailer holds it: modulo 2^32.
fn isize_of(n: usize) -> u32 {
    (n as u64 & 0xFFFF_FFFF) as u32
}

/// The data of the gzip member `gz`, at most `limit` bytes.
///
/// # Errors
/// Why it does not read, in words: not a gzip member, a header cut short, a DEFLATE stream that does not inflate
/// within `limit`, or a trailer whose CRC-32 or length is not the data's (a second member counts as a wrong trailer).
pub fn unpack(gz: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let body_end = gz
        .len()
        .checked_sub(TRAILER)
        .filter(|&e| e >= HEADER.len())
        .ok_or_else(|| String::from("too short for a gzip member"))?;
    if gz.get(..3) != Some(&[0x1F, 0x8B, 8][..]) {
        return Err(String::from("not a gzip member of DEFLATE data"));
    }
    let start = body_start(gz, body_end)?;
    let body = gz.get(start..body_end).unwrap_or_default();
    let data = miniz_oxide::inflate::decompress_to_vec_with_limit(body, limit).map_err(|e| {
        format!(
            "its DEFLATE stream does not inflate within {limit} bytes ({:?})",
            e.status
        )
    })?;
    let trailer = gz.get(body_end..).unwrap_or_default();
    let word = |at: usize| {
        trailer
            .get(at..at + 4)
            .and_then(|w| <[u8; 4]>::try_from(w).ok())
            .map(u32::from_le_bytes)
    };
    if word(0) != Some(ngfxe_digest::crc32(&data)) || word(4) != Some(isize_of(data.len())) {
        return Err(String::from("its trailer's CRC-32 or length is not its data's"));
    }
    Ok(data)
}

/// Where the DEFLATE stream starts: past the header and the optional fields its flags name, which end before `end`.
fn body_start(gz: &[u8], end: usize) -> Result<usize, String> {
    let cut = || String::from("its header is cut short or its CRC-16 is wrong");
    let flg = gz.get(3).copied().ok_or_else(cut)?;
    if flg & RESERVED != 0 {
        return Err(format!("reserved flag bits set (FLG 0x{flg:02X})"));
    }
    let mut pos = HEADER.len();
    if flg & FEXTRA != 0 {
        let x = gz.get(pos..pos + 2).ok_or_else(cut)?;
        pos += 2 + usize::from(u16::from_le_bytes([x[0], x[1]]));
    }
    for bit in [FNAME, FCOMMENT] {
        if flg & bit != 0 {
            let nul = gz
                .get(pos..end)
                .and_then(|r| r.iter().position(|&c| c == 0))
                .ok_or_else(cut)?;
            pos += nul + 1;
        }
    }
    if flg & FHCRC != 0 {
        let x = gz.get(pos..pos + 2).ok_or_else(cut)?;
        let head = gz.get(..pos).ok_or_else(cut)?;
        if u16::from_le_bytes([x[0], x[1]]) != (ngfxe_digest::crc32(head) & 0xFFFF) as u16 {
            return Err(cut());
        }
        pos += 2;
    }
    if pos > end {
        return Err(cut());
    }
    Ok(pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A die-like run of bytes: erased stretches, code-like noise, and repeats.
    fn die(n: usize) -> Vec<u8> {
        let mut x = 0x1234_5678u32;
        (0..n)
            .map(|i| {
                if (i / 4096) % 3 == 0 {
                    0xFF
                } else {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    (x % 61) as u8
                }
            })
            .collect()
    }

    #[test]
    fn a_file_packs_smaller_and_unpacks_whole() {
        let d = die(1 << 20);
        let gz = pack(&d);
        assert!(gz.len() < d.len() / 2, "{} of {}", gz.len(), d.len());
        assert_eq!(gz.get(..10), Some(&HEADER[..]));
        assert_eq!(unpack(&gz, d.len()).as_deref(), Ok(&d[..]));
        assert_eq!(pack(&d), gz, "the same bytes pack the same");
        assert_eq!(unpack(&pack(&[]), 0).as_deref(), Ok(&[][..]), "an empty file");
    }

    #[test]
    fn a_file_packed_in_steps_is_the_same_file() {
        let d = die((1 << 20) + 77);
        let whole = pack(&d);
        // step by step as a caller beside other work does it, and in steps of another size
        let in_steps = |n: usize| {
            let mut p = Packer::new(d.len());
            for piece in d.chunks(n) {
                p.feed(piece);
            }
            p.finish()
        };
        assert_eq!(in_steps(PIECE), whole);
        // ... and written away as it comes
        let (mut p, mut gz) = (Packer::new(d.len()), Vec::new());
        for piece in d.chunks(PIECE) {
            p.feed(piece);
            gz.extend(p.take());
        }
        gz.extend(p.finish());
        assert_eq!(gz, whole);
        for n in [1000, 65_536, d.len()] {
            let gz = in_steps(n);
            assert_eq!(unpack(&gz, d.len()).as_deref(), Ok(&d[..]), "steps of {n}");
            // no step costs a block of its own
            assert!(
                gz.len() < whole.len() + whole.len() / 50,
                "steps of {n}: {} against {}",
                gz.len(),
                whole.len()
            );
        }
        assert_eq!(
            unpack(&Packer::new(0).finish(), 0).as_deref(),
            Ok(&[][..]),
            "no step at all"
        );
    }

    #[test]
    fn a_member_another_tool_wrote_reads() {
        // the same stream behind a header that names the file, carries an extra field, a comment and its CRC-16, as
        // `gzip` and others may write it
        let d = die(70_000);
        let ours = pack(&d);
        let mut head = vec![0x1F, 0x8B, 8, FEXTRA | FNAME | FCOMMENT | FHCRC, 1, 2, 3, 4, 0, 3];
        head.extend_from_slice(&[4, 0, b'a', b'b', b'c', b'd']);
        head.extend_from_slice(b"start.nor\0a comment\0");
        let crc = (ngfxe_digest::crc32(&head) & 0xFFFF) as u16;
        head.extend_from_slice(&crc.to_le_bytes());
        let theirs = [head.as_slice(), &ours[HEADER.len()..]].concat();
        assert_eq!(unpack(&theirs, d.len()).as_deref(), Ok(&d[..]));
        let mut bad = theirs.clone();
        let at = head.len() - 1;
        bad[at] ^= 1;
        assert!(unpack(&bad, d.len()).is_err(), "a wrong CRC-16");
    }

    #[test]
    fn what_is_not_the_packed_data_is_refused() {
        let d = die(50_000);
        let gz = pack(&d);
        assert!(unpack(&gz, d.len() - 1).is_err(), "more than the limit");
        assert!(unpack(&gz[..gz.len() - 1], d.len()).is_err(), "cut short");
        assert!(unpack(&[0x1F, 0x8B], d.len()).is_err(), "no header");
        assert!(unpack(&d, d.len()).is_err(), "not a member at all");
        let mut crc = gz.clone();
        let at = gz.len() - TRAILER;
        crc[at] ^= 1;
        assert!(unpack(&crc, d.len()).is_err(), "a CRC-32 not the data's");
        let mut flags = gz.clone();
        flags[3] = 0x20;
        assert!(unpack(&flags, d.len()).is_err(), "a reserved flag");
        let two = [gz.as_slice(), &pack(b"more")].concat();
        assert!(unpack(&two, d.len() + 4).is_err(), "a second member");
    }
}
