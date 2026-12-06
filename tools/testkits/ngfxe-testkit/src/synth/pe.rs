// SPDX-License-Identifier: MPL-2.0

//! PE32 launchers with an overlay: sections at `FileAlignment` 0x200, the overlay after the last section with raw data,
//! optionally zero-size sections "at EOF" with garbled names (the anomaly that fools last-section-header tools) and an
//! Authenticode blob after the overlay (the Security directory is a *file* offset). Validated by: the overlay rule
//! `max(rawptr + rawsize)` over sections with `rawsize > 0`, capped at the certificate offset, holds on 1,915 archive
//! PE files.

/// One section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// The 8-byte name.
    pub name: [u8; 8],
    /// Raw contents (padded to 0x200 in the file).
    pub raw: Vec<u8>,
}

/// A PE to build.
#[derive(Clone, Debug, Default)]
pub struct PeSpec {
    /// Sections with raw data, in file order.
    pub sections: Vec<Section>,
    /// Zero-size sections appended to the table with `PointerToRawData` at the end of the file.
    pub zero_size_eof_sections: usize,
    /// The overlay.
    pub overlay: Vec<u8>,
    /// An Authenticode certificate appended after the overlay.
    pub certificate: Option<Vec<u8>>,
}

impl PeSpec {
    /// The four sections of a typical launcher (`.text .rdata .data .rsrc`) with synthetic contents, and `overlay`.
    #[must_use]
    pub fn launcher(overlay: Vec<u8>) -> Self {
        let named = |n: &[u8], len: usize, fill: u8| {
            let mut name = [0u8; 8];
            name[..n.len()].copy_from_slice(n);
            Section {
                name,
                raw: vec![fill; len],
            }
        };
        PeSpec {
            sections: vec![
                named(b".text", 0x1800, 0xCC),
                named(b".rdata", 0x600, 0x11),
                named(b".data", 0x400, 0x22),
                named(b".rsrc", 0x900, 0x33),
            ],
            zero_size_eof_sections: 0,
            overlay,
            certificate: None,
        }
    }
}

/// A built PE.
#[derive(Clone, Debug)]
pub struct Pe {
    /// The file.
    pub bytes: Vec<u8>,
    /// Where the overlay starts.
    pub overlay_offset: usize,
    /// Its length (up to the certificate or EOF).
    pub overlay_len: usize,
}

const ALIGN: usize = 0x200;
const E_LFANEW: usize = 0x80;
const OPT_SIZE: usize = 0xE0; // PE32

fn up(x: usize) -> usize {
    x.div_ceil(ALIGN) * ALIGN
}

/// Builds the PE.
#[must_use]
pub fn build(spec: &PeSpec) -> Pe {
    let nsec = spec.sections.len() + spec.zero_size_eof_sections;
    let headers_end = E_LFANEW + 4 + 20 + OPT_SIZE + 40 * nsec;
    let mut raw_ptrs = Vec::new();
    let mut at = up(headers_end);
    for s in &spec.sections {
        raw_ptrs.push(at);
        at += up(s.raw.len());
    }
    let overlay_offset = at;
    let cert_offset = overlay_offset + spec.overlay.len();
    let file_end = cert_offset + spec.certificate.as_ref().map_or(0, Vec::len);

    let mut b = vec![0u8; overlay_offset];
    b[0] = b'M';
    b[1] = b'Z';
    b[0x3C..0x40].copy_from_slice(&(E_LFANEW as u32).to_le_bytes());
    let pe = E_LFANEW;
    b[pe..pe + 4].copy_from_slice(b"PE\0\0");
    let coff = pe + 4;
    b[coff..coff + 2].copy_from_slice(&0x014Cu16.to_le_bytes()); // i386
    b[coff + 2..coff + 4].copy_from_slice(&(nsec as u16).to_le_bytes());
    b[coff + 16..coff + 18].copy_from_slice(&(OPT_SIZE as u16).to_le_bytes());
    b[coff + 18..coff + 20].copy_from_slice(&0x0102u16.to_le_bytes());
    let opt = coff + 20;
    b[opt..opt + 2].copy_from_slice(&0x010Bu16.to_le_bytes()); // PE32
    b[opt + 32..opt + 36].copy_from_slice(&0x1000u32.to_le_bytes()); // SectionAlignment
    b[opt + 36..opt + 40].copy_from_slice(&(ALIGN as u32).to_le_bytes()); // FileAlignment
    b[opt + 60..opt + 64].copy_from_slice(&(up(headers_end) as u32).to_le_bytes()); // SizeOfHeaders
    b[opt + 92..opt + 96].copy_from_slice(&16u32.to_le_bytes()); // NumberOfRvaAndSizes
    if let Some(cert) = &spec.certificate {
        let sec = opt + 96 + 4 * 8; // data directory 4: Security, a file offset
        b[sec..sec + 4].copy_from_slice(&(cert_offset as u32).to_le_bytes());
        b[sec + 4..sec + 8].copy_from_slice(&(cert.len() as u32).to_le_bytes());
    }
    let table = opt + OPT_SIZE;
    let mut va = 0x1000u32;
    for (i, s) in spec.sections.iter().enumerate() {
        let h = table + 40 * i;
        b[h..h + 8].copy_from_slice(&s.name);
        b[h + 8..h + 12].copy_from_slice(&(s.raw.len() as u32).to_le_bytes()); // VirtualSize
        b[h + 12..h + 16].copy_from_slice(&va.to_le_bytes());
        b[h + 16..h + 20].copy_from_slice(&(up(s.raw.len()) as u32).to_le_bytes()); // SizeOfRawData
        b[h + 20..h + 24].copy_from_slice(&(raw_ptrs[i] as u32).to_le_bytes()); // PointerToRawData
        b[raw_ptrs[i]..raw_ptrs[i] + s.raw.len()].copy_from_slice(&s.raw);
        va += (up(s.raw.len()) as u32).max(0x1000);
    }
    for k in 0..spec.zero_size_eof_sections {
        let h = table + 40 * (spec.sections.len() + k);
        // 7-bit-garbled names as measured (`.oli\x07`, `.uro\x07`)
        b[h..h + 5].copy_from_slice(&[b'.', b'o', b'l', b'i', 0x07]);
        b[h + 12..h + 16].copy_from_slice(&va.to_le_bytes());
        b[h + 20..h + 24].copy_from_slice(&(file_end as u32).to_le_bytes()); // at EOF, SizeOfRawData 0
    }
    b.extend_from_slice(&spec.overlay);
    if let Some(cert) = &spec.certificate {
        b.extend_from_slice(cert);
    }
    Pe {
        bytes: b,
        overlay_offset,
        overlay_len: spec.overlay.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::{PeSpec, build};

    /// The overlay rule (where the PE image ends), written here as an independent check of the builder.
    fn overlay_by_rule(d: &[u8]) -> (usize, usize) {
        let u16at = |o: usize| usize::from(u16::from_le_bytes([d[o], d[o + 1]]));
        let u32at = |o: usize| u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]) as usize;
        let e = u32at(0x3C);
        assert_eq!(&d[e..e + 4], b"PE\0\0");
        let nsec = u16at(e + 6);
        let optsz = u16at(e + 20);
        let ddir = e + 24 + if u16at(e + 24) == 0x10B { 96 } else { 112 };
        let (cert_off, _) = (u32at(ddir + 32), u32at(ddir + 36));
        let table = e + 24 + optsz;
        let end = (0..nsec)
            .map(|i| (u32at(table + 40 * i + 16), u32at(table + 40 * i + 20)))
            .filter(|(size, _)| *size > 0)
            .map(|(size, ptr)| ptr + size)
            .max()
            .unwrap();
        let stop = if cert_off >= end && cert_off != 0 {
            cert_off
        } else {
            d.len()
        };
        (end, stop)
    }

    #[test]
    fn the_overlay_is_found_by_the_rule_despite_anomalies() {
        let mut spec = PeSpec::launcher(b"overlay-bytes".to_vec());
        spec.zero_size_eof_sections = 2;
        spec.certificate = Some(vec![0xAB; 64]);
        let pe = build(&spec);
        let (start, stop) = overlay_by_rule(&pe.bytes);
        assert_eq!(start, pe.overlay_offset);
        assert_eq!(stop - start, pe.overlay_len);
        assert_eq!(&pe.bytes[start..stop], b"overlay-bytes");
        assert_eq!(&pe.bytes[..2], b"MZ");
    }
}
