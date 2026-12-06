// SPDX-License-Identifier: MPL-2.0

//! InstallShield launcher overlays of families B and B′, and whole synthetic data package installers of families A and
//! B: a PE launcher ([`super::pe`]) whose overlay carries the `Disk1\` media set of an InstallShield cabinet set
//! ([`super::isc`]).
//!
//! - B (IS 7.1…2010): `name\0 dest\0 version\0 decimal-size\0 data` repeated to EOF, cp1252, no compression.
//! - B′ (IS 2011): `u32le count`, then the same four fields in UTF-16LE (each ending `0x0000`) and the data.
//! - A (IS 6/7, PackageForTheWeb): `u32 L` + the obfuscated settings blob + one MSZIP cabinet ([`super::pftw`]).
//!
//! Validated by: 710/710 B and 6/6 B′ chains walked to EOF, 1,194/1,194 A launchers classified by the structural rule,
//! over the archive; this module's tests walk their output with an independent reader.

use super::isc::IsSet;
use super::mscf::{self, CabFile, CabinetSpec};
use super::pe::{self, PeSpec};
use super::pftw;

/// One launcher record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The file name (`setup.ini`).
    pub name: String,
    /// The destination (`Disk1\setup.ini`).
    pub dest: String,
    /// The version (`0.0.0.0` for data).
    pub version: String,
    /// The bytes.
    pub data: Vec<u8>,
}

impl Record {
    /// A data record placed under `Disk1\`.
    #[must_use]
    pub fn disk1(name: &str, data: Vec<u8>) -> Self {
        Record {
            name: name.to_owned(),
            dest: format!("Disk1\\{name}"),
            version: "0.0.0.0".to_owned(),
            data,
        }
    }
}

/// A family-B overlay: the ANSI record chain.
#[must_use]
pub fn plain(records: &[Record]) -> Vec<u8> {
    let mut out = Vec::new();
    for r in records {
        for field in [&r.name, &r.dest, &r.version, &r.data.len().to_string()] {
            out.extend(field.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')));
            out.push(0);
        }
        out.extend_from_slice(&r.data);
    }
    out
}

/// A family-B′ overlay: `u32 count` and the UTF-16LE record chain.
#[must_use]
pub fn plainw(records: &[Record]) -> Vec<u8> {
    let mut out = (records.len() as u32).to_le_bytes().to_vec();
    for r in records {
        for field in [&r.name, &r.dest, &r.version, &r.data.len().to_string()] {
            out.extend(field.encode_utf16().flat_map(u16::to_le_bytes));
            out.extend_from_slice(&[0, 0]);
        }
        out.extend_from_slice(&r.data);
    }
    out
}

/// The `Disk1` media files of a set: synthetic `setup.ini`, `data1.hdr`, `data1.cab`, `data2.cab`, … (the engine and
/// script files real packages carry are replaced by one synthetic stand-in, `setup.inx`).
#[must_use]
pub fn media(set: &IsSet) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![
        (
            "setup.ini".to_owned(),
            b"[Startup]\r\nAppName=Synthetic Data Package\r\nCheckMD5=Y\r\n".to_vec(),
        ),
        ("setup.inx".to_owned(), b"aLuZ synthetic script".to_vec()),
    ];
    // the header after the first data volume, as in 308 of 1,275 family-A cabinets
    for (n, v) in set.volumes.iter().enumerate() {
        out.push((format!("data{}.cab", n + 1), v.clone()));
        if n == 0 {
            out.push(("data1.hdr".to_owned(), set.header.clone()));
        }
    }
    out
}

/// A family-A installer: a PE launcher, `u32 L` + settings blob, and an MSZIP cabinet of `Disk1\<media>`.
#[must_use]
pub fn installer_a(set: &IsSet) -> pe::Pe {
    let files: Vec<CabFile> = media(set)
        .into_iter()
        .map(|(name, data)| CabFile {
            name: format!("\\Disk1\\{name}"),
            data,
        })
        .collect();
    let cab = mscf::build(&CabinetSpec::mszip(files));
    pe::build(&PeSpec::launcher(pftw::overlay(&cab.bytes)))
}

/// A family-B installer: a PE launcher whose overlay is the record chain of `Disk1\<media>`.
#[must_use]
pub fn installer_b(set: &IsSet) -> pe::Pe {
    let records: Vec<Record> = media(set).into_iter().map(|(n, d)| Record::disk1(&n, d)).collect();
    pe::build(&PeSpec::launcher(plain(&records)))
}

#[cfg(test)]
mod tests {
    use super::{Record, plain, plainw};

    /// An independent walker of the ANSI chain.
    fn walk(b: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        let mut p = 0;
        while p < b.len() {
            let mut fields = Vec::new();
            for _ in 0..4 {
                let z = b[p..].iter().position(|&c| c == 0).unwrap();
                fields.push(String::from_utf8(b[p..p + z].to_vec()).unwrap());
                p += z + 1;
            }
            let n: usize = fields[3].parse().unwrap();
            out.push((fields[1].clone(), b[p..p + n].to_vec()));
            p += n;
        }
        out
    }

    #[test]
    fn chains_walk_to_the_end() {
        let rs = vec![
            Record::disk1("setup.ini", b"[x]".to_vec()),
            Record::disk1("data1.hdr", vec![7; 300]),
        ];
        let got = walk(&plain(&rs));
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].0, "Disk1\\data1.hdr");
        assert_eq!(got[1].1, vec![7; 300]);
        let w = plainw(&rs);
        assert_eq!(u32::from_le_bytes(w[..4].try_into().unwrap()), 2);
        assert_eq!(&w[4..8], &[b's', 0, b'e', 0]);
    }
}
