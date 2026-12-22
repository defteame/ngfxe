// SPDX-License-Identifier: MPL-2.0

//! What the app's check asks of its library: the processor it is for, how its parts lie for a device's pages, and which
//! libraries it needs. A reader of 64-bit little-endian ELF for these three questions.

use anyhow::{Context, Result, bail};
use ngfxe_bytes::endian::{le_u16, le_u32, le_u64};

/// A shared library's facts.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Library {
    /// 183: 64-bit ARM.
    pub(crate) machine: u16,
    /// The least alignment of a part Android maps.
    pub(crate) aligned: u64,
    /// Where the part ends that turns read-only once the library is loaded, where something stays writable after it in
    /// the same mapping: a page the two share would stay writable, or turn read-only with it. None else.
    pub(crate) relro_end: Option<u64>,
    /// The libraries it needs.
    pub(crate) needs: Vec<String>,
}

struct Part {
    kind: u32,
    offset: u64,
    address: u64,
    in_file: u64,
    in_memory: u64,
    align: u64,
}

const LOAD: u32 = 1;
const DYNAMIC: u32 = 2;
const RELRO: u32 = 0x6474_E552;

/// Reads `d`.
///
/// # Errors
/// Not such a library, or one that is cut short.
pub(crate) fn library(d: &[u8]) -> Result<Library> {
    const SHORT: &str = "an ELF file cut short";
    if !d.starts_with(b"\x7fELF\x02\x01") {
        bail!("not a 64-bit little-endian ELF file");
    }
    let at = |n: u64| usize::try_from(n).context(SHORT);
    let word = |n: u64| le_u64(d, at(n)?).context(SHORT);
    let first = word(0x20)?;
    let (each, count) = (le_u16(d, 0x36).context(SHORT)?, le_u16(d, 0x38).context(SHORT)?);
    let mut parts = Vec::new();
    for i in 0..u64::from(count) {
        let p = first + i * u64::from(each);
        parts.push(Part {
            kind: le_u32(d, at(p)?).context(SHORT)?,
            offset: word(p + 8)?,
            address: word(p + 0x10)?,
            in_file: word(p + 0x20)?,
            in_memory: word(p + 0x28)?,
            align: word(p + 0x30)?,
        });
    }
    let loads = || parts.iter().filter(|p| p.kind == LOAD);
    let in_file = |address: u64| {
        loads()
            .find(|p| address >= p.address && address - p.address < p.in_file)
            .map(|p| address - p.address + p.offset)
            .context("an address outside the ELF file")
    };
    let (mut names, mut strings) = (Vec::new(), None);
    if let Some(dynamic) = parts.iter().find(|p| p.kind == DYNAMIC) {
        for i in 0..dynamic.in_file / 16 {
            let (tag, value) = (word(dynamic.offset + i * 16)?, word(dynamic.offset + i * 16 + 8)?);
            match tag {
                0 => break,
                1 => names.push(value),
                5 => strings = Some(in_file(value)?),
                _ => {}
            }
        }
    }
    let mut needs = Vec::new();
    for n in names {
        let text = d
            .get(at(strings.context("an ELF file that names no strings")? + n)?..)
            .context(SHORT)?;
        let end = text.iter().position(|b| *b == 0).context(SHORT)?;
        needs.push(String::from_utf8_lossy(&text[..end]).into_owned());
    }
    needs.sort();
    Ok(Library {
        machine: le_u16(d, 0x12).context(SHORT)?,
        aligned: loads()
            .map(|p| p.align)
            .min()
            .context("an ELF file with nothing to load")?,
        relro_end: parts
            .iter()
            .find(|p| p.kind == RELRO)
            .map(|p| p.address + p.in_memory)
            .filter(|end| loads().any(|p| p.address < *end && *end < p.address + p.in_memory)),
        needs,
    })
}

/// A library for the tests: `machine`, its parts aligned to `align`, needing `needs`; its first `read_only` octets turn
/// read-only.
#[cfg(test)]
pub(crate) fn made(machine: u16, align: u64, read_only: u64, needs: &[&str]) -> Vec<u8> {
    let mut strings = vec![0u8];
    let mut dynamic: Vec<u64> = Vec::new();
    for n in needs {
        dynamic.extend([1, strings.len() as u64]);
        strings.extend(n.bytes());
        strings.push(0);
    }
    let parts = 0x40 + 3 * 0x38;
    let table = parts + (dynamic.len() as u64 + 4) * 8;
    dynamic.extend([5, table, 0, 0]);
    let len = table + strings.len() as u64;
    let mut d = b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x03\0".to_vec();
    d.extend(machine.to_le_bytes());
    d.extend(1u32.to_le_bytes());
    d.extend([0u64, 0x40, 0].iter().flat_map(|v| v.to_le_bytes()));
    d.extend(0u32.to_le_bytes());
    d.extend([0x40u16, 0x38, 3, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()));
    let mut part = |kind: u32, offset: u64, size: u64, memory: u64| {
        d.extend(kind.to_le_bytes());
        d.extend(4u32.to_le_bytes());
        d.extend(
            [offset, offset, offset, size, memory, align]
                .iter()
                .flat_map(|v| v.to_le_bytes()),
        );
    };
    part(LOAD, 0, len, 2 * align);
    part(DYNAMIC, parts, table - parts, table - parts);
    part(RELRO, 0, len, read_only);
    d.extend(dynamic.iter().flat_map(|v| v.to_le_bytes()));
    d.extend(strings);
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_processor_pages_and_needs_of_a_library_are_read() {
        let l = library(&made(183, 0x4000, 0x4000, &["libc.so", "libaaudio.so"])).unwrap();
        let want = Library {
            machine: 183,
            aligned: 0x4000,
            relro_end: Some(0x4000),
            needs: vec!["libaaudio.so".into(), "libc.so".into()],
        };
        assert_eq!(l, want);
        // read-only to the mapping's end: nothing shares its last page
        assert_eq!(library(&made(183, 0x4000, 0x8000, &[])).unwrap().relro_end, None);
        let whole = made(183, 0x1000, 0x1000, &["libc.so"]);
        assert_eq!(library(&whole).unwrap().aligned, 0x1000);
        for cut in [3, 0x30, 0x90, whole.len() - 1] {
            assert!(library(&whole[..cut]).is_err(), "cut at {cut}");
        }
    }
}
