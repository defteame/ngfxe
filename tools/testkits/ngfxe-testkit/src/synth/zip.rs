// SPDX-License-Identifier: MPL-2.0

//! Zip archives (PKWARE APPNOTE): local headers, stored or deflated members, CRC-32, a central directory and the end
//! record, optionally after an SFX prefix (offsets count from the file start, as `zip -A` leaves them). Validated by:
//! the `zip` crate reads 195 outer, 95,995 nested and 5 SFX archives of the archive with 0 CRC errors; this module's
//! own tests read its output with the `zip` crate.

use crate::reference::crc32;

/// A member's method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Stored (0).
    Stored,
    /// Deflated (8), through `miniz_oxide`'s compressor.
    Deflate,
}

/// One member.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The name (`/` separators).
    pub name: String,
    /// The contents.
    pub data: Vec<u8>,
    /// The method.
    pub method: Method,
}

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// Builds a zip of `entries` after `prefix` (empty for a plain zip).
#[must_use]
pub fn build(entries: &[Entry], prefix: &[u8]) -> Vec<u8> {
    let mut out = prefix.to_vec();
    let mut central = Vec::new();
    for e in entries {
        let (method, body) = match e.method {
            Method::Stored => (0u16, e.data.clone()),
            Method::Deflate => (8u16, miniz_oxide::deflate::compress_to_vec(&e.data, 6)),
        };
        let crc = crc32(&e.data);
        let local = out.len() as u32;
        put32(&mut out, 0x0403_4B50);
        put16(&mut out, 20); // version needed
        put16(&mut out, 0); // flags
        put16(&mut out, method);
        put16(&mut out, 0); // time
        put16(&mut out, 0x21); // date 1980-01-01
        put32(&mut out, crc);
        put32(&mut out, body.len() as u32);
        put32(&mut out, e.data.len() as u32);
        put16(&mut out, e.name.len() as u16);
        put16(&mut out, 0); // extra
        out.extend_from_slice(e.name.as_bytes());
        out.extend(&body);

        put32(&mut central, 0x0201_4B50);
        put16(&mut central, 20); // made by
        put16(&mut central, 20); // needed
        put16(&mut central, 0);
        put16(&mut central, method);
        put16(&mut central, 0);
        put16(&mut central, 0x21);
        put32(&mut central, crc);
        put32(&mut central, body.len() as u32);
        put32(&mut central, e.data.len() as u32);
        put16(&mut central, e.name.len() as u16);
        put16(&mut central, 0); // extra
        put16(&mut central, 0); // comment
        put16(&mut central, 0); // disk start
        put16(&mut central, 0); // internal attributes
        put32(&mut central, 0); // external attributes
        put32(&mut central, local);
        central.extend_from_slice(e.name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend(central);
    put32(&mut out, 0x0605_4B50);
    put16(&mut out, 0);
    put16(&mut out, 0);
    put16(&mut out, entries.len() as u16);
    put16(&mut out, entries.len() as u16);
    put32(&mut out, cd_size);
    put32(&mut out, cd_offset);
    put16(&mut out, 0); // comment length
    out
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read};

    use super::{Entry, Method, build};
    use crate::rng::Rng;

    #[test]
    fn the_zip_crate_reads_plain_and_sfx_archives() {
        let mut r = Rng::seeded(41);
        let entries = vec![
            Entry {
                name: "a.txt".into(),
                data: r.text(5000),
                method: Method::Deflate,
            },
            Entry {
                name: "dir/b.bin".into(),
                data: r.bytes(3000),
                method: Method::Stored,
            },
        ];
        for prefix in [Vec::new(), r.bytes(777)] {
            let z = build(&entries, &prefix);
            let mut a = zip::ZipArchive::new(Cursor::new(z)).unwrap();
            for e in &entries {
                let mut got = Vec::new();
                a.by_name(&e.name).unwrap().read_to_end(&mut got).unwrap();
                assert_eq!(got, e.data);
            }
        }
    }
}
