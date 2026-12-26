// SPDX-License-Identifier: MPL-2.0

//! WBXML (WAP-192) as far as SyncML uses it: elements by code page and token, texts and opaque octets; no attributes.

use alloc::string::String;
use alloc::vec::Vec;

use crate::tag::Tag;

/// How deep an element may lie in others, at most \[S\]: a phone's deepest message has eight.
pub const DEPTH_MAX: usize = 24;
/// The elements a message is read into, at most \[S\].
pub const ELEMENTS_MAX: usize = 16_384;

const SWITCH_PAGE: u8 = 0x00;
const END: u8 = 0x01;
const ENTITY: u8 = 0x02;
const STR_I: u8 = 0x03;
const STR_T: u8 = 0x83;
const OPAQUE: u8 = 0xC3;
/// A tag token's bit: it has content.
const CONTENT: u8 = 0x40;
/// A tag token's bit: it has attributes.
const ATTRIBUTES: u8 = 0x80;
/// UTF-8 as IANA numbers it (WAP-192 §5.6's charset).
const UTF_8: u8 = 0x6A;
/// The version written, 1.2.
const VERSION: u8 = 0x02;

/// An element: its tag, the elements in it, and its text: every text and opaque run in it, one after the other.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Element {
    /// The tag.
    pub tag: Tag,
    /// The elements in it, in order.
    pub children: Vec<Element>,
    /// Its text's octets.
    pub text: Vec<u8>,
}

impl Element {
    /// The first element `tag` in it.
    #[must_use]
    pub fn child(&self, tag: Tag) -> Option<&Element> {
        self.children.iter().find(|c| c.tag == tag)
    }

    /// The elements `tag` in it.
    pub fn all(&self, tag: Tag) -> impl Iterator<Item = &Element> {
        self.children.iter().filter(move |c| c.tag == tag)
    }

    /// The text of the element reached from here by `path`; empty where there is none.
    #[must_use]
    pub fn text_at(&self, path: &[Tag]) -> String {
        let mut e = self;
        for t in path {
            match e.child(*t) {
                Some(c) => e = c,
                None => return String::new(),
            }
        }
        String::from_utf8_lossy(&e.text).trim().into()
    }
}

/// A document: its public identifier, as a number or in words, and its root.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Document {
    /// The public identifier's number; 0 where it stands in words.
    pub public: u32,
    /// The identifier in words; empty where it is a number.
    pub words: String,
    /// The root element.
    pub root: Element,
}

/// A place in the octets read.
struct Reader<'a> {
    raw: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Option<u8> {
        let b = self.raw.get(self.at).copied()?;
        self.at = self.at.saturating_add(1);
        Some(b)
    }

    /// A multi-byte integer (WAP-192 §5.1), at most five octets.
    fn number(&mut self) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..5 {
            let b = self.byte()?;
            v = v.checked_mul(128)?.checked_add(u32::from(b & 0x7F))?;
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let s = self.raw.get(self.at..end)?;
        self.at = end;
        Some(s)
    }

    fn string(&mut self) -> Option<&'a [u8]> {
        let s = terminated(self.raw.get(self.at..)?)?;
        self.at = self.at.checked_add(s.len())?.checked_add(1)?;
        Some(s)
    }
}

/// The octets of `raw` up to its first zero.
fn terminated(raw: &[u8]) -> Option<&[u8]> {
    raw.get(..raw.iter().position(|b| *b == 0)?)
}

/// The document `raw` holds; none where it is no WBXML of SyncML's kind, is cut off, or is past the bounds.
#[must_use]
pub fn read(raw: &[u8]) -> Option<Document> {
    let mut r = Reader { raw, at: 0 };
    if r.byte()? > 0x03 {
        return None;
    }
    let mut public = r.number()?;
    let words_at = if public == 0 { Some(r.number()?) } else { None };
    let _charset = r.number()?;
    let len = usize::try_from(r.number()?).ok()?;
    let table = r.take(len)?;
    // the table's last string may stand without its zero, as SyncML's own identifier does
    let word = |at: u32| -> Option<&[u8]> {
        let from = table.get(usize::try_from(at).ok()?..)?;
        Some(terminated(from).unwrap_or(from))
    };
    let mut words = String::new();
    if let Some(at) = words_at {
        words = String::from_utf8_lossy(word(at)?).into();
        public = 0;
    }
    let mut page = 0u8;
    let mut open: Vec<Element> = Vec::new();
    let mut count = 0usize;
    loop {
        let t = r.byte()?;
        let text: Vec<u8> = match t {
            SWITCH_PAGE => {
                page = r.byte()?;
                continue;
            }
            END => {
                let done = open.pop()?;
                match open.last_mut() {
                    Some(p) => p.children.push(done),
                    None => {
                        return Some(Document {
                            public,
                            words,
                            root: done,
                        });
                    }
                }
                continue;
            }
            ENTITY => {
                let c = char::from_u32(r.number()?)?;
                let mut b = [0u8; 4];
                c.encode_utf8(&mut b).as_bytes().to_vec()
            }
            STR_I => r.string()?.to_vec(),
            STR_T => word(r.number()?)?.to_vec(),
            OPAQUE => {
                let n = usize::try_from(r.number()?).ok()?;
                r.take(n)?.to_vec()
            }
            _ => {
                let token = t & 0x3F;
                // no attributes, no literal tags, no extensions: SyncML has none
                if t & ATTRIBUTES != 0 || token < 0x05 {
                    return None;
                }
                count = count.saturating_add(1);
                if count > ELEMENTS_MAX || open.len() >= DEPTH_MAX {
                    return None;
                }
                let e = Element {
                    tag: Tag(page, token),
                    children: Vec::new(),
                    text: Vec::new(),
                };
                if t & CONTENT != 0 {
                    open.push(e);
                } else {
                    match open.last_mut() {
                        Some(p) => p.children.push(e),
                        None => return Some(Document { public, words, root: e }),
                    }
                }
                continue;
            }
        };
        open.last_mut()?.text.extend_from_slice(&text);
    }
}

/// A document being written.
pub struct Writer {
    out: Vec<u8>,
    page: u8,
}

/// Writes `v` as a multi-byte integer.
fn number(out: &mut Vec<u8>, v: u32) {
    for shift in [28u32, 21, 14, 7] {
        if v >> shift != 0 {
            out.push(u8::try_from((v >> shift) & 0x7F).unwrap_or(0) | 0x80);
        }
    }
    out.push(u8::try_from(v & 0x7F).unwrap_or(0));
}

impl Writer {
    /// A document of the public identifier `public`, or of `words` where they are given: a phone is answered in the
    /// form it asks in.
    #[must_use]
    pub fn new(public: u32, words: &str) -> Writer {
        let mut out = alloc::vec![VERSION];
        if words.is_empty() {
            number(&mut out, public);
            out.extend_from_slice(&[UTF_8, 0]);
        } else {
            // the identifier alone in the string table, at its start
            out.extend_from_slice(&[0, 0, UTF_8]);
            number(&mut out, u32::try_from(words.len()).unwrap_or(0));
            out.extend_from_slice(words.as_bytes());
        }
        Writer { out, page: 0 }
    }

    fn token(&mut self, tag: Tag, content: u8) {
        if tag.0 != self.page {
            self.out.extend_from_slice(&[SWITCH_PAGE, tag.0]);
            self.page = tag.0;
        }
        self.out.push(tag.1 | content);
    }

    /// Opens an element; [`Writer::close`] ends it.
    pub fn open(&mut self, tag: Tag) {
        self.token(tag, CONTENT);
    }

    /// Ends the last element opened.
    pub fn close(&mut self) {
        self.out.push(END);
    }

    /// An element without content.
    pub fn empty(&mut self, tag: Tag) {
        self.token(tag, 0);
    }

    /// An element with a text; a zero in it ends it.
    pub fn text(&mut self, tag: Tag, text: &str) {
        self.open(tag);
        self.out.push(STR_I);
        self.out.extend(text.bytes().take_while(|b| *b != 0));
        self.out.push(0);
        self.close();
    }

    /// An element with opaque octets.
    pub fn opaque(&mut self, tag: Tag, data: &[u8]) {
        self.open(tag);
        self.out.push(OPAQUE);
        number(&mut self.out, u32::try_from(data.len()).unwrap_or(0));
        self.out.extend_from_slice(data);
        self.close();
    }

    /// The octets so far.
    #[must_use]
    pub fn len(&self) -> usize {
        self.out.len()
    }

    /// Nothing is written: never, a document has its head.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.out.is_empty()
    }

    /// The document.
    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tag;

    /// What is written reads back: elements on two pages, texts, opaque octets, an empty element.
    #[test]
    fn a_document_reads_back() {
        for words in ["", tag::SYNCML_11_WORDS] {
            let mut w = Writer::new(tag::SYNCML_11, words);
            w.open(tag::SYNC_ML);
            w.open(tag::META);
            w.text(tag::TYPE, "text/x-vcard");
            w.close();
            w.opaque(tag::DATA, &[0, 1, 2]);
            w.empty(tag::FINAL);
            w.close();
            let raw = w.finish();
            let d = read(&raw).expect("a document");
            assert_eq!(
                (d.public, d.words.as_str()),
                if words.is_empty() { (0x0FD3, "") } else { (0, words) }
            );
            assert_eq!(d.root.tag, tag::SYNC_ML);
            assert_eq!(d.root.text_at(&[tag::META, tag::TYPE]), "text/x-vcard");
            assert_eq!(d.root.child(tag::DATA).unwrap().text, [0, 1, 2]);
            assert!(d.root.child(tag::FINAL).is_some());
            // cut anywhere, it is none
            for n in 0..raw.len() {
                assert_eq!(read(&raw[..n]), None, "cut at {n}");
            }
        }
    }

    /// The octets SyncML's page numbers give (Representation Protocol 1.1's example of a header).
    #[test]
    fn the_octets_are_the_standards() {
        let mut w = Writer::new(tag::SYNCML_11, "");
        w.open(tag::SYNC_ML);
        w.open(tag::SYNC_HDR);
        w.text(tag::VER_DTD, "1.1");
        w.text(tag::VER_PROTO, "SyncML/1.1");
        w.close();
        w.close();
        assert_eq!(
            w.finish(),
            b"\x02\x9F\x53\x6A\x00\x6D\x6C\x71\x031.1\0\x01\x72\x03SyncML/1.1\0\x01\x01\x01"
        );
    }

    #[test]
    fn numbers_take_as_many_octets_as_they_need() {
        for (v, octets) in [
            (0, &[0u8][..]),
            (0x7F, &[0x7F]),
            (0x80, &[0x81, 0x00]),
            (0x0FD3, &[0x9F, 0x53]),
            (u32::MAX, &[0x8F, 0xFF, 0xFF, 0xFF, 0x7F]),
        ] {
            let mut out = Vec::new();
            number(&mut out, v);
            assert_eq!(out, octets);
            assert_eq!(Reader { raw: &out, at: 0 }.number(), Some(v));
        }
    }

    #[test]
    fn a_document_too_deep_or_with_attributes_is_none() {
        let mut deep = alloc::vec![0x02, 0x9F, 0x53, 0x6A, 0x00];
        deep.extend(core::iter::repeat_n(0x6D, DEPTH_MAX + 1));
        deep.extend(core::iter::repeat_n(0x01, DEPTH_MAX + 1));
        assert_eq!(read(&deep), None);
        assert_eq!(read(&[0x02, 0x9F, 0x53, 0x6A, 0x00, 0xED, 0x01, 0x01]), None);
        assert_eq!(read(&[]), None);
    }
}
