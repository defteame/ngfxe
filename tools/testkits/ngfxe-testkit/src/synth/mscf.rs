// SPDX-License-Identifier: MPL-2.0

//! MS-CAB cabinets: one folder, stored or MSZIP, CFDATA checksums, and mutators for the damaged forms the walker must
//! salvage (a stale checksum, a bad `CK`, truncation). Validated by: the walker rule parsed 1,194 outer cabinets and
//! 1,488 decodes; the checksum rule found exactly the 2 bad blocks of 944,328; this module's own tests read its output
//! with the `cab` crate (the MSCF reference reader).

use crate::reference::cfdata_csum;

use super::mszip::{self, BlockCoding};

/// One file of the cabinet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CabFile {
    /// The name (ASCII; `\` separators as real cabinets store them).
    pub name: String,
    /// The contents.
    pub data: Vec<u8>,
}

/// The folder's compression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    /// `typeCompress = 0`.
    Stored,
    /// `typeCompress = 1`.
    Mszip(BlockCoding),
}

/// A cabinet to build.
#[derive(Clone, Debug)]
pub struct CabinetSpec {
    /// The files, in folder order.
    pub files: Vec<CabFile>,
    /// The compression.
    pub compression: Compression,
    /// Output bytes per CFDATA block (at most 32 KiB).
    pub block_out: usize,
    /// `setID` (12345 on every family-A launcher cabinet).
    pub set_id: u16,
    /// Whether CFDATA blocks carry checksums (all Nokia cabinets do).
    pub checksums: bool,
}

impl CabinetSpec {
    /// An MSZIP cabinet of `files` with 32 KiB blocks, checksums and set id 12345.
    #[must_use]
    pub fn mszip(files: Vec<CabFile>) -> Self {
        CabinetSpec {
            files,
            compression: Compression::Mszip(BlockCoding::Alternate),
            block_out: 32 * 1024,
            set_id: 12345,
            checksums: true,
        }
    }
}

/// Where a CFDATA block sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockInfo {
    /// The offset of the CFDATA header in the cabinet.
    pub offset: usize,
    /// `cbData`.
    pub cb_data: u16,
    /// `cbUncomp`.
    pub cb_uncomp: u16,
    /// Matches reaching into earlier blocks (MSZIP).
    pub cross_refs: usize,
}

/// A built cabinet.
#[derive(Clone, Debug)]
pub struct Cabinet {
    /// The bytes.
    pub bytes: Vec<u8>,
    /// The CFDATA blocks.
    pub blocks: Vec<BlockInfo>,
    /// The folder's uncompressed size.
    pub folder_len: u64,
}

impl Cabinet {
    /// Flips one byte of block `i`'s payload (after `CK` for MSZIP), leaving its checksum stale (a `CfData`
    /// failure; a stored block still "inflates").
    pub fn corrupt_payload(&mut self, i: usize) {
        let b = self.blocks[i];
        let at = b.offset + 8 + usize::from(b.cb_data) - 1;
        self.bytes[at] ^= 0x5A;
    }

    /// Breaks block `i`'s `CK` signature.
    pub fn break_signature(&mut self, i: usize) {
        let at = self.blocks[i].offset + 8;
        self.bytes[at] = b'X';
    }

    /// Cuts the cabinet to `len` bytes (`cbCabinet` still claims the full size: a truncated download).
    pub fn truncate(&mut self, len: usize) {
        self.bytes.truncate(len);
    }
}

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// Builds the cabinet.
///
/// # Panics
/// On a spec the format cannot hold (more than 65,535 files or blocks, a block above 32 KiB).
#[must_use]
pub fn build(spec: &CabinetSpec) -> Cabinet {
    let folder: Vec<u8> = spec.files.iter().flat_map(|f| f.data.iter().copied()).collect();
    let (payloads, type_compress): (Vec<(Vec<u8>, u16, usize)>, u16) = match spec.compression {
        Compression::Stored => (
            folder
                .chunks(spec.block_out)
                .map(|c| (c.to_vec(), c.len() as u16, 0))
                .collect(),
            0,
        ),
        Compression::Mszip(coding) => (
            mszip::blocks(&folder, spec.block_out, coding)
                .into_iter()
                .map(|b| (b.data, b.uncompressed, b.cross_refs))
                .collect(),
            1,
        ),
    };
    let mut files = Vec::new();
    let mut off = 0u32;
    for f in &spec.files {
        put32(&mut files, f.data.len() as u32); // cbFile
        put32(&mut files, off); // uoffFolderStart
        put16(&mut files, 0); // iFolder
        put16(&mut files, 0x2F63); // date: 2003-11-03 (a DOS date, arbitrary)
        put16(&mut files, 0x5518); // time
        put16(&mut files, 0x20); // attribs: archive
        files.extend_from_slice(f.name.as_bytes());
        files.push(0);
        off += f.data.len() as u32;
    }
    let coff_files = 36 + 8;
    let coff_cab_start = coff_files + files.len();
    let mut data = Vec::new();
    let mut blocks = Vec::new();
    for (payload, uncomp, cross) in &payloads {
        let cb_data = u16::try_from(payload.len()).expect("a CFDATA payload fits u16");
        blocks.push(BlockInfo {
            offset: coff_cab_start + data.len(),
            cb_data,
            cb_uncomp: *uncomp,
            cross_refs: *cross,
        });
        put32(
            &mut data,
            if spec.checksums {
                cfdata_csum(payload, *uncomp)
            } else {
                0
            },
        );
        put16(&mut data, cb_data);
        put16(&mut data, *uncomp);
        data.extend_from_slice(payload);
    }
    let total = coff_cab_start + data.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"MSCF");
    put32(&mut out, 0); // reserved1
    put32(&mut out, total as u32); // cbCabinet
    put32(&mut out, 0); // reserved2
    put32(&mut out, coff_files as u32);
    put32(&mut out, 0); // reserved3
    out.push(3); // versionMinor
    out.push(1); // versionMajor
    put16(&mut out, 1); // cFolders
    put16(&mut out, u16::try_from(spec.files.len()).expect("files fit u16"));
    put16(&mut out, 0); // flags
    put16(&mut out, spec.set_id);
    put16(&mut out, 0); // iCabinet
    put32(&mut out, coff_cab_start as u32); // CFFOLDER.coffCabStart
    put16(&mut out, u16::try_from(blocks.len()).expect("blocks fit u16"));
    put16(&mut out, type_compress);
    out.extend(files);
    out.extend(data);
    Cabinet {
        bytes: out,
        blocks,
        folder_len: folder.len() as u64,
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read};

    use super::{BlockCoding, CabFile, CabinetSpec, Compression, build};
    use crate::rng::Rng;

    fn files(r: &mut Rng) -> Vec<CabFile> {
        vec![
            CabFile {
                name: "Disk1\\setup.ini".into(),
                data: r.text(700),
            },
            CabFile {
                name: "Disk1\\data2.cab".into(),
                data: r.text(90_000),
            },
            CabFile {
                name: "Disk1\\data1.hdr".into(),
                data: r.bytes(5_000),
            },
        ]
    }

    #[test]
    fn the_cab_crate_reads_every_coding() {
        let mut r = Rng::seeded(21);
        let fs = files(&mut r);
        for compression in [
            Compression::Stored,
            Compression::Mszip(BlockCoding::Fixed),
            Compression::Mszip(BlockCoding::Stored),
            Compression::Mszip(BlockCoding::Alternate),
        ] {
            let spec = CabinetSpec {
                compression,
                ..CabinetSpec::mszip(fs.clone())
            };
            let cab = build(&spec);
            let mut c = cab::Cabinet::new(Cursor::new(cab.bytes.clone())).unwrap();
            for f in &fs {
                let mut got = Vec::new();
                c.read_file(&f.name).unwrap().read_to_end(&mut got).unwrap();
                assert_eq!(got, f.data, "{compression:?} {}", f.name);
            }
        }
    }

    #[test]
    fn a_stale_checksum_is_what_the_cab_crate_refuses() {
        let mut r = Rng::seeded(22);
        let fs = files(&mut r);
        let mut cab = build(&CabinetSpec::mszip(fs.clone()));
        cab.corrupt_payload(1);
        let mut c = cab::Cabinet::new(Cursor::new(cab.bytes.clone())).unwrap();
        let mut got = Vec::new();
        let err = c.read_file(&fs[1].name).and_then(|mut rd| rd.read_to_end(&mut got));
        assert!(err.is_err(), "the oracle is all-or-nothing on a bad CFDATA checksum");
    }
}
