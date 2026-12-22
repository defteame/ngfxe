// SPDX-License-Identifier: MPL-2.0

//! The app's manifest as Android reads it: the binary XML `aapt2` writes, back as text, an element or an attribute a
//! line. So the check compares what the file holds and not what the source says.

use anyhow::{Context, Result, bail};
use ngfxe_bytes::endian::{le_u16, le_u32};

const SHORT: &str = "a binary XML file cut short";

/// A chunk's kind, the length of its head and its whole length.
fn chunk(d: &[u8], at: usize) -> Result<(u16, usize, usize)> {
    let kind = le_u16(d, at).context(SHORT)?;
    let head = usize::from(le_u16(d, at + 2).context(SHORT)?);
    let size = le_u32(d, at + 4).context(SHORT)? as usize;
    if head < 8 || size < head || d.len() < at + size {
        bail!(SHORT);
    }
    Ok((kind, head, size))
}

/// The strings of the pool at the start of `d`.
fn strings(d: &[u8], head: usize) -> Result<Vec<String>> {
    let count = le_u32(d, 8).context(SHORT)? as usize;
    let eight = le_u32(d, 16).context(SHORT)? & 0x100 != 0;
    let start = le_u32(d, 20).context(SHORT)? as usize;
    // a length takes one unit, or two with the first one's top bit set
    let byte = |at: usize| d.get(at).copied().context(SHORT);
    let long = |at: usize| -> Result<usize> { Ok(at + 1 + usize::from(byte(at)? >> 7)) };
    (0..count)
        .map(|i| {
            let at = start + le_u32(d, head + 4 * i).context(SHORT)? as usize;
            if eight {
                let bytes = long(at)?;
                let (high, text) = (byte(bytes)?, long(bytes)?);
                let len = match high >> 7 {
                    0 => usize::from(high),
                    _ => usize::from(high & 0x7F) << 8 | usize::from(byte(bytes + 1)?),
                };
                Ok(String::from_utf8_lossy(d.get(text..text + len).context(SHORT)?).into_owned())
            } else {
                let high = le_u16(d, at).context(SHORT)?;
                let (len, text) = match high >> 15 {
                    0 => (usize::from(high), at + 2),
                    _ => {
                        let low = usize::from(le_u16(d, at + 2).context(SHORT)?);
                        (usize::from(high & 0x7FFF) << 16 | low, at + 4)
                    }
                };
                let units: Vec<u16> = (0..len)
                    .map(|k| le_u16(d, text + 2 * k).context(SHORT))
                    .collect::<Result<_>>()?;
                Ok(String::from_utf16_lossy(&units))
            }
        })
        .collect()
}

/// `d` as text: `element` and ` name=value`, two spaces in for each level.
///
/// # Errors
/// Not binary XML, or cut short.
pub(crate) fn text(d: &[u8]) -> Result<String> {
    let (kind, mut at, size) = chunk(d, 0)?;
    if kind != 3 {
        bail!("not a binary XML file");
    }
    let (mut pool, mut out, mut deep) = (Vec::new(), String::new(), 0usize);
    while at < size {
        let (kind, head, len) = chunk(d, at)?;
        let c = &d[at..at + len];
        let word = |p: usize| le_u32(c, p).context(SHORT);
        let named = |n: u32| -> Result<&str> { Ok(pool.get(n as usize).map(String::as_str).unwrap_or("?")) };
        match kind {
            0x0001 => pool = strings(c, head)?,
            0x0102 => {
                out.push_str(&format!("{:1$}{2}\n", "", deep * 2, named(word(head + 4)?)?));
                let first = head + usize::from(le_u16(c, head + 8).context(SHORT)?);
                let each = usize::from(le_u16(c, head + 10).context(SHORT)?);
                for i in 0..usize::from(le_u16(c, head + 12).context(SHORT)?) {
                    let a = first + i * each;
                    let (kind, value) = (*c.get(a + 15).context(SHORT)?, word(a + 16)?);
                    let value = match kind {
                        0x01 => format!("@{value:#010x}"),
                        0x03 => named(value)?.to_owned(),
                        0x10 => value.cast_signed().to_string(),
                        0x12 => (value != 0).to_string(),
                        _ => format!("{value:#x}"),
                    };
                    out.push_str(&format!("{:1$} {2}={value}\n", "", deep * 2, named(word(a + 4)?)?));
                }
                deep += 1;
            }
            0x0103 => deep = deep.saturating_sub(1),
            _ => {}
        }
        at += len;
    }
    Ok(out)
}

/// An element for the tests: how deep it is, its name, its attributes.
#[cfg(test)]
pub(crate) type Element<'a> = (usize, &'a str, &'a [(&'a str, &'a str)]);

/// Binary XML for the tests, a value a number where it reads as one.
#[cfg(test)]
pub(crate) fn made(elements: &[Element<'_>]) -> Vec<u8> {
    use std::collections::BTreeMap;
    let mut pool: Vec<String> = Vec::new();
    let mut place = BTreeMap::new();
    let mut of = |s: &str| -> u32 {
        *place.entry(s.to_owned()).or_insert_with(|| {
            pool.push(s.to_owned());
            u32::try_from(pool.len() - 1).unwrap()
        })
    };
    let head = |kind: u16, body: &[u8]| -> Vec<u8> {
        let mut c = kind.to_le_bytes().to_vec();
        c.extend(16u16.to_le_bytes());
        c.extend(u32::try_from(body.len() + 16).unwrap().to_le_bytes());
        c.extend([0; 8]);
        c.extend(body);
        c
    };
    let (mut body, mut open): (Vec<u8>, Vec<u32>) = (Vec::new(), Vec::new());
    let close = |body: &mut Vec<u8>, name: u32| {
        body.extend(head(0x0103, &[u32::MAX.to_le_bytes(), name.to_le_bytes()].concat()));
    };
    for (deep, name, attributes) in elements {
        while open.len() > *deep {
            close(&mut body, open.pop().unwrap());
        }
        let mut e: Vec<u8> = [
            u32::MAX,
            of(name),
            20 << 16 | 20,
            u32::try_from(attributes.len()).unwrap(),
            0,
        ]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
        for (name, value) in *attributes {
            let (kind, data) = match value.parse::<i32>() {
                Ok(n) => (0x10u8, n.cast_unsigned()),
                Err(_) if *value == "true" => (0x12, u32::MAX),
                Err(_) => (0x03, of(value)),
            };
            e.extend([u32::MAX, of(name), u32::MAX].iter().flat_map(|v| v.to_le_bytes()));
            e.extend([8, 0, 0, kind]);
            e.extend(data.to_le_bytes());
        }
        open.push(of(name));
        body.extend(head(0x0102, &e));
    }
    while let Some(name) = open.pop() {
        close(&mut body, name);
    }
    let (mut offsets, mut texts) = (Vec::new(), Vec::new());
    for s in &pool {
        offsets.extend(u32::try_from(texts.len()).unwrap().to_le_bytes());
        texts.extend([u8::try_from(s.len()).unwrap(); 2]);
        texts.extend(s.bytes());
        texts.push(0);
    }
    while !texts.len().is_multiple_of(4) {
        texts.push(0);
    }
    let start = 28 + offsets.len();
    let mut p = [1u16, 28].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let count = u32::try_from(pool.len()).unwrap();
    let len = u32::try_from(start + texts.len()).unwrap();
    for v in [len, count, 0, 0x100, u32::try_from(start).unwrap(), 0] {
        p.extend(v.to_le_bytes());
    }
    p.extend(offsets);
    p.extend(texts);
    let mut d = [3u16, 8].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    d.extend(u32::try_from(8 + p.len() + body.len()).unwrap().to_le_bytes());
    d.extend(p);
    d.extend(body);
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_reads_back_as_text() {
        let long = "x".repeat(90);
        let d = made(&[
            (0, "manifest", &[("package", "a.b"), ("versionCode", "407")]),
            (1, "application", &[("debuggable", "true"), ("label", &long)]),
            (2, "activity", &[]),
            (1, "uses-permission", &[("name", "p")]),
        ]);
        let want = format!(
            "manifest\n package=a.b\n versionCode=407\n  application\n   debuggable=true\n   label={long}\n    activity\n  \
             uses-permission\n   name=p\n"
        );
        assert_eq!(text(&d).unwrap(), want);
        for cut in [0, 7, 40, d.len() - 1] {
            assert!(text(&d[..cut]).is_err(), "cut at {cut}");
        }
    }
}
