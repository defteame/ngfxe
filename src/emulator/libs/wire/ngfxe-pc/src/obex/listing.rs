// SPDX-License-Identifier: MPL-2.0

//! A folder listing (`x-obex/folder-listing`, IrOBEX 1.2 §9.1.1 \[R\]): the XML a phone says a folder's content in.
//!
//! ```xml
//! <folder-listing version="1.0">
//! <folder name="Images" modified="20040921T120000Z"/>
//! <file name="a.jpg" size="1024" modified="20040921T120000Z" user-perm="RWD"/>
//! </folder-listing>
//! ```
//!
//! Read by its elements alone: `folder` and `file` with their attributes, whatever stands around them.

use alloc::string::String;
use alloc::vec::Vec;

use serde::Serialize;

/// Something in a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub struct Entry {
    /// Its name.
    pub name: String,
    /// It is a folder.
    pub folder: bool,
    /// Its size in bytes.
    pub size: Option<u64>,
    /// When it was last changed, as the phone writes it (`20040921T120000Z`).
    pub modified: Option<String>,
    /// What may be done with it: `R` read, `W` written, `D` deleted.
    pub permissions: Option<String>,
}

/// The folders and files `xml` names, in its order.
#[must_use]
pub fn read(xml: &[u8]) -> Vec<Entry> {
    let text = text(xml);
    let mut out = Vec::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let end = end(rest);
        let (tag, tail) = rest.split_at(end);
        rest = tail;
        let folder = match tag.split([' ', '\t', '\r', '\n', '/']).next() {
            Some("folder") => true,
            Some("file") => false,
            _ => continue,
        };
        let mut e = Entry {
            folder,
            ..Entry::default()
        };
        attributes(tag, |name, value| match name {
            "name" => e.name = value,
            "size" => e.size = value.trim().parse().ok(),
            "modified" => e.modified = Some(value),
            "user-perm" => e.permissions = Some(value),
            _ => {}
        });
        if !e.name.is_empty() {
            out.push(e);
        }
    }
    out
}

/// The listing's text: UTF-16 behind its mark, else UTF-8.
fn text(xml: &[u8]) -> String {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| {
        char::decode_utf16(b.as_chunks::<2>().0.iter().map(|&c| f(c)))
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    };
    match xml {
        [0xFF, 0xFE, b @ ..] => wide(b, u16::from_le_bytes),
        [0xFE, 0xFF, b @ ..] => wide(b, u16::from_be_bytes),
        _ => String::from_utf8_lossy(xml).into_owned(),
    }
}

/// Where the tag ends that `s` is in: at its `>`, one inside quotes aside.
fn end(s: &str) -> usize {
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (None, '>') => return i,
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            _ => {}
        }
    }
    s.len()
}

/// Each attribute of `tag`, its value's entities read.
fn attributes(tag: &str, mut f: impl FnMut(&str, String)) {
    let mut rest = tag;
    while let Some(eq) = rest.find('=') {
        let name = rest[..eq].trim_end();
        let name = name.rsplit([' ', '\t', '\r', '\n']).next().unwrap_or(name);
        let value = rest[eq + 1..].trim_start();
        let Some(q) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            rest = value;
            continue;
        };
        let value = &value[1..];
        let Some(n) = value.find(q) else { return };
        f(name, entities(&value[..n]));
        rest = &value[n + 1..];
    }
}

/// `s` with its entities read; one that isn't known stays as it stands.
fn entities(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let c = rest.find(';').and_then(|n| {
            let name = &rest[1..n];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let n = name.strip_prefix('#')?;
                    let n = match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16),
                        None => n.parse(),
                    };
                    char::from_u32(n.ok()?)?
                }
            };
            Some((c, n + 1))
        });
        let (c, n) = c.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[n..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use alloc::vec;

    #[test]
    fn a_listing_s_folders_and_files() {
        let xml = br#"<?xml version="1.0"?>
<!DOCTYPE folder-listing SYSTEM "obex-folder-listing.dtd">
<folder-listing version="1.0">
<parent-folder />
<folder name="Images" modified="20040921T120000Z" user-perm="RW"/>
<file name="a &amp; b &#x416;.jpg" size="1024" modified="20040921T120000Z" user-perm="RWD"/>
<file size='7' name='x>"y.txt'></file>
<file size="9"/>
</folder-listing>"#;
        let got = read(xml);
        assert_eq!(
            got,
            vec![
                Entry {
                    name: String::from("Images"),
                    folder: true,
                    size: None,
                    modified: Some(String::from("20040921T120000Z")),
                    permissions: Some(String::from("RW")),
                },
                Entry {
                    name: String::from("a & b \u{416}.jpg"),
                    folder: false,
                    size: Some(1024),
                    modified: Some(String::from("20040921T120000Z")),
                    permissions: Some(String::from("RWD")),
                },
                Entry {
                    name: String::from("x>\"y.txt"),
                    size: Some(7),
                    ..Entry::default()
                },
            ]
        );
        // the same in UTF-16
        let text = String::from_utf8_lossy(xml).into_owned();
        let wide: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(read(&wide), got);
    }

    #[test]
    fn what_is_no_listing_is_empty_and_what_is_cut_ends_there() {
        assert!(read(b"").is_empty());
        assert!(read(b"no xml <").is_empty());
        let xml = br#"<file name="a.txt" size="1"/><file name="b.txt" size="2"/>"#;
        for n in 0..=xml.len() {
            let got = read(&xml[..n]);
            assert!(got.len() <= 2, "{}", format!("{got:?}"));
        }
        assert_eq!(entities("&nope; & &#0;x"), "&nope; & \0x");
    }
}
