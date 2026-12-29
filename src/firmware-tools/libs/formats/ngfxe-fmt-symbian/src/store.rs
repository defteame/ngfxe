// SPDX-License-Identifier: MPL-2.0

//! A permanent file store: a Symbian OS file that holds streams, each under a number, and is changed in place. The phone's
//! databases (its contacts, its log) and its index of messages are such files.
//!
//! What a store holds lies in frames: two bytes say a frame's kind and length. After every 16 KiB comes a mark, the two
//! bytes of another frame: a frame of no length runs up to it and goes on in that one. A place in the store does not count
//! the marks before it. The store's list of its streams is a frame of its own, and the file's head says where the last whole
//! one is, so a store that is being changed reads as it was before \[C:run: the files of a 7610 and a 6600, and the help in
//! their ROMs, stores of 250 KB\]. The head's sum is not checked: how it is made is not known.
//!
//! A direct file store ([`Direct`]) is the plainer kind, which a program writes whole each time: its streams stand one after
//! the other with nothing between them, and a stream's number is its place in the file.

use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::Cursor;

use crate::scsu;

/// A permanent file store's first word.
pub const PERMANENT: u32 = 0x1000_0050;
/// A direct file store's first word.
pub const DIRECT: u32 = 0x1000_0037;
/// The bytes of a direct file store's head: its three names and their sum, and the place of the stream read first.
const DIRECT_HEAD: u32 = 0x14;
/// The file's bytes before the store's place 0, the first frame's descriptor the last two of them.
const HEAD: usize = 0x20;
/// So many places are between two marks.
const BETWEEN: usize = 0x4000;
/// A frame's kinds, the descriptor's highest two bits.
const DATA: u16 = 1;
const LIST: u16 = 2;
const MORE: u16 = 3;

/// A store's streams. It borrows the file.
#[derive(Clone, Debug)]
pub struct Store<'a> {
    file: &'a [u8],
    /// Each stream's number whole and its place, by the number's lower 24 bits.
    streams: BTreeMap<u32, (u32, u32)>,
    root: u32,
}

/// Where the store's place `at` is in the file, and how many places there are from it to the next mark.
fn place(at: usize) -> Option<(usize, usize)> {
    let marks = at.checked_div(BETWEEN)?.checked_mul(2)?;
    let room = BETWEEN.checked_sub(at.checked_rem(BETWEEN)?)?;
    Some((at.checked_add(marks)?.checked_add(HEAD)?, room))
}

/// The frame of `kind` whose bytes begin at the store's place `at`.
fn frame(file: &[u8], at: u32, kind: u16) -> Option<Cow<'_, [u8]>> {
    let descriptor = |at: usize| {
        let d = Cursor::at(file, place(at)?.0.checked_sub(2)?).le_u16()?;
        Some((d.wrapping_shr(14), usize::from(d & 0x3FFF)))
    };
    // no frame lies over a mark
    let bytes = |at: usize, len: usize| {
        let (at, room) = place(at)?;
        (len <= room).then(|| Cursor::at(file, at).take(len))?
    };
    let mut at = usize::try_from(at).ok()?;
    let (is, len) = descriptor(at)?;
    if is != kind {
        return None;
    }
    if len > 0 {
        return bytes(at, len).map(Cow::Borrowed);
    }
    let mut out = Vec::new();
    loop {
        // the mark is the next frame's descriptor
        let (_, room) = place(at)?;
        out.extend_from_slice(bytes(at, room)?);
        at = at.checked_add(room)?;
        match descriptor(at)? {
            (MORE, 0) => {}
            (MORE, len) => {
                out.extend_from_slice(bytes(at, len)?);
                return Some(Cow::Owned(out));
            }
            _ => return None,
        }
    }
}

impl<'a> Store<'a> {
    /// The store in `file`; `None` where it is none, or its list of streams does not read whole.
    #[must_use]
    pub fn open(file: &'a [u8]) -> Option<Store<'a>> {
        let mut head = Cursor::new(file);
        if head.le_u32()? != PERMANENT {
            return None;
        }
        let mut head = Cursor::at(file, 16);
        let (before, _, last) = (head.le_u32()?, head.le_u32()?, head.le_u32()?);
        // a store that is open for a change says where the list before it is
        let list = if before & 1 == 1 { before.wrapping_shr(1) } else { last };
        let list = frame(file, list.checked_sub(12)?, LIST)?;
        let mut c = Cursor::new(&list);
        let (root, _, count) = (c.le_u32()?, c.le_u32()?, c.le_u32()?);
        // a list may be what changed since another
        let mut changed = Vec::new();
        let (list, count) = if root & 0x8000_0000 == 0 {
            (list, count)
        } else {
            let (whole, _) = (c.le_u32()?, c.le_u16()?);
            for _ in 0..c.u8()? {
                changed.push((c.le_u32()?, c.le_u32()?));
            }
            let whole = frame(file, whole.checked_sub(12)?, LIST)?;
            let count = Cursor::at(&whole, 8).le_u32()?;
            (whole, count)
        };
        let mut c = Cursor::at(&list, 12);
        if usize::try_from(count).ok()?.checked_mul(5)? > c.remaining() {
            return None;
        }
        let mut streams = BTreeMap::new();
        for n in 1..=count {
            let high = u32::from(c.u8()?).wrapping_shl(24);
            streams.insert(n, (high | n, c.le_u32()?));
        }
        for (number, at) in changed {
            streams.insert(number & 0x00FF_FFFF, (number, at));
        }
        // a number whose highest bit is set is free
        streams.retain(|_, (number, _)| *number & 0x8000_0000 == 0);
        Some(Store {
            file,
            streams,
            root: root & 0x7FFF_FFFF,
        })
    }

    /// The file's bytes.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.file.len()
    }

    /// Whether the store holds no stream.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.streams.is_empty()
    }

    /// The number of the stream a program reads first.
    #[must_use]
    pub const fn root(&self) -> u32 {
        self.root
    }

    /// The streams' numbers.
    pub fn streams(&self) -> impl Iterator<Item = u32> + '_ {
        self.streams.values().map(|(number, _)| *number)
    }

    /// The bytes of the stream `number`.
    #[must_use]
    pub fn stream(&self, number: u32) -> Option<Cow<'a, [u8]>> {
        let (is, at) = self.streams.get(&(number & 0x00FF_FFFF))?;
        (*is == number).then(|| frame(self.file, *at, DATA))?
    }
}

/// A direct file store whose first stream names the others, as a program's document is kept \[C:run: a note of a 9500's\]. It
/// borrows the file.
#[derive(Clone, Debug)]
pub struct Direct<'a> {
    file: &'a [u8],
    /// The streams, each by what it is and its place.
    named: Vec<(u32, u32)>,
}

impl<'a> Direct<'a> {
    /// The store in `file`; `None` where it is none, or its list of streams does not read whole.
    #[must_use]
    pub fn open(file: &'a [u8]) -> Option<Direct<'a>> {
        Cursor::new(file).le_u32().filter(|first| *first == DIRECT)?;
        let root = Cursor::at(file, 16).le_u32()?;
        let mut store = Direct {
            file,
            named: Vec::new(),
        };
        let mut v = store.values(root)?;
        for _ in 0..v.count()? {
            store.named.push((v.u32()?, v.u32()?));
        }
        Some(store)
    }

    /// The values from the store's place `at` on: nothing says where a stream ends.
    fn values(&self, at: u32) -> Option<Values<'a>> {
        let at = usize::try_from(Some(at).filter(|at| *at >= DIRECT_HEAD)?).ok()?;
        self.file.get(at..).map(Values::new)
    }

    /// The values of the stream named `name`, and of all behind it.
    #[must_use]
    pub fn named(&self, name: u32) -> Option<Values<'a>> {
        let (_, at) = self.named.iter().find(|(is, _)| *is == name)?;
        self.values(*at)
    }
}

/// A stream's values, read front to back; each read answers `None` where the bytes hold no such value.
#[derive(Clone, Copy, Debug)]
pub struct Values<'a> {
    bytes: &'a [u8],
    c: Cursor<'a>,
}

impl<'a> Values<'a> {
    /// The values of `bytes`.
    #[must_use]
    pub const fn new(bytes: &'a [u8]) -> Values<'a> {
        Values {
            bytes,
            c: Cursor::new(bytes),
        }
    }

    /// The bytes not yet read.
    #[must_use]
    pub const fn left(&self) -> usize {
        self.c.remaining()
    }

    /// The next `n` bytes.
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        self.c.take(n)
    }

    /// The next byte.
    pub fn u8(&mut self) -> Option<u8> {
        self.c.u8()
    }

    /// The next 16 bits.
    pub fn u16(&mut self) -> Option<u16> {
        self.c.le_u16()
    }

    /// The next 32 bits.
    pub fn u32(&mut self) -> Option<u32> {
        self.c.le_u32()
    }

    /// The next 64 bits.
    pub fn u64(&mut self) -> Option<u64> {
        self.c.le_u64()
    }

    /// A count: one, two or four bytes, the lowest bits saying which.
    pub fn count(&mut self) -> Option<u32> {
        let n = u32::from(self.c.u8()?);
        if n & 1 == 0 {
            return Some(n.wrapping_shr(1));
        }
        let n = n | u32::from(self.c.u8()?).wrapping_shl(8);
        if n & 2 == 0 {
            return Some(n.wrapping_shr(2));
        }
        if n & 4 != 0 {
            return None;
        }
        Some((n | u32::from(self.c.le_u16()?).wrapping_shl(16)).wrapping_shr(3))
    }

    /// A length in a database's row: one, two or four bytes, as [`Values::count`] but for the longest.
    pub fn length(&mut self) -> Option<usize> {
        let n = u32::from(self.c.u8()?);
        if n & 1 == 0 {
            return usize::try_from(n.wrapping_shr(1)).ok();
        }
        let n = n | u32::from(self.c.u8()?).wrapping_shl(8);
        if n & 2 == 0 {
            return usize::try_from(n.wrapping_shr(2)).ok();
        }
        let n = n | u32::from(self.c.le_u16()?).wrapping_shl(16);
        usize::try_from(n.wrapping_shr(2)).ok()
    }

    /// A text of `units` characters, compressed ([`scsu`]).
    pub fn compressed(&mut self, units: usize) -> Option<String> {
        let (text, used) = scsu::expand(self.bytes.get(self.c.pos()..)?, Some(units))?;
        self.c.take(used)?;
        Some(text)
    }

    /// A text: twice its length, one more for eight-bit characters, then its characters.
    pub fn text(&mut self) -> Option<String> {
        let n = self.count()?;
        let len = usize::try_from(n.wrapping_shr(1)).ok()?;
        if n & 1 == 0 {
            return self.compressed(len);
        }
        self.take(len).map(|b| b.iter().copied().map(char::from).collect())
    }
}
