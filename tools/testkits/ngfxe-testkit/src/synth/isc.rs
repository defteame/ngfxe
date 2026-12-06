// SPDX-License-Identifier: MPL-2.0

//! InstallShield cabinet sets (`ISc(`): a header volume (`data1.hdr`) with the cabinet descriptor at
//! 0x200, the directory table, a string pool and the file descriptors (major ≥ 6: packed 0x57-byte records at a
//! variable `file_table_offset2`; major 5: 0x3A-byte records addressed through the file table), and data volumes
//! whose headers carry the first/last-file fields that split files are read by. Files may be stored or chunked
//! (32 KiB raw-DEFLATE chunks, [`super::is_chunk`]), split across size-limited volumes (a volume can hold a middle
//! slice of one file), link aliases (`link_previous` chains, including cycles and chains into placeholders),
//! placeholders (flag 8, data offset 0, no name), URL pseudo-directories and UTF-16LE strings (major ≥ 17).
//! Validated by: a census walker read 1,891 real sets and verified 405,858/405,862 descriptor MD5s with this layout;
//! this module's tests re-read their output with an independent minimal reader.

use super::is_chunk::{self, ChunkCoding};

/// File flag: continues in the next volume.
const SPLIT: u16 = 1;
/// File flag: chunked raw DEFLATE.
const COMPRESSED: u16 = 4;
/// File flag: a placeholder.
const INVALID: u16 = 8;

/// How a file is linked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// Not an alias.
    None,
    /// An alias of file `n` (`link_flags |= PREV`, `link_previous = n`).
    AliasOf(usize),
}

/// One file of the set.
#[derive(Clone, Debug)]
pub struct IsFile {
    /// Its name.
    pub name: String,
    /// Its directory (an index into [`IsSetSpec::dirs`]).
    pub dir: u16,
    /// Its bytes (ignored for aliases, which take their target's).
    pub data: Vec<u8>,
    /// Chunked (`true`) or stored.
    pub compressed: bool,
    /// Its link.
    pub link: Link,
    /// A placeholder: flag 8 set (no data is stored).
    pub invalid: bool,
    /// A self-referencing entry: data offset 0 (no data is stored).
    pub zero_offset: bool,
    /// No name (name offset 0).
    pub no_name: bool,
    /// Store a wrong MD5.
    pub bad_md5: bool,
}

impl IsFile {
    /// A stored or compressed file in directory `dir`.
    #[must_use]
    pub fn new(name: &str, dir: u16, data: Vec<u8>, compressed: bool) -> Self {
        IsFile {
            name: name.to_owned(),
            dir,
            data,
            compressed,
            link: Link::None,
            invalid: false,
            zero_offset: false,
            no_name: false,
            bad_md5: false,
        }
    }

    /// An alias of file `target`.
    #[must_use]
    pub fn alias(name: &str, dir: u16, target: usize) -> Self {
        IsFile {
            link: Link::AliasOf(target),
            ..IsFile::new(name, dir, Vec::new(), true)
        }
    }
}

/// A set to build.
#[derive(Clone, Debug)]
pub struct IsSetSpec {
    /// The version dword (`0x01007000` = major 7; `0x040006A4` = major 17, UTF-16 strings; `0x01005000` = major 5).
    pub version: u32,
    /// The directory names (index 0 is usually `""`, the root).
    pub dirs: Vec<String>,
    /// The files, in table order.
    pub files: Vec<IsFile>,
    /// The most data bytes a volume holds before a file splits into the next (`None`: one volume).
    pub volume_capacity: Option<usize>,
    /// Padding between the directory table and the descriptors (`file_table_offset2` varies: 8 … 1,880).
    pub table_gap: usize,
    /// How compressed files are chunked.
    pub coding: ChunkCoding,
}

impl IsSetSpec {
    /// A major-7 set of `files` under `dirs`, one volume, reference fixed-Huffman chunks.
    #[must_use]
    pub fn new(dirs: &[&str], files: Vec<IsFile>) -> Self {
        IsSetSpec {
            version: 0x0100_7000,
            dirs: dirs.iter().map(|d| (*d).to_owned()).collect(),
            files,
            volume_capacity: None,
            table_gap: 12,
            coding: ChunkCoding::Fixed,
        }
    }
}

/// A built set.
#[derive(Clone, Debug)]
pub struct IsSet {
    /// `data1.hdr`.
    pub header: Vec<u8>,
    /// `data1.cab`, `data2.cab`, … in order.
    pub volumes: Vec<Vec<u8>>,
    /// Per file: its volume (0 for no data) and whether it was split.
    pub placement: Vec<(u16, bool)>,
}

fn major_of(version: u32) -> u32 {
    match version >> 24 {
        1 => (version >> 12) & 0xF,
        2 | 4 => (version & 0xFFFF) / 100,
        _ => 0,
    }
}

fn put16(v: &mut [u8], at: usize, x: u16) {
    v[at..at + 2].copy_from_slice(&x.to_le_bytes());
}

fn put32(v: &mut [u8], at: usize, x: u32) {
    v[at..at + 4].copy_from_slice(&x.to_le_bytes());
}

fn put64(v: &mut [u8], at: usize, x: u64) {
    v[at..at + 8].copy_from_slice(&x.to_le_bytes());
}

/// Where a file's stored bytes went.
#[derive(Clone, Debug, Default)]
struct Stored {
    /// `(volume, offset, len)` slices, in order.
    slices: Vec<(usize, usize, usize)>,
    expanded: u64,
    compressed: u64,
    md5: [u8; 16],
}

const DATA_START: usize = 512;

/// Builds the set.
///
/// # Panics
/// On a spec the format cannot hold (a link to a missing file, more than 65,535 volumes).
#[must_use]
pub fn build(spec: &IsSetSpec) -> IsSet {
    let major = major_of(spec.version);
    let unicode = major >= 17;
    let old = major <= 5;
    // 1. the data volumes
    let mut volumes: Vec<Vec<u8>> = vec![vec![0u8; DATA_START]];
    let mut stored: Vec<Option<Stored>> = vec![None; spec.files.len()];
    let cap = spec.volume_capacity.unwrap_or(usize::MAX);
    for (i, f) in spec.files.iter().enumerate() {
        if f.link != Link::None || f.invalid || f.zero_offset {
            continue;
        }
        let bytes = if f.compressed {
            // 10 KiB chunks below major 6, 32 KiB from major 6
            let chunk = if old {
                is_chunk::CHUNK_OUT_V5
            } else {
                is_chunk::CHUNK_OUT
            };
            is_chunk::stream_of(&f.data, spec.coding, chunk)
        } else {
            f.data.clone()
        };
        let mut md5 = ngfxe_digest::md5(&f.data);
        if f.bad_md5 {
            md5[0] ^= 0xFF;
        }
        let mut st = Stored {
            expanded: f.data.len() as u64,
            compressed: bytes.len() as u64,
            md5,
            slices: Vec::new(),
        };
        let mut rest = &bytes[..];
        loop {
            let v = volumes.len() - 1;
            let used = volumes[v].len() - DATA_START;
            let room = cap.saturating_sub(used);
            if room == 0 && !rest.is_empty() {
                volumes.push(vec![0u8; DATA_START]);
                continue;
            }
            let take = rest.len().min(room);
            let off = volumes[v].len();
            volumes[v].extend_from_slice(&rest[..take]);
            st.slices.push((v, off, take));
            rest = &rest[take..];
            if rest.is_empty() {
                break;
            }
            volumes.push(vec![0u8; DATA_START]);
        }
        stored[i] = Some(st);
    }
    // alias targets share their target's sizes and MD5
    let resolve = |mut i: usize| -> Option<&Stored> {
        for _ in 0..=spec.files.len() {
            match spec.files[i].link {
                Link::None => return stored[i].as_ref(),
                Link::AliasOf(t) => i = t,
            }
        }
        None
    };
    // 2. volume headers: per volume, the first and last file indices and their slices
    let mut vols_out = Vec::new();
    for (v, body) in volumes.iter().enumerate() {
        let mut out = body.clone();
        out[..4].copy_from_slice(b"ISc(");
        put32(&mut out, 4, spec.version);
        put32(&mut out, 12, 0x200);
        // indices of files with a slice in this volume
        let here: Vec<(usize, (usize, usize, usize))> = stored
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|s| (i, s)))
            .flat_map(|(i, s)| s.slices.iter().filter(|x| x.0 == v).map(move |x| (i, *x)))
            .collect();
        if let (Some(first), Some(last)) = (here.first(), here.last()) {
            let size = |i: usize, s: (usize, usize, usize)| -> (u64, u64) {
                let st = stored[i].as_ref().unwrap();
                if spec.files[i].compressed {
                    (st.expanded, s.2 as u64)
                } else {
                    (s.2 as u64, s.2 as u64)
                }
            };
            let (fe, fc) = size(first.0, first.1);
            let (le, lc) = size(last.0, last.1);
            let fields: [u64; 10] = [
                DATA_START as u64,
                0,
                first.0 as u64,
                last.0 as u64,
                first.1.1 as u64,
                fe,
                fc,
                last.1.1 as u64,
                le,
                lc,
            ];
            if old {
                for (k, x) in fields.iter().enumerate() {
                    put32(&mut out, 20 + 4 * k, *x as u32);
                }
            } else {
                // data_offset(+high), first index, last index, then offset/expanded/compressed pairs with high words
                put64(&mut out, 20, fields[0]);
                put32(&mut out, 28, fields[2] as u32);
                put32(&mut out, 32, fields[3] as u32);
                for (k, x) in fields[4..].iter().enumerate() {
                    put64(&mut out, 36 + 8 * k, *x);
                }
            }
        }
        vols_out.push(out);
    }
    // 3. the header volume: common header, descriptor, file table, strings, descriptors
    let mut pool = Vec::new(); // the file table after the directory offsets
    let str_bytes = |s: &str| -> Vec<u8> {
        if unicode {
            let mut b: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
            b.extend_from_slice(&[0, 0]);
            b
        } else {
            let mut b: Vec<u8> = s.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect();
            b.push(0);
            b
        }
    };
    let ndir = spec.dirs.len();
    let nfile = spec.files.len();
    let words = if old { ndir + nfile } else { ndir };
    let strings_at = 4 * words;
    let mut dir_offs = Vec::new();
    for d in &spec.dirs {
        dir_offs.push((strings_at + pool.len()) as u32);
        pool.extend(str_bytes(d));
    }
    let mut name_offs = Vec::new();
    for f in &spec.files {
        if f.no_name {
            name_offs.push(0u32);
        } else {
            name_offs.push((strings_at + pool.len()) as u32);
            pool.extend(str_bytes(&f.name));
        }
    }
    let desc_len = if old { 0x3A } else { 0x57 };
    let fto2 = strings_at + pool.len() + spec.table_gap;
    let table_len = fto2 + nfile * desc_len;
    let mut table = vec![0u8; table_len];
    for (k, off) in dir_offs.iter().enumerate() {
        put32(&mut table, 4 * k, *off);
    }
    table[strings_at..strings_at + pool.len()].copy_from_slice(&pool);
    for (i, f) in spec.files.iter().enumerate() {
        let p = fto2 + i * desc_len;
        if old {
            put32(&mut table, 4 * (ndir + i), p as u32);
        }
        let target = resolve(i);
        let (expanded, compressed, md5) = target.map_or((0, 0, [0u8; 16]), |s| (s.expanded, s.compressed, s.md5));
        let own = stored[i].as_ref();
        let (volume, offset) = match (f.link, own) {
            (_, Some(s)) => (s.slices[0].0 as u16 + 1, s.slices[0].1 as u64),
            (Link::AliasOf(_), None) => (99, 1), // an alias's own fields are not usable
            _ => (1, 0),
        };
        let offset = if f.zero_offset {
            0
        } else if f.invalid && own.is_none() {
            1
        } else {
            offset
        };
        let mut flags = if f.compressed { COMPRESSED } else { 0 };
        if own.is_some_and(|s| s.slices.len() > 1) {
            flags |= SPLIT;
        }
        if f.invalid {
            flags |= INVALID;
        }
        if old {
            put32(&mut table, p, name_offs[i]);
            put16(&mut table, p + 4, f.dir);
            put16(&mut table, p + 8, flags);
            put32(&mut table, p + 10, expanded as u32);
            put32(&mut table, p + 14, compressed as u32);
            put32(&mut table, p + 0x26, offset as u32);
            if major == 5 {
                table[p + 0x2A..p + 0x3A].copy_from_slice(&md5);
            }
        } else {
            put16(&mut table, p, flags);
            put64(&mut table, p + 0x02, expanded);
            put64(&mut table, p + 0x0A, compressed);
            put64(&mut table, p + 0x12, offset);
            table[p + 0x1A..p + 0x2A].copy_from_slice(&md5);
            put32(&mut table, p + 0x3A, name_offs[i]);
            put16(&mut table, p + 0x3E, f.dir);
            put32(&mut table, p + 0x40, 0x20); // FILE_ATTRIBUTE_ARCHIVE
            put16(&mut table, p + 0x44, 0x2F63); // a DOS date (arbitrary)
            put16(&mut table, p + 0x46, 0x5518);
            put32(&mut table, p + 0x48, u32::from(volume));
            if let Link::AliasOf(t) = f.link {
                put32(&mut table, p + 0x4C, t as u32);
                table[p + 0x54] |= 1;
            }
            put16(&mut table, p + 0x55, volume);
        }
    }
    if !old {
        // targets of aliases carry NEXT and link_next (informational)
        for (i, f) in spec.files.iter().enumerate() {
            if let Link::AliasOf(t) = f.link
                && t < nfile
            {
                let p = fto2 + t * desc_len;
                put32(&mut table, p + 0x50, i as u32);
                table[p + 0x54] |= 2;
            }
        }
    }
    let cdo = 0x200usize;
    let desc_size = 0x15A + 71 * 4;
    let fto = desc_size;
    let mut header = vec![0u8; cdo + fto + table_len];
    header[..4].copy_from_slice(b"ISc(");
    put32(&mut header, 4, spec.version);
    put32(&mut header, 12, cdo as u32);
    put32(&mut header, 16, (fto + table_len) as u32);
    put32(&mut header, cdo + 0x0C, fto as u32);
    put32(&mut header, cdo + 0x14, table_len as u32);
    put32(&mut header, cdo + 0x18, table_len as u32);
    put32(&mut header, cdo + 0x1C, ndir as u32);
    put32(&mut header, cdo + 0x20 + 4, 12);
    put32(&mut header, cdo + 0x28, nfile as u32);
    put32(&mut header, cdo + 0x2C, fto2 as u32);
    header[cdo + fto..].copy_from_slice(&table);
    let placement = stored
        .iter()
        .map(|s| {
            s.as_ref()
                .map_or((0, false), |s| (s.slices[0].0 as u16 + 1, s.slices.len() > 1))
        })
        .collect();
    IsSet {
        header,
        volumes: vols_out,
        placement,
    }
}

#[cfg(test)]
mod tests {
    use super::{IsFile, IsSetSpec, build};
    use crate::rng::Rng;

    fn u16at(b: &[u8], at: usize) -> usize {
        usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
    }

    fn u32at(b: &[u8], at: usize) -> usize {
        u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
    }

    /// An independent minimal reader: an unsplit file of a major-7 set, straight from the layout above.
    fn read_unsplit(set: &super::IsSet, i: usize) -> (Vec<u8>, [u8; 16]) {
        let h = &set.header;
        let cdo = u32at(h, 12);
        let fto = u32at(h, cdo + 0x0C);
        let fto2 = u32at(h, cdo + 0x2C);
        let p = cdo + fto + fto2 + i * 0x57;
        let flags = u16at(h, p);
        let exp = u32at(h, p + 2);
        let comp = u32at(h, p + 10);
        let off = u32at(h, p + 18);
        let md5: [u8; 16] = h[p + 0x1A..p + 0x2A].try_into().unwrap();
        let vol = u16at(h, p + 0x55);
        let v = &set.volumes[vol - 1];
        if flags & 4 == 0 {
            return (v[off..off + exp].to_vec(), md5);
        }
        let mut out = Vec::new();
        let mut at = off;
        while at < off + comp {
            let n = u16at(v, at);
            out.extend(miniz_oxide::inflate::decompress_to_vec(&v[at + 2..at + 2 + n]).unwrap());
            at += 2 + n;
        }
        (out, md5)
    }

    #[test]
    fn files_read_back_with_their_md5() {
        let mut r = Rng::seeded(51);
        let files = vec![
            IsFile::new("a.ini", 0, r.text(3000), true),
            IsFile::new("b.bin", 1, r.bytes(70_000), false),
            IsFile::new("c.fls", 1, r.text(100_000), true),
        ];
        let set = build(&IsSetSpec::new(&["", "validate"], files.clone()));
        assert_eq!(&set.header[..4], b"ISc(");
        assert_eq!(set.volumes.len(), 1);
        for (i, f) in files.iter().enumerate() {
            let (got, md5) = read_unsplit(&set, i);
            assert_eq!(got, f.data, "file {i}");
            assert_eq!(md5, ngfxe_digest::md5(&f.data));
        }
    }

    #[test]
    fn a_small_capacity_splits_files_across_volumes() {
        let mut r = Rng::seeded(52);
        let mut spec = IsSetSpec::new(&[""], vec![IsFile::new("big.bin", 0, r.bytes(300_000), false)]);
        spec.volume_capacity = Some(100_000);
        let set = build(&spec);
        assert_eq!(set.volumes.len(), 3);
        assert_eq!(set.placement[0], (1, true));
    }
}
